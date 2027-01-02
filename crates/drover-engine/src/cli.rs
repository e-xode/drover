#[cfg(target_os = "linux")]
use crate::client::attach_frames;
use crate::client::{attach, converse, ensure_running, Daemons, SERVE_COMMAND};
use crate::daemon::serve;
use crate::failure::{report, Failure};
use crate::history::LINES_MAX;
use crate::hooks::{self, REPORT_COMMAND};
use crate::machine::Files;
use crate::names::{valid_token, TOKEN_VARIABLE};
use crate::protocol::{directory, history, number, position, tab_name, title, Request, Size};
#[cfg(target_os = "linux")]
use crate::pty::{become_shell, OWN_EXECUTABLE, SHELL_COMMAND};
use crate::reply::{self, SAID_COMMAND};
#[cfg(windows)]
use crate::runtime::machine_files;
use crate::runtime::GENERATION;
use crate::status::Reported;
use crate::tab::now;
use crate::CONTRACT;
#[cfg(windows)]
use drover_winsys::{run_lowered, Identity};
use std::env;
use std::io::{self, Read};
use std::process::ExitCode;

pub const NOW_MARKER: &str = "__drover_now";
const DEFAULT_COLS: u32 = 80;
const DEFAULT_ROWS: u32 = 24;
const ENTRY_POINT_VARIABLE: &str = "CLAUDE_CODE_ENTRYPOINT";
const STARTED_BY_A_PROGRAM: &str = "sdk";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Version,
    Serve,
    Daemon,
    #[cfg(target_os = "linux")]
    Shell,
    #[cfg(target_os = "linux")]
    Attach {
        name: String,
        history: u32,
    },
    Frames {
        name: String,
        size: Size,
        history: u32,
    },
    Converse,
    Ask(Request),
}

fn option<'a>(options: &[&'a str], flag: &str) -> Result<Option<&'a str>, Failure> {
    let mut found = options
        .chunks(2)
        .filter(|pair| pair[0] == flag)
        .map(|pair| pair.get(1).copied());
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some(Some(value)), None) => Ok(Some(value)),
        _ => Err(Failure::Usage),
    }
}

fn only(options: &[&str], allowed: &[&str]) -> Result<(), Failure> {
    let known = options
        .chunks(2)
        .all(|pair| pair.len() == 2 && allowed.contains(&pair[0]));
    if known {
        Ok(())
    } else {
        Err(Failure::Usage)
    }
}

fn size(options: &[&str]) -> Result<Size, Failure> {
    let cols = option(options, "--cols")?.map(number).transpose()?;
    let rows = option(options, "--rows")?.map(number).transpose()?;
    Ok(Size::bounded(
        cols.unwrap_or(DEFAULT_COLS),
        rows.unwrap_or(DEFAULT_ROWS),
    ))
}

fn new_tab(name: &str, options: &[&str]) -> Result<Request, Failure> {
    only(options, &["--directory", "--order", "--cols", "--rows"])?;
    Ok(Request::New {
        name: tab_name(name)?,
        directory: option(options, "--directory")?.map(directory).transpose()?,
        order: option(options, "--order")?.map(position).transpose()?,
        size: size(options)?,
    })
}

fn kept_lines(options: &[&str]) -> Result<u32, Failure> {
    let lines = option(options, "--history")?.map(history).transpose()?;
    Ok(lines.unwrap_or(LINES_MAX as u32))
}

#[cfg(target_os = "linux")]
fn attachment(name: &str, options: &[&str]) -> Result<Command, Failure> {
    if options.first() == Some(&"--frames") {
        return framed(name, options);
    }
    only(options, &["--history"])?;
    Ok(Command::Attach {
        name: tab_name(name)?,
        history: kept_lines(options)?,
    })
}

#[cfg(windows)]
fn attachment(name: &str, options: &[&str]) -> Result<Command, Failure> {
    framed(name, options)
}

fn framed(name: &str, options: &[&str]) -> Result<Command, Failure> {
    let ["--frames", options @ ..] = options else {
        return Err(Failure::Usage);
    };
    only(options, &["--cols", "--rows", "--history"])?;
    Ok(Command::Frames {
        name: tab_name(name)?,
        size: size(options)?,
        history: kept_lines(options)?,
    })
}

