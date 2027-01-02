use crate::conversation;
use crate::daemon::{home_text, Stream, READY};
use crate::failure::{past_a_leaving_daemon, report, report_unless_closed, Failure};
use crate::keeper;
use crate::kept::{self, KEPT_ROW, UNSAVED_ROW};
use crate::protocol::{read_reply, Request, Size};
use crate::runtime::{Runtime, GENERATION};
use crate::windows_text::command_line;
use drover_winsys::{confinement, start_detached, Confinement, Identity, Pipe};
use std::env;
use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::os::windows::io::AsHandle;
use std::path::Path;
use std::process;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const SERVE_COMMAND: &str = "serve";
const START_ATTEMPTS: u32 = 500;
const START_PAUSE: Duration = Duration::from_millis(20);
const REPLY_PATIENCE: Duration = Duration::from_secs(10);

fn exchange(pipe: Pipe, request: &Request) -> Result<String, Failure> {
    pipe.set_patience(Some(REPLY_PATIENCE));
    let mut stream = Stream(Arc::new(pipe));
    stream.write_all(request.encode().as_bytes())?;
    let mut reader = BufReader::new(stream);
    match read_reply(&mut reader) {
        Err(Failure::Io(ErrorKind::WouldBlock | ErrorKind::TimedOut)) => {
            return Err(Failure::Unreachable)
        }
        reply => reply?,
    }
    let mut body = String::new();
    reader.read_to_string(&mut body)?;
    Ok(body)
}

fn reach(runtime: &Runtime) -> Result<Pipe, Failure> {
    runtime.connect()?.ok_or(Failure::NotRunning)
}

fn start_daemon() -> Result<(), Failure> {
    if Identity::current()?.steps_down()? {
        return Err(Failure::NotLowered);
    }
    let breakaway = match confinement()? {
        Confinement::Fatal => return Err(Failure::Confined),
        Confinement::Escapable => true,
        Confinement::Free => false,
    };
    let program = env::current_exe()?;
    let place = program.parent().ok_or(Failure::NotRunning)?;
    let command = program
        .to_str()
        .and_then(|program| command_line(program, &[SERVE_COMMAND, GENERATION]))
        .ok_or(Failure::Io(ErrorKind::InvalidInput))?;
    start_detached(&command, place, breakaway)?;
    Ok(())
}

fn reach_started(runtime: &Runtime) -> Result<Pipe, Failure> {
    for _ in 0..START_ATTEMPTS {
        match reach(runtime) {
            Err(Failure::NotRunning) => thread::sleep(START_PAUSE),
            reached => return reached,
        }
    }
    Err(Failure::Unreachable)
}

fn reach_starting(runtime: &Runtime) -> Result<Pipe, Failure> {
    match reach(runtime) {
        Err(Failure::NotRunning) => {
            start_daemon()?;
            reach_started(runtime)
        }
        reached => reached,
    }
}

fn lists(runtime: &Runtime) -> impl Iterator<Item = &Path> {
    [runtime.kept(), runtime.left_above()].into_iter().flatten()
}

fn reach_kept(runtime: &Runtime) -> Result<Pipe, Failure> {
    match reach(runtime) {
        Err(Failure::NotRunning) if lists(runtime).any(|list| kept::waiting(list).is_some()) => {
            reach_starting(runtime)
        }
        reached => reached,
    }
}

fn at_rest(runtime: &Runtime, request: &Request) -> Option<Result<String, Failure>> {
    let answer = kept::answer_at_rest(runtime.kept()?, runtime.left_above(), request)?;
    matches!(reach(runtime), Err(Failure::NotRunning)).then_some(answer)
}

fn without_the_marker(body: &str) -> String {
    body.split_inclusive('\n')
        .filter(|line| line.trim_end() != KEPT_ROW)
        .collect()
}

pub fn ensure_running() -> Result<String, Failure> {
    let runtime = Runtime::locate()?;
    reach_starting(&runtime).map(|_| format!("{READY}\n"))
}

pub struct Daemons {
    runtime: Runtime,
}

impl Daemons {
    pub fn locate() -> Result<Self, Failure> {
        Runtime::locate().map(|runtime| Self { runtime })
    }

    pub fn running(&self) -> Result<bool, Failure> {
        Ok(self.runtime.connect()?.is_some())
    }

    fn create(&self, request: &Request) -> Result<String, Failure> {
        match exchange(reach_starting(&self.runtime)?, request) {
            Err(Failure::Protocol | Failure::Io(_)) => {
                exchange(reach_starting(&self.runtime)?, request)
            }
            reply => reply,
        }
    }

