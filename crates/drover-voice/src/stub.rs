use crate::key::KeyCell;
use crate::microphone::{Block, Guard, Microphone};
use crate::service::{tls_provider, Service};
use crate::speaking::SpeechService;
use drover_core::keys::Secret;
use drover_core::CoreError;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::tls::{Certificate, RootCerts};

pub const KEY: &str = "test-key-0123456789";

#[derive(Default)]
struct Held {
    key: Option<Vec<u8>>,
    watched: Option<PathBuf>,
    seen: String,
}

#[derive(Clone, Default)]
pub struct Cell {
    held: Arc<Mutex<Held>>,
    broken: Arc<AtomicBool>,
    touched: Arc<AtomicUsize>,
}

impl Cell {
    pub fn held(&self) -> Option<Vec<u8>> {
        self.held.lock().expect("the cell").key.clone()
    }

    pub fn watch(&self, file: &Path) {
        self.held.lock().expect("the cell").watched = Some(file.to_path_buf());
    }

    pub fn seen_at_clear(&self) -> String {
        self.held.lock().expect("the cell").seen.clone()
    }

    pub fn touches(&self) -> usize {
        self.touched.load(Ordering::SeqCst)
    }

    fn touch(&self) {
        self.touched.fetch_add(1, Ordering::SeqCst);
    }

    pub fn break_clear(&self) {
        self.broken.store(true, Ordering::SeqCst);
    }
}

impl KeyCell for Cell {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        self.touch();
        Ok(self.held().map(Secret::new))
    }

    fn save(&self, key: &[u8]) -> Result<(), CoreError> {
        self.touch();
        self.held.lock().expect("the cell").key = Some(key.to_vec());
        Ok(())
    }

    fn clear(&self) -> Result<(), CoreError> {
        self.touch();
        if self.broken.load(Ordering::SeqCst) {
            return Err(CoreError::KeyStore("broken".to_string()));
        }
        let mut held = self.held.lock().expect("the cell");
        if let Some(file) = &held.watched {
            held.seen = std::fs::read_to_string(file)?;
        }
        held.key = None;
        Ok(())
    }
}

pub enum Answer {
    Reply(String),
    Silence,
    Endless,
    Late(String),
    LateRefusal,
}

