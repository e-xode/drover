use crate::error::CoreError;
use crate::keys::fingerprint_of;
use crate::passwords::Password;
use russh::client::{self, DisconnectReason, Handle, Msg, RemoteDisconnectInfo};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect, MethodKind, MethodSet};
use serde::Serialize;
use std::borrow::Cow;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::watch;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const PASSWORD_TIMEOUT: Duration = Duration::from_secs(30);
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(90);
const PING_TIMEOUT: Duration = Duration::from_secs(10);
const WAKE_PATIENCE: Duration = Duration::from_secs(3);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const KEEPALIVE: Duration = Duration::from_secs(20);
const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(2);
const ANNOUNCE_POLL: Duration = Duration::from_millis(20);
const ANNOUNCE_LIMIT: usize = 512;
const WINDOWS_SERVER: &[u8] = b"OpenSSH_for_Windows";
const TERMINAL_TYPE: &str = "xterm-256color";
const MAX_EXEC_OUTPUT: usize = 1024 * 1024;
const OPENSSH_TOO_MANY_FAILURES: &str = "Too many authentication failures";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostKeyInfo {
    pub algorithm: String,
    pub fingerprint: String,
    pub public_key: String,
}

impl HostKeyInfo {
    pub fn from_public_key(key: &PublicKey) -> Result<Self, CoreError> {
        Ok(Self {
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint_of(key),
            public_key: key.to_openssh()?,
        })
    }
}

pub fn parse_host_key(line: &str) -> Result<PublicKey, CoreError> {
    PublicKey::from_openssh(line.trim()).map_err(|_| CoreError::InvalidInput("hostKey".to_string()))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    #[serde(flatten)]
    pub host_key: HostKeyInfo,
    pub check_command: &'static str,
    pub windows: bool,
    pub windows_engine: bool,
}

fn check_command(algorithm: &Algorithm, windows: bool) -> &'static str {
    match (algorithm, windows) {
        (Algorithm::Ecdsa { .. }, false) => "ssh-keygen -lf /etc/ssh/ssh_host_ecdsa_key.pub",
        (Algorithm::Rsa { .. }, false) => "ssh-keygen -lf /etc/ssh/ssh_host_rsa_key.pub",
        (_, false) => "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub",
        (Algorithm::Ecdsa { .. }, true) => {
            r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_ecdsa_key.pub"
        }
        (Algorithm::Rsa { .. }, true) => r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_rsa_key.pub",
        (_, true) => r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_ed25519_key.pub",
    }
}

async fn announces_windows(stream: &TcpStream) -> bool {
    let mut announced = [0u8; ANNOUNCE_LIMIT];
    let mut length = 0;
    let waiting = async {
        loop {
            match stream.peek(&mut announced).await {
                Ok(0) => break,
                Ok(read) => length = read,
                Err(_) => break,
            }
            if length == ANNOUNCE_LIMIT || announced[..length].contains(&b'\n') {
                break;
            }
            tokio::time::sleep(ANNOUNCE_POLL).await;
        }
    };
    let _ = tokio::time::timeout(ANNOUNCE_TIMEOUT, waiting).await;
    announced[..length]
        .windows(WINDOWS_SERVER.len())
        .any(|part| part == WINDOWS_SERVER)
}

fn ends_the_attempts(farewell: &RemoteDisconnectInfo) -> bool {
    match farewell.reason_code {
        Disconnect::NoMoreAuthMethodsAvailable => true,
        Disconnect::ProtocolError => farewell.message == OPENSSH_TOO_MANY_FAILURES,
        _ => false,
    }
}

struct Verifier {
    expected: Option<PublicKey>,
    seen: Arc<Mutex<Option<PublicKey>>>,
    dismissed: Arc<AtomicBool>,
}

impl client::Handler for Verifier {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let presented = server_key.public_key();
        let trusted = self
            .expected
            .as_ref()
            .map(|expected| expected.key_data() == presented.key_data())
            .unwrap_or(false);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(presented);
        }
        Ok(trusted)
    }

    async fn disconnected(
        &mut self,
        reason: DisconnectReason<Self::Error>,
    ) -> Result<(), Self::Error> {
        match reason {
            DisconnectReason::ReceivedDisconnect(farewell) => {
                self.dismissed
                    .store(ends_the_attempts(&farewell), Ordering::SeqCst);
                Ok(())
            }
            DisconnectReason::Error(err) => Err(err),
        }
    }
}