    fn stop(&self) -> Result<String, Failure> {
        let reply = match reach(&self.runtime) {
            Ok(pipe) => match exchange(pipe, &Request::Stop) {
                Err(Failure::Protocol | Failure::Io(_)) => Ok(String::new()),
                reply => reply,
            },
            Err(failure) => Err(failure),
        };
        if matches!(reply, Ok(_) | Err(Failure::NotRunning)) {
            lists(&self.runtime).for_each(kept::delete);
        }
        reply
    }

    fn ask_the_daemon(&self, request: &Request) -> Result<String, Failure> {
        at_rest(&self.runtime, request).unwrap_or_else(|| {
            past_a_leaving_daemon(|| exchange(reach_kept(&self.runtime)?, request))
        })
    }

    fn list(&self) -> Result<String, Failure> {
        let body = self.ask_the_daemon(&Request::List)?;
        if body.lines().any(|line| line == KEPT_ROW) {
            return Ok(without_the_marker(&body));
        }
        let home = home_text().map_err(report).ok();
        let adopted =
            |path| keeper::adopt(path, &body, home.as_deref(), |_, _| true, |_| Vec::new());
        match self.runtime.kept() {
            Some(path) if !adopted(path) => Ok(format!("{body}{UNSAVED_ROW}\n")),
            _ => Ok(body),
        }
    }

    fn still_listed(&self) -> Option<String> {
        match past_a_leaving_daemon(|| exchange(reach(&self.runtime)?, &Request::List)) {
            Ok(rows) => Some(rows),
            Err(Failure::NotRunning) => Some(String::new()),
            Err(failure) => {
                report(failure);
                None
            }
        }
    }

    fn rename(&self, request: &Request, pairs: &[(String, String)]) -> Result<String, Failure> {
        let renamed = self.ask_the_daemon(request)?;
        if let Some(path) = self.runtime.kept() {
            keeper::follow_renamed(path, pairs);
        }
        Ok(renamed)
    }

    pub fn ask(&self, request: &Request) -> Result<String, Failure> {
        match request {
            Request::Attach { .. } | Request::Machine(_) => Err(Failure::Protocol),
            Request::New { .. } => self.create(request),
            Request::Stop => self.stop(),
            Request::Report { .. } | Request::Said { .. } => {
                past_a_leaving_daemon(|| exchange(reach(&self.runtime)?, request))
            }
            Request::List => self.list(),
            Request::Kill(name) => {
                let killed = self.ask_the_daemon(request)?;
                let saved = self
                    .runtime
                    .kept()
                    .is_none_or(|path| keeper::forget_killed(path, name, || self.still_listed()));
                saved.then_some(killed).ok_or(Failure::ListNotSaved)
            }
            Request::Rename(pairs) => self.rename(request, pairs),
            request => self.ask_the_daemon(request),
        }
    }
}

fn own(handle: impl AsHandle) -> Result<File, Failure> {
    Ok(File::from(handle.as_handle().try_clone_to_owned()?))
}

fn forward_input(mut input: File, pipe: &Pipe) {
    if let Err(error) = io::copy(&mut input, &mut &*pipe) {
        report_unless_closed(&error);
    }
    process::exit(0)
}

fn join(runtime: &Runtime, request: &Request) -> Result<(Arc<Pipe>, BufReader<Stream>), Failure> {
    let pipe = Arc::new(reach_kept(runtime)?);
    Stream(pipe.clone()).write_all(request.encode().as_bytes())?;
    let mut downstream = BufReader::new(Stream(pipe.clone()));
    read_reply(&mut downstream)?;
    Ok((pipe, downstream))
}

pub fn attach(name: String, size: Size, history: u32) -> Result<(), Failure> {
    let (input, mut output) = (own(io::stdin())?, own(io::stdout())?);
    let request = Request::Attach {
        name,
        size,
        history,
    };
    let runtime = Runtime::locate()?;
    let (pipe, mut downstream) = match past_a_leaving_daemon(|| join(&runtime, &request)) {
        Err(Failure::NotRunning) => return Err(Failure::UnknownTab),
        joined => joined?,
    };
    thread::Builder::new().spawn(move || forward_input(input, &pipe))?;
    io::copy(&mut downstream, &mut output)?;
    Ok(())
}

pub fn converse(
    ask: impl Fn(Request) -> Result<String, Failure>,
    version: &str,
) -> Result<(), Failure> {
    let (input, output) = (BufReader::new(own(io::stdin())?), own(io::stdout())?);
    conversation::converse(input, output, ask, version)
}
