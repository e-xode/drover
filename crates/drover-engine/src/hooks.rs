use crate::failure::Failure;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process;

pub const REPORT_COMMAND: &str = "report";
pub const HOOK_MARKER: &str = "//hook";
const FILE_MAX: u64 = 1 << 20;
const TIMEOUT_SECONDS: u32 = 5;
const OWN_FILE: &str = "drover.json";
const HOOKS_FOLDER: &str = "hooks";
const KIMI_FILE: &str = "config.toml";
const KIMI_MARK: &str = "# drover:";
const KIMI_BEGIN: &str = "# drover: hooks written by Drover, which removes them (begin)";
const KIMI_JOINED: &str =
    "# drover: hooks written by Drover, which removes them (begin, after an unfinished line)";
const KIMI_END: &str = "# drover: end";
const KIMI_KEY: &str = "hooks";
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

fn copilot_entry(program: &str, (matcher, told): &Matched) -> String {
    let matcher = matcher.map_or_else(String::new, |value| format!("\"matcher\": \"{value}\", "));
    let words: String = told.iter().map(|word| format!(", \"{word}\"")).collect();
    format!(
        "      {{ \"type\": \"command\", {matcher}\"exec\": \"{program}\", \"args\": [\"{REPORT_COMMAND}\"{words}], \"timeoutSec\": {TIMEOUT_SECONDS} }}"
    )
}

pub fn copilot_file(engine: &str) -> Option<String> {
    let program = json_text(engine)?;
    let events: Vec<String> = COPILOT_EVENTS
        .iter()
        .map(|(event, matched)| {
            let entries: Vec<String> = matched
                .iter()
                .map(|entry| copilot_entry(&program, entry))
                .collect();
            format!("    \"{event}\": [\n{}\n    ]", entries.join(",\n"))
        })
        .collect();
    Some(format!(
        "{{\n  \"version\": 1,\n  \"hooks\": {{\n{}\n  }}\n}}\n",
        events.join(",\n")
    ))
}

pub fn grok_file(engine: &str) -> Option<String> {
    let program = plain_for_a_shell(engine)?;
    let events: Vec<String> = GROK_EVENTS
        .iter()
        .map(|(event, told)| {
            format!(
                "    \"{event}\": [\n      {{ \"hooks\": [ {{ \"type\": \"command\", \"command\": \"{program} {REPORT_COMMAND} {told}\", \"timeout\": {TIMEOUT_SECONDS} }} ] }}\n    ]"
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
                "[[hooks]]\nevent = \"{event}\"\ncommand = \"{program} {REPORT_COMMAND} {told}\"\ntimeout = {TIMEOUT_SECONDS}\n"
            )
        })
        .collect();
    Some(format!("{begin}\n{entries}{KIMI_END}\n"))
}

fn kimi_joined(engine: &str) -> Option<String> {
    kimi_block(engine, KIMI_JOINED).map(|block| format!("\n{block}"))
}

fn sets_the_key_itself(text: &str) -> bool {
    let ends_the_key = |rest: &str| {
        let rest = rest.trim_start();
        rest.starts_with('=') || rest.starts_with('.') || rest.starts_with(']')
    };
    text.lines().any(|line| {
        let line = line.trim_start();
        let named = line.strip_prefix('[').unwrap_or(line).trim_start();
        let bare = named.strip_prefix(KIMI_KEY);
        let quoted = ["\"hooks\"", "'hooks'"]
            .into_iter()
            .find_map(|key| named.strip_prefix(key));
        !line.starts_with("[[") && bare.or(quoted).is_some_and(ends_the_key)
    })
}

pub fn kimi_standing(text: &str, engine: &str) -> Standing {
    let written = [kimi_block(engine, KIMI_BEGIN), kimi_joined(engine)];
    if written.iter().flatten().any(|block| text.contains(block)) {
        Standing::Installed
    } else if text.contains(KIMI_MARK) {
        Standing::Other
    } else {
        Standing::Absent
    }
}

pub fn kimi_with(text: &str, engine: &str) -> Option<String> {
    if sets_the_key_itself(text) || text.contains(KIMI_MARK) {
        return None;
    }
    let block = if text.is_empty() || text.ends_with('\n') {
        kimi_block(engine, KIMI_BEGIN)?
    } else {
        kimi_joined(engine)?
    };
    Some(format!("{text}{block}"))
}