fn client_config(expected: Option<&PublicKey>) -> Arc<client::Config> {
    let mut config = client::Config::default();
    config.keepalive_interval = Some(KEEPALIVE);
    config.keepalive_max = 3;
    config.nodelay = true;
    if let Some(algorithm) = expected.map(|key| key.algorithm()) {
        if !matches!(algorithm, Algorithm::Rsa { .. }) {
            config.preferred.key = Cow::Owned(vec![algorithm]);
        }
    }
    Arc::new(config)
}

struct Handshake {
    result: Result<Handle<Verifier>, CoreError>,
    presented: Option<PublicKey>,
    windows: bool,
    dismissed: Arc<AtomicBool>,
}

async fn handshake(host: &str, port: u16, expected: Option<PublicKey>) -> Handshake {
    let seen = Arc::new(Mutex::new(None));
    let dismissed = Arc::new(AtomicBool::new(false));
    let verifier = Verifier {
        expected: expected.clone(),
        seen: seen.clone(),
        dismissed: dismissed.clone(),
    };
    let mut windows = false;
    let attempt = tokio::time::timeout(CONNECT_TIMEOUT, async {
        let stream = TcpStream::connect((host, port))
            .await
            .map_err(|err| CoreError::Unreachable(err.to_string()))?;
        stream.set_nodelay(true)?;
        windows = announces_windows(&stream).await;
        client::connect_stream(client_config(expected.as_ref()), stream, verifier)
            .await
            .map_err(|err| CoreError::Unreachable(err.to_string()))
    })
    .await;
    let presented = seen.lock().ok().and_then(|guard| guard.clone());
    let result = attempt.unwrap_or(Err(CoreError::Timeout));
    Handshake {
        result,
        presented,
        windows,
        dismissed,
    }
}

pub async fn probe_host_key(host: &str, port: u16) -> Result<Probe, CoreError> {
    let Handshake {
        result,
        presented,
        windows,
        ..
    } = handshake(host, port, None).await;
    match presented {
        Some(key) => Ok(Probe {
            check_command: check_command(&key.algorithm(), windows),
            host_key: HostKeyInfo::from_public_key(&key)?,
            windows,
            windows_engine: false,
        }),
        None => Err(result
            .err()
            .unwrap_or(CoreError::Unreachable("no host key".to_string()))),
    }
}

async fn authenticate(
    handle: &mut Handle<Verifier>,
    user: &str,
    key: Arc<PrivateKey>,
) -> Result<client::AuthResult, CoreError> {
    let hash = if matches!(key.algorithm(), Algorithm::Rsa { .. }) {
        handle
            .best_supported_rsa_hash()
            .await?
            .flatten()
            .or(Some(HashAlg::Sha512))
    } else {
        None
    };
    Ok(handle
        .authenticate_publickey(user, PrivateKeyWithHashAlg::new(key, hash))
        .await?)
}

pub enum Credential {
    Key(Arc<PrivateKey>),
    Password {
        password: Arc<Password>,
        sent: Arc<AtomicBool>,
    },
}

fn lost_during_authentication() -> CoreError {
    CoreError::Unreachable("the connection closed during authentication".to_string())
}

async fn sign_in_with_key(
    handle: &mut Handle<Verifier>,
    user: &str,
    key: Arc<PrivateKey>,
    dismissed: &AtomicBool,
) -> Result<(), CoreError> {
    match authenticate(handle, user, key).await? {
        client::AuthResult::Success => Ok(()),
        client::AuthResult::Failure {
            remaining_methods, ..
        } if remaining_methods.is_empty() && !dismissed.load(Ordering::SeqCst) => {
            Err(lost_during_authentication())
        }
        client::AuthResult::Failure { .. } => Err(CoreError::AuthFailed),
    }
}

struct PasswordSignIn<'a> {
    handle: &'a mut Handle<Verifier>,
    user: &'a str,
    password: &'a Password,
    sent: &'a AtomicBool,
    dismissed: &'a AtomicBool,
}

