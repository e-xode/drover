use crate::error::CoreError;
use crate::hooks::{HookChange, NO_ENGINE_MARKER};
use crate::names::{sh_quote, valid_title, validate_tmux_name};
use crate::reply::ReplyAction;
use crate::ssh::ExecOutput;

pub const CONTRACT: u32 = 1;
pub const NEEDED: Version = (0, 29, 0);
pub const CONVERSING: Version = (0, 29, 0);
pub const REPLYING: Version = (0, 31, 1);
pub const RECOMMENDED: Version = (0, 32, 2);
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
pub const UNSAVED_LIST: &str = "drover-engine: list_not_saved";
pub const UNSAVED_ROW: &str = "//unsaved|1";
const SUPPORTED_SYSTEMS: [&str; 1] = ["Linux x86_64"];
const SYSTEM_MARKER: &str = "__drover_system";
const PRESENT_MARKER: &str = "__drover_engine_present";
const INSTALLED_MARKER: &str = "__drover_engine_installed";
const REFUSED_MARKER: &str = "__drover_engine_refused";
const DIGEST_LENGTH: usize = 64;
const GENERATION: &str = "2";
const PLACE: &str = r#"d="$HOME/.local/share/drover/engine"; f="$d/drover-engine""#;

pub fn locate() -> String {
    format!(
        r#"e={PATH}; x=; v=; if [ -x "$e" ]; then v="$("$e" version 2>/dev/null)"; case "$v" in *" contract {CONTRACT}") ;; "") x=unusable; e=;; *) x=other; e=;; esac; elif [ -e "$e" ]; then x=unusable; e=; else e=; fi; held() {{ _s="${{DROVER_ENGINE_RUNTIME_DIR:-/tmp}}"; _s="${{_s%/}}/drover-$(id -u)"; [ -d "$_s" ] && [ -O "$_s" ] && [ -r /proc/net/unix ] || return 1; for _k in "$_s/engine.sock" "$_s/{GENERATION}/engine.sock"; do [ -S "$_k" ] && [ -O "$_k" ] || continue; while read -r _a _b _c _f _t _g _i _p; do [ "$_f" != 00010000 ] || [ "$_p" != "$_k" ] || return 0; done < /proc/net/unix; done; return 1; }}; [ -n "$e" ] || [ "$x" = other ] || ! held || x=lost; own() {{ [ "$x" != lost ] || return 2; [ -n "$e" ] || return 1; "$e" has "$1" >/dev/null 2>&1; case $? in 0) return 0;; 3) return 1;; *) return 2;; esac; }}"#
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

pub fn place_command(position: u32, tab: &str) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(format!(r#""$e" order {position} {tab}"#))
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

pub fn hooks_command(change: HookChange) -> String {
    let changing = change.map_or_else(String::new, |(action, agent)| {
        format!(r#""$e" hooks {} {}; "#, action.as_str(), agent.as_str())
    });
    format!(
        r#"{}; [ -z "$v" ] || echo "{VERSION_MARKER}|$v"; if [ -z "$e" ]; then echo {NO_ENGINE_MARKER}; else {{ {changing}"$e" hooks status; }} 2>&1; fi; :"#,
        locate()
    )
}

pub fn reply_command(tab: &str, action: ReplyAction) -> Result<String, CoreError> {
    validate_tmux_name(tab)?;
    Ok(format!(
        r#"{}; if [ -z "$e" ]; then echo {NO_ENGINE_MARKER}; else "$e" reply {tab} {} 2>&1; fi; :"#,
        locate(),
        action.as_str()
    ))
}

pub type Version = (u32, u32, u32);

fn number(word: &str) -> Option<u32> {
    let digits = !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| word.parse().ok()).flatten()
}

fn version(word: &str) -> Option<Version> {
    let numbers: Vec<&str> = word.split('.').collect();
    match numbers[..] {
        [major, minor, patch] => Some((number(major)?, number(minor)?, number(patch)?)),
        _ => None,
    }
}

pub fn read_version(line: &str) -> Result<Version, CoreError> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let read = match words[..] {
        ["drover-engine", word, "contract", contract]
        | ["drover-engine", word, "contract", contract, "build", _]
            if contract == CONTRACT.to_string() =>
        {
            version(word)
        }
        _ => None,
    };
    read.ok_or(CoreError::EngineVersion)
}

pub fn read_build(line: &str) -> Option<u32> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words[..] {
        ["drover-engine", _, "contract", _, "build", build] => number(build),
        _ => None,
    }
}

pub fn check_version(line: &str) -> Result<(), CoreError> {
    read_version(line).map(drop)
}

pub fn version_line((major, minor, patch): Version) -> String {
    format!("drover-engine {major}.{minor}.{patch} contract {CONTRACT}")
}

fn listed_versions(output: &str) -> impl Iterator<Item = &str> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix(VERSION_MARKER))
        .filter_map(|rest| rest.strip_prefix('|'))
}

