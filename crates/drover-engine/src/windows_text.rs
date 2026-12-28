use crate::names::agent_named;

const PIPE_WORD: &str = "drover-engine";
const NAMESPACE_MAX: usize = 64;
const DIRECTORY_MAX: usize = 4096;
pub const CONSOLE_LIBRARY: &str = "conpty.dll";
pub const CONSOLE_FILES: [(&str, &str); 2] = [
    (
        CONSOLE_LIBRARY,
        "0942fb3251d93a0da10fdb14a67addd841ed884fa2e3198edebcf11a226d6a12",
    ),
    (
        "OpenConsole.exe",
        "df8593637a0609b291633c5652bdf887b3d7375c2e68194f56a6593525744980",
    ),
];
const PROGRAM_ENDINGS: [&str; 3] = [".exe", ".cmd", ".bat"];
const SCRIPT_ENDING: &str = ".ps1";
const BATCH_ENDING: &str = ".cmd";
const LIST_SEPARATOR: char = ';';
const SHIM_RUNTIME: &str = "node";
const SHIM_RUNTIME_PROGRAM: &str = "node.exe";
const USUAL_ENDINGS: &str = ".COM;.EXE;.BAT;.CMD";
const TYPED_WORDS: [&str; 3] = ["claude", "opencode", "opencode2"];
const ALIASES_BEFORE_WORDS: &str = "& { $policy = Get-ExecutionPolicy; \
if ($policy -ne 'Restricted' -and $policy -ne 'AllSigned') { return }; \
foreach ($word in ";
const ALIASES_AFTER_WORDS: &str = ") { \
$found = Get-Command -Name $word -ErrorAction Ignore | Select-Object -First 1; \
if ($null -eq $found -or $found.CommandType -ne 'ExternalScript') { continue }; \
$shim = Get-Item -LiteralPath $found.Path -ErrorAction Ignore; \
if ($null -eq $shim -or $shim.Extension -ne '.ps1') { continue }; \
if ($policy -eq 'AllSigned' -and \
(Get-AuthenticodeSignature -LiteralPath $shim.FullName).Status -eq 'Valid') { continue }; \
$batch = Join-Path -Path $shim.DirectoryName -ChildPath ($shim.BaseName + '.cmd'); \
$runtime = Join-Path -Path $shim.DirectoryName -ChildPath 'node.exe'; \
if ($batch -match '[\\[\\]*?`]') { continue }; \
if (-not (Test-Path -LiteralPath $batch -PathType Leaf)) { continue }; \
if (-not (Test-Path -LiteralPath $runtime -PathType Leaf)) { \
if ($batch -match '[&|<>^%!]') { continue }; \
$size = (Get-Item -LiteralPath $batch).Length; \
if ($size -gt ";
const ALIASES_AFTER_SIZE: &str = ") { continue }; \
$text = Get-Content -LiteralPath $batch -Raw -ErrorAction Ignore; \
if ($text.Length -ne $size) { continue }; \
if ($text -cnotmatch '";
const ALIASES_AFTER_SHAPE: &str = "') { continue }; \
$program = Join-Path -Path $shim.DirectoryName -ChildPath $Matches[1]; \
if (-not (Test-Path -LiteralPath $program -PathType Leaf)) { continue } }; \
Set-Alias -Name $word -Value $batch -Scope Global -Description 'Drover' } }";
pub const SHIM_MAX: u64 = 4096;
const SHIM_OPENING: [&str; 8] = [
    "@ECHO off",
    "GOTO start",
    ":find_dp0",
    "SET dp0=%~dp0",
    "EXIT /b",
    ":start",
    "SETLOCAL",
    "CALL :find_dp0",
];
const SHIM_PROGRAM_START: &str = "\"%dp0%\\";
const SHIM_PROGRAM_ENDING: &str = ".exe";
const SHIM_ARGUMENTS: &str = "%*";
const BATCH_SPECIALS: [char; 7] = ['&', '|', '<', '>', '^', '%', '!'];
const SHAPE_START: &str = r"\A";
const SHAPE_LINE_END: &str = r"\r?\n";
const SHAPE_COMMAND: &str = r"\x22%dp0%\\((?:[A-Za-z0-9_@-][A-Za-z0-9._@-]*\\)*[A-Za-z0-9_@-][A-Za-z0-9._@-]*\.exe)\x22 +%\*(?:\r?\n)*\z";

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
    agent_named(stem)
}

fn searched_folders(path: &str) -> impl Iterator<Item = &str> {
    path.split(LIST_SEPARATOR)
        .map(|folder| folder.trim().trim_matches('"'))
        .filter(|folder| !folder.is_empty())
        .take_while(|folder| on_a_drive(folder))
        .map(|folder| folder.trim_end_matches(['\\', '/']))
}

fn program_endings(extensions: &str) -> impl Iterator<Item = &str> {
    extensions
        .split(LIST_SEPARATOR)
        .map(str::trim)
        .filter(|ending| ending.len() > 1 && ending.starts_with('.'))
}