impl PasswordSignIn<'_> {
    async fn run(mut self) -> Result<(), CoreError> {
        self.sent.store(false, Ordering::SeqCst);
        let mut offered = match self.handle.authenticate_none(self.user).await? {
            client::AuthResult::Success => return Ok(()),
            client::AuthResult::Failure {
                remaining_methods, ..
            } => remaining_methods,
        };
        if offered.is_empty() {
            return Err(lost_during_authentication());
        }
        if offered.contains(&MethodKind::KeyboardInteractive) {
            match self.answer_prompts().await? {
                Some(still_offered) => offered = still_offered,
                None => return Ok(()),
            }
        }
        if !offered.contains(&MethodKind::Password) {
            return Err(CoreError::PasswordUnavailable);
        }
        self.send_as_password().await
    }

    async fn answer_prompts(&mut self) -> Result<Option<MethodSet>, CoreError> {
        let mut reply = self
            .handle
            .authenticate_keyboard_interactive_start(self.user, None)
            .await;
        loop {
            let answers = match reply {
                Ok(client::KeyboardInteractiveAuthResponse::Success) => return Ok(None),
                Ok(client::KeyboardInteractiveAuthResponse::Failure {
                    remaining_methods,
                    partial_success,
                }) => {
                    return match (self.was_sent(), partial_success) {
                        (false, _) => Ok(Some(remaining_methods)),
                        (true, true) => Err(CoreError::PasswordSecondStep),
                        (true, false) => Err(CoreError::PasswordRefused),
                    }
                }
                Ok(client::KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. }) => {
                    match prompts.as_slice() {
                        [] => Vec::new(),
                        [prompt] if !prompt.echo && !self.was_sent() => {
                            self.sent.store(true, Ordering::SeqCst);
                            vec![self.password.reveal().to_string()]
                        }
                        _ => return Err(CoreError::PasswordSecondStep),
                    }
                }
                Err(russh::Error::RecvError) => return Err(self.unanswered()),
                Err(err) => return Err(err.into()),
            };
            reply = self
                .handle
                .authenticate_keyboard_interactive_respond(answers)
                .await;
        }
    }

    async fn send_as_password(self) -> Result<(), CoreError> {
        self.sent.store(true, Ordering::SeqCst);
        let outcome = self
            .handle
            .authenticate_password(self.user, self.password.reveal())
            .await?;
        match outcome {
            client::AuthResult::Success => Ok(()),
            client::AuthResult::Failure {
                partial_success: true,
                ..
            } => Err(CoreError::PasswordSecondStep),
            client::AuthResult::Failure {
                remaining_methods, ..
            } if remaining_methods.is_empty() => Err(self.unanswered()),
            client::AuthResult::Failure { .. } => Err(CoreError::PasswordRefused),
        }
    }

    fn was_sent(&self) -> bool {
        self.sent.load(Ordering::SeqCst)
    }

    fn unanswered(&self) -> CoreError {
        if self.was_sent() && self.dismissed.load(Ordering::SeqCst) {
            CoreError::PasswordRefused
        } else {
            lost_during_authentication()
        }
    }
}

