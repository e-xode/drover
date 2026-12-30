use crate::failure::report;
use crate::kept::valid_conversation;
use crate::protocol::directory;
use std::env;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

const ARGUMENTS: [&str; 2] = ["agents", "--json"];
const QUIET_VARIABLE: &str = "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC";
const CONFIG_VARIABLE: &str = "CLAUDE_CONFIG_DIR";
const CONFIG_FOLDER: &str = ".claude";
#[cfg(target_os = "linux")]
const HOME_VARIABLE: &str = "HOME";
#[cfg(windows)]
const HOME_VARIABLE: &str = "USERPROFILE";
const ANSWER_PATIENCE: Duration = Duration::from_secs(3);
const ANSWER_MAX: u64 = 1 << 20;
const DEPTH_MAX: u32 = 16;
const INTERACTIVE: &str = "interactive";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub process: u32,
    pub id: String,
    pub directory: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Value {
    Text(String),
    Number(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
    Other,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn peek(&mut self) -> Option<u8> {
        let rest = &self.text.as_bytes()[self.at..];
        let blank = rest
            .iter()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        self.at += blank;
        self.text.as_bytes().get(self.at).copied()
    }

    fn take(&mut self, wanted: u8) -> Option<()> {
        (self.peek()? == wanted).then(|| self.at += 1)
    }

    fn character(&mut self) -> Option<char> {
        let next = self.text.get(self.at..)?.chars().next()?;
        self.at += next.len_utf8();
        Some(next)
    }

    fn unit(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }

    fn escaped(&mut self) -> Option<char> {
        Some(match self.character()? {
            'b' => '\u{8}',
            'f' => '\u{c}',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let high = self.unit()?;
                if (0xd800..0xdc00).contains(&high) {
                    (self.character()? == '\\' && self.character()? == 'u').then_some(())?;
                    let low = self.unit()?.checked_sub(0xdc00)?;
                    char::from_u32(0x10000 + ((high - 0xd800) << 10) + low)?
                } else {
                    char::from_u32(high)?
                }
            }
            other @ ('"' | '\\' | '/') => other,
            _ => return None,
        })
    }

    fn string(&mut self) -> Option<String> {
        self.take(b'"')?;
        let mut read = String::new();
        loop {
            match self.character()? {
                '"' => return Some(read),
                '\\' => read.push(self.escaped()?),
                other => read.push(other),
            }
        }
    }

    fn word(&mut self) -> Option<Value> {
        let start = self.at;
        let part = |byte: &u8| byte.is_ascii_alphanumeric() || b"+-.".contains(byte);
        self.at += self.text.as_bytes()[start..]
            .iter()
            .take_while(|byte| part(byte))
            .count();
        let word = &self.text[start..self.at];
        if word.starts_with(|first: char| first.is_ascii_digit() || first == '-') {
            Some(Value::Number(word.to_string()))
        } else {
            matches!(word, "true" | "false" | "null").then_some(Value::Other)
        }
    }

    fn sequence(&mut self, end: u8, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.at += 1;
        if self.take(end).is_some() {
            return Some(());
        }
        loop {
            item(self)?;
            if self.take(b',').is_none() {
                return self.take(end);
            }
        }
    }

    fn value(&mut self, depth: u32) -> Option<Value> {
        let deeper = depth.checked_sub(1)?;
        match self.peek()? {
            b'"' => self.string().map(Value::Text),
            b'[' => {
                let mut items = Vec::new();
                self.sequence(b']', |reader| {
                    items.push(reader.value(deeper)?);
                    Some(())
                })?;
                Some(Value::List(items))
            }
            b'{' => {
                let mut fields = Vec::new();
                self.sequence(b'}', |reader| {
                    let name = reader.string()?;
                    reader.take(b':')?;
                    fields.push((name, reader.value(deeper)?));
                    Some(())
                })?;
                Some(Value::Object(fields))
            }
            _ => self.word(),
        }
    }
}

