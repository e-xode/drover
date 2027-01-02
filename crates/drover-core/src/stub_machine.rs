use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, ChannelOpenHandle, Msg, Response, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet, Pty, SshId};
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{copy_bidirectional, duplex};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const PIPE_SIZE: usize = 64 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(10);
const LOOKS: usize = 1000;
pub const STUB_PASSWORD: &str = "made-up password";
const EXPIRED: &[u8] =
    b"WARNING: Your password has expired.\nPassword change required but no TTY available.\n";

type Prompts = &'static [(Cow<'static, str>, bool)];

const NOTHING_ASKED: Prompts = &[];
const PASSWORD_ASKED: Prompts = &[(Cow::Borrowed("Password:"), false)];
const CODE_ASKED: Prompts = &[(Cow::Borrowed("Verification code:"), false)];
const VISIBLE_ASKED: Prompts = &[(Cow::Borrowed("Token:"), true)];
const BOTH_ASKED: Prompts = &[
    (Cow::Borrowed("Password:"), false),
    (Cow::Borrowed("Verification code:"), false),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignIn {
    KeyOnly,
    PasswordMethod,
    Prompted,
    PromptedAfterNothing,
    BothMethods,
    PromptWithheld,
    CodeAfterPassword,
    KeyAfterPassword,
    KeyAfterPrompt,
    VisiblePrompt,
    TwoPromptsAtOnce,
    HangsUpOnPassword,
    HangsUpOnAnswer,
}

impl SignIn {
    fn methods(self) -> MethodSet {
        let offered: &[MethodKind] = match self {
            SignIn::KeyOnly => &[MethodKind::PublicKey],
            SignIn::PasswordMethod | SignIn::KeyAfterPassword | SignIn::HangsUpOnPassword => {
                &[MethodKind::Password]
            }
            SignIn::BothMethods | SignIn::PromptWithheld => {
                &[MethodKind::KeyboardInteractive, MethodKind::Password]
            }
            _ => &[MethodKind::KeyboardInteractive],
        };
        MethodSet::from(offered)
    }

    fn refusal(self) -> Auth {
        Auth::Reject {
            proceed_with_methods: Some(self.methods()),
            partial_success: false,
        }
    }

    fn wanting_the_key_too(self) -> Auth {
        Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(&[MethodKind::PublicKey][..])),
            partial_success: true,
        }
    }

    fn asking(prompts: Prompts) -> Auth {
        Auth::Partial {
            name: Cow::Borrowed(""),
            instructions: Cow::Borrowed(""),
            prompts: Cow::Borrowed(prompts),
        }
    }

    fn first_question(self) -> Auth {
        match self {
            SignIn::PromptWithheld => self.refusal(),
            SignIn::PromptedAfterNothing => Self::asking(NOTHING_ASKED),
            SignIn::VisiblePrompt => Self::asking(VISIBLE_ASKED),
            SignIn::TwoPromptsAtOnce => Self::asking(BOTH_ASKED),
            _ => Self::asking(PASSWORD_ASKED),
        }
    }

    fn judge(self, answers: &[Vec<u8>]) -> Result<Auth, russh::Error> {
        let right = answers == [STUB_PASSWORD.as_bytes()];
        Ok(match self {
            SignIn::HangsUpOnAnswer => return Err(russh::Error::Disconnect),
            SignIn::PromptedAfterNothing if answers.is_empty() => Self::asking(PASSWORD_ASKED),
            SignIn::CodeAfterPassword if right => Self::asking(CODE_ASKED),
            SignIn::KeyAfterPrompt if right => self.wanting_the_key_too(),
            _ if right => Auth::Accept,
            _ => self.refusal(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    Open,
    Frozen,
    Cut,
}

type Terminal = (ChannelId, server::Handle);

struct Mood {
    sign_in: SignIn,
    passwords_received: AtomicU64,
    password_expired: AtomicBool,
    refusing_channels: AtomicBool,
    answers_left: AtomicI64,
    answer: Mutex<Vec<u8>>,
    next_answers: Mutex<VecDeque<Vec<u8>>>,
    commands: AtomicU64,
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

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.mood.passwords_received.fetch_add(1, Ordering::SeqCst);
        let sign_in = self.mood.sign_in;
        Ok(match sign_in {
            SignIn::HangsUpOnPassword => return Err(russh::Error::Disconnect),
            SignIn::KeyAfterPassword => sign_in.wanting_the_key_too(),
            _ if password == STUB_PASSWORD => Auth::Accept,
            _ => sign_in.refusal(),
        })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let sign_in = self.mood.sign_in;
        let Some(response) = response else {
            return Ok(sign_in.first_question());
        };
        let answers: Vec<Vec<u8>> = response.map(|answer| answer.to_vec()).collect();
        self.mood
            .passwords_received
            .fetch_add(answers.len() as u64, Ordering::SeqCst);
        sign_in.judge(&answers)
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
        self.mood.commands.fetch_add(1, Ordering::SeqCst);
        if self.mood.password_expired.load(Ordering::SeqCst) {
            session.extended_data(channel, 1, EXPIRED.to_vec())?;
            session.exit_status_request(channel, 1)?;
            session.eof(channel)?;
            return session.close(channel);
        }
        if self.mood.answers_left.fetch_sub(1, Ordering::SeqCst) <= 0 {
            return Ok(());
        }
        let next = self.mood.next_answers.lock().unwrap().pop_front();
        let answer = next.unwrap_or_else(|| self.mood.answer.lock().unwrap().clone());
        session.data(channel, answer)?;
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
        Self::announcing(server::Config::default(), SignIn::KeyOnly).await
    }

    pub async fn start_signing_in(sign_in: SignIn) -> Self {
        let mut config = server::Config::default();
        config.methods = sign_in.methods();
        config.auth_rejection_time = Duration::ZERO;
        config.auth_rejection_time_initial = Some(Duration::ZERO);
        Self::announcing(config, sign_in).await
    }

    pub async fn start_windows() -> Self {
        let mut config = server::Config::default();
        config.server_id = SshId::Standard("SSH-2.0-OpenSSH_for_Windows_9.5".into());
        Self::announcing(config, SignIn::KeyOnly).await
    }

    async fn announcing(mut config: server::Config, sign_in: SignIn) -> Self {
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let host_key = key.public_key().to_openssh().unwrap();
        config.keys = vec![key];
        let config = Arc::new(config);
        let mood = Arc::new(Mood {
            sign_in,
            passwords_received: AtomicU64::new(0),
            password_expired: AtomicBool::new(false),
            refusing_channels: AtomicBool::new(false),
            answers_left: AtomicI64::new(i64::MAX),
            answer: Mutex::new(b"done\n".to_vec()),
            next_answers: Mutex::new(VecDeque::new()),
            commands: AtomicU64::new(0),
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

    pub fn passwords_received(&self) -> u64 {
        self.mood.passwords_received.load(Ordering::SeqCst)
    }

    pub fn expire_password(&self) {
        self.mood.password_expired.store(true, Ordering::SeqCst);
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
        self.hang_after(0);
    }

    pub fn hang_after(&self, answers: i64) {
        self.mood.answers_left.store(answers, Ordering::SeqCst);
    }

    pub fn answer_with(&self, text: &str) {
        *self.mood.answer.lock().unwrap() = text.as_bytes().to_vec();
    }

    pub fn answer_in_turn(&self, texts: &[&str]) {
        let mut next = self.mood.next_answers.lock().unwrap();
        next.extend(texts.iter().map(|text| text.as_bytes().to_vec()));
    }

    pub fn commands(&self) -> u64 {
        self.mood.commands.load(Ordering::SeqCst)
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
