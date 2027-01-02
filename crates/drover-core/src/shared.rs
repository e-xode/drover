use crate::config::ConfigStore;
use crate::error::CoreError;
use crate::keys::write_private;
use crate::machines::{Machine, LABEL_MAX};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub const RANK_STEP: u64 = 1 << 20;
pub const RANK_MAX: u64 = 1 << 50;
pub const UNSET_LOCAL_LABELS: [&str; 2] = ["This computer", "Cet ordinateur"];
pub const HELD_MAX: u64 = 512;
const UNNAMED_MACHINE: &str = "default|";
const ACCOUNT_MAX: usize = 512;
const RETRY_AFTER: Duration = Duration::from_secs(300);
const UNANSWERED_KEPT: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub account: String,
    pub name: String,
    pub rank: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sharing {
    pub machines_changed: bool,
    pub renamed_from: Option<String>,
    pub unshared: bool,
    pub share_offered: bool,
    pub sharing_failure: Option<CoreError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<T> {
    Absent,
    Held(T),
    Refused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write<T> {
    pub value: T,
    pub over: Option<T>,
    pub unanswered: Vec<T>,
}

impl<T: ToString> Write<T> {
    pub fn replaceable(&self) -> Vec<String> {
        self.over
            .iter()
            .chain(&self.unanswered)
            .map(ToString::to_string)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub name: Option<Write<String>>,
    pub rank: Option<Write<u64>>,
}

fn unseen_character(character: char) -> bool {
    character.is_control()
        || (character.is_whitespace() && character != ' ')
        || matches!(
            character,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{17b4}'
                | '\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0e}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffd}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

pub fn shareable_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= LABEL_MAX
        && name.trim() == name
        && !name.chars().any(unseen_character)
}

pub fn read_name(raw: &str) -> Found<String> {
    match raw {
        "" => Found::Absent,
        name if shareable_name(name) => Found::Held(name.to_string()),
        _ => Found::Refused,
    }
}

pub fn read_rank(raw: &str) -> Found<u64> {
    if raw.is_empty() {
        return Found::Absent;
    }
    match raw.parse() {
        Ok(rank @ 1..=RANK_MAX) if raw.bytes().all(|byte| byte.is_ascii_digit()) => {
            Found::Held(rank)
        }
        _ => Found::Refused,
    }
}

fn folded(name: &str) -> String {
    name.replace('\u{fe0f}', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
        .to_lowercase()
}

fn names_this_computer(name: &str) -> bool {
    let name = folded(name);
    UNSET_LOCAL_LABELS.iter().any(|label| folded(label) == name)
}

fn account_of(raw: &str) -> String {
    if raw.len() > ACCOUNT_MAX {
        return String::new();
    }
    raw.trim_end_matches('/').to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Value<T> {
    seen: Option<T>,
    pending: Option<T>,
    #[serde(default = "Vec::new")]
    unanswered: Vec<T>,
}

impl<T> Default for Value<T> {
    fn default() -> Self {
        Self {
            seen: None,
            pending: None,
            unanswered: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq> Value<T> {
    fn wanted(&self) -> Option<&T> {
        self.pending.as_ref().or(self.seen.as_ref())
    }

    fn never(&self) -> bool {
        self.wanted().is_none()
    }

    fn received(&mut self, value: &T) -> bool {
        if self.pending.as_ref() == Some(value) {
            self.pending = None;
            self.unanswered.clear();
            self.seen = Some(value.clone());
            return false;
        }
        if let Some(landed) = self.unanswered.iter().position(|sent| sent == value) {
            self.unanswered.drain(..=landed);
            self.seen = Some(value.clone());
            return false;
        }
        if self.seen.as_ref() == Some(value) {
            return false;
        }
        self.seen = Some(value.clone());
        self.pending = None;
        self.unanswered.clear();
        true
    }

    fn lost(&mut self) {
        if self.pending.is_none() {
            self.pending.clone_from(&self.seen);
        }
    }

    fn change(&mut self, value: T) {
        self.pending = Some(value);
    }

    fn write(&self) -> Option<Write<T>> {
        self.pending.clone().map(|value| Write {
            value,
            over: self.seen.clone(),
            unanswered: self.unanswered.clone(),
        })
    }

    fn sending(&mut self, value: &T) {
        self.unanswered.retain(|sent| sent != value);
        self.unanswered.push(value.clone());
        let extra = self.unanswered.len().saturating_sub(UNANSWERED_KEPT);
        self.unanswered.drain(..extra);
    }

    fn unheard_since(&self, write: &Option<Write<T>>) -> bool {
        write.as_ref().is_none_or(|write| self.seen == write.over)
    }

    fn answered(&mut self, value: &T, sent: &str, held: &str) {
        if !held.is_empty() {
            self.unanswered.clear();
        }
        if held == sent {
            if self.pending.as_ref() == Some(value) {
                self.pending = None;
            }
            self.seen = Some(value.clone());
        } else if !held.is_empty() {
            self.pending = None;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reached {
    host: String,
    port: u16,
    user: String,
}

impl Reached {
    pub fn of(machine: &Machine) -> Self {
        Self {
            host: machine.host.clone(),
            port: machine.port,
            user: machine.user.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Record {
    reached: Option<Reached>,
    name: Value<String>,
    rank: Value<u64>,
    incoming: Option<String>,
    was: Option<String>,
    account: String,
    read: bool,
    unsupported: bool,
}

impl Record {
    fn holds_values(&self) -> bool {
        !self.name.never() || !self.rank.never()
    }

    fn stand_aside(&mut self) {
        self.name = Value::default();
        self.rank = Value::default();
        self.incoming = None;
        self.was = None;
    }
}

fn publishes_its_label(machine: &Machine) -> bool {
    let unset = machine.local && UNSET_LOCAL_LABELS.contains(&machine.label.as_str());
    !unset && shareable_name(&machine.label)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Board {
    model: bool,
    met: bool,
    machines: BTreeMap<String, Record>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Taken {
    pub labels: Vec<(String, String)>,
    pub order: Option<Vec<String>>,
}

impl Board {
    pub fn keep_to(&mut self, column: &[Machine]) {
        self.machines.retain(|id, record| {
            column.iter().any(|machine| {
                machine.id == *id
                    && record
                        .reached
                        .as_ref()
                        .is_none_or(|reached| *reached == Reached::of(machine))
            })
        });
        for machine in column {
            if let Some(record) = self.machines.get_mut(&machine.id) {
                record.reached = Some(Reached::of(machine));
            }
        }
    }

    fn of(&self, id: &str) -> Option<&Record> {
        self.machines.get(id)
    }

    fn record(&mut self, id: &str) -> &mut Record {
        self.machines.entry(id.to_string()).or_default()
    }

    fn is_unsupported(&self, id: &str) -> bool {
        self.of(id).is_some_and(|record| record.unsupported)
    }

    fn holds_values(&self, id: &str) -> bool {
        self.of(id).is_some_and(Record::holds_values)
    }

    fn account(&self, id: &str) -> &str {
        self.of(id).map_or("", |record| record.account.as_str())
    }

    fn twins(&self, one: &Machine, other: &Machine) -> bool {
        if one.local || other.local {
            let account = self.account(&one.id);
            return !account.is_empty()
                && !account.starts_with(UNNAMED_MACHINE)
                && account == self.account(&other.id);
        }
        !one.host_key.is_empty() && one.host_key == other.host_key && one.user == other.user
    }

    fn follows(&self, column: &[Machine], id: &str) -> bool {
        let Some(position) = column.iter().position(|machine| machine.id == id) else {
            return false;
        };
        if self.is_unsupported(id) {
            return false;
        }
        let own = (!self.holds_values(id), position);
        !column.iter().enumerate().any(|(place, other)| {
            other.id != id
                && !self.is_unsupported(&other.id)
                && self.twins(&column[position], other)
                && (!self.holds_values(&other.id), place) < own
        })
    }

    fn followers<'a>(&self, column: &'a [Machine]) -> Vec<&'a Machine> {
        column
            .iter()
            .filter(|machine| self.follows(column, &machine.id))
            .collect()
    }

    fn rank_of(&self, id: &str) -> Option<u64> {
        self.of(id).and_then(|record| record.rank.wanted().copied())
    }

    fn completed_rank(&self, column: &[Machine], id: &str) -> u64 {
        let position = column
            .iter()
            .position(|machine| machine.id == id)
            .unwrap_or(column.len());
        let followed = |machine: &Machine| {
            self.rank_of(&machine.id)
                .filter(|_| self.follows(column, &machine.id))
        };
        let before = column[..position].iter().rev().find_map(followed);
        let after = column.iter().skip(position + 1).find_map(followed);
        match (before, after) {
            (Some(low), Some(high)) if high > low + 1 => low + (high - low) / 2,
            (Some(low), Some(_)) => low,
            (Some(low), None) => (low + RANK_STEP).min(RANK_MAX),
            (None, Some(high)) => (high / 2).max(1),
            (None, None) => (position as u64 + 1) * RANK_STEP,
        }
    }

    pub fn arranged(&self, column: &[Machine]) -> Vec<String> {
        let ranked: Vec<(usize, u64, &str)> = column
            .iter()
            .enumerate()
            .filter(|(_, machine)| self.follows(column, &machine.id))
            .filter_map(|(position, machine)| {
                let rank = self.rank_of(&machine.id)?;
                Some((position, rank, machine.label.as_str()))
            })
            .collect();
        let mut sorted = ranked.clone();
        sorted.sort_by_key(|(position, rank, label)| (*rank, *label, *position));
        let mut ids: Vec<String> = column.iter().map(|machine| machine.id.clone()).collect();
        for ((slot, ..), (from, ..)) in ranked.iter().zip(sorted) {
            ids[*slot].clone_from(&column[from].id);
        }
        ids
    }

    fn settled_names(&mut self, column: &[Machine]) -> Vec<(String, String)> {
        let mut names: Vec<String> = column.iter().map(|machine| machine.label.clone()).collect();
        let mut wished: Vec<usize> = Vec::new();
        for (position, machine) in column.iter().enumerate() {
            let follows = self.follows(column, &machine.id);
            let incoming = self
                .of(&machine.id)
                .and_then(|record| record.incoming.clone());
            match incoming {
                Some(name)
                    if name == machine.label || !machine.local && names_this_computer(&name) =>
                {
                    self.record(&machine.id).incoming = None
                }
                Some(name) if follows => {
                    names[position] = name;
                    wished.push(position);
                }
                _ => {}
            }
        }
        while let Some(blocked) = wished.iter().position(|position| {
            let wanted = folded(&names[*position]);
            names
                .iter()
                .enumerate()
                .any(|(other, name)| other != *position && folded(name) == wanted)
        }) {
            let position = wished.remove(blocked);
            names[position].clone_from(&column[position].label);
        }
        wished
            .into_iter()
            .map(|position| {
                let machine = &column[position];
                let name = names[position].clone();
                let record = self.record(&machine.id);
                record.incoming = None;
                let was = record.was.take().unwrap_or_else(|| machine.label.clone());
                record.was = Some(was).filter(|was| *was != name);
                (machine.id.clone(), name)
            })
            .collect()
    }

    pub fn receive(&mut self, column: &[Machine], id: &str, held: &Held) -> Taken {
        let Some(machine) = column.iter().find(|machine| machine.id == id) else {
            return Taken::default();
        };
        let record = self.record(id);
        record.account = account_of(&held.account);
        record.read = true;
        record.unsupported = false;
        if !self.follows(column, id) {
            self.record(id).stand_aside();
            return Taken::default();
        }
        let model = self.model;
        match read_name(&held.name) {
            Found::Held(name) => {
                let record = self.record(id);
                if record.name.received(&name) {
                    record.incoming = Some(name);
                    self.met = true;
                }
            }
            Found::Absent => {
                let record = self.record(id);
                record.name.lost();
                if model && record.name.never() && publishes_its_label(machine) {
                    record.name.change(machine.label.clone());
                }
            }
            Found::Refused => {}
        }
        let mut moved = false;
        match read_rank(&held.rank) {
            Found::Held(rank) => {
                moved = self.record(id).rank.received(&rank);
                self.met |= moved;
            }
            Found::Absent => {
                self.record(id).rank.lost();
                if model && self.record(id).rank.never() {
                    let rank = self.completed_rank(column, id);
                    self.record(id).rank.change(rank);
                }
            }
            Found::Refused => {}
        }
        let labels = self.settled_names(column);
        let order = moved.then(|| self.arranged(column)).filter(|order| {
            let shown = column.iter().map(|machine| &machine.id);
            !shown.eq(order.iter())
        });
        Taken { labels, order }
    }

    pub fn renamed(&mut self, column: &[Machine], id: &str) {
        let Some(machine) = column.iter().find(|machine| machine.id == id) else {
            return;
        };
        let record = self.record(id);
        record.incoming = None;
        record.was = None;
        if record.unsupported {
            return;
        }
        if shareable_name(&machine.label) {
            record.name.change(machine.label.clone());
        } else {
            record.name.pending = None;
        }
    }

    fn was_read(&self, id: &str) -> bool {
        self.of(id).is_some_and(|record| record.read)
    }

    pub fn moved(&mut self, column: &[Machine]) {
        let ids: Vec<&str> = self
            .followers(column)
            .into_iter()
            .map(|machine| machine.id.as_str())
            .filter(|id| self.was_read(id))
            .collect();
        let ranks: Vec<Option<u64>> = ids.iter().map(|id| self.rank_of(id)).collect();
        for ((id, before), after) in ids.iter().zip(&ranks).zip(respaced(&ranks)) {
            if *before != Some(after) {
                self.record(id).rank.change(after);
            }
        }
    }

    pub fn share(&mut self, column: &[Machine]) {
        self.model = true;
        let followers = self.followers(column);
        for (place, machine) in (1u64..).zip(followers) {
            if !self.was_read(&machine.id) {
                continue;
            }
            let record = self.record(&machine.id);
            record.incoming = None;
            if publishes_its_label(machine) {
                record.name.change(machine.label.clone());
            }
            record.rank.change(place * RANK_STEP);
        }
    }

    pub fn due(&self, column: &[Machine], id: &str) -> Option<Due> {
        let record = self.of(id).filter(|_| self.follows(column, id))?;
        let due = Due {
            name: record
                .name
                .write()
                .filter(|write| shareable_name(&write.value)),
            rank: record.rank.write(),
        };
        (due.name.is_some() || due.rank.is_some()).then_some(due)
    }

    pub fn sending(&mut self, column: &[Machine], id: &str) -> Option<Due> {
        let due = self.due(column, id)?;
        let record = self.record(id);
        if let Some(write) = &due.name {
            record.name.sending(&write.value);
        }
        if let Some(write) = &due.rank {
            record.rank.sending(&write.value);
        }
        Some(due)
    }

    pub fn answered(&mut self, column: &[Machine], id: &str, due: &Due, held: &Held) -> Taken {
        let Some(record) = self.machines.get_mut(id) else {
            return Taken::default();
        };
        if !record.name.unheard_since(&due.name) || !record.rank.unheard_since(&due.rank) {
            return Taken::default();
        }
        if let Some(write) = &due.name {
            record.name.answered(&write.value, &write.value, &held.name);
        }
        if let Some(write) = &due.rank {
            record
                .rank
                .answered(&write.value, &write.value.to_string(), &held.rank);
        }
        self.receive(column, id, held)
    }

    pub fn unsupported(&mut self, id: &str) {
        *self.record(id) = Record {
            unsupported: true,
            ..Record::default()
        };
    }

    pub fn forget(&mut self, id: &str) {
        self.machines.remove(id);
    }

    pub fn close_note(&mut self, id: &str) {
        if let Some(record) = self.machines.get_mut(id) {
            record.was = None;
        }
    }

    pub fn was(&self, id: &str) -> Option<String> {
        self.of(id).and_then(|record| record.was.clone())
    }

    pub fn offered(&self) -> bool {
        !self.model
            && !self.met
            && self
                .machines
                .values()
                .any(|record| record.read && !record.unsupported)
    }

    fn has_pending(&self, id: &str) -> bool {
        self.of(id)
            .is_some_and(|record| record.name.pending.is_some() || record.rank.pending.is_some())
    }

    fn settled(&self, id: &str) -> bool {
        !self.has_pending(id) && self.of(id).is_some_and(|record| record.incoming.is_none())
    }
}

fn longest_rising(ranks: &[Option<u64>]) -> Vec<bool> {
    let mut lengths = vec![0usize; ranks.len()];
    let mut previous = vec![None; ranks.len()];
    for (index, rank) in ranks.iter().enumerate() {
        let Some(rank) = rank else {
            continue;
        };
        lengths[index] = 1;
        for (earlier, other) in ranks[..index].iter().enumerate() {
            let rises = other.is_some_and(|other| other < *rank);
            if rises && lengths[earlier] + 1 > lengths[index] {
                lengths[index] = lengths[earlier] + 1;
                previous[index] = Some(earlier);
            }
        }
    }
    let mut kept = vec![false; ranks.len()];
    let mut next = (0..ranks.len())
        .filter(|index| lengths[*index] > 0)
        .max_by_key(|index| lengths[*index]);
    while let Some(index) = next {
        kept[index] = true;
        next = previous[index];
    }
    kept
}

fn evenly(count: usize) -> Vec<u64> {
    (1u64..)
        .take(count)
        .map(|place| place * RANK_STEP)
        .collect()
}

pub fn respaced(ranks: &[Option<u64>]) -> Vec<u64> {
    let kept = longest_rising(ranks);
    let mut result = Vec::with_capacity(ranks.len());
    let mut low = 0;
    while result.len() < ranks.len() {
        let start = result.len();
        let end = (start..ranks.len())
            .find(|index| kept[*index])
            .unwrap_or(ranks.len());
        let between = (end - start) as u64;
        match ranks.get(end).copied().flatten() {
            Some(high) => {
                let gap = high - low;
                if gap <= between {
                    return evenly(ranks.len());
                }
                result.extend((1..=between).map(|place| low + gap * place / (between + 1)));
                result.push(high);
                low = high;
            }
            None => {
                if low + between * RANK_STEP > RANK_MAX {
                    return evenly(ranks.len());
                }
                result.extend((1..=between).map(|place| low + place * RANK_STEP));
            }
        }
    }
    result
}

#[derive(Default)]
struct Kept {
    board: Option<Board>,
    stamps: HashMap<String, u64>,
    heard: HashMap<String, Held>,
    failed: HashMap<String, Instant>,
    failure: Option<CoreError>,
    untold: bool,
}

impl Kept {
    fn touch(&mut self, id: &str) {
        *self.stamps.entry(id.to_string()).or_default() += 1;
        self.heard.remove(id);
    }

    fn set_aside(&mut self, outcome: Result<(), CoreError>) {
        if let Err(err) = outcome {
            self.failure = Some(err);
        }
    }

    fn may_write(&self, id: &str) -> bool {
        self.failed
            .get(id)
            .is_none_or(|failed| failed.elapsed() >= RETRY_AFTER)
    }
}

fn apply(config: &ConfigStore, taken: &Taken) -> Result<bool, CoreError> {
    for (renamed, label) in &taken.labels {
        config.rename_machine(renamed, label)?;
    }
    if let Some(order) = &taken.order {
        config.order_machines(order)?;
    }
    Ok(!taken.labels.is_empty() || taken.order.is_some())
}

pub struct SharedStore {
    path: PathBuf,
    kept: Mutex<Kept>,
}

impl SharedStore {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            kept: Mutex::new(Kept::default()),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load<'a>(&self, kept: &'a mut Kept) -> Result<&'a Board, CoreError> {
        if kept.board.is_none() {
            kept.board = Some(self.read(kept)?);
        }
        Ok(kept.board.get_or_insert_with(Board::default))
    }

    fn read(&self, kept: &mut Kept) -> Result<Board, CoreError> {
        let board = match std::fs::read(&self.path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(board) => board,
                Err(err) => {
                    let mut aside = self.path.clone().into_os_string();
                    aside.push(".bak");
                    std::fs::rename(&self.path, aside)?;
                    kept.failure = Some(CoreError::ConfigInvalid(format!(
                        "{}: {err}",
                        self.path.display()
                    )));
                    Board::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Board::default(),
            Err(err) => return Err(err.into()),
        };
        Ok(board)
    }

    fn board(&self, kept: &mut Kept, column: &[Machine]) -> Result<Board, CoreError> {
        let mut board = self.load(kept)?.clone();
        board.keep_to(column);
        Ok(board)
    }

    fn change<T>(
        &self,
        kept: &mut Kept,
        config: &ConfigStore,
        change: impl FnOnce(&mut Board, &[Machine]) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let column = config.list()?;
        let mut board = self.board(kept, &column)?;
        let outcome = change(&mut board, &column)?;
        board.keep_to(&column);
        if board != *self.load(kept)? {
            let bytes =
                serde_json::to_vec_pretty(&board).map_err(|err| CoreError::Io(err.to_string()))?;
            write_private(&self.path, &bytes)?;
            kept.board = Some(board);
        }
        Ok(outcome)
    }

    pub fn stamp(&self, id: &str) -> u64 {
        self.kept().stamps.get(id).copied().unwrap_or(0)
    }

    pub fn receive(
        &self,
        config: &ConfigStore,
        id: &str,
        stamp: u64,
        held: &Held,
    ) -> Result<bool, CoreError> {
        let mut kept = self.kept();
        if kept.stamps.get(id).copied().unwrap_or(0) != stamp {
            return Ok(false);
        }
        let settled = self.load(&mut kept)?.settled(id);
        if settled && kept.heard.get(id) == Some(held) {
            return Ok(false);
        }
        let changed = self.change(&mut kept, config, |board, column| {
            apply(config, &board.receive(column, id, held))
        })?;
        kept.heard.insert(id.to_string(), held.clone());
        Ok(changed)
    }

    pub fn rename(
        &self,
        config: &ConfigStore,
        id: &str,
        label: &str,
    ) -> Result<Machine, CoreError> {
        let mut kept = self.kept();
        let unchanged = config.get(id)?.label == label;
        let machine = config.rename_machine(id, label)?;
        if !unchanged {
            self.note_rename(&mut kept, config, id);
        }
        Ok(machine)
    }

    fn note_rename(&self, kept: &mut Kept, config: &ConfigStore, id: &str) {
        kept.touch(id);
        kept.failed.remove(id);
        let noted = self.change(kept, config, |board, column| {
            board.renamed(column, id);
            Ok(())
        });
        kept.set_aside(noted);
    }

    pub fn renamed(&self, config: &ConfigStore, id: &str) {
        self.note_rename(&mut self.kept(), config, id);
    }

    pub fn order(&self, config: &ConfigStore, ids: &[String]) -> Result<Vec<Machine>, CoreError> {
        let mut kept = self.kept();
        let before = config.list()?;
        let column = config.order_machines(ids)?;
        if before != column {
            for machine in &column {
                kept.touch(&machine.id);
            }
            let noted = self.change(&mut kept, config, |board, _| {
                let before = board.clone();
                board.moved(&column);
                Ok(column
                    .iter()
                    .map(|machine| machine.id.clone())
                    .filter(|id| board.of(id) != before.of(id))
                    .collect::<Vec<_>>())
            });
            match noted {
                Ok(changed) => changed.iter().for_each(|id| {
                    kept.failed.remove(id);
                }),
                Err(err) => kept.failure = Some(err),
            }
        }
        Ok(column)
    }

    pub fn share(&self, config: &ConfigStore) -> Result<(), CoreError> {
        let mut kept = self.kept();
        let column = config.list()?;
        for machine in &column {
            kept.touch(&machine.id);
            kept.failed.remove(&machine.id);
        }
        self.change(&mut kept, config, |board, column| {
            board.share(column);
            Ok(())
        })
    }

    pub fn forget(&self, config: &ConfigStore, id: &str) {
        let mut kept = self.kept();
        kept.touch(id);
        kept.failed.remove(id);
        kept.heard.clear();
        let forgotten = self.change(&mut kept, config, |board, _| {
            board.forget(id);
            Ok(())
        });
        kept.set_aside(forgotten);
    }

    pub fn unsupported(&self, config: &ConfigStore, id: &str) -> Result<(), CoreError> {
        self.change(&mut self.kept(), config, |board, _| {
            board.unsupported(id);
            Ok(())
        })
    }

    pub fn close_note(&self, config: &ConfigStore, id: &str) -> Result<(), CoreError> {
        self.change(&mut self.kept(), config, |board, _| {
            board.close_note(id);
            Ok(())
        })
    }

    pub fn due(&self, config: &ConfigStore, id: &str) -> Result<Option<Due>, CoreError> {
        let column = config.list()?;
        Ok(self.board(&mut self.kept(), &column)?.due(&column, id))
    }

    pub fn sending(&self, config: &ConfigStore, id: &str) -> Result<Option<Due>, CoreError> {
        self.change(&mut self.kept(), config, |board, column| {
            Ok(board.sending(column, id))
        })
    }

    pub fn waits(&self, config: &ConfigStore, id: &str) -> Result<bool, CoreError> {
        let mut kept = self.kept();
        if !kept.may_write(id) || !self.load(&mut kept)?.has_pending(id) {
            return Ok(false);
        }
        let column = config.list()?;
        Ok(self.board(&mut kept, &column)?.due(&column, id).is_some())
    }

    pub fn all_waiting(&self, config: &ConfigStore) -> Result<Vec<String>, CoreError> {
        let mut waiting = Vec::new();
        for machine in config.list()? {
            if self.waits(config, &machine.id)? {
                waiting.push(machine.id);
            }
        }
        Ok(waiting)
    }

    pub fn answered(
        &self,
        config: &ConfigStore,
        id: &str,
        sent_to: &Reached,
        due: &Due,
        held: &Held,
    ) -> Result<(), CoreError> {
        if Reached::of(&config.get(id)?) != *sent_to {
            return Ok(());
        }
        let mut kept = self.kept();
        kept.touch(id);
        kept.failed.remove(id);
        let changed = self.change(&mut kept, config, |board, column| {
            apply(config, &board.answered(column, id, due, held))
        })?;
        kept.untold |= changed;
        Ok(())
    }

    pub fn report(&self, err: CoreError) {
        self.kept().failure = Some(err);
    }

    pub fn write_failed(&self, id: &str) {
        self.kept().failed.insert(id.to_string(), Instant::now());
    }

    pub fn reachable_again(&self, id: &str) {
        self.kept().failed.remove(id);
    }

    pub fn fill(
        &self,
        config: &ConfigStore,
        id: &str,
        sharing: &mut Sharing,
    ) -> Result<(), CoreError> {
        let mut kept = self.kept();
        let board = self.board(&mut kept, &config.list()?)?;
        sharing.renamed_from = board.was(id);
        sharing.share_offered = board.offered();
        sharing.machines_changed |= std::mem::take(&mut kept.untold);
        if let Some(failure) = kept.failure.take() {
            sharing.sharing_failure = Some(failure);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(id: &str, label: &str) -> Machine {
        Machine {
            id: id.to_string(),
            label: label.to_string(),
            host: format!("{id}.example.test"),
            port: 22,
            user: "dev".to_string(),
            host_key: format!("ssh-ed25519 {id}"),
            host_key_fingerprint: String::new(),
            key: String::new(),
            local: false,
        }
    }

    fn here(id: &str, label: &str) -> Machine {
        Machine {
            id: id.to_string(),
            ..Machine::on_this_computer(label.to_string())
        }
    }

    fn held(name: &str, rank: &str) -> Held {
        Held {
            account: String::new(),
            name: name.to_string(),
            rank: rank.to_string(),
        }
    }

    fn apply(column: &mut [Machine], taken: &Taken) {
        for (id, label) in &taken.labels {
            let machine = column.iter_mut().find(|machine| machine.id == *id).unwrap();
            machine.label.clone_from(label);
        }
        if let Some(order) = &taken.order {
            column.sort_by_key(|machine| order.iter().position(|id| *id == machine.id));
        }
    }

    fn hears(board: &mut Board, column: &mut [Machine], id: &str, name: &str, rank: &str) {
        let taken = board.receive(column, id, &held(name, rank));
        apply(column, &taken);
    }

    fn labels(column: &[Machine]) -> Vec<&str> {
        column
            .iter()
            .map(|machine| machine.label.as_str())
            .collect()
    }

    fn ids(column: &[Machine]) -> Vec<&str> {
        column.iter().map(|machine| machine.id.as_str()).collect()
    }

    type Sent = (Option<String>, Option<u64>);

    fn sends(name: &str, rank: u64) -> Sent {
        (Some(name.to_string()), Some(rank))
    }

    fn due_of(board: &Board, column: &[Machine], id: &str) -> Option<Sent> {
        board.due(column, id).map(|due| {
            (
                due.name.map(|write| write.value),
                due.rank.map(|write| write.value),
            )
        })
    }

    fn name_due(board: &Board, column: &[Machine], id: &str) -> Option<String> {
        due_of(board, column, id).and_then(|(name, _)| name)
    }

    fn rank_due(board: &Board, column: &[Machine], id: &str) -> Option<u64> {
        due_of(board, column, id).and_then(|(_, rank)| rank)
    }

    fn answer_to(board: &Board, id: &str, due: &Due) -> Held {
        let record = board.of(id).unwrap();
        let name = due
            .name
            .as_ref()
            .map(|write| write.value.clone())
            .or_else(|| record.name.seen.clone());
        let rank = due
            .rank
            .as_ref()
            .map(|write| write.value)
            .or(record.rank.seen);
        held(
            &name.unwrap_or_default(),
            &rank.map(|rank| rank.to_string()).unwrap_or_default(),
        )
    }

    fn write_all(board: &mut Board, column: &mut [Machine], id: &str) -> Option<Sent> {
        let sent = due_of(board, column, id)?;
        let due = board.due(column, id)?;
        let answer = answer_to(board, id, &due);
        let taken = board.answered(column, id, &due, &answer);
        apply(column, &taken);
        Some(sent)
    }

    fn answers(board: &mut Board, column: &mut [Machine], id: &str, due: &Due, held: &Held) {
        let taken = board.answered(column, id, due, held);
        apply(column, &taken);
    }

    fn reads_nothing(board: &mut Board, column: &mut [Machine]) {
        let ids: Vec<String> = column.iter().map(|machine| machine.id.clone()).collect();
        for id in ids {
            hears(board, column, &id, "", "");
        }
    }

    #[test]
    fn a_name_from_a_machine_is_checked_before_it_is_shown() {
        for good in [
            "Dev",
            "Serveur de dev",
            "l'été ❤\u{fe0f}",
            "$(id); `id` | x",
        ] {
            assert_eq!(read_name(good), Found::Held(good.to_string()), "{good}");
        }
        let long = "a".repeat(65);
        for refused in [
            " Dev",
            "Dev ",
            "  ",
            "a\tb",
            "a\nb",
            "a\u{1b}[31mb",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{200b}b",
            "a\u{200f}b",
            "a\u{ad}b",
            "a\u{a0}b",
            "a\u{2028}b",
            "a\u{3164}b",
            "a\u{e0041}b",
            "\u{feff}Dev",
            "a\u{fffd}b",
            long.as_str(),
        ] {
            assert_eq!(read_name(refused), Found::Refused, "{refused:?}");
        }
        assert_eq!(read_name(""), Found::Absent);
        assert_eq!(read_rank(""), Found::Absent);
        assert_eq!(read_rank("1048576"), Found::Held(1_048_576));
        for refused in ["0", "-1", "+1", "1.5", "a", " 1", "99999999999999999999"] {
            assert_eq!(read_rank(refused), Found::Refused, "{refused}");
        }
    }

    #[test]
    fn a_value_the_machine_changed_is_adopted_with_what_it_was() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        hears(&mut board, &mut column, "a", "", "");
        assert_eq!(labels(&column), ["Dev"]);
        assert_eq!(board.due(&column, "a"), None);
        assert!(board.offered());
        hears(&mut board, &mut column, "a", "Build", "");
        assert_eq!(labels(&column), ["Build"]);
        assert_eq!(board.was("a").as_deref(), Some("Dev"));
        assert!(!board.offered());
        hears(&mut board, &mut column, "a", "Forge", "");
        assert_eq!(board.was("a").as_deref(), Some("Dev"));
        board.close_note("a");
        hears(&mut board, &mut column, "a", "Forge", "");
        assert_eq!(board.was("a"), None);
        assert_eq!(board.due(&column, "a"), None);
    }

    #[test]
    fn a_refused_value_leaves_the_local_name_and_is_not_written_over() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        reads_nothing(&mut board, &mut column);
        board.share(&column);
        write_all(&mut board, &mut column, "a").unwrap();
        hears(&mut board, &mut column, "a", "bad\u{202e}name", "nonsense");
        assert_eq!(labels(&column), ["Dev"]);
        assert_eq!(board.due(&column, "a"), None);
        assert_eq!(board.was("a"), None);
    }

    #[test]
    fn a_change_made_here_waits_for_the_machine_and_is_dropped_when_another_wrote_first() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        hears(&mut board, &mut column, "a", "Dev", "5");
        column[0].label = "Mine".to_string();
        board.renamed(&column, "a");
        hears(&mut board, &mut column, "a", "Dev", "5");
        assert_eq!(name_due(&board, &column, "a").as_deref(), Some("Mine"));
        hears(&mut board, &mut column, "a", "Theirs", "5");
        assert_eq!(labels(&column), ["Theirs"]);
        assert_eq!(board.due(&column, "a"), None);
        assert_eq!(board.was("a").as_deref(), Some("Mine"));
    }

    #[test]
    fn a_change_that_reached_the_machine_is_not_news_when_it_is_read_back() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        column[0].label = "Mine".to_string();
        board.renamed(&column, "a");
        hears(&mut board, &mut column, "a", "Mine", "");
        assert_eq!(board.due(&column, "a"), None);
        assert_eq!(board.was("a"), None);
    }

    #[test]
    fn a_rename_back_to_what_was_seen_is_still_sent() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        hears(&mut board, &mut column, "a", "Dev", "");
        column[0].label = "Other".to_string();
        board.renamed(&column, "a");
        let sent = board.due(&column, "a").unwrap();
        column[0].label = "Dev".to_string();
        board.renamed(&column, "a");
        let answer = answer_to(&board, "a", &sent);
        answers(&mut board, &mut column, "a", &sent, &answer);
        assert_eq!(labels(&column), ["Dev"]);
        assert_eq!(
            board.due(&column, "a").unwrap().name,
            Some(Write {
                value: "Dev".to_string(),
                over: Some("Other".to_string()),
                unanswered: Vec::new()
            })
        );
    }

    #[test]
    fn a_value_gone_from_a_machine_is_written_again_and_one_never_seen_is_not() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev")];
        hears(&mut board, &mut column, "a", "Dev", "7");
        hears(&mut board, &mut column, "a", "", "");
        assert_eq!(due_of(&board, &column, "a"), Some(sends("Dev", 7)));
        let mut silent = Board::default();
        hears(&mut silent, &mut column, "a", "", "");
        assert_eq!(silent.due(&column, "a"), None);
    }

    #[test]
    fn the_device_that_shares_is_the_model_and_completes_machines_that_were_off() {
        let mut board = Board::default();
        let mut column = vec![
            remote("a", "Dev"),
            here("h", "This computer"),
            remote("b", "Staging"),
        ];
        reads_nothing(&mut board, &mut column[..2]);
        board.share(&column);
        assert!(!board.offered());
        assert_eq!(board.due(&column, "b"), None);
        assert_eq!(
            write_all(&mut board, &mut column, "a"),
            Some(sends("Dev", RANK_STEP))
        );
        assert_eq!(
            write_all(&mut board, &mut column, "h"),
            Some((None, Some(2 * RANK_STEP)))
        );
        hears(&mut board, &mut column, "b", "", "");
        assert_eq!(
            write_all(&mut board, &mut column, "b"),
            Some(sends("Staging", 3 * RANK_STEP))
        );
        column.insert(1, remote("c", "New"));
        hears(&mut board, &mut column, "c", "", "");
        assert_eq!(
            write_all(&mut board, &mut column, "c"),
            Some(sends("New", RANK_STEP + RANK_STEP / 2))
        );
    }

    #[test]
    fn a_machine_that_was_off_and_already_shared_keeps_what_it_holds() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Dev"), remote("b", "Staging")];
        reads_nothing(&mut board, &mut column[..1]);
        board.share(&column);
        hears(&mut board, &mut column, "b", "Theirs", "9");
        assert_eq!(labels(&column), ["Theirs", "Dev"]);
        assert_eq!(board.due(&column, "b"), None);
    }

    #[test]
    fn this_computer_is_never_named_by_the_share_but_an_explicit_rename_is() {
        for unset in UNSET_LOCAL_LABELS {
            let mut board = Board::default();
            let mut column = vec![here("h", unset)];
            reads_nothing(&mut board, &mut column);
            board.share(&column);
            assert_eq!(due_of(&board, &column, "h"), Some((None, Some(RANK_STEP))));
            hears(&mut board, &mut column, "h", "", "");
            assert_eq!(name_due(&board, &column, "h"), None);
            column[0].label = "Desk".to_string();
            board.renamed(&column, "h");
            assert_eq!(name_due(&board, &column, "h").as_deref(), Some("Desk"));
        }
    }

    #[test]
    fn two_names_swapped_on_another_device_are_swapped_here() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "One"), remote("b", "Two")];
        hears(&mut board, &mut column, "a", "One", "");
        hears(&mut board, &mut column, "b", "Two", "");
        hears(&mut board, &mut column, "a", "Two", "");
        assert_eq!(labels(&column), ["One", "Two"]);
        hears(&mut board, &mut column, "b", "One", "");
        assert_eq!(labels(&column), ["Two", "One"]);
        assert_eq!(board.was("a").as_deref(), Some("One"));
        assert_eq!(board.was("b").as_deref(), Some("Two"));
    }

    #[test]
    fn a_name_another_machine_already_has_is_not_adopted() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "One"), remote("b", "Two")];
        hears(&mut board, &mut column, "a", "Two", "");
        assert_eq!(labels(&column), ["One", "Two"]);
        assert_eq!(board.was("a"), None);
        assert_eq!(board.due(&column, "a"), None);
        column[1].label = "Three".to_string();
        board.renamed(&column, "b");
        hears(&mut board, &mut column, "a", "Two", "");
        assert_eq!(labels(&column), ["Two", "Three"]);
    }

    #[test]
    fn two_machines_that_ask_for_one_name_do_not_both_take_it() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "One"), remote("b", "Two"), remote("c", "Three")];
        hears(&mut board, &mut column, "a", "Three", "");
        hears(&mut board, &mut column, "b", "Three", "");
        assert_eq!(labels(&column), ["One", "Two", "Three"]);
        hears(&mut board, &mut column, "c", "Four", "");
        let shown = labels(&column);
        assert_eq!(shown[2], "Four");
        assert_eq!(shown.iter().filter(|name| **name == "Three").count(), 1);
    }

    #[test]
    fn a_received_order_moves_only_the_ranked_machines_among_their_own_places() {
        let mut board = Board::default();
        let mut column = vec![
            remote("a", "A"),
            remote("w", "Windows"),
            remote("b", "B"),
            remote("c", "C"),
        ];
        board.unsupported("w");
        hears(&mut board, &mut column, "a", "", "3000");
        hears(&mut board, &mut column, "b", "", "2000");
        assert_eq!(ids(&column), ["b", "w", "a", "c"]);
        hears(&mut board, &mut column, "c", "", "1000");
        assert_eq!(ids(&column), ["c", "w", "b", "a"]);
        assert_eq!(board.due(&column, "w"), None);
    }

    #[test]
    fn equal_ranks_are_ordered_by_name_then_by_their_place() {
        let mut board = Board::default();
        let mut column = vec![remote("z", "Zulu"), remote("a", "Alpha")];
        hears(&mut board, &mut column, "z", "", "5");
        hears(&mut board, &mut column, "a", "", "5");
        assert_eq!(ids(&column), ["a", "z"]);
        let mut same = vec![remote("z", "Same"), remote("a", "Same")];
        let mut board = Board::default();
        hears(&mut board, &mut same, "z", "", "6");
        hears(&mut board, &mut same, "a", "", "6");
        assert_eq!(ids(&same), ["z", "a"]);
    }

    #[test]
    fn a_drag_rewrites_the_one_machine_that_moved() {
        let step = RANK_STEP;
        assert_eq!(
            respaced(&[Some(3 * step), Some(step), Some(2 * step)]),
            [step / 2, step, 2 * step]
        );
        assert_eq!(
            respaced(&[Some(2 * step), Some(3 * step), Some(step)]),
            [2 * step, 3 * step, 4 * step]
        );
        assert_eq!(respaced(&[None, None]), [step, 2 * step]);
        assert_eq!(
            respaced(&[Some(step), None, Some(2 * step)]),
            [step, step + step / 2, 2 * step]
        );
        assert_eq!(respaced(&[]), [0u64; 0]);
    }

    #[test]
    fn ranks_with_no_room_left_are_all_renumbered() {
        let step = RANK_STEP;
        assert_eq!(
            respaced(&[Some(5), None, Some(6)]),
            [step, 2 * step, 3 * step]
        );
        assert_eq!(respaced(&[None, Some(1)]), [step, 2 * step]);
        assert_eq!(respaced(&[Some(RANK_MAX), None]), [step, 2 * step]);
        let mut ranks: Vec<Option<u64>> = vec![Some(step), Some(2 * step)];
        for _ in 0..64 {
            let moved = respaced(&[ranks[0], None, ranks[1]]);
            assert!(moved[0] < moved[1] && moved[1] < moved[2], "{moved:?}");
            ranks = vec![Some(moved[0]), Some(moved[1])];
        }
    }

    #[test]
    fn a_drag_publishes_ranks_without_the_share_button() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "A"), remote("b", "B")];
        reads_nothing(&mut board, &mut column);
        column.reverse();
        board.moved(&column);
        assert_eq!(rank_due(&board, &column, "b"), Some(RANK_STEP));
        assert_eq!(rank_due(&board, &column, "a"), Some(2 * RANK_STEP));
        assert_eq!(name_due(&board, &column, "a"), None);
    }

    #[test]
    fn two_entries_with_one_host_key_and_user_share_through_the_first_only() {
        let mut board = Board::default();
        let mut second = remote("b", "Second");
        second.host_key = "ssh-ed25519 a".to_string();
        let mut column = vec![remote("a", "First"), second];
        reads_nothing(&mut board, &mut column);
        board.share(&column);
        assert!(board.due(&column, "a").is_some());
        assert_eq!(board.due(&column, "b"), None);
        hears(&mut board, &mut column, "b", "Shared", "3");
        assert_eq!(labels(&column), ["First", "Second"]);
        hears(&mut board, &mut column, "a", "Shared", "3");
        assert_eq!(labels(&column), ["Shared", "Second"]);
        column.reverse();
        board.moved(&column);
        assert_eq!(board.due(&column, "b"), None);
        hears(&mut board, &mut column, "b", "Shared", "3");
        assert_eq!(labels(&column), ["Second", "Shared"]);
        column.retain(|machine| machine.id != "a");
        board.forget("a");
        hears(&mut board, &mut column, "b", "Shared", "3");
        assert_eq!(labels(&column), ["Shared"]);
    }

    #[test]
    fn this_computer_and_an_entry_to_its_own_account_share_once() {
        let account = "0123456789abcdef0123456789abcdef|/home/dev";
        let said = |name: &str, rank: &str| Held {
            account: account.to_string(),
            ..held(name, rank)
        };
        let mut board = Board::default();
        let mut column = vec![here("h", "Desk"), remote("a", "Loop")];
        let taken = board.receive(&column, "h", &said("Desk", "1048576"));
        apply(&mut column, &taken);
        let taken = board.receive(&column, "a", &said("Desk", "1048576"));
        apply(&mut column, &taken);
        assert_eq!(labels(&column), ["Desk", "Loop"]);
        column.reverse();
        board.moved(&column);
        assert_eq!(board.due(&column, "a"), None);
        let mut unnamed = Board::default();
        let mac = Held {
            account: "default|/Users/dev".to_string(),
            ..held("Mac", "")
        };
        let mut column = vec![here("h", "Desk"), remote("a", "Other")];
        let taken = unnamed.receive(
            &column,
            "h",
            &Held {
                name: String::new(),
                ..mac.clone()
            },
        );
        apply(&mut column, &taken);
        let taken = unnamed.receive(&column, "a", &mac);
        apply(&mut column, &taken);
        assert_eq!(labels(&column), ["Desk", "Mac"]);
    }

    #[test]
    fn a_windows_machine_keeps_its_name_and_place() {
        let mut board = Board::default();
        let column = vec![remote("w", "Windows")];
        board.share(&column);
        board.unsupported("w");
        assert_eq!(board.due(&column, "w"), None);
        assert!(!Board {
            model: false,
            ..board.clone()
        }
        .offered());
    }

    #[test]
    fn what_is_kept_is_read_back_and_a_broken_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::new(dir.path().join("config.json"));
        config
            .add(Machine::on_this_computer("Desk".to_string()))
            .unwrap();
        let id = config.list().unwrap()[0].id.clone();
        let path = dir.path().join("shared.json");
        let store = SharedStore::at(path.clone());
        store.receive(&config, &id, 0, &held("", "")).unwrap();
        store.share(&config).unwrap();
        let again = SharedStore::at(path.clone());
        assert_eq!(
            again.all_waiting(&config).unwrap(),
            std::slice::from_ref(&id)
        );
        std::fs::write(&path, "not json").unwrap();
        let broken = SharedStore::at(path.clone());
        assert!(broken.all_waiting(&config).unwrap().is_empty());
        assert!(dir.path().join("shared.json.bak").exists());
        let mut sharing = Sharing::default();
        broken.fill(&config, &id, &mut sharing).unwrap();
        assert!(matches!(
            sharing.sharing_failure,
            Some(CoreError::ConfigInvalid(_))
        ));
    }

    #[test]
    fn an_answer_older_than_a_change_made_here_is_not_listened_to() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::new(dir.path().join("config.json"));
        config
            .add(Machine::on_this_computer("Desk".to_string()))
            .unwrap();
        let id = config.list().unwrap()[0].id.clone();
        let store = SharedStore::at(dir.path().join("shared.json"));
        store.receive(&config, &id, 0, &held("Desk", "")).unwrap();
        let stamp = store.stamp(&id);
        store.rename(&config, &id, "Mine").unwrap();
        let due = store.sending(&config, &id).unwrap().unwrap();
        let sent_to = Reached::of(&config.get(&id).unwrap());
        store
            .answered(&config, &id, &sent_to, &due, &held("Mine", ""))
            .unwrap();
        let heard = store
            .receive(&config, &id, stamp, &held("Desk", ""))
            .unwrap();
        assert!(!heard);
        assert_eq!(config.get(&id).unwrap().label, "Mine");
    }

    #[test]
    fn a_save_that_changes_nothing_publishes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::new(dir.path().join("config.json"));
        config
            .add(Machine::on_this_computer("Desk".to_string()))
            .unwrap();
        let id = config.list().unwrap()[0].id.clone();
        let store = SharedStore::at(dir.path().join("shared.json"));
        store.rename(&config, &id, "Desk").unwrap();
        store.order(&config, std::slice::from_ref(&id)).unwrap();
        assert!(store.all_waiting(&config).unwrap().is_empty());
    }

    fn renamed_here(board: &mut Board, column: &mut [Machine], label: &str) -> Due {
        column[0].label = label.to_string();
        board.renamed(column, "a");
        board.due(column, "a").unwrap()
    }

    #[test]
    fn a_write_the_machine_refused_takes_its_value_and_drops_ours() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old")];
        hears(&mut board, &mut column, "a", "Old", "5");
        let due = renamed_here(&mut board, &mut column, "Ours");
        assert_eq!(due.name.as_ref().unwrap().over.as_deref(), Some("Old"));
        answers(&mut board, &mut column, "a", &due, &held("Theirs", "5"));
        assert_eq!(labels(&column), ["Theirs"]);
        assert_eq!(board.was("a").as_deref(), Some("Ours"));
        assert_eq!(board.due(&column, "a"), None);
        hears(&mut board, &mut column, "a", "Theirs", "5");
        assert_eq!(labels(&column), ["Theirs"]);
        assert_eq!(board.due(&column, "a"), None);
    }

    #[test]
    fn a_name_typed_while_a_refused_write_was_in_flight_is_dropped_too() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old")];
        hears(&mut board, &mut column, "a", "Old", "");
        let due = renamed_here(&mut board, &mut column, "Ours");
        renamed_here(&mut board, &mut column, "Ours again");
        answers(&mut board, &mut column, "a", &due, &held("Theirs", ""));
        assert_eq!(labels(&column), ["Theirs"]);
        assert_eq!(board.due(&column, "a"), None);
    }

    #[test]
    fn a_value_adopted_while_a_write_was_in_flight_is_not_lost() {
        for answer in ["Ours", "Theirs"] {
            let mut board = Board::default();
            let mut column = vec![remote("a", "Old")];
            hears(&mut board, &mut column, "a", "Old", "");
            let due = renamed_here(&mut board, &mut column, "Ours");
            hears(&mut board, &mut column, "a", "Theirs", "");
            answers(&mut board, &mut column, "a", &due, &held(answer, ""));
            assert_eq!(labels(&column), ["Theirs"]);
            assert_eq!(board.due(&column, "a"), None);
            hears(&mut board, &mut column, "a", answer, "");
            assert_eq!(labels(&column), [answer]);
        }
    }

    #[test]
    fn a_write_refused_by_a_value_that_cannot_be_read_is_given_up() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old")];
        hears(&mut board, &mut column, "a", "Old", "");
        let due = renamed_here(&mut board, &mut column, "Ours");
        answers(&mut board, &mut column, "a", &due, &held("bad\u{202e}", ""));
        assert_eq!(labels(&column), ["Ours"]);
        assert_eq!(board.due(&column, "a"), None);
    }

    fn lost_answer(board: &mut Board, column: &mut [Machine], label: &str) -> Due {
        column[0].label = label.to_string();
        board.renamed(column, "a");
        board.sending(column, "a").unwrap()
    }

    #[test]
    fn a_write_that_landed_without_an_answer_is_not_taken_for_another_devices() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old"), remote("b", "B"), remote("c", "C")];
        hears(&mut board, &mut column, "a", "Old", "5");
        hears(&mut board, &mut column, "b", "", "7");
        hears(&mut board, &mut column, "c", "", "9");
        lost_answer(&mut board, &mut column, "First");
        column.rotate_left(1);
        board.moved(&column);
        board.sending(&column, "a").unwrap();
        let landed = board.of("a").unwrap().rank.unanswered[0];
        column.swap(1, 2);
        column[1].label = "Second".to_string();
        board.renamed(&column, "a");
        board.moved(&column);
        let wanted = rank_due(&board, &column, "a");
        assert!(wanted.is_some_and(|rank| rank != landed));
        hears(&mut board, &mut column, "a", "First", &landed.to_string());
        assert_eq!(labels(&column), ["B", "Second", "C"]);
        assert_eq!(board.was("a"), None);
        assert_eq!(name_due(&board, &column, "a").as_deref(), Some("Second"));
        assert_eq!(rank_due(&board, &column, "a"), wanted);
        let due = board.due(&column, "a").unwrap();
        assert_eq!(due.name.unwrap().over.as_deref(), Some("First"));
        assert_eq!(due.rank.unwrap().over, Some(landed));
    }

    #[test]
    fn every_value_sent_without_an_answer_may_be_written_over() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old")];
        hears(&mut board, &mut column, "a", "Old", "");
        for label in ["First", "Second"] {
            lost_answer(&mut board, &mut column, label);
        }
        let due = lost_answer(&mut board, &mut column, "Third").name.unwrap();
        assert_eq!(due.over.as_deref(), Some("Old"));
        assert_eq!(due.unanswered, ["First", "Second"]);
        for number in 0..20 {
            lost_answer(&mut board, &mut column, &format!("Name {number}"));
        }
        let sent = &board.of("a").unwrap().name.unanswered;
        assert_eq!(sent.len(), UNANSWERED_KEPT);
        assert_eq!(sent.last().map(String::as_str), Some("Name 19"));
        hears(&mut board, &mut column, "a", "Theirs", "");
        assert_eq!(labels(&column), ["Theirs"]);
        assert!(board.of("a").unwrap().name.unanswered.is_empty());
    }

    #[test]
    fn a_name_kept_here_after_a_lost_answer_is_not_replaced_by_what_was_sent() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "Old")];
        hears(&mut board, &mut column, "a", "Old", "");
        lost_answer(&mut board, &mut column, "First");
        column[0].label = "Team \u{1f469}\u{200d}\u{1f4bb}".to_string();
        board.renamed(&column, "a");
        hears(&mut board, &mut column, "a", "First", "");
        assert_eq!(column[0].label, "Team \u{1f469}\u{200d}\u{1f4bb}");
        assert_eq!(board.was("a"), None);
        assert_eq!(board.due(&column, "a"), None);
    }

    #[test]
    fn a_machine_never_read_is_given_no_place_by_a_drag_or_by_the_share() {
        let mut board = Board::default();
        let mut column = vec![remote("a", "A"), remote("b", "B"), remote("c", "C")];
        hears(&mut board, &mut column, "a", "", "");
        hears(&mut board, &mut column, "b", "", "");
        column.rotate_right(1);
        board.moved(&column);
        assert_eq!(board.due(&column, "c"), None);
        assert!(board.due(&column, "a").is_some());
        board.share(&column);
        assert_eq!(board.due(&column, "c"), None);
        column[0].label = "Typed".to_string();
        board.renamed(&column, "c");
        assert_eq!(
            board.due(&column, "c"),
            Some(Due {
                name: Some(Write {
                    value: "Typed".to_string(),
                    over: None,
                    unanswered: Vec::new()
                }),
                rank: None
            })
        );
    }

    #[test]
    fn a_name_too_odd_to_share_stays_here_and_forgets_nothing() {
        for odd in ["Dev\u{a0}box", "Team \u{1f469}\u{200d}\u{1f4bb}"] {
            let mut board = Board::default();
            let mut column = vec![remote("a", "Dev")];
            hears(&mut board, &mut column, "a", "Dev", "5");
            column[0].label = odd.to_string();
            board.renamed(&column, "a");
            assert_eq!(board.due(&column, "a"), None);
            hears(&mut board, &mut column, "a", "Dev", "5");
            assert_eq!(labels(&column), [odd]);
            assert_eq!(board.was("a"), None);
        }
    }

    #[test]
    fn a_name_that_looks_like_another_or_like_this_computer_is_not_adopted() {
        for taken in ["forge", "FORGE", "Forge\u{fe0f}", "F\u{fe0f}orge"] {
            let mut board = Board::default();
            let mut column = vec![remote("a", "One"), remote("b", "Forge")];
            hears(&mut board, &mut column, "a", taken, "");
            assert_eq!(labels(&column), ["One", "Forge"], "{taken:?}");
        }
        let mut board = Board::default();
        let mut column = vec![remote("a", "One"), remote("b", "Big  box")];
        hears(&mut board, &mut column, "a", "big box", "");
        assert_eq!(labels(&column), ["One", "Big  box"]);
        for reserved in [
            "This computer",
            "this  COMPUTER",
            "Cet ordinateur",
            "Cet ordinateur\u{fe0f}",
        ] {
            let mut board = Board::default();
            let mut column = vec![remote("a", "One")];
            hears(&mut board, &mut column, "a", reserved, "");
            assert_eq!(labels(&column), ["One"], "{reserved:?}");
            assert_eq!(board.was("a"), None);
        }
        let mut board = Board::default();
        let mut column = vec![here("h", "Desk")];
        hears(&mut board, &mut column, "h", "Cet ordinateur", "");
        assert_eq!(labels(&column), ["Cet ordinateur"]);
        let mut column = vec![remote("a", "forge")];
        hears(&mut board, &mut column, "a", "Forge", "");
        assert_eq!(labels(&column), ["Forge"]);
    }

    #[test]
    fn the_second_entry_of_an_account_follows_once_the_first_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::new(dir.path().join("config.json"));
        for (id, label) in [("a", "First"), ("b", "Second")] {
            let mut machine = remote(id, label);
            machine.host_key =
                "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
                    .to_string();
            config.add(machine).unwrap();
        }
        let store = SharedStore::at(dir.path().join("shared.json"));
        store.receive(&config, "a", 0, &held("First", "3")).unwrap();
        store.receive(&config, "b", 0, &held("First", "3")).unwrap();
        assert_eq!(config.get("b").unwrap().label, "Second");
        config.remove("a").unwrap();
        store.forget(&config, "a");
        let stamp = store.stamp("b");
        assert!(store
            .receive(&config, "b", stamp, &held("First", "3"))
            .unwrap());
        assert_eq!(config.get("b").unwrap().label, "First");
    }

    fn reached_machine(id: &str, label: &str) -> Machine {
        let mut machine = remote(id, label);
        machine.host_key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
                .to_string();
        machine
    }

    #[test]
    fn what_was_kept_for_another_address_or_user_is_never_used_again() {
        let changes: [fn(&mut Machine); 3] = [
            |machine| machine.host = "moved.example.test".to_string(),
            |machine| machine.port = 2222,
            |machine| machine.user = "other".to_string(),
        ];
        for change in changes {
            let dir = tempfile::tempdir().unwrap();
            let config = ConfigStore::new(dir.path().join("config.json"));
            config.add(reached_machine("a", "First")).unwrap();
            let path = dir.path().join("shared.json");
            let store = SharedStore::at(path.clone());
            store.receive(&config, "a", 0, &held("First", "3")).unwrap();
            store
                .receive(&config, "a", 0, &held("Theirs", "3"))
                .unwrap();
            store.rename(&config, "a", "Mine").unwrap();
            let sent_to = Reached::of(&config.get("a").unwrap());
            let sent = store.sending(&config, "a").unwrap().unwrap();
            let left = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir_all(path.join("held")).unwrap();

            let mut moved = config.get("a").unwrap();
            change(&mut moved);
            config.remove("a").unwrap();
            config.add(moved).unwrap();
            store.forget(&config, "a");

            assert_eq!(store.due(&config, "a").unwrap(), None);
            std::fs::remove_dir_all(&path).unwrap();
            std::fs::write(&path, &left).unwrap();
            for store in [store, SharedStore::at(path.clone())] {
                assert_eq!(store.due(&config, "a").unwrap(), None);
                assert!(store.all_waiting(&config).unwrap().is_empty());
                let mut sharing = Sharing::default();
                store.fill(&config, "a", &mut sharing).unwrap();
                assert_eq!(sharing.renamed_from, None);
                assert!(!sharing.share_offered);
            }
            let again = SharedStore::at(path.clone());
            again.rename(&config, "a", "New").unwrap();
            again
                .answered(&config, "a", &sent_to, &sent, &held("Other", "9"))
                .unwrap();
            assert_eq!(config.get("a").unwrap().label, "New");
            let due = again.due(&config, "a").unwrap().unwrap();
            assert_eq!(due.rank, None);
            let name = due.name.unwrap();
            assert_eq!((name.over, name.unanswered.len()), (None, 0));
        }
    }

    #[test]
    fn a_record_kept_without_its_address_is_taken_for_the_entry_that_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::new(dir.path().join("config.json"));
        config.add(reached_machine("a", "First")).unwrap();
        let path = dir.path().join("shared.json");
        let earlier = r#"{"model":false,"met":true,"machines":{"a":{"name":{"seen":"First","pending":"Mine"},"read":true}}}"#;
        std::fs::write(&path, earlier).unwrap();
        let store = SharedStore::at(path.clone());
        assert!(store.waits(&config, "a").unwrap());
        store.receive(&config, "a", 0, &held("First", "")).unwrap();
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.contains("a.example.test"), "{kept}");
    }
}
