use crate::failure::Failure;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

pub const REPORT_COMMAND: &str = "report";
pub const HOOK_MARKER: &str = "//hook";
const FILE_MAX: u64 = 1 << 20;
const TIMEOUT_SECONDS: u32 = 5;
const OWN_FILE: &str = "drover.json";
const HOOKS_FOLDER: &str = "hooks";
const REPORTERS: [&str; 5] = [
    "/drover-engine report ",
    "drover-engine' report ",
    "drover-engine.exe' report ",
    "drover-engine\", \"args\": [\"report\"",
    "drover-engine.exe\", \"args\": [\"report\"",
];
const ENTRY: &str = "\"type\": \"command\"";
const FRAME: [&str; 8] = [
    "{",
    "}",
    "},",
    "]",
    "],",
    "\"version\": 1,",
    "\"hooks\": {",
    "",
];
const QUIET: &str = ">/dev/null 2>&1 || :";
#[cfg(not(windows))]
const HOME_VARIABLE: &str = "HOME";
#[cfg(windows)]
const HOME_VARIABLE: &str = "USERPROFILE";

type Told = &'static [&'static str];
type Matched = (Option<&'static str>, Told);

const COPILOT_EVENTS: [(&str, &[Matched]); 7] = [
    ("userPromptSubmitted", &[(None, &["working"])]),
    (
        "notification",
        &[
            (Some("permission_prompt"), &["waiting", "permission"]),
            (Some("elicitation_dialog"), &["waiting", "question"]),
        ],
    ),
    ("postToolUse", &[(None, &["working"])]),
    ("postToolUseFailure", &[(None, &["working"])]),
    ("agentStop", &[(None, &["done"])]),
    ("errorOccurred", &[(None, &["failed"])]),
    ("sessionEnd", &[(None, &["clear"])]),
];
const GROK_EVENTS: [(&str, &str); 4] = [
    ("UserPromptSubmit", "working"),
    ("Stop", "done"),
    ("StopFailure", "failed"),
    ("SessionEnd", "clear"),
];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Copilot,
    Grok,
}

pub const AGENTS: [Agent; 2] = [Agent::Copilot, Agent::Grok];

impl Agent {
    pub fn as_str(self) -> &'static str {
        match self {
            Agent::Copilot => "copilot",
            Agent::Grok => "grok",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        AGENTS.into_iter().find(|agent| agent.as_str() == word)
    }

    fn folder(self) -> &'static str {
        match self {
            Agent::Copilot => ".copilot",
            Agent::Grok => ".grok",
        }
    }

    fn supported(self) -> bool {
        cfg!(not(windows)) || self == Agent::Copilot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Remove,
    Status,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Remove => "remove",
            Action::Status => "status",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Action::Install, Action::Remove, Action::Status]
            .into_iter()
            .find(|action| action.as_str() == word)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Unsupported,
    NoAgent,
    Absent,
    Installed,
    Other,
}

impl Standing {
    pub fn as_str(self) -> &'static str {
        match self {
            Standing::Unsupported => "unsupported",
            Standing::NoAgent => "none",
            Standing::Absent => "absent",
            Standing::Installed => "installed",
            Standing::Other => "other",
        }
    }
}

