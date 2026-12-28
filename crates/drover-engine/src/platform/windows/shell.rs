use crate::failure::{report, Failure};
use crate::names::{TabKind, TOKEN_VARIABLE};
use crate::protocol::Size;
use crate::windows_text::{
    command_line, command_line_running, session_aliases, word_past_scripts, words_behind_scripts,
    Files, Search, CONSOLE_FILES, CONSOLE_LIBRARY, SHIM_MAX,
};
use drover_winsys::{open, Host, Terminal};
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const STALE_VARIABLES: [&str; 5] = [
    "SSH_AUTH_SOCK",
    "SSH_CLIENT",
    "SSH_CONNECTION",
    "SSH_TTY",
    TOKEN_VARIABLE,
];
const SHELL_OPTIONS: [&str; 1] = ["-NoLogo"];
const ALIASING_OPTIONS: [&str; 3] = ["-NoLogo", "-NoExit", "-Command"];
const NEWER_SHELL: [&str; 3] = ["PowerShell", "7", "pwsh.exe"];
const SEARCH_VARIABLE: &str = "PATH";
const ENDINGS_VARIABLE: &str = "PATHEXT";
const SYSTEM_SHELL: [&str; 4] = ["System32", "WindowsPowerShell", "v1.0", "powershell.exe"];

static HOST: OnceLock<Option<Host>> = OnceLock::new();

fn digest_of(file: &Path) -> Option<String> {
    let digest = Sha256::digest(fs::read(file).ok()?);
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn pinned_library_in(folder: &Path) -> Option<PathBuf> {
    let pinned =
        |(name, digest): &(&str, &str)| digest_of(&folder.join(name)).as_deref() == Some(*digest);
    let library = folder.join(CONSOLE_LIBRARY);
    (library.is_absolute() && CONSOLE_FILES.iter().all(pinned)).then_some(library)
}

fn loaded(library: &Path) -> Option<Host> {
    match Host::load(library) {
        Ok(host) => Some(host),
        Err(error) => {
            report(error);
            None
        }
    }
}

fn console_host() -> Option<Host> {
    *HOST.get_or_init(|| {
        let program = env::current_exe().ok()?;
        loaded(&pinned_library_in(program.parent()?)?)
    })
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

fn is_file(file: &str) -> bool {
    Path::new(file).is_file()
}

fn small_text_of(file: &str) -> Option<String> {
    let mut text = String::new();
    let opened = fs::File::open(file).ok()?;
    let read = opened.take(SHIM_MAX + 1).read_to_string(&mut text).ok()?;
    u64::try_from(read)
        .is_ok_and(|read| read <= SHIM_MAX)
        .then_some(text)
}

const FILES: Files<'static> = Files {
    is_file: &is_file,
    text_of: &small_text_of,
};

pub fn launch_word(kind: TabKind, directory: &Path) -> Option<&'static str> {
    let (word, batch) = kind.launch_word().zip(kind.batch_word())?;
    let (path, extensions) = (variable(SEARCH_VARIABLE), variable(ENDINGS_VARIABLE));
    let search = Search {
        path: &path,
        extensions: &extensions,
        directory: directory.to_str().unwrap_or_default(),
    };
    Some(word_past_scripts(word, batch, &search, &FILES))
}

