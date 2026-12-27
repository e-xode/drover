use crate::failure::{report, report_unless_closed, Failure};
use crate::names::tab_kind;
use crate::outbox::{locked, Batch, Outbox, Pace};
use crate::protocol::{read_frame, read_line, write_reply, Frame, Request, Size};
use crate::runtime::{same_user, Runtime};
use crate::tab::Tab;
use rustix::process::setsid;
use rustix::stdio::dup2_stdout;
use std::collections::BTreeMap;
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{self, Child};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const READY: &str = "ready";
pub const TABS_MAX: usize = 200;
const LOCK_ATTEMPTS: u32 = 100;
const LOCK_PAUSE: Duration = Duration::from_millis(20);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const STARTUP_GRACE: Duration = Duration::from_secs(10);
const REQUEST_PATIENCE: Duration = Duration::from_secs(5);
const WRITE_SIZE: usize = 64 * 1024;

#[derive(Default)]
struct State {
    tabs: BTreeMap<String, Arc<Tab>>,
    connections: usize,
}

pub struct Engine {
    runtime: Runtime,
    state: Mutex<State>,
}

struct Connection<'a>(&'a Engine);

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        locked(&self.0.state).connections -= 1;
        self.0.leave_if_idle();
    }
}

struct Watch {
    engine: Arc<Engine>,
    tab: Arc<Tab>,
    shell: Child,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.engine.forget(&self.tab);
        if let Err(error) = self.shell.wait() {
            report(error);
        }
    }
}

fn home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn deliver(tab: &Tab, outbox: &Outbox, mut stream: &UnixStream) {
    let mut pace = Pace::new(Instant::now());
    loop {
        let bytes = match outbox.next() {
            Batch::Closed => break,
            Batch::Resync => tab.snapshot_for(outbox),
            Batch::Data(bytes) => bytes,
        };
        for chunk in bytes.chunks(WRITE_SIZE) {
            if let Err(error) = stream.write_all(chunk) {
                report_unless_closed(&error);
                return close(stream);
            }
            thread::sleep(pace.pause_after(chunk.len(), Instant::now()));
        }
    }
    close(stream);
}

fn close(stream: &UnixStream) {
    if let Err(error) = stream.shutdown(Shutdown::Both) {
        report_unless_closed(&error);
    }
}

fn receive(tab: &Tab, reader: &mut BufReader<UnixStream>) -> Result<(), Failure> {
    while let Some(frame) = read_frame(reader)? {
        match frame {
            Frame::Input(bytes) => tab.write(&bytes)?,
            Frame::Resize(size) => tab.resize(size)?,
        }
    }
    Ok(())
}

impl Engine {
    fn leave_if_idle(&self) {
        let state = locked(&self.state);
        if state.tabs.is_empty() && state.connections == 0 {
            self.leave();
        }
    }

    fn leave(&self) -> ! {
        self.runtime.remove_socket();
        process::exit(0)
    }

    fn forget(&self, tab: &Arc<Tab>) {
        locked(&self.state)
            .tabs
            .retain(|_, kept| !Arc::ptr_eq(kept, tab));
        tab.close();
        self.leave_if_idle();
    }

    fn find(&self, name: &str) -> Result<Arc<Tab>, Failure> {
        locked(&self.state)
            .tabs
            .get(name)
            .cloned()
            .ok_or(Failure::UnknownTab)
    }

    fn list(&self) -> String {
        let state = locked(&self.state);
        state.tabs.iter().map(|(name, tab)| tab.row(name)).collect()
    }

    fn create(
        self: &Arc<Self>,
        name: String,
        directory: Option<String>,
        order: Option<u32>,
        size: Size,
    ) -> Result<(), Failure> {
        let kind = tab_kind(&name).ok_or(Failure::InvalidName)?;
        let directory = directory.map_or_else(home, PathBuf::from);
        if !directory.is_dir() {
            return Err(Failure::NoDirectory);
        }
        let mut state = locked(&self.state);
        if state.tabs.contains_key(&name) {
            return Err(Failure::NameTaken);
        }
        if state.tabs.len() >= TABS_MAX {
            return Err(Failure::TooManyTabs);
        }
        let (tab, shell) = Tab::start(&directory, size, order)?;
        if let Some(word) = kind.launch_word() {
            tab.write(format!("{word}\r").as_bytes())?;
        }
        state.tabs.insert(name, tab.clone());
        let watch = Watch {
            engine: self.clone(),
            tab,
            shell,
        };
        thread::spawn(move || {
            let watch = watch;
            watch.tab.relay();
        });
        Ok(())
    }

    fn kill(&self, name: &str) -> Result<(), Failure> {
        let tab = locked(&self.state)
            .tabs
            .remove(name)
            .ok_or(Failure::UnknownTab)?;
        tab.close();
        Ok(())
    }

    fn order(&self, position: u32, names: &[String]) {
        let state = locked(&self.state);
        for tab in names.iter().filter_map(|name| state.tabs.get(name)) {
            tab.set_order(position);
        }
    }

