use crate::ask::{self, Reply};
use crate::engine_cli::{self, REPLYING};
use crate::error::CoreError;
use crate::hooks::{NO_ENGINE_MARKER, REFUSAL};
use serde::Deserialize;

pub const MARKER: &str = "//reply|";
pub const TEXT_MAX: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplyAction {
    Arm,
    Take,
    Off,
}

impl ReplyAction {
    pub fn as_str(self) -> &'static str {
        match self {
            ReplyAction::Arm => "arm",
            ReplyAction::Take => "take",
            ReplyAction::Off => "off",
        }
    }
}

fn unescaped(escaped: &str) -> Option<String> {
    let mut text = String::new();
    let mut characters = escaped.chars();
    while let Some(c) = characters.next() {
        let c = match c {
            '\\' => match characters.next()? {
                '\\' => '\\',
                'n' => '\n',
                't' => '\t',
                _ => return None,
            },
            other if other.is_control() => continue,
            other => other,
        };
        if text.len() + c.len_utf8() > TEXT_MAX {
            break;
        }
        text.push(c);
    }
    (!text.is_empty()).then_some(text)
}

fn told(body: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.trim_end_matches('\r').strip_prefix(MARKER))
        .and_then(unescaped)
}

fn refused(code: &str) -> CoreError {
    match code {
        "usage" => CoreError::ReplyEngine,
        "protocol" => CoreError::ReplyRestart,
        "unknown_tab" | "not_running" => CoreError::ReplyTmux,
        other => ask::refusal(other),
    }
}

fn gives_replies(version: &Reply) -> bool {
    version.as_ref().is_ok_and(|line| {
        engine_cli::read_version(line.trim()).is_ok_and(|version| version >= REPLYING)
    })
}

pub fn answered(version: &Reply, reply: Reply) -> Result<Option<String>, CoreError> {
    if !gives_replies(version) {
        return Err(CoreError::ReplyEngine);
    }
    reply.map(|body| told(&body)).map_err(|code| refused(&code))
}

pub fn read(output: &str) -> Result<Option<String>, CoreError> {
    if let Some(text) = told(output) {
        return Ok(Some(text));
    }
    if output
        .lines()
        .any(|line| line.trim_end() == NO_ENGINE_MARKER)
    {
        return Err(CoreError::ReplyEngine);
    }
    let code = output
        .lines()
        .find_map(|line| line.trim_end().strip_prefix(REFUSAL));
    code.map_or(Ok(None), |code| Err(refused(code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(result: Result<Option<String>, CoreError>) -> &'static str {
        result.map_or_else(|err| err.code(), |_| "")
    }

    fn installed(version: &str) -> Reply {
        Ok(format!("drover-engine {version}\n"))
    }

    fn asked(reply: Reply) -> Result<Option<String>, CoreError> {
        answered(&installed("0.31.1 contract 1"), reply)
    }

    #[test]
    fn a_reply_is_one_line_whatever_it_holds() {
        let body = "//reply|first\\n//end\\n|second\\t\\\\n $(id) drover-engine: usage\n";
        let expected = "first\n//end\n|second\t\\n $(id) drover-engine: usage";
        assert_eq!(read(body).ok().flatten().as_deref(), Some(expected));
        let told = asked(Ok(body.to_string())).ok().flatten();
        assert_eq!(told.as_deref(), Some(expected));
        let noisy = "Welcome\r\n//reply|a\u{1b}[31m\u{9b}b\r\n";
        assert_eq!(read(noisy).ok().flatten().as_deref(), Some("a[31mb"));
        for nothing in ["", "//reply|\n", "//reply|broken\\\n", "//reply|a\\r\n"] {
            assert_eq!(read(nothing).ok(), Some(None), "{nothing:?}");
        }
        let long = format!("//reply|{}\n", "é".repeat(TEXT_MAX));
        assert_eq!(
            read(&long).ok().flatten().map(|text| text.len()),
            Some(TEXT_MAX)
        );
    }

    #[test]
    fn an_older_engine_none_and_a_tab_of_tmux_are_told_apart() {
        assert_eq!(code(asked(Err("usage".into()))), "reply_engine");
        assert_eq!(code(read("drover-engine: usage\n")), "reply_engine");
        assert_eq!(code(read("__drover_hooks_no_engine\n")), "reply_engine");
        for old in ["0.31.0 contract 1", "0.32.0 contract 2"] {
            for reply in [Err("protocol".to_string()), Ok(String::new())] {
                assert_eq!(code(answered(&installed(old), reply)), "reply_engine");
            }
        }
        for unknown in ["unknown_tab", "not_running"] {
            assert_eq!(code(asked(Err(unknown.to_string()))), "reply_tmux");
            assert_eq!(
                code(read(&format!("drover-engine: {unknown}\n"))),
                "reply_tmux"
            );
        }
        assert_eq!(
            code(read("drover-engine: unreachable\n")),
            "engine_unreachable"
        );
        assert_eq!(
            code(read("drover-engine: unsafe_runtime\n")),
            "engine_unsafe"
        );
        assert_eq!(code(asked(Err("not_lowered".into()))), "engine_not_lowered");
    }

    #[test]
    fn a_daemon_older_than_the_installed_engine_asks_for_a_restart() {
        assert_eq!(code(asked(Err("protocol".into()))), "reply_restart");
        assert_eq!(code(read("drover-engine: protocol\n")), "reply_restart");
    }
}
