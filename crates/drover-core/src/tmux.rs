use crate::error::CoreError;
use crate::names::{
    parse_tmux_name, quote_directory, sh_quote, tmux_name, validate_tmux_name, TabKind,
};
use serde::Serialize;

pub const NO_TMUX_MARKER: &str = "__drover_no_tmux";
pub const NO_DIRECTORY_MARKER: &str = "__drover_no_directory";
pub const NAME_TAKEN_MARKER: &str = "__drover_name_taken";
const NOW_MARKER: &str = "__drover_now";
const GUARD: &str = "command -v tmux >/dev/null 2>&1 || { echo __drover_no_tmux; exit 0; }";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub tmux_name: String,
    pub kind: TabKind,
    pub index: u32,
    pub attached: bool,
    pub idle_seconds: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub name: String,
    pub directory: String,
    pub tabs: Vec<Tab>,
}

pub fn list_command() -> String {
    format!(
        "{GUARD}; tmux list-sessions -F '#{{session_name}}|#{{session_attached}}|#{{session_activity}}|#{{session_path}}' 2>/dev/null; echo \"{NOW_MARKER}|$(date +%s)\""
    )
}

pub fn parse_list(output: &str) -> Result<Vec<Session>, CoreError> {
    if output.lines().any(|line| line.trim() == NO_TMUX_MARKER) {
        return Err(CoreError::TmuxMissing);
    }
    let now: u64 = output
        .lines()
        .filter_map(|line| line.strip_prefix(&format!("{NOW_MARKER}|")))
        .filter_map(|value| value.trim().parse().ok())
        .next_back()
        .unwrap_or(0);
    let mut sessions: Vec<Session> = Vec::new();
    for line in output.lines() {
        let fields: Vec<&str> = line.splitn(4, '|').collect();
        if fields.len() != 4 {
            continue;
        }
        let Some(tab_name) = parse_tmux_name(fields[0]) else {
            continue;
        };
        let activity: u64 = fields[2].parse().unwrap_or(now);
        let tab = Tab {
            tmux_name: fields[0].to_string(),
            kind: tab_name.kind,
            index: tab_name.index,
            attached: fields[1] != "0",
            idle_seconds: now.saturating_sub(activity),
        };
        match sessions.iter_mut().find(|s| s.name == tab_name.session) {
            Some(session) => session.tabs.push(tab),
            None => sessions.push(Session {
                name: tab_name.session,
                directory: fields[3].to_string(),
                tabs: vec![tab],
            }),
        }
    }
    for session in &mut sessions {
        session.tabs.sort_by_key(|t| (t.index, t.kind.as_str()));
    }
    sessions.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(sessions)
}

pub fn next_index(sessions: &[Session], session: &str) -> u32 {
    sessions
        .iter()
        .filter(|s| s.name == session)
        .flat_map(|s| s.tabs.iter())
        .map(|t| t.index)
        .max()
        .unwrap_or(0)
        + 1
}

pub fn create_command(
    tmux_name: &str,
    directory: Option<&str>,
    cols: u32,
    rows: u32,
) -> Result<String, CoreError> {
    let tab = validate_tmux_name(tmux_name)?;
    let cols = cols.clamp(20, 500);
    let rows = rows.clamp(5, 300);
    let mut script = format!("{GUARD}; ");
    let mut start = format!("tmux -u new-session -d -s {tmux_name} -x {cols} -y {rows}");
    if let Some(directory) = directory.map(str::trim).filter(|d| !d.is_empty()) {
        let quoted = quote_directory(directory)?;
        script.push_str(&format!(
            "[ -d {quoted} ] || {{ echo {NO_DIRECTORY_MARKER}; exit 0; }}; "
        ));
        start.push_str(&format!(" -c {quoted}"));
    }
    script.push_str(&start);
    for option in ["mouse on", "status off"] {
        script.push_str(&format!(
            " && tmux set-option -t {tmux_name} {option} >/dev/null"
        ));
    }
    if let Some(launch) = tab.kind.launch_command() {
        script.push_str(&format!(
            " && tmux send-keys -t {tmux_name} -l {} && tmux send-keys -t {tmux_name} Enter",
            sh_quote(launch)
        ));
    }
    Ok(script)
}

