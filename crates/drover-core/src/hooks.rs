use crate::ask::Reply;
use serde::{Deserialize, Serialize};

pub const MARKER: &str = "//hook";
pub const NO_ENGINE_MARKER: &str = "__drover_hooks_no_engine";
pub const REFUSAL: &str = "drover-engine: ";
const UNKNOWN_WORDS: [&str; 2] = ["usage", "protocol"];
const REFUSALS: [&str; 3] = ["hook_taken", "no_agent", "hook_unsupported"];
const FAILED: &str = "failed";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookAgent {
    Copilot,
    Grok,
    Kimi,
}

pub const HOOK_AGENTS: [HookAgent; 3] = [HookAgent::Copilot, HookAgent::Grok, HookAgent::Kimi];

impl HookAgent {
    pub fn as_str(self) -> &'static str {
        match self {
            HookAgent::Copilot => "copilot",
            HookAgent::Grok => "grok",
            HookAgent::Kimi => "kimi",
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            HookAgent::Copilot => "~/.copilot/hooks/drover.json",
            HookAgent::Grok => "~/.grok/hooks/drover.json",
            HookAgent::Kimi => "~/.kimi-code/config.toml",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        HOOK_AGENTS.into_iter().find(|agent| agent.as_str() == word)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookAction {
    Install,
    Remove,
}

impl HookAction {
    pub fn as_str(self) -> &'static str {
        match self {
            HookAction::Install => "install",
            HookAction::Remove => "remove",
        }
    }
}

pub type HookChange = Option<(HookAction, HookAgent)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HookStanding {
    Unsupported,
    None,
    Absent,
    Installed,
    Other,
}

impl HookStanding {
    fn parse(word: &str) -> Option<Self> {
        match word {
            "unsupported" => Some(HookStanding::Unsupported),
            "none" => Some(HookStanding::None),
            "absent" => Some(HookStanding::Absent),
            "installed" => Some(HookStanding::Installed),
            "other" => Some(HookStanding::Other),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hook {
    pub agent: HookAgent,
    pub standing: HookStanding,
    pub file: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HooksEngine {
    Ready,
    Outdated,
    Absent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hooks {
    pub engine: HooksEngine,
    pub refused: Option<&'static str>,
    pub hooks: Vec<Hook>,
}

pub fn told(replies: &[Reply]) -> String {
    let lines = replies.iter().map(|reply| match reply {
        Ok(body) => body.clone(),
        Err(code) => format!("{REFUSAL}{code}\n"),
    });
    lines.collect()
}

fn read_hook(line: &str) -> Option<Hook> {
    let fields: Vec<&str> = line.strip_prefix(MARKER)?.split('|').collect();
    let ["", agent, standing] = fields[..] else {
        return None;
    };
    let agent = HookAgent::parse(agent)?;
    Some(Hook {
        agent,
        standing: HookStanding::parse(standing)?,
        file: agent.file(),
    })
}

fn refusal(code: &str) -> &'static str {
    REFUSALS
        .into_iter()
        .find(|known| *known == code)
        .unwrap_or(FAILED)
}

pub fn read(output: &str) -> Hooks {
    let lines = || output.lines().map(str::trim_end);
    let mut hooks: Vec<Hook> = Vec::new();
    for hook in lines().filter_map(read_hook) {
        hooks.retain(|known| known.agent != hook.agent);
        hooks.push(hook);
    }
    hooks.sort_by_key(|hook| HOOK_AGENTS.iter().position(|agent| *agent == hook.agent));
    let codes: Vec<&str> = lines()
        .filter_map(|line| line.strip_prefix(REFUSAL))
        .collect();
    let unknown = codes.iter().any(|code| UNKNOWN_WORDS.contains(code));
    let engine = if lines().any(|line| line == NO_ENGINE_MARKER) {
        HooksEngine::Absent
    } else if unknown {
        HooksEngine::Outdated
    } else {
        HooksEngine::Ready
    };
    let refused = codes
        .iter()
        .find(|code| !UNKNOWN_WORDS.contains(code))
        .map(|code| refusal(code))
        .or(hooks.is_empty().then_some(FAILED));
    Hooks {
        engine,
        refused: refused.filter(|_| engine == HooksEngine::Ready),
        hooks: if engine == HooksEngine::Ready {
            hooks
        } else {
            Vec::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = "//hook|copilot|installed\n//hook|grok|none\n//hook|kimi|absent\n";

    #[test]
    fn hooks_are_read_from_the_lines_of_the_engine_and_nothing_else() {
        let read_all = read(LISTED);
        assert_eq!(read_all.engine, HooksEngine::Ready);
        assert_eq!(read_all.refused, None);
        let standings: Vec<_> = read_all.hooks.iter().map(|hook| hook.standing).collect();
        assert_eq!(
            standings,
            [
                HookStanding::Installed,
                HookStanding::None,
                HookStanding::Absent
            ]
        );
        assert_eq!(read_all.hooks[0].file, "~/.copilot/hooks/drover.json");
        let hostile = "//hook|copilot|installed|more\n//hook|claude|installed\n//hook|grok|rooted\n//hook|kimi|other\n //hook|grok|installed\n";
        let read_some = read(hostile);
        assert_eq!(read_some.hooks.len(), 1);
        assert_eq!(read_some.hooks[0].agent, HookAgent::Kimi);
        let written = serde_json::to_string(&read_all).unwrap();
        assert!(written.starts_with(r#"{"engine":"ready","refused":null,"hooks":[{"agent":"copilot","standing":"installed","file":"~/.copilot/hooks/drover.json"},"#));
    }

    #[test]
    fn a_change_that_is_refused_keeps_the_list_and_says_why() {
        let taken = read(&format!("drover-engine: hook_taken\n{LISTED}"));
        assert_eq!(taken.refused, Some("hook_taken"));
        assert_eq!(taken.hooks.len(), 3);
        let after = read(&format!("//hook|kimi|installed\n{LISTED}"));
        assert_eq!(after.hooks[2].standing, HookStanding::Absent);
        let odd = read(&format!("drover-engine: io: $(id)\n{LISTED}"));
        assert_eq!(odd.refused, Some("failed"));
        let replies = [Err("no_agent".to_string()), Ok(LISTED.to_string())];
        assert_eq!(read(&told(&replies)).refused, Some("no_agent"));
    }

    #[test]
    fn an_engine_that_does_not_know_hooks_or_is_not_there_is_told_apart() {
        for old in [
            "drover-engine: usage\ndrover-engine: usage\n",
            "drover-engine: protocol\n",
        ] {
            let read_old = read(old);
            assert_eq!(read_old.engine, HooksEngine::Outdated, "{old:?}");
            assert!(read_old.hooks.is_empty() && read_old.refused.is_none());
        }
        for unreadable in ["", "drover-engine: io: PermissionDenied\n"] {
            let failed = read(unreadable);
            assert_eq!(failed.engine, HooksEngine::Ready, "{unreadable:?}");
            assert_eq!(failed.refused, Some("failed"));
        }
        let none = read("__drover_hooks_no_engine\n");
        assert_eq!(none.engine, HooksEngine::Absent);
        let asked = told(&[Err("protocol".to_string()), Err("protocol".to_string())]);
        assert_eq!(read(&asked).engine, HooksEngine::Outdated);
    }
}