fn renaming(names: &[&str]) -> Result<Request, Failure> {
    if names.is_empty() || !names.len().is_multiple_of(2) {
        return Err(Failure::Usage);
    }
    let pairs = names
        .chunks(2)
        .map(|pair| Ok((tab_name(pair[0])?, tab_name(pair[1])?)));
    pairs.collect::<Result<_, Failure>>().map(Request::Rename)
}

pub fn parse(arguments: &[&str]) -> Result<Command, Failure> {
    let request = match arguments {
        ["version"] => return Ok(Command::Version),
        [SERVE_COMMAND] => return Ok(Command::Serve),
        [SERVE_COMMAND, GENERATION] => return Ok(Command::Daemon),
        #[cfg(target_os = "linux")]
        [SHELL_COMMAND] => return Ok(Command::Shell),
        ["ask"] => return Ok(Command::Converse),
        ["attach", name, options @ ..] => return attachment(name, options),
        ["list"] => Request::List,
        ["stop"] => Request::Stop,
        ["has", name] => Request::Has(tab_name(name)?),
        ["kill", name] => Request::Kill(tab_name(name)?),
        ["new", name, options @ ..] => new_tab(name, options)?,
        ["title", name] => Request::Title {
            name: tab_name(name)?,
            title: String::new(),
        },
        ["title", name, text] => Request::Title {
            name: tab_name(name)?,
            title: title(text)?,
        },
        ["order", place, names @ ..] if !names.is_empty() => Request::Order {
            position: position(place)?,
            names: names
                .iter()
                .map(|name| tab_name(name))
                .collect::<Result<_, _>>()?,
        },
        ["rename", names @ ..] => renaming(names)?,
        ["hooks", "status"] => crate::protocol::hooks("status", "")?,
        ["hooks", action, agent] => crate::protocol::hooks(action, agent)?,
        ["reply", name, action] => crate::protocol::reply(name, action)?,
        _ => return Err(Failure::Usage),
    };
    Ok(Command::Ask(request))
}

fn without_daemon(request: &Request) -> Result<String, Failure> {
    match request {
        Request::List | Request::Order { .. } | Request::Rename(_) | Request::Stop => {
            Ok(String::new())
        }
        _ => Err(Failure::UnknownTab),
    }
}

#[cfg(windows)]
fn steps_down() -> Result<bool, Failure> {
    Ok(Identity::current()?.steps_down()?)
}

#[cfg(not(windows))]
fn steps_down() -> Result<bool, Failure> {
    Ok(false)
}

#[cfg(windows)]
fn left_elevated(daemons: &Daemons) -> Result<bool, Failure> {
    Ok(steps_down()? && !daemons.running()?)
}

#[cfg(not(windows))]
fn left_elevated(_daemons: &Daemons) -> Result<bool, Failure> {
    Ok(false)
}

fn answered_by(
    request: &Request,
    left_elevated: impl Fn() -> Result<bool, Failure>,
    ask_the_daemons: impl FnOnce() -> Result<String, Failure>,
) -> Result<String, Failure> {
    if left_elevated()? {
        return Err(Failure::NotLowered);
    }
    match ask_the_daemons() {
        Err(Failure::NotRunning) if left_elevated()? => Err(Failure::NotLowered),
        Err(Failure::NotRunning) if !matches!(request, Request::New { .. }) => {
            without_daemon(request)
        }
        reply => reply,
    }
}

fn send(request: &Request) -> Result<String, Failure> {
    let daemons = Daemons::locate()?;
    answered_by(request, || left_elevated(&daemons), || daemons.ask(request))
}

