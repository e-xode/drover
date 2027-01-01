use crate::failure::{report, report_unless_closed, Failure};
use crate::keeper::{typed_by_a_person, Ending, Facts as KeptFacts, Stir, Typing};
use crate::kept::Word;
use crate::mirror::Mirror;
use crate::names::new_token;
use crate::outbox::{locked, Outbox};
use crate::procfs::{agent_of, directory_of, group_lives_in, input_is_taken, ours, printable};
use crate::protocol::Size;
use crate::pty::{set_size, start_shell};
use crate::reply::{Action, Replies, Text};
use crate::status::{News, Records, Report, Reported, QUERY_REPLY};
use rustix::event::Timespec;
use rustix::event::{poll, PollFd, PollFlags};
use rustix::io::{ioctl_fionbio, Errno};
use rustix::process::{
    kill_process, kill_process_group, waitid, waitpid, Pid, Signal, WaitId, WaitIdOptions,
    WaitOptions,
};
use rustix::termios::{tcgetattr, tcgetpgrp, LocalModes};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ROW_MARKER: &str = "//";
const NOBODY: i32 = 0;
const REMOVED_FOLDER: &str = " (deleted)";
const SETTLE_MAX: Duration = Duration::from_millis(100);
const READ_SIZE: usize = 64 * 1024;
const LAST_WORDS_MAX: usize = 1 << 20;
const FOREGROUND_PAUSE: Duration = Duration::from_millis(250);
const KILL_GRACE: Timespec = Timespec {
    tv_sec: 10,
    tv_nsec: 0,
};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn echoes_an_escape(terminal: &File) -> bool {
    tcgetattr(terminal).map_or(true, |modes| {
        modes.local_modes.contains(LocalModes::ECHO)
            && !modes.local_modes.contains(LocalModes::ECHOCTL)
    })
}

fn now_in_milliseconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[derive(Default)]
struct Facts {
    title: String,
    order: Option<u32>,
}

pub struct Tab {
    master: Mutex<Option<Arc<File>>>,
    closing: UnixStream,
    close: UnixStream,
    tty: String,
    token: String,
    shell: Mutex<Option<Pid>>,
    session: i32,
    hung_up: Mutex<Option<Pid>>,
    created: u64,
    directory: String,
    mirror: Mutex<Mirror>,
    settled: Condvar,
    facts: Mutex<Facts>,
    status: Mutex<Records>,
    replies: Mutex<Replies>,
    typing: Mutex<bool>,
    answered: AtomicI32,
    activity: AtomicU64,
    attached: AtomicUsize,
    wrote: AtomicBool,
    stirred: Arc<Stir>,
}

fn expected(result: rustix::io::Result<()>) {
    if let Err(error) = result {
        if error != Errno::SRCH {
            report(error);
        }
    }
}

fn hang_up(group: Pid) {
    for signal in [Signal::HUP, Signal::CONT] {
        expected(kill_process_group(group, signal));
    }
}

