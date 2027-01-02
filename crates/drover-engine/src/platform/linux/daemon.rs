use crate::claude::{self, Conversation};
use crate::failure::{report, report_unless_closed, Failure};
use crate::keeper::{
    folders_there, keep_up_to_date, type_in_turn, typed_by_a_person, Asking, Ending, Keeper,
    Planned, Stir, Typing, PRESENCE_PATIENCE, SURVIVAL,
};
use crate::kept::{Entry, Word, KEPT_ROW, UNSAVED_ROW};
use crate::names::tab_kind;
use crate::outbox::{locked, Batch, Outbox, Pace};
use crate::procfs::{group_of, ours, program_of};
use crate::protocol::{read_frame, read_line, write_reply, Frame, Request, Size};
use crate::reply::Text;
use crate::runtime::{same_user, Identity, Runtime};
use crate::status::Reported;
use crate::tab::Tab;
use rustix::fs::inotify;
use rustix::io::read;
use rustix::net::shutdown;
use rustix::process::setsid;
use rustix::stdio::dup2_stdout;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::mem;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc::{channel, Receiver};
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
const RESTORED_SIZE: Size = Size { cols: 80, rows: 24 };
const ENDING_GRACE: Duration = Duration::from_secs(2);
const STATUS_PATIENCE: Duration = Duration::from_secs(20);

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
    keeper: Mutex<Keeper>,
    stirred: Arc<Stir>,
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

fn never_frozen() -> bool {
    false
}

fn there(folders: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    folders_there(folders, PRESENCE_PATIENCE, |folder| {
        Path::new(folder).is_dir()
    })
}

fn home_text() -> String {
    home().to_string_lossy().into_owned()
}

fn type_word(tab: &Tab, word: &str) -> io::Result<()> {
    tab.write(format!("{word}\r").as_bytes())
}

struct Seen {
    tab: Arc<Tab>,
    facts: crate::keeper::Facts,
    wrote: bool,
}

