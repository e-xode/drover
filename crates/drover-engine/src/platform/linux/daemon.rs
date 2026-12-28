use crate::failure::{report, report_unless_closed, Failure};
use crate::names::tab_kind;
use crate::outbox::{locked, Batch, Outbox, Pace};
use crate::protocol::{read_frame, read_line, write_reply, Frame, Request, Size};
use crate::runtime::{same_user, Identity, Runtime};
use crate::status::Reported;
use crate::tab::Tab;
use rustix::fs::inotify;
use rustix::io::read;
use rustix::net::shutdown;
use rustix::process::setsid;
use rustix::stdio::dup2_stdout;
use std::collections::BTreeMap;
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::mem;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

pub const READY: &str = "ready";
pub const TABS_MAX: usize = 200;
const LOCK_ATTEMPTS: u32 = 100;
const LOCK_PAUSE: Duration = Duration::from_millis(20);
const EVENTS_SIZE: usize = 4096;
const RECHECK: Duration = Duration::from_secs(2);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const STARTUP_GRACE: Duration = Duration::from_secs(10);
const REQUEST_PATIENCE: Duration = Duration::from_secs(5);
const WRITE_SIZE: usize = 64 * 1024;

#[derive(Default)]
struct State {
    tabs: BTreeMap<String, Arc<Tab>>,
    connections: usize,
    watches: usize,
}

struct Listening {
    listener: Arc<UnixListener>,
    identity: Identity,
    lock: File,
}

pub struct Engine {
    runtime: Runtime,
    state: Mutex<State>,
    listening: Mutex<Listening>,
    watcher: Option<OwnedFd>,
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
}

impl Watch {
    fn new(engine: &Arc<Engine>, tab: &Arc<Tab>) -> Self {
        locked(&engine.state).watches += 1;
        Self {
            engine: engine.clone(),
            tab: tab.clone(),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.engine.forget(&self.tab);
        locked(&self.engine.state).watches -= 1;
        self.engine.leave_if_idle();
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
        if state.tabs.is_empty() && state.connections == 0 && state.watches == 0 {
            let listening = locked(&self.listening);
            self.runtime.remove_socket(listening.identity);
            process::exit(0)
        }
    }

    fn forget(&self, tab: &Arc<Tab>) {
        locked(&self.state)
            .tabs
            .retain(|_, kept| !Arc::ptr_eq(kept, tab));
        tab.close();
    }

    fn find(&self, name: &str) -> Result<Arc<Tab>, Failure> {
        locked(&self.state)
            .tabs
            .get(name)
            .cloned()
            .ok_or(Failure::UnknownTab)
    }

    fn told(&self, token: &str, state: Reported) -> Result<(), Failure> {
        let found = locked(&self.state)
            .tabs
            .values()
            .find(|tab| tab.token() == token)
            .cloned();
        found.map(|tab| tab.told(state)).ok_or(Failure::UnknownTab)
    }

    fn list(&self) -> String {
        let tabs = locked(&self.state).tabs.clone();
        tabs.iter().map(|(name, tab)| tab.row(name)).collect()
    }

    fn admit(&self, name: &str) -> Result<MutexGuard<'_, State>, Failure> {
        let state = locked(&self.state);
        if state.tabs.contains_key(name) {
            Err(Failure::NameTaken)
        } else if state.tabs.len() >= TABS_MAX {
            Err(Failure::TooManyTabs)
        } else {
            Ok(state)
        }
    }

    fn launch(self: &Arc<Self>, tab: &Arc<Tab>, word: Option<&str>) -> Result<(), Failure> {
        let watch = Watch::new(self, tab);
        let (exited, exit) = UnixStream::pair()?;
        if let Some(word) = word {
            tab.write(format!("{word}\r").as_bytes())?;
        }
        let awaited = tab.clone();
        thread::Builder::new().spawn(move || {
            awaited.await_shell();
            drop(exit);
        })?;
        thread::Builder::new().spawn(move || {
            let watch = watch;
            watch.tab.relay(&exited);
            watch.engine.forget(&watch.tab);
            watch.tab.end_shell(&exited);
        })?;
        Ok(())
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
        drop(self.admit(&name)?);
        let tab = Tab::start(&directory, size, order)?;
        let admitted = self
            .admit(&name)
            .map(|mut state| drop(state.tabs.insert(name, tab.clone())));
        let launched = admitted.and_then(|()| self.launch(&tab, kind.launch_word()));
        if launched.is_err() {
            tab.abandon();
            tab.await_shell();
        }
        launched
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

    fn stop(&self) {
        let tabs = mem::take(&mut locked(&self.state).tabs);
        for tab in tabs.values() {
            tab.close();
        }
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
            Request::Stop => self.stop(),
            Request::Report { tab, state } => self.told(&tab, state)?,
            Request::Attach { .. } | Request::Hooks { .. } => return Err(Failure::Protocol),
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
        let greeted = stream
            .set_read_timeout(None)
            .and_then(|()| write_reply(&mut &*stream, &Ok(String::new())));
        if greeted.is_ok() {
            if let Err(failure) = follow(&tab, &outbox, stream, &mut reader) {
                report(failure);
            }
        }
        tab.unsubscribe(&outbox);
        Ok(greeted?)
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
            Ok(request) => self.handle(request),
            Err(failure) => Err(failure),
        };
        Ok(write_reply(&mut &stream, &reply)?)
    }