#[cfg(target_os = "linux")]
fn version() -> String {
    format!(
        "drover-engine {} contract {CONTRACT}\n",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(windows)]
fn version() -> String {
    format!(
        "drover-engine {} contract {CONTRACT} build {}\n",
        env!("CARGO_PKG_VERSION"),
        crate::runtime::system_build()
    )
}

#[cfg(not(windows))]
fn machine_files() -> Option<Files> {
    None
}

fn listed(rows: &str, files: Option<Files>) -> String {
    let held = files.and_then(|files| files.report().map_err(report).ok());
    format!("{}{rows}{NOW_MARKER}|{}\n", held.unwrap_or_default(), now())
}

fn asked(
    request: Request,
    steps_down: impl FnOnce() -> Result<bool, Failure>,
    files: impl FnOnce() -> Option<Files>,
) -> Result<String, Failure> {
    match request {
        Request::List => send(&Request::List).map(|rows| listed(&rows, files())),
        Request::Machine(keep) => {
            if steps_down()? {
                return Err(Failure::NotLowered);
            }
            files().ok_or(Failure::Protocol)?.keep(&keep)
        }
        Request::Hooks { action, agent } => {
            if steps_down()? {
                return Err(Failure::NotLowered);
            }
            hooks::perform(action, agent)
        }
        request => send(&request),
    }
}

fn ask(request: Request) -> Result<String, Failure> {
    asked(request, steps_down, machine_files)
}

fn perform(command: Command) -> Result<String, Failure> {
    match command {
        Command::Version => Ok(version()),
        #[cfg(target_os = "linux")]
        Command::Shell => Err(become_shell().into()),
        #[cfg(target_os = "linux")]
        Command::Attach { name, history } => attach(name, history).map(|()| String::new()),
        #[cfg(target_os = "linux")]
        Command::Frames {
            name,
            size,
            history,
        } => attach_frames(name, size, history).map(|()| String::new()),
        #[cfg(windows)]
        Command::Frames {
            name,
            size,
            history,
        } => attach(name, size, history).map(|()| String::new()),
        Command::Converse => converse(ask, &version()).map(|()| String::new()),
        Command::Ask(request) => ask(request),
        Command::Serve => ensure_running(),
        Command::Daemon => Err(Failure::Usage),
    }
}

#[cfg(target_os = "linux")]
fn started_by_a_client() -> bool {
    env::args_os()
        .next()
        .is_some_and(|program| program == OWN_EXECUTABLE)
}

#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Here,
    Lowered(u32),
    Refused(Failure),
}

#[cfg(any(windows, test))]
fn lowerable(command: &Command) -> bool {
    !matches!(command, Command::Version | Command::Daemon)
}

#[cfg(any(windows, test))]
fn route(
    command: &Command,
    steps_down: impl FnOnce() -> Result<bool, Failure>,
    elevated_daemon_runs: impl FnOnce() -> Result<bool, Failure>,
    run_lowered: impl FnOnce() -> io::Result<u32>,
) -> Route {
    let must_lower = || -> Result<bool, Failure> {
        if !lowerable(command) || !steps_down()? {
            return Ok(false);
        }
        if matches!(command, Command::Ask(Request::Hooks { .. })) {
            return Ok(true);
        }
        Ok(!elevated_daemon_runs()?)
    };
    match must_lower() {
        Ok(false) => Route::Here,
        Ok(true) => match run_lowered() {
            Ok(status) => Route::Lowered(status),
            Err(error) => {
                report(error);
                Route::Refused(Failure::NotLowered)
            }
        },
        Err(failure) => Route::Refused(failure),
    }
}

#[cfg(windows)]
fn not_done(command: &Command, failure: Failure) -> ExitCode {
    report(failure);
    if *command == Command::Converse {
        if let Err(unanswered) = converse(|_| Err(failure), &version()) {
            report(unanswered);
        }
    }
    ExitCode::from(failure.exit_status())
}

#[cfg(windows)]
fn from_a_lower_level(command: &Command) -> Option<ExitCode> {
    let daemon_runs = || Daemons::locate()?.running();
    match route(command, steps_down, daemon_runs, run_lowered) {
        Route::Here => None,
        Route::Lowered(status) => {
            Some(u8::try_from(status).map_or(ExitCode::FAILURE, ExitCode::from))
        }
        Route::Refused(failure) => Some(not_done(command, failure)),
    }
}

fn run_daemon() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            println!("{}", failure.code());
            eprintln!("drover-engine: {failure}");
            ExitCode::from(failure.exit_status())
        }
    }
}