pub struct ExecOutput {
    pub status: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Silence {
    Busy,
    Dead,
}

fn judge_silence(answered: bool, heard_before: u64, heard_after: u64) -> Silence {
    if answered || heard_after != heard_before {
        Silence::Busy
    } else {
        Silence::Dead
    }
}

struct RunningCommand {
    writer: Option<ChannelWriteHalf<Msg>>,
    ended: AtomicBool,
}

impl RunningCommand {
    fn ended(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

impl Drop for RunningCommand {
    fn drop(&mut self) {
        let abandoned = !self.ended.load(Ordering::SeqCst);
        if let (true, Some(writer)) = (abandoned, self.writer.take()) {
            tokio::spawn(async move {
                let _ = tokio::time::timeout(CLOSE_TIMEOUT, writer.close()).await;
            });
        }
    }
}

async fn send_input(command: &RunningCommand, input: Option<Vec<u8>>) -> Result<(), russh::Error> {
    if let (Some(writer), Some(input)) = (command.writer.as_ref(), input) {
        writer.data_bytes(input).await?;
        writer.eof().await?;
    }
    Ok(())
}

pub(crate) struct Held<'a>(&'a AtomicU64);

impl<'a> Held<'a> {
    fn counted(holds: &'a AtomicU64) -> Self {
        holds.fetch_add(1, Ordering::SeqCst);
        Self(holds)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub struct Connection {
    handle: Handle<Verifier>,
    windows: bool,
    by_password: bool,
    heard: Arc<AtomicU64>,
    holds: AtomicU64,
    given_up: AtomicBool,
    gone: watch::Sender<bool>,
}

impl Connection {
    pub async fn open(
        host: &str,
        port: u16,
        user: &str,
        expected_host_key: &PublicKey,
        credential: Credential,
    ) -> Result<Self, CoreError> {
        let Handshake {
            result,
            presented,
            windows,
            dismissed,
        } = handshake(host, port, Some(expected_host_key.clone())).await;
        let mut handle = match result {
            Ok(handle) => handle,
            Err(err) => {
                return Err(match presented {
                    Some(key) if key.key_data() != expected_host_key.key_data() => {
                        CoreError::HostKeyChanged(fingerprint_of(&key))
                    }
                    _ => err,
                })
            }
        };
        let by_password = matches!(credential, Credential::Password { .. });
        let signed_in = match credential {
            Credential::Key(key) => {
                let signing_in = sign_in_with_key(&mut handle, user, key, &dismissed);
                tokio::time::timeout(CONNECT_TIMEOUT, signing_in).await
            }
            Credential::Password { password, sent } => {
                let signing_in = PasswordSignIn {
                    handle: &mut handle,
                    user,
                    password: &password,
                    sent: &sent,
                    dismissed: &dismissed,
                };
                tokio::time::timeout(PASSWORD_TIMEOUT, signing_in.run()).await
            }
        };
        signed_in.map_err(|_| CoreError::Timeout)??;
        Ok(Self {
            handle,
            windows,
            by_password,
            heard: Arc::new(AtomicU64::new(0)),
            holds: AtomicU64::new(0),
            given_up: AtomicBool::new(false),
            gone: watch::channel(false).0,
        })
    }

    pub fn is_windows(&self) -> bool {
        self.windows
    }

    pub(crate) fn signed_in_with_password(&self) -> bool {
        self.by_password
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed() || *self.gone.borrow()
    }

    pub fn has_terminals(&self) -> bool {
        self.gone.receiver_count() > 0
    }

    async fn answers_a_ping(&self, patience: Duration) -> bool {
        let answered = tokio::time::timeout(patience, self.handle.send_ping()).await;
        matches!(answered, Ok(Ok(()))) && !self.handle.is_closed()
    }

    pub(crate) fn hold(&self) -> Held<'_> {
        Held::counted(&self.holds)
    }

    pub(crate) fn is_held(&self) -> bool {
        self.holds.load(Ordering::SeqCst) > 0
    }

    pub(crate) fn give_up(&self) {
        self.given_up.store(true, Ordering::SeqCst);
    }

    pub(crate) fn was_given_up(&self) -> bool {
        self.given_up.load(Ordering::SeqCst)
    }

    pub async fn answers_now(&self) -> bool {
        if self.is_closed() {
            return false;
        }
        if self.is_held() {
            return true;
        }
        let heard = self.heard.load(Ordering::SeqCst);
        let answered = self.answers_a_ping(WAKE_PATIENCE).await;
        let silence = judge_silence(answered, heard, self.heard.load(Ordering::SeqCst));
        silence == Silence::Busy || (self.is_held() && !self.is_closed())
    }

    async fn after_silence(&self, patience: Duration) -> CoreError {
        let heard = self.heard.load(Ordering::SeqCst);
        let answered = self.answers_a_ping(patience).await;
        match judge_silence(answered, heard, self.heard.load(Ordering::SeqCst)) {
            Silence::Busy => CoreError::MachineBusy,
            Silence::Dead => {
                self.close().await;
                CoreError::Timeout
            }
        }
    }

    async fn within<T>(
        &self,
        limit: Duration,
        patience: Duration,
        work: impl Future<Output = Result<T, CoreError>>,
    ) -> Result<T, CoreError> {
        match tokio::time::timeout(limit, work).await {
            Ok(done) => done,
            Err(_) => Err(self.after_silence(patience).await),
        }
    }

    pub async fn exec(&self, command: &str) -> Result<ExecOutput, CoreError> {
        let work = self.exec_unbounded(command, None);
        self.within(EXEC_TIMEOUT, PING_TIMEOUT, work).await
    }

    pub async fn change(&self, command: &str) -> Result<ExecOutput, CoreError> {
        let _held = self.hold();
        self.exec(command).await
    }

    pub async fn upload(&self, command: &str, data: Vec<u8>) -> Result<ExecOutput, CoreError> {
        let _held = self.hold();
        self.exec_with_input(command, data).await
    }

    pub async fn exec_with_input(
        &self,
        command: &str,
        input: Vec<u8>,
    ) -> Result<ExecOutput, CoreError> {
        let work = self.exec_unbounded(command, Some(input));
        self.within(UPLOAD_TIMEOUT, PING_TIMEOUT, work).await
    }

    fn following(&self, reader: ChannelReadHalf) -> TerminalReader {
        TerminalReader {
            reader,
            heard: self.heard.clone(),
            gone: self.gone.subscribe(),
        }
    }

    async fn exec_unbounded(
        &self,
        command: &str,
        input: Option<Vec<u8>>,
    ) -> Result<ExecOutput, CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        let (mut reader, writer) = channel.split();
        let running = RunningCommand {
            writer: Some(writer),
            ended: AtomicBool::new(false),
        };
        let send = send_input(&running, input);
        tokio::pin!(send);
        let mut sent = false;
        let mut send_failure = None;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut status = None;
        let mut closed_by_the_machine = false;
        loop {
            tokio::select! {
                result = &mut send, if !sent => {
                    sent = true;
                    send_failure = result.err();
                }
                message = reader.wait() => {
                    match message {
                        Some(ChannelMsg::Data { data }) => stdout.extend_from_slice(&data),
                        Some(ChannelMsg::ExtendedData { data, .. }) => stderr.extend_from_slice(&data),
                        Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                        Some(ChannelMsg::Close) => closed_by_the_machine = true,
                        Some(_) => {}
                        None => break,
                    }
                    if stdout.len() + stderr.len() > MAX_EXEC_OUTPUT {
                        return Err(CoreError::RemoteCommand(
                            "the machine sent more output than expected".to_string(),
                        ));
                    }
                }
            }
        }
        running.ended();
        if status.is_none() && !closed_by_the_machine {
            return Err(CoreError::Ssh(
                "the connection closed before the command ended".to_string(),
            ));
        }
        if let (Some(failure), Some(0)) = (send_failure, status) {
            return Err(failure.into());
        }
        Ok(ExecOutput {
            status,
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }

    pub async fn open_terminal(
        &self,
        command: &str,
        cols: u32,
        rows: u32,
    ) -> Result<(TerminalWriter, TerminalReader), CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel
            .request_pty(false, TERMINAL_TYPE, cols.max(1), rows.max(1), 0, 0, &[])
            .await?;
        channel.exec(true, command).await?;
        let (reader, writer) = channel.split();
        Ok((TerminalWriter { writer }, self.following(reader)))
    }

    pub async fn open_stream(
        &self,
        command: &str,
    ) -> Result<(TerminalWriter, TerminalReader), CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        let (reader, writer) = channel.split();
        Ok((TerminalWriter { writer }, self.following(reader)))
    }

