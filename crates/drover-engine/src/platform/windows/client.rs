use crate::conversation;
use crate::daemon::{Stream, READY};
use crate::failure::{past_a_leaving_daemon, report_unless_closed, Failure};
use crate::protocol::{read_reply, Request, Size};
use crate::runtime::{Runtime, GENERATION};
use crate::windows_text::command_line;
use drover_winsys::{confinement, start_detached, Confinement, Pipe};
use std::env;
use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::os::windows::io::AsHandle;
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

    fn create(&self, request: &Request) -> Result<String, Failure> {
        match exchange(reach_starting(&self.runtime)?, request) {
            Err(Failure::Protocol | Failure::Io(_)) => {
                exchange(reach_starting(&self.runtime)?, request)
            }
            reply => reply,
        }
    }

    fn stop(&self) -> Result<String, Failure> {
        match exchange(reach(&self.runtime)?, &Request::Stop) {
            Err(Failure::Protocol | Failure::Io(_)) => Ok(String::new()),
            reply => reply,
        }
    }

    pub fn ask(&self, request: &Request) -> Result<String, Failure> {
        match request {
            Request::Attach { .. } => Err(Failure::Protocol),
            Request::New { .. } => self.create(request),
            Request::Stop => self.stop(),
            request => past_a_leaving_daemon(|| exchange(reach(&self.runtime)?, request)),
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
    let pipe = Arc::new(reach(runtime)?);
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