pub fn outdated(output: &str) -> bool {
    listed_versions(output)
        .filter_map(|line| read_version(line).ok())
        .any(|listed| listed < NEEDED)
}

pub fn refused(output: &ExecOutput) -> Result<(), CoreError> {
    if output.stderr.contains(UNSAFE_RUNTIME) {
        return Err(CoreError::EngineUnsafe);
    }
    if output.stderr.contains(UNREACHABLE) {
        return Err(CoreError::EngineUnreachable);
    }
    if output.stderr.contains(UNSAVED_LIST) {
        return Err(CoreError::EngineListUnsaved);
    }
    Ok(())
}

fn marks(output: &str, marker: &str) -> bool {
    output.lines().any(|line| line.trim() == marker)
}

pub fn check_listed(output: &str) -> Result<(), CoreError> {
    listed_versions(output).try_for_each(check_version)?;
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
    Replaceable(Version),
    Absent,
}

pub fn offered_version(word: &str) -> Result<Version, CoreError> {
    version(word).ok_or_else(|| CoreError::InvalidInput("version".to_string()))
}

pub fn judge(installed: Option<&str>, offered: &str) -> Result<Survey, CoreError> {
    judge_needing(installed, offered, NEEDED)
}

pub fn judge_needing(
    installed: Option<&str>,
    offered: &str,
    needed: Version,
) -> Result<Survey, CoreError> {
    let offered = offered_version(offered)?;
    let Some(line) = installed else {
        return Ok(Survey::Absent);
    };
    let installed = read_version(line)?;
    Ok(if installed < needed && installed < offered {
        Survey::Replaceable(installed)
    } else {
        Survey::Installed
    })
}

pub fn read_survey(output: &str, system: &str, offered: &str) -> Result<Survey, CoreError> {
    read_survey_needing(output, system, offered, NEEDED)
}

