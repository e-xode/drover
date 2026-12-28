use crate::failure::Failure;
use crate::names::TOKEN_VARIABLE;
use crate::protocol::Size;
use crate::runtime::own_uid;
use rustix::fs::{Mode, OFlags};
use rustix::process::{ioctl_tiocsctty, setsid};
use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
use rustix::termios::{
    tcgetattr, tcgetwinsize, tcsetattr, tcsetwinsize, InputModes, OptionalActions, Winsize,
};
use std::env;
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub const OWN_EXECUTABLE: &str = "/proc/self/exe";
pub const SHELL_COMMAND: &str = "shell";
const FALLBACK_SHELL: &str = "/bin/sh";
const PASSWD: &str = "/etc/passwd";
const TERM: &str = "xterm-256color";
const COLORTERM: &str = "truecolor";
const AGENT_VARIABLE: &str = "SSH_AUTH_SOCK";
const CONNECTION_VARIABLES: [&str; 3] = ["SSH_CLIENT", "SSH_CONNECTION", "SSH_TTY"];
const UNKNOWN_SIZE: Size = Size { cols: 80, rows: 24 };

pub struct Terminal {
    pub master: File,
    pub tty: String,
    pub shell: Child,
}

pub fn open_pair() -> Result<(OwnedFd, OwnedFd, String), Failure> {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = rustix::fs::open(
        &*name,
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    Ok((master, slave, name.to_string_lossy().into_owned()))
}

pub fn set_size(terminal: impl AsFd, size: Size) -> Result<(), Failure> {
    let window = Winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    Ok(tcsetwinsize(terminal, window)?)
}

pub fn size_of(terminal: impl AsFd) -> Result<Size, Failure> {
    let window = tcgetwinsize(terminal)?;
    if window.ws_col == 0 || window.ws_row == 0 {
        return Ok(UNKNOWN_SIZE);
    }
    Ok(Size::bounded(
        u32::from(window.ws_col),
        u32::from(window.ws_row),
    ))
}

fn accept_utf8_input(terminal: impl AsFd) -> Result<(), Failure> {
    let mut modes = tcgetattr(&terminal)?;
    modes.input_modes |= InputModes::IUTF8;
    Ok(tcsetattr(&terminal, OptionalActions::Now, &modes)?)
}

fn stale_variables(is_set: impl Fn(&str) -> bool) -> Vec<&'static str> {
    if CONNECTION_VARIABLES.iter().any(|name| is_set(name)) {
        let mut stale = CONNECTION_VARIABLES.to_vec();
        stale.push(AGENT_VARIABLE);
        stale
    } else {
        Vec::new()
    }
}

pub fn start_shell(directory: &Path, size: Size, token: &str) -> Result<Terminal, Failure> {
    let (master, slave, tty) = open_pair()?;
    set_size(&master, size)?;
    accept_utf8_input(&slave)?;
    let mut command = Command::new(OWN_EXECUTABLE);
    for name in stale_variables(|name| env::var_os(name).is_some()) {
        command.env_remove(name);
    }
    let shell = command
        .arg(SHELL_COMMAND)
        .current_dir(directory)
        .env("TERM", TERM)
        .env("COLORTERM", COLORTERM)
        .env(TOKEN_VARIABLE, token)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .spawn()?;
    Ok(Terminal {
        master: File::from(master),
        tty,
        shell,
    })
}

pub fn passwd_shell(passwd: &str, uid: u32) -> Option<&str> {
    passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<&str>>())
        .find(|fields| fields.len() == 7 && fields[2] == uid.to_string())
        .map(|fields| fields[6])
}

fn usable(shell: &Path) -> bool {
    shell.is_absolute() && shell.is_file()
}

fn login_shell() -> PathBuf {
    let passwd = fs::read_to_string(PASSWD).unwrap_or_default();
    let listed = passwd_shell(&passwd, own_uid()).map(PathBuf::from);
    let named = env::var_os("SHELL").map(PathBuf::from);
    listed
        .into_iter()
        .chain(named)
        .find(|shell| usable(shell))
        .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL))
}

pub fn become_shell() -> io::Error {
    if let Err(error) = setsid() {
        return error.into();
    }
    if let Err(error) = ioctl_tiocsctty(io::stdin()) {
        return error.into();
    }
    let shell = login_shell();
    let name = shell
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    Command::new(&shell)
        .arg0(format!("-{}", name.unwrap_or_default()))
        .exec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD_SAMPLE: &str = "root:x:0:0:root:/root:/bin/bash\n\
        dev:x:1000:1000:Dev,,,:/home/dev:/usr/bin/zsh\n\
        broken:x:1001:1001\n\
        ten:x:10:10:ten:/home/ten:/bin/dash\n";

    #[test]
    fn the_agent_of_a_connection_is_forgotten_and_the_one_of_the_desktop_is_kept() {
        assert!(stale_variables(|name| name == AGENT_VARIABLE).is_empty());
        assert!(stale_variables(|_| false).is_empty());
        for connection in CONNECTION_VARIABLES {
            let stale = stale_variables(|name| name == connection);
            assert!(stale.contains(&AGENT_VARIABLE), "{connection}");
            assert_eq!(stale.len(), 4);
        }
    }

    #[test]
    fn the_shell_is_the_one_of_the_account() {
        assert_eq!(passwd_shell(PASSWD_SAMPLE, 1000), Some("/usr/bin/zsh"));
        assert_eq!(passwd_shell(PASSWD_SAMPLE, 0), Some("/bin/bash"));
        assert_eq!(passwd_shell(PASSWD_SAMPLE, 10), Some("/bin/dash"));
        assert_eq!(passwd_shell(PASSWD_SAMPLE, 1001), None);
        assert_eq!(passwd_shell(PASSWD_SAMPLE, 1), None);
    }

    #[test]
    fn a_shell_must_be_an_absolute_path_to_a_file() {
        assert!(usable(Path::new("/bin/sh")));
        assert!(!usable(Path::new("sh")));
        assert!(!usable(Path::new("/bin")));
        assert!(!usable(Path::new("/nonexistent/shell")));
        assert!(usable(&login_shell()));
    }

    #[test]
    fn a_terminal_without_a_size_gets_the_usual_one() {
        let (master, _slave, tty) = open_pair().unwrap();
        assert!(tty.starts_with("/dev/pts/"));
        assert_eq!(size_of(&master).unwrap(), UNKNOWN_SIZE);
        set_size(
            &master,
            Size {
                cols: 132,
                rows: 43,
            },
        )
        .unwrap();
        assert_eq!(
            size_of(&master).unwrap(),
            Size {
                cols: 132,
                rows: 43
            }
        );
    }
}