fn searched_names(name: &str, extensions: &str) -> Vec<String> {
    let with_endings = [SCRIPT_ENDING]
        .into_iter()
        .chain(program_endings(extensions))
        .map(|ending| format!("{name}{ending}"));
    let as_typed = [name.to_string()];
    if name.contains('.') {
        as_typed.into_iter().chain(with_endings).collect()
    } else {
        with_endings.chain(as_typed).collect()
    }
}

pub fn reached_file(
    name: &str,
    path: &str,
    extensions: &str,
    is_file: &impl Fn(&str) -> bool,
) -> Option<String> {
    let names = searched_names(name, extensions);
    searched_folders(path).find_map(|folder| {
        names
            .iter()
            .map(|name| format!("{folder}\\{name}"))
            .find(|file| is_file(file))
    })
}

fn batch_beside(script: &str) -> Option<String> {
    let cut = script.len().checked_sub(SCRIPT_ENDING.len())?;
    let (stem, ending) = (script.get(..cut)?, script.get(cut..)?);
    ending
        .eq_ignore_ascii_case(SCRIPT_ENDING)
        .then(|| format!("{stem}{BATCH_ENDING}"))
}

fn in_folder(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches(['\\', '/']))
}

fn folder_of(file: &str) -> &str {
    file.rsplit_once('\\').map_or("", |(folder, _)| folder)
}

fn runtime_in(directory: &str, extensions: &str, is_file: &impl Fn(&str) -> bool) -> bool {
    let listed = if program_endings(extensions).next().is_some() {
        extensions
    } else {
        USUAL_ENDINGS
    };
    [""].into_iter()
        .chain(program_endings(listed))
        .any(|ending| is_file(&in_folder(directory, &format!("{SHIM_RUNTIME}{ending}"))))
}

fn name_in_a_folder(name: &str) -> bool {
    let named = |character: char| plain(character) || character == '@';
    let mut characters = name.chars();
    characters.next().is_some_and(named) && characters.all(|c| named(c) || c == '.')
}

fn program_under_its_folder(command: &str) -> Option<&str> {
    let (program, rest) = command.strip_prefix(SHIM_PROGRAM_START)?.split_once('"')?;
    let spaces = rest.strip_suffix(SHIM_ARGUMENTS)?;
    let separated = !spaces.is_empty() && spaces.chars().all(|c| c == ' ');
    let named = program.ends_with(SHIM_PROGRAM_ENDING) && program.split('\\').all(name_in_a_folder);
    (separated && named).then_some(program)
}

fn line_of(piece: &str) -> &str {
    piece
        .strip_suffix('\n')
        .map_or(piece, |line| line.strip_suffix('\r').unwrap_or(line))
}

pub fn single_program_of(batch_text: &str) -> Option<&str> {
    let mut lines: Vec<&str> = batch_text.split_inclusive('\n').map(line_of).collect();
    while lines.len() > 1 && lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    let (command, opening) = lines.split_last()?;
    (opening == SHIM_OPENING)
        .then(|| program_under_its_folder(command))
        .flatten()
}

pub struct Files<'a> {
    pub is_file: &'a dyn Fn(&str) -> bool,
    pub text_of: &'a dyn Fn(&str) -> Option<String>,
}

fn batch_runs_one_program_of_its_folder(batch_file: &str, files: &Files<'_>) -> bool {
    let held = |program: &str| (files.is_file)(&in_folder(folder_of(batch_file), program));
    !batch_file.contains(BATCH_SPECIALS)
        && (files.text_of)(batch_file)
            .as_deref()
            .and_then(single_program_of)
            .is_some_and(held)
}

fn runtime_beside(batch_file: &str, files: &Files<'_>) -> bool {
    (files.is_file)(&in_folder(folder_of(batch_file), SHIM_RUNTIME_PROGRAM))
}

fn batch_runs_its_own_runtime(batch_file: &str, search: &Search<'_>, files: &Files<'_>) -> bool {
    let directory = search.directory;
    runtime_beside(batch_file, files)
        || batch_runs_one_program_of_its_folder(batch_file, files)
        || (on_a_drive(directory) && !runtime_in(directory, search.extensions, &files.is_file))
}

pub struct Search<'a> {
    pub path: &'a str,
    pub extensions: &'a str,
    pub directory: &'a str,
}

pub fn word_past_scripts(
    word: &'static str,
    batch: &'static str,
    search: &Search<'_>,
    files: &Files<'_>,
) -> &'static str {
    let (path, extensions) = (search.path, search.extensions);
    let is_file = &files.is_file;
    let beside = reached_file(word, path, extensions, is_file).and_then(|file| batch_beside(&file));
    let typed = beside.filter(|file| {
        reached_file(batch, path, extensions, is_file).as_ref() == Some(file)
            && batch_runs_its_own_runtime(file, search, files)
    });
    if typed.is_some() {
        batch
    } else {
        word
    }
}

