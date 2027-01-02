use crate::claude;
use crate::conversation;
use crate::daemon::READY;
use crate::failure::{past_a_leaving_daemon, report, report_unless_closed, Failure};
use crate::keeper::{self, typed_by_a_person, Listed};
use crate::kept::{self, Word, KEPT_ROW, UNSAVED_ROW};
use crate::outbox::locked;
use crate::procfs::{agent_of, device_of, ours, place_of, processes, program_of};
use crate::protocol::{
    read_reply, resize_payload, write_frame, Request, Size, INPUT_FRAME, RESIZE_FRAME,
};
use crate::pty::{size_of, OWN_EXECUTABLE};
use crate::runtime::Runtime;
use rustix::termios::{isatty, tcgetattr, tcsetattr, OptionalActions};
use std::cell::{Cell, OnceCell};
use std::fs::File;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const SERVE_COMMAND: &str = "serve";
const SIZE_CHECK: Duration = Duration::from_millis(100);
const REACH_ATTEMPTS: u32 = 150;
const REPLY_PATIENCE: Duration = Duration::from_secs(10);
const REACH_PAUSE: Duration = Duration::from_millis(20);
const INPUT_SIZE: usize = 16 * 1024;

fn exchange(mut stream: UnixStream, request: &Request) -> Result<String, Failure> {
    stream.set_read_timeout(Some(REPLY_PATIENCE))?;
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

fn reach(runtime: &Runtime) -> Result<UnixStream, Failure> {
    for _ in 0..REACH_ATTEMPTS {
        if let Some(stream) = runtime.connect()? {
            return Ok(stream);
        }
        if !runtime.daemon_lives()? {
            return Err(Failure::NotRunning);
        }
        thread::sleep(REACH_PAUSE);
    }
    Err(Failure::Unreachable)
}

fn reach_kept(runtime: &Runtime) -> Result<UnixStream, Failure> {
    match reach(runtime) {
        Err(Failure::NotRunning) if runtime.kept().and_then(kept::waiting).is_some() => {
            runtime.create()?;
            reach_starting(runtime)
        }
        reached => reached,
    }
}

fn at_rest(runtime: &Runtime, request: &Request) -> Option<Result<String, Failure>> {
    let answer = kept::answer_at_rest(runtime.kept()?, None, request)?;
    matches!(reach(runtime), Err(Failure::NotRunning)).then_some(answer)
}

fn terminal_held_by(process: i32) -> Option<u64> {
    let terminal = place_of(process).filter(|_| ours(process))?.terminal;
    (terminal != 0).then_some(terminal)
}

fn tab_of(process: i32, listed: &[Listed]) -> Option<&Listed> {
    let terminal = terminal_held_by(process)?;
    listed
        .iter()
        .find(|tab| device_of(&tab.terminal) == Some(terminal))
}

fn agents_by_terminal() -> Vec<(u64, Word)> {
    processes()
        .filter_map(|process| {
            let word = agent_of(process).and_then(Word::parse)?;
            Some((terminal_held_by(process)?, word))
        })
        .collect()
}

fn claude_on(listed: &[Listed]) -> Option<(i32, (PathBuf, Vec<String>))> {
    processes()
        .filter(|process| agent_of(*process) == Some("claude"))
        .filter(|process| tab_of(*process, listed).is_some())
        .find_map(|process| Some((process, program_of(process)?)))
}

fn conversations_on(listed: &[Listed]) -> Vec<(String, String)> {
    let Some((asked, (program, leading))) = claude_on(listed) else {
        return Vec::new();
    };
    claude::ask(&program, &leading, || ours(asked))
        .into_iter()
        .filter_map(|conversation| {
            let tab = tab_of(i32::try_from(conversation.process).ok()?, listed)?;
            Some((tab.name.clone(), conversation.id))
        })
        .collect()
}

fn adopt(path: &Path, rows: &str) -> bool {
    let seen = OnceCell::new();
    let runs = |tab: &Listed, word| {
        device_of(&tab.terminal).is_some_and(|terminal| {
            seen.get_or_init(agents_by_terminal)
                .contains(&(terminal, word))
        })
    };
    keeper::adopt(path, rows, None, runs, conversations_on)
}

fn saved_or_said(saved: bool, reply: String) -> Result<String, Failure> {
    saved.then_some(reply).ok_or(Failure::ListNotSaved)
}

fn without_the_marker(body: &str) -> String {
    body.split_inclusive('\n')
        .filter(|line| line.trim_end() != KEPT_ROW)
        .collect()
}

fn ask_through(
    reached: impl Fn() -> Result<UnixStream, Failure>,
    request: &Request,
) -> Result<String, Failure> {
    let ask = || exchange(reached()?, request);
    match request {
        Request::Stop => ask(),
        _ => past_a_leaving_daemon(ask),
    }
}

fn start_daemon(runtime: &Runtime) -> Result<(), Failure> {
    let mut daemon = Command::new(OWN_EXECUTABLE)
        .args(runtime.serving())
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

fn reach_starting(runtime: &Runtime) -> Result<UnixStream, Failure> {
    match reach(runtime) {
        Err(Failure::NotRunning) => {
            start_daemon(runtime)?;
            reach(runtime)
        }
        reached => reached,
    }
}

pub fn ensure_running() -> Result<String, Failure> {
    let runtime = Runtime::locate()?;
    runtime.create()?;
    reach_starting(&runtime).map(|_| format!("{READY}\n"))
}

fn unless_absent(reply: Result<String, Failure>) -> Result<Option<String>, Failure> {
    match reply {
        Ok(body) => Ok(Some(body)),
        Err(Failure::NotRunning) => Ok(None),
        Err(failure) => Err(failure),
    }
}

fn stopped(request: &Request, reply: Result<String, Failure>) -> Result<String, Failure> {
    match reply {
        Err(Failure::Protocol | Failure::Io(_)) if *request == Request::Stop => Ok(String::new()),
        reply => reply,
    }
}

type Joined = (UnixStream, BufReader<UnixStream>);

fn join(reached: Result<UnixStream, Failure>, request: &Request) -> Result<Joined, Failure> {
    let mut stream = reached?;
    stream.write_all(request.encode().as_bytes())?;
    let mut downstream = BufReader::new(stream.try_clone()?);
    read_reply(&mut downstream)?;
    Ok((stream, downstream))
}

pub struct Daemons {
    current: Runtime,
    earlier: Runtime,
    earlier_left: Cell<bool>,
}

impl Daemons {
    pub fn new(current: Runtime, earlier: Runtime) -> Self {
        Self {
            current,
            earlier,
            earlier_left: Cell::new(false),
        }
    }

    pub fn locate() -> Result<Self, Failure> {
        Ok(Self::new(Runtime::locate()?, Runtime::earlier()?))
    }

    fn reach_earlier(&self) -> Result<UnixStream, Failure> {
        if self.earlier_left.get() {
            return Err(Failure::NotRunning);
        }
        let reached = reach(&self.earlier);
        self.earlier_left
            .set(matches!(reached, Err(Failure::NotRunning)));
        reached
    }

    fn ask_current(&self, request: &Request) -> Result<String, Failure> {
        match request {
            Request::Stop | Request::Report { .. } | Request::Said { .. } => {
                ask_through(|| reach(&self.current), request)
            }
            _ => at_rest(&self.current, request)
                .unwrap_or_else(|| ask_through(|| reach_kept(&self.current), request)),
        }
    }

    fn taken_over(&self, request: &Request, body: String) -> String {
        if *request != Request::List {
            return body;
        }
        if body.lines().any(|line| line == KEPT_ROW) {
            return without_the_marker(&body);
        }
        match self.current.kept() {
            Some(path) if !adopt(path, &body) => format!("{body}{UNSAVED_ROW}\n"),
            _ => body,
        }
    }

    fn ask_earlier(&self, request: &Request) -> Result<String, Failure> {
        ask_through(|| self.reach_earlier(), request)
    }

    fn ask_the_owner(&self, request: &Request) -> Result<String, Failure> {
        match self.ask_current(request) {
            Err(Failure::UnknownTab | Failure::NotRunning) => self.ask_earlier(request),
            reply => reply,
        }
    }

    fn ask_both(&self, request: &Request) -> Result<String, Failure> {
        let current = unless_absent(stopped(request, self.ask_current(request)))?
            .map(|body| self.taken_over(request, body));
        let earlier = unless_absent(stopped(request, self.ask_earlier(request)))?;
        if *request == Request::Stop {
            self.current.kept().into_iter().for_each(kept::delete);
        }
        match (current, earlier) {
            (None, None) => Err(Failure::NotRunning),
            (current, earlier) => Ok(current.into_iter().chain(earlier).collect()),
        }
    }

    fn holds(&self, name: &str) -> Result<bool, Failure> {
        match self.ask_the_owner(&Request::Has(name.to_string())) {
            Ok(_) => Ok(true),
            Err(Failure::UnknownTab | Failure::NotRunning) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    fn rename(&self, pairs: &[(String, String)]) -> Result<String, Failure> {
        for (_, renamed) in pairs {
            if self.holds(renamed)? {
                return Err(Failure::NameTaken);
            }
        }
        let renamed = self.ask_both(&Request::Rename(pairs.to_vec()))?;
        if let Some(path) = self.current.kept() {
            keeper::follow_renamed(path, pairs);
        }
        Ok(renamed)
    }

    fn still_listed(&self) -> Option<String> {
        let listed = |reply| {
            unless_absent(reply)
                .map(Option::unwrap_or_default)
                .map_err(report)
                .ok()
        };
        let current = listed(ask_through(|| reach(&self.current), &Request::List))?;
        let earlier = listed(self.ask_earlier(&Request::List))?;
        Some(current + &earlier)
    }

    fn create(&self, name: &str, request: &Request) -> Result<String, Failure> {
        match self.ask_earlier(&Request::Has(name.to_string())) {
            Ok(_) => return Err(Failure::NameTaken),
            Err(Failure::UnknownTab | Failure::NotRunning) => {}
            Err(failure) => return Err(failure),
        }
        self.current.create()?;
        match exchange(reach_starting(&self.current)?, request) {
            Err(Failure::Protocol | Failure::Io(_)) => {
                exchange(reach_starting(&self.current)?, request)
            }
            reply => reply,
        }
    }

    pub fn ask(&self, request: &Request) -> Result<String, Failure> {
        match request {
            Request::List | Request::Order { .. } | Request::Stop => self.ask_both(request),
            Request::Rename(pairs) => self.rename(pairs),
            Request::New { name, .. } => self.create(name, request),
            Request::Kill(name) => {
                let killed = self.ask_the_owner(request)?;
                let saved = self
                    .current
                    .kept()
                    .is_none_or(|path| keeper::forget_killed(path, name, || self.still_listed()));
                saved_or_said(saved, killed)
            }
            Request::Has(_)
            | Request::Title { .. }
            | Request::Report { .. }
            | Request::Said { .. }
            | Request::Reply { .. } => self.ask_the_owner(request),
            Request::Attach { .. } | Request::Hooks { .. } | Request::Machine(_) => {
                Err(Failure::Protocol)
            }
        }
    }

    fn join(&self, request: &Request) -> Result<Joined, Failure> {
        match past_a_leaving_daemon(|| join(reach_kept(&self.current), request)) {
            Err(Failure::UnknownTab | Failure::NotRunning) => {
                match past_a_leaving_daemon(|| join(self.reach_earlier(), request)) {
                    Err(Failure::NotRunning) => Err(Failure::UnknownTab),
                    joined => joined,
                }
            }
            joined => joined,
        }
    }
}

fn send_keys(terminal: &File, upstream: &mut impl Write, keys: &[u8]) -> io::Result<()> {
    if typed_by_a_person(keys) {
        match size_of(terminal) {
            Ok(size) => write_frame(upstream, RESIZE_FRAME, &resize_payload(size))?,
            Err(failure) => report(failure),
        }
    }
    write_frame(upstream, INPUT_FRAME, keys)
}

fn forward_input(mut input: File, upstream: &Mutex<UnixStream>) {
    let mut buffer = vec![0u8; INPUT_SIZE];
    loop {
        let sent = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => send_keys(&input, &mut *locked(upstream), &buffer[..read]),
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

fn own(descriptor: impl AsFd) -> Result<File, Failure> {
    Ok(File::from(descriptor.as_fd().try_clone_to_owned()?))
}

pub fn attach(name: String, history: u32) -> Result<(), Failure> {
    let (input, output) = (own(io::stdin())?, own(io::stdout())?);
    if !isatty(&input) {
        return Err(Failure::NotATerminal);
    }
    let size = size_of(&input)?;
    let request = Request::Attach {
        name,
        size,
        history,
    };
    let (stream, downstream) = Daemons::locate()?.join(&request)?;
    let cooked = tcgetattr(&input)?;
    let mut raw = cooked.clone();
    raw.make_raw();
    tcsetattr(&input, OptionalActions::Now, &raw)?;
    let relayed = relay(&input, output, stream, downstream, size);
    tcsetattr(&input, OptionalActions::Now, &cooked)?;
    relayed
}

fn pour(mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut buffer = vec![0u8; INPUT_SIZE];
    loop {
        match from.read(&mut buffer)? {
            0 => return Ok(()),
            read => to.write_all(&buffer[..read])?,
        }
    }
}

fn forward_frames(input: File, upstream: UnixStream) {
    if let Err(error) = pour(input, &upstream) {
        report_unless_closed(&error);
    }
    if let Err(error) = upstream.shutdown(Shutdown::Both) {
        report_unless_closed(&error);
    }
}

pub fn attach_frames(name: String, size: Size, history: u32) -> Result<(), Failure> {
    let (input, output) = (own(io::stdin())?, own(io::stdout())?);
    let request = Request::Attach {
        name,
        size,
        history,
    };
    let (stream, downstream) = Daemons::locate()?.join(&request)?;
    thread::Builder::new().spawn(move || forward_frames(input, stream))?;
    pour(downstream, output)?;
    Ok(())
}

pub fn converse(
    ask: impl Fn(Request) -> Result<String, Failure>,
    version: &str,
) -> Result<(), Failure> {
    let (input, output) = (BufReader::new(own(io::stdin())?), own(io::stdout())?);
    conversation::converse(input, output, ask, version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty::open_pair;
    use std::os::fd::OwnedFd;
    use std::time::Instant;

    fn started(script: &Path, slave: &OwnedFd, takes_the_terminal: bool) -> std::process::Child {
        let mut command = Command::new("setsid");
        if takes_the_terminal {
            command.arg("--ctty");
        }
        let child = command
            .arg("sh")
            .arg(script)
            .stdin(slave.try_clone().unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while agent_of(child.id() as i32) != Some("claude") && Instant::now() < deadline {
            thread::sleep(REACH_PAUSE);
        }
        assert_eq!(agent_of(child.id() as i32), Some("claude"));
        child
    }

    #[test]
    fn a_program_is_found_on_the_terminal_that_controls_it_and_no_other() {
        let (_master, slave, terminal) = open_pair().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("claude");
        std::fs::write(&script, "sleep 30\ntrue\n").unwrap();
        let listed = [Listed {
            name: "drv_a_claude_1".to_string(),
            terminal,
        }];
        for takes_the_terminal in [false, true] {
            let mut claude = started(&script, &slave, takes_the_terminal);
            let deadline = Instant::now() + Duration::from_secs(2);
            while takes_the_terminal && claude_on(&listed).is_none() && Instant::now() < deadline {
                thread::sleep(REACH_PAUSE);
            }
            assert_eq!(claude_on(&listed).is_some(), takes_the_terminal);
            claude.kill().unwrap();
            claude.wait().unwrap();
        }
    }
}
