use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, ChannelOpenFailure, Pty};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{copy_bidirectional, duplex};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const PIPE_SIZE: usize = 64 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(10);
const LOOKS: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Open,
    Frozen,
    Cut,
}

type Terminal = (ChannelId, server::Handle);

struct Mood {
    refusing_channels: AtomicBool,
    hanging: AtomicBool,
    connections: AtomicU64,
    closed_channels: AtomicU64,
    terminals: Mutex<Vec<Terminal>>,
    line: watch::Sender<Line>,
}

struct Visitor {
    mood: Arc<Mood>,
    with_a_screen: Vec<ChannelId>,
}

impl server::Handler for Visitor {
    type Error = russh::Error;

    async fn auth_publickey(
        &mut self,
        _user: &str,
        _key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.mood.refusing_channels.load(Ordering::SeqCst) {
            reply.reject(ChannelOpenFailure::ResourceShortage).await;
        } else {
            reply.accept().await;
        }
        Ok(())
    }

    async fn channel_close(
        &mut self,
        _channel: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.mood.closed_channels.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _col_width: u32,
        _row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.with_a_screen.push(channel);
        session.channel_success(channel)
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        _command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        if self.with_a_screen.contains(&channel) {
            let terminal = (channel, session.handle());
            self.mood.terminals.lock().unwrap().push(terminal);
            return Ok(());
        }
        if self.mood.hanging.load(Ordering::SeqCst) {
            return Ok(());
        }
        session.data(channel, b"done\n".to_vec())?;
        session.exit_status_request(channel, 0)?;
        session.eof(channel)?;
        session.close(channel)
    }
}

async fn relay(mut outside: TcpStream, mood: Arc<Mood>, config: Arc<server::Config>) {
    let (mut near, far) = duplex(PIPE_SIZE);
    let visitor = Visitor {
        mood: mood.clone(),
        with_a_screen: Vec::new(),
    };
    tokio::spawn(async move {
        if let Ok(session) = server::run_stream(config, far, visitor).await {
            let _ = session.await;
        }
    });
    let mut line = mood.line.subscribe();
    tokio::select! {
        _ = copy_bidirectional(&mut outside, &mut near) => {}
        _ = until(&mut line, |line| line != Line::Open) => {}
    }
    until(&mut line, |line| line == Line::Cut).await;
}

async fn until(line: &mut watch::Receiver<Line>, reached: impl Fn(Line) -> bool) {
    let _ = line.wait_for(|line| reached(*line)).await;
}

pub struct StubMachine {
    pub port: u16,
    pub host_key: String,
    mood: Arc<Mood>,
}

impl StubMachine {
    pub async fn start() -> Self {
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let host_key = key.public_key().to_openssh().unwrap();
        let mut config = server::Config::default();
        config.keys = vec![key];
        let config = Arc::new(config);
        let mood = Arc::new(Mood {
            refusing_channels: AtomicBool::new(false),
            hanging: AtomicBool::new(false),
            connections: AtomicU64::new(0),
            closed_channels: AtomicU64::new(0),
            terminals: Mutex::new(Vec::new()),
            line: watch::channel(Line::Open).0,
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = mood.clone();
        tokio::spawn(async move {
            while let Ok((outside, _)) = listener.accept().await {
                shared.connections.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(relay(outside, shared.clone(), config.clone()));
            }
        });
        Self {
            port,
            host_key,
            mood,
        }
    }

    pub fn connections(&self) -> u64 {
        self.mood.connections.load(Ordering::SeqCst)
    }

    pub async fn closed_channels(&self, expected: u64) -> u64 {
        for _ in 0..LOOKS {
            if self.mood.closed_channels.load(Ordering::SeqCst) >= expected {
                break;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        self.mood.closed_channels.load(Ordering::SeqCst)
    }

    pub fn refuse_channels(&self) {
        self.mood.refusing_channels.store(true, Ordering::SeqCst);
    }

    pub fn hang_commands(&self) {
        self.mood.hanging.store(true, Ordering::SeqCst);
    }

    pub fn freeze(&self) {
        self.mood.line.send_replace(Line::Frozen);
    }

    pub fn cut(&self) {
        self.mood.line.send_replace(Line::Cut);
    }

    async fn terminals(&self, expected: usize) -> Vec<Terminal> {
        for _ in 0..LOOKS {
            let open = self.mood.terminals.lock().unwrap().clone();
            if open.len() >= expected {
                return open;
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        panic!("the terminals never reached the machine");
    }

    pub async fn say_on_terminals(&self, expected: usize, text: &[u8]) {
        for (channel, handle) in self.terminals(expected).await {
            let _ = handle.data(channel, text.to_vec()).await;
        }
    }

    pub async fn end_terminals(&self, expected: usize) {
        for (channel, handle) in self.terminals(expected).await {
            let _ = handle.exit_status_request(channel, 0).await;
            let _ = handle.close(channel).await;
        }
        self.mood.terminals.lock().unwrap().clear();
    }
}