pub fn kimi_without(text: &str, engine: &str) -> Option<String> {
    let written = [kimi_joined(engine), kimi_block(engine, KIMI_BEGIN)];
    let block = written
        .into_iter()
        .flatten()
        .find(|block| text.contains(block))?;
    let left = text.replacen(&block, "", 1);
    (!left.contains(KIMI_MARK)).then_some(left)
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

fn replace(file: &Path, text: &str) -> Result<(), Failure> {
    let metadata = fs::symlink_metadata(file)?;
    if !metadata.is_file() {
        return Err(Failure::HookTaken);
    }
    let incoming = file.with_extension(format!("drover-{}", process::id()));
    create(&incoming, text)?;
    let moved = fs::set_permissions(&incoming, metadata.permissions())
        .and_then(|()| fs::rename(&incoming, file));
    if let Err(error) = moved {
        fs::remove_file(&incoming)?;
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
            (Agent::Kimi, Held::Text(text)) => kimi_standing(text, &self.engine),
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
                replace(&file, &with)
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
        replace(&file, &without)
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
    fn the_copilot_file_starts_the_reporter_without_a_shell_and_on_no_deciding_event() {
        let file = copilot_file(ENGINE).unwrap();
        assert!(file.starts_with("{\n  \"version\": 1,\n  \"hooks\": {\n    \"userPromptSubmitted\": [\n      { \"type\": \"command\", \"exec\": \"/home/dev/.local/share/drover/engine/drover-engine\", \"args\": [\"report\", \"working\"], \"timeoutSec\": 5 }\n    ],\n"));
        assert!(file.contains("{ \"type\": \"command\", \"matcher\": \"permission_prompt\", \"exec\": \"/home/dev/.local/share/drover/engine/drover-engine\", \"args\": [\"report\", \"waiting\", \"permission\"], \"timeoutSec\": 5 },\n"));
        assert!(file.ends_with("    \"sessionEnd\": [\n      { \"type\": \"command\", \"exec\": \"/home/dev/.local/share/drover/engine/drover-engine\", \"args\": [\"report\", \"clear\"], \"timeoutSec\": 5 }\n    ]\n  }\n}\n"));
        for refused in [
            "preToolUse",
            "permissionRequest",
            "bash",
            "powershell",
            "\"command\":",
        ] {
            assert!(!file.contains(refused), "{refused}");
        }
        assert_eq!(file.matches("\"exec\"").count(), 8);
        assert_eq!(file.matches('{').count(), file.matches('}').count());
        let windows = copilot_file(r#"C:\Users\it's "me"\drover-engine.exe"#).unwrap();
        assert!(windows.contains(r#""exec": "C:\\Users\\it's \"me\"\\drover-engine.exe", "args""#));
        assert_eq!(copilot_file("/home/dev\n/drover-engine"), None);
    }

    #[test]
    fn a_shell_only_gets_a_plain_engine_path() {
        let file = grok_file(ENGINE).unwrap();
        assert!(file.contains("\"UserPromptSubmit\": [\n      { \"hooks\": [ { \"type\": \"command\", \"command\": \"/home/dev/.local/share/drover/engine/drover-engine report working\", \"timeout\": 5 } ] }\n    ],"));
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
            assert_eq!(kimi_standing(&with, ENGINE), Standing::Installed);
            assert_eq!(kimi_with(&with, ENGINE), None);
            assert_eq!(kimi_without(&with, ENGINE).as_deref(), Some(kept));
            assert_eq!(with.matches("[[hooks]]").count(), 7);
        }
        let with = kimi_with(KEPT, ENGINE).unwrap();
        assert!(with.contains("[[hooks]]\nevent = \"PermissionRequest\"\ncommand = \"/home/dev/.local/share/drover/engine/drover-engine report waiting permission\"\ntimeout = 5\n"));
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
        assert_eq!(kimi_standing(KEPT, ENGINE), Standing::Absent);
        assert_eq!(kimi_without(KEPT, ENGINE), None);
    }

    #[test]
    fn a_kimi_file_that_drover_cannot_extend_or_did_not_write_is_left_alone() {
        for theirs in [
            "hooks = []\n",
            "[hooks]\nx = 1\n",
            "[ hooks.before ]\nx = 1\n",
            "hooks.before = 1\n",
            "\"hooks\" = []\n",
            "['hooks']\n",
            "  hooks=[{ event = \"Stop\", command = \"x\" }]\n",
            "# drover: something else\n",
        ] {
            assert_eq!(kimi_with(theirs, ENGINE), None, "{theirs}");
        }
        let elsewhere = kimi_with(KEPT, "/opt/other/drover-engine").unwrap();
        assert_eq!(kimi_standing(&elsewhere, ENGINE), Standing::Other);
        assert_eq!(kimi_with(&elsewhere, ENGINE), None);
        assert_eq!(kimi_without(&elsewhere, ENGINE), None);
        let theirs = "[[hooks]]\nevent = \"Stop\"\ncommand = \"notify-send done\"\n";
        let with = kimi_with(theirs, ENGINE).unwrap();
        assert_eq!(kimi_without(&with, ENGINE).as_deref(), Some(theirs));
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
