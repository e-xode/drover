use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("no device key has been created yet")]
    KeyMissing,
    #[error("the device key is locked")]
    KeyLocked,
    #[error("a device key already exists")]
    KeyExists,
    #[error("wrong passphrase")]
    BadPassphrase,
    #[error("the passphrase must have at least {0} characters")]
    PassphraseTooShort(usize),
    #[error("key storage failed: {0}")]
    KeyStore(String),
    #[error("invalid name: {0}")]
    InvalidName(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("unknown machine")]
    MachineNotFound,
    #[error("machine unreachable: {0}")]
    Unreachable(String),
    #[error("the machine did not answer in time")]
    Timeout,
    #[error("the host key of the machine has changed (now {0})")]
    HostKeyChanged(String),
    #[error("the machine refused the device key")]
    AuthFailed,
    #[error("tmux is not installed on the machine")]
    TmuxMissing,
    #[error("directory not found on the machine: {0}")]
    DirectoryMissing(String),
    #[error("remote command failed: {0}")]
    RemoteCommand(String),
    #[error("unknown terminal")]
    TerminalNotFound,
    #[error("storage error: {0}")]
    Io(String),
    #[error("ssh error: {0}")]
    Ssh(String),
}

impl CoreError {
    pub fn code(&self) -> &'static str {
        match self {
            CoreError::KeyMissing => "key_missing",
            CoreError::KeyLocked => "key_locked",
            CoreError::KeyExists => "key_exists",
            CoreError::BadPassphrase => "bad_passphrase",
            CoreError::PassphraseTooShort(_) => "passphrase_too_short",
            CoreError::KeyStore(_) => "key_store",
            CoreError::InvalidName(_) => "invalid_name",
            CoreError::InvalidInput(_) => "invalid_input",
            CoreError::MachineNotFound => "machine_not_found",
            CoreError::Unreachable(_) => "unreachable",
            CoreError::Timeout => "timeout",
            CoreError::HostKeyChanged(_) => "host_key_changed",
            CoreError::AuthFailed => "auth_failed",
            CoreError::TmuxMissing => "tmux_missing",
            CoreError::DirectoryMissing(_) => "directory_missing",
            CoreError::RemoteCommand(_) => "remote_command",
            CoreError::TerminalNotFound => "terminal_not_found",
            CoreError::Io(_) => "io",
            CoreError::Ssh(_) => "ssh",
        }
    }
}

impl Serialize for CoreError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("CoreError", 2)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        state.end()
    }
}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        CoreError::Io(err.to_string())
    }
}

impl From<russh::Error> for CoreError {
    fn from(err: russh::Error) -> Self {
        CoreError::Ssh(err.to_string())
    }
}

impl From<russh::keys::ssh_key::Error> for CoreError {
    fn from(err: russh::keys::ssh_key::Error) -> Self {
        CoreError::KeyStore(err.to_string())
    }
}
