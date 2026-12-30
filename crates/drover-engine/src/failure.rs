use std::fmt;
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Usage,
    InvalidName,
    InvalidInput,
    UnknownTab,
    NameTaken,
    NoDirectory,
    TooManyTabs,
    UnsafeRuntime,
    NotATerminal,
    NotRunning,
    Unreachable,
    Protocol,
    Confined,
    HookTaken,
    HookUnsupported,
    NoAgent,
    ListNotSaved,
    NotLowered,
    Io(io::ErrorKind),
}

const CODES: [(Failure, &str); 18] = [
    (Failure::Usage, "usage"),
    (Failure::InvalidName, "invalid_name"),
    (Failure::InvalidInput, "invalid_input"),
    (Failure::UnknownTab, "unknown_tab"),
    (Failure::NameTaken, "name_taken"),
    (Failure::NoDirectory, "no_directory"),
    (Failure::TooManyTabs, "too_many_tabs"),
    (Failure::UnsafeRuntime, "unsafe_runtime"),
    (Failure::NotATerminal, "not_a_terminal"),
    (Failure::NotRunning, "not_running"),
    (Failure::Unreachable, "unreachable"),
    (Failure::Protocol, "protocol"),
    (Failure::Confined, "confined"),
    (Failure::HookTaken, "hook_taken"),
    (Failure::HookUnsupported, "hook_unsupported"),
    (Failure::NoAgent, "no_agent"),
    (Failure::ListNotSaved, "list_not_saved"),
    (Failure::NotLowered, "not_lowered"),
];

impl Failure {
    pub fn code(self) -> &'static str {
        CODES
            .iter()
            .find(|(failure, _)| *failure == self)
            .map_or("io", |(_, code)| code)
    }

    pub fn from_code(code: &str) -> Self {
        CODES
            .iter()
            .find(|(_, known)| *known == code)
            .map_or(Failure::Io(io::ErrorKind::Other), |(failure, _)| *failure)
    }

    fn hung_up(self) -> bool {
        matches!(
            self,
            Failure::Io(
                io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
                    | io::ErrorKind::UnexpectedEof
            )
        )
    }

    pub fn exit_status(self) -> u8 {
        match self {
            Failure::Usage | Failure::InvalidName | Failure::InvalidInput => 2,
            Failure::UnknownTab | Failure::NotRunning => 3,
            Failure::NameTaken => 4,
            Failure::NoDirectory => 5,
            _ => 1,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Io(kind) => write!(formatter, "io: {kind}"),
            other => formatter.write_str(other.code()),
        }
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Io(error.kind())
    }
}

#[cfg(target_os = "linux")]
impl From<rustix::io::Errno> for Failure {
    fn from(error: rustix::io::Errno) -> Self {
        Failure::Io(io::Error::from(error).kind())
    }
}

pub fn past_a_leaving_daemon<T>(ask: impl Fn() -> Result<T, Failure>) -> Result<T, Failure> {
    match ask() {
        Err(failure) if failure.hung_up() => ask(),
        reply => reply,
    }
}

pub fn report(error: impl fmt::Display) {
    eprintln!("drover-engine: {error}");
}

fn closed(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset | io::ErrorKind::NotConnected
    )
}

#[cfg(target_os = "linux")]
pub fn report_unless_closed(error: &io::Error) {
    if !closed(error) && error.raw_os_error() != Some(rustix::io::Errno::IO.raw_os_error()) {
        report(error);
    }
}

#[cfg(windows)]
pub fn report_unless_closed(error: &io::Error) {
    if !closed(error) {
        report(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_comes_back_as_the_same_failure() {
        for (failure, code) in CODES {
            assert_eq!(failure.code(), code);
            assert_eq!(Failure::from_code(code), failure);
        }
        assert_eq!(Failure::from_code("anything else").code(), "io");
    }
}
