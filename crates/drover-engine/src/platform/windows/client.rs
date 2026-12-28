use crate::daemon::{Stream, READY};
use crate::failure::{report_unless_closed, Failure};
use crate::protocol::{read_reply, Request, Size, REQUEST_MAX};
use crate::runtime::{Runtime, GENERATION};
use crate::windows_text::command_line;
use drover_winsys::{confinement, start_detached, Confinement, Pipe};
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::windows::io::AsHandle;
use std::process;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const SERVE_COMMAND: &str = "serve";
pub const END_MARKER: &str = "//end";
const VERSION_REQUEST: &str = "version\n";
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
            request => exchange(reach(&self.runtime)?, request),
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

pub fn attach(name: String, size: Size, history: u32) -> Result<(), Failure> {
    let (input, mut output) = (own(io::stdin())?, own(io::stdout())?);
    let request = Request::Attach {
        name,
        size,
        history,
    };
    let pipe = match reach(&Runtime::locate()?) {
        Err(Failure::NotRunning) => return Err(Failure::UnknownTab),
        reached => Arc::new(reached?),
    };
    Stream(pipe.clone()).write_all(request.encode().as_bytes())?;
    let mut downstream = BufReader::new(Stream(pipe.clone()));
    read_reply(&mut downstream)?;
    thread::Builder::new().spawn(move || forward_input(input, &pipe))?;
    io::copy(&mut downstream, &mut output)?;
    Ok(())
}

fn answered(reply: Result<String, Failure>) -> String {
    match reply {
        Ok(body) => format!("ok\n{body}{END_MARKER}\n"),
        Err(failure) => format!("no {}\n{END_MARKER}\n", failure.code()),
    }
}

fn next_line(input: &mut impl BufRead) -> Option<Result<String, Failure>> {
    let mut line = String::new();
    match input.take(REQUEST_MAX).read_line(&mut line) {
        Ok(0) => return None,
        Ok(_) => {}
        Err(_) => return Some(Err(Failure::Protocol)),
    }
    if !line.ends_with('\n') {
        if line.len() as u64 >= REQUEST_MAX {
            return Some(Err(Failure::Protocol));
        }
        line.push('\n');
    }
    if line.ends_with("\r\n") {
        line.truncate(line.len() - 2);
        line.push('\n');
    }
    Some(Ok(line))
}

pub fn converse(
    ask: impl Fn(Request) -> Result<String, Failure>,
    version: &str,
) -> Result<(), Failure> {
    let (mut input, mut output) = (BufReader::new(own(io::stdin())?), own(io::stdout())?);
    while let Some(line) = next_line(&mut input) {
        let unreadable = line.is_err();
        let reply = match line {
            Ok(line) if line == VERSION_REQUEST => Ok(version.to_string()),
            Ok(line) => match Request::parse(&line) {
                Ok(Request::Attach { .. }) => Err(Failure::Protocol),
                Ok(request) => ask(request),
                Err(failure) => Err(failure),
            },
            Err(failure) => Err(failure),
        };
        output.write_all(answered(reply).as_bytes())?;
        if unreadable {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_request_is_answered_and_closed_by_a_marker() {
        assert_eq!(
            answered(Ok("//|drv_a_bash_1|0\n".into())),
            "ok\n//|drv_a_bash_1|0\n//end\n"
        );
        assert_eq!(answered(Ok(String::new())), "ok\n//end\n");
        assert_eq!(
            answered(Err(Failure::UnknownTab)),
            "no unknown_tab\n//end\n"
        );
    }

    #[test]
    fn a_line_is_bounded_and_ends_the_conversation_when_it_is_not() {
        let mut input = io::Cursor::new(b"list\r\nstop".to_vec());
        assert_eq!(next_line(&mut input), Some(Ok("list\n".to_string())));
        assert_eq!(next_line(&mut input), Some(Ok("stop\n".to_string())));
        assert_eq!(next_line(&mut input), None);
        let mut endless = io::Cursor::new(vec![b'a'; 2 * REQUEST_MAX as usize]);
        assert_eq!(next_line(&mut endless), Some(Err(Failure::Protocol)));
        let mut unreadable = io::Cursor::new(vec![0xff, b'\n']);
        assert_eq!(next_line(&mut unreadable), Some(Err(Failure::Protocol)));
    }
}
