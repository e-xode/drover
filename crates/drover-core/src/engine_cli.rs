use crate::error::CoreError;
use crate::names::{sh_quote, valid_title, validate_tmux_name};
use crate::ssh::ExecOutput;

pub const CONTRACT: u32 = 1;
pub const HISTORY_MAX: u32 = 100_000;
pub const VERSION_MARKER: &str = "__drover_engine";
pub const FAILED_MARKER: &str = "__drover_engine_failed";
pub const LOST: &str = "echo 'drover-engine: unreachable' >&2; exit 1";
pub const UNUSABLE_MARKER: &str = "__drover_engine_unusable";
pub const UNSAFE_MARKER: &str = "__drover_engine_unsafe";
pub const REQUIRED_MARKER: &str = "__drover_engine_required";
pub const LOST_MARKER: &str = "__drover_engine_lost";
pub const OTHER_MARKER: &str = "__drover_engine_other";
pub const PATH: &str = r#""$HOME/.local/share/drover/engine/drover-engine""#;
pub const LIST: &str = r#"[ -z "$v" ] || echo "__drover_engine|$v"; [ -z "$e" ] || if l="$("$e" list 2>&1)"; then printf '%s\n' "$l"; else case "$l" in *unsafe_runtime*) echo __drover_engine_unsafe;; *) echo __drover_engine_failed;; esac; fi"#;
const UNREACHABLE: &str = "drover-engine: unreachable";
const UNSAFE_RUNTIME: &str = "drover-engine: unsafe_runtime";
const SUPPORTED_SYSTEMS: [&str; 1] = ["Linux x86_64"];
const SYSTEM_MARKER: &str = "__drover_system";
const PRESENT_MARKER: &str = "__drover_engine_present";
const INSTALLED_MARKER: &str = "__drover_engine_installed";
const REFUSED_MARKER: &str = "__drover_engine_refused";
const DIGEST_LENGTH: usize = 64;
const PLACE: &str = r#"d="$HOME/.local/share/drover/engine"; f="$d/drover-engine""#;

pub fn locate() -> String {
    format!(
        r#"e={PATH}; x=; v=; if [ -x "$e" ]; then v="$("$e" version 2>/dev/null)"; case "$v" in *" contract {CONTRACT}") ;; "") x=unusable; e=;; *) x=other; e=;; esac; elif [ -e "$e" ]; then x=unusable; e=; else e=; fi; held() {{ _s="${{DROVER_ENGINE_RUNTIME_DIR:-/tmp}}"; _s="${{_s%/}}/drover-$(id -u)"; [ -d "$_s" ] && [ -O "$_s" ] && [ -S "$_s/engine.sock" ] && [ -O "$_s/engine.sock" ] && [ -r /proc/net/unix ] || return 1; while read -r _a _b _c _f _t _g _i _p; do [ "$_f" != 00010000 ] || [ "$_p" != "$_s/engine.sock" ] || return 0; done < /proc/net/unix; return 1; }}; [ -n "$e" ] || [ "$x" = other ] || ! held || x=lost; own() {{ [ "$x" != lost ] || return 2; [ -n "$e" ] || return 1; "$e" has "$1" >/dev/null 2>&1; case $? in 0) return 0;; 3) return 1;; *) return 2;; esac; }}"#
    )
}

pub fn owns(tab: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(format!("own {tab}"))
}

pub fn new_command(
    tab: &str,
    quoted_directory: Option<&str>,
    order: Option<u32>,
    cols: u32,
    rows: u32,
) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    let mut command = format!(r#""$e" new {tab} --cols {cols} --rows {rows}"#);
    if let Some(directory) = quoted_directory {
        command.push_str(&format!(" --directory {directory}"));
    }
    if let Some(position) = order {
        command.push_str(&format!(" --order {position}"));
    }
    Ok(command)
}