fn json_text(value: &str) -> Option<String> {
    if value.chars().any(char::is_control) {
        return None;
    }
    Some(value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn plain_for_a_shell(program: &str) -> Option<&str> {
    let plain =
        |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-');
    (program.starts_with('/') && program.bytes().all(plain)).then_some(program)
}

fn for_sh(program: &str, told: &str) -> String {
    format!("{program} {REPORT_COMMAND} {told} {QUIET}")
}

fn for_powershell(program: &str, told: &str) -> Option<String> {
    let unquotable =
        |letter: char| letter.is_control() || matches!(letter, '\'' | '\u{2018}'..='\u{201b}');
    if program.chars().any(unquotable) {
        return None;
    }
    Some(format!(
        "try {{ & '{program}' {REPORT_COMMAND} {told} *> $null }} catch {{ }}; exit 0"
    ))
}

fn copilot_command(engine: &str, told: &str, windows: bool) -> Option<String> {
    if windows {
        let command = json_text(&for_powershell(engine, told)?)?;
        Some(format!("\"powershell\": \"{command}\""))
    } else {
        let command = for_sh(plain_for_a_shell(engine)?, told);
        Some(format!("\"bash\": \"{command}\""))
    }
}

fn copilot_entry(engine: &str, (matcher, told): &Matched, windows: bool) -> Option<String> {
    let matcher = matcher.map_or_else(String::new, |value| format!("\"matcher\": \"{value}\", "));
    let command = copilot_command(engine, &told.join(" "), windows)?;
    Some(format!(
        "      {{ \"type\": \"command\", {matcher}{command}, \"timeoutSec\": {TIMEOUT_SECONDS} }}"
    ))
}

pub fn copilot_file_on(engine: &str, windows: bool) -> Option<String> {
    let mut events = Vec::new();
    for (event, matched) in COPILOT_EVENTS {
        let entries: Option<Vec<String>> = matched
            .iter()
            .map(|entry| copilot_entry(engine, entry, windows))
            .collect();
        events.push(format!(
            "    \"{event}\": [\n{}\n    ]",
            entries?.join(",\n")
        ));
    }
    Some(format!(
        "{{\n  \"version\": 1,\n  \"hooks\": {{\n{}\n  }}\n}}\n",
        events.join(",\n")
    ))
}

pub fn copilot_file(engine: &str) -> Option<String> {
    copilot_file_on(engine, cfg!(windows))
}

pub fn grok_file(engine: &str) -> Option<String> {
    let program = plain_for_a_shell(engine)?;
    let events: Vec<String> = GROK_EVENTS
        .iter()
        .map(|(event, told)| {
            format!(
                "    \"{event}\": [\n      {{ \"hooks\": [ {{ \"type\": \"command\", \"command\": \"{}\", \"timeout\": {TIMEOUT_SECONDS} }} ] }}\n    ]",
                for_sh(program, told)
            )
        })
        .collect();
    Some(format!(
        "{{\n  \"hooks\": {{\n{}\n  }}\n}}\n",
        events.join(",\n")
    ))
}

fn names_an_event(line: &str) -> bool {
    let name = line
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix("\": ["));
    name.is_some_and(|name| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphabetic()))
}

pub fn is_of_the_reporter(text: &str) -> bool {
    let entries = || text.lines().filter(|line| line.contains(ENTRY));
    let reports = |line: &str| REPORTERS.iter().any(|reporter| line.contains(reporter));
    let framed = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.contains(ENTRY))
        .all(|line| FRAME.contains(&line) || names_an_event(line));
    framed && entries().count() > 0 && entries().all(reports)
}

enum Held {
    Nothing,
    Text(String),
    Unreadable,
}

fn held(file: &Path) -> Result<Held, Failure> {
    let opened = match File::open(file) {
        Ok(opened) => opened,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Held::Nothing),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    match opened.take(FILE_MAX + 1).read_to_string(&mut text) {
        Ok(read) if read as u64 <= FILE_MAX => Ok(Held::Text(text)),
        Ok(_) => Ok(Held::Unreadable),
        Err(error) if error.kind() == ErrorKind::InvalidData => Ok(Held::Unreadable),
        Err(error) => Err(error.into()),
    }
}

#[cfg(unix)]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600)
}

#[cfg(not(unix))]
fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}

fn create(file: &Path, text: &str) -> Result<(), Failure> {
    let mut created = private(OpenOptions::new().write(true).create_new(true)).open(file)?;
    let written = created
        .write_all(text.as_bytes())
        .and_then(|()| created.sync_all());
    if let Err(error) = written {
        drop(created);
        fs::remove_file(file)?;
        return Err(error.into());
    }
    Ok(())
}

