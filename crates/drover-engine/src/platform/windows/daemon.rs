use crate::failure::{report, report_unless_closed, Failure};
use crate::names::tab_kind;
use crate::outbox::{locked, Batch, Outbox, Pace};
use crate::protocol::{read_frame, read_line, write_reply, Frame, Request, Size};
use crate::runtime::Runtime;
use crate::shell::launch_word;
use crate::status::Reported;
use crate::tab::{running, Tab};
use drover_winsys::{Listener, Pipe};
use std::collections::BTreeMap;
use std::env;
use std::io::{self, BufReader, Read, Write};
use std::mem;
use std::path::PathBuf;
use std::process;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

pub const READY: &str = "ready";
pub const TABS_MAX: usize = 200;
const HOME_VARIABLE: &str = "USERPROFILE";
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

pub struct Engine {
    runtime: Runtime,
    state: Mutex<State>,
}

pub struct Stream(pub Arc<Pipe>);

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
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

fn home() -> Result<PathBuf, Failure> {
    env::var_os(HOME_VARIABLE)
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Failure::NoDirectory)
}

fn close(pipe: &Pipe) {
    if let Err(error) = pipe.hang_up() {
        report_unless_closed(&error);
    }
}

fn deliver(tab: &Tab, outbox: &Outbox, pipe: &Arc<Pipe>) {
    let mut pace = Pace::new(Instant::now());
    let mut stream = Stream(pipe.clone());
    loop {
        let bytes = match outbox.next() {
            Batch::Closed => break,
            Batch::Resync => tab.snapshot_for(outbox),
            Batch::Data(bytes) => bytes,
        };
        for chunk in bytes.chunks(WRITE_SIZE) {
            if let Err(error) = stream.write_all(chunk) {
                report_unless_closed(&error);
                return close(pipe);
            }
            thread::sleep(pace.pause_after(chunk.len(), Instant::now()));
        }
    }
    close(pipe);
}

fn receive(tab: &Tab, reader: &mut BufReader<Stream>) -> Result<(), Failure> {
    while let Some(frame) = read_frame(reader)? {
        match frame {
            Frame::Input(bytes) => tab.write(&bytes)?,
            Frame::Resize(size) => tab.resize(size)?,
        }
    }
    Ok(())
}

fn follow(
    tab: &Tab,
    outbox: &Outbox,
    pipe: &Arc<Pipe>,
    reader: &mut BufReader<Stream>,
) -> Result<(), Failure> {
    thread::scope(|scope| {
        thread::Builder::new().spawn_scoped(scope, || deliver(tab, outbox, pipe))?;
        let received = receive(tab, reader);
        outbox.close();
        received
    })
}

impl Engine {
    fn leave_if_idle(&self) {
        let state = locked(&self.state);
        if state.tabs.is_empty() && state.connections == 0 && state.watches == 0 {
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
        let running = running();
        tabs.iter()
            .map(|(name, tab)| tab.row(name, &running))
            .collect()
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
        if let Some(word) = word {
            tab.write(format!("{word}\r").as_bytes())?;
        }
        let awaited = tab.clone();
        thread::Builder::new().spawn(move || {
            awaited.await_shell();
            awaited.release_console();
        })?;
        thread::Builder::new().spawn(move || {
            let watch = watch;
            watch.tab.relay();
            watch.engine.forget(&watch.tab);
            watch.tab.end_shell();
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
        let directory = directory.map_or_else(home, |directory| Ok(PathBuf::from(directory)))?;
        if !directory.is_dir() {
            return Err(Failure::NoDirectory);
        }
        drop(self.admit(&name)?);
        let tab = Tab::start(&directory, size, order)?;
        let admitted = self
            .admit(&name)
            .map(|mut state| drop(state.tabs.insert(name, tab.clone())));
        let launched = admitted.and_then(|()| self.launch(&tab, launch_word(kind, &directory)));
        if launched.is_err() {
            tab.abandon();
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
        mut reader: BufReader<Stream>,
        pipe: &Arc<Pipe>,
        name: &str,
        size: Size,
        history: u32,
    ) -> Result<(), Failure> {
        let tab = self.find(name)?;
        tab.resize(size)?;
        let outbox = tab.subscribe(history as usize).ok_or(Failure::UnknownTab)?;
        pipe.set_patience(None);
        let greeted = write_reply(&mut Stream(pipe.clone()), &Ok(String::new()));
        if greeted.is_ok() {
            if let Err(failure) = follow(&tab, &outbox, pipe, &mut reader) {
                report(failure);
            }
        }
        tab.unsubscribe(&outbox);
        Ok(greeted?)
    }

    fn answer(self: &Arc<Self>, pipe: Arc<Pipe>) -> Result<(), Failure> {
        pipe.set_patience(Some(REQUEST_PATIENCE));
        let mut reader = BufReader::new(Stream(pipe.clone()));
        let line = read_line(&mut reader)?;
        if !self.runtime.admits(&pipe) {
            return Err(Failure::UnsafeRuntime);
        }
        let reply = match Request::parse(&line) {
            Ok(Request::Attach {
                name,
                size,
                history,
            }) => match self.attach(reader, &pipe, &name, size, history) {
                Ok(()) => return Ok(()),
                Err(failure) => Err(failure),
            },
            Ok(request) => self.handle(request),
            Err(failure) => Err(failure),
        };
        write_reply(&mut Stream(pipe.clone()), &reply)?;
        Ok(pipe.finish()?)
    }

    fn welcome(self: &Arc<Self>, pipe: Pipe) {
        locked(&self.state).connections += 1;
        let engine = self.clone();
        let answering = thread::Builder::new().spawn(move || {
            let _connection = Connection(&engine);
            if let Err(failure) = engine.answer(Arc::new(pipe)) {
                report(failure);
            }
        });
        if let Err(error) = answering {
            report(error);
            drop(Connection(self));
        }
    }

    fn accept(self: &Arc<Self>, mut listener: Listener) -> ! {
        loop {
            match listener.accept() {
                Ok(pipe) => self.welcome(pipe),
                Err(error) => {
                    report(error);
                    thread::sleep(ACCEPT_PAUSE);
                }
            }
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
    let Some(listener) = runtime.listen()? else {
        return Ok(());
    };
    let engine = Arc::new(Engine {
        runtime,
        state: Mutex::new(State::default()),
    });
    leave_if_unused(engine.clone())?;
    engine.accept(listener)
}
