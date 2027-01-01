use crate::json::{self, Value};
use std::fmt;
use std::io::Read;

pub const SAID_COMMAND: &str = "said";
pub const REPLY_MARKER: &str = "//reply";
pub const KEPT_MAX: usize = 16 * 1024;
const INPUT_MAX: u64 = 4 << 20;
const EARLIER_MAX_MS: u64 = 2_000;
const EVENT: &str = "Stop";

#[derive(Clone, PartialEq, Eq)]
pub struct Text(String);

impl fmt::Debug for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Text(..)")
    }
}

fn kept_character(c: &char) -> bool {
    !c.is_control() || matches!(c, '\n' | '\t')
}

impl Text {
    pub fn new(raw: &str) -> Option<Self> {
        let mut kept = String::new();
        for c in raw.chars().filter(kept_character) {
            if kept.len() + c.len_utf8() > KEPT_MAX {
                break;
            }
            kept.push(c);
        }
        (!kept.is_empty()).then_some(Self(kept))
    }

    fn says_something(&self) -> bool {
        self.0.chars().any(char::is_alphanumeric)
    }

    pub fn escaped(&self) -> String {
        self.0
            .replace('\\', "\\\\")
            .replace('\n', "\\n")
            .replace('\t', "\\t")
    }

    pub fn read(escaped: &str) -> Option<Self> {
        let mut raw = String::with_capacity(escaped.len());
        let mut characters = escaped.chars();
        while let Some(c) = characters.next() {
            raw.push(match c {
                '\\' => match characters.next()? {
                    '\\' => '\\',
                    'n' => '\n',
                    't' => '\t',
                    _ => return None,
                },
                other => other,
            });
        }
        Self::new(&raw)
    }

    pub fn line(&self) -> String {
        format!("{REPLY_MARKER}|{}\n", self.escaped())
    }
}

fn of_stop_event(input: &str) -> Option<Text> {
    let Value::Object(fields) = json::read(input)? else {
        return None;
    };
    let text = |wanted: &str| {
        fields.iter().find_map(|(name, value)| match value {
            Value::Text(text) if name == wanted => Some(text.as_str()),
            _ => None,
        })
    };
    if text("hook_event_name") != Some(EVENT) {
        return None;
    }
    Text::new(text("last_assistant_message")?).filter(Text::says_something)
}

pub fn heard(input: impl Read) -> Option<Text> {
    let mut read = String::new();
    input.take(INPUT_MAX).read_to_string(&mut read).ok()?;
    of_stop_event(&read)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Arm,
    Take,
    Off,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Arm => "arm",
            Action::Take => "take",
            Action::Off => "off",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Action::Arm, Action::Take, Action::Off]
            .into_iter()
            .find(|action| action.as_str() == word)
    }
}

#[derive(Default)]
pub struct Replies {
    armed: bool,
    kept: Option<(Text, u64)>,
}

impl Replies {
    pub fn said(&mut self, text: Text, at: u64) {
        if self.armed {
            self.kept = Some((text, at));
        }
    }

    pub fn disarm(&mut self) {
        *self = Self::default();
    }

    fn take(&mut self, done_since: Option<u64>) -> Option<Text> {
        let (text, at) = self.kept.take()?;
        done_since
            .is_none_or(|since| at.saturating_add(EARLIER_MAX_MS) >= since)
            .then_some(text)
    }

