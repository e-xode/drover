use crate::failure::report;
use crate::kept::{self, resume_words, types_agents, Entry, Kept, Word};
use crate::outbox::locked;
use crate::protocol::{directory, position, tab_name, title};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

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
const NOT_THE_USER: u32 = 0x4000_0000;
const ROW_START: &str = "//|";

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
    Awaiting(Instant),
    Staying(Option<String>),
}

#[derive(Debug, Clone)]
pub struct Facts {
    pub directory: String,
    pub agent: Option<Word>,
    pub process: u32,
    pub activity: u64,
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
        if facts.agent != self.entry.agent || replaced || elsewhere {
            self.entry.conversation = None;
            self.told = None;
        }
        self.entry.agent = facts.agent;
        self.owner = facts.agent.map(|_| facts.process);
        if let Ok(place) = directory(self.told.as_deref().unwrap_or(&facts.directory)) {
            self.entry.directory = place;
        }
    }
}

fn session_of(name: &str) -> Option<&str> {
    name.split('_').nth(1)
}

fn planned(
    entry: &Entry,
    word: Option<String>,
    home: &str,
    there: bool,
    deadline: Instant,
) -> Planned {
    let word = word.filter(|_| there);
    let hold = match (&word, entry.agent) {
        (Some(_), _) => Hold::Awaiting(deadline),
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
}

impl Keeper {
    pub fn open(path: Option<PathBuf>, frozen: fn() -> bool) -> Self {
        let (path, kept) = match path {
            None => (None, Kept::default()),
            Some(path) => match kept::read(&path) {
                Ok(kept) => (Some(path), kept.unwrap_or_default()),
                Err(failure) => {
                    report(failure);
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
        }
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
            return;
        }
        match kept::write(path, &text) {
            Ok(()) => self.written = text,
            Err(error) => report(error),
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
        self.starts = match self.held.is_empty() {
            true => 0,
            false => self.starts.saturating_add(1),
        };
        self.save();
        let entries = self.entries();
        let words = resume_words(&entries, has_transcript);
        let mut deadline = Instant::now() + SETTLE;
        entries
            .iter()
            .zip(words)
            .map(|(entry, word)| {
                let word = word.filter(|_| types);
                let there = present(&entry.directory);
                let planned = planned(entry, word, home, there, deadline);
                if planned.word.is_some() {
                    deadline += TYPING_PAUSE;
                }
                planned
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
        let there = present(&entry.directory);
        Some(planned(entry, word, home, there, Instant::now() + SETTLE))
    }

    pub fn bind(&mut self, name: &str, token: &str, hold: Hold) {
        if let Some(held) = self.held.iter_mut().find(|held| held.entry.name == name) {
            held.token = token.to_string();
            held.hold = hold;
            held.owner = None;
            held.told = None;
            held.restored = Some(Instant::now());
        }
    }

    pub fn survived(&mut self) {
        self.starts = 0;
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

fn listed(row: &str) -> Option<(Entry, String)> {
    let fields: Vec<&str> = row.strip_prefix(ROW_START)?.splitn(9, '|').collect();
    let [name, _, _, _, terminal, agent, order, text, folder] = fields[..] else {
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
    Some((entry, terminal.to_string()))
}

pub fn adopt(path: &Path, rows: &str, ask: impl FnOnce(&[Listed]) -> Vec<(String, String)>) {
    let before = match kept::read(path) {
        Ok(before) => before,
        Err(failure) => return report(failure),
    };
    let previous = before.clone().unwrap_or_default();
    let (mut entries, mut conversing) = (Vec::new(), Vec::new());
    for (mut entry, terminal) in rows.lines().filter_map(listed) {
        if entry.agent == Some(Word::Claude) {
            entry.conversation = previous
                .entries
                .iter()
                .find(|known| known.name == entry.name && known.agent == entry.agent)
                .and_then(|known| known.conversation.clone());
            conversing.push(Listed {
                name: entry.name.clone(),
                terminal,
            });
        }
        entries.push(entry);
    }
    if before.is_none() && entries.is_empty() {
        return;
    }
    let due = !conversing.is_empty() && (before.is_none() || kept::age(path) > ADOPTION_PAUSE);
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
    if due || before.as_ref() != Some(&next) {
        if let Err(error) = kept::write(path, &next.encode()) {
            report(error);
        }
    }
}

pub fn forget_killed(path: &Path, name: &str) {
    let Ok(Some(mut kept)) = kept::read(path) else {
        return;
    };
    let before = kept.entries.len();
    kept.entries.retain(|entry| entry.name != name);
    if kept.entries.len() != before {
        if let Err(error) = kept::write(path, &kept.encode()) {
            report(error);
        }
    }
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
    fn an_agent_that_never_comes_is_given_up() {
        let place = tempfile::tempdir().unwrap();
        let mut keeper = keeper(place.path(), &[conversing(ID)], 0);
        let planned = keeper.restoring(HOME, |_| true, |_| true);
        keeper.bind("drv_a_claude_1", "t1", planned[0].hold.clone());
        let later = keeper.deadline().unwrap() + TYPING_PAUSE;
        keeper.observe("t1", &facts(WORK, None, 10), later);
        keeper.settle(later);
        assert_eq!(keeper.entries(), [entry("drv_a_claude_1", None)]);
        assert_eq!(keeper.deadline(), None);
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
        adopt(&path, "", |_| Vec::new());
        forget_killed(&path, "drv_a_bash_1");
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
        adopt(&path, &rows, |asked| {
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].terminal, "pts/1");
            vec![(asked[0].name.clone(), ID.to_string())]
        });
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
        adopt(&path, &rows, |_| panic!("asked again too soon"));
        assert_eq!(written(place.path()).entries, expected);
        forget_killed(&path, "drv_a_claude_1");
        assert_eq!(written(place.path()).entries, expected[1..]);
        adopt(&path, "", |_| Vec::new());
        assert!(written(place.path()).entries.is_empty());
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