pub fn kill_command(tab: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(format!(r#""$e" kill {tab}"#))
}

pub fn title_command(tab: &str, title: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    let title = valid_title(title)?;
    Ok(if title.is_empty() {
        format!(r#""$e" title {tab}"#)
    } else {
        format!(r#""$e" title {tab} {}"#, sh_quote(&title))
    })
}

pub fn order_command(position: u32, tabs: &[&str]) -> Result<String, CoreError> {
    for tab in tabs {
        validate_tmux_name(tab)?;
    }
    Ok(format!(
        r#"{{ [ -z "$e" ] || "$e" order {position} {} 2>/dev/null || :; }}"#,
        tabs.join(" ")
    ))
}

pub fn rename_command(current: &str, renamed: &str) -> Result<String, CoreError> {
    validate_tmux_name(current)?;
    validate_tmux_name(renamed)?;
    Ok(format!(r#""$e" rename {current} {renamed}"#))
}

pub fn attach_command(tab: &str, history: u32) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    let history = history.min(HISTORY_MAX);
    Ok(format!(r#"exec "$e" attach {tab} --history {history}"#))
}

fn is_version(word: &str) -> bool {
    let numbers: Vec<&str> = word.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

pub fn check_version(line: &str) -> Result<(), CoreError> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        ["drover-engine", version, "contract", contract]
            if is_version(version) && contract == CONTRACT.to_string() =>
        {
            Ok(())
        }
        _ => Err(CoreError::EngineVersion),
    }
}

pub fn refused(output: &ExecOutput) -> Result<(), CoreError> {
    if output.stderr.contains(UNSAFE_RUNTIME) {
        return Err(CoreError::EngineUnsafe);
    }
    if output.stderr.contains(UNREACHABLE) {
        return Err(CoreError::EngineUnreachable);
    }
    Ok(())
}

fn marks(output: &str, marker: &str) -> bool {
    output.lines().any(|line| line.trim() == marker)
}

pub fn check_listed(output: &str) -> Result<(), CoreError> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix(VERSION_MARKER))
        .filter_map(|rest| rest.strip_prefix('|'))
        .try_for_each(check_version)?;
    let states = [
        (OTHER_MARKER, CoreError::EngineVersion),
        (UNSAFE_MARKER, CoreError::EngineUnsafe),
        (FAILED_MARKER, CoreError::EngineUnreachable),
        (LOST_MARKER, CoreError::EngineLost),
        (UNUSABLE_MARKER, CoreError::EngineUnusable),
        (REQUIRED_MARKER, CoreError::EngineRequired),
    ];
    match states.into_iter().find(|(marker, _)| marks(output, marker)) {
        Some((_, state)) => Err(state),
        None => Ok(()),
    }
}

fn marked<'a>(output: &'a str, marker: &str) -> Option<&'a str> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix(marker))
        .filter_map(|rest| rest.strip_prefix('|'))
        .next_back()
        .map(str::trim)
}

pub fn survey_command() -> String {
    format!(
        r#"{PLACE}; [ ! -e "$f" ] || echo "{PRESENT_MARKER}|$("$f" version 2>/dev/null)"; echo "{SYSTEM_MARKER}|$(uname -sm)""#
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Survey {
    Installed,
    Absent,
}

pub fn read_survey(output: &str, system: &str) -> Result<Survey, CoreError> {
    let found = marked(output, SYSTEM_MARKER).unwrap_or_default();
    if !SUPPORTED_SYSTEMS.contains(&found) || found != system {
        return Err(CoreError::EngineUnsupported);
    }
    match marked(output, PRESENT_MARKER) {
        Some(version) => check_version(version).map(|()| Survey::Installed),
        None => Ok(Survey::Absent),
    }
}

fn valid_digest(sha256: &str) -> Result<&str, CoreError> {
    let hexadecimal = sha256
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if sha256.len() == DIGEST_LENGTH && hexadecimal {
        Ok(sha256)
    } else {
        Err(CoreError::InvalidInput("sha256".to_string()))
    }
}

pub fn install_command(sha256: &str) -> Result<String, CoreError> {
    let digest = valid_digest(sha256)?;
    let refuse = |reason: &str| format!("{{ echo '{REFUSED_MARKER}|{reason}'; exit 1; }}");
    let steps = [
        "umask 077".to_string(),
        PLACE.to_string(),
        r#"t="$d/.incoming.$$""#.to_string(),
        format!(
            "command -v sha256sum >/dev/null 2>&1 || {}",
            refuse("sha256sum")
        ),
        r#"trap 'rm -f "$t"; rmdir "$d" "${d%/*}" 2>/dev/null' EXIT"#.to_string(),
        format!(
            r#"mkdir -p "$d" && chmod 700 "$d" || {}"#,
            refuse("directory")
        ),
        format!(r#"cat > "$t" || {}"#, refuse("write")),
        r#"s="$(sha256sum < "$t")""#.to_string(),
        format!(r#"[ "${{s%% *}}" = {digest} ] || {}"#, refuse("digest")),
        format!(r#"chmod 700 "$t" || {}"#, refuse("write")),
        format!(
            r#"ln "$t" "$f" 2>/dev/null || {{ [ ! -e "$f" ] || {}; {}; }}"#,
            refuse("present"),
            refuse("place")
        ),
        format!(
            r#"s="$(sha256sum < "$f")"; [ "${{s%% *}}" = {digest} ] || {{ rm -f "$f"; echo '{REFUSED_MARKER}|digest'; exit 1; }}"#
        ),
        format!(
            r#"v="$("$f" version 2>/dev/null)" && [ "${{v##* }}" = {CONTRACT} ] || {{ rm -f "$f"; echo '{REFUSED_MARKER}|run'; exit 1; }}"#
        ),
        format!(r#"echo "{INSTALLED_MARKER}|$v""#),
    ];
    Ok(steps.join("; "))
}

fn refusal(reason: &str) -> &'static str {
    match reason {
        "sha256sum" => "the machine has no sha256sum to check the engine with",
        "directory" => "the engine directory could not be created",
        "write" => "the engine could not be written",
        "digest" => "the copy on the machine differs from the engine of this application",
        "present" => "another engine was placed there meanwhile",
        "place" => "the engine could not be given its name in its directory",
        "run" => "the machine could not run the engine",
        _ => "the machine did not confirm the installation",
    }
}

pub fn read_install(output: &ExecOutput) -> Result<(), CoreError> {
    if let (Some(0), Some(version)) = (output.status, marked(&output.stdout, INSTALLED_MARKER)) {
        return check_version(version);
    }
    let reason = marked(&output.stdout, REFUSED_MARKER).unwrap_or_default();
    Err(CoreError::EngineInstallFailed(refusal(reason).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SHELL_TEXT: [&str; 6] = [
        "main",
        "drv_a_bash_1;id",
        "drv_a_bash_1 --directory /",
        "drv_$(id)_bash_1",
        "drv_a'b_bash_1",
        "drv_a_bash_1\nid",
    ];

    fn answer(status: u32, stdout: &str) -> ExecOutput {
        ExecOutput {
            status: Some(status),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn every_command_refuses_a_name_with_shell_text() {
        for name in SHELL_TEXT {
            assert!(owns(name).is_err(), "{name:?}");
            assert!(new_command(name, None, None, 80, 24).is_err(), "{name:?}");
            assert!(kill_command(name).is_err(), "{name:?}");
            assert!(title_command(name, "a").is_err(), "{name:?}");
            assert!(order_command(1, &["drv_a_bash_1", name]).is_err());
            assert!(rename_command(name, "drv_b_bash_1").is_err(), "{name:?}");
            assert!(rename_command("drv_a_bash_1", name).is_err(), "{name:?}");
            assert!(attach_command(name, 100).is_err(), "{name:?}");
        }
    }

    #[test]
    fn commands_carry_names_numbers_and_quoted_text() {
        assert_eq!(owns("drv_api_bash_1").unwrap(), "own drv_api_bash_1");
        assert_eq!(
            new_command(
                "drv_api_claude_2",
                Some("'/srv/it'\\''s; $(id)'"),
                Some(3),
                120,
                40
            )
            .unwrap(),
            r#""$e" new drv_api_claude_2 --cols 120 --rows 40 --directory '/srv/it'\''s; $(id)' --order 3"#
        );
        assert_eq!(
            new_command("drv_api_bash_1", None, None, 80, 24).unwrap(),
            r#""$e" new drv_api_bash_1 --cols 80 --rows 24"#
        );
        assert_eq!(
            title_command("drv_api_bash_1", "  l'été; $(id) `x`  ").unwrap(),
            r#""$e" title drv_api_bash_1 'l'\''été; $(id) `x`'"#
        );
        assert_eq!(
            title_command("drv_api_bash_1", " ").unwrap(),
            r#""$e" title drv_api_bash_1"#
        );
        assert!(title_command("drv_api_bash_1", "a|b").is_err());
        assert!(title_command("drv_api_bash_1", "a\nb").is_err());
        assert_eq!(
            order_command(2, &["drv_api_bash_1", "drv_api_claude_2"]).unwrap(),
            r#"{ [ -z "$e" ] || "$e" order 2 drv_api_bash_1 drv_api_claude_2 2>/dev/null || :; }"#
        );
        assert_eq!(
            rename_command("drv_api_bash_1", "drv_web_bash_1").unwrap(),
            r#""$e" rename drv_api_bash_1 drv_web_bash_1"#
        );
        assert_eq!(
            attach_command("drv_api_bash_1", 4_000_000_000).unwrap(),
            r#"exec "$e" attach drv_api_bash_1 --history 100000"#
        );
        assert_eq!(
            kill_command("drv_api_bash_1").unwrap(),
            r#""$e" kill drv_api_bash_1"#
        );
    }

    #[test]
    fn only_a_sha256_in_lowercase_hexadecimal_reaches_the_install_command() {
        let command = install_command(DIGEST).unwrap();
        assert!(command.contains(&format!(r#"[ "${{s%% *}}" = {DIGEST} ] ||"#)));
        let long = format!("{DIGEST}0");
        let upper = DIGEST.to_uppercase();
        let spaced = format!("{} ", &DIGEST[1..]);
        let quoted = format!("{}'", &DIGEST[1..]);
        let injected = format!("{};id", &DIGEST[3..]);
        for refused in [
            "",
            "abc",
            &DIGEST[1..],
            &long,
            &upper,
            &spaced,
            &quoted,
            &injected,
        ] {
            assert!(install_command(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_install_writes_one_file_checks_it_and_leaves_nothing_on_a_refusal() {
        let command = install_command(DIGEST).unwrap();
        let order = [
            "umask 077",
            r#"d="$HOME/.local/share/drover/engine""#,
            "command -v sha256sum",
            r#"trap 'rm -f "$t"; rmdir "$d" "${d%/*}" 2>/dev/null' EXIT"#,
            r#"chmod 700 "$d""#,
            r#"cat > "$t""#,
            r#"sha256sum < "$t""#,
            r#"ln "$t" "$f" 2>/dev/null || { [ ! -e "$f" ] || { echo '__drover_engine_refused|present'; exit 1; }; { echo '__drover_engine_refused|place'; exit 1; }; }"#,
            r#"sha256sum < "$f""#,
            r#"rm -f "$f"; echo '__drover_engine_refused|digest'"#,
            r#""$f" version"#,
            "__drover_engine_installed",
        ];
        let mut from = 0;
        for step in order {
            let found = command[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        assert!(!command.contains("mv "));
        assert!(!command.contains("sudo"));
        assert!(!command.contains("PATH="));
    }

    #[test]
    fn only_listed_systems_get_the_engine() {
        let seen = |system: &str| format!("Welcome\n__drover_system|{system}\n");
        assert_eq!(
            read_survey(&seen("Linux x86_64"), "Linux x86_64").unwrap(),
            Survey::Absent
        );
        for other in [
            "Linux aarch64",
            "Linux armv7l",
            "Linux i686",
            "Darwin arm64",
            "Darwin x86_64",
            "FreeBSD amd64",
            "Linux x86_64 extra",
            "",
        ] {
            let refused = read_survey(&seen(other), "Linux x86_64").unwrap_err();
            assert_eq!(refused.code(), "engine_unsupported", "{other:?}");
        }
        let unlisted = read_survey(&seen("Linux aarch64"), "Linux aarch64").unwrap_err();
        assert_eq!(unlisted.code(), "engine_unsupported");
        assert_eq!(
            read_survey("", "Linux x86_64").unwrap_err().code(),
            "engine_unsupported"
        );
    }

    #[test]
    fn an_engine_already_there_is_kept_whatever_its_version() {
        let seen = |version: &str| {
            format!("__drover_engine_present|{version}\n__drover_system|Linux x86_64\n")
        };
        assert_eq!(
            read_survey(&seen("drover-engine 0.7.0 contract 1"), "Linux x86_64").unwrap(),
            Survey::Installed
        );
        assert_eq!(
            read_survey(&seen("drover-engine 0.9.4 contract 1"), "Linux x86_64").unwrap(),
            Survey::Installed
        );
        for other in [
            "drover-engine 0.9.0 contract 2",
            "drover-engine latest contract 1",
            "drover-engine 0.7 contract 1",
            "",
            "something else",
        ] {
            let refused = read_survey(&seen(other), "Linux x86_64").unwrap_err();
            assert_eq!(refused.code(), "engine_version", "{other:?}");
        }
    }

    #[test]
    fn the_contract_of_a_listed_engine_is_checked() {
        assert!(check_listed("__drover_now|5\n").is_ok());
        assert!(check_listed("__drover_engine|drover-engine 0.7.0 contract 1\n").is_ok());
        for other in [
            "__drover_engine|drover-engine 0.8.0 contract 2\n",
            "__drover_engine|drover-engine 0.7.0 contract 10\n",
            "__drover_engine|\n",
        ] {
            let refused = check_listed(other).unwrap_err();
            assert_eq!(refused.code(), "engine_version", "{other:?}");
        }
    }

    #[test]
    fn an_engine_that_cannot_answer_is_not_an_empty_list() {
        assert!(
            locate().ends_with(r#"case $? in 0) return 0;; 3) return 1;; *) return 2;; esac; }"#)
        );
        assert!(!locate().contains("echo"));
        let listed = "__drover_engine|drover-engine 0.7.0 contract 1\n__drover_engine_failed\n";
        assert_eq!(
            check_listed(listed).unwrap_err().code(),
            "engine_unreachable"
        );
        let unsafe_folder =
            "__drover_engine_unsafe\n//|drv_old_bash_1|0|1|1|/dev/pts/1|bash|||/srv\n";
        assert_eq!(
            check_listed(unsafe_folder).unwrap_err().code(),
            "engine_unsafe"
        );
        for (marker, code) in [
            ("__drover_engine_other", "engine_version"),
            ("__drover_engine_lost", "engine_lost"),
            ("__drover_engine_unusable", "engine_unusable"),
            ("__drover_engine_required", "engine_required"),
        ] {
            let listed = format!("{marker}\n");
            assert_eq!(check_listed(&listed).unwrap_err().code(), code);
        }
        for (said, code) in [
            ("drover-engine: unreachable\n", "engine_unreachable"),
            ("drover-engine: unsafe_runtime\n", "engine_unsafe"),
        ] {
            let answer = ExecOutput {
                status: Some(1),
                stdout: String::new(),
                stderr: said.to_string(),
            };
            assert_eq!(refused(&answer).unwrap_err().code(), code);
        }
        assert!(refused(&answer(3, "")).is_ok());
    }

    #[test]
    fn an_install_counts_only_when_the_machine_confirms_it() {
        let confirmed = "__drover_engine_installed|drover-engine 0.7.0 contract 1\n";
        assert!(read_install(&answer(0, confirmed)).is_ok());
        for (status, stdout) in [
            (1, confirmed),
            (0, ""),
            (1, "__drover_engine_refused|digest\n"),
            (0, "__drover_engine_refused|run\n"),
            (127, "anything"),
        ] {
            let refused = read_install(&answer(status, stdout)).unwrap_err();
            assert_eq!(refused.code(), "engine_install_failed", "{stdout:?}");
        }
        let other = "__drover_engine_installed|drover-engine 0.9.0 contract 2\n";
        assert_eq!(
            read_install(&answer(0, other)).unwrap_err().code(),
            "engine_version"
        );
    }
}