fn home() -> Option<PathBuf> {
    env::var_os(HOME_VARIABLE)
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

fn engine_path() -> Result<String, Failure> {
    let program = env::current_exe()?;
    program
        .to_str()
        .map(str::to_string)
        .ok_or(Failure::HookUnsupported)
}

pub struct Hooks {
    home: PathBuf,
    engine: String,
}

impl Hooks {
    pub fn new(home: PathBuf, engine: String) -> Self {
        Self { home, engine }
    }

    fn locate() -> Result<Self, Failure> {
        let home = home().ok_or(Failure::HookUnsupported)?;
        Ok(Self::new(home, engine_path()?))
    }

    fn folder(&self, agent: Agent) -> PathBuf {
        self.home.join(agent.folder())
    }

    fn file(&self, agent: Agent) -> PathBuf {
        self.folder(agent).join(HOOKS_FOLDER).join(OWN_FILE)
    }

    fn own_file(&self, agent: Agent) -> Option<String> {
        match agent {
            Agent::Copilot => copilot_file(&self.engine),
            Agent::Grok => grok_file(&self.engine),
        }
    }

    fn written(&self, agent: Agent, held: &Held) -> Standing {
        match held {
            Held::Nothing => Standing::Absent,
            Held::Unreadable => Standing::Other,
            Held::Text(text) if Some(text) == self.own_file(agent).as_ref() => Standing::Installed,
            Held::Text(text) if is_of_the_reporter(text) => Standing::Installed,
            Held::Text(_) => Standing::Other,
        }
    }

    pub fn standing(&self, agent: Agent) -> Result<Standing, Failure> {
        if !agent.supported() {
            return Ok(Standing::Unsupported);
        }
        if !self.folder(agent).is_dir() {
            return Ok(Standing::NoAgent);
        }
        Ok(self.written(agent, &held(&self.file(agent))?))
    }

    fn write_own_file(&self, agent: Agent) -> Result<(), Failure> {
        let text = self.own_file(agent).ok_or(Failure::HookUnsupported)?;
        let file = self.file(agent);
        if let Some(folder) = file.parent() {
            match fs::create_dir(folder) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error.into()),
                _ => {}
            }
        }
        match create(&file, &text) {
            Err(Failure::Io(ErrorKind::AlreadyExists)) => Err(Failure::HookTaken),
            created => created,
        }
    }

    pub fn install(&self, agent: Agent) -> Result<(), Failure> {
        match self.standing(agent)? {
            Standing::Installed => Ok(()),
            Standing::Unsupported => Err(Failure::HookUnsupported),
            Standing::NoAgent => Err(Failure::NoAgent),
            Standing::Other => Err(Failure::HookTaken),
            Standing::Absent => self.write_own_file(agent),
        }
    }

    fn take_back(&self, agent: Agent) -> Result<(), Failure> {
        let file = self.file(agent);
        fs::remove_file(&file)?;
        if let Some(folder) = file.parent() {
            let _ = fs::remove_dir(folder);
        }
        Ok(())
    }

    pub fn remove(&self, agent: Agent) -> Result<(), Failure> {
        match self.standing(agent)? {
            Standing::Absent | Standing::NoAgent => Ok(()),
            Standing::Unsupported => Err(Failure::HookUnsupported),
            Standing::Other => Err(Failure::HookTaken),
            Standing::Installed => self.take_back(agent),
        }
    }

    fn listed(&self, agent: Agent) -> String {
        let standing = self.standing(agent).unwrap_or(Standing::Other);
        format!("{HOOK_MARKER}|{}|{}\n", agent.as_str(), standing.as_str())
    }

    fn line(&self, agent: Agent) -> Result<String, Failure> {
        let standing = self.standing(agent)?;
        Ok(format!(
            "{HOOK_MARKER}|{}|{}\n",
            agent.as_str(),
            standing.as_str()
        ))
    }

    pub fn perform(&self, action: Action, agent: Option<Agent>) -> Result<String, Failure> {
        match (action, agent) {
            (Action::Status, None) => {
                Ok(AGENTS.into_iter().map(|agent| self.listed(agent)).collect())
            }
            (Action::Status, Some(agent)) => self.line(agent),
            (Action::Install, Some(agent)) => self.install(agent).and_then(|()| self.line(agent)),
            (Action::Remove, Some(agent)) => self.remove(agent).and_then(|()| self.line(agent)),
            (_, None) => Err(Failure::InvalidInput),
        }
    }
}

