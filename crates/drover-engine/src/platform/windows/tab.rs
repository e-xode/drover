use crate::failure::{report, report_unless_closed, Failure};
use crate::keeper::{typed_by_a_person, Ending, Facts as KeptFacts, Stir, Typing};
use crate::kept::Word;
use crate::mirror::Mirror;
use crate::names::new_token;
use crate::outbox::{locked, Outbox};
use crate::protocol::{directory, Size};
use crate::reply::{Action, Replies, Text};
use crate::shell::start_shell;
use crate::status::{News, Records, Report, Reported, QUERY_REPLY};
use crate::windows_text::agent_program;
use drover_winsys::{
    folder_of, latest_started, processes, Console, Feed, Identity, Process, Shell,
};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ROW_MARKER: &str = "//";
const TERMINAL: &str = "conpty";
const SETTLE_MAX: Duration = Duration::from_millis(100);
const READ_SIZE: usize = 64 * 1024;
const KILL_GRACE: Duration = Duration::from_secs(10);
const MEMBERS_PAUSE: Duration = Duration::from_millis(250);
const NOBODY: u32 = 0;
const INTERPRETERS: [&str; 2] = ["node.exe", "bun.exe"];

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn now_in_milliseconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

pub fn running() -> Vec<Process> {
    processes().unwrap_or_else(|error| {
        report(error);
        Vec::new()
    })
}

fn runs_as_this_account(theirs: io::Result<Identity>) -> bool {
    Identity::current()
        .and_then(|own| theirs.map(|theirs| own.trusts(&theirs)))
        .unwrap_or_else(|error| {
            report(error);
            false
        })
}

pub fn own_process(process: u32) -> bool {
    runs_as_this_account(Identity::of_process(process))
}

#[derive(Default)]
struct Facts {
    title: String,
    order: Option<u32>,
}

pub struct Tab {
    console: Mutex<Option<Console>>,
    packaged: bool,
    input: Mutex<Option<Arc<Feed>>>,
    typing: Mutex<bool>,
    output: Mutex<Option<File>>,
    shell: Shell,
    token: String,
    created: u64,
    folder: Mutex<String>,
    mirror: Mutex<Mirror>,
    settled: Condvar,
    facts: Mutex<Facts>,
    status: Mutex<Records>,
    replies: Mutex<Replies>,
    answered: AtomicU32,
    activity: AtomicU64,
    attached: AtomicUsize,
    wrote: AtomicBool,
    stirred: Arc<Stir>,
}

struct Front {
    process: u32,
    agent: Option<&'static str>,
}

impl Tab {
    pub fn start(
        directory: &Path,
        size: Size,
        order: Option<u32>,
        stirred: &Arc<Stir>,
    ) -> Result<Arc<Self>, Failure> {
        let token = new_token();
        let terminal = start_shell(directory, size, &token)?;
        Ok(Arc::new(Self {
            token,
            packaged: terminal.console.packaged(),
            console: Mutex::new(Some(terminal.console)),
            input: Mutex::new(Some(Arc::new(terminal.input))),
            typing: Mutex::new(false),
            output: Mutex::new(Some(terminal.output)),
            shell: terminal.shell,
            created: now(),
            folder: Mutex::new(directory.to_string_lossy().into_owned()),
            mirror: Mutex::new(Mirror::new(size)),
            settled: Condvar::new(),
            facts: Mutex::new(Facts {
                title: String::new(),
                order,
            }),
            status: Mutex::new(Records::default()),
            replies: Mutex::default(),
            answered: AtomicU32::new(NOBODY),
            activity: AtomicU64::new(now()),
            attached: AtomicUsize::new(0),
            wrote: AtomicBool::new(false),
            stirred: stirred.clone(),
        }))
    }

    pub fn await_shell(&self) {
        self.shell.wait(None);
    }

    pub fn relay(&self) {
        let Some(mut output) = locked(&self.output).take() else {
            return;
        };
        let mut buffer = vec![0u8; READ_SIZE];
        loop {
            match output.read(&mut buffer) {
                Ok(0) => return,
                Ok(read) => self.absorb(&buffer[..read]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return report_unless_closed(&error),
            }
        }
    }

    fn absorb(&self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let mut mirror = locked(&self.mirror);
            let used = mirror.absorb(rest);
            let news = mirror.emulator.take_news();
            let settled = !mirror.emulator.synchronized();
            drop(mirror);
            if settled {
                self.settled.notify_all();
            }
            if !news.is_empty() {
                self.take_note(news);
            }
            rest = &rest[used..];
        }
        self.activity.store(now(), Ordering::Relaxed);
        self.wrote.store(true, Ordering::Relaxed);
        self.stirred.stir();
    }

