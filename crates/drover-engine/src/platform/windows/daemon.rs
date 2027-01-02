use crate::claude::{self, Conversation};
use crate::failure::{report, report_unless_closed, Failure};
use crate::keeper::{
    folders_there, keep_up_to_date, type_in_turn, typed_by_a_person, Asking, Ending, Facts, Keeper,
    Planned, Stir, Typing, PRESENCE_PATIENCE, SURVIVAL,
};
use crate::kept::{self, spelled, Entry, Word, KEPT_ROW, UNSAVED_ROW};
use crate::names::{tab_kind, TabKind};
use crate::outbox::{locked, Batch, Outbox, Pace};
use crate::protocol::{read_frame, read_line, write_reply, Frame, Request, Size};
use crate::reply::Text;
use crate::runtime::Runtime;
use crate::shell::launch_word;
use crate::status::Reported;
use crate::tab::{own_process, running, Tab};
use drover_winsys::{image_of, shutting_down, Listener, Pipe};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::io::{self, BufReader, Read, Write};
use std::mem;
use std::path::{Path, PathBuf};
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
const RESTORED_SIZE: Size = Size { cols: 80, rows: 24 };
const ENDING_GRACE: Duration = Duration::from_secs(10);
const INTERPRETERS: [&str; 2] = ["node.exe", "bun.exe"];

#[derive(Default)]
struct State {
    tabs: BTreeMap<String, Arc<Tab>>,
    connections: usize,
    watches: usize,
}

