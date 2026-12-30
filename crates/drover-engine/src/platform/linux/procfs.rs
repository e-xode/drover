use crate::names::agent_named;
use crate::runtime::own_uid;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

const INTERPRETERS: [&str; 6] = ["node", "bun", "sh", "bash", "python", "python3"];
const VERSIONED_INTERPRETER: &str = "python3.";
const SCRIPT_WORDS: usize = 3;
const REPLACED: &str = " (deleted)";
const CONTROLLING_TERMINAL: &str = "/dev/tty";
const OTHER_SHELLS: [&str; 2] = ["dash", "zsh"];
const NAMESPACES: [&str; 3] = ["mnt", "pid", "user"];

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

fn namespace(process: &str, kind: &str) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{process}/ns/{kind}")).ok()
}

#[derive(PartialEq, Eq)]
struct Standing {
    account: u32,
    namespaces: [PathBuf; 3],
}

fn only_account(status: &str) -> Option<u32> {
    let held = status.lines().find_map(|line| line.strip_prefix("Uid:"))?;
    let held: Vec<u32> = held
        .split_whitespace()
        .map(|account| account.parse().ok())
        .collect::<Option<_>>()?;
    let [real, effective, saved, files] = held[..] else {
        return None;
    };
    [effective, saved, files]
        .iter()
        .all(|account| *account == real)
        .then_some(real)
}

fn standing(process: &str) -> Option<Standing> {
    let [mount, processes, users] = NAMESPACES.map(|kind| namespace(process, kind));
    let status = fs::read_to_string(format!("/proc/{process}/status")).ok()?;
    Some(Standing {
        account: only_account(&status)?,
        namespaces: [mount?, processes?, users?],
    })
}

fn stands_with(theirs: Option<Standing>, own: Option<Standing>) -> bool {
    theirs.is_some() && theirs == own
}

pub fn ours(process: i32) -> bool {
    let own = standing("self").filter(|own| own.account == own_uid());
    stands_with(standing(&process.to_string()), own)
}

pub fn program_of(process: i32) -> Option<(PathBuf, Vec<String>)> {
    if !ours(process) {
        return None;
    }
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

pub fn device_of(terminal: &str) -> Option<u64> {
    fs::metadata(terminal).ok().map(|metadata| metadata.rdev())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub ended: bool,
    pub group: i32,
    pub session: i32,
    pub terminal: u64,
    pub front: i32,
}

pub fn place_of(process: i32) -> Option<Place> {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    let mut fields = stat.rsplit(')').next()?.split_whitespace();
    let ended = matches!(fields.next()?, "Z" | "X");
    let mut fields = fields.skip(1);
    let group = fields.next()?.parse().ok()?;
    let session = fields.next()?.parse().ok()?;
    let terminal = fields.next()?.parse::<i32>().ok()?;
    Some(Place {
        ended,
        group,
        session,
        terminal: u64::from(terminal.cast_unsigned()),
        front: fields.next()?.parse().ok()?,
    })
}

pub fn group_of(process: i32) -> Option<i32> {
    place_of(process).map(|place| place.group)
}

pub fn group_lives_in(session: i32, group: i32) -> bool {
    processes().any(|process| {
        place_of(process).is_some_and(|place| (place.group, place.session) == (group, session))
    })
}

fn reads(process: i32, terminals: [Option<u64>; 2]) -> bool {
    match fs::metadata(format!("/proc/{process}/fd/0")) {
        Ok(input) => terminals.contains(&Some(input.rdev())),
        Err(error) => error.kind() != ErrorKind::NotFound,
    }
}

pub fn input_is_taken(shell: i32, terminal: &str) -> bool {
    let terminals = [device_of(terminal), device_of(CONTROLLING_TERMINAL)];
    processes()
        .filter(|process| *process != shell)
        .any(|process| {
            place_of(process)
                .is_some_and(|place| !place.ended && (place.group, place.session) == (shell, shell))
                && reads(process, terminals)
        })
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
        let Place { group, session, .. } = place_of(std::process::id() as i32).unwrap();
        assert!(group_lives_in(session, group));
        assert!(!group_lives_in(session + 1, group));
        assert!(!group_lives_in(session, 0));
    }

    #[test]
    fn a_program_of_another_account_is_never_run() {
        use std::os::unix::process::CommandExt;
        const NOBODY: u32 = 65534;
        let mut own = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        assert!(ours(own.id() as i32));
        assert!(program_of(own.id() as i32).is_some());
        own.kill().unwrap();
        own.wait().unwrap();
        if own_uid() != 0 {
            eprintln!("skipped: another account is only borrowed by root");
            return;
        }
        let mut other = std::process::Command::new("sleep")
            .arg("30")
            .uid(NOBODY)
            .gid(NOBODY)
            .spawn()
            .unwrap();
        let process = other.id() as i32;
        assert!(!ours(process));
        assert_eq!(program_of(process), None);
        other.kill().unwrap();
        other.wait().unwrap();
    }

    #[test]
    fn a_program_is_of_an_account_only_when_all_its_identifiers_are() {
        let status = |held: &str| format!("Name:\tsleep\nUid:\t{held}\nGid:\t7\t7\t7\t7\n");
        assert_eq!(only_account(&status("1000\t1000\t1000\t1000")), Some(1000));
        for held in [
            "1000\t0\t0\t0",
            "0\t1000\t1000\t1000",
            "1000\t1000\t0\t1000",
            "1000\t1000\t1000\t0",
            "1000",
            "",
        ] {
            assert_eq!(only_account(&status(held)), None, "{held:?}");
        }
        assert_eq!(only_account("Name:\tsleep\n"), None);
    }

    #[test]
    fn only_the_same_account_in_the_same_namespaces_stands_with_the_engine() {
        let own = || standing("self");
        assert!(stands_with(own(), own()));
        let mut stranger = own().unwrap();
        stranger.account += 1;
        assert!(!stands_with(Some(stranger), own()));
        for namespace in 0..NAMESPACES.len() {
            let mut contained = own().unwrap();
            contained.namespaces[namespace] = PathBuf::from("elsewhere:[1]");
            assert!(!stands_with(Some(contained), own()), "{namespace}");
        }
        assert!(!stands_with(None, None));
    }

    #[test]
    fn this_process_has_a_folder_and_is_no_agent() {
        let own = std::process::id() as i32;
        assert!(directory_of(own).is_some_and(|directory| directory.starts_with('/')));
        assert_eq!(agent_of(own), None);
        assert_eq!(directory_of(i32::MAX), None);
    }
}