    pub fn wrote(&self) -> bool {
        self.wrote.swap(false, Ordering::Relaxed)
    }

    pub fn holds(&self, process: u32) -> bool {
        self.shell
            .members()
            .is_ok_and(|members| members.contains(&process))
    }

    fn hidden_by_an_interpreter(&self, running: &[Process]) -> Option<bool> {
        let members = self.shell.members().ok()?;
        Some(running.iter().any(|process| {
            members.contains(&process.id)
                && INTERPRETERS
                    .iter()
                    .any(|interpreter| process.program.eq_ignore_ascii_case(interpreter))
        }))
    }

    pub fn kept_facts(&self, running: &[Process]) -> Option<KeptFacts> {
        locked(&self.console).as_ref()?;
        let front = self.front(running);
        let hidden = front.agent.is_none() && self.hidden_by_an_interpreter(running)?;
        Some(KeptFacts {
            directory: self.folder_behind(&front, running),
            hidden,
            agent: front
                .agent
                .filter(|_| own_process(front.process))
                .and_then(Word::parse),
            process: front.process,
            activity: self.activity.load(Ordering::Relaxed),
        })
    }

    fn take_note(&self, news: News) {
        let (front, at) = (self.front(&running()), now_in_milliseconds());
        if !news.reports.is_empty() {
            let mut status = locked(&self.status);
            for report in news.reports {
                status.apply(report, Some(front.process as i32), at);
            }
        }
        if news.asked {
            self.answer_the_query(front.process);
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn told(&self, state: Reported) {
        let (front, at) = (self.front(&running()), now_in_milliseconds());
        locked(&self.status).apply(Report::from_a_hook(state), Some(front.process as i32), at);
    }

    pub fn said(&self, text: Text) {
        locked(&self.replies).said(text, now_in_milliseconds());
    }

    pub fn reply(&self, action: Action) -> String {
        let front = Some(self.front(&running()).process as i32);
        let done = locked(&self.status).done_since(front);
        let mirror = locked(&self.mirror);
        locked(&self.replies).answer(action, done, !mirror.clients.is_empty())
    }

    fn first_query_of(&self, front: u32) -> bool {
        self.answered.swap(front, Ordering::Relaxed) != front
    }

    fn answer_the_query(&self, front: u32) {
        if !self.packaged || front == self.shell.id || !self.first_query_of(front) {
            return;
        }
        let Ok(_turn) = self.typing.try_lock() else {
            return;
        };
        let Some(input) = locked(&self.input).clone() else {
            return;
        };
        match input.write_without_waiting(QUERY_REPLY) {
            Ok(written) if written == QUERY_REPLY.len() => {}
            Ok(_) => report(Failure::Io(ErrorKind::WriteZero)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => report_unless_closed(&error),
        }
    }

    fn feed(&self) -> io::Result<Arc<Feed>> {
        let input = locked(&self.input).clone().ok_or(ErrorKind::BrokenPipe)?;
        self.answered.store(NOBODY, Ordering::Relaxed);
        Ok(input)
    }

    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let input = self.feed()?;
        let _turn = locked(&self.typing);
        (&*input).write_all(bytes)
    }

    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        let input = self.feed()?;
        let mut touched = locked(&self.typing);
        *touched |= typed_by_a_person(bytes);
        (&*input).write_all(bytes)
    }

    pub fn type_unless_touched(&self, word: &str) -> io::Result<Typing> {
        let input = self.feed()?;
        let touched = locked(&self.typing);
        if *touched {
            return Ok(Typing::Touched);
        }
        (&*input).write_all(format!("{word}\r").as_bytes())?;
        Ok(Typing::Done)
    }

    fn arrange<T>(&self, change: impl FnOnce(&mut Mirror) -> T) -> T {
        let console = locked(&self.console);
        let mut mirror = locked(&self.mirror);
        let changed = change(&mut mirror);
        self.attached.store(mirror.clients.len(), Ordering::Relaxed);
        if let (Some(console), Some(size)) = (console.as_ref(), mirror.fit()) {
            if let Err(error) = console.resize(size.cols, size.rows) {
                report(error);
            }
        }
        changed
    }

    pub fn latest(&self, outbox: &Outbox, size: Option<Size>) {
        self.arrange(|mirror| mirror.latest(outbox, size));
    }

    pub fn subscribe(&self, history: usize, size: Size) -> Option<Arc<Outbox>> {
        self.arrange(|mirror| mirror.subscribe(history, size))
    }

    pub fn unsubscribe(&self, outbox: &Arc<Outbox>) {
        self.arrange(|mirror| {
            mirror.unsubscribe(outbox);
            if mirror.clients.is_empty() {
                locked(&self.replies).disarm();
            }
        });
    }

    pub fn snapshot_for(&self, outbox: &Outbox) -> Vec<u8> {
        let deadline = Instant::now() + SETTLE_MAX;
        let mut mirror = locked(&self.mirror);
        while mirror.emulator.synchronized() && !mirror.closed {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            mirror = self
                .settled
                .wait_timeout(mirror, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        mirror.snapshot_for(outbox)
    }

    pub fn release_console(&self) {
        drop(locked(&self.input).take());
        let Some(console) = locked(&self.console).take() else {
            return;
        };
        if let Err(error) = thread::Builder::new().spawn(move || drop(console)) {
            report(error);
        }
    }

    pub fn close(&self) {
        if !locked(&self.mirror).close() {
            return;
        }
        self.attached.store(0, Ordering::Relaxed);
        locked(&self.replies).disarm();
        self.settled.notify_all();
        self.release_console();
    }

    fn finish_off(&self) {
        if let Err(error) = self.shell.end() {
            report(error);
        }
    }

    pub fn abandon(&self) {
        self.close();
        drop(locked(&self.output).take());
        self.finish_off();
    }

    fn emptied(&self) -> bool {
        self.shell.members().is_ok_and(|members| members.is_empty())
    }

    fn ending(&self, in_time: bool) -> Ending {
        let code = self.shell.exit_code().map_err(report).ok();
        Ending::of_exit_code(code, in_time)
    }

    pub fn end_shell(&self) -> Ending {
        let deadline = Instant::now() + KILL_GRACE;
        let ended = self.shell.wait(Some(KILL_GRACE));
        let ending = self.ending(ended);
        while Instant::now() < deadline && !self.emptied() {
            thread::sleep(MEMBERS_PAUSE);
        }
        self.finish_off();
        ending
    }

    pub fn set_title(&self, title: String) {
        locked(&self.facts).title = title;
    }

    pub fn set_order(&self, position: u32) {
        locked(&self.facts).order = Some(position);
    }

    fn front(&self, running: &[Process]) -> Front {
        let members = self.shell.members().unwrap_or_default();
        let program = |member: &u32| {
            running
                .iter()
                .find(|process| process.id == *member)
                .and_then(|process| agent_program(&process.program))
        };
        let others = || members.iter().filter(|member| **member != self.shell.id);
        let agent = others().find_map(|member| Some((*member, program(member)?)));
        match agent {
            Some((process, agent)) => Front {
                process,
                agent: Some(agent),
            },
            None => Front {
                process: others().next().copied().unwrap_or(self.shell.id),
                agent: None,
            },
        }
    }

    fn child_of_the_shell(&self, running: &[Process]) -> Option<u32> {
        let members = self.shell.members().ok()?;
        latest_started(
            running
                .iter()
                .filter(|process| process.parent == self.shell.id && members.contains(&process.id))
                .map(|process| process.id),
        )
    }

    fn folder_behind(&self, front: &Front, running: &[Process]) -> String {
        let seen = front
            .agent
            .map(|_| front.process)
            .or_else(|| self.child_of_the_shell(running))
            .and_then(|process| folder_of(process, runs_as_this_account))
            .and_then(|folder| directory(folder.to_str()?).ok());
        let mut folder = locked(&self.folder);
        if let Some(seen) = seen {
            *folder = seen;
        }
        folder.clone()
    }

    pub fn row(&self, name: &str, running: &[Process]) -> String {
        let front = self.front(running);
        let state = locked(&self.status).line(name, Some(front.process as i32));
        let folder = self.folder_behind(&front, running);
        let facts = locked(&self.facts);
        format!(
            "{ROW_MARKER}|{name}|{}|{}|{}|{TERMINAL}|{}|{}|{}|{}\n{state}",
            self.attached.load(Ordering::Relaxed),
            self.activity.load(Ordering::Relaxed),
            self.created,
            front.agent.unwrap_or(""),
            facts
                .order
                .map(|position| position.to_string())
                .unwrap_or_default(),
            facts.title,
            folder.split(char::is_control).next().unwrap_or(""),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_process_of_this_account_is_run() {
        assert!(own_process(std::process::id()));
        let own = Identity::current().unwrap();
        assert!(runs_as_this_account(Ok(own.clone())));
        let other = Identity {
            sid: format!("{}9", own.sid),
            ..own
        };
        assert!(!runs_as_this_account(Ok(other)));
    }
}
