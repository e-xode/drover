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
    #[error("the key file cannot be read")]
    KeyFileUnreadable,
    #[error("this key format or type is not supported")]
    KeyFileUnsupported,
    #[error("the key file is protected by a passphrase")]
    KeyFileLocked,
    #[error("the key is too large for the system keychain")]
    KeyTooLarge,
    #[error("the keys kept under the lock of this device were erased")]
    KeysErased,
    #[error("the lock of this device opens its keys with its code only")]
    KeyNeedsCode,
    #[error("key storage failed: {0}")]
    KeyStore(String),
    #[error("invalid name: {0}")]
    InvalidName(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("the key of this machine is not in Drover")]
    KeyUnknown,
    #[error("invalid configuration file {0}")]
    ConfigInvalid(String),
    #[error("the host key of the machine has not been verified yet")]
    HostKeyUnknown,
    #[error("this is not a PNG, JPEG, GIF or WebP image")]
    ImageUnsupported,
    #[error("the image is larger than 10 MB")]
    ImageTooLarge,
    #[error("unknown machine")]
    MachineNotFound,
    #[error("machine unreachable: {0}")]
    Unreachable(String),
    #[error("the machine did not answer in time")]
    Timeout,
    #[error("the machine is slow to answer")]
    MachineBusy,
    #[error("the host key of the machine has changed (now {0})")]
    HostKeyChanged(String),
    #[error("the machine refused the device key")]
    AuthFailed,
    #[error("no password is held for this machine")]
    PasswordNeeded,
    #[error("the machine refused the password")]
    PasswordRefused,
    #[error("the machine does not accept passwords")]
    PasswordUnavailable,
    #[error("the machine asks for a second sign-in step besides the password")]
    PasswordSecondStep,
    #[error("the password of this account has expired")]
    PasswordExpired,
    #[error("the password could not be stored or read")]
    PasswordStore,
    #[error("tmux is not installed on the machine")]
    TmuxMissing,
    #[error("this is a Windows machine: Drover cannot open sessions on it yet")]
    WindowsMachine,
    #[error("directory not found on the machine: {0}")]
    DirectoryMissing(String),
    #[error("remote command failed: {0}")]
    RemoteCommand(String),
    #[error("a session already has this name")]
    SessionExists,
    #[error("this build of Drover does not carry its session engine")]
    EngineNotBundled,
    #[error("the session engine of Drover does not run on this kind of machine")]
    EngineUnsupported,
    #[error("the session engine was not installed: {0}")]
    EngineInstallFailed(String),
    #[error("the session engine on the machine is not one this version of Drover can drive")]
    EngineVersion,
    #[error("the session engine on the machine cannot run there")]
    EngineUnusable,
    #[error("the session engine refuses its runtime directory on the machine")]
    EngineUnsafe,
    #[error("the session engine on the machine does not answer")]
    EngineUnreachable,
    #[error("the session engine could not save the list of sessions")]
    EngineListUnsaved,
    #[error("the session engine is not installed on the machine")]
    EngineRequired,
    #[error("the session engine runs on the machine but its file is gone")]
    EngineLost,
    #[error("the session engine cannot outlive the program that starts it on this machine")]
    EngineConfined,
    #[error("the session engine could not give up its administrator rights")]
    EngineNotLowered,
    #[error("the session engine on the machine cannot give replies")]
    ReplyEngine,
    #[error("the session engine still running on the machine is older than the installed one")]
    ReplyRestart,
    #[error("this tab is not a tab of the session engine")]
    ReplyTmux,
    #[error("this device has no speech service")]
    DictationUnavailable,
    #[error("the speech service did not answer")]
    DictationFailed,
    #[error("nothing was heard")]
    DictationNothing,
    #[error("the microphone was refused")]
    DictationDenied,
    #[error("this is not the address of a voice service")]
    VoiceAddress,
    #[error("no key has been saved for the voice service")]
    VoiceKeyMissing,
    #[error("the voice service refused the key")]
    VoiceKeyRefused,
    #[error("the voice service is not called for now: it refused the key several times")]
    VoicePaused,
    #[error("the voice service cannot be reached")]
    VoiceUnreachable,
    #[error("the voice service gave no text")]
    VoiceFailed,
    #[error("the voice service refuses a recording this long")]
    VoiceTooLong,
    #[error("the voice service gave a sound that is too long")]
    SpeechTooLong,
    #[error("the microphone cannot be used")]
    MicrophoneUnavailable,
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
            CoreError::KeyFileUnreadable => "key_file_unreadable",
            CoreError::KeyFileUnsupported => "key_file_unsupported",
            CoreError::KeyFileLocked => "key_file_locked",
            CoreError::KeyTooLarge => "key_too_large",
            CoreError::KeysErased => "keys_erased",
            CoreError::KeyNeedsCode => "key_needs_code",
            CoreError::KeyStore(_) => "key_store",
            CoreError::InvalidName(_) => "invalid_name",
            CoreError::InvalidInput(_) => "invalid_input",
            CoreError::KeyUnknown => "key_unknown",
            CoreError::ConfigInvalid(_) => "config_invalid",
            CoreError::HostKeyUnknown => "host_key_unknown",
            CoreError::ImageUnsupported => "image_unsupported",
            CoreError::ImageTooLarge => "image_too_large",
            CoreError::MachineNotFound => "machine_not_found",
            CoreError::Unreachable(_) => "unreachable",
            CoreError::Timeout => "timeout",
            CoreError::MachineBusy => "machine_busy",
            CoreError::HostKeyChanged(_) => "host_key_changed",
            CoreError::AuthFailed => "auth_failed",
            CoreError::PasswordNeeded => "password_needed",
            CoreError::PasswordRefused => "password_refused",
            CoreError::PasswordUnavailable => "password_unavailable",
            CoreError::PasswordSecondStep => "password_second_step",
            CoreError::PasswordExpired => "password_expired",
            CoreError::PasswordStore => "password_store",
            CoreError::TmuxMissing => "tmux_missing",
            CoreError::WindowsMachine => "windows_machine",
            CoreError::DirectoryMissing(_) => "directory_missing",
            CoreError::RemoteCommand(_) => "remote_command",
            CoreError::SessionExists => "session_exists",
            CoreError::EngineNotBundled => "engine_not_bundled",
            CoreError::EngineUnsupported => "engine_unsupported",
            CoreError::EngineInstallFailed(_) => "engine_install_failed",
            CoreError::EngineVersion => "engine_version",
            CoreError::EngineUnusable => "engine_unusable",
            CoreError::EngineUnsafe => "engine_unsafe",
            CoreError::EngineUnreachable => "engine_unreachable",
            CoreError::EngineListUnsaved => "engine_list_unsaved",
            CoreError::EngineRequired => "engine_required",
            CoreError::EngineLost => "engine_lost",
            CoreError::EngineConfined => "engine_confined",
            CoreError::EngineNotLowered => "engine_not_lowered",
            CoreError::ReplyEngine => "reply_engine",
            CoreError::ReplyRestart => "reply_restart",
            CoreError::ReplyTmux => "reply_tmux",
            CoreError::DictationUnavailable => "dictation_unavailable",
            CoreError::DictationFailed => "dictation_failed",
            CoreError::DictationNothing => "dictation_nothing",
            CoreError::DictationDenied => "dictation_denied",
            CoreError::VoiceAddress => "voice_address",
            CoreError::VoiceKeyMissing => "voice_key_missing",
            CoreError::VoiceKeyRefused => "voice_key_refused",
            CoreError::VoicePaused => "voice_paused",
            CoreError::VoiceUnreachable => "voice_unreachable",
            CoreError::VoiceFailed => "voice_failed",
            CoreError::VoiceTooLong => "voice_too_long",
            CoreError::SpeechTooLong => "speech_long",
            CoreError::MicrophoneUnavailable => "microphone_unavailable",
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
