use crate::daemon::READY;
use crate::failure::{report, report_unless_closed, Failure};
use crate::outbox::locked;
use crate::protocol::{
    read_reply, resize_payload, write_frame, Request, Size, INPUT_FRAME, RESIZE_FRAME,
};
use crate::pty::{size_of, OWN_EXECUTABLE};
use crate::runtime::Runtime;
use rustix::termios::{isatty, tcgetattr, tcsetattr, OptionalActions};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const SERVE_COMMAND: &str = "serve";
const SIZE_CHECK: Duration = Duration::from_millis(100);
const INPUT_SIZE: usize = 16 * 1024;

fn exchange(mut stream: UnixStream, request: &Request) -> Result<String, Failure> {
    stream.write_all(request.encode().as_bytes())?;
    let mut reader = BufReader::new(stream);
    read_reply(&mut reader)?;
    let mut body = String::new();
    reader.read_to_string(&mut body)?;
    Ok(body)
}

pub fn ask(request: &Request) -> Result<String, Failure> {
    let stream = Runtime::locate()?.connect()?.ok_or(Failure::NotRunning)?;
    exchange(stream, request)
}

fn start_daemon() -> Result<(), Failure> {
    let mut daemon = Command::new(OWN_EXECUTABLE)
        .arg(SERVE_COMMAND)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = daemon.stdout.take().ok_or(Failure::NotRunning)?;
    let mut line = String::new();
    BufReader::new(output).read_line(&mut line)?;
    match line.trim_end() {
        READY => Ok(()),
        "" => Err(Failure::NotRunning),
        code => Err(Failure::from_code(code)),
    }
}

fn reach(runtime: &Runtime) -> Result<UnixStream, Failure> {
    if let Some(stream) = runtime.connect()? {
        return Ok(stream);
    }
    start_daemon()?;
    runtime.connect()?.ok_or(Failure::NotRunning)
}

pub fn ask_starting(request: &Request) -> Result<String, Failure> {
    let runtime = Runtime::locate()?;
    runtime.create()?;
    match exchange(reach(&runtime)?, request) {
        Err(Failure::Protocol | Failure::Io(_)) => exchange(reach(&runtime)?, request),
        reply => reply,
    }
}

fn forward_input(mut input: File, upstream: &Mutex<UnixStream>) {
    let mut buffer = vec![0u8; INPUT_SIZE];
    loop {
        let sent = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => write_frame(&mut *locked(upstream), INPUT_FRAME, &buffer[..read]),
            Err(error) => Err(error),
        };
        if let Err(error) = sent {
            report_unless_closed(&error);
            break;
        }
    }
    if let Err(error) = locked(upstream).shutdown(Shutdown::Both) {
        report_unless_closed(&error);
    }
}

fn follow_size(terminal: File, mut known: Size, upstream: &Mutex<UnixStream>) {
    loop {
        thread::sleep(SIZE_CHECK);
        let size = match size_of(&terminal) {
            Ok(size) => size,
            Err(failure) => return report(failure),
        };
        if size == known {
            continue;
        }
        if let Err(error) = write_frame(&mut *locked(upstream), RESIZE_FRAME, &resize_payload(size))
        {
            return report_unless_closed(&error);
        }
        known = size;
    }
}

fn relay(
    input: &File,
    mut output: File,
    stream: UnixStream,
    mut downstream: BufReader<UnixStream>,
    size: Size,
) -> Result<(), Failure> {
    let upstream = Arc::new(Mutex::new(stream));
    let (keys, keys_upstream) = (input.try_clone()?, upstream.clone());
    thread::Builder::new().spawn(move || forward_input(keys, &keys_upstream))?;
    let terminal = input.try_clone()?;
    thread::Builder::new().spawn(move || follow_size(terminal, size, &upstream))?;
    io::copy(&mut downstream, &mut output)?;
    Ok(())
}

pub fn attach(name: String, history: u32) -> Result<(), Failure> {
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    if !isatty(&input) {
        return Err(Failure::NotATerminal);
    }
    let size = size_of(&input)?;
    let mut stream = Runtime::locate()?.connect()?.ok_or(Failure::UnknownTab)?;
    stream.write_all(
        Request::Attach {
            name,
            size,
            history,
        }
        .encode()
        .as_bytes(),
    )?;
    let mut downstream = BufReader::new(stream.try_clone()?);
    read_reply(&mut downstream)?;
    let cooked = tcgetattr(&input)?;
    let mut raw = cooked.clone();
    raw.make_raw();
    tcsetattr(&input, OptionalActions::Now, &raw)?;
    let relayed = relay(&input, output, stream, downstream, size);
    tcsetattr(&input, OptionalActions::Now, &cooked)?;
    relayed
}
