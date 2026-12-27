pub const HEAVY_COUNT: u16 = 256;
const PARAMS_MAX: usize = 16;
const ESCAPE: u8 = 0x1b;
const BELL: u8 = 0x07;
const CANCEL: [u8; 2] = [0x18, 0x1a];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Inside,
    Boundary,
    Heavy,
    ClearsHistory,
    Resets,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Character(u8),
    Escape,
    EscapeIntermediate,
    Csi,
    Text { bell_ends: bool },
    TextEscape { bell_ends: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Margins {
    pub top: u16,
    pub bottom: u16,
    pub origin: bool,
    saved_origin: bool,
}

impl Margins {
    fn full(rows: u16) -> Self {
        Self {
            top: 0,
            bottom: rows.saturating_sub(1),
            origin: false,
            saved_origin: false,
        }
    }

    fn set_region(&mut self, first: u16, second: u16, rows: u16) {
        let top = first.max(1) - 1;
        let asked = if second == 0 { rows } else { second };
        let bottom = (asked - 1).min(rows.saturating_sub(1));
        let whole = Self::full(rows);
        (self.top, self.bottom) = if top < bottom {
            (top, bottom)
        } else {
            (whole.top, whole.bottom)
        };
    }

    pub fn is_whole(&self, rows: u16) -> bool {
        self.top == 0 && self.bottom == rows.saturating_sub(1) && !self.origin
    }
}

pub struct Scanner {
    state: State,
    marker: Option<u8>,
    intermediate: bool,
    params: [u16; PARAMS_MAX],
    filled: usize,
    in_subparameter: bool,
    rows: u16,
    main: Margins,
    alternate: Margins,
    on_alternate: bool,
}

fn character_tail(byte: u8) -> Option<u8> {
    match byte {
        0xc2..=0xdf => Some(1),
        0xe0..=0xef => Some(2),
        0xf0..=0xf4 => Some(3),
        _ => None,
    }
}

impl Scanner {
    pub fn new(rows: u16) -> Self {
        Self {
            state: State::Ground,
            marker: None,
            intermediate: false,
            params: [0; PARAMS_MAX],
            filled: 0,
            in_subparameter: false,
            rows,
            main: Margins::full(rows),
            alternate: Margins::full(rows),
            on_alternate: false,
        }
    }

    pub fn margins(&self) -> Margins {
        if self.on_alternate {
            self.alternate
        } else {
            self.main
        }
    }

    fn active(&mut self) -> &mut Margins {
        if self.on_alternate {
            &mut self.alternate
        } else {
            &mut self.main
        }
    }

    pub fn resize(&mut self, rows: u16) {
        self.rows = rows;
        for margins in [&mut self.main, &mut self.alternate] {
            let whole = Margins::full(rows);
            (margins.top, margins.bottom) = (whole.top, whole.bottom);
        }
    }

    fn reset(&mut self) {
        self.main = Margins::full(self.rows);
        self.alternate = Margins::full(self.rows);
        self.on_alternate = false;
    }

    fn begin_csi(&mut self) {
        self.state = State::Csi;
        self.marker = None;
        self.intermediate = false;
        self.params = [0; PARAMS_MAX];
        self.filled = 0;
        self.in_subparameter = false;
    }

    fn digit(&mut self, digit: u8) {
        if self.in_subparameter {
            return;
        }
        if let Some(param) = self.params.get_mut(self.filled) {
            *param = param
                .saturating_mul(10)
                .saturating_add(u16::from(digit - b'0'));
        }
    }

    fn given(&self) -> &[u16] {
        &self.params[..(self.filled + 1).min(PARAMS_MAX)]
    }

    fn set_private_mode(&mut self, mode: u16, set: bool) {
        match (mode, set) {
            (6, _) => self.active().origin = set,
            (47, _) => self.on_alternate = set,
            (1049, true) => {
                let active = self.active();
                active.saved_origin = active.origin;
                self.alternate = Margins::full(self.rows);
                self.on_alternate = true;
            }
            (1049, false) => {
                self.on_alternate = false;
                self.main.origin = self.main.saved_origin;
            }
            _ => {}
        }
    }

    fn finish_csi(&mut self, last: u8) -> Step {
        let plain = self.marker.is_none() && !self.intermediate;
        let private = self.marker == Some(b'?') && !self.intermediate;
        let given = self.given().to_vec();
        match last {
            b'r' if plain => {
                let rows = self.rows;
                self.active()
                    .set_region(given[0], given.get(1).copied().unwrap_or(0), rows);
            }
            b'h' | b'l' if private => {
                for mode in &given {
                    self.set_private_mode(*mode, last == b'h');
                }
            }
            b'J' if (plain || private) && given[0] == 3 => return Step::ClearsHistory,
            _ => {}
        }
        if given.iter().any(|param| *param >= HEAVY_COUNT) {
            Step::Heavy
        } else {
            Step::Boundary
        }
    }

    fn finish_escape(&mut self, last: u8) -> Step {
        let active = self.active();
        match last {
            b'7' => active.saved_origin = active.origin,
            b'8' => active.origin = active.saved_origin,
            b'c' => {
                self.reset();
                return Step::Resets;
            }
            _ => {}
        }
        Step::Boundary
    }

    fn ground(&mut self, byte: u8) -> Step {
        self.state = match (byte, character_tail(byte)) {
            (ESCAPE, _) => State::Escape,
            (_, Some(tail)) => State::Character(tail),
            _ => State::Ground,
        };
        if self.state == State::Ground {
            Step::Boundary
        } else {
            Step::Inside
        }
    }

    fn escape(&mut self, byte: u8) -> Step {
        self.state = State::Ground;
        match byte {
            b'[' => self.begin_csi(),
            b']' => self.state = State::Text { bell_ends: true },
            b'P' | b'X' | b'^' | b'_' => self.state = State::Text { bell_ends: false },
            0x20..=0x2f => self.state = State::EscapeIntermediate,
            ESCAPE => self.state = State::Escape,
            _ => return self.finish_escape(byte),
        }
        Step::Inside
    }

    fn csi(&mut self, byte: u8) -> Step {
        match byte {
            b'0'..=b'9' => self.digit(byte),
            b';' => {
                self.filled += 1;
                self.in_subparameter = false;
            }
            b':' => self.in_subparameter = true,
            0x3c..=0x3f => self.marker = Some(byte),
            0x20..=0x2f => self.intermediate = true,
            0x40..=0x7e => {
                self.state = State::Ground;
                return self.finish_csi(byte);
            }
            ESCAPE => self.state = State::Escape,
            _ if CANCEL.contains(&byte) => {
                self.state = State::Ground;
                return Step::Boundary;
            }
            _ => {}
        }
        Step::Inside
    }

    fn text(&mut self, byte: u8, bell_ends: bool) -> Step {
        if byte == ESCAPE {
            self.state = State::TextEscape { bell_ends };
        } else if CANCEL.contains(&byte) || (bell_ends && byte == BELL) {
            self.state = State::Ground;
            return Step::Boundary;
        }
        Step::Inside
    }

    pub fn step(&mut self, byte: u8) -> Step {
        match self.state {
            State::Ground => self.ground(byte),
            State::Character(left) if byte & 0xc0 == 0x80 => {
                self.state = if left > 1 {
                    State::Character(left - 1)
                } else {
                    State::Ground
                };
                if left > 1 {
                    Step::Inside
                } else {
                    Step::Boundary
                }
            }
            State::Character(_) => self.ground(byte),
            State::Escape => self.escape(byte),
            State::EscapeIntermediate if (0x20..=0x2f).contains(&byte) => Step::Inside,
            State::EscapeIntermediate if byte == ESCAPE => {
                self.state = State::Escape;
                Step::Inside
            }
            State::EscapeIntermediate => {
                self.state = State::Ground;
                Step::Boundary
            }
            State::Csi => self.csi(byte),
            State::Text { bell_ends } => self.text(byte, bell_ends),
            State::TextEscape { .. } if byte == b'\\' => {
                self.state = State::Ground;
                Step::Boundary
            }
            State::TextEscape { .. } => self.escape(byte),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(scanner: &mut Scanner, bytes: &[u8]) -> Vec<Step> {
        bytes.iter().map(|byte| scanner.step(*byte)).collect()
    }

    fn ends(bytes: &[u8]) -> Vec<usize> {
        let mut scanner = Scanner::new(24);
        let all = steps(&mut scanner, bytes);
        let boundaries = all
            .iter()
            .enumerate()
            .filter(|(_, step)| **step != Step::Inside);
        boundaries.map(|(index, _)| index + 1).collect()
    }

    #[test]
    fn a_boundary_never_falls_inside_a_sequence_or_a_character() {
        assert_eq!(ends(b"ab"), [1, 2]);
        assert_eq!(ends("é€😀".as_bytes()), [2, 5, 9]);
        assert_eq!(ends(b"\x1b[1;31mx"), [7, 8]);
        assert_eq!(ends(b"\x1b]0;title\x07x"), [10, 11]);
        assert_eq!(ends(b"\x1b]8;;http://example.test\x1b\\x"), [26, 27]);
        assert_eq!(ends(b"\x1bPq#0;2\x07still\x1b\\x"), [15, 16]);
        assert_eq!(ends(b"\x1b(Bx"), [3, 4]);
        assert_eq!(ends(b"\x1b7\x1b8"), [2, 4]);
        assert_eq!(ends(b"\x1b[12\x18x"), [5, 6]);
        assert_eq!(ends(b"\x1b]0;lost\x1b[mx"), [11, 12]);
        assert_eq!(ends(b"\xc3x"), [2]);
        assert_eq!(ends(b"\x1b\x1b[mx"), [4, 5]);
    }

    #[test]
    fn costly_and_clearing_sequences_are_told_apart() {
        let mut scanner = Scanner::new(24);
        assert_eq!(
            steps(&mut scanner, b"\x1b[65535b").last(),
            Some(&Step::Heavy)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[255b").last(),
            Some(&Step::Boundary)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[1;999999999S").last(),
            Some(&Step::Heavy)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[38:2:999:999:999m").last(),
            Some(&Step::Boundary)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[3J").last(),
            Some(&Step::ClearsHistory)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[?3J").last(),
            Some(&Step::ClearsHistory)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[2J").last(),
            Some(&Step::Boundary)
        );
        assert_eq!(
            steps(&mut scanner, b"\x1b[>3J").last(),
            Some(&Step::Boundary)
        );
        assert_eq!(steps(&mut scanner, b"\x1bc").last(), Some(&Step::Resets));
        assert_eq!(steps(&mut scanner, b"\x1b#c").last(), Some(&Step::Boundary));
    }
}