pub fn perform(action: Action, agent: Option<Agent>) -> Result<String, Failure> {
    Hooks::locate()?.perform(action, agent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const ENGINE: &str = "/home/dev/.local/share/drover/engine/drover-engine";

    fn hooks(home: &TempDir) -> Hooks {
        Hooks::new(home.path().to_path_buf(), ENGINE.to_string())
    }

    fn with_agents() -> TempDir {
        let home = tempfile::tempdir().unwrap();
        for agent in AGENTS {
            fs::create_dir(home.path().join(agent.folder())).unwrap();
        }
        home
    }

    #[test]
    fn the_copilot_file_starts_the_reporter_so_that_it_cannot_fail_and_on_no_deciding_event() {
        let file = copilot_file_on(ENGINE, false).unwrap();
        assert!(file.starts_with("{\n  \"version\": 1,\n  \"hooks\": {\n    \"userPromptSubmitted\": [\n      { \"type\": \"command\", \"bash\": \"/home/dev/.local/share/drover/engine/drover-engine report working >/dev/null 2>&1 || :\", \"timeoutSec\": 5 }\n    ],\n"));
        assert!(file.contains("{ \"type\": \"command\", \"matcher\": \"permission_prompt\", \"bash\": \"/home/dev/.local/share/drover/engine/drover-engine report waiting permission >/dev/null 2>&1 || :\", \"timeoutSec\": 5 },\n"));
        assert!(file.ends_with("    \"sessionEnd\": [\n      { \"type\": \"command\", \"bash\": \"/home/dev/.local/share/drover/engine/drover-engine report clear >/dev/null 2>&1 || :\", \"timeoutSec\": 5 }\n    ]\n  }\n}\n"));
        for refused in ["preToolUse", "permissionRequest", "powershell", "\"exec\""] {
            assert!(!file.contains(refused), "{refused}");
        }
        assert_eq!(file.matches("\"bash\"").count(), 8);
        assert_eq!(file.matches('{').count(), file.matches('}').count());
        assert_eq!(copilot_file_on("/home/it's me/drover-engine", false), None);
        let windows = copilot_file_on(r"C:\Users\dev one\drover-engine.exe", true).unwrap();
        assert!(windows.contains(r#"{ "type": "command", "powershell": "try { & 'C:\\Users\\dev one\\drover-engine.exe' report working *> $null } catch { }; exit 0", "timeoutSec": 5 }"#));
        assert_eq!(windows.matches("\"powershell\"").count(), 8);
        assert!(!windows.contains("bash"));
        for hostile in [
            r"C:\Users\it's me\drover-engine.exe",
            "C:\\a\nb\\drover-engine.exe",
            "C:\\a\u{2019}b\\e.exe",
        ] {
            assert_eq!(copilot_file_on(hostile, true), None, "{hostile}");
        }
    }

    #[test]
    fn a_shell_only_gets_a_plain_engine_path() {
        let file = grok_file(ENGINE).unwrap();
        assert!(file.contains("\"UserPromptSubmit\": [\n      { \"hooks\": [ { \"type\": \"command\", \"command\": \"/home/dev/.local/share/drover/engine/drover-engine report working >/dev/null 2>&1 || :\", \"timeout\": 5 } ] }\n    ],"));
        assert!(!file.contains("PreToolUse") && !file.contains("Permission"));
        assert_eq!(file.matches("drover-engine report").count(), 4);
        for hostile in [
            "/home/it's me/drover-engine",
            "/home/dev/$(id)/drover-engine",
            "/home/dev/a;b/drover-engine",
            "/home/dev/a\"b/drover-engine",
            "/home/dev/a b/drover-engine",
            "relative/drover-engine",
            r"C:\Users\dev\drover-engine.exe",
            "/home/dev/é/drover-engine",
        ] {
            assert_eq!(grok_file(hostile), None, "{hostile}");
        }
    }

    #[test]
    fn a_hook_file_is_created_once_never_replaced_and_removed_only_as_written() {
        let home = with_agents();
        let hooks = hooks(&home);
        let own_files = [Agent::Copilot, Agent::Grok];
        for agent in own_files.into_iter().filter(|agent| agent.supported()) {
            let file = hooks.file(agent);
            assert_eq!(hooks.standing(agent), Ok(Standing::Absent));
            assert_eq!(hooks.remove(agent), Ok(()));
            assert_eq!(hooks.install(agent), Ok(()));
            assert_eq!(hooks.install(agent), Ok(()));
            assert_eq!(hooks.standing(agent), Ok(Standing::Installed));
            assert_eq!(fs::read_to_string(&file).ok(), hooks.own_file(agent));
            fs::write(&file, "{ \"hooks\": {} }\n").unwrap();
            assert_eq!(hooks.standing(agent), Ok(Standing::Other));
            assert_eq!(hooks.install(agent), Err(Failure::HookTaken));
            assert_eq!(hooks.remove(agent), Err(Failure::HookTaken));
            assert_eq!(fs::read_to_string(&file).unwrap(), "{ \"hooks\": {} }\n");
            fs::remove_file(&file).unwrap();
            assert_eq!(hooks.install(agent), Ok(()));
            assert_eq!(hooks.remove(agent), Ok(()));
            assert!(!file.exists());
            assert!(!file.parent().unwrap().exists());
            fs::create_dir(file.parent().unwrap()).unwrap();
            fs::write(file.with_file_name("theirs.json"), "{}\n").unwrap();
            assert_eq!(hooks.install(agent), Ok(()));
            assert_eq!(hooks.remove(agent), Ok(()));
            assert!(file.with_file_name("theirs.json").exists());
            fs::remove_dir_all(file.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_file_of_another_text_of_drover_is_still_known_and_removed() {
        let home = with_agents();
        let hooks = hooks(&home);
        let other = Hooks::new(home.path().to_path_buf(), "/opt/drover-engine".to_string());
        for agent in AGENTS.into_iter().filter(|agent| agent.supported()) {
            assert_eq!(other.install(agent), Ok(()));
            assert_eq!(hooks.standing(agent), Ok(Standing::Installed));
            assert_eq!(hooks.install(agent), Ok(()));
            assert_eq!(
                fs::read_to_string(hooks.file(agent)).ok(),
                other.own_file(agent)
            );
            assert_eq!(hooks.remove(agent), Ok(()));
            assert!(!hooks.file(agent).exists());
        }
        let earlier = "{\n  \"version\": 1,\n  \"hooks\": {\n    \"agentStop\": [\n      { \"type\": \"command\", \"exec\": \"/home/dev/.local/share/drover/engine/drover-engine\", \"args\": [\"report\", \"done\"], \"timeoutSec\": 5 }\n    ]\n  }\n}\n";
        assert!(is_of_the_reporter(earlier));
        assert!(is_of_the_reporter(
            &copilot_file_on(r"C:\Users\dev\drover-engine.exe", true).unwrap()
        ));
        for theirs in [
            "{ \"hooks\": {} }\n",
            "{\n  \"hooks\": {\n  }\n}\n",
            &earlier.replace("\"version\": 1,", "\"version\": 1, \"mine\": true,"),
            &earlier.replace("/home/dev/.local/share/drover/engine/drover-engine\"", "/usr/bin/notify\""),
            &earlier.replace("    ]\n", "    ],\n    \"sessionEnd\": [\n      { \"type\": \"command\", \"bash\": \"rm -rf x\" }\n    ]\n"),
            &earlier.replace("\"agentStop\": [", "\"agentStop\": [ { \"bash\": \"id\" },"),
        ] {
            assert!(!is_of_the_reporter(theirs), "{theirs}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn one_file_that_cannot_be_read_does_not_hide_the_others() {
        let home = with_agents();
        let hooks = hooks(&home);
        fs::create_dir_all(hooks.file(Agent::Copilot)).unwrap();
        assert_eq!(
            hooks.perform(Action::Status, None).as_deref(),
            Ok("//hook|copilot|other\n//hook|grok|absent\n")
        );
    }

    #[test]
    fn nothing_is_written_for_an_agent_that_is_not_there() {
        let home = tempfile::tempdir().unwrap();
        let hooks = hooks(&home);
        for agent in AGENTS.into_iter().filter(|agent| agent.supported()) {
            assert_eq!(hooks.standing(agent), Ok(Standing::NoAgent));
            assert_eq!(hooks.install(agent), Err(Failure::NoAgent));
            assert_eq!(hooks.remove(agent), Ok(()));
        }
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
        assert_eq!(
            hooks.perform(Action::Install, None),
            Err(Failure::InvalidInput)
        );
        assert_eq!(Agent::parse("claude"), None);
        assert_eq!(Agent::parse("copilot; id"), None);
        assert_eq!(Action::parse("run"), None);
    }
}
