use crate::status::{self, News, Report};
use std::collections::VecDeque;
use std::fmt;
use std::mem;
use vt100::capture::{BasicFormattedCaptureState, RowContents};
use vt100::{Callbacks, Screen};

pub const LINES_MAX: usize = 10_000;
pub const BYTES_MAX: usize = 4 << 20;
pub const LINE_MAX: usize = 256 * 1024;
pub const REPLAYED_MODES: [u16; 4] = [1004, 1007, 1015, 1016];
const SYNCHRONIZED_UPDATE: u16 = 2026;
const LINE_OVERHEAD: usize = mem::size_of::<Box<str>>();

#[derive(Default)]
pub struct History {
    lines: VecDeque<Box<str>>,
    bytes: usize,
}

impl History {
    pub fn push(&mut self, line: String) {
        self.bytes += line.len() + LINE_OVERHEAD;
        self.lines.push_back(line.into_boxed_str());
        while self.lines.len() > LINES_MAX || self.bytes > BYTES_MAX {
            match self.lines.pop_front() {
                Some(dropped) => self.bytes -= dropped.len() + LINE_OVERHEAD,
                None => break,
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn tail(&self, count: usize) -> impl Iterator<Item = &str> {
        let skipped = self.lines.len().saturating_sub(count);
        self.lines.iter().skip(skipped).map(|line| &**line)
    }
}

#[derive(Default)]
struct LineEnd {
    found: bool,
}

impl fmt::Write for LineEnd {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.found = text.starts_with('\n');
        Err(fmt::Error)
    }
}

#[derive(Default)]
pub struct Capture {
    history: History,
    pending: String,
    state: BasicFormattedCaptureState,
    synchronized: bool,
    replayed: [bool; REPLAYED_MODES.len()],
    news: News,
}

impl Capture {
    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn pending(&self) -> &str {
        &self.pending
    }

    pub fn synchronized(&self) -> bool {
        self.synchronized
    }

    pub fn replayed_modes(&self) -> impl Iterator<Item = u16> + '_ {
        REPLAYED_MODES
            .into_iter()
            .zip(self.replayed)
            .filter_map(|(mode, set)| set.then_some(mode))
    }

    pub fn forget_history(&mut self) {
        self.history.clear();
        self.pending.clear();
        self.state = BasicFormattedCaptureState::new();
    }

    pub fn forget_everything(&mut self) {
        let mut news = mem::take(&mut self.news);
        news.reports.push(Report::clear_everything());
        *self = Self {
            news,
            ..Self::default()
        };
    }

    pub fn take_news(&mut self) -> News {
        mem::take(&mut self.news)
    }

    fn row_ends_its_line(&self, row: &RowContents<'_>) -> bool {
        let mut end = LineEnd::default();
        let stopped = row.write_formatted_basic(&mut end, &mut self.state.clone());
        stopped.is_err() && end.found
    }

    fn finish_line(&mut self) {
        self.history.push(mem::take(&mut self.pending));
        self.state = BasicFormattedCaptureState::new();
    }

    fn set_mode(&mut self, mode: u16, set: bool) {
        if mode == SYNCHRONIZED_UPDATE {
            self.synchronized = set;
        }
        if let Some(slot) = REPLAYED_MODES.iter().position(|known| *known == mode) {
            self.replayed[slot] = set;
        }
    }
}

impl Callbacks for Capture {
    fn on_scroll(&mut self, contents: RowContents<'_>, alternate_screen: bool) {
        if alternate_screen {
            return;
        }
        let written = contents.write_formatted_basic(&mut self.pending, &mut self.state);
        if written.is_err() || self.row_ends_its_line(&contents) || self.pending.len() > LINE_MAX {
            self.finish_line();
        }
    }

    fn unhandled_csi(
        &mut self,
        _: &mut Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        action: char,
    ) {
        if first != Some(b'?') || !matches!(action, 'h' | 'l') {
            return;
        }
        for mode in params.iter().filter_map(|param| param.first()) {
            self.set_mode(*mode, action == 'h');
        }
    }

    fn unhandled_osc(&mut self, _: &mut Screen, params: &[&[u8]]) {
        if let Some(sequence) = status::read(params) {
            self.news.note(sequence);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_lines_leave_when_the_count_is_reached() {
        let mut history = History::default();
        for number in 1..=LINES_MAX + 2000 {
            history.push(format!("line {number}"));
        }
        assert_eq!(history.len(), LINES_MAX);
        assert_eq!(history.tail(LINES_MAX).next(), Some("line 2001"));
        assert_eq!(
            history.tail(2).collect::<Vec<_>>(),
            ["line 11999", "line 12000"]
        );
        assert_eq!(history.tail(0).count(), 0);
    }

    #[test]
    fn the_oldest_lines_leave_when_the_memory_is_reached() {
        let mut history = History::default();
        for _ in 0..100 {
            history.push("x".repeat(LINE_MAX));
        }
        assert!(history.bytes() <= BYTES_MAX);
        assert_eq!(history.len(), BYTES_MAX / (LINE_MAX + LINE_OVERHEAD));
        let kept: usize = history
            .tail(usize::MAX)
            .map(|line| line.len() + LINE_OVERHEAD)
            .sum();
        assert_eq!(kept, history.bytes());
    }
}