pub fn ready(sources: &mut [PollFd<'_>]) -> io::Result<()> {
    loop {
        match poll(sources, None) {
            Ok(_) => return Ok(()),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}

impl Tab {
    pub fn start(
        directory: &Path,
        size: Size,
        order: Option<u32>,
        stirred: &Arc<Stir>,
    ) -> Result<Arc<Self>, Failure> {
        let (closing, close) = UnixStream::pair()?;
        let token = new_token();
        let terminal = start_shell(directory, size, &token)?;
        let tab = Self {
            token,
            shell: Mutex::new(Some(Pid::from_child(&terminal.shell))),
            session: Pid::from_child(&terminal.shell).as_raw_nonzero().get(),
            hung_up: Mutex::new(None),
            master: Mutex::new(Some(Arc::new(terminal.master))),
            closing,
            close,
            tty: terminal.tty,
            created: now(),
            directory: directory.to_string_lossy().into_owned(),
            mirror: Mutex::new(Mirror::new(size)),
            settled: Condvar::new(),
            facts: Mutex::new(Facts {
                title: String::new(),
                order,
            }),
            status: Mutex::new(Records::default()),
            replies: Mutex::default(),
            typing: Mutex::new(false),
            answered: AtomicI32::new(NOBODY),
            activity: AtomicU64::new(now()),
            attached: AtomicUsize::new(0),
            wrote: AtomicBool::new(false),
            stirred: stirred.clone(),
        };
        let tab = Arc::new(tab);
        if let Err(error) = tab
            .master()
            .map_or(Ok(()), |master| ioctl_fionbio(&*master, true))
        {
            tab.abandon();
            tab.await_shell();
            return Err(error.into());
        }
        Ok(tab)
    }

    fn master(&self) -> Option<Arc<File>> {
        locked(&self.master).clone()
    }

    fn shell(&self) -> Option<Pid> {
        *locked(&self.shell)
    }

    pub fn await_shell(&self) -> Ending {
        let Some(shell) = self.shell() else {
            return Ending::ByItself;
        };
        loop {
            match waitid(
                WaitId::Pid(shell),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Ok(_) | Err(Errno::CHILD) => break,
                Err(Errno::INTR) => {}
                Err(error) => {
                    report(error);
                    return Ending::ByItself;
                }
            }
        }
        let Some(ended) = locked(&self.shell).take() else {
            return Ending::ByItself;
        };
        match waitpid(Some(ended), WaitOptions::NOHANG) {
            Ok(Some((_, status))) if status.signaled() => Ending::Killed,
            Ok(_) => Ending::ByItself,
            Err(error) => {
                report(error);
                Ending::ByItself
            }
        }
    }

    fn read_into(&self, master: &File, buffer: &mut [u8]) -> io::Result<usize> {
        let mut master = master;
        match master.read(buffer) {
            Ok(0) => Err(ErrorKind::BrokenPipe.into()),
            Ok(read) => {
                self.absorb(&buffer[..read]);
                Ok(read)
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(0),
            Err(error) => Err(error),
        }
    }

    fn last_words(&self, master: &File, buffer: &mut [u8]) {
        let mut total = 0;
        while let Ok(read) = self.read_into(master, buffer) {
            total += read;
            if read == 0 || total >= LAST_WORDS_MAX {
                break;
            }
        }
    }

    pub fn relay(&self, shell_exit: &UnixStream) {
        let Some(master) = self.master() else {
            return;
        };
        let mut buffer = vec![0u8; READ_SIZE];
        loop {
            let mut sources = [
                PollFd::new(&*master, PollFlags::IN),
                PollFd::new(shell_exit, PollFlags::IN),
                PollFd::new(&self.closing, PollFlags::IN),
            ];
            if let Err(error) = ready(&mut sources) {
                return report(error);
            }
            let [output, exited, closing] = sources.map(|source| !source.revents().is_empty());
            if closing {
                return;
            }
            if exited {
                return self.last_words(&master, &mut buffer);
            }
            if output {
                if let Err(error) = self.read_into(&master, &mut buffer) {
                    return report_unless_closed(&error);
                }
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

    pub fn kept_facts(&self) -> Option<KeptFacts> {
        let front = tcgetpgrp(&*self.master()?).ok()?.as_raw_nonzero().get();
        let directory = self.current_directory(Some(front));
        let directory = directory
            .strip_suffix(REMOVED_FOLDER)
            .unwrap_or(&directory)
            .to_string();
        Some(KeptFacts {
            directory,
            hidden: false,
            agent: Some(front)
                .filter(|front| ours(*front))
                .and_then(agent_of)
                .and_then(Word::parse),
            process: front.unsigned_abs(),
            activity: self.activity.load(Ordering::Relaxed),
        })
    }

    fn take_note(&self, news: News) {
        if !news.reports.is_empty() {
            let (front, at) = (self.foreground(), now_in_milliseconds());
            let mut status = locked(&self.status);
            for report in news.reports {
                status.apply(report, front, at);
            }
        }
        if news.asked {
            self.answer_the_query();
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn told(&self, state: Reported) {
        let (front, at) = (self.foreground(), now_in_milliseconds());
        locked(&self.status).apply(Report::from_a_hook(state), front, at);
    }

    pub fn said(&self, text: Text) {
        locked(&self.replies).said(text, now_in_milliseconds());
    }

    pub fn reply(&self, action: Action) -> String {
        let front = self.foreground();
        let done = locked(&self.status).done_since(front);
        let mirror = locked(&self.mirror);
        locked(&self.replies).answer(action, done, !mirror.clients.is_empty())
    }

    fn first_query_of(&self, front: i32) -> bool {
        self.answered.swap(front, Ordering::Relaxed) != front
    }

    fn answer_the_query(&self) {
        let (Some(master), Some(front)) = (self.master(), self.foreground()) else {
            return;
        };
        if !self.first_query_of(front) || echoes_an_escape(&master) {
            return;
        }
        match (&*master).write(QUERY_REPLY) {
            Ok(written) if written == QUERY_REPLY.len() => {}
            Ok(_) => report(Failure::Io(ErrorKind::WriteZero)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => report_unless_closed(&error),
        }
    }

    fn wait_for_room(&self, master: &File) -> io::Result<()> {
        let mut sources = [
            PollFd::new(master, PollFlags::OUT),
            PollFd::new(&self.closing, PollFlags::IN),
        ];
        ready(&mut sources)?;
        if sources[1].revents().is_empty() {
            Ok(())
        } else {
            Err(ErrorKind::BrokenPipe.into())
        }
    }

    pub fn input(&self, bytes: &[u8]) -> io::Result<()> {
        let mut touched = locked(&self.typing);
        *touched |= typed_by_a_person(bytes);
        self.write(bytes)
    }

    pub fn type_unless_touched(&self, word: &str) -> io::Result<Typing> {
        let touched = locked(&self.typing);
        if *touched {
            return Ok(Typing::Touched);
        }
        let master = self.master().ok_or(ErrorKind::BrokenPipe)?;
        let front = tcgetpgrp(&*master).map(|group| group.as_raw_nonzero().get());
        if front != Ok(self.session) || input_is_taken(self.session, &self.tty) {
            return Ok(Typing::Busy);
        }
        self.write(format!("{word}\r").as_bytes())?;
        Ok(Typing::Done)
    }

    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let master = self.master().ok_or(ErrorKind::BrokenPipe)?;
        self.answered.store(NOBODY, Ordering::Relaxed);
        let mut writer = &*master;
        let mut rest = bytes;
        while !rest.is_empty() {
            match writer.write(rest) {
                Ok(written) => rest = &rest[written..],
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    self.wait_for_room(&master)?;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn arrange<T>(&self, change: impl FnOnce(&mut Mirror) -> T) -> T {
        let master = self.master();
        let mut mirror = locked(&self.mirror);
        let changed = change(&mut mirror);
        self.attached.store(mirror.clients.len(), Ordering::Relaxed);
        if let (Some(master), Some(size)) = (master, mirror.fit()) {
            if let Err(failure) = set_size(&*master, size) {
                report(failure);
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

    pub fn close(&self) {
        if !locked(&self.mirror).close() {
            return;
        }
        self.attached.store(0, Ordering::Relaxed);
        locked(&self.replies).disarm();
        self.settled.notify_all();
        let master = locked(&self.master).take();
        let foreground = master.and_then(|master| tcgetpgrp(&*master).ok());
        let shell = locked(&self.shell);
        for group in foreground
            .into_iter()
            .filter(|group| Some(*group) != *shell)
        {
            hang_up(group);
            *locked(&self.hung_up) = Some(group);
        }
        for shell in shell.iter() {
            hang_up(*shell);
            expected(kill_process(*shell, Signal::HUP));
        }
        drop(shell);
        if let Err(error) = self.close.shutdown(Shutdown::Both) {
            report_unless_closed(&error);
        }
    }

    fn finish_off(&self) {
        for shell in locked(&self.shell).iter() {
            expected(kill_process_group(*shell, Signal::KILL));
            expected(kill_process(*shell, Signal::KILL));
        }
    }

    pub fn abandon(&self) {
        self.close();
        self.finish_off();
    }

    pub fn end_shell(&self, shell_exit: &UnixStream) {
        let deadline = Instant::now() + Duration::from_secs(KILL_GRACE.tv_sec as u64);
        let mut sources = [PollFd::new(shell_exit, PollFlags::IN)];
        if !matches!(poll(&mut sources, Some(&KILL_GRACE)), Ok(ended) if ended > 0) {
            self.finish_off();
        }
        self.end_foreground(deadline);
    }

    fn end_foreground(&self, deadline: Instant) {
        let Some(group) = locked(&self.hung_up).take() else {
            return;
        };
        while Instant::now() < deadline {
            if !group_lives_in(self.session, group.as_raw_nonzero().get()) {
                return;
            }
            thread::sleep(FOREGROUND_PAUSE);
        }
        expected(kill_process_group(group, Signal::KILL));
    }

    pub fn set_title(&self, title: String) {
        locked(&self.facts).title = title;
    }

    pub fn set_order(&self, position: u32) {
        locked(&self.facts).order = Some(position);
    }

    fn foreground(&self) -> Option<i32> {
        let group = self.master().and_then(|master| tcgetpgrp(&*master).ok());
        group
            .or(self.shell())
            .map(|group| group.as_raw_nonzero().get())
    }

    fn current_directory(&self, foreground: Option<i32>) -> String {
        let shell = self.shell().map(|shell| shell.as_raw_nonzero().get());
        foreground
            .and_then(directory_of)
            .or_else(|| shell.and_then(directory_of))
            .unwrap_or_else(|| self.directory.clone())
    }

    pub fn row(&self, name: &str) -> String {
        let foreground = self.foreground();
        let directory = self.current_directory(foreground);
        let state = locked(&self.status).line(name, foreground);
        let facts = locked(&self.facts);
        format!(
            "{ROW_MARKER}|{name}|{}|{}|{}|{}|{}|{}|{}|{}\n{state}",
            self.attached.load(Ordering::Relaxed),
            self.activity.load(Ordering::Relaxed),
            self.created,
            self.tty,
            foreground.and_then(agent_of).unwrap_or(""),
            facts
                .order
                .map(|position| position.to_string())
                .unwrap_or_default(),
            facts.title,
            printable(&directory),
        )
    }
}
