use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TAB_PREFIX: &str = "drv";
pub const TOKEN_VARIABLE: &str = "DROVER_TAB";
const TOKEN_MAX: usize = 64;
pub const TITLE_MAX: usize = 64;
const SESSION_NAME_MAX: usize = 32;
pub const AGENT_WORDS: [(&str, &str); 20] = [
    ("claude", "claude"),
    ("opencode", "opencode"),
    ("opencode2", "opencode"),
    ("codex", "codex"),
    ("copilot", "copilot"),
    ("pi", "pi"),
    ("omp", "omp"),
    ("qwen", "qwen"),
    ("hermes", "hermes"),
    ("kimi", "kimi"),
    ("grok", "grok"),
    ("mastracode", "mastracode"),
    ("kilo", "kilo"),
    ("kilocode", "kilo"),
    ("qodercli", "qodercli"),
    ("qoder", "qodercli"),
    ("droid", "droid"),
    ("devin", "devin"),
    ("cursor-agent", "cursor"),
    ("agy", "antigravity"),
];

pub fn agent_named(word: &str) -> Option<&'static str> {
    AGENT_WORDS
        .into_iter()
        .find(|(command, _)| *command == word)
        .map(|(_, agent)| agent)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Claude,
    Opencode,
    Bash,
}

impl TabKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TabKind::Claude => "claude",
            TabKind::Opencode => "opencode",
            TabKind::Bash => "bash",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [TabKind::Claude, TabKind::Opencode, TabKind::Bash]
            .into_iter()
            .find(|kind| kind.as_str() == value)
    }

    pub fn launch_word(self) -> Option<&'static str> {
        match self {
            TabKind::Claude => Some("claude"),
            TabKind::Opencode => Some("opencode"),
            TabKind::Bash => None,
        }
    }

    pub fn batch_word(self) -> Option<&'static str> {
        match self {
            TabKind::Claude => Some("claude.cmd"),
            TabKind::Opencode => Some("opencode.cmd"),
            TabKind::Bash => None,
        }
    }
}

static TOKENS: AtomicU64 = AtomicU64::new(0);

pub fn new_token() -> String {
    let moment = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let serial = TOKENS.fetch_add(1, Ordering::Relaxed);
    format!("{moment:x}-{:x}-{serial:x}", process::id())
}

pub fn valid_token(value: &str) -> bool {
    let plain = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-');
    !value.is_empty() && value.len() <= TOKEN_MAX && value.bytes().all(plain)
}

pub fn valid_session_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    first_ok && rest_ok && name.len() <= SESSION_NAME_MAX
}

pub fn tab_kind(name: &str) -> Option<TabKind> {
    let parts: Vec<&str> = name.split('_').collect();
    let [prefix, session, kind, index] = parts[..] else {
        return None;
    };
    let kind = TabKind::parse(kind)?;
    let number: u32 = index.parse().ok()?;
    let canonical =
        prefix == TAB_PREFIX && valid_session_name(session) && number.to_string() == index;
    canonical.then_some(kind)
}