fn batch_with_its_own_runtime(script: &str, files: &Files<'_>) -> bool {
    batch_beside(script).is_some_and(|batch| {
        (files.is_file)(&batch)
            && (runtime_beside(&batch, files)
                || batch_runs_one_program_of_its_folder(&batch, files))
    })
}

pub fn words_behind_scripts(path: &str, extensions: &str, files: &Files<'_>) -> Vec<&'static str> {
    TYPED_WORDS
        .into_iter()
        .filter(|word| {
            reached_file(word, path, extensions, &files.is_file)
                .is_some_and(|file| batch_with_its_own_runtime(&file, files))
        })
        .collect()
}

fn shim_shape() -> String {
    let opening: String = SHIM_OPENING
        .iter()
        .flat_map(|line| [*line, SHAPE_LINE_END])
        .collect();
    format!("{SHAPE_START}{opening}{SHAPE_COMMAND}")
}

pub fn session_aliases(words: &[&'static str]) -> Option<String> {
    let known = |word: &&str| TYPED_WORDS.contains(word);
    if words.is_empty() || !words.iter().all(known) {
        return None;
    }
    let quoted: Vec<String> = words.iter().map(|word| format!("'{word}'")).collect();
    Some(format!(
        "{ALIASES_BEFORE_WORDS}{}{ALIASES_AFTER_WORDS}{SHIM_MAX}{ALIASES_AFTER_SIZE}{}{ALIASES_AFTER_SHAPE}",
        quoted.join(","),
        shim_shape()
    ))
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

fn one_quoted_argument(text: &str) -> bool {
    !text.is_empty() && !text.ends_with('\\') && !text.chars().any(|c| c == '"' || c.is_control())
}

pub fn command_line_running(program: &str, words: &[&str], script: &str) -> Option<String> {
    let line = command_line(program, words)?;
    one_quoted_argument(script).then(|| format!("{line} \"{script}\""))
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

    const LISTED_ENDINGS: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS";
    const NODE: &str = r"C:\Program Files\nodejs";
    const TOOLS: &str = r"C:\Users\dev\.local\bin";
    const PROJECT: &str = r"C:\work\project";

    fn typed(word: &'static str, batch: &'static str, path: &str, files: &[&str]) -> &'static str {
        typed_with(word, batch, path, LISTED_ENDINGS, files)
    }

    fn typed_with(
        word: &'static str,
        batch: &'static str,
        path: &str,
        extensions: &str,
        files: &[&str],
    ) -> &'static str {
        typed_in(PROJECT, word, batch, path, extensions, files)
    }

    fn typed_in(
        directory: &str,
        word: &'static str,
        batch: &'static str,
        path: &str,
        extensions: &str,
        files: &[&str],
    ) -> &'static str {
        let search = Search {
            path,
            extensions,
            directory,
        };
        typed_reading(word, batch, &search, files, &[])
    }

    fn typed_reading(
        word: &'static str,
        batch: &'static str,
        search: &Search<'_>,
        files: &[&str],
        texts: &[(&str, &str)],
    ) -> &'static str {
        let is_file = |file: &str| files.iter().any(|held| held.eq_ignore_ascii_case(file));
        let text_of = |file: &str| text_among(texts, file);
        let files = Files {
            is_file: &is_file,
            text_of: &text_of,
        };
        word_past_scripts(word, batch, search, &files)
    }

    fn text_among(texts: &[(&str, &str)], file: &str) -> Option<String> {
        texts
            .iter()
            .find(|(held, _)| held.eq_ignore_ascii_case(file))
            .map(|(_, text)| text.to_string())
    }

    fn shims(folder: &str, word: &str) -> Vec<String> {
        ["", ".cmd", ".ps1"]
            .iter()
            .map(|ending| format!(r"{folder}\{word}{ending}"))
            .collect()
    }

    #[test]
    fn an_agent_installed_as_a_script_is_started_by_the_batch_file_beside_it() {
        for (word, batch) in [("claude", "claude.cmd"), ("opencode", "opencode.cmd")] {
            let held = shims(NODE, word);
            let files: Vec<&str> = held.iter().map(String::as_str).collect();
            let path = format!(r"C:\Windows\system32;{NODE}\;{TOOLS}");
            assert_eq!(typed(word, batch, &path, &files), batch);
            let quoted = format!(r#"C:\Windows; "{NODE}" ;;{TOOLS}"#);
            assert_eq!(typed(word, batch, &quoted, &files), batch);
            assert_eq!(typed_with(word, batch, &path, "", &files), batch);
            assert_eq!(typed_with(word, batch, &path, ".EXE", &files), batch);
            let slashed = shims("C:/Program Files/nodejs", word);
            let files: Vec<&str> = slashed.iter().map(String::as_str).collect();
            assert_eq!(
                typed(word, batch, "C:/Program Files/nodejs/", &files),
                batch
            );
        }
    }

    #[test]
    fn the_plain_word_is_typed_wherever_no_script_would_be_reached() {
        let node = shims(NODE, "claude");
        let program = format!(r"{TOOLS}\claude.exe");
        let both: Vec<&str> = node
            .iter()
            .map(String::as_str)
            .chain([program.as_str()])
            .collect();
        let program_first = format!("{TOOLS};{NODE}");
        assert_eq!(
            typed("claude", "claude.cmd", &program_first, &both),
            "claude"
        );
        let script_first = format!("{NODE};{TOOLS}");
        assert_eq!(
            typed("claude", "claude.cmd", &script_first, &both),
            "claude.cmd"
        );
        assert_eq!(typed("claude", "claude.cmd", &script_first, &[]), "claude");
        assert_eq!(typed("claude", "claude.cmd", "", &both), "claude");
        let alone = format!(r"{NODE}\claude.ps1");
        assert_eq!(
            typed("claude", "claude.cmd", &script_first, &[&alone]),
            "claude"
        );
        let batch_only = format!(r"{NODE}\claude.cmd");
        assert_eq!(
            typed("claude", "claude.cmd", &script_first, &[&batch_only]),
            "claude"
        );
        assert_eq!(
            typed("opencode", "opencode.cmd", &script_first, &both),
            "opencode"
        );
    }

    #[test]
    fn the_batch_file_is_typed_only_when_it_is_the_one_beside_the_script() {
        let node = shims(NODE, "claude");
        let elsewhere = format!(r"{TOOLS}\claude.cmd");
        let files: Vec<&str> = node
            .iter()
            .map(String::as_str)
            .chain([elsewhere.as_str()])
            .collect();
        let path = format!("{TOOLS};{NODE}");
        assert_eq!(typed("claude", "claude.cmd", &path, &files), "claude");
        assert_eq!(
            typed_with("claude", "claude.cmd", &path, ".EXE", &files),
            "claude"
        );
        let same_folder = format!(r"{NODE}\claude.exe");
        let beside: Vec<&str> = node
            .iter()
            .map(String::as_str)
            .chain([same_folder.as_str()])
            .collect();
        assert_eq!(typed("claude", "claude.cmd", NODE, &beside), "claude.cmd");
    }

    #[test]
    fn the_batch_file_is_not_typed_where_it_could_run_a_program_of_the_opened_folder() {
        for (word, batch) in [("claude", "claude.cmd"), ("opencode", "opencode.cmd")] {
            let held = shims(NODE, word);
            let own_runtime = format!(r"{NODE}\node.exe");
            for planted in [
                "node.cmd", "node.exe", "NODE.BAT", "node.com", "node", "node.js",
            ] {
                let planted = format!(r"{PROJECT}\{planted}");
                let files: Vec<&str> = held
                    .iter()
                    .map(String::as_str)
                    .chain([planted.as_str()])
                    .collect();
                assert_eq!(typed(word, batch, NODE, &files), word, "{planted}");
                assert_eq!(
                    typed_with(word, batch, NODE, "", &files) == word,
                    !planted.ends_with(".js"),
                    "{planted}"
                );
                let beside: Vec<&str> = files
                    .iter()
                    .copied()
                    .chain([own_runtime.as_str()])
                    .collect();
                assert_eq!(typed(word, batch, NODE, &beside), batch, "{planted}");
            }
            let files: Vec<&str> = held.iter().map(String::as_str).collect();
            let elsewhere = format!(r"{TOOLS}\node.cmd");
            let unrelated: Vec<&str> = files.iter().copied().chain([elsewhere.as_str()]).collect();
            assert_eq!(typed(word, batch, NODE, &unrelated), batch);
            for unknown in ["", "relative", r"\\files.example.test\work", "C:"] {
                assert_eq!(
                    typed_in(unknown, word, batch, NODE, LISTED_ENDINGS, &files),
                    word,
                    "{unknown:?}"
                );
                assert_eq!(
                    typed_in(
                        unknown,
                        word,
                        batch,
                        NODE,
                        LISTED_ENDINGS,
                        &beside_runtime(&files, &own_runtime)
                    ),
                    batch,
                    "{unknown:?}"
                );
            }
        }
    }

    fn beside_runtime<'a>(files: &[&'a str], runtime: &'a str) -> Vec<&'a str> {
        files.iter().copied().chain([runtime]).collect()
    }

    #[test]
    fn a_search_path_that_is_not_understood_leaves_the_plain_word() {
        let node = shims(NODE, "claude");
        let files: Vec<&str> = node.iter().map(String::as_str).collect();
        for before in [
            ".",
            "relative",
            r"\\files.example.test\tools",
            "%USERPROFILE%",
            "C:",
        ] {
            let path = format!("{before};{NODE}");
            assert_eq!(
                typed("claude", "claude.cmd", &path, &files),
                "claude",
                "{before:?}"
            );
        }
        let after = format!(r"{NODE};\\files.example.test\tools;.");
        assert_eq!(typed("claude", "claude.cmd", &after, &files), "claude.cmd");
    }

    #[test]
    fn nothing_of_the_search_path_reaches_what_is_typed() {
        let hostile = r"C:\a & calc;C:\$(calc);C:\x'; calc; '";
        let held: Vec<String> = hostile
            .split(';')
            .flat_map(|folder| shims(folder, "claude"))
            .collect();
        let files: Vec<&str> = held.iter().map(String::as_str).collect();
        for extensions in ["", LISTED_ENDINGS, ".CMD & calc;.$(calc);;.;x"] {
            let word = typed_with("claude", "claude.cmd", hostile, extensions, &files);
            assert!(["claude", "claude.cmd"].contains(&word), "{word}");
        }
    }

    fn behind_scripts(path: &str, extensions: &str, files: &[&str]) -> Vec<&'static str> {
        behind_scripts_reading(path, extensions, files, &[])
    }

    fn behind_scripts_reading(
        path: &str,
        extensions: &str,
        files: &[&str],
        texts: &[(&str, &str)],
    ) -> Vec<&'static str> {
        let is_file = |file: &str| files.iter().any(|held| held.eq_ignore_ascii_case(file));
        let text_of = |file: &str| text_among(texts, file);
        let files = Files {
            is_file: &is_file,
            text_of: &text_of,
        };
        words_behind_scripts(path, extensions, &files)
    }

    fn installed(folder: &str, words: &[&str]) -> Vec<String> {
        let shims = words.iter().flat_map(|word| shims(folder, word));
        shims.chain([format!(r"{folder}\node.exe")]).collect()
    }

    fn held(files: &[String]) -> Vec<&str> {
        files.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_typed_word_is_aliased_when_a_script_is_reached_with_its_batch_file_and_runtime() {
        let files = installed(NODE, &["claude", "opencode", "opencode2"]);
        let path = format!(r"C:\Windows\system32;{NODE}\;{TOOLS}");
        assert_eq!(
            behind_scripts(&path, LISTED_ENDINGS, &held(&files)),
            ["claude", "opencode", "opencode2"]
        );
        assert_eq!(
            behind_scripts(&path, "", &held(&files)),
            ["claude", "opencode", "opencode2"]
        );
        let one = installed(NODE, &["opencode"]);
        assert_eq!(
            behind_scripts(&path, LISTED_ENDINGS, &held(&one)),
            ["opencode"]
        );
        let odd = r"C:\it's $(calc) & here";
        let odd_files = installed(odd, &["claude"]);
        assert_eq!(
            behind_scripts(odd, LISTED_ENDINGS, &held(&odd_files)),
            ["claude"]
        );
    }

    #[test]
    fn nothing_is_aliased_without_the_runtime_beside_the_batch_file() {
        let files = shims(NODE, "claude");
        let path = format!("{NODE};{TOOLS}");
        let without = held(&files);
        assert!(behind_scripts(&path, LISTED_ENDINGS, &without).is_empty());
        for elsewhere in [
            format!(r"{TOOLS}\node.exe"),
            format!(r"{PROJECT}\node.exe"),
            format!(r"{NODE}\node.cmd"),
            format!(r"{NODE}\node"),
        ] {
            let files: Vec<&str> = without
                .iter()
                .copied()
                .chain([elsewhere.as_str()])
                .collect();
            assert!(
                behind_scripts(&path, LISTED_ENDINGS, &files).is_empty(),
                "{elsewhere}"
            );
        }
    }

    #[test]
    fn nothing_is_aliased_where_no_script_would_be_reached() {
        let files = installed(NODE, &["claude"]);
        let program = format!(r"{TOOLS}\claude.exe");
        let both: Vec<&str> = held(&files).into_iter().chain([program.as_str()]).collect();
        let program_first = format!("{TOOLS};{NODE}");
        assert!(behind_scripts(&program_first, LISTED_ENDINGS, &both).is_empty());
        let script_first = format!("{NODE};{TOOLS}");
        assert_eq!(
            behind_scripts(&script_first, LISTED_ENDINGS, &both),
            ["claude"]
        );
        assert!(behind_scripts("", LISTED_ENDINGS, &both).is_empty());
        assert!(behind_scripts(&script_first, LISTED_ENDINGS, &[]).is_empty());
        let no_batch: Vec<&str> = both
            .iter()
            .copied()
            .filter(|file| !file.ends_with("claude.cmd"))
            .collect();
        assert!(behind_scripts(&script_first, LISTED_ENDINGS, &no_batch).is_empty());
        let no_script: Vec<&str> = both
            .iter()
            .copied()
            .filter(|file| !file.ends_with(".ps1"))
            .collect();
        assert!(behind_scripts(&script_first, LISTED_ENDINGS, &no_script).is_empty());
        for before in [".", "relative", r"\\files.example.test\tools", "C:"] {
            let path = format!("{before};{NODE}");
            assert!(
                behind_scripts(&path, LISTED_ENDINGS, &held(&files)).is_empty(),
                "{before:?}"
            );
        }
    }

    const NPM: &str = r"C:\Users\dev\AppData\Roaming\npm";
    const REAL_SHIMS: [(&str, &str); 3] = [
        (
            "claude",
            r"node_modules\@anthropic-ai\claude-code\bin\claude.exe",
        ),
        ("opencode", r"node_modules\@opencode\cli\bin\opencode.exe"),
        ("opencode", r"node_modules\opencode-ai\bin\opencode.exe"),
    ];
    const NODE_SHIM: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\agent\\cli.js\" %*\r\n";

    fn shim_ending(command: &str) -> String {
        let opening: String = SHIM_OPENING
            .iter()
            .map(|line| format!("{line}\r\n"))
            .collect();
        format!("{opening}{command}")
    }

    fn shim_running(program: &str) -> String {
        shim_ending(&format!("\"%dp0%\\{program}\"   %*\r\n"))
    }

    #[test]
    fn the_batch_file_npm_writes_for_a_program_names_one_program_under_its_folder() {
        for (_, program) in REAL_SHIMS {
            let text = shim_running(program);
            assert_eq!(single_program_of(&text), Some(program));
            assert_eq!(
                single_program_of(&text.replace("\r\n", "\n")),
                Some(program)
            );
            assert_eq!(single_program_of(text.trim_end()), Some(program));
            assert_eq!(single_program_of(&format!("{text}\r\n\n")), Some(program));
        }
        let closest = shim_ending("\"%dp0%\\a.exe\" %*");
        assert_eq!(single_program_of(&closest), Some("a.exe"));
    }

    #[test]
    fn any_other_batch_file_names_no_program() {
        assert_eq!(single_program_of(NODE_SHIM), None);
        for command in [
            "",
            "claude.exe %*",
            "\"claude.exe\" %*",
            "node \"%dp0%\\a.exe\" %*",
            "\"%dp0%\\a.exe\"",
            "\"%dp0%\\a.exe\"%*",
            "\"%dp0%\\a.exe\" %* %*",
            "\"%dp0%\\a.exe\" %* & calc",
            "\"%dp0%\\a.exe\" %* > out.txt",
            "\"%dp0%\\a.exe\" %* | more",
            "\"%dp0%\\a.exe\" & calc %*",
            "\"%dp0%\\a.exe\" calc %*",
            "\"%dp0%\\a.exe\"\t%*",
            "\"%dp0%\\a.exe\" %*\r",
            "\"%dp0%\\a.exe\" %* ",
            " \"%dp0%\\a.exe\" %*",
            "\"%dp0%\\a.exe\" %*\r\ncalc",
            "calc\r\n\"%dp0%\\a.exe\" %*",
            "\r\n\"%dp0%\\a.exe\" %*",
            "\"%dp0%\\..\\a.exe\" %*",
            "\"%dp0%\\b\\..\\..\\a.exe\" %*",
            "\"%dp0%\\.\\a.exe\" %*",
            "\"%dp0%\\.bin\\a.exe\" %*",
            "\"%dp0%\\\\a.exe\" %*",
            "\"%dp0%\\b\\\" %*",
            "\"%dp0%\\.exe\" %*",
            "\"%dp0%\\b/a.exe\" %*",
            "\"%dp0%\\b c\\a.exe\" %*",
            "\"%dp0%\\%TEMP%\\a.exe\" %*",
            "\"%dp0%\\a.exe:b.exe\" %*",
            "\"%dp0%\\a.cmd\" %*",
            "\"%dp0%\\a.EXE\" %*",
            "\"%dp0%\\a.exe.\" %*",
            "\"%dp0%\\a\" %*",
            "\"%dp0%a.exe\" %*",
            "\"%~dp0\\a.exe\" %*",
            "\"C:\\tools\\a.exe\" %*",
            "\"\\\\files.example.test\\tools\\a.exe\" %*",
            "%dp0%\\a.exe %*",
            "'%dp0%\\a.exe' %*",
            "start \"\" \"%dp0%\\a.exe\" %*",
            "call \"%dp0%\\a.exe\" %*",
            "@\"%dp0%\\a.exe\" %*",
        ] {
            let text = shim_ending(command);
            assert_eq!(single_program_of(&text), None, "{command:?}");
        }
        let real = shim_running("a.exe");
        assert_eq!(single_program_of(&real), Some("a.exe"));
        for (written, changed) in [
            ("SET dp0=%~dp0", r"SET dp0=C:\elsewhere\"),
            ("SET dp0=%~dp0", "SET dp0=%~dp0 & calc"),
            ("@ECHO off", "@echo off"),
            ("@ECHO off", "\u{feff}@ECHO off"),
            ("SETLOCAL", "SETLOCAL\r\nnode"),
            ("SETLOCAL\r\n", ""),
            ("GOTO start", "GOTO start\r\n"),
            ("CALL :find_dp0", "CALL find_dp0"),
            ("EXIT /b\r\n", "EXIT /b\r"),
        ] {
            let text = real.replace(written, changed);
            assert_ne!(text, real);
            assert_eq!(single_program_of(&text), None, "{changed:?}");
        }
        assert_eq!(single_program_of("\"%dp0%\\a.exe\" %*"), None);
        assert_eq!(single_program_of(""), None);
    }

    fn npm_install(folder: &str, word: &str, program: &str) -> (Vec<String>, String, String) {
        let files: Vec<String> = shims(folder, word)
            .into_iter()
            .chain([format!(r"{folder}\{program}")])
            .collect();
        (
            files,
            format!(r"{folder}\{word}.cmd"),
            shim_running(program),
        )
    }

    #[test]
    fn a_batch_file_that_runs_one_program_of_its_folder_needs_no_runtime_beside_it() {
        for (word, program) in REAL_SHIMS {
            let batch_word = if word == "claude" {
                "claude.cmd"
            } else {
                "opencode.cmd"
            };
            let (files, batch, text) = npm_install(NPM, word, program);
            let texts = [(batch.as_str(), text.as_str())];
            let planted = format!(r"{PROJECT}\node.cmd");
            let all: Vec<&str> = held(&files).into_iter().chain([planted.as_str()]).collect();
            let path = format!(r"C:\Windows\system32;{NPM};{NODE}");
            assert_eq!(
                behind_scripts_reading(&path, LISTED_ENDINGS, &all, &texts),
                [word]
            );
            for directory in [PROJECT, "", r"\\files.example.test\work"] {
                let search = Search {
                    path: &path,
                    extensions: LISTED_ENDINGS,
                    directory,
                };
                assert_eq!(
                    typed_reading(word, batch_word, &search, &all, &texts),
                    batch_word,
                    "{directory:?}"
                );
            }
        }
    }

    #[test]
    fn a_batch_file_of_another_shape_or_without_its_program_keeps_the_refusal() {
        let (files, batch, text) = npm_install(NPM, "claude", REAL_SHIMS[0].1);
        let planted = format!(r"{PROJECT}\node.cmd");
        let search = Search {
            path: NPM,
            extensions: LISTED_ENDINGS,
            directory: PROJECT,
        };
        let refused = |files: &[&str], text: &str| {
            let texts = [(batch.as_str(), text)];
            let aliased = behind_scripts_reading(NPM, LISTED_ENDINGS, files, &texts);
            let typed = typed_reading("claude", "claude.cmd", &search, files, &texts);
            aliased.is_empty() && typed == "claude"
        };
        let all: Vec<&str> = held(&files).into_iter().chain([planted.as_str()]).collect();
        assert!(!refused(&all, &text));
        let no_program: Vec<&str> = all
            .iter()
            .copied()
            .filter(|file| !file.ends_with(".exe"))
            .collect();
        assert!(refused(&no_program, &text));
        let elsewhere = format!(r"{PROJECT}\{}", REAL_SHIMS[0].1);
        let astray: Vec<&str> = no_program
            .iter()
            .copied()
            .chain([elsewhere.as_str()])
            .collect();
        assert!(refused(&astray, &text));
        assert!(refused(&all, NODE_SHIM));
        assert!(refused(&all, &text.replace("%*", "%* & node")));
        assert!(refused(&all, &text.replace("\"%dp0%\\", "\"%dp0%\\..\\")));
        assert!(refused(&all, ""));
        assert!(refused(&all, &format!("\u{feff}{text}")));
        assert!(refused(&all, &format!("{text}\u{e9}")));
        assert!(behind_scripts(NPM, LISTED_ENDINGS, &all).is_empty());
    }

    #[test]
    fn a_folder_that_cmd_would_read_as_a_command_keeps_the_refusal() {
        for odd in [
            r"C:\a & calc",
            r"C:\a^b",
            r"C:\a%TEMP%b",
            r"C:\a!b",
            r"C:\a|b",
            r"C:\a<b",
            r"C:\a>b",
        ] {
            let (files, batch, text) = npm_install(odd, "claude", REAL_SHIMS[0].1);
            let texts = [(batch.as_str(), text.as_str())];
            let aliased = behind_scripts_reading(odd, LISTED_ENDINGS, &held(&files), &texts);
            assert!(aliased.is_empty(), "{odd}");
            let search = Search {
                path: odd,
                extensions: LISTED_ENDINGS,
                directory: "",
            };
            let typed = typed_reading("claude", "claude.cmd", &search, &held(&files), &texts);
            assert_eq!(typed, "claude", "{odd}");
        }
        let spaced = r"C:\Program Files (x86)\it's here";
        let (files, batch, text) = npm_install(spaced, "claude", REAL_SHIMS[0].1);
        let texts = [(batch.as_str(), text.as_str())];
        assert_eq!(
            behind_scripts_reading(spaced, LISTED_ENDINGS, &held(&files), &texts),
            ["claude"]
        );
    }

    #[test]
    fn the_shape_powershell_checks_is_the_one_read_here_and_nothing_of_the_file() {
        let shape = shim_shape();
        let lines = SHIM_OPENING.join(r"\r?\n");
        assert!(
            shape.starts_with(&format!(r"\A{lines}\r?\n\x22%dp0%\\(")),
            "{shape}"
        );
        assert!(shape.ends_with(r"\.exe)\x22 +%\*(?:\r?\n)*\z"), "{shape}");
        assert!(!shape.contains(['\'', '"', '$', '`']), "{shape}");
        let special = [
            '.', '*', '+', '?', '(', ')', '[', ']', '{', '}', '\\', '^', '$', '|',
        ];
        assert!(!SHIM_OPENING.iter().any(|line| line.contains(special)));
        let script = session_aliases(&["claude"]).unwrap();
        assert!(
            script.contains(&format!("-cnotmatch '{shape}')")),
            "{script}"
        );
        assert!(script.contains("if ($size -gt 4096)"), "{script}");
        assert!(script.contains("if ($text.Length -ne $size)"), "{script}");
        let (files, batch, text) = npm_install(NPM, "claude", "a$(calc)'; calc; '.exe");
        let texts = [(batch.as_str(), text.as_str())];
        let words = behind_scripts_reading(NPM, LISTED_ENDINGS, &held(&files), &texts);
        assert!(words.is_empty());
        let (files, batch, text) = npm_install(NPM, "claude", REAL_SHIMS[0].1);
        let texts = [(batch.as_str(), text.as_str())];
        let words = behind_scripts_reading(NPM, LISTED_ENDINGS, &held(&files), &texts);
        assert_eq!(session_aliases(&words), Some(script));
    }

    #[test]
    fn the_session_aliases_hold_words_of_the_closed_list_and_nothing_of_the_machine() {
        assert_eq!(session_aliases(&[]), None);
        assert_eq!(session_aliases(&["claude", "calc"]), None);
        assert_eq!(session_aliases(&["claude.cmd"]), None);
        let one = session_aliases(&["opencode"]).unwrap();
        assert!(one.contains("foreach ($word in 'opencode') {"), "{one}");
        let all = session_aliases(&["claude", "opencode", "opencode2"]).unwrap();
        assert!(
            all.contains("foreach ($word in 'claude','opencode','opencode2') {"),
            "{all}"
        );
        assert_eq!(
            all.len(),
            one.len() + "'claude',".len() + ",'opencode2'".len()
        );
        assert!(all.starts_with("& { ") && all.ends_with(" }"), "{all}");
        assert!(!all.contains('"') && !all.chars().any(char::is_control));
        assert!(all.contains("-Scope Global"));
        for refused in [
            "ExecutionPolicy ",
            "-Force",
            "Set-Item",
            "Out-File",
            "Add-Content",
        ] {
            assert!(!all.contains(refused), "{refused}");
        }
        let hostile = r"C:\x'; calc; ';C:\$(calc)";
        let files: Vec<String> = hostile
            .split(';')
            .flat_map(|folder| installed(folder, &["claude"]))
            .collect();
        let words = behind_scripts(hostile, ".CMD & calc;.$(calc)", &held(&files));
        assert_eq!(
            session_aliases(&words),
            session_aliases(&["claude"]),
            "{words:?}"
        );
    }

    #[test]
    fn a_command_line_ends_with_one_quoted_script() {
        let program = r"C:\Program Files\PowerShell\7\pwsh.exe";
        let options = ["-NoLogo", "-NoExit", "-Command"];
        assert_eq!(
            command_line_running(program, &options, "& { 'a b' }"),
            Some(format!(
                r#""{program}" -NoLogo -NoExit -Command "& {{ 'a b' }}""#
            ))
        );
        let script = session_aliases(&["claude", "opencode", "opencode2"]).unwrap();
        let line = command_line_running(program, &options, &script).unwrap();
        assert_eq!(line.matches('"').count(), 4);
        assert!(line.ends_with(&format!(" \"{script}\"")));
        for refused in ["", "a\" & calc", "a\nb", r"ends\", "a\u{1b}b"] {
            assert_eq!(
                command_line_running(program, &options, refused),
                None,
                "{refused:?}"
            );
        }
        assert_eq!(command_line_running(r#"C:\a".exe"#, &options, "a"), None);
        assert_eq!(command_line_running(program, &["a b"], "a"), None);
    }

    #[test]
    fn an_agent_is_known_by_the_name_of_its_program_only() {
        assert_eq!(agent_program("claude.exe"), Some("claude"));
        assert_eq!(agent_program(r"C:\Tools\OpenCode.EXE"), Some("opencode"));
        assert_eq!(agent_program("claude.cmd"), Some("claude"));
        assert_eq!(agent_program("opencode2.cmd"), Some("opencode"));
        assert_eq!(agent_program(r"C:\Tools\OpenCode2.exe"), Some("opencode"));
        assert_eq!(agent_program("claude"), Some("claude"));
        assert_eq!(agent_program(r"C:\Tools\Codex.exe"), Some("codex"));
        assert_eq!(agent_program("copilot.exe"), Some("copilot"));
        assert_eq!(agent_program("cursor-agent.cmd"), Some("cursor"));
        assert_eq!(agent_program("agy.exe"), Some("antigravity"));
        assert_eq!(agent_program("grok.exe"), Some("grok"));
        for other in [
            "cursor.exe",
            "agent.exe",
            "codex.ps1",
            "copilot.exe.exe",
            "grok-helper.exe",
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