pub fn told(words: &[&str], tab: Option<String>) -> Option<Request> {
    let state = match words {
        [state] => Reported::told(state, ""),
        [state, kind] if !kind.is_empty() => Reported::told(state, kind),
        _ => None,
    };
    let tab = tab.filter(|tab| valid_token(tab))?;
    Some(Request::Report { tab, state: state? })
}

fn tell(words: &[&str]) {
    if let Some(request) = told(words, env::var(TOKEN_VARIABLE).ok()) {
        drop(Daemons::locate().and_then(|daemons| daemons.ask(&request)));
    }
}

pub fn said(tab: Option<String>, entry_point: Option<String>, input: impl Read) -> Option<Request> {
    let tab = tab.filter(|tab| valid_token(tab))?;
    if entry_point.is_some_and(|entry| entry.starts_with(STARTED_BY_A_PROGRAM)) {
        return None;
    }
    let text = reply::heard(input)?;
    Some(Request::Said { tab, text })
}

fn pass_on_what_was_said() {
    let tab = env::var(TOKEN_VARIABLE).ok();
    let entry_point = env::var(ENTRY_POINT_VARIABLE).ok();
    if let Some(request) = said(tab, entry_point, io::stdin().lock()) {
        drop(Daemons::locate().and_then(|daemons| daemons.ask(&request)));
    }
}