pub fn valid_title(title: &str) -> Option<String> {
    let title = title.trim();
    let forbidden = |c: char| c.is_control() || c == '|';
    let accepted = title.chars().count() <= TITLE_MAX && !title.chars().any(forbidden);
    accepted.then(|| title.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use drover_core::names as core;

    const NAMES: [&str; 22] = [
        "drv_api_claude_1",
        "drv_web-front_opencode_12",
        "drv_auto--3_bash_4294967295",
        "drv_9lives_bash_1",
        "drv_a_bash_4294967296",
        "drv_a_bash_01",
        "drv_a_bash_+1",
        "drv_a_bash_1_2",
        "drv_a_zsh_1",
        "drv_A_bash_1",
        "drv_-a_bash_1",
        "drv__bash_1",
        "drv_a_bash_",
        "drv_a_bash_1;id",
        "drv_a b_bash_1",
        "drv_a$(id)_bash_1",
        "drv_a'b_bash_1",
        "drv_é_bash_1",
        "main",
        "",
        "DRV_a_bash_1",
        "drv_a_bash_1\n",
    ];

    #[test]
    fn tab_names_follow_the_rules_of_the_core() {
        for name in NAMES {
            let expected = core::parse_tmux_name(name).map(|tab| tab.kind.as_str());
            assert_eq!(tab_kind(name).map(TabKind::as_str), expected, "{name:?}");
        }
        let long = format!("drv_{}_bash_1", "a".repeat(33));
        assert!(tab_kind(&long).is_none());
        assert!(core::parse_tmux_name(&long).is_none());
        assert!(tab_kind(&format!("drv_{}_bash_1", "a".repeat(32))).is_some());
    }

    #[test]
    fn a_tab_of_a_session_with_a_typed_name_is_accepted() {
        let session = core::session_name_for("e-xode.Audio Synth").unwrap();
        let name = format!("drv_{session}_claude_1");
        assert_eq!(tab_kind(&name).map(TabKind::as_str), Some("claude"));
    }

    #[test]
    fn titles_follow_the_rules_of_the_core() {
        let long = "é".repeat(65);
        let full = "é".repeat(64);
        for title in [
            "  l'été #{x}; rm ~  ",
            "",
            "   ",
            "a|b",
            "a\nb",
            "a\tb",
            "a\u{1b}[31m",
            &long,
            &full,
        ] {
            assert_eq!(
                valid_title(title),
                core::valid_title(title).ok(),
                "{title:?}"
            );
        }
    }

    #[test]
    fn the_engine_and_the_core_know_the_same_agents_by_the_same_words() {
        for (word, agent) in AGENT_WORDS {
            let known = core::TabKind::running(word).map(core::TabKind::as_str);
            assert_eq!(known, Some(agent), "{word}");
            assert_eq!(agent_named(word), Some(agent));
        }
        assert_eq!(core::AGENT_COMMANDS.len(), AGENT_WORDS.len());
        for word in [
            "",
            "bash",
            "agent",
            "cursor",
            "antigravity",
            "Claude",
            "claude ",
            "codex2",
            "pi.py",
            "copilot-cli",
            "grok;id",
            "kilo code",
            "opencode3",
        ] {
            assert_eq!(agent_named(word), None, "{word:?}");
            assert_eq!(core::TabKind::running(word), None, "{word:?}");
        }
    }

    #[test]
    fn a_tab_token_is_plain_and_never_given_twice() {
        let (first, second) = (new_token(), new_token());
        assert_ne!(first, second);
        assert!(valid_token(&first) && valid_token(&second));
        for other in [
            "",
            "drv_api_bash_1",
            "a b",
            "a;id",
            "$(id)",
            "A1",
            "a\n",
            "../a",
            &"a".repeat(65),
        ] {
            assert!(!valid_token(other), "{other:?}");
        }
    }

    #[test]
    fn only_three_kinds_name_a_tab() {
        for (_, agent) in AGENT_WORDS {
            let name = format!("drv_api_{agent}_1");
            let named = matches!(agent, "claude" | "opencode");
            assert_eq!(tab_kind(&name).is_some(), named, "{name}");
            assert_eq!(core::parse_tmux_name(&name).is_some(), named, "{name}");
        }
    }

    #[test]
    fn agents_are_started_by_a_word_of_the_engine() {
        for kind in [TabKind::Claude, TabKind::Opencode, TabKind::Bash] {
            let core_kind = drover_core::names::TabKind::parse(kind.as_str()).unwrap();
            assert_eq!(kind.launch_word(), core_kind.launch_command());
            let batch = kind.launch_word().map(|word| format!("{word}.cmd"));
            assert_eq!(kind.batch_word().map(String::from), batch);
        }
    }
}
