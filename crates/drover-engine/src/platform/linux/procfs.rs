use crate::names::agent_named;
use std::fs;
use std::path::PathBuf;

const INTERPRETERS: [&str; 6] = ["node", "bun", "sh", "bash", "python", "python3"];
const VERSIONED_INTERPRETER: &str = "python3.";
const SCRIPT_WORDS: usize = 3;
const REPLACED: &str = " (deleted)";
const OTHER_SHELLS: [&str; 2] = ["dash", "zsh"];

fn interpreter(name: &str) -> bool {
    let versioned = name
        .strip_prefix(VERSIONED_INTERPRETER)
        .is_some_and(|minor| !minor.is_empty() && minor.bytes().all(|byte| byte.is_ascii_digit()));
    INTERPRETERS.contains(&name) || versioned
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

pub fn agent(words: &[&str]) -> Option<&'static str> {
    let first = program(words.first()?);
    let name = if interpreter(first) {
        words
            .iter()
            .skip(1)
            .take(SCRIPT_WORDS)
            .find(|word| !word.is_empty() && !word.starts_with('-'))
            .map_or("", |word| program(word))
    } else {
        first
    };
    agent_named(name)
}

fn words(process: i32) -> Option<Vec<String>> {
    let line = fs::read(format!("/proc/{process}/cmdline")).ok()?;
    let line = String::from_utf8_lossy(&line);
    Some(line.split('\0').map(str::to_string).collect())
}

pub fn program_of(process: i32) -> Option<(PathBuf, Vec<String>)> {
    let executable = PathBuf::from(format!("/proc/{process}/exe"));
    let name = fs::read_link(&executable).ok()?;
    let name = name.file_name()?.to_str()?;
    let name = name.strip_suffix(REPLACED).unwrap_or(name);
    if !interpreter(name) && !OTHER_SHELLS.contains(&name) {
        return Some((executable, Vec::new()));
    }
    let script = words(process)?
        .into_iter()
        .skip(1)
        .take(SCRIPT_WORDS)
        .find(|word| !word.is_empty() && !word.starts_with('-'))?;
    script.starts_with('/').then(|| (executable, vec![script]))
}

pub fn terminal_of(process: i32) -> Option<String> {
    let terminal = fs::read_link(format!("/proc/{process}/fd/0")).ok()?;
    terminal.into_os_string().into_string().ok()
}

pub fn processes() -> impl Iterator<Item = i32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
}

pub fn agent_of(process: i32) -> Option<&'static str> {
    let words = words(process)?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    agent(&words)
}

pub fn directory_of(process: i32) -> Option<String> {
    let directory = fs::read_link(format!("/proc/{process}/cwd")).ok()?;
    directory.into_os_string().into_string().ok()
}

fn group_and_session(process: i32) -> Option<(i32, i32)> {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    let mut fields = stat.rsplit(')').next()?.split_whitespace().skip(2);
    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
}

pub fn group_of(process: i32) -> Option<i32> {
    group_and_session(process).map(|(group, _)| group)
}

pub fn group_lives_in(session: i32, group: i32) -> bool {
    processes().any(|process| group_and_session(process) == Some((group, session)))
}

pub fn printable(text: &str) -> &str {
    text.split(char::is_control).next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_an_agent_is_read_from_a_command_line() {
        let cases: [(&[&str], Option<&str>); 32] = [
            (&["codex", "--model", "not-to-be-read"], Some("codex")),
            (
                &["node", "/usr/lib/node_modules/.bin/copilot"],
                Some("copilot"),
            ),
            (
                &["/usr/bin/python3", "/home/dev/.local/bin/hermes"],
                Some("hermes"),
            ),
            (&["python3.14", "-m", "kimi"], Some("kimi")),
            (&["python", "pi.py"], None),
            (&["python3.x", "/x/hermes"], None),
            (&["python3.", "/x/hermes"], None),
            (&["python2", "/x/hermes"], None),
            (&["ruby", "/x/hermes"], None),
            (&["cursor-agent"], Some("cursor")),
            (&["cursor"], None),
            (&["agent"], None),
            (&["agy"], Some("antigravity")),
            (&["kilocode"], Some("kilo")),
            (&["bun", "/x/omp"], Some("omp")),
            (&["qoder"], Some("qodercli")),
            (&["grok-cli"], None),
            (&["node", "copilot.js"], None),
            (&["vim", "codex"], None),
            (&["/opt/droid/droid", "exec"], Some("droid")),
            (
                &[
                    "node",
                    "/usr/local/bin/opencode",
                    "--token",
                    "not-to-be-read",
                ],
                Some("opencode"),
            ),
            (&["node", "/usr/local/bin/opencode2"], Some("opencode")),
            (&["opencode2", "--continue"], Some("opencode")),
            (&["opencode3"], None),
            (&["mysql", "-pnot-to-be-read"], None),
            (&["/bin/bash", "/tmp/claude"], Some("claude")),
            (&["node", "server.js", "claude"], None),
            (&["node", "--flag", "/x/claude"], Some("claude")),
            (&["claude"], Some("claude")),
            (&["/home/dev/.local/bin/claude", "--resume"], Some("claude")),
            (&["-bash"], None),
            (&[], None),
        ];
        for (words, expected) in cases {
            assert_eq!(agent(words), expected, "{words:?}");
        }
    }

    #[test]
    fn a_folder_name_stops_at_a_control_character() {
        assert_eq!(printable("/srv/a\n//|drv_ghost_bash_1|0"), "/srv/a");
        assert_eq!(printable("/srv/été|2"), "/srv/été|2");
        assert_eq!(printable(""), "");
    }

    #[test]
    fn this_process_is_found_in_its_group_and_session_only() {
        let (group, session) = group_and_session(std::process::id() as i32).unwrap();
        assert!(group_lives_in(session, group));
        assert!(!group_lives_in(session + 1, group));
        assert!(!group_lives_in(session, 0));
    }

    #[test]
    fn this_process_has_a_folder_and_is_no_agent() {
        let own = std::process::id() as i32;
        assert!(directory_of(own).is_some_and(|directory| directory.starts_with('/')));
        assert_eq!(agent_of(own), None);
        assert_eq!(directory_of(i32::MAX), None);
    }
}