    pub async fn close(&self) {
        self.gone.send_replace(true);
        let farewell = self.handle.disconnect(Disconnect::ByApplication, "", "en");
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, farewell).await;
    }
}

pub struct TerminalWriter {
    writer: ChannelWriteHalf<Msg>,
}

impl TerminalWriter {
    pub async fn write(&self, data: Vec<u8>) -> Result<(), CoreError> {
        Ok(self.writer.data_bytes(data).await?)
    }

    pub async fn resize(&self, cols: u32, rows: u32) -> Result<(), CoreError> {
        Ok(self
            .writer
            .window_change(cols.max(1), rows.max(1), 0, 0)
            .await?)
    }

    pub async fn close(&self) {
        let _ = self.writer.close().await;
    }
}

#[derive(Debug)]
pub enum TerminalOutput {
    Data(Vec<u8>),
    Closed,
    Lost,
}

pub struct TerminalReader {
    reader: ChannelReadHalf,
    heard: Arc<AtomicU64>,
    gone: watch::Receiver<bool>,
}

async fn connection_gone(gone: &mut watch::Receiver<bool>) {
    let _ = gone.wait_for(|gone| *gone).await;
}

impl TerminalReader {
    fn relayed(&self, data: &[u8]) -> TerminalOutput {
        self.heard.fetch_add(1, Ordering::SeqCst);
        TerminalOutput::Data(data.to_vec())
    }