    fn welcome(self: &Arc<Self>, stream: UnixStream) {
        locked(&self.state).connections += 1;
        let engine = self.clone();
        let answering = thread::Builder::new().spawn(move || {
            let _connection = Connection(&engine);
            if let Err(failure) = engine.answer(stream) {
                report(failure);
            }
        });
        if let Err(error) = answering {
            report(error);
            drop(Connection(self));
        }
    }

    fn listens_on(&self, listener: &Arc<UnixListener>) -> bool {
        Arc::ptr_eq(&locked(&self.listening).listener, listener)
    }

    fn accept(self: &Arc<Self>, listener: &Arc<UnixListener>) {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => self.welcome(stream),
                Err(_) if !self.listens_on(listener) => return,
                Err(error) => {
                    report(error);
                    thread::sleep(ACCEPT_PAUSE);
                }
            }
        }
    }

    fn start_accepting(self: &Arc<Self>, listener: Arc<UnixListener>) -> io::Result<()> {
        let engine = self.clone();
        thread::Builder::new()
            .spawn(move || engine.accept(&listener))
            .map(drop)
    }

    fn regain(&self) -> Result<(), Failure> {
        self.runtime.create()?;
        if self.runtime.holds(&locked(&self.listening).lock)? {
            return Ok(());
        }
        let lock = self.runtime.wait_for_the_lock()?;
        locked(&self.listening).lock = lock;
        Ok(())
    }

    fn watch(&self) -> bool {
        let watched = self
            .watcher
            .as_ref()
            .map(|watcher| self.runtime.watch(watcher));
        if let Some(Err(failure)) = &watched {
            report(failure);
        }
        matches!(watched, Some(Ok(())))
    }

    fn repair(self: &Arc<Self>) -> Result<bool, Failure> {
        self.regain()?;
        let mut listening = locked(&self.listening);
        if !self.runtime.holds(&listening.lock)? {
            return Err(Failure::Unreachable);
        }
        let watched = self.watch();
        if self.runtime.socket_is(listening.identity)? {
            return Ok(watched);
        }
        let (listener, identity) = self.runtime.listen()?;
        let listener = Arc::new(listener);
        if let Err(error) = self.start_accepting(listener.clone()) {
            self.runtime.remove_socket(identity);
            return Err(error.into());
        }
        let retired = mem::replace(&mut listening.listener, listener);
        listening.identity = identity;
        drop(listening);
        shutdown(&*retired, rustix::net::Shutdown::Both)?;
        Ok(watched)
    }

    fn wait_for_a_change(&self, watched: bool) {
        let Some(watcher) = self.watcher.as_ref().filter(|_| watched) else {
            return thread::sleep(RECHECK);
        };
        if let Err(error) = read(watcher, &mut [0u8; EVENTS_SIZE]) {
            report(error);
            thread::sleep(ACCEPT_PAUSE);
        }
    }

    fn keep_reachable(self: &Arc<Self>) -> ! {
        loop {
            let watched = match self.repair() {
                Ok(watched) => watched,
                Err(failure) => {
                    report(failure);
                    false
                }
            };
            self.wait_for_a_change(watched);
        }
    }
}

fn follow(
    tab: &Tab,
    outbox: &Outbox,
    stream: &UnixStream,
    reader: &mut BufReader<UnixStream>,
) -> Result<(), Failure> {
    thread::scope(|scope| {
        thread::Builder::new().spawn_scoped(scope, || deliver(tab, outbox, stream))?;
        let received = receive(tab, reader);
        outbox.close();
        received
    })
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

fn leave_if_unused(engine: Arc<Engine>) -> io::Result<()> {
    thread::Builder::new()
        .spawn(move || {
            thread::sleep(STARTUP_GRACE);
            engine.leave_if_idle();
        })
        .map(drop)
}

pub fn serve() -> Result<(), Failure> {
    let runtime = Runtime::locate()?;
    runtime.create()?;
    leave_the_session();
    env::set_current_dir("/")?;
    let Some(lock) = hold_the_lock(&runtime)? else {
        return announce();
    };
    let (listener, identity) = runtime.listen()?;
    let listener = Arc::new(listener);
    let engine = Arc::new(Engine {
        runtime,
        state: Mutex::new(State::default()),
        listening: Mutex::new(Listening {
            listener: listener.clone(),
            identity,
            lock,
        }),
        watcher: inotify::init(inotify::CreateFlags::CLOEXEC)
            .map_err(report)
            .ok(),
    });
    let started = engine
        .start_accepting(listener)
        .and_then(|()| leave_if_unused(engine.clone()));
    if let Err(error) = started {
        engine.runtime.remove_socket(identity);
        return Err(error.into());
    }
    announce()?;
    engine.keep_reachable()
}