fn held(environment: &[(OsString, OsString)], name: &str) -> String {
    environment
        .iter()
        .find(|(held, _)| held.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn aliases(environment: &[(OsString, OsString)]) -> Option<String> {
    let path = held(environment, SEARCH_VARIABLE);
    let extensions = held(environment, ENDINGS_VARIABLE);
    session_aliases(&words_behind_scripts(&path, &extensions, &FILES))
}

fn shell_command(program: &str, aliases: Option<&str>) -> Option<String> {
    match aliases {
        Some(script) => command_line_running(program, &ALIASING_OPTIONS, script),
        None => command_line(program, &SHELL_OPTIONS),
    }
}

fn shell_in(
    program: &Path,
    directory: &Path,
    environment: &[(OsString, OsString)],
    size: Size,
) -> Result<Terminal, Failure> {
    shell_aliasing(
        program,
        directory,
        environment,
        size,
        aliases(environment).as_deref(),
    )
}

fn shell_aliasing(
    program: &Path,
    directory: &Path,
    environment: &[(OsString, OsString)],
    size: Size,
    aliases: Option<&str>,
) -> Result<Terminal, Failure> {
    let command = program
        .to_str()
        .and_then(|program| shell_command(program, aliases))
        .ok_or(Failure::Io(ErrorKind::InvalidInput))?;
    Ok(open(
        &command,
        directory,
        environment,
        size.cols,
        size.rows,
        console_host(),
    )?)
}

fn environment_of(token: &str) -> Vec<(OsString, OsString)> {
    let mut kept = environment();
    kept.push((TOKEN_VARIABLE.into(), token.into()));
    kept
}

pub fn start_shell(directory: &Path, size: Size, token: &str) -> Result<Terminal, Failure> {
    shell_in(&shell_program()?, directory, &environment_of(token), size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::{Duration, Instant};

    const PATIENCE: Duration = Duration::from_secs(90);
    const WIDE: Size = Size {
        cols: 200,
        rows: 50,
    };
    const TYPED_AGENTS: [&str; 3] = ["claude", "opencode", "opencode2"];
    const POLICY_VARIABLE: &str = "PSExecutionPolicyPreference";
    const REPLACED_VARIABLES: [&str; 3] = [SEARCH_VARIABLE, POLICY_VARIABLE, "PSModulePath"];
    const EDITION: (&str, &str) = (
        "Write-Output (\"shell-\" + $PSVersionTable.PSVersion.Major + \"-\" + $PSVersionTable.PSEdition)",
        "shell-5-Desktop",
    );
    const NO_ALIAS: (&str, &str) = (
        "Write-Output (\"aliases-\" + @(Get-Alias -Name claude, opencode, opencode2 -ErrorAction Ignore).Count)",
        "aliases-0",
    );

    fn installed_as_scripts(folder: &Path, with_runtime: bool) {
        fs::create_dir_all(folder).unwrap();
        for word in TYPED_AGENTS {
            let script = format!("Write-Output (\"{word}-script-\" + (40 + 2))\r\n");
            fs::write(folder.join(format!("{word}.ps1")), script).unwrap();
            let batch = format!("@echo off\r\nset /a sum=40+2\r\necho {word}-batch-%sum%-%~1\r\n");
            fs::write(folder.join(format!("{word}.cmd")), batch).unwrap();
        }
        if with_runtime {
            fs::write(folder.join("node.exe"), b"not a program").unwrap();
        }
    }

    const SHOWN: (&str, &str) = (
        "$env:DROVER_SHOWN = \"program-\" + (40 + 2); Write-Output (\"set-\" + $env:DROVER_SHOWN.Length)",
        "set-10",
    );

    fn shim_text(command: &str) -> String {
        let opening = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n";
        format!("{opening}{command}\r\n")
    }

    fn installed_by_npm(folder: &Path, word: &str, command: &str, with_program: bool) {
        let program = folder.join("node_modules").join("@agent").join("bin");
        fs::create_dir_all(&program).unwrap();
        let script = format!("Write-Output (\"{word}-script-\" + (40 + 2))\r\n");
        fs::write(folder.join(format!("{word}.ps1")), script).unwrap();
        fs::write(folder.join(format!("{word}.cmd")), shim_text(command)).unwrap();
        if with_program {
            let interpreter = env::var_os("ComSpec").unwrap();
            fs::copy(interpreter, program.join(format!("{word}.exe"))).unwrap();
        }
    }

    fn one_program(word: &str) -> String {
        format!("\"%dp0%\\node_modules\\@agent\\bin\\{word}.exe\"   %*")
    }

    #[test]
    fn windows_powershell_5_runs_a_typed_agent_whose_batch_file_runs_one_program_of_its_folder() {
        let home = tempfile::tempdir().unwrap();
        let programs = home.path().join("it's here");
        for word in TYPED_AGENTS {
            installed_by_npm(&programs, word, &one_program(word), true);
        }
        let text = shown_by_windows_powershell(
            &programs,
            "Restricted",
            &[
                SHOWN,
                (
                    "Write-Output (\"kept-\" + ($null -eq $text) + ($null -eq $program))",
                    "kept-TrueTrue",
                ),
                (
                    "claude /d /c echo claude-%DROVER_SHOWN%-given",
                    "claude-program-42-given",
                ),
                (
                    "opencode /d /c echo opencode-%DROVER_SHOWN%-given",
                    "opencode-program-42-given",
                ),
                (
                    "opencode2 /d /c echo opencode2-%DROVER_SHOWN%-given",
                    "opencode2-program-42-given",
                ),
                (
                    "Write-Output (\"by-\" + (Get-Alias -Name claude).Description)",
                    "by-Drover",
                ),
                (
                    "Write-Output (\"policy-\" + (Get-ExecutionPolicy))",
                    "policy-Restricted",
                ),
            ],
        );
        assert!(!text.contains("-script-42"), "{text:?}");
    }

    #[test]
    fn windows_powershell_5_is_given_no_alias_for_a_batch_file_of_another_shape() {
        let refused = (
            "Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)",
            "refused-UnauthorizedAccess",
        );
        let alone = [
            NO_ALIAS,
            SHOWN,
            ("claude /d /c echo claude-%DROVER_SHOWN%-given", ""),
            refused,
        ];
        let astray = "\"%dp0%\\node_modules\\..\\node_modules\\@agent\\bin\\claude.exe\"   %*";
        let second = format!("{} & node", one_program("claude"));
        let named = "claude.exe %*";
        for (command, with_program) in [
            (one_program("claude").as_str(), false),
            (astray, true),
            (second.as_str(), true),
            (named, true),
        ] {
            let home = tempfile::tempdir().unwrap();
            installed_by_npm(home.path(), "claude", command, with_program);
            let text = shown_by_windows_powershell(home.path(), "Restricted", &alone);
            assert!(!text.contains("claude-program-42"), "{command}: {text:?}");
        }
    }

    #[test]
    fn powershell_itself_refuses_a_batch_file_it_does_not_read_as_the_engine_does() {
        let refused = (
            "Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)",
            "refused-UnauthorizedAccess",
        );
        let typed = ("claude /d /c echo claude-%DROVER_SHOWN%-given", "");
        let alone = [NO_ALIAS, SHOWN, typed, refused];
        let aliased = [
            SHOWN,
            (
                "claude /d /c echo claude-%DROVER_SHOWN%-given",
                "claude-program-42-given",
            ),
        ];
        let script = session_aliases(&["claude"]).unwrap();
        let shells = [
            under("SystemRoot", &SYSTEM_SHELL),
            under("ProgramFiles", &NEWER_SHELL),
        ];
        for shell in shells.iter().flatten() {
            let second = format!("{} & node", one_program("claude"));
            for (mark, command, with_program) in [
                ("\u{feff}", one_program("claude"), true),
                ("", second, true),
                ("", one_program("claude"), false),
            ] {
                let home = tempfile::tempdir().unwrap();
                installed_by_npm(home.path(), "claude", &command, with_program);
                let batch = home.path().join("claude.cmd");
                let text = format!("{mark}{}", shim_text(&command));
                fs::write(&batch, text).unwrap();
                let environment = given(home.path(), "Restricted");
                let place = env::temp_dir();
                let terminal =
                    shell_aliasing(shell, &place, &environment, WIDE, Some(&script)).unwrap();
                let text = shown_by(terminal, &[], &alone);
                assert!(!text.contains("claude-program-42"), "{command}: {text:?}");
            }
            let home = tempfile::tempdir().unwrap();
            installed_by_npm(home.path(), "claude", &one_program("claude"), true);
            let environment = given(home.path(), "Restricted");
            let place = env::temp_dir();
            let terminal =
                shell_aliasing(shell, &place, &environment, WIDE, Some(&script)).unwrap();
            shown_by(terminal, &[], &aliased);
        }
    }

    fn given(programs: &Path, policy: &str) -> Vec<(OsString, OsString)> {
        let usual = env::var_os(SEARCH_VARIABLE).unwrap_or_default();
        let folders = [programs.to_path_buf()]
            .into_iter()
            .chain(env::split_paths(&usual));
        let replaced = |name: &OsString| {
            REPLACED_VARIABLES
                .iter()
                .any(|replaced| name.eq_ignore_ascii_case(replaced))
        };
        environment()
            .into_iter()
            .filter(|(name, _)| !replaced(name))
            .chain([
                (
                    OsString::from(SEARCH_VARIABLE),
                    env::join_paths(folders).unwrap(),
                ),
                (OsString::from(POLICY_VARIABLE), OsString::from(policy)),
            ])
            .collect()
    }

    fn shown_by_windows_powershell(
        programs: &Path,
        policy: &str,
        steps: &[(&str, &str)],
    ) -> String {
        let program = under("SystemRoot", &SYSTEM_SHELL).unwrap();
        let place = env::temp_dir();
        let terminal = shell_in(&program, &place, &given(programs, policy), WIDE).unwrap();
        shown_by(terminal, &[EDITION], steps)
    }

    fn shown_by(terminal: Terminal, first: &[(&str, &str)], steps: &[(&str, &str)]) -> String {
        let Terminal {
            console,
            shell,
            input,
            mut output,
        } = terminal;
        let (sender, received) = channel();
        let reading = thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while let Ok(read) = output.read(&mut buffer) {
                if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut text = String::new();
        for (typed, wanted) in first.iter().chain(steps) {
            (&input).write_all(format!("{typed}\r").as_bytes()).unwrap();
            let deadline = Instant::now() + PATIENCE;
            while !text.contains(*wanted) {
                let left = deadline.saturating_duration_since(Instant::now());
                match received.recv_timeout(left) {
                    Ok(bytes) => text.push_str(&String::from_utf8_lossy(&bytes)),
                    Err(_) => panic!("{wanted:?} never came: {text:?}"),
                }
            }
        }
        shell.end().unwrap();
        drop(console);
        reading.join().unwrap();
        text
    }

    #[test]
    fn windows_powershell_5_runs_the_batch_file_of_a_typed_agent_whose_script_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let programs = home.path().join("it's here");
        installed_as_scripts(&programs, true);
        let text = shown_by_windows_powershell(
            &programs,
            "Restricted",
            &[
                (
                    "Write-Output (\"kept-\" + ($null -eq $policy) + ($null -eq $word))",
                    "kept-TrueTrue",
                ),
                ("claude given", "claude-batch-42-given"),
                ("opencode given", "opencode-batch-42-given"),
                ("opencode2 given", "opencode2-batch-42-given"),
                (
                    "Write-Output (\"by-\" + (Get-Alias -Name claude).Description)",
                    "by-Drover",
                ),
                (
                    "Write-Output (\"policy-\" + (Get-ExecutionPolicy))",
                    "policy-Restricted",
                ),
            ],
        );
        assert!(!text.contains("-script-42"), "{text:?}");
    }

    #[test]
    fn windows_powershell_5_is_given_no_alias_without_the_runtime_or_where_scripts_may_run() {
        let refused = (
            "Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)",
            "refused-UnauthorizedAccess",
        );
        let home = tempfile::tempdir().unwrap();
        installed_as_scripts(home.path(), false);
        let alone = [NO_ALIAS, ("claude", ""), refused];
        let text = shown_by_windows_powershell(home.path(), "Restricted", &alone);
        assert!(!text.contains("claude-batch-42"), "{text:?}");
        let home = tempfile::tempdir().unwrap();
        installed_as_scripts(home.path(), true);
        let allowed = [NO_ALIAS, ("claude", "claude-script-42")];
        let text = shown_by_windows_powershell(home.path(), "Bypass", &allowed);
        assert!(!text.contains("claude-batch-42"), "{text:?}");
    }

    #[test]
    fn a_console_that_is_not_the_pinned_one_is_left_alone() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(pinned_library_in(home.path()), None);
        for (name, _) in CONSOLE_FILES {
            fs::write(home.path().join(name), b"another program").unwrap();
        }
        assert_eq!(pinned_library_in(home.path()), None);
        assert_eq!(pinned_library_in(Path::new("beside")), None);
        assert_eq!(
            digest_of(&home.path().join(CONSOLE_LIBRARY)).unwrap().len(),
            CONSOLE_FILES[0].1.len()
        );
    }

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
    fn the_shell_is_given_a_script_only_when_a_word_is_to_alias() {
        let plain = shell_command(r"C:\s\powershell.exe", None).unwrap();
        assert_eq!(plain, r#""C:\s\powershell.exe" -NoLogo"#);
        let script = session_aliases(&["claude"]).unwrap();
        let aliasing = shell_command(r"C:\s\powershell.exe", Some(&script)).unwrap();
        let start = r#""C:\s\powershell.exe" -NoLogo -NoExit -Command "& { "#;
        assert!(aliasing.starts_with(start), "{aliasing}");
        assert_eq!(shell_command(r"C:\s\powershell.exe", Some("a\"b")), None);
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
