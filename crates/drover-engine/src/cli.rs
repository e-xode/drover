use crate::client::{attach, attach_framed, ensure_running, Daemons, SERVE_COMMAND};
use crate::daemon::serve;
use crate::failure::Failure;
use crate::history::LINES_MAX;
use crate::protocol::{
    directory, history, number, position, tab_name, title, write_reply, Request, Size, END_MARKER,
    REQUEST_MAX,
};
use crate::pty::{become_shell, OWN_EXECUTABLE, SHELL_COMMAND};
use crate::runtime::GENERATION;
use crate::tab::now;
use crate::CONTRACT;
use std::env;
use std::io::{self, BufRead, Read, Write};
use std::process::ExitCode;

pub const NOW_MARKER: &str = "__drover_now";
const DEFAULT_COLS: u32 = 80;
const DEFAULT_ROWS: u32 = 24;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Version,
    Serve,
    Daemon,
    Shell,
    Attach {
        name: String,
        history: u32,
    },
    Frames {
        name: String,
        size: Size,
        history: u32,
    },
    Requests,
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

fn attachment(name: &str, options: &[&str]) -> Result<Command, Failure> {
    only(options, &["--history"])?;
    Ok(Command::Attach {
        name: tab_name(name)?,
        history: kept_lines(options)?,
    })
}

fn framed_attachment(name: &str, options: &[&str]) -> Result<Command, Failure> {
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
        [SHELL_COMMAND] => return Ok(Command::Shell),
        ["ask"] => return Ok(Command::Requests),
        ["attach", name, "--frames", options @ ..] => return framed_attachment(name, options),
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

fn send(request: &Request) -> Result<String, Failure> {
    match Daemons::locate()?.ask(request) {
        Err(Failure::NotRunning) if !matches!(request, Request::New { .. }) => {
            without_daemon(request)
        }
        reply => reply,
    }
}

fn version() -> String {
    format!(
        "drover-engine {} contract {CONTRACT}\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn ask(request: Request) -> Result<String, Failure> {
    match request {
        Request::List => send(&Request::List).map(|rows| format!("{rows}{NOW_MARKER}|{}\n", now())),
        Request::Version => Ok(version()),
        request => send(&request),
    }
}

fn answer_requests(mut requests: impl BufRead, mut replies: impl Write) -> Result<(), Failure> {
    loop {
        let mut line = String::new();
        if (&mut requests).take(REQUEST_MAX).read_line(&mut line)? == 0 {
            return Ok(());
        }
        let reply = Request::parse(&line).and_then(ask);
        write_reply(&mut replies, &reply)?;
        writeln!(replies, "{END_MARKER}")?;
        replies.flush()?;
        if !line.ends_with('\n') {
            return Ok(());
        }
    }
}

fn perform(command: Command) -> Result<String, Failure> {
    match command {
        Command::Version => Ok(version()),
        Command::Shell => Err(become_shell().into()),
        Command::Attach { name, history } => attach(name, history).map(|()| String::new()),
        Command::Frames {
            name,
            size,
            history,
        } => attach_framed(name, size, history).map(|()| String::new()),
        Command::Requests => {
            answer_requests(io::stdin().lock(), io::stdout().lock()).map(|()| String::new())
        }
        Command::Ask(request) => ask(request),
        Command::Serve => ensure_running(),
        Command::Daemon => Err(Failure::Usage),
    }
}

fn started_by_a_client() -> bool {
    env::args_os()
        .next()
        .is_some_and(|program| program == OWN_EXECUTABLE)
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

pub fn run(arguments: Vec<String>) -> ExitCode {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let outcome = match parse(&words) {
        Ok(Command::Daemon) if started_by_a_client() => return run_daemon(),
        Ok(command) => perform(command),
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
            "--rows",
            "40",
            "--history",
            "0",
        ]);
        assert_eq!(
            framed,
            Ok(Command::Frames {
                name: "drv_api_bash_1".into(),
                size: Size { cols: 80, rows: 40 },
                history: 0
            })
        );
        assert_eq!(parse(&["serve"]), Ok(Command::Serve));
        assert_eq!(parse(&["serve", "2"]), Ok(Command::Daemon));
        assert_eq!(parse(&["ask"]), Ok(Command::Requests));
        let cleared = parse(&["title", "drv_api_bash_1"]);
        assert_eq!(
            cleared,
            Ok(Command::Ask(Request::Title {
                name: "drv_api_bash_1".into(),
                title: String::new()
            }))
        );
    }

    #[test]
    fn no_command_takes_a_program_or_shell_text() {
        let refused: [&[&str]; 23] = [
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
    fn failures_have_distinct_exit_statuses() {
        assert_eq!(parse(&["kill", "main"]), Err(Failure::InvalidName));
        assert_eq!(Failure::InvalidName.exit_status(), 2);
        assert_eq!(Failure::UnknownTab.exit_status(), 3);
        assert_eq!(Failure::NameTaken.exit_status(), 4);
        assert_eq!(Failure::NoDirectory.exit_status(), 5);
        assert_eq!(Failure::UnsafeRuntime.exit_status(), 1);
    }

    #[test]
    fn requests_read_on_the_input_are_each_answered_and_ended() {
        let mut replies = Vec::new();
        let requests = "version\nattach\tdrv_a_bash_1\t80\t24\t0\nrun\tsh\nhas\tmain\n";
        answer_requests(requests.as_bytes(), &mut replies).unwrap();
        assert_eq!(
            String::from_utf8(replies).unwrap(),
            format!(
                "ok\n{}//end\nno\tprotocol\n//end\nno\tprotocol\n//end\nno\tinvalid_name\n//end\n",
                version()
            )
        );
        let mut replies = Vec::new();
        let unfinished = format!("version\n{}", "x".repeat(2 * REQUEST_MAX as usize));
        answer_requests(unfinished.as_bytes(), &mut replies).unwrap();
        assert!(String::from_utf8(replies)
            .unwrap()
            .ends_with("//end\nno\tprotocol\n//end\n"));
        let mut replies = Vec::new();
        answer_requests(&b""[..], &mut replies).unwrap();
        assert!(replies.is_empty());
    }
}
