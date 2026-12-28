pub const TAB_PREFIX: &str = "drv";
pub const TITLE_MAX: usize = 64;
const SESSION_NAME_MAX: usize = 32;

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
    fn agents_are_started_by_a_word_of_the_engine() {
        for kind in [TabKind::Claude, TabKind::Opencode, TabKind::Bash] {
            let core_kind = drover_core::names::TabKind::parse(kind.as_str()).unwrap();
            assert_eq!(kind.launch_word(), core_kind.launch_command());
            let batch = kind.launch_word().map(|word| format!("{word}.cmd"));
            assert_eq!(kind.batch_word().map(String::from), batch);
        }
    }
}
