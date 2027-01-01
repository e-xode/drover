use crate::failure::Failure;
use crate::json::{self, Value};
use crate::reply::SAID_COMMAND;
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
const SKILLS_FOLDER: &str = "skills";
const SKILL_FOLDER: &str = "drover-essai";
const PLUGIN_FOLDER: &str = ".claude-plugin";
const PLUGIN_FILE: &str = "plugin.json";
const PLUGIN_DESCRIPTION: &str = "Gives Claude's last reply to Drover, to be spoken";
const PROGRAM_NAMES: [&str; 2] = ["drover-engine", "drover-engine.exe"];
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
    Claude,
    Copilot,
    Grok,
}

pub const AGENTS: [Agent; 3] = [Agent::Claude, Agent::Copilot, Agent::Grok];

impl Agent {
    pub fn as_str(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Copilot => "copilot",
            Agent::Grok => "grok",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        AGENTS.into_iter().find(|agent| agent.as_str() == word)
    }

    fn folder(self) -> &'static str {
        match self {
            Agent::Claude => ".claude",
            Agent::Copilot => ".copilot",
            Agent::Grok => ".grok",
        }
    }

    fn supported(self) -> bool {
        cfg!(not(windows)) || self != Agent::Grok
    }

    fn own_folders(self) -> usize {
        match self {
            Agent::Claude => 2,
            Agent::Copilot | Agent::Grok => 1,
        }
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

fn word_for_sh(program: &str) -> Option<String> {
    if !program.starts_with('/') || program.chars().any(char::is_control) {
        return None;
    }
    Some(plain_for_a_shell(program).map_or_else(
        || format!("'{}'", program.replace('\'', "'\\''")),
        str::to_string,
    ))
}

fn said_by_sh() -> String {
    format!(" {SAID_COMMAND} {QUIET}")
}

pub fn claude_file_on(engine: &str, windows: bool) -> Option<String> {
    let run = if windows {
        let program = json_text(engine)?;
        format!("\"command\": \"{program}\", \"args\": [\"{SAID_COMMAND}\"]")
    } else {
        let command = json_text(&format!("{}{}", word_for_sh(engine)?, said_by_sh()))?;
        format!("\"command\": \"{command}\"")
    };
    Some(format!(
        "{{\n  \"name\": \"drover-essai\",\n  \"description\": \"{PLUGIN_DESCRIPTION}\",\n  \"hooks\": {{\n    \"Stop\": [\n      {{ \"hooks\": [ {{ \"type\": \"command\", {run}, \"async\": true, \"timeout\": {TIMEOUT_SECONDS} }} ] }}\n    ]\n  }}\n}}\n"
    ))
}

pub fn claude_file(engine: &str) -> Option<String> {
    claude_file_on(engine, cfg!(windows))
}

fn member(value: Value, wanted: &str) -> Option<Value> {
    let Value::Object(fields) = value else {
        return None;
    };
    fields
        .into_iter()
        .find_map(|(name, value)| (name == wanted).then_some(value))
}

fn first(value: Value) -> Option<Value> {
    let Value::List(items) = value else {
        return None;
    };
    items.into_iter().next()
}

fn command_of_the_stop_hook(text: &str) -> Option<String> {
    let stop = member(member(json::read(text)?, "hooks")?, "Stop")?;
    let hook = first(member(first(stop)?, "hooks")?)?;
    match member(hook, "command")? {
        Value::Text(command) => Some(command),
        _ => None,
    }
}

fn program_in(command: &str, windows: bool) -> Option<String> {
    if windows {
        return Some(command.to_string());
    }
    let word = command.strip_suffix(&said_by_sh())?;
    let quoted = word
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''));
    Some(quoted.map_or_else(|| word.to_string(), |inner| inner.replace("'\\''", "'")))
}