pub fn run(arguments: Vec<String>) -> ExitCode {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if let [REPORT_COMMAND, told @ ..] = &words[..] {
        tell(told);
        return ExitCode::SUCCESS;
    }
    if let [SAID_COMMAND, ..] = &words[..] {
        pass_on_what_was_said();
        return ExitCode::SUCCESS;
    }
    let outcome = match parse(&words) {
        #[cfg(target_os = "linux")]
        Ok(Command::Daemon) if started_by_a_client() => return run_daemon(),
        #[cfg(windows)]
        Ok(Command::Daemon) => return run_daemon(),
        Ok(command) => {
            #[cfg(windows)]
            if let Some(status) = from_a_lower_level(&command) {
                return status;
            }
            perform(command)
        }
        Err(failure) => Err(failure),
    };
    match outcome {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("drover-engine: {failure}");
            ExitCode::from(failure.exit_status())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn commands_carry_names_and_choices() {
        let created = parse(&[
            "new",
            "drv_api_claude_1",
            "--directory",
            "/srv/it's; $(id)",
            "--cols",
            "9999",
            "--order",
            "2",
        ]);
        let expected = Request::New {
            name: "drv_api_claude_1".into(),
            directory: Some("/srv/it's; $(id)".into()),
            order: Some(2),
            size: Size {
                cols: 500,
                rows: 24,
            },
        };
        assert_eq!(created, Ok(Command::Ask(expected)));
        let attached = parse(&["attach", "drv_api_bash_1", "--history", "5000"]);
        assert_eq!(
            attached,
            Ok(Command::Attach {
                name: "drv_api_bash_1".into(),
                history: 5000
            })
        );
        let framed = parse(&[
            "attach",
            "drv_api_bash_1",
            "--frames",
            "--cols",
            "120",
            "--rows",
            "40",
            "--history",
            "5000",
        ]);
        let expected = Command::Frames {
            name: "drv_api_bash_1".into(),
            size: Size {
                cols: 120,
                rows: 40,
            },
            history: 5000,
        };
        assert_eq!(framed, Ok(expected));
        assert_eq!(parse(&["ask"]), Ok(Command::Converse));
        assert_eq!(parse(&["serve"]), Ok(Command::Serve));
        assert_eq!(parse(&["serve", "2"]), Ok(Command::Daemon));
        let cleared = parse(&["title", "drv_api_bash_1"]);
        assert_eq!(
            cleared,
            Ok(Command::Ask(Request::Title {
                name: "drv_api_bash_1".into(),
                title: String::new()
            }))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn no_command_takes_a_program_or_shell_text() {
        let refused: [&[&str]; 25] = [
            &[],
            &["run", "sh"],
            &["new"],
            &["new", "main; rm -rf ~"],
            &["new", "drv_a_bash_1", "--command", "sh"],
            &["new", "drv_a_bash_1", "--shell", "/bin/sh"],
            &["new", "drv_a_bash_1", "--directory"],
            &["new", "drv_a_bash_1", "--directory", "relative"],
            &["new", "drv_a_bash_1", "--cols", "80", "--cols", "90"],
            &["new", "drv_a_bash_1", "sh", "-c", "id"],
            &["shell", "/bin/sh"],
            &["serve", "--listen", "0.0.0.0"],
            &["serve", "1"],
            &["serve", "2", "3"],
            &["ask", "list"],
            &["ask", "--shell"],
            &["attach", "drv_a_bash_1", "--frames", "--shell", "sh"],
            &["version", "--all"],
            &["attach", "drv_a_bash_1;id"],
            &["attach", "drv_a_bash_1", "--cols", "80"],
            &["attach", "drv_a_bash_1", "--cols", "80", "--frames"],
            &["attach", "drv_a_bash_1", "--frames", "--directory", "/"],
            &["title", "drv_a_bash_1", "a", "b"],
            &["order", "1"],
            &["rename", "drv_a_bash_1"],
        ];
        for arguments in refused {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn a_hook_is_asked_for_by_an_action_and_an_agent_of_the_list() {
        use crate::hooks::{Action, Agent};

        let installing = Request::Hooks {
            action: Action::Install,
            agent: Some(Agent::Copilot),
        };
        assert_eq!(
            parse(&["hooks", "install", "copilot"]),
            Ok(Command::Ask(installing))
        );
        let listing = Request::Hooks {
            action: Action::Status,
            agent: None,
        };
        assert_eq!(parse(&["hooks", "status"]), Ok(Command::Ask(listing)));
        let refused: [&[&str]; 9] = [
            &["hooks"],
            &["hooks", "install"],
            &["hooks", "remove", ""],
            &["hooks", "install", "codex"],
            &["hooks", "install", "copilot", "/tmp/file"],
            &["hooks", "install", "../copilot"],
            &["hooks", "write", "copilot"],
            &["hooks", "status", "copilot; id"],
            &["report", "working"],
        ];
        for arguments in refused {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn a_report_needs_a_tab_of_the_engine_and_a_word_of_the_list() {
        let tab = || Some("18a5-3f-0".to_string());
        let working = Request::Report {
            tab: "18a5-3f-0".into(),
            state: Reported::Working,
        };
        assert_eq!(told(&["working"], tab()), Some(working));
        assert!(told(&["waiting", "permission"], tab()).is_some());
        assert_eq!(told(&["working"], None), None);
        assert_eq!(told(&["working"], Some("drv_a_bash_1; id".into())), None);
        assert_eq!(told(&["working"], Some(String::new())), None);
        let refused: [&[&str]; 7] = [
            &[],
            &["idle"],
            &["working", ""],
            &["working", "permission"],
            &["waiting", "permission", "more"],
            &["$(id)"],
            &["--help"],
        ];
        for words in refused {
            assert_eq!(told(words, tab()), None, "{words:?}");
        }
    }

    #[test]
    fn a_reply_is_asked_for_a_tab_by_a_word_of_the_list() {
        use crate::reply::Action;

        for action in [Action::Arm, Action::Take, Action::Off] {
            let asked = Request::Reply {
                name: "drv_api_claude_1".into(),
                action,
            };
            let words = ["reply", "drv_api_claude_1", action.as_str()];
            assert_eq!(parse(&words), Ok(Command::Ask(asked)));
        }
        let refused: [&[&str]; 6] = [
            &["reply"],
            &["reply", "drv_a_bash_1"],
            &["reply", "drv_a_bash_1", "read"],
            &["reply", "drv_a_bash_1;id", "take"],
            &["reply", "drv_a_bash_1", "take", "more"],
            &["said"],
        ];
        for arguments in refused {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn what_was_said_needs_a_tab_of_the_engine_and_a_stop_event() {
        let tab = || Some("18a5-3f-0".to_string());
        let stop = &br#"{"hook_event_name":"Stop","last_assistant_message":"done"}"#[..];
        let expected = Request::Said {
            tab: "18a5-3f-0".into(),
            text: crate::reply::Text::new("done").unwrap(),
        };
        assert_eq!(said(tab(), None, stop), Some(expected));
        assert_eq!(said(None, None, stop), None);
        assert_eq!(said(Some("18a5;id".into()), None, stop), None);
        assert_eq!(said(tab(), None, &b"not json"[..]), None);
    }

    #[test]
    fn nothing_is_passed_on_from_a_claude_code_started_by_another_program() {
        let tab = || Some("18a5-3f-0".to_string());
        let stop = &br#"{"hook_event_name":"Stop","last_assistant_message":"done"}"#[..];
        for entry_point in ["sdk-cli", "sdk-ts", "sdk-py"] {
            let passed = said(tab(), Some(entry_point.into()), stop);
            assert_eq!(passed, None, "{entry_point}");
        }
        assert!(said(tab(), Some("cli".into()), stop).is_some());
        assert!(said(tab(), None, stop).is_some());
    }

    #[test]
    fn failures_have_distinct_exit_statuses() {
        assert_eq!(parse(&["kill", "main"]), Err(Failure::InvalidName));
        assert_eq!(Failure::InvalidName.exit_status(), 2);
        assert_eq!(Failure::UnknownTab.exit_status(), 3);
        assert_eq!(Failure::NameTaken.exit_status(), 4);
        assert_eq!(Failure::NoDirectory.exit_status(), 5);
        assert_eq!(Failure::UnsafeRuntime.exit_status(), 1);
    }

    fn elevated(command: &[&str], daemon_runs: bool, lowering: io::Result<u32>) -> (Route, bool) {
        let mut tried = false;
        let taken = route(
            &parse(command).unwrap(),
            || Ok(true),
            || Ok(daemon_runs),
            || {
                tried = true;
                lowering
            },
        );
        (taken, tried)
    }

    #[test]
    fn a_request_that_cannot_be_lowered_is_refused_and_not_performed_here() {
        for command in [&["ask"][..], &["new", "drv_a_bash_1"], &["hooks", "status"]] {
            let denied = Err(io::ErrorKind::PermissionDenied.into());
            let refused = (Route::Refused(Failure::NotLowered), true);
            assert_eq!(elevated(command, false, denied), refused, "{command:?}");
        }
        let unknown = route(
            &parse(&["ask"]).unwrap(),
            || Err(Failure::Protocol),
            || Ok(true),
            || Ok(0),
        );
        assert_eq!(unknown, Route::Refused(Failure::Protocol));
        assert_eq!(elevated(&["list"], false, Ok(7)), (Route::Lowered(7), true));
    }

    #[test]
    fn an_elevated_client_keeps_using_an_elevated_engine_that_runs_except_for_hooks() {
        for command in [&["ask"][..], &["list"], &["stop"], &["new", "drv_a_bash_1"]] {
            assert_eq!(elevated(command, true, Ok(0)), (Route::Here, false));
        }
        assert_eq!(
            elevated(&["hooks", "status"], true, Ok(0)),
            (Route::Lowered(0), true)
        );
    }

    #[test]
    fn hooks_asked_in_a_conversation_are_refused_to_an_elevated_engine() {
        let mut said = Vec::new();
        crate::conversation::converse(
            io::Cursor::new(&b"hooks\tstatus\t\nhooks\tremove\tcopilot\n"[..]),
            &mut said,
            |request| asked(request, || Ok(true), || None),
            "",
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(said).unwrap(),
            "no not_lowered\n//end\nno not_lowered\n//end\n"
        );
    }

    #[test]
    fn the_name_of_the_machine_is_written_only_by_an_engine_that_is_not_elevated() {
        let folder = tempfile::tempdir().unwrap();
        let files = || Some(Files::in_folder(folder.path(), None, None));
        let line = "machine\tname\tDesk\n";
        let request = Request::parse(line).unwrap();
        assert_eq!(
            asked(request.clone(), || Ok(true), files),
            Err(Failure::NotLowered)
        );
        assert_eq!(
            asked(request.clone(), || Err(Failure::Protocol), files),
            Err(Failure::Protocol)
        );
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        let said = asked(request.clone(), || Ok(false), files).unwrap();
        assert!(said.contains("__drover_machine_name|Desk\n"), "{said:?}");
        assert_eq!(
            asked(request, || Ok(false), || None),
            Err(Failure::Protocol)
        );
        assert!(parse(&["machine", "name", "Desk"]).is_err());
    }

    #[test]
    fn a_listing_says_the_name_and_rank_before_the_tabs() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("machine.name"), "Desk\n").unwrap();
        let files = Files::in_folder(folder.path(), None, None);
        let said = listed("//|drv_a_bash_1|0\n", Some(files));
        let expected = "__drover_machine_account|\n__drover_machine_name|Desk\n__drover_machine_rank|\n//|drv_a_bash_1|0\n__drover_now|";
        assert!(said.starts_with(expected), "{said:?}");
        assert!(listed("", None).starts_with("__drover_now|"));
    }

    #[test]
    fn an_elevated_process_whose_engine_is_gone_lists_nothing_as_empty_and_opens_no_tab() {
        let not_running = || Err(Failure::NotRunning);
        let new = parse(&["new", "drv_a_bash_1"]).unwrap();
        let Command::Ask(new) = new else {
            panic!("not a request");
        };
        for request in [&Request::List, &new, &Request::Stop] {
            let gone = answered_by(request, || Ok(true), || panic!("nothing is asked"));
            assert_eq!(gone, Err(Failure::NotLowered), "{request:?}");
            let asked = std::cell::Cell::new(false);
            let leaving = answered_by(
                request,
                || Ok(asked.get()),
                || {
                    asked.set(true);
                    not_running()
                },
            );
            assert_eq!(leaving, Err(Failure::NotLowered), "{request:?}");
        }
        assert_eq!(
            answered_by(&Request::List, || Ok(false), not_running),
            Ok(String::new())
        );
        assert_eq!(
            answered_by(&new, || Ok(false), not_running),
            Err(Failure::NotRunning)
        );
    }

    #[test]
    fn every_command_of_a_client_is_lowered_and_the_rest_is_not() {
        let kept = [&["version"][..], &["serve", "2"]];
        for arguments in kept {
            assert!(!lowerable(&parse(arguments).unwrap()), "{arguments:?}");
        }
        let lowered = [
            &["ask"][..],
            &["serve"],
            &["list"],
            &["stop"],
            &["new", "drv_a_bash_1"],
            &["kill", "drv_a_bash_1"],
            &["hooks", "status"],
            &["attach", "drv_a_bash_1", "--frames"],
        ];
        for arguments in lowered {
            assert!(lowerable(&parse(arguments).unwrap()), "{arguments:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_command_carries_names_and_choices_only() {
        let created = parse(&[
            "new",
            "drv_api_claude_1",
            "--directory",
            r"C:\work\it's & $(id)",
        ]);
        let expected = Request::New {
            name: "drv_api_claude_1".into(),
            directory: Some(r"C:\work\it's & $(id)".into()),
            order: None,
            size: Size { cols: 80, rows: 24 },
        };
        assert_eq!(created, Ok(Command::Ask(expected)));
        let attached = parse(&[
            "attach",
            "drv_api_bash_1",
            "--frames",
            "--cols",
            "120",
            "--rows",
            "40",
            "--history",
            "5000",
        ]);
        let expected = Command::Frames {
            name: "drv_api_bash_1".into(),
            size: Size {
                cols: 120,
                rows: 40,
            },
            history: 5000,
        };
        assert_eq!(attached, Ok(expected));
        assert_eq!(parse(&["ask"]), Ok(Command::Converse));
        assert_eq!(parse(&["serve", "2"]), Ok(Command::Daemon));
        let refused: [&[&str]; 12] = [
            &[],
            &["run", "cmd"],
            &["shell"],
            &["ask", "list"],
            &["attach", "drv_a_bash_1"],
            &["attach", "drv_a_bash_1", "--history", "10"],
            &["attach", "drv_a_bash_1", "--frames", "--directory", r"C:\"],
            &["attach", "drv_a_bash_1;id", "--frames"],
            &["new", "drv_a_bash_1", "--directory", "relative"],
            &["new", "drv_a_bash_1", "--directory", "/srv/api"],
            &["new", "drv_a_bash_1", "--shell", "cmd.exe"],
            &["serve", "1"],
        ];
        for arguments in refused {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }
}
