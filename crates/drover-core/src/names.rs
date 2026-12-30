use crate::error::CoreError;
use serde::{Deserialize, Serialize};

pub const TMUX_PREFIX: &str = "drv";
const SESSION_NAME_MAX: usize = 32;
const AUTOMATIC_PREFIX: &str = "auto--";
const TYPED_PREFIX: &str = "t--";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabKind {
    Claude,
    Opencode,
    Codex,
    Copilot,
    Pi,
    Omp,
    Qwen,
    Hermes,
    Kimi,
    Grok,
    Mastracode,
    Kilo,
    Qodercli,
    Droid,
    Devin,
    Cursor,
    Antigravity,
    Bash,
}

pub const AGENTS: [TabKind; 17] = [
    TabKind::Claude,
    TabKind::Opencode,
    TabKind::Codex,
    TabKind::Copilot,
    TabKind::Pi,
    TabKind::Omp,
    TabKind::Qwen,
    TabKind::Hermes,
    TabKind::Kimi,
    TabKind::Grok,
    TabKind::Mastracode,
    TabKind::Kilo,
    TabKind::Qodercli,
    TabKind::Droid,
    TabKind::Devin,
    TabKind::Cursor,
    TabKind::Antigravity,
];

pub const AGENT_COMMANDS: [(&str, TabKind); 20] = [
    ("claude", TabKind::Claude),
    ("opencode", TabKind::Opencode),
    ("opencode2", TabKind::Opencode),
    ("codex", TabKind::Codex),
    ("copilot", TabKind::Copilot),
    ("pi", TabKind::Pi),
    ("omp", TabKind::Omp),
    ("qwen", TabKind::Qwen),
    ("hermes", TabKind::Hermes),
    ("kimi", TabKind::Kimi),
    ("grok", TabKind::Grok),
    ("mastracode", TabKind::Mastracode),
    ("kilo", TabKind::Kilo),
    ("kilocode", TabKind::Kilo),
    ("qodercli", TabKind::Qodercli),
    ("qoder", TabKind::Qodercli),
    ("droid", TabKind::Droid),
    ("devin", TabKind::Devin),
    ("cursor-agent", TabKind::Cursor),
    ("agy", TabKind::Antigravity),
];