    pub async fn output(&mut self) -> TerminalOutput {
        loop {
            let message = tokio::select! {
                message = self.reader.wait() => message,
                _ = connection_gone(&mut self.gone) => return TerminalOutput::Lost,
            };
            match message {
                Some(ChannelMsg::Data { data }) => return self.relayed(&data),
                Some(ChannelMsg::ExtendedData { data, .. }) => return self.relayed(&data),
                Some(ChannelMsg::Close) => return TerminalOutput::Closed,
                None => return TerminalOutput::Lost,
                Some(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stub_machine::{SignIn, StubMachine, STUB_PASSWORD};
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    const SOON: Duration = Duration::from_millis(400);
    const PATIENT: Duration = Duration::from_secs(10);

    async fn opened(machine: &StubMachine) -> Connection {
        let expected = parse_host_key(&machine.host_key).unwrap();
        Connection::open(
            "127.0.0.1",
            machine.port,
            "dev",
            &expected,
            Credential::Key(Arc::new(random_key())),
        )
        .await
        .unwrap()
    }

    async fn command_within(connection: &Connection, limit: Duration) -> Result<String, CoreError> {
        let work = connection.exec_unbounded("true", None);
        let output = connection.within(limit, SOON, work).await?;
        Ok(output.stdout)
    }

    #[test]
    fn silence_means_a_dead_link_only_without_a_pong_and_without_a_terminal_byte() {
        assert_eq!(judge_silence(true, 4, 4), Silence::Busy);
        assert_eq!(judge_silence(false, 4, 5), Silence::Busy);
        assert_eq!(judge_silence(false, 4, 4), Silence::Dead);
    }

    #[tokio::test]
    async fn a_command_that_ends_in_time_is_not_judged() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        assert_eq!(
            command_within(&connection, PATIENT).await.unwrap(),
            "done\n"
        );
        assert!(!connection.is_closed());
    }

    #[tokio::test]
    async fn a_machine_that_answers_the_ping_is_busy_and_keeps_its_connection() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        let (_writer, mut reader) = connection.open_terminal("attach", 80, 24).await.unwrap();
        machine.hang_commands();

        let outcome = command_within(&connection, SOON).await;

        assert!(matches!(outcome, Err(CoreError::MachineBusy)));
        assert!(!connection.is_closed());
        machine.say_on_terminals(1, b"still here").await;
        let said = tokio::time::timeout(PATIENT, reader.output()).await;
        assert!(matches!(said, Ok(TerminalOutput::Data(data)) if data == b"still here"));
    }

    #[tokio::test]
    async fn a_command_given_up_closes_its_channel_on_the_machine() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        machine.hang_commands();

        for _ in 0..3 {
            let outcome = command_within(&connection, SOON).await;
            assert!(matches!(outcome, Err(CoreError::MachineBusy)));
        }

        assert_eq!(machine.closed_channels(3).await, 3);
        assert!(!connection.is_closed());
    }

    #[tokio::test]
    async fn a_command_cut_off_by_the_link_is_a_link_error() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        machine.hang_commands();

        let cutting = async {
            tokio::time::sleep(SOON).await;
            machine.cut();
        };
        let (outcome, ()) = tokio::join!(command_within(&connection, PATIENT), cutting);

        assert!(matches!(outcome, Err(CoreError::Ssh(_))));
    }

    #[tokio::test]
    async fn a_connection_knows_whether_a_terminal_is_open_on_it() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        assert!(!connection.has_terminals());
        let (_writer, reader) = connection.open_terminal("attach", 80, 24).await.unwrap();
        assert!(connection.has_terminals());
        drop(reader);
        assert!(!connection.has_terminals());
    }