pub struct Engine {
    runtime: Runtime,
    state: Mutex<State>,
    keeper: Mutex<Keeper>,
    stirred: Arc<Stir>,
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

fn there(folders: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    folders_there(folders, PRESENCE_PATIENCE, |folder| {
        Path::new(folder).is_dir()
    })
}

pub fn home_text() -> Result<String, Failure> {
    home().map(|home| home.to_string_lossy().into_owned())
}

fn typed(planned: &Planned) -> Option<String> {
    let word = planned.word.as_deref()?;
    let kind = TabKind::parse(word.split(' ').next()?)?;
    let program = launch_word(kind, Path::new(&planned.open_at))?;
    Some(spelled(word, program))
}

fn type_word(tab: &Tab, word: &str) -> io::Result<()> {
    tab.write(format!("{word}\r").as_bytes())
}

struct Seen {
    tab: Arc<Tab>,
    facts: Facts,
    wrote: bool,
}

fn program_of(process: u32) -> Option<PathBuf> {
    if !own_process(process) {
        return None;
    }
    let program = image_of(process).map_err(report).ok()?;
    let name = program.file_name()?.to_str()?;
    let interpreted = INTERPRETERS
        .iter()
        .any(|interpreter| name.eq_ignore_ascii_case(interpreter));
    (!interpreted).then_some(program)
}

fn conversations_of(seen: &[Seen]) -> Vec<(String, u32, Conversation)> {
    let claude = || {
        seen.iter()
            .filter(|seen| seen.facts.agent == Some(Word::Claude))
    };
    let Some((asked, program)) =
        claude().find_map(|seen| Some((seen.facts.process, program_of(seen.facts.process)?)))
    else {
        return Vec::new();
    };
    claude::ask(&program, &[], || own_process(asked))
        .into_iter()
        .filter_map(|conversation| {
            let seen = claude().find(|seen| seen.tab.holds(conversation.process))?;
            Some((
                seen.tab.token().to_string(),
                seen.facts.process,
                conversation,
            ))
        })
        .collect()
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

fn receive(tab: &Tab, outbox: &Outbox, reader: &mut BufReader<Stream>) -> Result<(), Failure> {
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

fn follow(
    tab: &Tab,
    outbox: &Outbox,
    pipe: &Arc<Pipe>,
    reader: &mut BufReader<Stream>,
) -> Result<(), Failure> {
    thread::scope(|scope| {
        thread::Builder::new().spawn_scoped(scope, || deliver(tab, outbox, pipe))?;
        let received = receive(tab, outbox, reader);
        outbox.close();
        received
    })
}

impl Engine {
    fn leave_if_idle(&self) {
        let state = locked(&self.state);
        if state.tabs.is_empty() && state.connections == 0 && state.watches == 0 {
            let _written = locked(&self.keeper);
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
        let running = running();
        let rows: String = tabs
            .iter()
            .map(|(name, tab)| tab.row(name, &running))
            .collect();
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
        if let Some(word) = word {
            type_word(tab, word)?;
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
            let ending = watch.tab.end_shell();
            watch.engine.let_go(&watch.tab, ending);
        })?;
        Ok(())
    }

    fn let_go(self: &Arc<Self>, tab: &Tab, ending: Ending) {
        {
            let mut keeper = locked(&self.keeper);
            if !keeper.holds(tab.token()) || shutting_down() {
                return;
            }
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
        let home = match home_text() {
            Ok(home) => home,
            Err(failure) => return report(failure),
        };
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
            &home,
            |directory| there.contains(directory),
            claude::has_transcript,
        );
        let Some(planned) = planned else {
            return;
        };
        match self.bring_back(&planned) {
            Ok(tab) => self.type_words(
                typed(&planned)
                    .map(|word| (tab, word))
                    .into_iter()
                    .collect(),
            ),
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
            return Err(failure);
        }
        Ok(tab)
    }

    fn restore(self: &Arc<Self>) -> Result<(), Failure> {
        let home = home_text()?;
        let folders = locked(&self.keeper).folders();
        let there = there(folders);
        let planned = locked(&self.keeper).restoring(
            &home,
            |directory| there.contains(directory),
            claude::has_transcript,
        );
        if planned.is_empty() {
            return Ok(());
        }
        let mut typing = Vec::new();
        for planned in planned {
            match self.bring_back(&planned) {
                Ok(tab) => typing.extend(typed(&planned).map(|word| (tab, word))),
                Err(failure) => report(failure),
            }
        }
        let engine = self.clone();
        thread::Builder::new().spawn(move || engine.type_words(typing))?;
        let engine = self.clone();
        thread::Builder::new().spawn(move || {
            thread::sleep(SURVIVAL);
            locked(&engine.keeper).survived();
        })?;
        Ok(())
    }

    fn refresh(&self, asking: &mut Asking) {
        let tabs: Vec<Arc<Tab>> = locked(&self.state).tabs.values().cloned().collect();
        let running = running();
        let seen: Vec<Seen> = tabs
            .into_iter()
            .filter_map(|tab| {
                let wrote = tab.wrote();
                let facts = tab.kept_facts(&running)?;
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
            let place = conversation.directory.as_deref();
            keeper.told(&token, front, &conversation.id, place);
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
        let directory = directory.map_or_else(home, |directory| Ok(PathBuf::from(directory)))?;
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
            self.launch(&tab, launch_word(kind, &directory))
        });
        if launched.is_err() {
            locked(&self.keeper).ended(tab.token());
            tab.abandon();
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
        mut reader: BufReader<Stream>,
        pipe: &Arc<Pipe>,
        name: &str,
        size: Size,
        history: u32,
    ) -> Result<(), Failure> {
        let tab = self.find(name)?;
        let outbox = tab
            .subscribe(history as usize, size)
            .ok_or(Failure::UnknownTab)?;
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
    if runtime.steps_down()? {
        return Err(Failure::NotLowered);
    }
    let Some(listener) = runtime.listen()? else {
        return Ok(());
    };
    if let (Some(own), Some(above)) = (runtime.kept(), runtime.left_above()) {
        if let Err(failure) = kept::absorb(own, above) {
            report(failure);
        }
    }
    let kept = runtime.kept().map(Path::to_path_buf);
    let engine = Arc::new(Engine {
        runtime,
        state: Mutex::new(State::default()),
        keeper: Mutex::new(Keeper::open(kept, shutting_down)),
        stirred: Arc::default(),
    });
    locked(&engine.state).connections += 1;
    let restored = engine.restore();
    engine.keep_the_list()?;
    locked(&engine.state).connections -= 1;
    if let Err(failure) = restored {
        report(failure);
    }
    leave_if_unused(engine.clone())?;
    engine.accept(listener)
}