    pub fn answer(&mut self, action: Action, done_since: Option<u64>, watched: bool) -> String {
        match action {
            Action::Arm => {
                self.armed = watched;
                self.kept = None;
            }
            Action::Off => self.disarm(),
            Action::Take => {
                return self
                    .take(done_since)
                    .map_or_else(String::new, |text| text.line())
            }
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(message: &str) -> String {
        format!(r#"{{"hook_event_name":"Stop","last_assistant_message":{message}}}"#)
    }

    fn text(value: &str) -> Text {
        Text::new(value).unwrap()
    }

    #[test]
    fn only_the_last_message_of_a_stop_event_is_read() {
        let input = r#"{"session_id":"x","background_tasks":[{"a":[1,true,null]}],
            "hook_event_name":"Stop","last_assistant_message":"line \"one\"\nand \u00e9\ud83d\ude00"}"#;
        assert_eq!(heard(input.as_bytes()), Some(text("line \"one\"\nand é😀")));
        for other in [
            "",
            "{",
            "[]",
            "\"Stop\"",
            r#"{"last_assistant_message":"a"}"#,
            r#"{"hook_event_name":"SubagentStop","last_assistant_message":"a"}"#,
            r#"{"hook_event_name":"Stop"}"#,
            r#"{"hook_event_name":"Stop","last_assistant_message":null}"#,
            r#"{"hook_event_name":"Stop","last_assistant_message":["a"]}"#,
            r#"{"hook_event_name":"Stop","last_assistant_message":""}"#,
            r#"{"hook_event_name":"Stop","last_assistant_message":"\ud800"}"#,
            r#"{"hook_event_name":"Stop","nested":{"last_assistant_message":"a"}}"#,
        ] {
            assert_eq!(heard(other.as_bytes()), None, "{other}");
        }
        let deep = stop(&format!("{}{}", "[".repeat(100), "]".repeat(100)));
        assert_eq!(heard(deep.as_bytes()), None);
        assert_eq!(heard(&b"\xff\xfe"[..]), None);
        let endless = stop(&format!("\"{}\"", "a".repeat(INPUT_MAX as usize)));
        assert_eq!(heard(endless.as_bytes()), None);
    }

    #[test]
    fn a_message_without_a_letter_or_a_digit_is_not_kept() {
        for message in ["\u{2014}", "...", "\u{2705}", "** \u{2014} **"] {
            let event = stop(&format!("\"{message}\""));
            assert_eq!(heard(event.as_bytes()), None, "{message}");
        }
        for message in ["\u{00e9}", "42", "\u{597d}"] {
            let event = stop(&format!("\"{message}\""));
            assert!(heard(event.as_bytes()).is_some(), "{message}");
        }
    }

    #[test]
    fn a_text_is_cut_inside_no_character_and_travels_on_one_line() {
        let long = text(&"é".repeat(KEPT_MAX));
        assert_eq!(long.0.len(), KEPT_MAX);
        let odd = text(&format!("a{}", "é".repeat(KEPT_MAX)));
        assert_eq!(odd.0.len(), KEPT_MAX - 1);
        let hostile = text("a\r\n//end\n|b\\n\t\u{1b}[31m\u{0}c\u{9b}");
        assert_eq!(hostile.escaped(), r"a\n//end\n|b\\n\t[31mc");
        assert_eq!(hostile.line(), "//reply|a\\n//end\\n|b\\\\n\\t[31mc\n");
        assert_eq!(Text::read(&hostile.escaped()), Some(hostile.clone()));
        for broken in ["", r"a\", r"a\r", r"\u0041"] {
            assert_eq!(Text::read(broken), None, "{broken}");
        }
        assert!(text(&"\n".repeat(KEPT_MAX)).escaped().len() <= 2 * KEPT_MAX);
        assert_eq!(format!("{:?}", text("private")), "Text(..)");
    }

    #[test]
    fn a_reply_is_kept_only_for_an_armed_tab_and_taken_once() {
        let mut replies = Replies::default();
        replies.said(text("early"), 10);
        assert_eq!(replies.answer(Action::Take, None, true), "");
        assert_eq!(replies.answer(Action::Arm, None, true), "");
        assert_eq!(replies.answer(Action::Take, None, true), "");
        replies.said(text("first"), 10);
        replies.said(text("last"), 11);
        assert_eq!(replies.answer(Action::Take, None, true), "//reply|last\n");
        assert_eq!(replies.answer(Action::Take, None, true), "");
        replies.said(text("next"), 12);
        replies.answer(Action::Off, None, true);
        assert_eq!(replies.answer(Action::Take, None, true), "");
        replies.said(text("unarmed"), 13);
        replies.answer(Action::Arm, None, true);
        assert_eq!(replies.answer(Action::Take, None, true), "");
    }

    #[test]
    fn a_tab_that_no_window_shows_is_not_armed() {
        let mut replies = Replies::default();
        assert_eq!(replies.answer(Action::Arm, None, false), "");
        replies.said(text("unseen"), 10);
        assert_eq!(replies.answer(Action::Take, None, true), "");
        replies.answer(Action::Arm, None, true);
        replies.said(text("seen"), 11);
        replies.answer(Action::Arm, None, false);
        replies.said(text("unseen"), 12);
        assert_eq!(replies.answer(Action::Take, None, true), "");
    }

    #[test]
    fn a_text_much_older_than_the_current_done_is_refused() {
        let mut replies = Replies::default();
        replies.answer(Action::Arm, None, true);
        for (at, since, given) in [
            (10_000, 10_000, true),
            (10_000, 12_000, true),
            (10_000, 12_001, false),
            (15_000, 10_000, true),
        ] {
            replies.said(text("a"), at);
            let taken = replies.answer(Action::Take, Some(since), true);
            assert_eq!(!taken.is_empty(), given, "{at} {since}");
        }
    }
}