pub fn is_of_the_speaker_on(text: &str, windows: bool) -> bool {
    let Some(program) =
        command_of_the_stop_hook(text).and_then(|command| program_in(&command, windows))
    else {
        return false;
    };
    let named = program
        .rsplit(['/', '\\'])
        .next()
        .is_some_and(|name| PROGRAM_NAMES.contains(&name));
    named && claude_file_on(&program, windows).as_deref() == Some(text)
}

fn holds_only_our_folder(skill: &Path) -> Result<bool, Failure> {
    let entries = match fs::read_dir(skill) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let ours = entry.file_name() == PLUGIN_FOLDER && entry.file_type()?.is_dir();
        if !ours || fs::read_dir(entry.path())?.next().is_some() {
            return Ok(false);
        }
    }
    Ok(true)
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

fn is_of_drover(agent: Agent, text: &str) -> bool {
    match agent {
        Agent::Claude => is_of_the_speaker_on(text, cfg!(windows)),
        Agent::Copilot | Agent::Grok => is_of_the_reporter(text),
    }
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

    fn skill_folder(&self) -> PathBuf {
        self.folder(Agent::Claude)
            .join(SKILLS_FOLDER)
            .join(SKILL_FOLDER)
    }

    fn file(&self, agent: Agent) -> PathBuf {
        match agent {
            Agent::Claude => self.skill_folder().join(PLUGIN_FOLDER).join(PLUGIN_FILE),
            Agent::Copilot | Agent::Grok => self.folder(agent).join(HOOKS_FOLDER).join(OWN_FILE),
        }
    }

    fn own_file(&self, agent: Agent) -> Option<String> {
        match agent {
            Agent::Claude => claude_file(&self.engine),
            Agent::Copilot => copilot_file(&self.engine),
            Agent::Grok => grok_file(&self.engine),
        }
    }

    fn written(&self, agent: Agent, held: &Held) -> Standing {
        match held {
            Held::Nothing => Standing::Absent,
            Held::Unreadable => Standing::Other,
            Held::Text(text) if Some(text) == self.own_file(agent).as_ref() => Standing::Installed,
            Held::Text(text) if is_of_drover(agent, text) => Standing::Installed,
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
        if agent == Agent::Claude {
            return self.claude_standing();
        }
        Ok(self.written(agent, &held(&self.file(agent))?))
    }

    fn claude_standing(&self) -> Result<Standing, Failure> {
        let skill = self.skill_folder();
        if skill.exists() && !skill.is_dir() {
            return Ok(Standing::Other);
        }
        match held(&self.file(Agent::Claude))? {
            Held::Nothing if !holds_only_our_folder(&skill)? => Ok(Standing::Other),
            held => Ok(self.written(Agent::Claude, &held)),
        }
    }

    fn write_own_file(&self, agent: Agent) -> Result<(), Failure> {
        let text = self.own_file(agent).ok_or(Failure::HookUnsupported)?;
        let file = self.file(agent);
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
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
        for folder in file.ancestors().skip(1).take(agent.own_folders()) {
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
        for agent in AGENTS.into_iter().filter(|agent| agent.supported()) {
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
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file.with_file_name("theirs.json"), "{}\n").unwrap();
            if agent == Agent::Claude {
                assert_eq!(hooks.install(agent), Err(Failure::HookTaken));
                fs::write(&file, hooks.own_file(agent).unwrap()).unwrap();
            }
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

    #[test]
    fn the_claude_plugin_holds_one_stop_hook_that_hands_the_reply_over() {
        let expected = "{\n  \"name\": \"drover-essai\",\n  \"description\": \"Gives Claude's last reply to Drover, to be spoken\",\n  \"hooks\": {\n    \"Stop\": [\n      { \"hooks\": [ { \"type\": \"command\", \"command\": \"/home/dev/.local/share/drover/engine/drover-engine said >/dev/null 2>&1 || :\", \"async\": true, \"timeout\": 5 } ] }\n    ]\n  }\n}\n";
        assert_eq!(claude_file_on(ENGINE, false).as_deref(), Some(expected));
        let windows = claude_file_on(r"C:\Users\dev one\drover-engine.exe", true).unwrap();
        assert!(windows.contains(r#""command": "C:\\Users\\dev one\\drover-engine.exe", "args": ["said"], "async": true, "timeout": 5"#));
        assert!(!windows.contains("/dev/null"));
        assert!(is_of_the_speaker_on(&windows, true));
        assert_eq!(claude_file_on("relative/drover-engine", false), None);
        assert_eq!(claude_file_on("/home/a\nb/drover-engine", false), None);
        assert_eq!(claude_file_on("C:\\a\nb\\drover-engine.exe", true), None);
    }

    #[test]
    fn a_path_with_quotes_and_spaces_reaches_the_shell_as_one_word() {
        for program in [
            "/home/dev one/drover-engine",
            "/home/it's me/drover-engine",
            "/home/dev/$(id)/;&\"x/drover-engine",
        ] {
            let file = claude_file_on(program, false).unwrap();
            assert!(is_of_the_speaker_on(&file, false), "{program}");
            let command = command_of_the_stop_hook(&file).unwrap();
            assert_eq!(program_in(&command, false).as_deref(), Some(program));
            assert!(command.starts_with('\''), "{command}");
            #[cfg(unix)]
            {
                let word = command.strip_suffix(&said_by_sh()).unwrap();
                let said = std::process::Command::new("sh")
                    .args(["-c", &format!("printf %s {word}")])
                    .output()
                    .unwrap();
                assert_eq!(said.stdout, program.as_bytes(), "{program}");
            }
        }
    }

    #[test]
    fn a_plugin_that_is_not_exactly_ours_is_never_taken_for_it() {
        let ours = claude_file_on(ENGINE, false).unwrap();
        assert!(is_of_the_speaker_on(&ours, false));
        for theirs in [
            "{}\n".to_string(),
            "not json".to_string(),
            ours.replace("drover-engine said", "notify said"),
            ours.replace(" said ", " stop "),
            ours.replace("|| :", "|| :; id"),
            ours.replace("\"async\": true", "\"async\": false"),
            ours.replace("\"Stop\": [", "\"SessionStart\": [],\n    \"Stop\": ["),
            format!("{ours} "),
        ] {
            assert!(!is_of_the_speaker_on(&theirs, false), "{theirs}");
        }
    }

    #[test]
    fn a_skill_of_the_user_under_our_name_is_left_alone() {
        let home = with_agents();
        let hooks = hooks(&home);
        let skill = hooks.skill_folder();
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "mine").unwrap();
        assert_eq!(hooks.standing(Agent::Claude), Ok(Standing::Other));
        assert_eq!(hooks.install(Agent::Claude), Err(Failure::HookTaken));
        assert_eq!(hooks.remove(Agent::Claude), Err(Failure::HookTaken));
        assert!(!skill.join(PLUGIN_FOLDER).exists());
        fs::remove_dir_all(&skill).unwrap();
        fs::write(&skill, "mine").unwrap();
        assert_eq!(hooks.install(Agent::Claude), Err(Failure::HookTaken));
        assert_eq!(fs::read_to_string(&skill).unwrap(), "mine");
        fs::remove_file(&skill).unwrap();
        fs::create_dir_all(skill.join(PLUGIN_FOLDER)).unwrap();
        assert_eq!(hooks.install(Agent::Claude), Ok(()));
        assert_eq!(hooks.remove(Agent::Claude), Ok(()));
        assert!(!skill.exists());
        assert!(skill.parent().unwrap().is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn one_file_that_cannot_be_read_does_not_hide_the_others() {
        let home = with_agents();
        let hooks = hooks(&home);
        fs::create_dir_all(hooks.file(Agent::Copilot)).unwrap();
        assert_eq!(
            hooks.perform(Action::Status, None).as_deref(),
            Ok("//hook|claude|absent\n//hook|copilot|other\n//hook|grok|absent\n")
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
        assert_eq!(Agent::parse("codex"), None);
        assert_eq!(Agent::parse("copilot; id"), None);
        assert_eq!(Action::parse("run"), None);
    }
}
