use crate::failure::Failure;
use crate::names::TabKind;
use crate::protocol::Size;
use crate::windows_text::{command_line, word_past_scripts, Search};
use drover_winsys::{open, Host, Terminal};
use std::env;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const STALE_VARIABLES: [&str; 4] = ["SSH_AUTH_SOCK", "SSH_CLIENT", "SSH_CONNECTION", "SSH_TTY"];
const SHELL_OPTIONS: [&str; 1] = ["-NoLogo"];
const NEWER_SHELL: [&str; 3] = ["PowerShell", "7", "pwsh.exe"];
const SEARCH_VARIABLE: &str = "PATH";
const ENDINGS_VARIABLE: &str = "PATHEXT";
const SYSTEM_SHELL: [&str; 4] = ["System32", "WindowsPowerShell", "v1.0", "powershell.exe"];
const HOST_LIBRARY: &str = "conpty.dll";
const HOST_PROGRAM: &str = "OpenConsole.exe";

static HOST: OnceLock<Option<Host>> = OnceLock::new();

fn host_beside_the_engine() -> Option<PathBuf> {
    let program = env::current_exe().ok()?;
    let folder = program.parent()?;
    let library = folder.join(HOST_LIBRARY);
    let complete =
        library.is_absolute() && library.is_file() && folder.join(HOST_PROGRAM).is_file();
    complete.then_some(library)
}

fn console_host() -> Result<Option<Host>, Failure> {
    if let Some(host) = HOST.get() {
        return Ok(*host);
    }
    let loaded = match host_beside_the_engine() {
        Some(library) => Some(Host::load(&library)?),
        None => None,
    };
    Ok(*HOST.get_or_init(|| loaded))
}

fn under(variable: &str, parts: &[&str]) -> Option<PathBuf> {
    let root = PathBuf::from(env::var_os(variable)?);
    let program = parts.iter().fold(root, |path, part| path.join(part));
    (program.is_absolute() && program.is_file()).then_some(program)
}

pub fn shell_program() -> Result<PathBuf, Failure> {
    under("ProgramFiles", &NEWER_SHELL)
        .or_else(|| under("SystemRoot", &SYSTEM_SHELL))
        .ok_or(Failure::Io(ErrorKind::NotFound))
}

fn stale(name: &OsString) -> bool {
    STALE_VARIABLES
        .iter()
        .any(|stale| name.eq_ignore_ascii_case(stale))
}

fn environment() -> Vec<(OsString, OsString)> {
    env::vars_os().filter(|(name, _)| !stale(name)).collect()
}

fn variable(name: &str) -> String {
    env::var_os(name)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn launch_word(kind: TabKind, directory: &Path) -> Option<&'static str> {
    let (word, batch) = kind.launch_word().zip(kind.batch_word())?;
    let is_file = |file: &str| Path::new(file).is_file();
    let (path, extensions) = (variable(SEARCH_VARIABLE), variable(ENDINGS_VARIABLE));
    let search = Search {
        path: &path,
        extensions: &extensions,
        directory: directory.to_str().unwrap_or_default(),
    };
    Some(word_past_scripts(word, batch, &search, &is_file))
}

pub fn start_shell(directory: &Path, size: Size) -> Result<Terminal, Failure> {
    let program = shell_program()?;
    let command = program
        .to_str()
        .and_then(|program| command_line(program, &SHELL_OPTIONS))
        .ok_or(Failure::Io(ErrorKind::InvalidInput))?;
    Ok(open(
        &command,
        directory,
        &environment(),
        size.cols,
        size.rows,
        console_host()?,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_is_a_powershell_of_this_system() {
        let program = shell_program().unwrap();
        assert!(program.is_absolute() && program.is_file());
        let name = program
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_lowercase();
        assert!(name == "pwsh.exe" || name == "powershell.exe", "{name}");
    }

    #[test]
    fn only_an_agent_is_started_by_a_word() {
        let directory = env::temp_dir();
        assert_eq!(launch_word(TabKind::Bash, &directory), None);
        let claude = launch_word(TabKind::Claude, &directory).unwrap();
        assert!(claude == "claude" || claude == "claude.cmd", "{claude}");
        let opencode = launch_word(TabKind::Opencode, &directory).unwrap();
        assert!(
            opencode == "opencode" || opencode == "opencode.cmd",
            "{opencode}"
        );
    }

    #[test]
    fn what_the_connection_left_is_not_given_to_a_tab() {
        assert!(stale(&OsString::from("SSH_CLIENT")));
        assert!(stale(&OsString::from("ssh_connection")));
        assert!(!stale(&OsString::from("PATH")));
        assert!(!stale(&OsString::from("SSH_CLIENT_EXTRA")));
    }
}