impl Answer {
    fn of(status: u16, headers: &str, body: &str) -> Self {
        Answer::Reply(format!(
            "HTTP/1.1 {status} Status\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
    }

    pub fn status(status: u16) -> Self {
        Self::of(status, "", "")
    }

    pub fn ok(body: &str) -> Self {
        Self::of(200, "Content-Type: application/json\r\n", body)
    }

    pub fn text(text: &str) -> Self {
        Self::ok(&serde_json::json!({ "text": text }).to_string())
    }

    pub fn late_text(text: &str) -> Self {
        match Self::text(text) {
            Answer::Reply(reply) => Answer::Late(reply),
            other => other,
        }
    }

    pub fn redirect() -> Self {
        Self::of(302, "Location: /elsewhere\r\n", "")
    }
}

#[derive(Clone)]
pub struct Request {
    pub head: String,
    body: Vec<u8>,
}

impl Request {
    pub fn holds(&self, part: &[u8]) -> bool {
        self.body.windows(part.len()).any(|window| window == part)
    }
}

pub struct Server {
    pub address: String,
    certificate: Vec<u8>,
    answer: Arc<Mutex<Arc<Answer>>>,
    requests: Arc<Mutex<Vec<Request>>>,
}

type Secured = StreamOwned<ServerConnection, TcpStream>;

fn head(stream: &mut Secured) -> Option<String> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    String::from_utf8(head).ok()
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (found, value) = line.split_once(':')?;
        found.eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

fn serve(
    mut stream: Secured,
    answer: &Mutex<Arc<Answer>>,
    requests: &Mutex<Vec<Request>>,
) -> Option<()> {
    let head = head(&mut stream)?;
    let answer = answer.lock().expect("the answer").clone();
    let length = header(&head, "content-length")?.parse().ok()?;
    let refusing = match &*answer {
        Answer::Reply(reply) => reply.starts_with("HTTP/1.1 40"),
        Answer::LateRefusal => true,
        _ => false,
    };
    let mut body = Vec::new();
    if !refusing {
        if header(&head, "expect").is_some() {
            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
        }
        body = vec![0; length];
        stream.read_exact(&mut body).ok()?;
    }
    requests
        .lock()
        .expect("the requests")
        .push(Request { head, body });
    match &*answer {
        Answer::Reply(reply) => stream.write_all(reply.as_bytes()).ok()?,
        Answer::Silence => std::thread::sleep(Duration::from_secs(10)),
        Answer::Late(reply) => {
            std::thread::sleep(Duration::from_millis(500));
            stream.write_all(reply.as_bytes()).ok()?;
        }
        Answer::LateRefusal => {
            std::thread::sleep(Duration::from_millis(500));
            stream
                .write_all(b"HTTP/1.1 401 Status\r\nContent-Length: 0\r\n\r\n")
                .ok()?;
        }
        Answer::Endless => {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"text\":\"")
                .ok()?;
            loop {
                stream.write_all(&[b'a'; 8_192]).ok()?;
            }
        }
    }
    stream.conn.send_close_notify();
    stream.flush().ok()?;
    stream
        .sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .ok()?;
    std::io::copy(&mut stream, &mut std::io::sink()).ok()?;
    Some(())
}

impl Server {
    pub fn start(answer: Answer) -> Self {
        let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()])
            .expect("a certificate");
        let certificate = made.cert.der().to_vec();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
        let provider = Arc::new(tls_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("protocols")
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key)
            .expect("a server configuration");
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("a local address").port();
        let answer = Arc::new(Mutex::new(Arc::new(answer)));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (answered, received) = (answer.clone(), requests.clone());
        std::thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let Ok(connection) = ServerConnection::new(config.clone()) else {
                    return;
                };
                let (answer, requests) = (answered.clone(), received.clone());
                std::thread::spawn(move || {
                    serve(StreamOwned::new(connection, socket), &answer, &requests)
                });
            }
        });
        Server {
            address: format!("https://127.0.0.1:{port}/private-path"),
            certificate,
            answer,
            requests,
        }
    }

    pub fn answers(&self, answer: Answer) {
        *self.answer.lock().expect("the answer") = Arc::new(answer);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().expect("the requests").clone()
    }

    pub fn wait_for_a_request(&self) {
        let asked = Instant::now();
        while self.requests().is_empty() {
            assert!(asked.elapsed() < Duration::from_secs(5), "no request came");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn service(&self, folder: &Path, cell: &Cell) -> Service {
        let mut service = Service::new(folder, Box::new(cell.clone()));
        service.line.roots = self.roots();
        service.line.proxy = None;
        service
    }

    pub fn speech_service(&self, folder: &Path, cell: &Cell) -> SpeechService {
        let mut service = SpeechService::new(folder, Box::new(cell.clone()));
        service.line.roots = self.roots();
        service.line.proxy = None;
        service
    }

    fn roots(&self) -> RootCerts {
        RootCerts::from([Certificate::from_der(&self.certificate).to_owned()])
    }
}

pub fn speech() -> Vec<Block> {
    vec![vec![5_000; 1_600]; 5]
}

#[derive(Clone)]
enum Behaviour {
    Says(Vec<Block>),
    Lost,
    Broken,
}

#[derive(Clone)]
pub struct Voice {
    behaviour: Behaviour,
    opened: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
}

struct Listened {
    _sender: Option<Sender<Block>>,
    closed: Arc<AtomicUsize>,
}

impl crate::microphone::Held for Listened {}

impl Drop for Listened {
    fn drop(&mut self) {
        self.closed.fetch_add(1, Ordering::SeqCst);
    }
}

impl Voice {
    fn behaving(behaviour: Behaviour) -> Self {
        Voice {
            behaviour,
            opened: Arc::default(),
            closed: Arc::default(),
        }
    }

    pub fn says(blocks: Vec<Block>) -> Self {
        Self::behaving(Behaviour::Says(blocks))
    }

    pub fn lost() -> Self {
        Self::behaving(Behaviour::Lost)
    }

    pub fn broken() -> Self {
        Self::behaving(Behaviour::Broken)
    }

    pub fn opened(&self) -> usize {
        self.opened.load(Ordering::SeqCst)
    }

    pub fn open_now(&self) -> usize {
        self.opened() - self.closed.load(Ordering::SeqCst)
    }
}

impl Microphone for Voice {
    fn open(&self, sender: Sender<Block>) -> Result<Guard, CoreError> {
        let kept = match &self.behaviour {
            Behaviour::Broken => return Err(CoreError::MicrophoneUnavailable),
            Behaviour::Lost => None,
            Behaviour::Says(blocks) => {
                for block in blocks {
                    let _ = sender.send(block.clone());
                }
                Some(sender)
            }
        };
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Listened {
            _sender: kept,
            closed: self.closed.clone(),
        }))
    }
}
