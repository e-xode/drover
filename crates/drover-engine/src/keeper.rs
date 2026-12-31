use crate::failure::{report, report_unless_closed};
use crate::kept::{self, resume_words, types_agents, Entry, Kept, Word};
use crate::outbox::locked;
use crate::protocol::{directory, position, tab_name, title};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

pub const TYPING_PAUSE: Duration = Duration::from_secs(1);
pub const SURVIVAL: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_secs(30);
const BRIEF: Duration = Duration::from_secs(5);
const REOPEN_PAUSE: Duration = Duration::from_secs(60);
const ASKING_PAUSE: Duration = Duration::from_secs(30);
const REFRESH_PAUSE: Duration = Duration::from_secs(5);
const REFRESH_DELAY: Duration = Duration::from_secs(1);
const ADOPTION_PAUSE: Duration = Duration::from_secs(30);
const LEAD_MARGIN_SECONDS: u64 = 60;
const FRONT_PATIENCE: Duration = Duration::from_secs(5);
const FRONT_PAUSE: Duration = Duration::from_millis(100);
pub const PRESENCE_PATIENCE: Duration = Duration::from_secs(2);
const NOT_THE_USER: u32 = 0x4000_0000;
const ROW_START: &str = "//|";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    Done,
    Busy,
    Touched,
}

pub fn type_in_turn<T>(
    typing: Vec<(T, String)>,
    attempt: impl Fn(&T, &str) -> io::Result<Typing>,
    skipped: impl Fn(&T),
) {
    for (tab, word) in typing {
        thread::sleep(TYPING_PAUSE);
        let deadline = Instant::now() + FRONT_PATIENCE;
        loop {
            match attempt(&tab, &word) {
                Ok(Typing::Done) => break,
                Ok(Typing::Busy) if Instant::now() < deadline => thread::sleep(FRONT_PAUSE),
                Ok(_) => {
                    skipped(&tab);
                    break;
                }
                Err(error) => {
                    report_unless_closed(&error);
                    skipped(&tab);
                    break;
                }
            }
        }
    }
}

fn parameters(sequence: &[u8]) -> bool {
    sequence
        .iter()
        .all(|byte| byte.is_ascii_digit() || *byte == b';' || *byte == b'?' || *byte == b'>')
}

fn answered_by_a_terminal(sequence: &[u8], last: u8) -> bool {
    match last {
        b'c' => parameters(sequence) && matches!(sequence.first(), Some(b'?' | b'>')),
        b'R' => parameters(sequence) && sequence.contains(&b';'),
        b'n' | b't' => parameters(sequence) && !sequence.is_empty(),
        b'y' => sequence.strip_suffix(b"$").is_some_and(parameters),
        b'I' | b'O' => sequence.is_empty(),
        _ => false,
    }
}

fn after_a_report(bytes: &[u8]) -> Option<&[u8]> {
    let [0x1b, kind, rest @ ..] = bytes else {
        return None;
    };
    match kind {
        b'[' => {
            let end = rest.iter().position(|byte| (0x40..=0x7e).contains(byte))?;
            answered_by_a_terminal(&rest[..end], rest[end]).then(|| &rest[end + 1..])
        }
        b']' | b'P' => rest.iter().enumerate().find_map(|(at, byte)| match byte {
            0x07 => Some(&rest[at + 1..]),
            0x1b if rest.get(at + 1) == Some(&b'\\') => Some(&rest[at + 2..]),
            _ => None,
        }),
        _ => None,
    }
}

pub fn typed_by_a_person(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    while !rest.is_empty() {
        match after_a_report(rest) {
            Some(left) => rest = left,
            None => return true,
        }
    }
    false
}

