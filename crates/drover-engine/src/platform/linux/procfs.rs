use std::fs;

const INTERPRETERS: [&str; 4] = ["node", "bun", "sh", "bash"];
const AGENTS: [(&str, &str); 3] = [
    ("claude", "claude"),
    ("opencode", "opencode"),
    ("opencode2", "opencode"),
];
const SCRIPT_WORDS: usize = 3;

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

pub fn agent(words: &[&str]) -> Option<&'static str> {
    let first = program(words.first()?);
    let name = if INTERPRETERS.contains(&first) {
        words
            .iter()
            .skip(1)
            .take(SCRIPT_WORDS)
            .find(|word| !word.is_empty() && !word.starts_with('-'))
            .map_or("", |word| program(word))
    } else {
        first
    };
    AGENTS
        .into_iter()
        .find(|(program, _)| *program == name)
        .map(|(_, agent)| agent)
}

pub fn agent_of(process: i32) -> Option<&'static str> {
    let line = fs::read(format!("/proc/{process}/cmdline")).ok()?;
    let line = String::from_utf8_lossy(&line);
    let words: Vec<&str> = line.split('\0').collect();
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

pub fn group_lives_in(session: i32, group: i32) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .any(|process: i32| group_and_session(process) == Some((group, session)))
}

pub fn printable(text: &str) -> &str {
    text.split(char::is_control).next().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_an_agent_is_read_from_a_command_line() {
        let cases: [(&[&str], Option<&str>); 12] = [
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