impl TabKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TabKind::Claude => "claude",
            TabKind::Opencode => "opencode",
            TabKind::Codex => "codex",
            TabKind::Copilot => "copilot",
            TabKind::Pi => "pi",
            TabKind::Omp => "omp",
            TabKind::Qwen => "qwen",
            TabKind::Hermes => "hermes",
            TabKind::Kimi => "kimi",
            TabKind::Grok => "grok",
            TabKind::Mastracode => "mastracode",
            TabKind::Kilo => "kilo",
            TabKind::Qodercli => "qodercli",
            TabKind::Droid => "droid",
            TabKind::Devin => "devin",
            TabKind::Cursor => "cursor",
            TabKind::Antigravity => "antigravity",
            TabKind::Bash => "bash",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "claude" => Some(TabKind::Claude),
            "opencode" => Some(TabKind::Opencode),
            "bash" => Some(TabKind::Bash),
            _ => None,
        }
    }

    pub fn agent(name: &str) -> Option<Self> {
        AGENTS.into_iter().find(|kind| kind.as_str() == name)
    }

    pub fn running(command: &str) -> Option<Self> {
        AGENT_COMMANDS
            .into_iter()
            .find(|(word, _)| *word == command)
            .map(|(_, kind)| kind)
    }

    pub fn launch_command(self) -> Option<&'static str> {
        match self {
            TabKind::Claude => Some("claude"),
            TabKind::Opencode => Some("opencode"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabName {
    pub session: String,
    pub kind: TabKind,
    pub index: u32,
}

pub fn validate_session_name(name: &str) -> Result<(), CoreError> {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .map(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .unwrap_or(false);
    let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if first_ok && rest_ok && name.len() <= SESSION_NAME_MAX {
        Ok(())
    } else {
        Err(CoreError::InvalidName(name.to_string()))
    }
}

fn written(typed: &str) -> String {
    if validate_session_name(typed).is_ok() && !typed.contains("--") {
        return typed.to_string();
    }
    let mut name = TYPED_PREFIX.to_string();
    for character in typed.chars() {
        match character {
            'a'..='z' | '0'..='9' => name.push(character),
            'A'..='Z' => name.extend(['-', character.to_ascii_lowercase()]),
            '-' => name.push_str("--"),
            '.' => name.push_str("-0"),
            ' ' => name.push_str("-1"),
            other => name.push_str(&format!("-9{:x}-", u32::from(other))),
        }
    }
    name
}

pub fn session_name_for(typed: &str) -> Result<String, CoreError> {
    let refused = || CoreError::InvalidName(typed.to_string());
    let typed = valid_title(typed).map_err(|_| refused())?;
    if typed.is_empty() {
        return Err(refused());
    }
    let name = written(&typed);
    validate_session_name(&name).map_err(|_| refused())?;
    Ok(name)
}

pub fn typed_name(name: &str) -> Option<String> {
    let mut rest = name.strip_prefix(TYPED_PREFIX)?.chars();
    let mut typed = String::new();
    while let Some(character) = rest.next() {
        if character != '-' {
            typed.push(character);
            continue;
        }
        typed.push(match rest.next()? {
            '-' => '-',
            '0' => '.',
            '1' => ' ',
            '9' => {
                let code: String = rest.by_ref().take_while(|digit| *digit != '-').collect();
                char::from_u32(u32::from_str_radix(&code, 16).ok()?)?
            }
            letter @ 'a'..='z' => letter.to_ascii_uppercase(),
            _ => return None,
        });
    }
    (session_name_for(&typed).ok()? == name).then_some(typed)
}

pub fn automatic_name(number: u32) -> String {
    format!("{AUTOMATIC_PREFIX}{number}")
}

pub fn automatic_number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix(AUTOMATIC_PREFIX)?;
    digits
        .chars()
        .all(|c| c.is_ascii_digit())
        .then(|| digits.parse().ok())
        .flatten()
}

pub fn tmux_name(session: &str, kind: TabKind, index: u32) -> Result<String, CoreError> {
    validate_session_name(session)?;
    if TabKind::parse(kind.as_str()) != Some(kind) {
        return Err(CoreError::InvalidName(kind.as_str().to_string()));
    }
    Ok(format!("{TMUX_PREFIX}_{session}_{}_{index}", kind.as_str()))
}

pub fn parse_tmux_name(name: &str) -> Option<TabName> {
    let parts: Vec<&str> = name.split('_').collect();
    if parts.len() != 4 || parts[0] != TMUX_PREFIX {
        return None;
    }
    validate_session_name(parts[1]).ok()?;
    let kind = TabKind::parse(parts[2])?;
    let index: u32 = parts[3].parse().ok()?;
    if tmux_name(parts[1], kind, index).ok()?.as_str() != name {
        return None;
    }
    Some(TabName {
        session: parts[1].to_string(),
        kind,
        index,
    })
}

pub fn validate_tmux_name(name: &str) -> Result<TabName, CoreError> {
    parse_tmux_name(name).ok_or_else(|| CoreError::InvalidName(name.to_string()))
}

pub const TITLE_MAX: usize = 64;

pub fn valid_title(title: &str) -> Result<String, CoreError> {
    let title = title.trim();
    let forbidden = |c: char| c.is_control() || c == '|';
    if title.chars().count() > TITLE_MAX || title.chars().any(forbidden) {
        return Err(CoreError::InvalidInput("title".to_string()));
    }
    Ok(title.to_string())
}

pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub fn through_sh(script: &str) -> String {
    let mut quoted = String::from("'");
    for character in script.chars() {
        match character {
            '\'' => quoted.push_str("'\"'\"'"),
            '\\' => quoted.push_str("'\"\\\\\"'"),
            other => quoted.push(other),
        }
    }
    quoted.push('\'');
    format!("/bin/sh -c {quoted}")
}

pub fn quote_directory(directory: &str) -> Result<String, CoreError> {
    if directory.chars().any(|c| c.is_control()) {
        return Err(CoreError::InvalidInput("directory".to_string()));
    }
    if directory == "~" {
        return Ok("\"$HOME\"".to_string());
    }
    if let Some(rest) = directory.strip_prefix("~/") {
        return Ok(format!("\"$HOME\"/{}", sh_quote(rest)));
    }
    Ok(sh_quote(directory))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_known_by_its_exact_command_and_names_no_tab() {
        for (command, kind) in AGENT_COMMANDS {
            assert_eq!(TabKind::running(command), Some(kind));
            assert_eq!(TabKind::agent(kind.as_str()), Some(kind));
            let written = serde_json::to_string(&kind).unwrap();
            assert_eq!(written, format!("\"{}\"", kind.as_str()));
        }
        for kind in AGENTS {
            assert!(AGENT_COMMANDS.iter().any(|(_, known)| *known == kind));
            let named = matches!(kind, TabKind::Claude | TabKind::Opencode);
            assert_eq!(tmux_name("api", kind, 1).is_ok(), named, "{kind:?}");
            assert_eq!(kind.launch_command().is_some(), named, "{kind:?}");
        }
        assert_eq!(TabKind::agent("bash"), None);
        for other in [
            "",
            "bash",
            "agent",
            "cursor",
            "Codex",
            "codex ",
            "codex;id",
            "$(codex)",
            "co'dex",
            "pi.py",
            "claude-code",
            "opencode3",
            "grok\n",
            "kilo code",
            "agy|",
        ] {
            assert_eq!(TabKind::running(other), None, "{other:?}");
        }
        assert!(parse_tmux_name("drv_api_codex_1").is_none());
        assert!(parse_tmux_name("drv_api_copilot_1").is_none());
    }

    #[test]
    fn session_names_accept_lowercase_digits_and_dashes() {
        assert!(validate_session_name("api-2").is_ok());
        assert!(validate_session_name("9lives").is_ok());
    }

    #[test]
    fn session_names_reject_shell_and_separator_characters() {
        for bad in ["", "-api", "Api", "a_b", "a b", "a;b", "a$(id)", "a'b", "é"] {
            assert!(validate_session_name(bad).is_err(), "{bad}");
        }
        assert!(validate_session_name(&"a".repeat(33)).is_err());
    }

    #[test]
    fn a_typed_name_is_written_in_a_session_name_and_read_back() {
        assert_eq!(
            session_name_for("e-xode.audio-synth").unwrap(),
            "t--e--xode-0audio--synth"
        );
        for typed in [
            "e-xode.audio-synth",
            "E-xode.Audio Synth",
            "été",
            "🐑",
            "'; $(id)",
            ".hidden",
            "a--b",
            "t--x",
            "-a",
            "a_b",
        ] {
            let name = session_name_for(typed).unwrap();
            assert!(validate_session_name(&name).is_ok(), "{typed:?} {name}");
            assert!(tmux_name(&name, TabKind::Claude, 1).is_ok());
            assert_eq!(typed_name(&name).as_deref(), Some(typed), "{name}");
        }
        assert_eq!(session_name_for("  Api ").unwrap(), "t---api");
    }

    #[test]
    fn a_plain_name_stays_as_it_is() {
        for plain in ["web-front", "api", "9lives", "a-", "t-x"] {
            assert_eq!(session_name_for(plain).unwrap(), plain);
            assert_eq!(typed_name(plain), None);
        }
        assert_eq!(typed_name("auto--3"), None);
    }

    #[test]
    fn a_name_too_long_once_written_or_unreadable_is_refused_not_shortened() {
        assert_eq!(session_name_for(&"a".repeat(32)).unwrap(), "a".repeat(32));
        assert!(session_name_for(&"a".repeat(33)).is_err());
        let full = format!("A{}", "b".repeat(27));
        assert_eq!(session_name_for(&full).unwrap().len(), 32);
        assert!(session_name_for(&format!("{full}b")).is_err());
        for refused in ["", "  ", "a|b", "a\nb", "a\u{7}b"] {
            assert_eq!(
                session_name_for(refused).unwrap_err().code(),
                "invalid_name",
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_name_drover_did_not_write_is_not_decoded() {
        for other in [
            "t--", "t--api", "t---9zz-", "t---9a-", "t---97c-", "t---9-", "t---941-", "t---a-9",
            "t--a-", "t--a-2", "t---1a", "t---941",
        ] {
            assert_eq!(typed_name(other), None, "{other}");
        }
    }

    #[test]
    fn automatic_names_are_valid_and_recognised() {
        assert_eq!(automatic_name(3), "auto--3");
        assert!(validate_session_name(&automatic_name(3)).is_ok());
        assert_eq!(automatic_number("auto--12"), Some(12));
        for other in ["auto-1", "auto--", "auto--x", "auto--+1", "api"] {
            assert_eq!(automatic_number(other), None, "{other}");
        }
    }

    #[test]
    fn tmux_names_round_trip() {
        let name = tmux_name("web-front", TabKind::Claude, 3).unwrap();
        assert_eq!(name, "drv_web-front_claude_3");
        let parsed = parse_tmux_name(&name).unwrap();
        assert_eq!(parsed.session, "web-front");
        assert_eq!(parsed.kind, TabKind::Claude);
        assert_eq!(parsed.index, 3);
    }

    #[test]
    fn foreign_tmux_sessions_are_ignored() {
        for other in [
            "main",
            "drv_x",
            "drv_a_zsh_1",
            "drv_a_bash_x",
            "drv_a_bash_01",
            "drv_a_bash_1_2",
            "drv_A_bash_1",
        ] {
            assert!(parse_tmux_name(other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_script_is_handed_to_sh_in_words_every_login_shell_reads_alike() {
        assert_eq!(through_sh("echo ok"), "/bin/sh -c 'echo ok'");
        assert_eq!(
            through_sh(r"echo 'a\'"),
            r#"/bin/sh -c 'echo '"'"'a'"\\"''"'"''"#
        );
        let script = r#"printf '%s|' 'it'\''s' "a\\b" 'c\d' '\' "$HOME" 'x;y' '$(id)' '`id`' 'é'"#;
        let wrapped = through_sh(script);
        let quoted = wrapped.strip_prefix("/bin/sh -c ").unwrap();
        let mut inside = false;
        let mut doubled = false;
        for character in quoted.chars() {
            match character {
                '\'' if !doubled => inside = !inside,
                '"' if !inside => doubled = !doubled,
                '\\' => assert!(doubled, "a backslash inside single quotes: {quoted}"),
                _ => {}
            }
        }
        assert!(!inside && !doubled);
    }

    #[cfg(unix)]
    #[test]
    fn sh_runs_the_wrapped_script_as_it_would_run_the_script() {
        use std::process::Command;

        let script = r#"printf '%s|' 'it'\''s' "a\\b" 'c\d' '\' 'x;y' '$(id)' '`id`' 'é' '#{x}'"#;
        let said = |command: &str| {
            let output = Command::new("/bin/sh").arg("-c").arg(command).output();
            String::from_utf8(output.unwrap().stdout).unwrap()
        };
        assert_eq!(said(script), r"it's|a\b|c\d|\|x;y|$(id)|`id`|é|#{x}|");
        assert_eq!(said(&through_sh(script)), said(script));
    }

    #[test]
    fn quoting_neutralises_single_quotes() {
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(
            quote_directory("~/work dir").unwrap(),
            "\"$HOME\"/'work dir'"
        );
        assert_eq!(quote_directory("/srv/$(id)").unwrap(), "'/srv/$(id)'");
        assert!(quote_directory("/a\nb").is_err());
    }
}
