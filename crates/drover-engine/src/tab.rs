use crate::emulator::Emulator;
use crate::failure::{report, report_unless_closed, Failure};
use crate::outbox::{locked, Outbox};
use crate::procfs::{agent_of, directory_of, group_lives_in, printable};
use crate::protocol::Size;
use crate::pty::{set_size, start_shell};
use crate::status::{News, Records, QUERY_REPLY};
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
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ROW_MARKER: &str = "//";
const NOBODY: i32 = 0;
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

struct Subscriber {
    outbox: Arc<Outbox>,
    muted: bool,
}

pub struct Mirror {
    emulator: Emulator,
    clients: Vec<Subscriber>,
    released: Vec<u8>,
    closed: bool,
}

impl Mirror {
    pub fn new(size: Size) -> Self {
        Self {
            emulator: Emulator::new(size),
            clients: Vec::new(),
            released: Vec::new(),
            closed: false,
        }
    }

    pub fn absorb(&mut self, bytes: &[u8]) -> usize {
        let was_midway = self.emulator.midway();
        self.released.clear();
        let used = self.emulator.absorb(bytes, &mut self.released);
        let settled = !self.emulator.midway();
        for client in &mut self.clients {
            if !(client.muted && was_midway) && !self.released.is_empty() {
                client.outbox.push(&self.released);
            }
            client.muted &= !settled;
        }
        used
    }

    pub fn subscribe(&mut self, history: usize) -> Option<Arc<Outbox>> {
        if self.closed {
            return None;
        }
        let outbox = Arc::new(Outbox::new(history));
        self.clients.push(Subscriber {
            outbox: outbox.clone(),
            muted: false,
        });
        Some(outbox)
    }

    pub fn unsubscribe(&mut self, outbox: &Arc<Outbox>) {
        self.clients
            .retain(|client| !Arc::ptr_eq(&client.outbox, outbox));
        outbox.close();
    }

    pub fn snapshot_for(&mut self, outbox: &Outbox) -> Vec<u8> {
        let midway = self.emulator.midway();
        for client in &mut self.clients {
            if std::ptr::eq(&*client.outbox, outbox) {
                client.muted = midway;
            }
        }
        let snapshot = self.emulator.snapshot(outbox.history());
        outbox.restart();
        snapshot
    }

    fn close(&mut self) -> bool {
        let first = !self.closed;
        self.closed = true;
        for client in self.clients.drain(..) {
            client.outbox.close();
        }
        first
    }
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
    shell: Mutex<Option<Pid>>,
    session: i32,
    hung_up: Mutex<Option<Pid>>,
    created: u64,
    directory: String,
    mirror: Mutex<Mirror>,
    settled: Condvar,
    facts: Mutex<Facts>,
    status: Mutex<Records>,
    answered: AtomicI32,
    activity: AtomicU64,
    attached: AtomicUsize,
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
    pub fn start(directory: &Path, size: Size, order: Option<u32>) -> Result<Arc<Self>, Failure> {
        let (closing, close) = UnixStream::pair()?;
        let terminal = start_shell(directory, size)?;
        let tab = Self {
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
            answered: AtomicI32::new(NOBODY),
            activity: AtomicU64::new(now()),
            attached: AtomicUsize::new(0),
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

    pub fn await_shell(&self) {
        let Some(shell) = self.shell() else {
            return;
        };
        loop {
            match waitid(
                WaitId::Pid(shell),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Ok(_) | Err(Errno::CHILD) => break,
                Err(Errno::INTR) => {}
                Err(error) => return report(error),
            }
        }
        if let Some(ended) = locked(&self.shell).take() {
            if let Err(error) = waitpid(Some(ended), WaitOptions::NOHANG) {
                report(error);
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

    pub fn resize(&self, size: Size) -> Result<(), Failure> {
        let master = self.master().ok_or(Failure::UnknownTab)?;
        let mut mirror = locked(&self.mirror);
        mirror.emulator.resize(size);
        set_size(&*master, size)
    }

    pub fn subscribe(&self, history: usize) -> Option<Arc<Outbox>> {
        let mut mirror = locked(&self.mirror);
        let outbox = mirror.subscribe(history)?;
        self.attached.store(mirror.clients.len(), Ordering::Relaxed);
        Some(outbox)
    }

    pub fn unsubscribe(&self, outbox: &Arc<Outbox>) {
        let mut mirror = locked(&self.mirror);
        mirror.unsubscribe(outbox);
        self.attached.store(mirror.clients.len(), Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulator::HELD_MAX;
    use crate::outbox::Batch;

    const SIZE: Size = Size { cols: 40, rows: 10 };

    fn delivered(mirror: &mut Mirror, outbox: &Outbox) -> Vec<u8> {
        match outbox.next() {
            Batch::Resync => mirror.snapshot_for(outbox),
            Batch::Data(bytes) => bytes,
            Batch::Closed => Vec::new(),
        }
    }

    #[test]
    fn a_client_that_arrives_inside_a_long_sequence_starts_after_it() {
        let mut mirror = Mirror::new(SIZE);
        let earlier = mirror.subscribe(100).unwrap();
        let mut seen = delivered(&mut mirror, &earlier);
        let unfinished = format!("shown\x1b]52;c;{}", "A".repeat(2 * HELD_MAX));
        let mut rest = unfinished.as_bytes();
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        let late = mirror.subscribe(100).unwrap();
        let mut viewer = vt100::Parser::new(10.try_into().unwrap(), 40.try_into().unwrap(), 0);
        viewer.process(&delivered(&mut mirror, &late));
        let ending = b"AAAA\x07 and after";
        let mut rest = &ending[..];
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        assert_eq!(delivered(&mut mirror, &late), b" and after");
        seen.extend(delivered(&mut mirror, &earlier));
        assert!(seen.ends_with(b"AAAA\x07 and after"));
        assert!(seen.len() > unfinished.len());
    }

    #[test]
    fn a_closed_tab_takes_no_client() {
        let mut mirror = Mirror::new(SIZE);
        let outbox = mirror.subscribe(100).unwrap();
        assert!(mirror.close());
        assert!(!mirror.close());
        assert!(mirror.subscribe(100).is_none());
        assert_eq!(outbox.next(), Batch::Resync);
        mirror.snapshot_for(&outbox);
        assert_eq!(outbox.next(), Batch::Closed);
    }

    #[test]
    fn a_slow_client_sees_the_end_of_a_tab_that_closes() {
        let mut mirror = Mirror::new(SIZE);
        let slow = mirror.subscribe(100).unwrap();
        let first = mirror.subscribe(100).unwrap();
        delivered(&mut mirror, &slow);
        let flood = "x".repeat(crate::outbox::QUEUE_MAX + 1);
        let mut rest = flood.as_bytes();
        while !rest.is_empty() {
            rest = &rest[mirror.absorb(rest)..];
        }
        mirror.absorb(b"\r\nlast words");
        mirror.close();
        for outbox in [slow, first] {
            let end = String::from_utf8(delivered(&mut mirror, &outbox)).unwrap();
            assert!(end.contains("last words"), "{end:?}");
            assert_eq!(outbox.next(), Batch::Closed);
        }
    }
}
