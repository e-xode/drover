use crate::failure::Failure;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use toml::de::DeTable;

pub const REPORT_COMMAND: &str = "report";
pub const HOOK_MARKER: &str = "//hook";
const FILE_MAX: u64 = 1 << 20;
const TIMEOUT_SECONDS: u32 = 5;
const OWN_FILE: &str = "drover.json";
const HOOKS_FOLDER: &str = "hooks";
const KIMI_FILE: &str = "config.toml";
const KIMI_BEGIN: &str = "# drover: hooks written by Drover, which removes them (begin)";
const KIMI_JOINED: &str =
    "# drover: hooks written by Drover, which removes them (begin, after an unfinished line)";
const KIMI_END: &str = "# drover: end";
const KIMI_KEY: &str = "hooks";
const KIMI_COMMAND: &str = "command";
const KIMI_TABLES: &str = "[[hooks]]";
const ENGINE_NAME: &str = "/drover-engine";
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
const KIMI_EVENTS: [(&str, &str); 7] = [
    ("TurnStarted", "working"),
    ("PermissionRequest", "waiting permission"),
    ("PermissionResult", "working"),
    ("Stop", "done"),
    ("StopFailure", "failed"),
    ("Interrupt", "clear"),
    ("SessionEnd", "clear"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Copilot,
    Grok,
    Kimi,
}

pub const AGENTS: [Agent; 3] = [Agent::Copilot, Agent::Grok, Agent::Kimi];

impl Agent {
    pub fn as_str(self) -> &'static str {
        match self {
            Agent::Copilot => "copilot",
            Agent::Grok => "grok",
            Agent::Kimi => "kimi",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        AGENTS.into_iter().find(|agent| agent.as_str() == word)
    }

    fn folder(self) -> &'static str {
        match self {
            Agent::Copilot => ".copilot",
            Agent::Grok => ".grok",
            Agent::Kimi => ".kimi-code",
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

fn kimi_block(engine: &str, begin: &str) -> Option<String> {
    let program = plain_for_a_shell(engine)?;
    let entries: String = KIMI_EVENTS
        .iter()
        .map(|(event, told)| {
            format!(
                "{KIMI_TABLES}\nevent = \"{event}\"\n{KIMI_COMMAND} = \"{}\"\ntimeout = {TIMEOUT_SECONDS}\n",
                for_sh(program, told)
            )
        })
        .collect();
    Some(format!("{begin}\n{entries}{KIMI_END}\n"))
}

fn kimi_joined(engine: &str) -> Option<String> {
    kimi_block(engine, KIMI_JOINED).map(|block| format!("\n{block}"))
}

fn is_the_reporter(command: &str) -> bool {
    let mut words = command.split(' ');
    let program = words.next().unwrap_or_default();
    program.ends_with(ENGINE_NAME) && words.next() == Some(REPORT_COMMAND)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct KimiHooks {
    ours: usize,
    theirs: usize,
}

fn kimi_hooks(text: &str) -> Option<KimiHooks> {
    let parsed = DeTable::parse(text).ok()?;
    let mut found = KimiHooks::default();
    let Some(hooks) = parsed.get_ref().get(KIMI_KEY) else {
        return Some(found);
    };
    for entry in hooks.get_ref().as_array()?.iter() {
        let command = entry
            .get_ref()
            .as_table()
            .and_then(|entry| entry.get(KIMI_COMMAND))
            .and_then(|command| command.get_ref().as_str());
        if command.is_some_and(is_the_reporter) {
            found.ours += 1;
        } else {
            found.theirs += 1;
        }
    }
    Some(found)
}

pub fn kimi_standing(text: &str) -> Standing {
    match kimi_hooks(text) {
        None => Standing::Other,
        Some(found) if found.ours > 0 => Standing::Installed,
        Some(_) => Standing::Absent,
    }
}

pub fn kimi_with(text: &str, engine: &str) -> Option<String> {
    let before = kimi_hooks(text).filter(|found| found.ours == 0)?;
    let block = if text.is_empty() || text.ends_with('\n') {
        kimi_block(engine, KIMI_BEGIN)?
    } else {
        kimi_joined(engine)?
    };
    let with = format!("{text}{block}");
    let wanted = KimiHooks {
        ours: KIMI_EVENTS.len(),
        theirs: before.theirs,
    };
    (kimi_hooks(&with) == Some(wanted)).then_some(with)
}

fn written_command(line: &str) -> Option<&str> {
    let value = line.trim().strip_prefix(KIMI_COMMAND)?.trim_start();
    let quoted = value.strip_prefix('=')?.trim();
    quoted.strip_prefix('"')?.strip_suffix('"')
}

fn belongs_to_a_table(line: &str) -> bool {
    let line = line.trim();
    !line.is_empty() && !line.starts_with('[') && !line.starts_with('#')
}

fn without_the_tables(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut kept = String::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at].trim();
        let mut end = at + 1;
        if line == KIMI_TABLES {
            while end < lines.len() && belongs_to_a_table(lines[end]) {
                end += 1;
            }
        }
        let table = &lines[at..end];
        let ours = table
            .iter()
            .any(|line| written_command(line).is_some_and(is_the_reporter));
        let mark = [KIMI_BEGIN, KIMI_JOINED, KIMI_END].contains(&line);
        if !ours && !mark {
            kept.extend(table.iter().copied());
        }
        at = end;
    }
    kept
}

fn without_the_block(text: &str, engine: &str) -> Option<String> {
    let written = [kimi_joined(engine), kimi_block(engine, KIMI_BEGIN)];
    let block = written
        .into_iter()
        .flatten()
        .find(|block| text.contains(block))?;
    Some(text.replacen(&block, "", 1))
}

pub fn kimi_without(text: &str, engine: &str) -> Option<String> {
    let before = kimi_hooks(text).filter(|found| found.ours > 0)?;
    let wanted = Some(KimiHooks {
        ours: 0,
        theirs: before.theirs,
    });
    let exact = without_the_block(text, engine).filter(|left| kimi_hooks(left) == wanted);
    let by_command = || Some(without_the_tables(text)).filter(|left| kimi_hooks(left) == wanted);
    exact.or_else(by_command)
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

fn still_holds(file: &Path, before: &str) -> Result<bool, Failure> {
    Ok(matches!(held(file)?, Held::Text(now) if now == before))
}

fn replace(file: &Path, before: &str, text: &str) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(file)?;
    if !metadata.is_file() {
        return Err(Failure::HookTaken);
    }
    let incoming = file.with_extension(format!("drover-{}", process::id()));
    create(&incoming, text)?;
    let moved = fs::set_permissions(&incoming, metadata.permissions())
        .map_err(Failure::from)
        .and_then(|()| still_holds(file, before))
        .and_then(|same| {
            if same {
                Ok(())
            } else {
                Err(Failure::HookTaken)
            }
        })
        .and_then(|()| Ok(fs::rename(&incoming, file)?));
    if moved.is_err() {
        fs::remove_file(&incoming)?;
    }
    moved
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
        match agent {
            Agent::Kimi => self.folder(agent).join(KIMI_FILE),
            _ => self.folder(agent).join(HOOKS_FOLDER).join(OWN_FILE),
        }
    }

    fn own_file(&self, agent: Agent) -> Option<String> {
        match agent {
            Agent::Copilot => copilot_file(&self.engine),
            Agent::Grok => grok_file(&self.engine),
            Agent::Kimi => None,
        }
    }

    fn written(&self, agent: Agent, held: &Held) -> Standing {
        match (agent, held) {
            (_, Held::Nothing) => Standing::Absent,
            (_, Held::Unreadable) => Standing::Other,
            (Agent::Kimi, Held::Text(text)) => kimi_standing(text),
            (_, Held::Text(text)) if Some(text) == self.own_file(agent).as_ref() => {
                Standing::Installed
            }
            (_, Held::Text(_)) => Standing::Other,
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

    fn write_kimi(&self) -> Result<(), Failure> {
        let file = self.file(Agent::Kimi);
        match held(&file)? {
            Held::Unreadable => Err(Failure::HookTaken),
            Held::Nothing => {
                let block = kimi_block(&self.engine, KIMI_BEGIN).ok_or(Failure::HookUnsupported)?;
                create(&file, &block)
            }
            Held::Text(text) => {
                plain_for_a_shell(&self.engine).ok_or(Failure::HookUnsupported)?;
                let with = kimi_with(&text, &self.engine).ok_or(Failure::HookTaken)?;
                replace(&file, &text, &with)
            }
        }
    }

    pub fn install(&self, agent: Agent) -> Result<(), Failure> {
        match self.standing(agent)? {
            Standing::Installed => Ok(()),
            Standing::Unsupported => Err(Failure::HookUnsupported),
            Standing::NoAgent => Err(Failure::NoAgent),
            Standing::Other => Err(Failure::HookTaken),
            Standing::Absent if agent == Agent::Kimi => self.write_kimi(),
            Standing::Absent => self.write_own_file(agent),
        }
    }

    fn remove_kimi(&self) -> Result<(), Failure> {
        let file = self.file(Agent::Kimi);
        let Held::Text(text) = held(&file)? else {
            return Err(Failure::HookTaken);
        };
        let without = kimi_without(&text, &self.engine).ok_or(Failure::HookTaken)?;
        replace(&file, &text, &without)
    }

    pub fn remove(&self, agent: Agent) -> Result<(), Failure> {
        match self.standing(agent)? {
            Standing::Absent | Standing::NoAgent => Ok(()),
            Standing::Unsupported => Err(Failure::HookUnsupported),
            Standing::Other => Err(Failure::HookTaken),
            Standing::Installed if agent == Agent::Kimi => self.remove_kimi(),
            Standing::Installed => Ok(fs::remove_file(self.file(agent))?),
        }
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
            (Action::Status, None) => AGENTS.into_iter().map(|agent| self.line(agent)).collect(),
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
    const KEPT: &str = "default_model = \"k2\"\n\n[providers.moon]\napi_key = \"not-to-be-read\"\n";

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
            assert_eq!(kimi_with("", hostile), None, "{hostile}");
        }
    }

    #[test]
    fn the_kimi_block_is_added_after_what_is_there_and_taken_out_exactly() {
        for kept in [KEPT, "", "theme = \"dark\"", "a = 1\n\n\n"] {
            let with = kimi_with(kept, ENGINE).unwrap();
            assert!(with.starts_with(kept));
            assert_eq!(kimi_standing(&with), Standing::Installed);
            assert_eq!(kimi_with(&with, ENGINE), None);
            assert_eq!(kimi_without(&with, ENGINE).as_deref(), Some(kept));
            assert_eq!(with.matches("[[hooks]]").count(), 7);
        }
        let with = kimi_with(KEPT, ENGINE).unwrap();
        assert!(with.contains("[[hooks]]\nevent = \"PermissionRequest\"\ncommand = \"/home/dev/.local/share/drover/engine/drover-engine report waiting permission >/dev/null 2>&1 || :\"\ntimeout = 5\n"));
        assert!(!with.contains("PreToolUse"));
        let fields = with[KEPT.len()..]
            .lines()
            .filter(|line| line.contains(" = "))
            .all(|line| {
                ["event", "command", "timeout"]
                    .iter()
                    .any(|key| line.starts_with(key))
            });
        assert!(fields);
        assert_eq!(kimi_standing(KEPT), Standing::Absent);
        assert_eq!(kimi_without(KEPT, ENGINE), None);
    }

    #[test]
    fn a_kimi_file_that_does_not_parse_or_cannot_be_extended_is_left_alone() {
        for theirs in [
            "hooks = []\n",
            "  hooks=[{ event = \"Stop\", command = \"x\" }]\n",
            "[hooks]\nx = 1\n",
            "[ hooks.before ]\nx = 1\n",
            "hooks.before = 1\n",
            "\"hooks\" = []\n",
            "['hooks']\n",
            "hooks = 3\n",
            "model = \n",
            "[providers\nkey = 1\n",
            "a = 1\na = 2\n",
            "model = \"k2\" trailing\n",
        ] {
            assert_eq!(kimi_with(theirs, ENGINE), None, "{theirs}");
            assert_eq!(
                kimi_without(theirs, ENGINE).filter(|left| left != theirs),
                None
            );
        }
        for broken in [
            "model = \n",
            "[providers\nkey = 1\n",
            "a = 1\na = 2\n",
            "hooks = 3\n",
        ] {
            assert_eq!(kimi_standing(broken), Standing::Other, "{broken}");
        }
        let theirs = "[[hooks]]\nevent = \"Stop\"\ncommand = \"notify-send done\"\n";
        let with = kimi_with(theirs, ENGINE).unwrap();
        assert_eq!(kimi_without(&with, ENGINE).as_deref(), Some(theirs));
        let reporting =
            "[[hooks]]\nevent = \"Stop\"\ncommand = \"/usr/bin/report drover-engine report\"\n";
        assert_eq!(kimi_standing(reporting), Standing::Absent);
    }

    #[test]
    fn the_entries_of_drover_are_known_by_their_command_when_the_marks_are_gone() {
        let theirs = "[[hooks]]\nevent = \"Stop\"\ncommand = \"notify-send done\"\n\n# kept\n[providers.moon]\napi_key = \"not-to-be-read\"\n";
        let with = kimi_with(theirs, ENGINE).unwrap();
        let rewritten: String = with
            .lines()
            .filter(|line| !line.starts_with("# drover:"))
            .map(|line| format!("  {line}\n"))
            .collect();
        assert_eq!(kimi_standing(&rewritten), Standing::Installed);
        assert_eq!(kimi_with(&rewritten, ENGINE), None);
        let left = kimi_without(&rewritten, ENGINE).unwrap();
        assert!(!left.contains("drover-engine"));
        assert_eq!(left.matches("[[hooks]]").count(), 1);
        assert!(left.contains("notify-send done") && left.contains("# kept"));
        assert!(left.contains("not-to-be-read"));
        let elsewhere = kimi_with(KEPT, "/opt/other/drover-engine").unwrap();
        assert_eq!(kimi_standing(&elsewhere), Standing::Installed);
        assert_eq!(kimi_with(&elsewhere, ENGINE), None);
        assert_eq!(kimi_without(&elsewhere, ENGINE).as_deref(), Some(KEPT));
        let partly = with.replacen(
            "[[hooks]]\nevent = \"TurnStarted\"",
            "[[hooks]]\nevent = \"Other\"",
            1,
        );
        assert_eq!(kimi_without(&partly, ENGINE).as_deref(), Some(theirs));
        let inline = "hooks = [{ event = \"Stop\", command = \"/x/drover-engine report done\" }]\n";
        assert_eq!(kimi_standing(inline), Standing::Installed);
        assert_eq!(kimi_without(inline, ENGINE), None);
    }

    #[test]
    fn a_kimi_file_that_changed_since_it_was_read_is_not_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("config.toml");
        fs::write(&file, "a = 2\n").unwrap();
        assert_eq!(
            replace(&file, "a = 1\n", "a = 1\nb = 1\n"),
            Err(Failure::HookTaken)
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "a = 2\n");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        assert_eq!(replace(&file, "a = 2\n", "a = 2\nb = 1\n"), Ok(()));
        assert_eq!(fs::read_to_string(&file).unwrap(), "a = 2\nb = 1\n");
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
        }
        let other = Hooks::new(home.path().to_path_buf(), "/opt/drover-engine".to_string());
        assert_eq!(hooks.install(Agent::Copilot), Ok(()));
        assert_eq!(other.standing(Agent::Copilot), Ok(Standing::Other));
        assert_eq!(other.remove(Agent::Copilot), Err(Failure::HookTaken));
    }

    #[cfg(unix)]
    #[test]
    fn the_kimi_file_keeps_its_content_its_rights_and_its_secrets() {
        use std::os::unix::fs::PermissionsExt;

        let home = with_agents();
        let hooks = hooks(&home);
        let file = hooks.file(Agent::Kimi);
        assert_eq!(hooks.install(Agent::Kimi), Ok(()));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(hooks.remove(Agent::Kimi), Ok(()));
        assert_eq!(fs::read_to_string(&file).unwrap(), "");
        fs::write(&file, KEPT).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let told = hooks.perform(Action::Install, Some(Agent::Kimi)).unwrap();
        assert_eq!(told, "//hook|kimi|installed\n");
        assert!(fs::read_to_string(&file).unwrap().starts_with(KEPT));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
        let listed = hooks.perform(Action::Status, None).unwrap();
        assert_eq!(
            listed,
            "//hook|copilot|absent\n//hook|grok|absent\n//hook|kimi|installed\n"
        );
        assert!(!listed.contains("not-to-be-read"));
        assert_eq!(
            hooks.perform(Action::Remove, Some(Agent::Kimi)).as_deref(),
            Ok("//hook|kimi|absent\n")
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), KEPT);
        let left: Vec<_> = fs::read_dir(hooks.folder(Agent::Kimi)).unwrap().collect();
        assert_eq!(left.len(), 1);
        fs::write(&file, [0xff, 0xfe]).unwrap();
        assert_eq!(hooks.standing(Agent::Kimi), Ok(Standing::Other));
        assert_eq!(hooks.install(Agent::Kimi), Err(Failure::HookTaken));
        assert_eq!(fs::read(&file).unwrap(), [0xff, 0xfe]);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_kimi_file_is_not_replaced() {
        let home = with_agents();
        let hooks = hooks(&home);
        let real = home.path().join("dotfiles.toml");
        fs::write(&real, KEPT).unwrap();
        std::os::unix::fs::symlink(&real, hooks.file(Agent::Kimi)).unwrap();
        assert_eq!(hooks.install(Agent::Kimi), Err(Failure::HookTaken));
        assert_eq!(fs::read_to_string(&real).unwrap(), KEPT);
        assert!(fs::symlink_metadata(hooks.file(Agent::Kimi))
            .unwrap()
            .is_symlink());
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
