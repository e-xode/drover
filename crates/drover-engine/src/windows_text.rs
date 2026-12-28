const PIPE_WORD: &str = "drover-engine";
const NAMESPACE_MAX: usize = 64;
const DIRECTORY_MAX: usize = 4096;
const AGENTS: [(&str, &str); 3] = [
    ("claude", "claude"),
    ("opencode", "opencode"),
    ("opencode2", "opencode"),
];
const PROGRAM_ENDINGS: [&str; 3] = [".exe", ".cmd", ".bat"];

fn plain(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-' || character == '_'
}

pub fn namespace(value: &str) -> Option<&str> {
    let accepted = !value.is_empty() && value.len() <= NAMESPACE_MAX && value.chars().all(plain);
    accepted.then_some(value)
}

pub fn pipe_leaf(sid: &str, level: &str, generation: &str, namespace: Option<&str>) -> String {
    let own = format!("{PIPE_WORD}-{sid}-{level}-{generation}");
    namespace.map_or(own.clone(), |word| format!("{own}-{word}"))
}

fn on_a_drive(value: &str) -> bool {
    let mut characters = value.chars();
    let letter = characters.next().is_some_and(|c| c.is_ascii_alphabetic());
    let colon = characters.next() == Some(':');
    let rooted = matches!(characters.next(), Some('\\' | '/'));
    letter && colon && rooted
}

pub fn absolute_directory(value: &str) -> bool {
    on_a_drive(value)
        && value.len() <= DIRECTORY_MAX
        && !value.chars().any(|c| c.is_control() || c == '"')
}

pub fn agent_program(file: &str) -> Option<&'static str> {
    let name = file.rsplit(['\\', '/']).next().unwrap_or(file);
    let name = name.to_ascii_lowercase();
    let stem = PROGRAM_ENDINGS
        .iter()
        .find_map(|ending| name.strip_suffix(ending))
        .unwrap_or(&name);
    AGENTS
        .into_iter()
        .find(|(program, _)| *program == stem)
        .map(|(_, agent)| agent)
}

fn option_word(word: &str) -> bool {
    !word.is_empty() && word.chars().all(plain)
}

pub fn command_line(program: &str, words: &[&str]) -> Option<String> {
    if program.is_empty() || program.contains('"') || program.chars().any(char::is_control) {
        return None;
    }
    if !words.iter().all(|word| option_word(word)) {
        return None;
    }
    let mut line = format!("\"{program}\"");
    for word in words {
        line.push(' ');
        line.push_str(word);
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "S-1-5-21-1000-2000-3000-1001";

    #[test]
    fn the_pipe_is_named_after_the_user_the_level_and_the_generation() {
        assert_eq!(
            pipe_leaf(SID, "medium", "2", None),
            "drover-engine-S-1-5-21-1000-2000-3000-1001-medium-2"
        );
        assert_ne!(
            pipe_leaf(SID, "medium", "2", None),
            pipe_leaf(SID, "high", "2", None)
        );
        assert_eq!(
            pipe_leaf(SID, "high", "2", namespace("test-7_a")),
            "drover-engine-S-1-5-21-1000-2000-3000-1001-high-2-test-7_a"
        );
    }

    #[test]
    fn a_namespace_is_one_plain_word() {
        assert_eq!(namespace("run-12_b"), Some("run-12_b"));
        for refused in ["", "a b", r"a\b", "a/b", "..", "é", &"a".repeat(65)] {
            assert_eq!(namespace(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_folder_is_absolute_on_a_drive_and_never_on_a_share() {
        for accepted in [r"C:\Users\dev", "c:/work", r"D:\it's; $(id) & whoami"] {
            assert!(absolute_directory(accepted), "{accepted:?}");
        }
        for refused in [
            "",
            "relative",
            r"C:",
            r"C:relative",
            r"\rooted",
            "/srv/api",
            r"\\",
            r"\\files.example.test\share\project",
            r"\\?\C:\work",
            r"\\.\pipe\drover",
            "C:\\a\u{1b}[31m",
            "C:\\a\nb",
            "C:\\a\" & calc",
        ] {
            assert!(!absolute_directory(refused), "{refused:?}");
        }
        assert!(!absolute_directory(&format!(r"C:\{}", "a".repeat(4096))));
    }

    #[test]
    fn an_agent_is_known_by_the_name_of_its_program_only() {
        assert_eq!(agent_program("claude.exe"), Some("claude"));
        assert_eq!(agent_program(r"C:\Tools\OpenCode.EXE"), Some("opencode"));
        assert_eq!(agent_program("claude.cmd"), Some("claude"));
        assert_eq!(agent_program("opencode2.cmd"), Some("opencode"));
        assert_eq!(agent_program(r"C:\Tools\OpenCode2.exe"), Some("opencode"));
        assert_eq!(agent_program("claude"), Some("claude"));
        for other in [
            "pwsh.exe",
            "node.exe",
            "claude-helper.exe",
            "notclaude.exe",
            "opencode3.exe",
            "",
        ] {
            assert_eq!(agent_program(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_command_line_holds_a_quoted_program_and_plain_words() {
        assert_eq!(
            command_line(r"C:\Program Files\PowerShell\7\pwsh.exe", &["-NoLogo"]),
            Some(r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#.to_string())
        );
        assert_eq!(
            command_line(r"C:\e\drover-engine.exe", &["serve", "2"]),
            Some(r#""C:\e\drover-engine.exe" serve 2"#.to_string())
        );
        assert_eq!(command_line(r#"C:\a" & calc "b.exe"#, &[]), None);
        assert_eq!(command_line(r"C:\a.exe", &["-Command", "calc & id"]), None);
        assert_eq!(command_line(r"C:\a.exe", &[""]), None);
        assert_eq!(command_line("", &[]), None);
    }
}