    fn rename(&self, pairs: &[(String, String)]) -> Result<(), Failure> {
        let mut state = locked(&self.state);
        let taken = pairs.iter().any(|(_, new)| state.tabs.contains_key(new));
        let repeated = pairs
            .iter()
            .enumerate()
            .any(|(index, (_, new))| pairs[..index].iter().any(|(_, earlier)| earlier == new));
        if taken || repeated {
            return Err(Failure::NameTaken);
        }
        for (old, new) in pairs {
            if let Some(tab) = state.tabs.remove(old) {
                state.tabs.insert(new.clone(), tab);
            }
        }
        Ok(())
    }

    fn stop(&self) -> ! {
        let tabs = std::mem::take(&mut locked(&self.state).tabs);
        for tab in tabs.values() {
            tab.close();
        }
        self.leave()
    }

    fn handle(self: &Arc<Self>, request: Request) -> Result<String, Failure> {
        match request {
            Request::List => return Ok(self.list()),
            Request::Has(name) => self.find(&name).map(|_| ())?,
            Request::New {
                name,
                directory,
                order,
                size,
            } => self.create(name, directory, order, size)?,
            Request::Kill(name) => self.kill(&name)?,
            Request::Title { name, title } => self.find(&name)?.set_title(title),
            Request::Order { position, names } => self.order(position, &names),
            Request::Rename(pairs) => self.rename(&pairs)?,
            Request::Attach { .. } | Request::Stop => return Err(Failure::Protocol),
        }
        Ok(String::new())
    }

    fn attach(
        &self,
        mut reader: BufReader<UnixStream>,
        stream: &UnixStream,
        name: &str,
        size: Size,
        history: u32,
    ) -> Result<(), Failure> {
        let tab = self.find(name)?;
        tab.resize(size)?;
        let outbox = tab.subscribe(history as usize).ok_or(Failure::UnknownTab)?;
        stream.set_read_timeout(None)?;
        write_reply(&mut &*stream, &Ok(String::new()))?;
        thread::scope(|scope| {
            scope.spawn(|| deliver(&tab, &outbox, stream));
            let received = receive(&tab, &mut reader);
            tab.unsubscribe(&outbox);
            if let Err(failure) = received {
                report(failure);
            }
        });
        Ok(())
    }

    fn answer(self: &Arc<Self>, stream: UnixStream) -> Result<(), Failure> {
        if !same_user(&stream) {
            return Err(Failure::UnsafeRuntime);
        }
        stream.set_read_timeout(Some(REQUEST_PATIENCE))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let request = read_line(&mut reader).and_then(|line| Request::parse(&line));
        let reply = match request {
            Ok(Request::Attach {
                name,
                size,
                history,
            }) => match self.attach(reader, &stream, &name, size, history) {
                Ok(()) => return Ok(()),
                Err(failure) => Err(failure),
            },
            Ok(Request::Stop) => {
                write_reply(&mut &stream, &Ok(String::new()))?;
                self.stop()
            }
            Ok(request) => self.handle(request),
            Err(failure) => Err(failure),
        };
        Ok(write_reply(&mut &stream, &reply)?)
    }

    fn welcome(self: &Arc<Self>, stream: UnixStream) {
        locked(&self.state).connections += 1;
        let engine = self.clone();
        thread::spawn(move || {
            let _connection = Connection(&engine);
            if let Err(failure) = engine.answer(stream) {
                report(failure);
            }
        });
    }
}

fn hold_the_lock(runtime: &Runtime) -> Result<Option<File>, Failure> {
    for _ in 0..LOCK_ATTEMPTS {
        if let Some(lock) = runtime.try_lock()? {
            return Ok(Some(lock));
        }
        if runtime.connect()?.is_some() {
            return Ok(None);
        }
        thread::sleep(LOCK_PAUSE);
    }
    Err(Failure::NotRunning)
}

fn announce() -> Result<(), Failure> {
    let mut output = io::stdout();
    writeln!(output, "{READY}")?;
    output.flush()?;
    let nowhere = OpenOptions::new().write(true).open("/dev/null")?;
    Ok(dup2_stdout(&nowhere)?)
}

fn leave_the_session() {
    if let Err(error) = setsid() {
        if error != rustix::io::Errno::PERM {
            report(error);
        }
    }
}

pub fn serve() -> Result<(), Failure> {
    let runtime = Runtime::locate()?;
    runtime.create()?;
    leave_the_session();
    env::set_current_dir("/")?;
    let Some(_lock) = hold_the_lock(&runtime)? else {
        return announce();
    };
    let listener = runtime.listen()?;
    let engine = Arc::new(Engine {
        runtime,
        state: Mutex::new(State::default()),
    });
    announce()?;
    let patient = engine.clone();
    thread::spawn(move || {
        thread::sleep(STARTUP_GRACE);
        patient.leave_if_idle();
    });
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => engine.welcome(stream),
            Err(error) => {
                report(error);
                thread::sleep(ACCEPT_PAUSE);
            }
        }
    }
    Ok(())
}
