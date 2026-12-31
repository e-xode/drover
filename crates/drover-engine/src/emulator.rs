use crate::history::{Capture, History};
use crate::protocol::Size;
use crate::scanner::{Scanner, Step};
use crate::status::News;
use std::fmt::Write;
use std::num::NonZeroU16;

pub const PIECE_MAX: usize = 4096;
pub const HELD_MAX: usize = 4096;
const RESET: &str = "\x1bc\x1b[3J";
const UPDATE_BEGINS: &str = "\x1b[?2026h";
const UPDATE_ENDS: &str = "\x1b[?2026l";
const LINE_ENDS: &str = "\x1b[m\r\n";
const ALTERNATE_SCREEN: &str = "\x1b[?1049h";

pub struct Emulator {
    parser: vt100::Parser<Capture>,
    scanner: Scanner,
    held: Vec<u8>,
    midway: bool,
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
            scanner: Scanner::new(size.rows),
            held: Vec::new(),
            midway: false,
        }
    }

    fn scan(&mut self, bytes: &[u8]) -> (usize, Option<usize>, Step) {
        let mut complete = None;
        let mut ending = Step::Boundary;
        for (index, byte) in bytes.iter().enumerate() {
            let step = self.scanner.step(*byte);
            if step == Step::Inside {
                continue;
            }
            complete = Some(index + 1);
            ending = step;
            if step != Step::Boundary || self.midway || index + 1 >= PIECE_MAX {
                return (index + 1, complete, ending);
            }
        }
        (bytes.len(), complete, ending)
    }

    pub fn absorb(&mut self, bytes: &[u8], released: &mut Vec<u8>) -> usize {
        let (used, complete, ending) = self.scan(bytes);
        let whole = complete.unwrap_or(0);
        if complete.is_some() {
            released.append(&mut self.held);
            released.extend_from_slice(&bytes[..whole]);
            self.midway = false;
        }
        self.held.extend_from_slice(&bytes[whole..used]);
        if self.held.len() > HELD_MAX {
            released.append(&mut self.held);
            self.midway = true;
        }
        self.parser.process(released);
        match ending {
            Step::ClearsHistory => self.parser.callbacks_mut().forget_history(),
            Step::Resets => self.parser.callbacks_mut().forget_everything(),
            _ => {}
        }
        used
    }

    #[cfg(test)]
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut relayed = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let mut released = Vec::new();
            let used = self.absorb(rest, &mut released);
            relayed.append(&mut released);
            rest = &rest[used..];
        }
        relayed
    }

    pub fn take_news(&mut self) -> News {
        self.parser.callbacks_mut().take_news()
    }

    pub fn midway(&self) -> bool {
        self.midway
    }

    pub fn resize(&mut self, size: Size) -> bool {
        let (rows, cols) = (dimension(size.rows), dimension(size.cols));
        if self.parser.screen().size() == (rows, cols) {
            return false;
        }
        self.parser.screen_mut().clear_scrollback();
        self.parser.set_size(rows, cols);
        self.scanner.resize(size.rows);
        true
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

    fn rows(&self) -> u16 {
        self.parser.screen().size().0.get()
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
            snapshot.push_str(&"\n".repeat(usize::from(self.rows()) - 1));
        }
    }

    fn write_margins(&self, snapshot: &mut String) -> std::fmt::Result {
        let margins = self.scanner.margins();
        if margins.is_whole(self.rows()) {
            return Ok(());
        }
        write!(
            snapshot,
            "\x1b7\x1b[{};{}r\x1b8",
            margins.top + 1,
            margins.bottom + 1
        )?;
        if margins.origin {
            let (row, col) = self.parser.screen().cursor_position();
            let within = row.saturating_sub(margins.top) + 1;
            write!(snapshot, "\x1b[?6h\x1b[{within};{}H", col + 1)?;
        }
        Ok(())
    }

    fn write_modes(&self, snapshot: &mut String) -> std::fmt::Result {
        for mode in self.parser.callbacks().replayed_modes() {
            write!(snapshot, "\x1b[?{mode}h")?;
        }
        self.write_margins(snapshot)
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
        if let Err(error) = self.write_modes(&mut snapshot) {
            crate::failure::report(error);
        }
        snapshot.push_str(UPDATE_ENDS);
        snapshot.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{BYTES_MAX, LINES_MAX, LINE_MAX};
    use crate::status::{Report, Reported};
    #[cfg(target_os = "linux")]
    use std::fs;
    #[cfg(target_os = "linux")]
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

    #[cfg(target_os = "linux")]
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

    #[cfg(target_os = "linux")]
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
        assert!(emulator.history().bytes() < 20_000_000);
    }

    #[test]
    fn a_snapshot_never_falls_inside_a_sequence_or_a_character() {
        let sample =
            "caf\u{e9} \x1b[31mred\x1b[m \x1b]0;title\x07done \u{1F600}! \x1b[1;4mend".as_bytes();
        for cut in 0..=sample.len() {
            let mut emulator = Emulator::new(SIZE);
            emulator.feed(&sample[..cut]);
            let mut viewer = viewer();
            viewer.process(&emulator.snapshot(LINES_MAX));
            viewer.process(&emulator.feed(&sample[cut..]));
            let expected = emulator.screen().contents_formatted();
            assert_eq!(
                viewer.screen().contents_formatted(),
                expected,
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn everything_fed_is_relayed_unchanged() {
        let sample = "a\u{e9}\x1b[31mb\x1b]0;t\x07c\x1b[65535bd".as_bytes();
        for cut in 0..=sample.len() {
            let mut emulator = Emulator::new(SIZE);
            let mut relayed = emulator.feed(&sample[..cut]);
            relayed.extend(emulator.feed(&sample[cut..]));
            assert_eq!(relayed, sample, "cut at {cut}");
        }
        let mut emulator = Emulator::new(SIZE);
        let unfinished = format!("\x1b]52;c;{}", "A".repeat(3 * HELD_MAX));
        assert_eq!(emulator.feed(unfinished.as_bytes()).len(), unfinished.len());
        assert!(emulator.midway());
        let mut released = Vec::new();
        assert_eq!(emulator.absorb(b"AA\x07after", &mut released), 3);
        assert_eq!(released, b"AA\x07");
        assert!(!emulator.midway());
    }

    #[test]
    fn what_a_program_copies_reaches_the_client_once_and_whole() {
        let ended_by_bell = "seen\x1b]52;c;Y2Fmw6kg8J+YgA==\x07after";
        let from_opencode = "seen\x1b]52;c;Y2Fmw6kg8J+YgA==\x1b\\after";
        for sample in [ended_by_bell, from_opencode].map(str::as_bytes) {
            for cut in 0..=sample.len() {
                let mut emulator = Emulator::new(SIZE);
                let mut relayed = emulator.feed(&sample[..cut]);
                relayed.extend(emulator.feed(&sample[cut..]));
                assert_eq!(relayed, sample, "cut at {cut}");
                let replayed = emulator.snapshot(LINES_MAX);
                assert!(!replayed.windows(4).any(|part| part == b"]52;"));
            }
        }
    }

    #[test]
    fn one_costly_sequence_ends_a_piece() {
        let mut emulator = Emulator::new(SIZE);
        let mut released = Vec::new();
        let flood = b"x\x1b[65535bab\x1b[65535b\x1b[65535b";
        assert_eq!(emulator.absorb(flood, &mut released), 9);
        assert_eq!(released, b"x\x1b[65535b");
        let plain = vec![b'a'; 3 * PIECE_MAX];
        assert_eq!(emulator.absorb(&plain, &mut Vec::new()), PIECE_MAX);
    }

    #[test]
    fn cleared_history_does_not_come_back() {
        let mut emulator = Emulator::new(SIZE);
        emulator.feed(numbered(60).0.as_bytes());
        emulator.feed(b"\x1b[H\x1b[2J\x1b[3Jkept");
        assert!(emulator.history().is_empty());
        let viewer = restored(&emulator, LINES_MAX);
        assert_eq!(everything(&viewer), ["kept"]);
        emulator.feed(numbered(30).0.as_bytes());
        assert_eq!(emulator.history().len(), 30 - usize::from(SIZE.rows) + 1);
    }

    #[test]
    fn a_reset_clears_history_and_saved_modes() {
        let mut emulator = Emulator::new(SIZE);
        emulator.feed(numbered(60).0.as_bytes());
        emulator.feed(b"\x1b[?1004h\x1b[?2026h\x1b[3;8r\x1b[?6h");
        emulator.feed(b"\x1bcfresh");
        assert!(emulator.history().is_empty());
        assert!(!emulator.synchronized());
        let snapshot = String::from_utf8(emulator.snapshot(LINES_MAX)).unwrap();
        assert!(!snapshot.contains("\x1b[?1004h"));
        assert!(!snapshot.contains("r\x1b8"));
        assert_eq!(everything(&restored(&emulator, LINES_MAX)), ["fresh"]);
    }

    fn engine_margins(screen: &vt100::Screen) -> (u16, u16, bool) {
        let dump = format!("{screen:?}");
        let active = usize::from(screen.alternate_screen());
        let value = |key: &str| {
            let after = dump.match_indices(key).nth(active).unwrap().0 + key.len();
            dump[after..].split([',', ' ']).next().unwrap().to_string()
        };
        (
            value(", scroll_top: ").parse().unwrap(),
            value(", scroll_bottom: ").parse().unwrap(),
            value(", origin_mode: ").parse().unwrap(),
        )
    }

    #[test]
    fn margins_are_followed_as_the_emulator_keeps_them() {
        let mut emulator = Emulator::new(SIZE);
        let sequences = [
            "\x1b[3;8r",
            "\x1b[?6h",
            "\x1b7",
            "\x1b[?6l",
            "\x1b8",
            "\x1b[?1049h",
            "\x1b[2;5r",
            "\x1b[?6h",
            "\x1b[?1049l",
            "\x1b[r",
            "\x1b[5;5r",
            "\x1b[0;0r",
            "\x1b[4;99r",
            "\x1b[?47h",
            "\x1b[2;4r",
            "\x1b[?47l",
            "\x1b[?1049h",
            "\x1b[?1049h",
            "\x1b[?6;1049l",
            "\x1b[?3;8r",
            "\x1b[ r",
            "\x1b[2:9;7r",
            "\x1b[;6r",
            "\x1b[9r",
            "\x1b[?6h",
            "\x1bc",
            "\x1b[3;8r",
        ];
        for sequence in sequences {
            emulator.feed(sequence.as_bytes());
            let margins = emulator.scanner.margins();
            let followed = (margins.top, margins.bottom, margins.origin);
            assert_eq!(followed, engine_margins(emulator.screen()), "{sequence:?}");
        }
        emulator.resize(Size { cols: 40, rows: 20 });
        let margins = emulator.scanner.margins();
        assert_eq!(
            (margins.top, margins.bottom, margins.origin),
            engine_margins(emulator.screen())
        );
    }

    #[test]
    fn a_snapshot_restores_the_scrolling_region_and_origin_mode() {
        for setup in [
            "\x1b[3;8r\x1b[5;1Hin the region",
            "\x1b[2;6r\x1b[?6h\x1b[3;4Hunder origin mode",
        ] {
            let mut emulator = Emulator::new(SIZE);
            emulator.feed(numbered(9).0.as_bytes());
            emulator.feed(setup.as_bytes());
            let mut viewer = restored(&emulator, LINES_MAX);
            assert_eq!(
                viewer.screen().cursor_position(),
                emulator.screen().cursor_position(),
                "{setup:?}"
            );
            let later = "\r\nmore\r\nand more\r\nand more\r\nthe end\x1b[2;2Hplaced";
            emulator.feed(later.as_bytes());
            viewer.process(later.as_bytes());
            assert_eq!(
                viewer.screen().contents(),
                emulator.screen().contents(),
                "{setup:?}"
            );
            assert_eq!(
                viewer.screen().cursor_position(),
                emulator.screen().cursor_position(),
                "{setup:?}"
            );
        }
    }

    fn report(id: &str, state: Reported) -> Report {
        Report {
            id: id.to_string(),
            state,
        }
    }

    #[test]
    fn a_state_report_is_read_whole_however_it_is_cut_and_ended() {
        let mut emulator = Emulator::new(SIZE);
        let long = format!("state=blocked:id=long:msg={}", "A".repeat(2700));
        let output = format!(
            "a\x1b]7501;state=working:id=x\x07b\x1b]7501;state=done\x1b\\c\x1b]7501;{long}\x07\x1b]7501;?\x1b\\"
        );
        let mut relayed = Vec::new();
        for byte in output.as_bytes() {
            relayed.extend(emulator.feed(&[*byte]));
        }
        assert_eq!(relayed, output.as_bytes());
        let news = emulator.take_news();
        assert!(news.asked);
        assert_eq!(
            news.reports,
            [
                report("x", Reported::Working),
                report("", Reported::Done),
                report("long", Reported::Blocked(None)),
            ]
        );
        assert!(emulator.take_news().is_empty());
        assert_eq!(emulator.screen().contents(), "abc");
        assert!(emulator.history().is_empty());
    }

    #[test]
    fn an_oversized_report_is_ignored_and_a_reset_clears_the_states() {
        let mut emulator = Emulator::new(SIZE);
        let oversized = format!("\x1b]7501;state=working:x={}\x07", "A".repeat(4096));
        emulator.feed(oversized.as_bytes());
        emulator.feed(b"\x1b]7501;state=running\x07\x1b]7502;state=working\x07");
        assert!(emulator.take_news().is_empty());
        emulator.feed(b"\x1b]7501;state=working\x07\x1bc\x1b]7501;state=done:id=after\x07");
        assert_eq!(
            emulator.take_news().reports,
            [
                report("", Reported::Working),
                Report::clear_everything(),
                report("after", Reported::Done),
            ]
        );
    }
}