pub fn rename_command(session: &str, tabs: &[Tab]) -> Result<String, CoreError> {
    let mut checks = Vec::new();
    let mut renames = Vec::new();
    for tab in tabs {
        validate_tmux_name(&tab.tmux_name)?;
        let renamed = tmux_name(session, tab.kind, tab.index)?;
        checks.push(format!(
            "tmux has-session -t '={renamed}' 2>/dev/null && {{ echo {NAME_TAKEN_MARKER}; exit 0; }}"
        ));
        let current = &tab.tmux_name;
        renames.push(format!(
            "{{ ! tmux has-session -t '={current}' 2>/dev/null || tmux rename-session -t '={current}' {renamed}; }}"
        ));
    }
    Ok(format!(
        "{GUARD}; {}; {}",
        checks.join("; "),
        renames.join(" && ")
    ))
}

pub fn kill_command(tmux_name: &str) -> Result<String, CoreError> {
    validate_tmux_name(tmux_name)?;
    Ok(format!("tmux kill-session -t '={tmux_name}'"))
}

pub fn attach_command(tmux_name: &str) -> Result<String, CoreError> {
    validate_tmux_name(tmux_name)?;
    Ok(format!("exec tmux -u attach-session -t '={tmux_name}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_groups_tabs_by_session_and_skips_foreign_sessions() {
        let output = "drv_api_claude_1|1|1000|/srv/api\nmain|0|900|/home/dev\ndrv_api_bash_2|0|940|/srv/api\ndrv_web_opencode_1|0|1000|/srv/we|b\n__drover_now|1000\n";
        let sessions = parse_list(output).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].name, "api");
        assert_eq!(sessions[0].directory, "/srv/api");
        assert_eq!(sessions[0].tabs.len(), 2);
        assert!(sessions[0].tabs[0].attached);
        assert_eq!(sessions[0].tabs[1].idle_seconds, 60);
        assert_eq!(sessions[1].directory, "/srv/we|b");
        assert_eq!(next_index(&sessions, "api"), 3);
        assert_eq!(next_index(&sessions, "new"), 1);
    }

    #[test]
    fn list_reports_missing_tmux_and_empty_server() {
        assert!(matches!(
            parse_list("__drover_no_tmux\n"),
            Err(CoreError::TmuxMissing)
        ));
        assert!(parse_list("__drover_now|5\n").unwrap().is_empty());
    }

    #[test]
    fn create_command_quotes_the_directory_and_starts_the_agent() {
        let command = create_command("drv_api_claude_1", Some("~/it's here"), 120, 40).unwrap();
        assert!(command.contains("-c \"$HOME\"/'it'\\''s here'"));
        assert!(command.contains("send-keys -t drv_api_claude_1 -l 'claude'"));
        assert!(command.contains("set-option -t drv_api_claude_1 status off"));
        let bash = create_command("drv_api_bash_2", None, 1, 1).unwrap();
        assert!(bash.contains("-x 20 -y 5"));
        assert!(!bash.contains("send-keys"));
    }

    #[test]
    fn renaming_checks_every_new_name_before_touching_any() {
        let sessions = parse_list("drv_api_bash_1|0|1|/srv\ndrv_api_claude_2|0|1|/srv\n").unwrap();
        let command = rename_command("web", &sessions[0].tabs).unwrap();
        let last_check = command.find("has-session -t '=drv_web_claude_2'").unwrap();
        let first_rename = command.find("rename-session").unwrap();
        assert!(last_check < first_rename);
        assert!(command.contains("rename-session -t '=drv_api_bash_1' drv_web_bash_1; } && "));
        assert!(rename_command("a;id", &sessions[0].tabs).is_err());
    }

    #[test]
    fn commands_refuse_names_that_are_not_drover_tabs() {
        assert!(create_command("main; rm -rf ~", None, 80, 24).is_err());
        assert!(kill_command("main").is_err());
        assert!(attach_command("drv_a_bash_1;id").is_err());
    }
}