    #[tokio::test]
    async fn a_link_asked_on_return_is_alive_only_when_it_answers() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        assert!(connection.answers_now().await);
        machine.freeze();
        assert!(!connection.answers_now().await);
    }

    #[tokio::test]
    async fn a_link_that_carries_an_upload_is_kept_until_the_upload_ends() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        machine.hang_commands();
        let mut upload = Box::pin(connection.upload("receive", b"image".to_vec()));
        assert!(tokio::time::timeout(SOON, &mut upload).await.is_err());
        machine.freeze();

        assert!(connection.answers_now().await);
        drop(upload);
        assert!(!connection.answers_now().await);
    }

    #[tokio::test]
    async fn a_request_that_waits_for_its_answer_keeps_no_silent_link() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        machine.hang_commands();
        let mut request = Box::pin(connection.exec_with_input("ask", b"list".to_vec()));
        assert!(tokio::time::timeout(SOON, &mut request).await.is_err());
        machine.freeze();

        assert!(!connection.answers_now().await);
    }

    #[tokio::test]
    async fn a_closed_link_is_not_alive_whatever_it_was_uploading() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        machine.hang_commands();
        let mut upload = Box::pin(connection.upload("receive", b"image".to_vec()));
        assert!(tokio::time::timeout(SOON, &mut upload).await.is_err());
        connection.close().await;

        assert!(!connection.answers_now().await);
    }

    #[tokio::test]
    async fn a_frozen_link_is_closed_and_its_terminals_are_lost() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        let (_writer, mut reader) = connection.open_terminal("attach", 80, 24).await.unwrap();
        machine.freeze();

        let outcome = command_within(&connection, SOON).await;

        assert!(matches!(outcome, Err(CoreError::Timeout)));
        assert!(connection.is_closed());
        let ended = tokio::time::timeout(PATIENT, reader.output()).await;
        assert!(matches!(ended, Ok(TerminalOutput::Lost)));
    }

    #[tokio::test]
    async fn a_terminal_ended_by_the_machine_is_closed_and_one_whose_link_is_cut_is_lost() {
        let machine = StubMachine::start().await;
        let connection = opened(&machine).await;
        let (_writer, mut ended) = connection.open_terminal("attach", 80, 24).await.unwrap();
        machine.end_terminals(1).await;
        let outcome = tokio::time::timeout(PATIENT, ended.output()).await;
        assert!(matches!(outcome, Ok(TerminalOutput::Closed)));

        let (_writer, mut cut) = connection.open_terminal("attach", 80, 24).await.unwrap();
        machine.cut();
        let outcome = tokio::time::timeout(PATIENT, cut.output()).await;
        assert!(matches!(outcome, Ok(TerminalOutput::Lost)));
    }

    async fn announced(banner: &'static [u8]) -> bool {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(banner).await.unwrap();
            socket
        });
        let stream = TcpStream::connect(address).await.unwrap();
        let windows = announces_windows(&stream).await;
        server.abort();
        windows
    }

    #[tokio::test]
    async fn a_windows_server_is_known_by_what_it_announces() {
        assert!(announced(b"SSH-2.0-OpenSSH_for_Windows_9.5\r\n").await);
        assert!(!announced(b"SSH-2.0-OpenSSH_9.9\r\n").await);
        assert!(!announced(b"").await);
    }

    struct Vanishing;

    impl russh::server::Handler for Vanishing {
        type Error = russh::Error;

        async fn auth_publickey_offered(
            &mut self,
            _user: &str,
            _offer: russh::server::PublicKeyOffer<'_>,
        ) -> Result<russh::server::Auth, Self::Error> {
            Err(russh::Error::Disconnect)
        }
    }

    fn random_key() -> PrivateKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
    }

    #[tokio::test]
    async fn a_connection_lost_during_authentication_is_not_a_refusal() {
        let host_key = random_key();
        let expected = host_key.public_key().clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut config = russh::server::Config::default();
        config.keys = vec![host_key];
        let config = Arc::new(config);
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let session = russh::server::run_stream(config, stream, Vanishing)
                .await
                .unwrap();
            let _ = session.await;
        });

        let credential = Credential::Key(Arc::new(random_key()));
        let outcome = Connection::open("127.0.0.1", port, "dev", &expected, credential).await;

        assert!(matches!(outcome, Err(CoreError::Unreachable(_))));
    }

    struct Attempt {
        outcome: Result<Connection, CoreError>,
        sent: bool,
    }

    impl Attempt {
        fn code(&self) -> &'static str {
            self.outcome
                .as_ref()
                .map_or_else(CoreError::code, |_| "signed_in")
        }
    }

    async fn attempt(machine: &StubMachine, typed: &str, host_key: &str) -> Attempt {
        let expected = parse_host_key(host_key).unwrap();
        let sent = Arc::new(AtomicBool::new(false));
        let credential = Credential::Password {
            password: Arc::new(Password::new(typed.to_string()).unwrap()),
            sent: sent.clone(),
        };
        let outcome =
            Connection::open("127.0.0.1", machine.port, "dev", &expected, credential).await;
        if let Err(err) = &outcome {
            assert!(!format!("{err} {err:?}").contains(typed), "{err:?}");
        }
        Attempt {
            outcome,
            sent: sent.load(Ordering::SeqCst),
        }
    }

    async fn typed_on(sign_in: SignIn, typed: &str) -> (&'static str, u64, bool) {
        let machine = StubMachine::start_signing_in(sign_in).await;
        let attempt = attempt(&machine, typed, &machine.host_key).await;
        (attempt.code(), machine.passwords_received(), attempt.sent)
    }

    const ACCEPTING: [SignIn; 5] = [
        SignIn::PasswordMethod,
        SignIn::Prompted,
        SignIn::PromptedAfterNothing,
        SignIn::BothMethods,
        SignIn::PromptWithheld,
    ];

    #[tokio::test]
    async fn a_password_signs_in_and_is_sent_once() {
        for sign_in in ACCEPTING {
            let outcome = typed_on(sign_in, STUB_PASSWORD).await;
            assert_eq!(outcome, ("signed_in", 1, true), "{sign_in:?}");
        }
    }

    #[tokio::test]
    async fn a_connection_opened_with_a_password_runs_commands() {
        let machine = StubMachine::start_signing_in(SignIn::Prompted).await;
        let attempt = attempt(&machine, STUB_PASSWORD, &machine.host_key).await;
        let connection = attempt.outcome.unwrap();
        assert_eq!(
            command_within(&connection, PATIENT).await.unwrap(),
            "done\n"
        );
    }

    #[tokio::test]
    async fn a_wrong_password_is_refused_and_not_tried_a_second_way() {
        for sign_in in ACCEPTING {
            let outcome = typed_on(sign_in, "another made-up one").await;
            assert_eq!(outcome, ("password_refused", 1, true), "{sign_in:?}");
        }
    }

    #[tokio::test]
    async fn a_second_step_is_not_answered() {
        for (sign_in, received) in [
            (SignIn::CodeAfterPassword, 1),
            (SignIn::KeyAfterPassword, 1),
            (SignIn::KeyAfterPrompt, 1),
            (SignIn::VisiblePrompt, 0),
            (SignIn::TwoPromptsAtOnce, 0),
        ] {
            let outcome = typed_on(sign_in, STUB_PASSWORD).await;
            let expected = ("password_second_step", received, received > 0);
            assert_eq!(outcome, expected, "{sign_in:?}");
        }
    }

    #[tokio::test]
    async fn a_machine_that_takes_keys_only_receives_no_password() {
        let outcome = typed_on(SignIn::KeyOnly, STUB_PASSWORD).await;
        assert_eq!(outcome, ("password_unavailable", 0, false));
    }

    #[tokio::test]
    async fn a_connection_closed_without_an_answer_is_not_a_refusal() {
        for sign_in in [SignIn::HangsUpOnPassword, SignIn::HangsUpOnAnswer] {
            let outcome = typed_on(sign_in, STUB_PASSWORD).await;
            assert_eq!(outcome, ("unreachable", 1, true), "{sign_in:?}");
        }
    }

    #[tokio::test]
    async fn a_machine_with_another_host_key_receives_no_password() {
        for sign_in in [SignIn::PasswordMethod, SignIn::Prompted] {
            let machine = StubMachine::start_signing_in(sign_in).await;
            let trusted = random_key().public_key().to_openssh().unwrap();

            let attempt = attempt(&machine, STUB_PASSWORD, &trusted).await;

            assert_eq!(attempt.code(), "host_key_changed");
            assert!(!attempt.sent);
            assert_eq!(machine.passwords_received(), 0);
        }
    }

    fn farewell(reason_code: Disconnect, message: &str) -> RemoteDisconnectInfo {
        RemoteDisconnectInfo {
            reason_code,
            message: message.to_string(),
            lang_tag: String::new(),
        }
    }

    #[test]
    fn only_a_farewell_about_authentication_is_a_refusal() {
        assert!(ends_the_attempts(&farewell(
            Disconnect::ProtocolError,
            "Too many authentication failures"
        )));
        assert!(ends_the_attempts(&farewell(
            Disconnect::NoMoreAuthMethodsAvailable,
            ""
        )));
        for (reason_code, message) in [
            (Disconnect::TooManyConnections, "Too many connections"),
            (
                Disconnect::ServiceNotAvailable,
                "Too many authentication failures",
            ),
            (Disconnect::ByApplication, "the server is shutting down"),
            (Disconnect::ProtocolError, "Packet corrupt"),
            (Disconnect::HostNotAllowedToConnect, ""),
        ] {
            assert!(!ends_the_attempts(&farewell(reason_code, message)));
        }
    }

    #[test]
    fn the_command_to_run_reads_the_presented_type_of_key() {
        let rsa = Algorithm::Rsa { hash: None };
        assert!(check_command(&Algorithm::Ed25519, false).ends_with("ssh_host_ed25519_key.pub"));
        assert!(check_command(&rsa, false).ends_with("ssh_host_rsa_key.pub"));
        assert_eq!(
            check_command(&Algorithm::Ed25519, true),
            r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_ed25519_key.pub"
        );
        assert_eq!(
            check_command(&rsa, true),
            r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_rsa_key.pub"
        );
        for windows in [false, true] {
            let command = check_command(&Algorithm::Ed25519, windows);
            assert!(command.starts_with("ssh-keygen -lf "));
            assert_eq!(command.contains("/etc/ssh/"), !windows);
        }
    }
}
