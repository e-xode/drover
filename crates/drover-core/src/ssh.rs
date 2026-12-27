use crate::error::CoreError;
use crate::keys::fingerprint_of;
use russh::client::{self, Handle, Msg};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Disconnect};
use serde::Serialize;
use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(90);
const KEEPALIVE: Duration = Duration::from_secs(20);
const TERMINAL_TYPE: &str = "xterm-256color";
const MAX_EXEC_OUTPUT: usize = 1024 * 1024;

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

struct Verifier {
    expected: Option<PublicKey>,
    seen: Arc<Mutex<Option<PublicKey>>>,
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

async fn handshake(
    host: &str,
    port: u16,
    expected: Option<PublicKey>,
) -> (Result<Handle<Verifier>, CoreError>, Option<PublicKey>) {
    let seen = Arc::new(Mutex::new(None));
    let verifier = Verifier {
        expected: expected.clone(),
        seen: seen.clone(),
    };
    let attempt = tokio::time::timeout(
        CONNECT_TIMEOUT,
        client::connect(client_config(expected.as_ref()), (host, port), verifier),
    )
    .await;
    let presented = seen.lock().ok().and_then(|guard| guard.clone());
    let result = match attempt {
        Err(_) => Err(CoreError::Timeout),
        Ok(Ok(handle)) => Ok(handle),
        Ok(Err(err)) => Err(CoreError::Unreachable(err.to_string())),
    };
    (result, presented)
}

pub async fn probe_host_key(host: &str, port: u16) -> Result<HostKeyInfo, CoreError> {
    let (result, presented) = handshake(host, port, None).await;
    match presented {
        Some(key) => HostKeyInfo::from_public_key(&key),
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
}

impl Connection {
    pub async fn open(
        host: &str,
        port: u16,
        user: &str,
        expected_host_key: &PublicKey,
        device_key: Arc<PrivateKey>,
    ) -> Result<Self, CoreError> {
        let (result, presented) = handshake(host, port, Some(expected_host_key.clone())).await;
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
        if !outcome.success() {
            return Err(CoreError::AuthFailed);
        }
        Ok(Self { handle })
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
