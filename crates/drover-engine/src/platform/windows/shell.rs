use crate::failure::Failure;
use crate::protocol::Size;
use crate::windows_text::command_line;
use drover_winsys::{open, Terminal};
use std::env;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const STALE_VARIABLES: [&str; 4] = ["SSH_AUTH_SOCK", "SSH_CLIENT", "SSH_CONNECTION", "SSH_TTY"];
const SHELL_OPTIONS: [&str; 1] = ["-NoLogo"];
const NEWER_SHELL: [&str; 3] = ["PowerShell", "7", "pwsh.exe"];
const SYSTEM_SHELL: [&str; 4] = ["System32", "WindowsPowerShell", "v1.0", "powershell.exe"];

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
    fn what_the_connection_left_is_not_given_to_a_tab() {
        assert!(stale(&OsString::from("SSH_CLIENT")));
        assert!(stale(&OsString::from("ssh_connection")));
        assert!(!stale(&OsString::from("PATH")));
        assert!(!stale(&OsString::from("SSH_CLIENT_EXTRA")));
    }
}