fn conversation(item: Value) -> Option<Conversation> {
    let Value::Object(fields) = item else {
        return None;
    };
    let field = |wanted: &str| {
        fields
            .iter()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value)
    };
    let text = |wanted: &str| match field(wanted) {
        Some(Value::Text(text)) => Some(text.as_str()),
        _ => None,
    };
    let Some(Value::Number(process)) = field("pid") else {
        return None;
    };
    let id = text("sessionId").filter(|id| valid_conversation(id))?;
    if text("kind") != Some(INTERACTIVE) {
        return None;
    }
    Some(Conversation {
        process: process.parse().ok()?,
        id: id.to_string(),
        directory: text("cwd").and_then(|place| directory(place).ok()),
    })
}

pub fn conversations(answer: &str) -> Vec<Conversation> {
    let mut reader = Reader {
        text: answer,
        at: 0,
    };
    match reader.value(DEPTH_MAX) {
        Some(Value::List(items)) => items.into_iter().filter_map(conversation).collect(),
        _ => Vec::new(),
    }
}

#[cfg(target_os = "linux")]
fn command(program: &Path, leading: &[String]) -> Command {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(program);
    if leading.is_empty() {
        command.arg0("claude");
    }
    command.current_dir("/").process_group(0);
    command
}

#[cfg(target_os = "linux")]
fn end_with_its_own(child: &Child) {
    use rustix::io::Errno;
    use rustix::process::{kill_process_group, Pid, Signal};
    match kill_process_group(Pid::from_child(child), Signal::KILL) {
        Ok(()) | Err(Errno::SRCH) => {}
        Err(error) => report(error),
    }
}

#[cfg(windows)]
fn command(program: &Path, _leading: &[String]) -> Command {
    use std::os::windows::process::CommandExt;
    const WITHOUT_A_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(WITHOUT_A_WINDOW);
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command
}

#[cfg(windows)]
fn gathered(child: &Child) -> Option<drover_winsys::Job> {
    use std::os::windows::io::AsHandle;
    drover_winsys::Job::around(child.as_handle())
        .map_err(report)
        .ok()
}

fn answer_of(mut command: Command, still_ours: impl Fn() -> bool) -> Option<String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if !still_ours() {
        return None;
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            report(error);
            return None;
        }
    };
    #[cfg(windows)]
    let _ending = gathered(&child);
    let output = child.stdout.take();
    let (said, heard) = channel();
    let reading = thread::Builder::new().spawn(move || {
        let mut answer = String::new();
        let read = output.map(|output| output.take(ANSWER_MAX).read_to_string(&mut answer));
        if let Some(Ok(_)) = read {
            if said.send(answer).is_err() {
                report("an answer of Claude Code came too late");
            }
        }
    });
    if let Err(error) = &reading {
        report(error);
    }
    let answer = heard.recv_timeout(ANSWER_PATIENCE).ok();
    #[cfg(target_os = "linux")]
    end_with_its_own(&child);
    if let Err(error) = child.kill() {
        if error.kind() != ErrorKind::InvalidInput {
            report(error);
        }
    }
    if let Err(error) = child.wait() {
        report(error);
    }
    answer
}

pub fn ask(program: &Path, leading: &[String], still_ours: impl Fn() -> bool) -> Vec<Conversation> {
    let mut command = command(program, leading);
    command
        .args(leading)
        .args(ARGUMENTS)
        .env(QUIET_VARIABLE, "1");
    answer_of(command, still_ours).map_or_else(Vec::new, |answer| conversations(&answer))
}

fn config_folder() -> Option<PathBuf> {
    env::var_os(CONFIG_VARIABLE)
        .map(PathBuf::from)
        .or_else(|| env::var_os(HOME_VARIABLE).map(|home| Path::new(&home).join(CONFIG_FOLDER)))
}

fn transcript_under(config: &Path, id: &str) -> bool {
    let Ok(projects) = fs::read_dir(config.join("projects")) else {
        return true;
    };
    let file = format!("{id}.jsonl");
    projects
        .filter_map(Result::ok)
        .any(|project| project.path().join(&file).is_file())
}