pub fn folders_there(
    folders: impl IntoIterator<Item = String>,
    patience: Duration,
    probe: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> BTreeSet<String> {
    let probe = Arc::new(probe);
    let (found, heard) = channel();
    let mut asked = 0;
    for folder in folders.into_iter().collect::<BTreeSet<_>>() {
        let (probe, found) = (probe.clone(), found.clone());
        let asking = thread::Builder::new().spawn(move || {
            let there = probe(&folder);
            if found.send((folder, there)).is_err() {
                report("a folder answered too late");
            }
        });
        match asking {
            Ok(_) => asked += 1,
            Err(error) => report(error),
        }
    }
    let deadline = Instant::now() + patience;
    let mut there = BTreeSet::new();
    for _ in 0..asked {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok((folder, answer)) = heard.recv_timeout(left) else {
            break;
        };
        if answer {
            there.insert(folder);
        }
    }
    there
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    ByItself,
    Killed,
}

impl Ending {
    pub fn of_exit_code(code: Option<u32>, in_time: bool) -> Self {
        match code {
            Some(code) if in_time && code < NOT_THE_USER => Ending::ByItself,
            _ => Ending::Killed,
        }
    }
}

#[derive(Default)]
pub struct Stir {
    pending: AtomicBool,
    lock: Mutex<()>,
    woken: Condvar,
}

impl Stir {
    pub fn stir(&self) {
        if !self.pending.load(Ordering::SeqCst) && !self.pending.swap(true, Ordering::SeqCst) {
            let _held = locked(&self.lock);
            self.woken.notify_all();
        }
    }

    pub fn wait(&self, until: Option<Instant>) {
        let mut held = locked(&self.lock);
        while !self.pending.load(Ordering::SeqCst) {
            held = match until {
                None => self
                    .woken
                    .wait(held)
                    .unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let Some(left) = until.checked_duration_since(Instant::now()) else {
                        return;
                    };
                    self.woken
                        .wait_timeout(held, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    pub fn take(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct Asking {
    asked: Option<Instant>,
    unasked: bool,
}

impl Asking {
    pub fn now(&mut self, wrote: bool, any: bool) -> bool {
        self.unasked = (self.unasked || wrote) && any;
        let rested = self
            .asked
            .is_none_or(|asked| asked.elapsed() >= ASKING_PAUSE);
        let asking = self.unasked && rested;
        if asking {
            self.unasked = false;
            self.asked = Some(Instant::now());
        }
        asking
    }

    pub fn due(&self) -> Option<Instant> {
        self.asked
            .filter(|_| self.unasked)
            .map(|asked| asked + ASKING_PAUSE)
    }
}

pub fn keep_up_to_date(
    stirred: &Stir,
    deadline: impl Fn() -> Option<Instant>,
    mut refresh: impl FnMut(&mut Asking),
) -> ! {
    let mut asking = Asking::default();
    let mut refreshed: Option<Instant> = None;
    loop {
        stirred.wait([deadline(), asking.due()].into_iter().flatten().min());
        let since = refreshed.map_or(REFRESH_PAUSE, |at| at.elapsed());
        thread::sleep(REFRESH_PAUSE.saturating_sub(since).max(REFRESH_DELAY));
        stirred.take();
        refresh(&mut asking);
        refreshed = Some(Instant::now());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    Free,
    Due,
    Awaiting(Instant),
    Staying(Option<String>),
}

#[derive(Debug, Clone)]
pub struct Facts {
    pub directory: String,
    pub agent: Option<Word>,
    pub process: u32,
    pub activity: u64,
    pub hidden: bool,
}

#[derive(Debug)]
pub struct Planned {
    pub name: String,
    pub order: Option<u32>,
    pub title: String,
    pub open_at: String,
    pub word: Option<String>,
    pub hold: Hold,
}

struct Held {
    token: String,
    entry: Entry,
    hold: Hold,
    owner: Option<u32>,
    told: Option<String>,
    activity: u64,
    restored: Option<Instant>,
    reopened: Option<Instant>,
}

impl Held {
    fn new(token: &str, entry: Entry, hold: Hold) -> Self {
        Self {
            token: token.to_string(),
            entry,
            hold,
            owner: None,
            told: None,
            activity: 0,
            restored: None,
            reopened: None,
        }
    }

    fn live(&self) -> bool {
        !self.token.is_empty()
    }

    fn waits(&self, facts: &Facts, now: Instant) -> bool {
        match &self.hold {
            Hold::Free => false,
            Hold::Due => true,
            Hold::Awaiting(deadline) => facts.agent != self.entry.agent && now < *deadline,
            Hold::Staying(first) => {
                facts.agent.is_none()
                    && first.as_ref().is_none_or(|first| *first == facts.directory)
            }
        }
    }

    fn observe(&mut self, facts: &Facts, now: Instant) {
        self.activity = facts.activity;
        if self.waits(facts, now) {
            if let Hold::Staying(first @ None) = &mut self.hold {
                *first = Some(facts.directory.clone());
            }
            return;
        }
        let elsewhere = matches!(self.hold, Hold::Staying(_));
        self.hold = Hold::Free;
        let replaced = self.owner.is_some_and(|owner| owner != facts.process);
        let another = !facts.hidden && (facts.agent != self.entry.agent || replaced);
        if another || elsewhere {
            self.entry.conversation = None;
            self.told = None;
        }
        if !facts.hidden || elsewhere {
            self.entry.agent = facts.agent;
            self.owner = facts.agent.map(|_| facts.process);
        }
        if facts.hidden && self.entry.conversation.is_some() {
            return;
        }
        let told = self.told.as_deref().filter(|_| !facts.hidden);
        if let Ok(place) = directory(told.unwrap_or(&facts.directory)) {
            self.entry.directory = place;
        }
    }
}

fn session_of(name: &str) -> Option<&str> {
    name.split('_').nth(1)
}

fn planned(entry: &Entry, word: Option<String>, home: &str, there: bool) -> Planned {
    let word = word.filter(|_| there);
    let hold = match (&word, entry.agent) {
        (Some(_), _) => Hold::Due,
        (None, Some(_)) => Hold::Staying(None),
        (None, None) if !there => Hold::Staying(None),
        (None, None) => Hold::Free,
    };
    Planned {
        name: entry.name.clone(),
        order: entry.order,
        title: entry.title.clone(),
        open_at: if there { &entry.directory } else { home }.to_string(),
        word,
        hold,
    }
}

pub struct Keeper {
    path: Option<PathBuf>,
    starts: u32,
    held: Vec<Held>,
    written: String,
    frozen: fn() -> bool,
    typing: bool,
    unsaved: bool,
}

impl Keeper {
    pub fn open(path: Option<PathBuf>, frozen: fn() -> bool) -> Self {
        let mut unsaved = false;
        let (path, kept) = match path {
            None => (None, Kept::default()),
            Some(path) => match kept::read(&path) {
                Ok(kept) => (Some(path), kept.unwrap_or_default()),
                Err(failure) => {
                    report(failure);
                    unsaved = true;
                    (None, Kept::default())
                }
            },
        };
        Self {
            path,
            written: kept.encode(),
            starts: kept.starts,
            held: kept
                .entries
                .into_iter()
                .map(|entry| Held::new("", entry, Hold::Free))
                .collect(),
            frozen,
            typing: true,
            unsaved,
        }
    }

    pub fn unsaved(&self) -> bool {
        self.unsaved
    }

    pub fn folder_of(&self, name: &str) -> Option<String> {
        self.held
            .iter()
            .find(|held| held.entry.name == name)
            .map(|held| held.entry.directory.clone())
    }

    pub fn folders(&self) -> Vec<String> {
        self.held
            .iter()
            .map(|held| held.entry.directory.clone())
            .collect()
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.held.iter().map(|held| held.entry.clone()).collect()
    }

    pub fn save(&mut self) {
        let Some(path) = &self.path else {
            return;
        };
        if (self.frozen)() {
            return;
        }
        let text = Kept {
            starts: self.starts,
            entries: self.entries(),
        }
        .encode();
        if text == self.written {
            self.unsaved = false;
            return;
        }
        match kept::write(path, &text) {
            Ok(()) => {
                self.written = text;
                self.unsaved = false;
            }
            Err(error) => {
                report(error);
                self.unsaved = true;
            }
        }
    }

    fn found(&mut self, token: &str) -> Option<&mut Held> {
        self.held
            .iter_mut()
            .find(|held| held.live() && held.token == token)
    }

    pub fn holds(&self, token: &str) -> bool {
        self.held
            .iter()
            .any(|held| held.live() && held.token == token)
    }

    pub fn opened(&mut self, token: &str, entry: Entry) {
        let hold = match entry.agent {
            Some(_) => Hold::Awaiting(Instant::now() + SETTLE),
            None => Hold::Free,
        };
        self.held.retain(|held| held.entry.name != entry.name);
        self.held.push(Held::new(token, entry, hold));
        self.save();
    }

    pub fn restoring(
        &mut self,
        home: &str,
        present: impl Fn(&str) -> bool,
        has_transcript: impl Fn(&str) -> bool,
    ) -> Vec<Planned> {
        let types = types_agents(self.starts);
        self.typing = types;
        self.starts = match self.held.is_empty() {
            true => 0,
            false => self.starts.saturating_add(1),
        };
        self.save();
        let entries = self.entries();
        let words = resume_words(&entries, has_transcript);
        entries
            .iter()
            .zip(words)
            .map(|(entry, word)| {
                let word = word.filter(|_| types);
                planned(entry, word, home, present(&entry.directory))
            })
            .collect()
    }

    pub fn again(
        &self,
        name: &str,
        home: &str,
        present: impl Fn(&str) -> bool,
        has_transcript: impl Fn(&str) -> bool,
    ) -> Option<Planned> {
        let entries = self.entries();
        let words = resume_words(&entries, has_transcript);
        let (entry, word) = entries
            .iter()
            .zip(words)
            .find(|(entry, _)| entry.name == name)?;
        let word = word.filter(|_| self.typing);
        let there = present(&entry.directory);
        Some(planned(entry, word, home, there))
    }

    pub fn bind(&mut self, name: &str, token: &str, hold: Hold) -> bool {
        let Some(held) = self.held.iter_mut().find(|held| held.entry.name == name) else {
            return false;
        };
        held.token = token.to_string();
        held.hold = hold;
        held.owner = None;
        held.told = None;
        held.restored = Some(Instant::now());
        true
    }

    pub fn typed(&mut self, token: &str) {
        if let Some(held) = self.found(token) {
            if held.hold == Hold::Due {
                held.hold = Hold::Awaiting(Instant::now() + SETTLE);
            }
        }
    }

    pub fn skipped(&mut self, token: &str) {
        if let Some(held) = self.found(token) {
            held.hold = Hold::Staying(None);
        }
    }

    pub fn survived(&mut self) {
        self.starts = 0;
        self.typing = true;
        self.save();
    }

    pub fn brief(&self, token: &str) -> bool {
        self.held
            .iter()
            .any(|held| held.token == token && held.restored.is_some_and(|at| at.elapsed() < BRIEF))
    }

    pub fn unbind(&mut self, token: &str) {
        if let Some(held) = self.found(token) {
            held.token.clear();
            held.hold = Hold::Free;
        }
    }

    pub fn ended(&mut self, token: &str) {
        self.held.retain(|held| !held.live() || held.token != token);
        self.save();
    }

    pub fn reopening(&mut self, token: &str) -> Option<String> {
        if (self.frozen)() {
            return None;
        }
        let held = self.found(token)?;
        if held.reopened.is_some_and(|at| at.elapsed() < REOPEN_PAUSE) {
            self.unbind(token);
            return None;
        }
        held.reopened = Some(Instant::now());
        Some(held.entry.name.clone())
    }

    pub fn killed(&mut self, name: &str) -> bool {
        let before = self.held.len();
        self.held.retain(|held| held.entry.name != name);
        let removed = self.held.len() != before;
        if removed {
            let session = session_of(name);
            let of_the_session = |held: &Held| session_of(&held.entry.name) == session;
            if !self
                .held
                .iter()
                .any(|held| held.live() && of_the_session(held))
            {
                self.held.retain(|held| !of_the_session(held));
            }
            self.save();
        }
        removed
    }

    pub fn titled(&mut self, name: &str, title: &str) {
        for held in self.held.iter_mut().filter(|held| held.entry.name == name) {
            held.entry.title = title.to_string();
        }
        self.save();
    }

    pub fn ordered(&mut self, position: u32, names: &[String]) {
        for held in &mut self.held {
            if names.contains(&held.entry.name) {
                held.entry.order = Some(position);
            }
        }
        self.save();
    }

    pub fn renamed(&mut self, pairs: &[(String, String)]) {
        self.held
            .retain(|held| held.live() || !pairs.iter().any(|(_, new)| *new == held.entry.name));
        for held in &mut self.held {
            if let Some((_, new)) = pairs.iter().find(|(old, _)| *old == held.entry.name) {
                held.entry.name = new.clone();
            }
        }
        self.save();
    }

    pub fn stopped(&mut self) {
        self.held.clear();
        self.starts = 0;
        self.save();
    }

    pub fn observe(&mut self, token: &str, facts: &Facts, now: Instant) {
        if let Some(held) = self.found(token) {
            held.observe(facts, now);
        }
    }

    pub fn told(&mut self, token: &str, process: u32, conversation: &str, place: Option<&str>) {
        let Some(held) = self.found(token) else {
            return;
        };
        let asked = held.hold == Hold::Free && held.entry.agent == Some(Word::Claude);
        if !asked || held.owner != Some(process) || !kept::valid_conversation(conversation) {
            return;
        }
        held.entry.conversation = Some(conversation.to_string());
        if let Some(place) = place.and_then(|place| directory(place).ok()) {
            held.entry.directory = place.clone();
            held.told = Some(place);
        }
    }

    pub fn settle(&mut self, now: Instant) {
        for held in &mut self.held {
            if matches!(held.hold, Hold::Awaiting(deadline) if deadline <= now) {
                held.hold = Hold::Free;
            }
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.held
            .iter()
            .filter(|held| held.live())
            .filter_map(|held| match held.hold {
                Hold::Awaiting(deadline) => Some(deadline),
                _ => None,
            })
            .min()
    }

    pub fn arrange(&mut self) {
        for later in 1..self.held.len() {
            let entry = &self.held[later].entry;
            if entry.agent != Some(Word::Opencode) {
                continue;
            }
            let leader = self.held[..later].iter().position(|held| {
                held.entry.agent == entry.agent && held.entry.directory == entry.directory
            });
            if let Some(leader) = leader {
                if self.held[later].activity > self.held[leader].activity + LEAD_MARGIN_SECONDS {
                    let moved = self.held.remove(later);
                    self.held.insert(leader, moved);
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub terminal: String,
}

struct Row {
    entry: Entry,
    terminal: String,
    activity: u64,
}

fn listed(row: &str) -> Option<Row> {
    let fields: Vec<&str> = row.strip_prefix(ROW_START)?.splitn(9, '|').collect();
    let [name, _, activity, _, terminal, agent, order, text, folder] = fields[..] else {
        return None;
    };
    let entry = Entry {
        name: tab_name(name).ok()?,
        order: position(order).ok(),
        title: title(text).unwrap_or_default(),
        directory: directory(folder).ok()?,
        agent: Word::parse(agent),
        conversation: None,
    };
    Some(Row {
        entry,
        terminal: terminal.to_string(),
        activity: activity.parse().unwrap_or_default(),
    })
}

fn written_at(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|written| written.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs())
}

pub fn adopt(
    path: &Path,
    rows: &str,
    unmoved: Option<&str>,
    runs: impl Fn(&Listed, Word) -> bool,
    ask: impl FnOnce(&[Listed]) -> Vec<(String, String)>,
) -> bool {
    let before = match kept::read(path) {
        Ok(before) => before,
        Err(failure) => {
            report(failure);
            return false;
        }
    };
    let previous = before.clone().unwrap_or_default();
    let since = written_at(path);
    let mut entries = previous.entries.clone();
    let mut conversing = Vec::new();
    let (mut unknown, mut wrote) = (false, false);
    for row in rows.lines().filter_map(listed) {
        let mut entry = row.entry;
        let tab = Listed {
            name: entry.name.clone(),
            terminal: row.terminal,
        };
        entry.agent = entry.agent.filter(|word| runs(&tab, *word));
        let known = entries.iter().position(|known| known.name == entry.name);
        if entry.agent == Some(Word::Claude) {
            let claude = known
                .map(|index| &entries[index])
                .filter(|known| known.agent == entry.agent);
            entry.conversation = claude.and_then(|known| known.conversation.clone());
            unknown |= claude.is_none();
            wrote |= row.activity >= since;
            conversing.push(tab);
        }
        match known {
            Some(index) => {
                if unmoved == Some(entry.directory.as_str()) {
                    entry.directory.clone_from(&entries[index].directory);
                }
                entries[index] = entry;
            }
            None => entries.push(entry),
        }
    }
    if before.is_none() && entries.is_empty() {
        return true;
    }
    let rested = kept::age(path) > ADOPTION_PAUSE;
    let due = !conversing.is_empty() && (unknown || (wrote && rested));
    if due {
        for (name, conversation) in ask(&conversing) {
            if let Some(entry) = entries.iter_mut().find(|entry| entry.name == name) {
                entry.conversation = Some(conversation);
            }
        }
    }
    let next = Kept {
        starts: previous.starts,
        entries,
    };
    if !due && before.as_ref() == Some(&next) {
        return true;
    }
    saved(path, &next)
}

fn saved(path: &Path, kept: &Kept) -> bool {
    kept::write(path, &kept.encode()).map_err(report).is_ok()
}

fn changed(path: &Path, change: impl FnOnce(&mut Vec<Entry>)) -> bool {
    let Ok(Some(before)) = kept::read(path) else {
        return true;
    };
    let mut next = before.clone();
    change(&mut next.entries);
    next == before || saved(path, &next)
}

fn named(row: &str) -> Option<&str> {
    row.strip_prefix(ROW_START)?.split('|').next()
}

pub fn forget_killed(path: &Path, name: &str, listing: impl FnOnce() -> Option<String>) -> bool {
    let session = session_of(name);
    let of_the_session = |listed: &str| session_of(listed) == session;
    let mut left = false;
    let forgotten = changed(path, |entries| {
        entries.retain(|entry| entry.name != name);
        left = entries.iter().any(|entry| of_the_session(&entry.name));
    });
    if !forgotten || !left {
        return forgotten;
    }
    let none_is_listed = listing().is_some_and(|rows| {
        !rows
            .lines()
            .filter_map(named)
            .any(|listed| listed != name && of_the_session(listed))
    });
    !none_is_listed
        || changed(path, |entries| {
            entries.retain(|entry| !of_the_session(&entry.name))
        })
}

pub fn follow_renamed(path: &Path, pairs: &[(String, String)]) -> bool {
    changed(path, |entries| {
        for entry in entries {
            if let Some((_, new)) = pairs.iter().find(|(old, _)| *old == entry.name) {
                entry.name = new.clone();
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f1a2b";
    const OTHER: &str = "11111111-2222-3333-4444-555555555555";

    #[cfg(target_os = "linux")]
    const HOME: &str = "/home/dev";
    #[cfg(windows)]
    const HOME: &str = r"C:\Users\dev";
    #[cfg(target_os = "linux")]
    const WORK: &str = "/srv/api";
    #[cfg(windows)]
    const WORK: &str = r"C:\work\api";
    #[cfg(target_os = "linux")]
    const ELSEWHERE: &str = "/srv/other";
    #[cfg(windows)]
    const ELSEWHERE: &str = r"C:\work\other";

    fn never() -> bool {
        false
    }

    fn entry(name: &str, agent: Option<Word>) -> Entry {
        Entry {
            name: name.to_string(),
            order: None,
            title: String::new(),
            directory: WORK.to_string(),
            agent,
            conversation: None,
        }
    }

    fn facts(directory: &str, agent: Option<Word>, process: u32) -> Facts {
        Facts {
            directory: directory.to_string(),
            agent,
            process,
            activity: 0,
            hidden: false,
        }
    }

    fn keeper(place: &Path, entries: &[Entry], starts: u32) -> Keeper {
        let path = place.join("sessions").join("machine.tabs");
        let kept = Kept {
            starts,
            entries: entries.to_vec(),
        };
        kept::write(&path, &kept.encode()).unwrap();
        Keeper::open(Some(path), never)
    }

    fn written(place: &Path) -> Kept {
        kept::read(&place.join("sessions").join("machine.tabs"))
            .unwrap()
            .unwrap()
    }

    fn conversing(id: &str) -> Entry {
        Entry {
            conversation: Some(id.to_string()),
            ..entry("drv_a_claude_1", Some(Word::Claude))
        }
    }

    #[test]
    fn a_restored_tab_keeps_what_is_written_until_its_agent_is_there() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 0);
        let planned = keeper.restoring(HOME, |_| true, |_| true);
        assert_eq!(planned[0].word, Some(format!("claude --resume {ID}")));
        assert_eq!(planned[0].open_at, WORK);
        assert_eq!(written(place.path()).starts, 1);
        keeper.bind("drv_a_claude_1", "t1", planned[0].hold.clone());
        assert!(keeper.brief("t1"));
        let now = Instant::now();
        keeper.typed("t1");
        keeper.observe("t1", &facts(WORK, None, 10), now);
        assert_eq!(keeper.entries(), [conversing(ID)]);
        keeper.observe("t1", &facts(WORK, Some(Word::Claude), 20), now);
        assert_eq!(keeper.entries(), [conversing(ID)]);
        keeper.told("t1", 20, OTHER, None);
        assert_eq!(keeper.entries(), [conversing(OTHER)]);
        keeper.told("t1", 21, ID, None);
        keeper.told("t1", 20, "$(id)", None);
        assert_eq!(keeper.entries(), [conversing(OTHER)]);
        keeper.observe("t1", &facts(WORK, Some(Word::Claude), 30), now);
        assert_eq!(keeper.entries()[0].conversation, None);
        keeper.observe("t1", &facts(ELSEWHERE, None, 10), now);
        keeper.save();
        assert_eq!(
            written(place.path()).entries,
            [Entry {
                directory: ELSEWHERE.to_string(),
                ..entry("drv_a_claude_1", None)
            }]
        );
    }

    #[test]
    fn a_folder_claude_told_outlives_one_look_that_misses_it() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[], 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        let now = Instant::now();
        keeper.observe("t1", &facts(HOME, Some(Word::Claude), 20), now);
        keeper.told("t1", 20, ID, Some(WORK));
        assert_eq!(keeper.entries()[0].directory, WORK);
        keeper.observe("t1", &facts(WORK, None, 10), now);
        assert_eq!(keeper.entries(), [entry("drv_a_bash_1", None)]);
    }

    fn hidden(directory: &str) -> Facts {
        Facts {
            hidden: true,
            ..facts(directory, None, 30)
        }
    }

    #[test]
    fn an_agent_hidden_by_an_interpreter_stays_in_the_folder_of_its_known_conversation() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[], 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        let now = Instant::now();
        keeper.observe("t1", &facts(WORK, Some(Word::Claude), 20), now);
        keeper.told("t1", 20, ID, Some(WORK));
        keeper.observe("t1", &hidden(ELSEWHERE), now);
        assert_eq!(
            keeper.entries(),
            [Entry {
                name: "drv_a_bash_1".to_string(),
                ..conversing(ID)
            }]
        );
    }

    #[test]
    fn an_agent_hidden_by_an_interpreter_with_no_known_conversation_moves_its_folder() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[], 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        let now = Instant::now();
        keeper.observe("t1", &facts(WORK, Some(Word::Claude), 20), now);
        keeper.observe("t1", &hidden(ELSEWHERE), now);
        assert_eq!(
            keeper.entries(),
            [Entry {
                directory: ELSEWHERE.to_string(),
                ..entry("drv_a_bash_1", Some(Word::Claude))
            }]
        );
    }

    #[test]
    fn a_tab_that_leaves_its_folder_while_waiting_for_its_agent_keeps_no_agent() {
        for waiting in [conversing(ID), entry("drv_a_claude_1", Some(Word::Claude))] {
            let place = tempfile::tempdir().unwrap();
            let mut keeper = keeper(place.path(), std::slice::from_ref(&waiting), 0);
            keeper.restoring(HOME, |_| true, |_| true);
            keeper.bind("drv_a_claude_1", "t1", Hold::Staying(None));
            let now = Instant::now();
            keeper.observe("t1", &hidden(WORK), now);
            assert_eq!(keeper.entries(), std::slice::from_ref(&waiting));
            keeper.observe("t1", &hidden(ELSEWHERE), now);
            assert_eq!(
                keeper.entries(),
                [Entry {
                    directory: ELSEWHERE.to_string(),
                    ..entry("drv_a_claude_1", None)
                }]
            );
        }
    }

    #[test]
    fn a_listed_home_folder_does_not_erase_the_known_one_where_the_engine_saw_no_move() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let listed = |folder: &str| format!("//|drv_a_bash_1|0|5|1|pts/1||||{folder}\n");
        let adopted = |folder: &str, unmoved| {
            assert!(adopt(
                &path,
                &listed(folder),
                unmoved,
                |_, _| true,
                |_| Vec::new()
            ));
            written(place.path()).entries[0].directory.clone()
        };
        assert_eq!(adopted(HOME, Some(HOME)), HOME);
        assert_eq!(adopted(WORK, Some(HOME)), WORK);
        assert_eq!(adopted(HOME, Some(HOME)), WORK);
        assert_eq!(adopted(ELSEWHERE, Some(HOME)), ELSEWHERE);
        assert_eq!(adopted(HOME, None), HOME);
    }

    #[test]
    fn an_agent_that_never_comes_is_given_up() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 0);
        let planned = keeper.restoring(HOME, |_| true, |_| true);
        keeper.bind("drv_a_claude_1", "t1", planned[0].hold.clone());
        keeper.typed("t1");
        let later = keeper.deadline().unwrap() + TYPING_PAUSE;
        keeper.observe("t1", &facts(WORK, None, 10), later);
        keeper.settle(later);
        assert_eq!(keeper.entries(), [entry("drv_a_claude_1", None)]);
        assert_eq!(keeper.deadline(), None);
    }

    #[test]
    fn a_tab_keeps_its_agent_until_its_word_is_typed_however_long_that_takes() {
        let place = tempfile::tempdir().unwrap();
        let entries: Vec<Entry> = (1..=8)
            .map(|index| Entry {
                name: format!("drv_a_claude_{index}"),
                ..conversing(ID)
            })
            .collect();
        let mut keeper = keeper(place.path(), &entries, 0);
        for (planned, index) in keeper.restoring(HOME, |_| true, |_| true).iter().zip(1..) {
            keeper.bind(&planned.name, &format!("t{index}"), planned.hold.clone());
        }
        let late = Instant::now() + SETTLE * 10;
        for index in 1..=8 {
            keeper.observe(&format!("t{index}"), &facts(WORK, None, index), late);
        }
        keeper.settle(late);
        assert_eq!(keeper.entries(), entries);
        assert_eq!(keeper.deadline(), None);

        let before = Instant::now();
        keeper.typed("t1");
        let deadline = keeper.deadline().unwrap();
        assert!(deadline >= before + SETTLE && deadline <= Instant::now() + SETTLE);
        keeper.settle(deadline);
        for index in 1..=8 {
            keeper.observe(&format!("t{index}"), &facts(WORK, None, index), deadline);
        }
        let kept = keeper.entries();
        assert_eq!(kept[0].agent, None);
        assert_eq!(kept[1..], entries[1..]);
    }

    #[test]
    fn a_word_that_cannot_be_typed_is_said_skipped() {
        let skipped = std::cell::Cell::new(0);
        type_in_turn(
            vec![((), "claude".to_string())],
            |_, _| Err(io::ErrorKind::BrokenPipe.into()),
            |_| skipped.set(skipped.get() + 1),
        );
        assert_eq!(skipped.get(), 1);
    }

    #[test]
    fn the_last_listed_tab_of_a_session_of_an_older_daemon_takes_the_session_with_it() {
        let place = tempfile::tempdir().unwrap();
        let entries = [
            entry("drv_a_bash_1", None),
            entry("drv_a_bash_2", None),
            entry("drv_b_bash_1", None),
        ];
        let path = place.path().join("sessions").join("machine.tabs");
        let rows = |names: &[&str]| {
            let rows: String = names
                .iter()
                .map(|name| format!("//|{name}|0|1|1|/dev/pts/1||||/srv\n"))
                .collect();
            Some(rows)
        };
        for (listing, left) in [
            (rows(&["drv_b_bash_1"]), 1),
            (rows(&["drv_a_bash_3", "drv_b_bash_1"]), 2),
            (None, 2),
        ] {
            keeper(place.path(), &entries, 0);
            assert!(forget_killed(&path, "drv_a_bash_1", || listing.clone()));
            assert_eq!(written(place.path()).entries, entries[3 - left..]);
        }
    }

    #[test]
    fn a_killed_tab_leaves_the_list_before_the_listing_which_loses_nothing_written_meanwhile() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let entries = [entry("drv_a_bash_1", None), entry("drv_a_bash_2", None)];
        keeper(place.path(), &entries, 0);
        assert!(forget_killed(&path, "drv_a_bash_1", || {
            assert_eq!(written(place.path()).entries, entries[1..]);
            keeper(
                place.path(),
                &[entries[1].clone(), entry("drv_b_bash_1", None)],
                0,
            );
            Some(String::new())
        }));
        assert_eq!(written(place.path()).entries, [entry("drv_b_bash_1", None)]);
    }

    #[test]
    fn a_missing_folder_opens_at_home_and_stays_written_until_the_user_moves() {
        let place = tempfile::tempdir().unwrap();
        let entries = [conversing(ID), entry("drv_b_bash_1", None)];
        let mut keeper = keeper(place.path(), &entries, 0);
        let planned = keeper.restoring(HOME, |_| false, |_| true);
        for (planned, token) in planned.iter().zip(["t1", "t2"]) {
            assert_eq!((planned.open_at.as_str(), &planned.word), (HOME, &None));
            keeper.bind(&planned.name, token, planned.hold.clone());
        }
        let now = Instant::now();
        for _ in 0..2 {
            keeper.observe("t1", &facts(HOME, None, 10), now);
            keeper.observe("t2", &facts(HOME, None, 11), now);
            assert_eq!(keeper.entries(), entries);
        }
        keeper.observe("t2", &facts(ELSEWHERE, None, 11), now);
        keeper.observe("t1", &facts(HOME, Some(Word::Claude), 12), now);
        let kept = keeper.entries();
        assert_eq!(kept[0].directory, HOME);
        assert_eq!(kept[0].conversation, None);
        assert_eq!(kept[1].directory, ELSEWHERE);
    }

    #[test]
    fn after_three_short_lives_no_agent_is_typed_and_nothing_is_lost() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 3);
        let planned = keeper.restoring(HOME, |_| true, |_| true);
        assert_eq!(planned[0].word, None);
        keeper.bind("drv_a_claude_1", "t1", planned[0].hold.clone());
        keeper.observe("t1", &facts(WORK, None, 10), Instant::now());
        keeper.save();
        assert_eq!(written(place.path()).entries, [conversing(ID)]);
        assert_eq!(written(place.path()).starts, 4);
        keeper.survived();
        assert_eq!(written(place.path()).starts, 0);
    }

    #[test]
    fn a_shell_killed_twice_within_a_minute_is_left_for_the_next_start() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[], 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        assert_eq!(keeper.reopening("t1"), Some("drv_a_bash_1".to_string()));
        let again = keeper.again("drv_a_bash_1", HOME, |_| true, |_| true);
        assert_eq!(again.unwrap().open_at, WORK);
        keeper.bind("drv_a_bash_1", "t2", Hold::Free);
        assert!(!keeper.holds("t1"));
        assert_eq!(keeper.reopening("t2"), None);
        assert!(!keeper.holds("t2"));
        assert_eq!(written(place.path()).entries, [entry("drv_a_bash_1", None)]);
    }

    #[test]
    fn a_closed_tab_leaves_the_list_and_takes_what_was_left_of_its_session() {
        let place = tempfile::tempdir().unwrap();
        let entries = [entry("drv_a_bash_2", None), entry("drv_b_bash_1", None)];
        let mut keeper = keeper(place.path(), &entries, 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        keeper.opened("t3", entry("drv_a_bash_3", None));
        assert!(keeper.killed("drv_a_bash_1"));
        assert_eq!(written(place.path()).entries.len(), 3);
        assert!(keeper.killed("drv_a_bash_3"));
        assert_eq!(written(place.path()).entries, [entry("drv_b_bash_1", None)]);
        assert!(!keeper.killed("drv_a_bash_3"));
        keeper.stopped();
        assert!(written(place.path()).entries.is_empty());
    }

    #[test]
    fn names_titles_and_places_follow_the_tabs() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[entry("drv_web_bash_1", None)], 0);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        keeper.renamed(&[("drv_a_bash_1".into(), "drv_web_bash_1".into())]);
        keeper.titled("drv_web_bash_1", "l'été; rm ~");
        keeper.ordered(2, &["drv_web_bash_1".to_string()]);
        assert_eq!(
            written(place.path()).entries,
            [Entry {
                title: "l'été; rm ~".to_string(),
                order: Some(2),
                ..entry("drv_web_bash_1", None)
            }]
        );
        keeper.ended("t1");
        assert!(written(place.path()).entries.is_empty());
    }

    #[test]
    fn the_opencode_tab_that_wrote_last_leads_its_folder() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[], 0);
        let tab = |name: &str| entry(name, Some(Word::Opencode));
        keeper.opened("t1", tab("drv_a_opencode_1"));
        keeper.opened("t2", tab("drv_a_opencode_2"));
        let written_at = |activity| Facts {
            activity,
            ..facts(WORK, Some(Word::Opencode), 5)
        };
        let now = Instant::now();
        keeper.observe("t1", &written_at(100), now);
        keeper.observe("t2", &written_at(130), now);
        keeper.arrange();
        assert_eq!(keeper.entries()[0].name, "drv_a_opencode_1");
        keeper.observe("t2", &written_at(200), now);
        keeper.arrange();
        assert_eq!(keeper.entries()[0].name, "drv_a_opencode_2");
    }

    #[test]
    fn a_refused_file_is_never_written() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("machine.tabs");
        std::fs::write(&path, "not ours\n").unwrap();
        let mut keeper = Keeper::open(Some(path.clone()), never);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        keeper.stopped();
        assert!(!adopt(&path, "", None, |_, _| true, |_| Vec::new()));
        forget_killed(&path, "drv_a_bash_1", || None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not ours\n");
    }

    #[test]
    fn a_frozen_engine_writes_nothing_and_reopens_nothing() {
        fn always() -> bool {
            true
        }
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("machine.tabs");
        let mut keeper = Keeper::open(Some(path.clone()), always);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        assert_eq!(keeper.reopening("t1"), None);
        assert!(!path.exists());
    }

    #[test]
    fn the_tabs_of_an_older_engine_are_taken_over_from_its_listing() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let rows = format!(
            "//|drv_a_claude_1|0|5|1|pts/1|claude|7|été|{WORK}\n\
             //state|drv_a_claude_1|working||5\n\
             //|drv_a_bash_1|0|5|1|pts/2||||{ELSEWHERE}\n\
             //|drv_a_bash_2;id|0|5|1|pts/3||||{WORK}\n\
             //|drv_a_bash_3|0|5|1|pts/3||||relative\n"
        );
        adopt(
            &path,
            &rows,
            None,
            |_, _| true,
            |asked| {
                assert_eq!(asked.len(), 1);
                assert_eq!(asked[0].terminal, "pts/1");
                vec![(asked[0].name.clone(), ID.to_string())]
            },
        );
        let expected = [
            Entry {
                order: Some(7),
                title: "été".to_string(),
                ..conversing(ID)
            },
            Entry {
                directory: ELSEWHERE.to_string(),
                ..entry("drv_a_bash_1", None)
            },
        ];
        assert_eq!(written(place.path()).entries, expected);
        adopt(
            &path,
            &rows,
            None,
            |_, _| true,
            |_| panic!("asked again too soon"),
        );
        assert_eq!(written(place.path()).entries, expected);
        assert!(forget_killed(&path, "drv_a_claude_1", || None));
        assert_eq!(written(place.path()).entries, expected[1..]);
    }

    fn row(name: &str, activity: u64, agent: &str) -> String {
        format!("//|{name}|0|{activity}|1|pts/1|{agent}|||{WORK}\n")
    }

    #[test]
    fn a_listing_that_shrinks_takes_nothing_from_the_list() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let both = row("drv_a_bash_1", 1, "") + &row("drv_b_bash_1", 1, "");
        for rows in [both, row("drv_a_bash_1", 1, ""), String::new()] {
            assert!(adopt(&path, &rows, None, |_, _| true, |_| Vec::new()));
        }
        assert_eq!(
            written(place.path()).entries,
            [entry("drv_a_bash_1", None), entry("drv_b_bash_1", None)]
        );
        assert!(follow_renamed(
            &path,
            &[("drv_b_bash_1".into(), "drv_c_bash_1".into())]
        ));
        assert_eq!(written(place.path()).entries[1].name, "drv_c_bash_1");
    }

    #[test]
    fn an_agent_the_engine_may_not_run_is_taken_over_as_a_shell() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        adopt(
            &path,
            &row("drv_a_claude_1", 1, "claude"),
            None,
            |_, _| false,
            |_| panic!("asked about a program of another"),
        );
        assert_eq!(
            written(place.path()).entries,
            [entry("drv_a_claude_1", None)]
        );
    }

    #[test]
    fn claude_is_asked_again_for_an_older_engine_only_once_it_wrote() {
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("sessions").join("machine.tabs");
        let asked = std::cell::Cell::new(0);
        let adopted = |activity| {
            adopt(
                &path,
                &row("drv_a_claude_1", activity, "claude"),
                None,
                |_, _| true,
                |_| {
                    asked.set(asked.get() + 1);
                    Vec::new()
                },
            )
        };
        let aged = || {
            let earlier = std::time::SystemTime::now() - 2 * ADOPTION_PAUSE;
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(earlier).unwrap();
        };
        adopted(1);
        assert_eq!(asked.get(), 1);
        aged();
        adopted(1);
        assert_eq!(asked.get(), 1);
        adopted(written_at(&path) + 1);
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn an_entry_that_is_gone_is_not_bound() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[entry("drv_a_bash_1", None)], 0);
        assert!(keeper.bind("drv_a_bash_1", "t1", Hold::Free));
        assert!(keeper.killed("drv_a_bash_1"));
        assert!(!keeper.bind("drv_a_bash_1", "t2", Hold::Free));
        assert!(!keeper.holds("t2"));
    }

    #[test]
    fn a_shell_opened_again_after_three_short_lives_types_no_agent() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 3);
        keeper.restoring(HOME, |_| true, |_| true);
        let again = keeper.again("drv_a_claude_1", HOME, |_| true, |_| true);
        assert_eq!(again.unwrap().word, None);
        keeper.survived();
        let again = keeper.again("drv_a_claude_1", HOME, |_| true, |_| true);
        assert_eq!(again.unwrap().word, Some(format!("claude --resume {ID}")));
    }

    #[test]
    fn a_tab_the_user_typed_in_keeps_what_is_written_of_its_agent() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 0);
        let planned = keeper.restoring(HOME, |_| true, |_| true);
        keeper.bind("drv_a_claude_1", "t1", planned[0].hold.clone());
        keeper.skipped("t1");
        let later = Instant::now() + 2 * SETTLE;
        keeper.observe("t1", &facts(WORK, None, 10), later);
        keeper.settle(later);
        assert_eq!(keeper.entries(), [conversing(ID)]);
    }

    #[test]
    fn only_what_a_person_types_marks_a_tab() {
        for report in [
            "\x1b[?1;2c",
            "\x1b[>0;276;0c",
            "\x1b[24;80R",
            "\x1b[1;1R\x1b[?1;2c",
            "\x1b[0n",
            "\x1b[?2026;2$y",
            "\x1b[8;24;80t",
            "\x1b[I\x1b[O",
            "\x1b]11;rgb:1111/1111/1111\x07",
            "\x1b]10;rgb:ffff/ffff/ffff\x1b\\",
            "\x1bP1$r0m\x1b\\",
            "",
        ] {
            assert!(!typed_by_a_person(report.as_bytes()), "{report:?}");
        }
        for keys in [
            "a",
            "\r",
            "\x03",
            "\x1b",
            "\x1b[A",
            "\x1b[3~",
            "\x1bOP",
            "\x1b[200~pasted\x1b[201~",
            "\x1b[<0;3;4M",
            "\x1b[?1;2cls",
            "\x1b]11;unfinished",
        ] {
            assert!(typed_by_a_person(keys.as_bytes()), "{keys:?}");
        }
    }

    #[test]
    fn a_folder_that_does_not_answer_is_left_out_and_holds_nothing_up() {
        let started = Instant::now();
        let folders = ["/srv/there", "/mnt/dead", "/srv/gone"].map(str::to_string);
        let there = folders_there(folders, Duration::from_millis(300), |folder| {
            if folder == "/mnt/dead" {
                thread::sleep(Duration::from_secs(30));
            }
            folder != "/srv/gone"
        });
        assert_eq!(there, BTreeSet::from(["/srv/there".to_string()]));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_list_that_cannot_be_written_is_said() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = Keeper::open(Some(place.path().join("x".repeat(254))), never);
        keeper.opened("t1", entry("drv_a_bash_1", None));
        assert!(keeper.unsaved());
    }

    #[test]
    fn only_a_shell_that_ends_by_itself_is_the_user() {
        assert_eq!(Ending::of_exit_code(Some(0), true), Ending::ByItself);
        assert_eq!(Ending::of_exit_code(Some(1), true), Ending::ByItself);
        assert_eq!(
            Ending::of_exit_code(Some(0xC000_013A), true),
            Ending::Killed
        );
        assert_eq!(
            Ending::of_exit_code(Some(0x4001_0004), true),
            Ending::Killed
        );
        assert_eq!(Ending::of_exit_code(Some(u32::MAX), true), Ending::Killed);
        assert_eq!(Ending::of_exit_code(Some(1), false), Ending::Killed);
        assert_eq!(Ending::of_exit_code(None, true), Ending::Killed);
    }

    #[test]
    fn claude_is_asked_only_after_it_wrote_and_not_too_often() {
        let mut asking = Asking::default();
        assert!(!asking.now(false, true));
        assert!(asking.now(true, true));
        assert_eq!(asking.due(), None);
        assert!(!asking.now(true, true));
        assert!(asking.due().is_some());
        assert!(!asking.now(false, false));
        assert_eq!(asking.due(), None);
    }
}
