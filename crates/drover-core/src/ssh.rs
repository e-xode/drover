use crate::error::CoreError;
use crate::keys::fingerprint_of;
use russh::client::{self, DisconnectReason, Handle, Msg, RemoteDisconnectInfo};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect};
use serde::Serialize;
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(90);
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

fn check_command(algorithm: &Algorithm) -> &'static str {
    match algorithm {
        Algorithm::Ecdsa { .. } => "ssh-keygen -lf /etc/ssh/ssh_host_ecdsa_key.pub",
        Algorithm::Rsa { .. } => "ssh-keygen -lf /etc/ssh/ssh_host_rsa_key.pub",
        _ => "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub",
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
            check_command: check_command(&key.algorithm()),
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

pub struct ExecOutput {
    pub status: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

pub struct Connection {
    handle: Handle<Verifier>,
    windows: bool,
}

impl Connection {
    pub async fn open(
        host: &str,
        port: u16,
        user: &str,
        expected_host_key: &PublicKey,
        device_key: Arc<PrivateKey>,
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
        let outcome =
            tokio::time::timeout(CONNECT_TIMEOUT, authenticate(&mut handle, user, device_key))
                .await
                .map_err(|_| CoreError::Timeout)??;
        match outcome {
            client::AuthResult::Success => {}
            client::AuthResult::Failure {
                remaining_methods, ..
            } if remaining_methods.is_empty() && !dismissed.load(Ordering::SeqCst) => {
                return Err(CoreError::Unreachable(
                    "the connection closed during authentication".to_string(),
                ));
            }
            client::AuthResult::Failure { .. } => return Err(CoreError::AuthFailed),
        }
        Ok(Self { handle, windows })
    }

    pub fn is_windows(&self) -> bool {
        self.windows
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub async fn exec(&self, command: &str) -> Result<ExecOutput, CoreError> {
        tokio::time::timeout(EXEC_TIMEOUT, self.exec_unbounded(command, None))
            .await
            .map_err(|_| CoreError::Timeout)?
    }

    pub async fn upload(&self, command: &str, data: Vec<u8>) -> Result<ExecOutput, CoreError> {
        tokio::time::timeout(UPLOAD_TIMEOUT, self.exec_unbounded(command, Some(data)))
            .await
            .map_err(|_| CoreError::Timeout)?
    }

    async fn exec_unbounded(
        &self,
        command: &str,
        input: Option<Vec<u8>>,
    ) -> Result<ExecOutput, CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        let (mut reader, writer) = channel.split();
        let send = async {
            if let Some(input) = input {
                writer.data_bytes(input).await?;
                writer.eof().await?;
            }
            Ok::<(), russh::Error>(())
        };
        tokio::pin!(send);
        let mut sent = false;
        let mut send_failure = None;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut status = None;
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
                        Some(_) => {}
                        None => break,
                    }
                    if stdout.len() + stderr.len() > MAX_EXEC_OUTPUT {
                        let _ = writer.close().await;
                        return Err(CoreError::RemoteCommand(
                            "the machine sent more output than expected".to_string(),
                        ));
                    }
                }
            }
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
    ) -> Result<(TerminalWriter, ChannelReadHalf), CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel
            .request_pty(false, TERMINAL_TYPE, cols.max(1), rows.max(1), 0, 0, &[])
            .await?;
        channel.exec(true, command).await?;
        let (reader, writer) = channel.split();
        Ok((TerminalWriter { writer }, reader))
    }

    pub async fn open_stream(
        &self,
        command: &str,
    ) -> Result<(TerminalWriter, ChannelReadHalf), CoreError> {
        let channel = self.handle.channel_open_session().await?;
        channel.exec(true, command).await?;
        let (reader, writer) = channel.split();
        Ok((TerminalWriter { writer }, reader))
    }

    pub async fn close(&self) {
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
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

pub enum TerminalOutput {
    Data(Vec<u8>),
    Closed,
}

pub async fn next_output(reader: &mut ChannelReadHalf) -> TerminalOutput {
    loop {
        match reader.wait().await {
            Some(ChannelMsg::Data { data }) => return TerminalOutput::Data(data.to_vec()),
            Some(ChannelMsg::ExtendedData { data, .. }) => {
                return TerminalOutput::Data(data.to_vec())
            }
            Some(ChannelMsg::Close) | None => return TerminalOutput::Closed,
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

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

        let outcome =
            Connection::open("127.0.0.1", port, "dev", &expected, Arc::new(random_key())).await;

        assert!(matches!(outcome, Err(CoreError::Unreachable(_))));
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
        assert!(check_command(&Algorithm::Ed25519).ends_with("ssh_host_ed25519_key.pub"));
        assert!(check_command(&Algorithm::Rsa { hash: None }).ends_with("ssh_host_rsa_key.pub"));
    }
}