pub fn has_transcript(id: &str) -> bool {
    valid_conversation(id) && config_folder().is_none_or(|config| transcript_under(&config, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f8a2b1c-3d4e-4f50-9a6b-7c8d9e0f1a2b";

    #[cfg(target_os = "linux")]
    #[test]
    fn only_the_process_the_conversation_and_the_folder_of_a_terminal_session_are_read() {
        let answer = format!(
            r#" [
              {{"pid": 41, "kind": "interactive", "sessionId": "{ID}", "cwd": "/srv/été\/a \"b\" \u00e9\ud83d\ude00",
                "name": "x", "status": "waiting", "startedAt": 1700000000000, "more": {{"deep": [1, -2.5e3, true, null]}}}},
              {{"pid": 42, "kind": "background", "sessionId": "{ID}", "cwd": "/srv"}},
              {{"kind": "interactive", "sessionId": "{ID}", "cwd": "/srv"}},
              {{"pid": 43, "kind": "interactive", "sessionId": "$(id)", "cwd": "/srv"}},
              {{"pid": 44, "kind": "interactive", "sessionId": "{ID}", "cwd": "relative"}},
              "text"
            ] "#
        );
        let read = |process, directory: Option<&str>| Conversation {
            process,
            id: ID.to_string(),
            directory: directory.map(str::to_string),
        };
        assert_eq!(
            conversations(&answer),
            [read(41, Some("/srv/été/a \"b\" é😀")), read(44, None)]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_claude_started_ends_with_its_answer() {
        let folder = tempfile::tempdir().unwrap();
        for (name, end) in [("late", "sleep 31"), ("quick", "echo '[]'")] {
            let started = folder.path().join(name);
            let mut command = command(Path::new("/bin/sh"), &[name.to_string()]);
            command
                .args(["-c", &format!("sleep 31 >&2 & echo $! > \"$0\"; {end}")])
                .arg(&started);
            answer_of(command, || true);
            let grandchild = fs::read_to_string(&started).unwrap();
            let status = format!("/proc/{}/stat", grandchild.trim());
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let gone = || {
                fs::read_to_string(&status)
                    .map_or(true, |stat| stat.contains(") Z ") || stat.contains(") X "))
            };
            let mut ended = gone();
            while !ended && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
                ended = gone();
            }
            assert!(ended, "{name}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_stopped_being_ours_is_not_started() {
        let folder = tempfile::tempdir().unwrap();
        let mark = folder.path().join("started");
        for still_ours in [false, true] {
            let mut command = command(Path::new("/bin/sh"), &[]);
            command.args(["-c", "touch \"$0\"; echo '[]'"]).arg(&mark);
            let answer = answer_of(command, || still_ours);
            assert_eq!(answer.is_some(), still_ours);
            assert_eq!(mark.exists(), still_ours);
        }
    }

    #[test]
    fn an_answer_that_is_not_a_list_holds_nothing() {
        let deep = format!("{}{}", "[".repeat(100), "]".repeat(100));
        for answer in [
            "",
            "[",
            "[{",
            "{\"pid\": 1}",
            "[{\"pid\": 1,}]",
            "[\"\\x\"]",
            "[\"\\ud800\"]",
            "command not found",
            &deep,
        ] {
            assert!(conversations(answer).is_empty(), "{answer:?}");
        }
    }

    #[test]
    fn a_conversation_without_a_transcript_is_not_resumed() {
        let config = tempfile::tempdir().unwrap();
        assert!(transcript_under(config.path(), ID));
        let project = config.path().join("projects").join("-srv-api");
        fs::create_dir_all(&project).unwrap();
        assert!(!transcript_under(config.path(), ID));
        fs::write(project.join(format!("{ID}.jsonl")), "").unwrap();
        assert!(transcript_under(config.path(), ID));
        assert!(!has_transcript("../../etc/passwd"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_that_does_not_answer_is_ended() {
        let started = std::time::Instant::now();
        let mut silent = Command::new("sh");
        silent.args(["-c", "exec sleep 30"]);
        assert_eq!(answer_of(silent, || true), None);
        assert!(started.elapsed() < Duration::from_secs(10));
        let mut answering = Command::new("sh");
        answering.args(["-c", "echo '[]'"]);
        assert_eq!(answer_of(answering, || true).as_deref(), Some("[]\n"));
    }
}