fn conversations_of(seen: &[Seen]) -> Vec<(String, u32, Conversation)> {
    let claude = || {
        seen.iter()
            .filter(|seen| seen.facts.agent == Some(Word::Claude))
    };
    let Some((asked, (program, leading))) = claude().find_map(|seen| {
        let process = i32::try_from(seen.facts.process).ok()?;
        Some((process, program_of(process)?))
    }) else {
        return Vec::new();
    };
    claude::ask(&program, &leading, || ours(asked))
        .into_iter()
        .filter_map(|conversation| {
            let process = i32::try_from(conversation.process).ok()?;
            let group = group_of(process).map(i32::unsigned_abs);
            let seen = claude().find(|seen| {
                seen.facts.process == conversation.process || Some(seen.facts.process) == group
            })?;
            Some((
                seen.tab.token().to_string(),
                seen.facts.process,
                conversation,
            ))
        })
        .collect()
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

fn receive(tab: &Tab, outbox: &Outbox, reader: &mut BufReader<UnixStream>) -> Result<(), Failure> {
    while let Some(frame) = read_frame(reader)? {
        match frame {
            Frame::Input(bytes) => {
                if typed_by_a_person(&bytes) {
                    tab.latest(outbox, None);
                }
                tab.input(&bytes)?
            }
            Frame::Resize(size) => tab.latest(outbox, Some(size)),
        }
    }
    Ok(())
}

impl Engine {
    fn holding(
        runtime: Runtime,
        listener: Arc<UnixListener>,
        identity: Identity,
        lock: File,
    ) -> Self {
        let kept = runtime.kept().map(Path::to_path_buf);
        Self {
            runtime,
            state: Mutex::new(State::default()),
            listening: Mutex::new(Listening {
                listener,
                identity,
                lock,
            }),
            watcher: inotify::init(inotify::CreateFlags::CLOEXEC)
                .map_err(report)
                .ok(),
            keeper: Mutex::new(Keeper::open(kept, never_frozen)),
            stirred: Arc::default(),
        }
    }

    fn leave_if_idle(&self) {
        let state = locked(&self.state);
        if state.tabs.is_empty() && state.connections == 0 && state.watches == 0 {
            let listening = locked(&self.listening);
            let _written = locked(&self.keeper);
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

    fn of_token(&self, token: &str) -> Result<Arc<Tab>, Failure> {
        locked(&self.state)
            .tabs
            .values()
            .find(|tab| tab.token() == token)
            .cloned()
            .ok_or(Failure::UnknownTab)
    }

    fn told(&self, token: &str, state: Reported) -> Result<(), Failure> {
        self.of_token(token).map(|tab| tab.told(state))
    }

    fn said(&self, token: &str, text: Text) -> Result<(), Failure> {
        self.of_token(token).map(|tab| tab.said(text))
    }

    fn list(&self) -> String {
        let tabs = locked(&self.state).tabs.clone();
        let rows: String = tabs.iter().map(|(name, tab)| tab.row(name)).collect();
        let unsaved = if locked(&self.keeper).unsaved() {
            format!("{UNSAVED_ROW}\n")
        } else {
            String::new()
        };
        format!("{rows}{unsaved}{KEPT_ROW}\n")
    }

    fn type_words(&self, typing: Vec<(Arc<Tab>, String)>) {
        type_in_turn(
            typing,
            |tab, word| {
                let typing = tab.type_unless_touched(word);
                if matches!(typing, Ok(Typing::Done)) {
                    locked(&self.keeper).typed(tab.token());
                }
                typing
            },
            |tab| locked(&self.keeper).skipped(tab.token()),
        );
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
            type_word(tab, word)?;
        }
        let awaited = tab.clone();
        let (ended, ending) = channel();
        thread::Builder::new().spawn(move || {
            if ended.send(awaited.await_shell()).is_err() {
                report("nothing waited for the end of a shell");
            }
            drop(exit);
        })?;
        thread::Builder::new().spawn(move || {
            let watch = watch;
            watch.tab.relay(&exited);
            watch.engine.forget(&watch.tab);
            watch.tab.end_shell(&exited);
            watch.engine.let_go(&watch.tab, &ending);
        })?;
        Ok(())
    }

    fn let_go(self: &Arc<Self>, tab: &Tab, ending: &Receiver<Ending>) {
        if !locked(&self.keeper).holds(tab.token()) {
            return;
        }
        let ending = ending
            .recv_timeout(STATUS_PATIENCE)
            .unwrap_or(Ending::Killed);
        {
            let mut keeper = locked(&self.keeper);
            if ending == Ending::ByItself && keeper.brief(tab.token()) {
                return keeper.unbind(tab.token());
            }
        }
        thread::sleep(ENDING_GRACE);
        match ending {
            Ending::ByItself => locked(&self.keeper).ended(tab.token()),
            Ending::Killed => self.reopen(tab.token()),
        }
    }

    fn reopen(self: &Arc<Self>, token: &str) {
        let Some((folder, name)) = ({
            let mut keeper = locked(&self.keeper);
            keeper
                .reopening(token)
                .map(|name| (keeper.folder_of(&name), name))
        }) else {
            return;
        };
        let there = there(folder);
        let planned = locked(&self.keeper).again(
            &name,
            &home_text(),
            |directory| there.contains(directory),
            claude::has_transcript,
        );
        let Some(planned) = planned else {
            return;
        };
        match self.bring_back(&planned) {
            Ok(tab) => self.type_words(planned.word.map(|word| (tab, word)).into_iter().collect()),
            Err(failure) => report(failure),
        }
    }

    fn bring_back(self: &Arc<Self>, planned: &Planned) -> Result<Arc<Tab>, Failure> {
        drop(self.admit(&planned.name)?);
        let directory = Path::new(&planned.open_at);
        let tab = Tab::start(directory, RESTORED_SIZE, planned.order, &self.stirred)?;
        tab.set_title(planned.title.clone());
        let admitted = self.admit(&planned.name).and_then(|mut state| {
            let bound = locked(&self.keeper).bind(&planned.name, tab.token(), planned.hold.clone());
            if !bound {
                return Err(Failure::UnknownTab);
            }
            state.tabs.insert(planned.name.clone(), tab.clone());
            Ok(())
        });
        let launched = admitted.and_then(|()| self.launch(&tab, None));
        if let Err(failure) = launched {
            locked(&self.keeper).unbind(tab.token());
            tab.abandon();
            tab.await_shell();
            return Err(failure);
        }
        Ok(tab)
    }

    fn restore(self: &Arc<Self>) -> io::Result<()> {
        let folders = locked(&self.keeper).folders();
        let there = there(folders);
        let planned = locked(&self.keeper).restoring(
            &home_text(),
            |directory| there.contains(directory),
            claude::has_transcript,
        );
        if planned.is_empty() {
            return Ok(());
        }
        let mut typing = Vec::new();
        for planned in planned {
            match self.bring_back(&planned) {
                Ok(tab) => typing.extend(planned.word.map(|word| (tab, word))),
                Err(failure) => report(failure),
            }
        }
        let engine = self.clone();
        thread::Builder::new().spawn(move || engine.type_words(typing))?;
        let engine = self.clone();
        thread::Builder::new()
            .spawn(move || {
                thread::sleep(SURVIVAL);
                locked(&engine.keeper).survived();
            })
            .map(drop)
    }

    fn refresh(&self, asking: &mut Asking) {
        let tabs: Vec<Arc<Tab>> = locked(&self.state).tabs.values().cloned().collect();
        let seen: Vec<Seen> = tabs
            .into_iter()
            .filter_map(|tab| {
                let wrote = tab.wrote();
                let facts = tab.kept_facts()?;
                Some(Seen { tab, facts, wrote })
            })
            .collect();
        let claude = |seen: &&Seen| seen.facts.agent == Some(Word::Claude);
        let wrote = seen.iter().filter(claude).any(|seen| seen.wrote);
        let told = if asking.now(wrote, seen.iter().any(|seen| claude(&seen))) {
            conversations_of(&seen)
        } else {
            Vec::new()
        };
        let now = Instant::now();
        let mut keeper = locked(&self.keeper);
        for seen in &seen {
            keeper.observe(seen.tab.token(), &seen.facts, now);
        }
        for (token, front, conversation) in told {
            keeper.told(&token, front, &conversation.id, None);
        }
        keeper.settle(now);
        keeper.arrange();
        keeper.save();
    }

    fn keep_the_list(self: &Arc<Self>) -> io::Result<()> {
        let engine = self.clone();
        thread::Builder::new()
            .spawn(move || {
                keep_up_to_date(
                    &engine.stirred,
                    || locked(&engine.keeper).deadline(),
                    |asking| engine.refresh(asking),
                )
            })
            .map(drop)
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
        let tab = Tab::start(&directory, size, order, &self.stirred)?;
        let entry = Entry {
            name: name.clone(),
            order,
            title: String::new(),
            directory: directory.to_string_lossy().into_owned(),
            agent: Word::of(kind),
            conversation: None,
        };
        let admitted = self.admit(&name).map(|mut state| {
            state.tabs.insert(name, tab.clone());
            locked(&self.keeper).opened(tab.token(), entry);
        });
        let launched = admitted.and_then(|()| {
            self.stirred.stir();
            self.launch(&tab, kind.launch_word())
        });
        if launched.is_err() {
            locked(&self.keeper).ended(tab.token());
            tab.abandon();
            tab.await_shell();
        }
        launched
    }

    fn kill(&self, name: &str) -> Result<(), Failure> {
        let (tab, kept, unsaved) = {
            let mut state = locked(&self.state);
            let tab = state.tabs.remove(name);
            let mut keeper = locked(&self.keeper);
            let kept = keeper.killed(name);
            (tab, kept, keeper.unsaved())
        };
        match tab {
            Some(tab) => tab.close(),
            None if kept => {}
            None => return Err(Failure::UnknownTab),
        }
        if kept && unsaved {
            return Err(Failure::ListNotSaved);
        }
        Ok(())
    }

    fn title(&self, name: &str, title: String) -> Result<(), Failure> {
        self.find(name)?.set_title(title.clone());
        locked(&self.keeper).titled(name, &title);
        Ok(())
    }

    fn order(&self, position: u32, names: &[String]) {
        {
            let state = locked(&self.state);
            for tab in names.iter().filter_map(|name| state.tabs.get(name)) {
                tab.set_order(position);
            }
        }
        locked(&self.keeper).ordered(position, names);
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
        locked(&self.keeper).renamed(pairs);
        Ok(())
    }

    fn stop(&self) {
        locked(&self.keeper).stopped();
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
            Request::Title { name, title } => self.title(&name, title)?,
            Request::Order { position, names } => self.order(position, &names),
            Request::Rename(pairs) => self.rename(&pairs)?,
            Request::Stop => self.stop(),
            Request::Report { tab, state } => self.told(&tab, state)?,
            Request::Said { tab, text } => self.said(&tab, text)?,
            Request::Reply { name, action } => return Ok(self.find(&name)?.reply(action)),
            Request::Attach { .. } | Request::Hooks { .. } | Request::Machine(_) => {
                return Err(Failure::Protocol)
            }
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
        let outbox = tab
            .subscribe(history as usize, size)
            .ok_or(Failure::UnknownTab)?;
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
        let received = receive(tab, outbox, reader);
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
    let engine = Arc::new(Engine::holding(runtime, listener.clone(), identity, lock));
    locked(&engine.state).connections += 1;
    let started = engine
        .restore()
        .and_then(|()| engine.keep_the_list())
        .and_then(|()| engine.start_accepting(listener))
        .and_then(|()| leave_if_unused(engine.clone()));
    locked(&engine.state).connections -= 1;
    if let Err(error) = started {
        engine.runtime.remove_socket(identity);
        return Err(error.into());
    }
    announce()?;
    engine.keep_reachable()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(base: &Path) -> Arc<Engine> {
        let runtime = Runtime::under(base);
        runtime.create().unwrap();
        let lock = hold_the_lock(&runtime).unwrap().unwrap();
        let (listener, identity) = runtime.listen().unwrap();
        let engine = Arc::new(Engine::holding(runtime, Arc::new(listener), identity, lock));
        locked(&engine.state).connections += 1;
        engine
    }

    fn changes_the_tabs_with_the_list_in_hand(
        engine: &Arc<Engine>,
        name: &str,
        change: impl FnOnce(&Arc<Engine>) + Send + 'static,
    ) {
        let list = locked(&engine.keeper);
        let changing = {
            let engine = engine.clone();
            thread::spawn(move || change(&engine))
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut refused = 0;
        while refused < 50 {
            match engine.state.try_lock() {
                Ok(state) => {
                    assert!(
                        !state.tabs.contains_key(name),
                        "{name} is ahead of the list"
                    );
                    refused = 0;
                }
                Err(_) => refused += 1,
            }
            assert!(Instant::now() < deadline, "{name} never reached the tabs");
            thread::sleep(Duration::from_millis(10));
        }
        drop(list);
        changing.join().unwrap();
    }

    #[test]
    fn a_tab_and_its_entry_change_together() {
        let base = tempfile::tempdir().unwrap();
        let engine = engine(base.path());
        changes_the_tabs_with_the_list_in_hand(&engine, "drv_a_bash_1", |engine| {
            let size = Size { cols: 80, rows: 24 };
            engine
                .create(
                    "drv_a_bash_1".to_string(),
                    Some("/".to_string()),
                    None,
                    size,
                )
                .unwrap();
        });
        changes_the_tabs_with_the_list_in_hand(&engine, "drv_b_bash_1", |engine| {
            let pairs = [("drv_a_bash_1".to_string(), "drv_b_bash_1".to_string())];
            engine.rename(&pairs).unwrap();
        });
        let names: Vec<String> = locked(&engine.keeper)
            .entries()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(names, ["drv_b_bash_1"]);
        engine.stop();
    }
}
