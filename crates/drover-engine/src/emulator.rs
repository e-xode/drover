use crate::history::{Capture, History};
use crate::protocol::Size;
use std::fmt::Write;
use std::num::NonZeroU16;

const RESET: &str = "\x1bc\x1b[3J";
const UPDATE_BEGINS: &str = "\x1b[?2026h";
const UPDATE_ENDS: &str = "\x1b[?2026l";
const LINE_ENDS: &str = "\x1b[m\r\n";
const ALTERNATE_SCREEN: &str = "\x1b[?1049h";

pub struct Emulator {
    parser: vt100::Parser<Capture>,
}

fn dimension(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).unwrap_or(NonZeroU16::MIN)
}

impl Emulator {
    pub fn new(size: Size) -> Self {
        Self {
            parser: vt100::Parser::new_with_callbacks(
                dimension(size.rows),
                dimension(size.cols),
                0,
                Capture::default(),
            ),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    pub fn resize(&mut self, size: Size) {
        self.parser.screen_mut().clear_scrollback();
        self.parser
            .set_size(dimension(size.rows), dimension(size.cols));
    }

    pub fn synchronized(&self) -> bool {
        self.parser.callbacks().synchronized()
    }

    pub fn history(&self) -> &History {
        self.parser.callbacks().history()
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    fn write_history(&self, lines: usize, snapshot: &mut String) {
        let capture = self.parser.callbacks();
        let pending = Some(capture.pending()).filter(|line| !line.is_empty());
        let kept = lines.saturating_sub(pending.iter().count());
        let mut written = false;
        for line in capture.history().tail(kept).chain(pending).take(lines) {
            snapshot.push_str(line);
            snapshot.push_str(LINE_ENDS);
            written = true;
        }
        if written {
            let rows = usize::from(self.parser.screen().size().0.get());
            snapshot.push_str(&"\n".repeat(rows - 1));
        }
    }

    pub fn snapshot(&self, lines: usize) -> Vec<u8> {
        let screen = self.parser.screen();
        let mut snapshot = String::from(RESET);
        snapshot.push_str(UPDATE_BEGINS);
        self.write_history(lines, &mut snapshot);
        if screen.alternate_screen() {
            snapshot.push_str(ALTERNATE_SCREEN);
        }
        snapshot.push_str(&screen.state_formatted());
        for mode in self.parser.callbacks().replayed_modes() {
            if write!(snapshot, "\x1b[?{mode}h").is_err() {
                break;
            }
        }
        snapshot.push_str(UPDATE_ENDS);
        snapshot.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{BYTES_MAX, LINES_MAX, LINE_MAX};
    use std::fs;
    use std::time::Instant;
    use vt100::capture::{basic_formatted_to_plain, BasicFormattedCaptureRange};

    const SIZE: Size = Size { cols: 40, rows: 10 };

    fn viewer() -> vt100::Parser {
        vt100::Parser::new(dimension(SIZE.rows), dimension(SIZE.cols), 100_000)
    }

    fn restored(emulator: &Emulator, lines: usize) -> vt100::Parser {
        let mut viewer = viewer();
        viewer.process(b"left over from an earlier session\r\n\x1b[?1h\x1b[31m");
        viewer.process(&emulator.snapshot(lines));
        viewer
    }

    fn everything(viewer: &vt100::Parser) -> Vec<String> {
        let mut capture = String::new();
        viewer
            .screen()
            .write_contents_formatted_basic(
                &mut capture,
                BasicFormattedCaptureRange::Full(&mut Default::default()),
            )
            .unwrap();
        let plain: String = basic_formatted_to_plain(&capture).collect();
        let mut lines: Vec<String> = plain
            .split('\n')
            .map(|line| line.trim_end().to_string())
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    fn numbered(count: usize) -> (String, Vec<String>) {
        let lines: Vec<String> = (1..=count).map(|number| format!("line {number}")).collect();
        let output = lines
            .iter()
            .map(|line| format!("\x1b[3{}m{line}\x1b[m\r\n", line.len() % 8))
            .collect();
        (output, lines)
    }

    fn thread_cpu_seconds() -> f64 {
        let stat = fs::read_to_string("/proc/thread-self/stat").unwrap();
        let fields: Vec<&str> = stat
            .rsplit(')')
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let ticks: u64 = fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap();
        ticks as f64 / 100.0
    }

    #[test]
    fn a_snapshot_restores_screen_modes_and_history() {
        let mut emulator = Emulator::new(SIZE);
        let (output, mut expected) = numbered(60);
        let long = "wrapped ".repeat(14);
        emulator.feed(output.as_bytes());
        emulator.feed(format!("{long}\r\n").as_bytes());
        emulator.feed(b"\x1b[?1h\x1b=\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?25l");
        emulator.feed(b"\x1b[1;44mprompt\x1b[m$ typed");
        expected.push(long.trim_end().to_string());
        expected.push("prompt$ typed".to_string());

        let viewer = restored(&emulator, LINES_MAX);
        assert_eq!(everything(&viewer), expected);
        assert_eq!(
            viewer.screen().contents_formatted(),
            emulator.screen().contents_formatted()
        );
        assert_eq!(
            viewer.screen().input_mode_formatted(),
            emulator.screen().input_mode_formatted()
        );
        assert_eq!(
            viewer.screen().cursor_position(),
            emulator.screen().cursor_position()
        );
        assert!(viewer.screen().hide_cursor());
        assert!(viewer.screen().bracketed_paste());
        let snapshot = String::from_utf8(emulator.snapshot(LINES_MAX)).unwrap();
        assert!(snapshot.ends_with("\x1b[?1004h\x1b[?2026l"));
        assert!(snapshot.starts_with("\x1bc\x1b[3J\x1b[?2026h"));
    }

    #[test]
    fn a_snapshot_gives_no_more_history_than_asked() {
        let mut emulator = Emulator::new(SIZE);
        let (output, expected) = numbered(60);
        emulator.feed(output.as_bytes());
        let on_screen = usize::from(SIZE.rows) - 1;
        let kept = everything(&restored(&emulator, 5));
        assert_eq!(kept, expected[60 - on_screen - 5..]);
        let bare = everything(&restored(&emulator, 0));
        assert_eq!(bare, expected[60 - on_screen..]);
    }

    #[test]
    fn a_short_history_is_restored_without_blank_lines() {
        let mut emulator = Emulator::new(SIZE);
        let (output, expected) = numbered(12);
        emulator.feed(output.as_bytes());
        let viewer = restored(&emulator, LINES_MAX);
        assert_eq!(everything(&viewer), expected);
        assert_eq!(viewer.screen().contents(), emulator.screen().contents());
    }

    #[test]
    fn a_full_screen_program_is_restored_on_the_alternate_screen() {
        let mut emulator = Emulator::new(SIZE);
        let (output, expected) = numbered(30);
        emulator.feed(output.as_bytes());
        emulator.feed(b"\x1b[?1049h\x1b[2J\x1b[3;5H\x1b[7mfull screen\x1b[m");
        emulator.feed(&numbered(40).0.into_bytes());
        let viewer = restored(&emulator, LINES_MAX);
        assert!(viewer.screen().alternate_screen());
        assert_eq!(
            viewer.screen().contents_formatted(),
            emulator.screen().contents_formatted()
        );
        assert_eq!(emulator.history().len(), 30 - usize::from(SIZE.rows) + 1);
        let mut left = restored(&emulator, LINES_MAX);
        left.process(b"\x1b[?1049l");
        assert_eq!(everything(&left), expected[..emulator.history().len()]);
    }

    #[test]
    fn a_taller_terminal_keeps_history_and_screen_together() {
        let mut emulator = Emulator::new(SIZE);
        let (output, expected) = numbered(30);
        emulator.feed(output.as_bytes());
        emulator.resize(Size { cols: 40, rows: 20 });
        let mut viewer = vt100::Parser::new(dimension(20), dimension(40), 1000);
        viewer.process(&emulator.snapshot(LINES_MAX));
        assert_eq!(everything(&viewer), expected);
        emulator.resize(Size { cols: 40, rows: 5 });
        let mut small = vt100::Parser::new(dimension(5), dimension(40), 1000);
        small.process(&emulator.snapshot(LINES_MAX));
        assert_eq!(everything(&small), expected);
    }

    #[test]
    fn a_synchronized_update_is_seen_until_it_ends() {
        let mut emulator = Emulator::new(SIZE);
        emulator.feed(b"\x1b[?2026h half a frame");
        assert!(emulator.synchronized());
        emulator.feed(b"\x1b[?2026l");
        assert!(!emulator.synchronized());
    }

    #[test]
    fn history_stays_bounded_under_any_output() {
        let mut emulator = Emulator::new(SIZE);
        let endless = "x".repeat(3 * LINE_MAX);
        emulator.feed(endless.as_bytes());
        emulator.feed(b"\r\n");
        assert!(emulator.history().len() >= 2);
        assert!(emulator
            .history()
            .tail(LINES_MAX)
            .all(|line| line.len() <= LINE_MAX + 64));
        let (output, _) = numbered(3 * LINES_MAX);
        emulator.feed(output.as_bytes());
        assert_eq!(emulator.history().len(), LINES_MAX);
        assert!(emulator.history().bytes() <= BYTES_MAX);
    }

    #[test]
    fn measures_throughput_and_memory_of_a_full_history() {
        let mut emulator = Emulator::new(Size {
            cols: 120,
            rows: 40,
        });
        let line = format!(
            "\x1b[32m{}\x1b[m\r\n",
            "a fairly ordinary line of output ".repeat(3)
        );
        let block = line.repeat(64 * 1024 / line.len());
        let megabytes = 16;
        let started = (Instant::now(), thread_cpu_seconds());
        for _ in 0..megabytes * 16 {
            emulator.feed(block.as_bytes());
        }
        let cpu = (thread_cpu_seconds() - started.1).max(0.01);
        let megabytes_per_second = (megabytes * 16 * block.len()) as f64 / 1e6 / cpu;
        eprintln!(
            "measure P4 emulator throughput: {megabytes_per_second:.0} MB/s of processor time ({:.2} s elapsed), target 50",
            started.0.elapsed().as_secs_f64()
        );
        eprintln!(
            "measure M2 full history: {} lines, {:.2} MB, target 2",
            emulator.history().len(),
            emulator.history().bytes() as f64 / 1e6
        );
        assert_eq!(emulator.history().len(), LINES_MAX);
        assert!(megabytes_per_second > 5.0);
        assert!(emulator.history().bytes() < 20_000_000);
    }
}
