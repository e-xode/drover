use crate::emulator::Emulator;
use crate::failure::{report, report_unless_closed, Failure};
use crate::outbox::{locked, Outbox};
use crate::procfs::{agent_of, directory_of, printable};
use crate::protocol::Size;
use crate::pty::{set_size, start_shell};
use rustix::io::Errno;
use rustix::process::{kill_process, kill_process_group, Pid, Signal};
use rustix::termios::tcgetpgrp;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ROW_MARKER: &str = "//";
const SETTLE_MAX: Duration = Duration::from_millis(100);
const READ_SIZE: usize = 64 * 1024;

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

struct Shared {
    emulator: Emulator,
    clients: Vec<Arc<Outbox>>,
    activity: u64,
    title: String,
    order: Option<u32>,
    closed: bool,
}

pub struct Tab {
    master: File,
    tty: String,
    shell: Pid,
    created: u64,
    directory: String,
    shared: Mutex<Shared>,
    settled: Condvar,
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

impl Tab {
    pub fn start(
        directory: &Path,
        size: Size,
        order: Option<u32>,
    ) -> Result<(Arc<Self>, Child), Failure> {
        let terminal = start_shell(directory, size)?;
        let tab = Self {
            master: terminal.master,
            tty: terminal.tty,
            shell: Pid::from_child(&terminal.shell),
            created: now(),
            directory: directory.to_string_lossy().into_owned(),
            shared: Mutex::new(Shared {
                emulator: Emulator::new(size),
                clients: Vec::new(),
                activity: now(),
                title: String::new(),
                order,
                closed: false,
            }),
            settled: Condvar::new(),
        };
        Ok((Arc::new(tab), terminal.shell))
    }

    pub fn relay(&self) {
        let mut buffer = vec![0u8; READ_SIZE];
        loop {
            match (&self.master).read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => self.absorb(&buffer[..read]),
                Err(error) => {
                    report_unless_closed(&error);
                    break;
                }
            }
        }
    }

    fn absorb(&self, bytes: &[u8]) {
        let mut shared = locked(&self.shared);
        shared.emulator.feed(bytes);
        shared.activity = now();
        for client in &shared.clients {
            client.push(bytes);
        }
        if !shared.emulator.synchronized() {
            self.settled.notify_all();
        }
    }

    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        (&self.master).write_all(bytes)
    }

    pub fn resize(&self, size: Size) -> Result<(), Failure> {
        let mut shared = locked(&self.shared);
        shared.emulator.resize(size);
        set_size(&self.master, size)
    }

    pub fn subscribe(&self, history: usize) -> Option<Arc<Outbox>> {
        let mut shared = locked(&self.shared);
        if shared.closed {
            return None;
        }
        let outbox = Arc::new(Outbox::new(history));
        shared.clients.push(outbox.clone());
        Some(outbox)
    }

    pub fn unsubscribe(&self, outbox: &Arc<Outbox>) {
        locked(&self.shared)
            .clients
            .retain(|client| !Arc::ptr_eq(client, outbox));
        outbox.close();
    }

    pub fn snapshot_for(&self, outbox: &Outbox) -> Vec<u8> {
        let deadline = Instant::now() + SETTLE_MAX;
        let mut shared = locked(&self.shared);
        while shared.emulator.synchronized() && !shared.closed {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            shared = self
                .settled
                .wait_timeout(shared, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let snapshot = shared.emulator.snapshot(outbox.history());
        outbox.restart();
        snapshot
    }

    pub fn close(&self) {
        let mut shared = locked(&self.shared);
        shared.closed = true;
        for client in shared.clients.drain(..) {
            client.close();
        }
        drop(shared);
        self.settled.notify_all();
        let foreground = tcgetpgrp(&self.master)
            .ok()
            .filter(|group| *group != self.shell);
        for group in foreground.into_iter().chain([self.shell]) {
            hang_up(group);
        }
        expected(kill_process(self.shell, Signal::HUP));
    }

    pub fn set_title(&self, title: String) {
        locked(&self.shared).title = title;
    }

    pub fn set_order(&self, position: u32) {
        locked(&self.shared).order = Some(position);
    }

    fn foreground(&self) -> i32 {
        tcgetpgrp(&self.master)
            .unwrap_or(self.shell)
            .as_raw_nonzero()
            .get()
    }

    fn current_directory(&self, foreground: i32) -> String {
        directory_of(foreground)
            .or_else(|| directory_of(self.shell.as_raw_nonzero().get()))
            .unwrap_or_else(|| self.directory.clone())
    }

    pub fn row(&self, name: &str) -> String {
        let foreground = self.foreground();
        let directory = self.current_directory(foreground);
        let shared = locked(&self.shared);
        format!(
            "{ROW_MARKER}|{name}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            shared.clients.len(),
            shared.activity,
            self.created,
            self.tty,
            agent_of(foreground).unwrap_or(""),
            shared
                .order
                .map(|position| position.to_string())
                .unwrap_or_default(),
            shared.title,
            printable(&directory),
        )
    }
}