pub fn read_survey_needing(
    output: &str,
    system: &str,
    offered: &str,
    needed: Version,
) -> Result<Survey, CoreError> {
    let found = marked(output, SYSTEM_MARKER).unwrap_or_default();
    if !SUPPORTED_SYSTEMS.contains(&found) || found != system {
        return Err(CoreError::EngineUnsupported);
    }
    judge_needing(marked(output, PRESENT_MARKER), offered, needed)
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

pub fn replace_command(
    sha256: &str,
    installed: Version,
    offered: &str,
) -> Result<String, CoreError> {
    let digest = valid_digest(sha256)?;
    let (kept, brought) = (
        sh_quote(&version_line(installed)),
        sh_quote(&version_line(offered_version(offered)?)),
    );
    let refuse = |reason: &str| format!("{{ echo '{REFUSED_MARKER}|{reason}'; exit 1; }}");
    let steps = [
        "umask 077".to_string(),
        PLACE.to_string(),
        r#"t="$d/.incoming.$$""#.to_string(),
        format!(
            "command -v sha256sum >/dev/null 2>&1 || {}",
            refuse("sha256sum")
        ),
        r#"trap 'rm -f "$t"' EXIT"#.to_string(),
        format!(r#"[ -f "$f" ] && [ ! -L "$f" ] || {}"#, refuse("absent")),
        format!(r#"cat > "$t" || {}"#, refuse("write")),
        r#"s="$(sha256sum < "$t")""#.to_string(),
        format!(r#"[ "${{s%% *}}" = {digest} ] || {}"#, refuse("digest")),
        format!(r#"chmod 700 "$t" || {}"#, refuse("write")),
        format!(
            r#"n="$("$t" version 2>/dev/null)" && [ "$n" = {brought} ] || {}"#,
            refuse("run")
        ),
        format!(
            r#"o="$("$f" version 2>/dev/null)"; [ "$o" = {kept} ] || {}"#,
            refuse("changed")
        ),
        format!(r#"mv -f "$t" "$f" || {}"#, refuse("place")),
        format!(r#"echo "{INSTALLED_MARKER}|$n""#),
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
        "absent" => "the engine to replace is no longer there",
        "changed" => "the engine on the machine is not the one that was found",
        _ => "the machine did not confirm the installation",
    }
}

pub fn install_failure(reason: &str) -> CoreError {
    CoreError::EngineInstallFailed(refusal(reason).to_string())
}

pub fn read_install(output: &ExecOutput) -> Result<(), CoreError> {
    if let (Some(0), Some(version)) = (output.status, marked(&output.stdout, INSTALLED_MARKER)) {
        return check_version(version);
    }
    Err(install_failure(
        marked(&output.stdout, REFUSED_MARKER).unwrap_or_default(),
    ))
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
            assert!(reply_command(name, ReplyAction::Take).is_err(), "{name:?}");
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
    fn a_floor_replaces_an_older_engine_and_never_by_an_older_or_another_one() {
        let judged = |installed: &str, offered: &str| {
            let line = format!("drover-engine {installed} contract 1");
            judge_needing(Some(&line), offered, REPLYING).unwrap()
        };
        assert_eq!(judged("0.31.0", "0.31.1"), Survey::Replaceable((0, 31, 0)));
        assert_eq!(judged("0.29.0", "0.32.0"), Survey::Replaceable((0, 29, 0)));
        for (installed, offered) in [
            ("0.31.1", "0.31.1"),
            ("0.31.1", "0.31.2"),
            ("0.32.0", "0.31.1"),
            ("0.29.0", "0.29.0"),
            ("0.29.0", "0.28.4"),
        ] {
            assert_eq!(
                judged(installed, offered),
                Survey::Installed,
                "{installed} {offered}"
            );
        }
        let other = judge_needing(Some("drover-engine 0.29.0 contract 2"), "0.31.1", REPLYING);
        assert_eq!(other.unwrap_err().code(), "engine_version");
        assert_eq!(
            judge_needing(None, "0.31.1", REPLYING).unwrap(),
            Survey::Absent
        );
    }

    #[test]
    fn no_floor_asks_for_an_engine_newer_than_the_one_this_version_carries() {
        let carried = offered_version(env!("CARGO_PKG_VERSION")).unwrap();
        for floor in [
            NEEDED,
            CONVERSING,
            REPLYING,
            RECOMMENDED,
            crate::windows_cli::NEEDED,
            crate::windows_cli::SHARING,
        ] {
            assert!(floor <= carried, "{floor:?}");
        }
    }

    #[test]
    fn only_listed_systems_get_the_engine() {
        let seen = |system: &str| format!("Welcome\n__drover_system|{system}\n");
        assert_eq!(
            read_survey(&seen("Linux x86_64"), "Linux x86_64", "0.9.0").unwrap(),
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
            let refused = read_survey(&seen(other), "Linux x86_64", "0.9.0").unwrap_err();
            assert_eq!(refused.code(), "engine_unsupported", "{other:?}");
        }
        let unlisted = read_survey(&seen("Linux aarch64"), "Linux aarch64", "0.9.0").unwrap_err();
        assert_eq!(unlisted.code(), "engine_unsupported");
        assert_eq!(
            read_survey("", "Linux x86_64", "0.9.0").unwrap_err().code(),
            "engine_unsupported"
        );
    }

    #[test]
    fn only_an_older_engine_of_the_same_contract_may_be_replaced_and_never_by_an_older_one() {
        let seen = |version: &str| {
            format!("__drover_engine_present|{version}\n__drover_system|Linux x86_64\n")
        };
        let surveyed = |installed: &str, offered: &str| {
            read_survey(
                &seen(&format!("drover-engine {installed} contract 1")),
                "Linux x86_64",
                offered,
            )
            .unwrap()
        };
        assert_eq!(surveyed("0.7.0", "0.29.0"), Survey::Replaceable((0, 7, 0)));
        assert_eq!(surveyed("0.8.0", "0.30.2"), Survey::Replaceable((0, 8, 0)));
        assert_eq!(surveyed("0.8.0", "0.8.1"), Survey::Replaceable((0, 8, 0)));
        for (installed, offered) in [
            ("0.29.0", "0.29.0"),
            ("0.29.0", "0.29.4"),
            ("0.29.4", "0.29.0"),
            ("0.30.0", "0.29.0"),
            ("1.0.0", "0.29.0"),
            ("0.8.0", "0.8.0"),
            ("0.8.0", "0.7.0"),
        ] {
            assert_eq!(
                surveyed(installed, offered),
                Survey::Installed,
                "{installed} {offered}"
            );
        }
        for other in [
            "drover-engine 0.9.0 contract 2",
            "drover-engine 0.7.0 contract 2",
            "drover-engine latest contract 1",
            "drover-engine 0.7 contract 1",
            "drover-engine 0.7.0.1 contract 1",
            "drover-engine 0.-7.0 contract 1",
            "drover-engine 0.99999999999.0 contract 1",
            "",
            "something else",
        ] {
            let refused = read_survey(&seen(other), "Linux x86_64", "0.9.0").unwrap_err();
            assert_eq!(refused.code(), "engine_version", "{other:?}");
        }
        for offered in ["", "0.9", "0.9.0; id", "0.9.0 ", "$(id)"] {
            let refused = read_survey(
                &seen("drover-engine 0.8.0 contract 1"),
                "Linux x86_64",
                offered,
            );
            assert_eq!(refused.unwrap_err().code(), "invalid_input", "{offered:?}");
            assert!(replace_command(DIGEST, (0, 8, 0), offered).is_err());
        }
        assert!(replace_command("0; id", (0, 8, 0), "0.9.0").is_err());
    }

    #[test]
    fn a_listed_engine_older_than_the_needed_one_is_outdated() {
        let listed =
            |version: &str| format!("__drover_engine|drover-engine {version} contract 1\n");
        for older in ["0.7.0", "0.10.4", "0.28.9"] {
            assert!(outdated(&listed(older)), "{older}");
        }
        for recent in ["0.29.0", "0.29.1", "0.30.0", "1.0.0"] {
            assert!(!outdated(&listed(recent)), "{recent}");
        }
        assert!(!outdated("__drover_now|5\n"));
        assert!(!outdated(
            "__drover_engine|drover-engine 0.8.0 contract 2\n"
        ));
        assert!(!outdated("//|drv_a_bash_1|0|1|1|/dev/pts/1||||/srv/__drover_engine|drover-engine 0.1.0 contract 1\n"));
    }

    #[test]
    fn the_replacement_checks_the_new_file_before_it_takes_the_place_of_the_old_one() {
        let command = replace_command(DIGEST, (0, 8, 0), "0.9.0").unwrap();
        let order = [
            "umask 077",
            r#"d="$HOME/.local/share/drover/engine""#,
            "command -v sha256sum",
            r#"trap 'rm -f "$t"' EXIT"#,
            r#"[ -f "$f" ] && [ ! -L "$f" ] || { echo '__drover_engine_refused|absent'; exit 1; }"#,
            r#"cat > "$t""#,
            r#"sha256sum < "$t""#,
            r#"n="$("$t" version 2>/dev/null)" && [ "$n" = 'drover-engine 0.9.0 contract 1' ] || { echo '__drover_engine_refused|run'; exit 1; }"#,
            r#"o="$("$f" version 2>/dev/null)"; [ "$o" = 'drover-engine 0.8.0 contract 1' ] || { echo '__drover_engine_refused|changed'; exit 1; }"#,
            r#"mv -f "$t" "$f""#,
            "__drover_engine_installed",
        ];
        let mut from = 0;
        for step in order {
            let found = command[from..].find(step);
            assert!(found.is_some(), "{step} is missing or out of order");
            from += found.unwrap();
        }
        assert_eq!(command.matches("mv ").count(), 1);
        assert!(!command.contains("sudo"));
        assert!(!command.contains("PATH="));
        assert!(!command.contains("mkdir"));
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
            ("drover-engine: list_not_saved\n", "engine_list_unsaved"),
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
        let windows = "__drover_engine_installed|drover-engine 0.9.0 contract 1 build 26100\n";
        assert!(read_install(&answer(0, windows)).is_ok());
        assert_eq!(
            read_build("drover-engine 0.9.0 contract 1 build 26100"),
            Some(26100)
        );
        for without in [
            "drover-engine 0.9.0 contract 1",
            "drover-engine 0.9.0 contract 1 build",
            "drover-engine 0.9.0 contract 1 build -1",
            "drover-engine 0.9.0 contract 1 build 1 2",
        ] {
            assert_eq!(read_build(without), None, "{without}");
        }
        assert!(read_version("drover-engine 0.9.0 contract 1 built 26100").is_err());
        let other = "__drover_engine_installed|drover-engine 0.9.0 contract 2\n";
        assert_eq!(
            read_install(&answer(0, other)).unwrap_err().code(),
            "engine_version"
        );
    }

    #[cfg(unix)]
    mod on_a_machine {
        use super::*;
        use std::fs;
        use std::io::Write;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        use std::path::PathBuf;
        use std::process::{Command, Stdio};

        const EARLIER: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.8.0 contract 1'\n";
        const NEWER: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.0 contract 1'\n";

        struct Machine(tempfile::TempDir);

        impl Machine {
            fn with_an_engine(engine: &[u8]) -> Self {
                let machine = Self(tempfile::tempdir().unwrap());
                fs::create_dir_all(machine.file().parent().unwrap()).unwrap();
                fs::write(machine.file(), engine).unwrap();
                fs::set_permissions(machine.file(), fs::Permissions::from_mode(0o700)).unwrap();
                machine
            }

            fn file(&self) -> PathBuf {
                self.0
                    .path()
                    .join(".local/share/drover/engine/drover-engine")
            }

            fn receives(&self, script: &str, upload: &[u8]) -> ExecOutput {
                let mut shell = Command::new("/bin/sh")
                    .arg("-c")
                    .arg(script)
                    .env("HOME", self.0.path())
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut input = shell.stdin.take().unwrap();
                if let Err(error) = input.write_all(upload) {
                    assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
                }
                drop(input);
                let output = shell.wait_with_output().unwrap();
                ExecOutput {
                    status: output.status.code().map(|code| code as u32),
                    stdout: String::from_utf8(output.stdout).unwrap(),
                    stderr: String::from_utf8(output.stderr).unwrap(),
                }
            }

            fn says(&self, script: &str) -> String {
                self.receives(script, b"").stdout
            }

            fn folder(&self) -> Vec<String> {
                let entries = fs::read_dir(self.file().parent().unwrap()).unwrap();
                entries
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect()
            }

            fn identity(&self) -> (u64, Vec<u8>) {
                let file = self.file();
                (
                    fs::symlink_metadata(&file).unwrap().ino(),
                    fs::read(&file).unwrap(),
                )
            }
        }

        fn digest(bytes: &[u8]) -> String {
            use sha2::{Digest, Sha256};
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }

        fn replacement(upload: &[u8], installed: Version) -> String {
            replace_command(&digest(upload), installed, "0.9.0").unwrap()
        }

        #[test]
        fn an_older_engine_is_replaced_by_the_one_that_was_checked() {
            let machine = Machine::with_an_engine(EARLIER);
            let survey = machine.says(&survey_command());
            assert!(survey.starts_with("__drover_engine_present|drover-engine 0.8.0 contract 1\n"));
            let output = machine.receives(&replacement(NEWER, (0, 8, 0)), NEWER);
            assert_eq!(
                output.stdout,
                "__drover_engine_installed|drover-engine 0.9.0 contract 1\n"
            );
            assert!(read_install(&output).is_ok());
            assert_eq!(fs::read(machine.file()).unwrap(), NEWER);
            let rights = fs::metadata(machine.file()).unwrap().permissions().mode();
            assert_eq!(rights & 0o7777, 0o700);
            assert_eq!(machine.folder(), ["drover-engine"]);
        }

        #[test]
        fn a_replacement_that_fails_leaves_the_engine_in_place_untouched() {
            let machine = Machine::with_an_engine(EARLIER);
            let kept = machine.identity();
            let other_contract: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.0 contract 2'\n";
            let other_version: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.1 contract 1'\n";
            let silent: &[u8] = b"#!/bin/sh\nexit 0\n";
            let failing: &[u8] = b"#!/bin/sh\necho 'drover-engine 0.9.0 contract 1'\nexit 1\n";
            let not_a_program: &[u8] = b"\x7fELF and nothing that runs";
            let truncated = replace_command(&digest(NEWER), (0, 8, 0), "0.9.0").unwrap();
            let attempts = [
                (
                    truncated,
                    &NEWER[..NEWER.len() / 2],
                    "copy on the machine differs",
                ),
                (
                    replacement(other_contract, (0, 8, 0)),
                    other_contract,
                    "could not run",
                ),
                (
                    replacement(other_version, (0, 8, 0)),
                    other_version,
                    "could not run",
                ),
                (replacement(silent, (0, 8, 0)), silent, "could not run"),
                (replacement(failing, (0, 8, 0)), failing, "could not run"),
                (
                    replacement(not_a_program, (0, 8, 0)),
                    not_a_program,
                    "could not run",
                ),
                (
                    replacement(NEWER, (0, 7, 0)),
                    NEWER,
                    "not the one that was found",
                ),
            ];
            for (script, upload, reason) in attempts {
                let output = machine.receives(&script, upload);
                let refused = read_install(&output).unwrap_err();
                assert_eq!(refused.code(), "engine_install_failed");
                assert!(refused.to_string().contains(reason), "{refused} {reason}");
                assert_eq!(machine.identity(), kept, "{reason}");
                assert_eq!(machine.folder(), ["drover-engine"], "{reason}");
            }
        }

        #[test]
        fn a_replacement_installs_nothing_where_no_engine_file_is() {
            let machine = Machine::with_an_engine(EARLIER);
            let aside = machine.0.path().join("aside");
            fs::rename(machine.file(), &aside).unwrap();
            let script = replacement(NEWER, (0, 8, 0));
            let refused = read_install(&machine.receives(&script, NEWER)).unwrap_err();
            assert!(refused.to_string().contains("no longer there"), "{refused}");
            assert!(machine.folder().is_empty());
            std::os::unix::fs::symlink(&aside, machine.file()).unwrap();
            let refused = read_install(&machine.receives(&script, NEWER)).unwrap_err();
            assert!(refused.to_string().contains("no longer there"), "{refused}");
            assert_eq!(fs::read(&aside).unwrap(), EARLIER);
            assert_eq!(machine.folder(), ["drover-engine"]);
            let bare = Machine(tempfile::tempdir().unwrap());
            let refused = read_install(&bare.receives(&script, NEWER)).unwrap_err();
            assert_eq!(refused.code(), "engine_install_failed");
            assert!(!bare.0.path().join(".local").exists());
        }

        #[test]
        fn surveying_and_installing_where_an_engine_is_change_nothing() {
            let machine = Machine::with_an_engine(EARLIER);
            let kept = machine.identity();
            machine.says(&survey_command());
            let install = install_command(&digest(NEWER)).unwrap();
            let refused = read_install(&machine.receives(&install, NEWER)).unwrap_err();
            assert!(refused.to_string().contains("placed there meanwhile"));
            assert_eq!(machine.identity(), kept);
            assert_eq!(machine.folder(), ["drover-engine"]);
        }
    }
}
