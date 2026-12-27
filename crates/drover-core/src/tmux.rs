use crate::engine_cli;
use crate::error::CoreError;
use crate::names::{
    automatic_name, automatic_number, parse_tmux_name, quote_directory, sh_quote, tmux_name,
    valid_title, validate_tmux_name, TabKind,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub const NO_TMUX_MARKER: &str = "__drover_no_tmux";
pub const NO_DIRECTORY_MARKER: &str = "__drover_no_directory";
pub const NAME_TAKEN_MARKER: &str = "__drover_name_taken";
const NOW_MARKER: &str = "__drover_now";
const SESSION_MARKER: &str = "//";
const FOREGROUND_MARKER: &str = "__drover_foreground";
const STARTING_SECONDS: u64 = 10;
const FOREGROUND_FILTER: &str = r#"$1 == $2 && $2 == $3 { p = $5; sub(/.*\//, "", p); if (p ~ /^(node|bun|sh|bash)$/) { p = ""; for (i = 6; i <= 8; i++) if ($i != "" && substr($i, 1, 1) != "-") { p = $i; break } sub(/.*\//, "", p) } if (p == "claude" || p == "opencode") print "__drover_foreground|" $4 "|" p }"#;
const HAS_TMUX: &str = "command -v tmux >/dev/null 2>&1";

fn guard() -> String {
    format!(
        "{}; [ -n \"$e\" ] || {HAS_TMUX} || {{ echo {NO_TMUX_MARKER}; exit 0; }}",
        engine_cli::LOCATE
    )
}

pub fn check_command() -> String {
    guard()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub tmux_name: String,
    pub kind: TabKind,
    pub index: u32,
    pub attached: bool,
    pub idle_seconds: u64,
    pub title: String,
    pub directory: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub name: String,
    pub label: String,
    #[serde(skip)]
    pub order: Option<u32>,
    pub tabs: Vec<Tab>,
}

pub fn list_command() -> String {
    format!(
        "{}; {}; ! {HAS_TMUX} || {{ tmux -u list-sessions -F '{SESSION_MARKER}|#{{session_name}}|#{{session_attached}}|#{{session_activity}}|#{{session_created}}|#{{pane_tty}}|#{{pane_current_command}}|#{{@drover_order}}|#{{@drover_title}}|#{{?pane_current_path,#{{pane_current_path}},#{{session_path}}}}' 2>/dev/null; ps -A -ww -o pid= -o pgid= -o tpgid= -o tty= -o args= 2>/dev/null | awk '{FOREGROUND_FILTER}'; }}; echo \"{NOW_MARKER}|$(date +%s)\"",
        guard(),
        engine_cli::LIST
    )
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn agent(word: &str) -> Option<TabKind> {
    TabKind::parse(program(word)).filter(|kind| *kind != TabKind::Bash)
}

fn running_kind(current: &str, foreground: &str) -> Option<TabKind> {
    agent(current).or_else(|| agent(foreground.trim()))
}

fn folder_name(directory: &str) -> &str {
    let trimmed = directory.trim_end_matches('/');
    match trimmed.rsplit('/').next() {
        Some(name) if !name.is_empty() => name,
        _ => "/",
    }
}

fn label_sessions(sessions: &mut [Session]) {
    let mut taken: HashSet<String> = sessions
        .iter()
        .filter(|session| automatic_number(&session.name).is_none())
        .map(|session| session.name.clone())
        .collect();
    for session in sessions {
        if automatic_number(&session.name).is_none() {
            session.label = session.name.clone();
            continue;
        }
        let folder = session
            .tabs
            .first()
            .map_or("/", |tab| folder_name(&tab.directory))
            .to_string();
        let mut label = folder.clone();
        let mut suffix = 1;
        while !taken.insert(label.clone()) {
            suffix += 1;
            label = format!("{folder}-{suffix}");
        }
        session.label = label;
    }
}

pub fn parse_list(output: &str) -> Result<Vec<Session>, CoreError> {
    if output.lines().any(|line| line.trim() == NO_TMUX_MARKER) {
        return Err(CoreError::TmuxMissing);
    }
    engine_cli::check_listed(output)?;
    let now: u64 = output
        .lines()
        .filter_map(|line| line.strip_prefix(&format!("{NOW_MARKER}|")))
        .filter_map(|value| value.trim().parse().ok())
        .next_back()
        .unwrap_or(0);
    let leaders: HashMap<&str, &str> = output
        .lines()
        .filter_map(|line| line.strip_prefix(&format!("{FOREGROUND_MARKER}|")))
        .filter_map(|rest| rest.split_once('|'))
        .collect();
    let mut sessions: Vec<Session> = Vec::new();
    for line in output.lines() {
        let Some(record) = line
            .strip_prefix(SESSION_MARKER)
            .and_then(|rest| rest.strip_prefix('|'))
        else {
            continue;
        };
        let fields: Vec<&str> = record.splitn(9, '|').collect();
        let [name, attached, activity, created, tty, current, order, title, directory] = fields[..]
        else {
            continue;
        };
        let Some(tab_name) = parse_tmux_name(name) else {
            continue;
        };
        let leader = leaders
            .get(tty.strip_prefix("/dev/").unwrap_or(tty))
            .copied()
            .unwrap_or("");
        let age = now.saturating_sub(created.parse().unwrap_or(now));
        let kind = running_kind(current, leader).unwrap_or(if age < STARTING_SECONDS {
            tab_name.kind
        } else {
            TabKind::Bash
        });
        let tab = Tab {
            tmux_name: name.to_string(),
            kind,
            index: tab_name.index,
            attached: attached != "0",
            idle_seconds: now.saturating_sub(activity.parse().unwrap_or(now)),
            title: title.to_string(),
            directory: directory.to_string(),
        };
        let order = order.parse().ok().filter(|position| *position > 0);
        match sessions.iter_mut().find(|s| s.name == tab_name.session) {
            Some(session) => {
                session.order = session.order.into_iter().chain(order).min();
                session.tabs.push(tab);
            }
            None => sessions.push(Session {
                name: tab_name.session,
                label: String::new(),
                order,
                tabs: vec![tab],
            }),
        }
    }
    for session in &mut sessions {
        session
            .tabs
            .sort_by(|a, b| (a.index, &a.tmux_name).cmp(&(b.index, &b.tmux_name)));
    }
    sessions.sort_by(|a, b| a.name.cmp(&b.name));
    label_sessions(&mut sessions);
    sessions.sort_by_key(|session| session.order.unwrap_or(u32::MAX));
    Ok(sessions)
}

pub fn next_automatic_name(sessions: &[Session]) -> String {
    let highest = sessions
        .iter()
        .filter_map(|session| automatic_number(&session.name))
        .max()
        .unwrap_or(0);
    automatic_name(highest.saturating_add(1))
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
    order: Option<u32>,
    cols: u32,
    rows: u32,
) -> Result<String, CoreError> {
    let tab = validate_tmux_name(tmux_name)?;
    let cols = cols.clamp(20, 500);
    let rows = rows.clamp(5, 300);
    let mut script = format!("{}; ", guard());
    let mut start = format!("tmux -u new-session -d -s {tmux_name} -x {cols} -y {rows}");
    let quoted = directory
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(quote_directory)
        .transpose()?;
    if let Some(quoted) = &quoted {
        script.push_str(&format!(
            "[ -d {quoted} ] || {{ echo {NO_DIRECTORY_MARKER}; exit 0; }}; "
        ));
        start.push_str(&format!(" -c {quoted}"));
    }
    for option in ["mouse on", "status off"] {
        start.push_str(&format!(
            " && tmux set-option -t {tmux_name} {option} >/dev/null"
        ));
    }
    if let Some(position) = order {
        start.push_str(&format!(
            " && tmux set-option -t {tmux_name} @drover_order {position} >/dev/null"
        ));
    }
    if let Some(launch) = tab.kind.launch_command() {
        start.push_str(&format!(
            " && tmux send-keys -t {tmux_name} -l {} && tmux send-keys -t {tmux_name} Enter",
            sh_quote(launch)
        ));
    }
    let engine = engine_cli::new_command(tmux_name, quoted.as_deref(), order, cols, rows)?;
    script.push_str(&format!(
        "if [ -n \"$e\" ]; then {engine}; else {start}; fi"
    ));
    Ok(script)
}

fn either(tmux_name: &str, engine: &str, tmux: &str) -> Result<String, CoreError> {
    Ok(format!(
        "if {}; then {engine}; else {tmux}; fi",
        engine_cli::owns(tmux_name)?
    ))
}

pub fn rename_command(session: &str, tabs: &[Tab]) -> Result<String, CoreError> {
    let mut checks = Vec::new();
    let mut renames = Vec::new();
    for tab in tabs {
        let created = validate_tmux_name(&tab.tmux_name)?;
        let renamed = tmux_name(session, created.kind, created.index)?;
        checks.push(format!(
            "{{ {} || tmux has-session -t '={renamed}' 2>/dev/null; }} && {{ echo {NAME_TAKEN_MARKER}; exit 0; }}",
            engine_cli::owns(&renamed)?
        ));
        let current = &tab.tmux_name;
        renames.push(format!(
            "if {}; then {}; elif tmux has-session -t '={current}' 2>/dev/null; then tmux rename-session -t '={current}' {renamed}; fi",
            engine_cli::owns(current)?,
            engine_cli::rename_command(current, &renamed)?
        ));
    }
    Ok(format!(
        "{}; {}; {}",
        guard(),
        checks.join("; "),
        renames.join(" && ")
    ))
}

pub fn order_command(sessions: &[Session]) -> Result<String, CoreError> {
    let mut writes = Vec::new();
    for (position, session) in (1..).zip(sessions) {
        let names: Vec<&str> = session
            .tabs
            .iter()
            .map(|tab| tab.tmux_name.as_str())
            .collect();
        if !names.is_empty() {
            writes.push(engine_cli::order_command(position, &names)?);
        }
        for name in names {
            writes.push(format!(
                "{{ ! tmux has-session -t '={name}' 2>/dev/null || tmux set-option -t '={name}:' @drover_order {position}; }}"
            ));
        }
    }
    Ok(format!("{}; {}", guard(), writes.join(" && ")))
}

fn tmux_argument(value: &str) -> String {
    match value.strip_suffix(';') {
        Some(rest) => format!("{rest}\\;"),
        None => value.to_string(),
    }
}

pub fn title_command(tmux_name: &str, title: &str) -> Result<String, CoreError> {
    validate_tmux_name(tmux_name)?;
    let engine = engine_cli::title_command(tmux_name, title)?;
    let title = valid_title(title)?;
    let target = format!("-t '={tmux_name}:' @drover_title");
    let tmux = if title.is_empty() {
        format!("tmux -u set-option -u {target}")
    } else {
        let value = sh_quote(&tmux_argument(&title));
        format!("tmux -u set-option {target} {value}")
    };
    Ok(format!(
        "{}; {}",
        guard(),
        either(tmux_name, &engine, &tmux)?
    ))
}

pub fn kill_command(tmux_name: &str) -> Result<String, CoreError> {
    let engine = engine_cli::kill_command(tmux_name)?;
    let tmux = format!("tmux kill-session -t '={tmux_name}'");
    Ok(format!(
        "{}; {}",
        engine_cli::LOCATE,
        either(tmux_name, &engine, &tmux)?
    ))
}

pub fn attach_command(tmux_name: &str, history: u32) -> Result<String, CoreError> {
    let engine = engine_cli::attach_command(tmux_name, history)?;
    let tmux = format!("exec tmux -u attach-session -t '={tmux_name}'");
    Ok(format!(
        "{}; {}",
        engine_cli::LOCATE,
        either(tmux_name, &engine, &tmux)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, created: u64, tty: u32, current: &str, directory: &str) -> String {
        format!("//|{name}|0|1000|{created}|/dev/pts/{tty}|{current}|||{directory}\n")
    }

    fn ordered(name: &str, order: &str, directory: &str) -> String {
        format!("//|{name}|0|1000|1|/dev/pts/1|bash|{order}||{directory}\n")
    }

    fn listing(rows: &str) -> Vec<Session> {
        parse_list(&format!("{rows}__drover_now|1000\n")).unwrap()
    }

    #[test]
    fn list_groups_tabs_by_session_and_skips_foreign_sessions() {
        let output = "//|drv_api_claude_1|1|1000|1|/dev/pts/1|claude|||/srv/api\n//|main|0|900|1|/dev/pts/9|bash|||/home/dev\n//|drv_api_bash_2|0|940|1|/dev/pts/2|bash||logs d'été|/srv/api\n//|drv_web_opencode_1|0|1000|1|/dev/pts/3|opencode|||/srv/we|b\n";
        let sessions = listing(output);
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].name, "api");
        assert_eq!(sessions[0].label, "api");
        assert_eq!(sessions[0].tabs.len(), 2);
        assert!(sessions[0].tabs[0].attached);
        assert_eq!(sessions[0].tabs[1].idle_seconds, 60);
        assert_eq!(sessions[0].tabs[1].directory, "/srv/api");
        assert_eq!(sessions[0].tabs[0].title, "");
        assert_eq!(sessions[0].tabs[1].title, "logs d'été");
        assert_eq!(sessions[1].tabs[0].directory, "/srv/we|b");
        assert_eq!(next_index(&sessions, "api"), 3);
        assert_eq!(next_index(&sessions, "new"), 1);
    }

    #[test]
    fn a_folder_name_with_a_newline_adds_no_session() {
        let rows = row(
            "drv_x_bash_1",
            1,
            4,
            "bash",
            "/srv/a\ndrv_ghost_bash_1|0|1|1|/dev/pts/9|bash|||/",
        );
        let sessions = listing(&rows);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].tabs[0].directory, "/srv/a");
    }

    #[test]
    fn a_tab_shows_the_agent_that_runs_in_it() {
        let cases = [
            ("claude", "", TabKind::Claude),
            ("2.1.358", "claude", TabKind::Claude),
            ("node", "opencode", TabKind::Opencode),
            ("bash", "claude", TabKind::Claude),
            ("vim", "", TabKind::Bash),
            ("bash", "", TabKind::Bash),
        ];
        for (current, leader, expected) in cases {
            let rows = row("drv_x_bash_1", 1, 4, current, "/srv");
            let sessions = listing(&format!("{rows}__drover_foreground|pts/4|{leader}   \n"));
            assert_eq!(sessions[0].tabs[0].kind, expected, "{current} / {leader}");
        }
        let elsewhere = format!(
            "{}__drover_foreground|pts/5|claude\n",
            row("drv_x_bash_1", 1, 4, "bash", "/srv")
        );
        assert_eq!(listing(&elsewhere)[0].tabs[0].kind, TabKind::Bash);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_name_of_an_agent_leaves_the_machine() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let processes = [
            "10 10 10 pts/1 node /usr/local/bin/opencode --token not-to-be-read",
            "11 11 11 pts/2 mysql -pnot-to-be-read",
            "12 12 12 pts/3 /bin/bash /tmp/claude",
            "13 13 13 pts/4 node server.js claude",
            "14 14 14 pts/5 node --flag /x/claude",
            "15 14 14 pts/6 claude",
        ];
        let mut filter = Command::new("awk")
            .arg(FOREGROUND_FILTER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        filter
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{}\n", processes.join("\n")).as_bytes())
            .unwrap();
        let output = filter.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "__drover_foreground|pts/1|opencode\n__drover_foreground|pts/3|claude\n__drover_foreground|pts/5|claude\n"
        );
    }

    #[test]
    fn a_tab_that_just_started_keeps_the_kind_it_was_created_with() {
        let old = listing(&row("drv_x_claude_1", 1, 1, "bash", "/srv"));
        assert_eq!(old[0].tabs[0].kind, TabKind::Bash);
        let new = listing(&row("drv_x_claude_1", 995, 1, "bash", "/srv"));
        assert_eq!(new[0].tabs[0].kind, TabKind::Claude);
    }

    #[test]
    fn automatic_sessions_are_labelled_by_folder_without_collisions() {
        let rows = [
            row("drv_auto--1_bash_1", 1, 1, "bash", "/srv/api"),
            row("drv_auto--2_bash_1", 1, 2, "bash", "/home/dev/api/"),
            row("drv_api_bash_1", 1, 3, "bash", "/srv/other"),
            row("drv_auto--3_bash_1", 1, 4, "bash", "/"),
            row("drv_auto--4_bash_2", 1, 5, "bash", "/tmp/second"),
            row("drv_auto--4_bash_1", 1, 6, "bash", "/srv/Mon été|2"),
        ]
        .concat();
        let sessions = listing(&rows);
        let labels: Vec<(&str, &str)> = sessions
            .iter()
            .map(|session| (session.name.as_str(), session.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                ("api", "api"),
                ("auto--1", "api-2"),
                ("auto--2", "api-3"),
                ("auto--3", "/"),
                ("auto--4", "Mon été|2"),
            ]
        );
        assert_eq!(next_automatic_name(&sessions), "auto--5");
        assert_eq!(next_automatic_name(&[]), "auto--1");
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
        let command =
            create_command("drv_api_claude_1", Some("~/it's here"), None, 120, 40).unwrap();
        assert!(command.contains("-c \"$HOME\"/'it'\\''s here'"));
        assert!(command.contains("send-keys -t drv_api_claude_1 -l 'claude'"));
        assert!(command.contains("set-option -t drv_api_claude_1 status off"));
        let bash = create_command("drv_api_bash_2", None, None, 1, 1).unwrap();
        assert!(bash.contains("-x 20 -y 5"));
        assert!(!bash.contains("send-keys"));
        assert!(!bash.contains("@drover_order"));
        let placed = create_command("drv_api_bash_3", None, Some(2), 80, 24).unwrap();
        assert!(placed.contains("set-option -t drv_api_bash_3 @drover_order 2"));
    }

    #[test]
    fn ordered_sessions_come_first_and_keep_their_labels() {
        let rows = [
            ordered("drv_alpha_bash_1", "", "/srv"),
            ordered("drv_auto--1_bash_1", "", "/srv/dev"),
            ordered("drv_auto--2_bash_1", "2", "/home/dev|x/dev"),
            ordered("drv_auto--2_bash_2", "", "/srv"),
            ordered("drv_zulu_bash_1", "3", "/srv"),
            ordered("drv_zulu_bash_2", "1", "/srv"),
            ordered("drv_beta_bash_1", "junk", "/srv"),
            ordered("drv_beta_bash_2", "0", "/srv"),
        ]
        .concat();
        let sessions = listing(&rows);
        let shown: Vec<(&str, &str, Option<u32>)> = sessions
            .iter()
            .map(|session| (session.name.as_str(), session.label.as_str(), session.order))
            .collect();
        assert_eq!(
            shown,
            [
                ("zulu", "zulu", Some(1)),
                ("auto--2", "dev-2", Some(2)),
                ("alpha", "alpha", None),
                ("auto--1", "dev", None),
                ("beta", "beta", None),
            ]
        );
        assert_eq!(sessions[1].tabs[0].directory, "/home/dev|x/dev");
    }

    #[test]
    fn the_order_is_written_on_every_tab_of_each_session() {
        let mut sessions = listing(&format!(
            "{}{}{}",
            ordered("drv_web_bash_1", "", "/srv"),
            ordered("drv_web_claude_2", "", "/srv"),
            ordered("drv_api_bash_1", "", "/srv")
        ));
        sessions.reverse();
        let command = order_command(&sessions).unwrap();
        assert!(command.contains("set-option -t '=drv_web_bash_1:' @drover_order 1; } && "));
        assert!(command.contains("set-option -t '=drv_web_claude_2:' @drover_order 1; } && "));
        assert!(command.ends_with("set-option -t '=drv_api_bash_1:' @drover_order 2; }"));
        sessions[0].tabs[0].tmux_name = "main;id".to_string();
        assert!(order_command(&sessions).is_err());
    }

    #[test]
    fn renaming_checks_every_new_name_before_touching_any() {
        let sessions = listing(&format!(
            "{}{}",
            row("drv_api_bash_1", 1, 1, "claude", "/srv"),
            row("drv_api_claude_2", 1, 2, "bash", "/srv")
        ));
        let command = rename_command("web", &sessions[0].tabs).unwrap();
        let last_check = command.find("has-session -t '=drv_web_claude_2'").unwrap();
        let first_rename = command.find("rename-session").unwrap();
        assert!(last_check < first_rename);
        assert!(command.contains("rename-session -t '=drv_api_bash_1' drv_web_bash_1; fi && "));
        let engine_check = command
            .find("{ own drv_web_claude_2 || tmux has-session")
            .unwrap();
        let engine_rename = command
            .find("then \"$e\" rename drv_api_bash_1 drv_web_bash_1; elif")
            .unwrap();
        assert!(engine_check < engine_rename);
        assert!(rename_command("a;id", &sessions[0].tabs).is_err());
    }

    #[test]
    fn a_tab_title_is_quoted_bounded_and_removable() {
        let command = title_command("drv_api_bash_1", "  l'été #{x}; rm ~  ").unwrap();
        assert!(command.ends_with(
            "then \"$e\" title drv_api_bash_1 'l'\\''été #{x}; rm ~'; else tmux -u set-option -t '=drv_api_bash_1:' @drover_title 'l'\\''été #{x}; rm ~'; fi"
        ));
        let trailing = title_command("drv_api_bash_1", "a;").unwrap();
        assert!(trailing.ends_with("@drover_title 'a\\;'; fi"));
        assert!(trailing.contains("then \"$e\" title drv_api_bash_1 'a;'; else"));
        let removed = title_command("drv_api_bash_1", "  ").unwrap();
        assert!(removed.ends_with(
            "then \"$e\" title drv_api_bash_1; else tmux -u set-option -u -t '=drv_api_bash_1:' @drover_title; fi"
        ));
        assert!(title_command("drv_api_bash_1", &"é".repeat(64)).is_ok());
        for refused in ["a|b", "a\nb", "a\u{1b}[31m", &"a".repeat(65)] {
            assert!(
                title_command("drv_api_bash_1", refused).is_err(),
                "{refused:?}"
            );
        }
        assert!(title_command("main", "a").is_err());
    }

    #[test]
    fn commands_refuse_names_that_are_not_drover_tabs() {
        assert!(create_command("main; rm -rf ~", None, None, 80, 24).is_err());
        assert!(kill_command("main").is_err());
        assert!(attach_command("drv_a_bash_1;id", 5000).is_err());
    }

    #[test]
    fn a_machine_with_neither_the_engine_nor_tmux_is_told_apart_before_anything_runs() {
        let guard = format!(
            "{}; [ -n \"$e\" ] || command -v tmux >/dev/null 2>&1 || {{ echo __drover_no_tmux; exit 0; }}; ",
            engine_cli::LOCATE
        );
        assert!(guard.starts_with(
            "e=\"$HOME/.local/share/drover/engine/drover-engine\"; [ -x \"$e\" ] || e=; own() {"
        ));
        assert_eq!(format!("{}; ", check_command()), guard);
        let commands = [
            list_command(),
            create_command("drv_api_bash_1", None, None, 80, 24).unwrap(),
            title_command("drv_api_bash_1", "a").unwrap(),
            order_command(&listing(&ordered("drv_api_bash_1", "", "/srv"))).unwrap(),
            rename_command(
                "web",
                &listing(&ordered("drv_api_bash_1", "", "/srv"))[0].tabs,
            )
            .unwrap(),
        ];
        for command in commands {
            assert!(command.starts_with(&guard), "{command}");
        }
    }

    #[test]
    fn a_new_tab_goes_to_the_engine_when_it_is_installed_and_to_tmux_otherwise() {
        let command =
            create_command("drv_api_claude_1", Some("~/it's; $(id)"), Some(2), 9999, 1).unwrap();
        assert!(command.contains("[ -d \"$HOME\"/'it'\\''s; $(id)' ] || { echo __drover_no_directory; exit 0; }; if [ -n \"$e\" ]; then \"$e\" new drv_api_claude_1 --cols 500 --rows 5 --directory \"$HOME\"/'it'\\''s; $(id)' --order 2; else tmux -u new-session -d -s drv_api_claude_1 -x 500 -y 5 -c \"$HOME\"/'it'\\''s; $(id)' && "));
        assert!(command.ends_with("tmux send-keys -t drv_api_claude_1 Enter; fi"));
        assert!(create_command("drv_api_bash_1", Some("/srv/a\nb"), None, 80, 24).is_err());
    }

    #[test]
    fn a_tab_is_reached_where_it_lives() {
        let owned = "if own drv_api_bash_1; then ";
        let attach = attach_command("drv_api_bash_1", 5000).unwrap();
        assert!(attach.ends_with(&format!(
            "{owned}exec \"$e\" attach drv_api_bash_1 --history 5000; else exec tmux -u attach-session -t '=drv_api_bash_1'; fi"
        )));
        let kill = kill_command("drv_api_bash_1").unwrap();
        assert!(kill.ends_with(&format!(
            "{owned}\"$e\" kill drv_api_bash_1; else tmux kill-session -t '=drv_api_bash_1'; fi"
        )));
        assert!(!attach.contains("__drover_no_tmux") && !kill.contains("__drover_no_tmux"));
    }

    #[test]
    fn the_order_reaches_the_engine_and_tmux() {
        let sessions = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "", "/srv"),
            ordered("drv_web_claude_2", "", "/srv")
        ));
        let command = order_command(&sessions).unwrap();
        assert!(command.contains("{ [ -z \"$e\" ] || \"$e\" order 1 drv_web_bash_1 drv_web_claude_2; } && { ! tmux has-session -t '=drv_web_bash_1' 2>/dev/null || "));
    }

    #[test]
    fn the_list_of_the_engine_is_read_like_the_list_of_tmux() {
        let output = "__drover_engine|drover-engine 0.7.0 contract 1\n//|drv_api_bash_1|1|990|100|/dev/pts/3|claude|2|l'été; $(id)|/srv/a|pi\n//|drv_api_bash_2|0|1000|998|/dev/pts/4||2||/srv/api\n//|main|0|1000|1|/dev/pts/5||||/srv\n__drover_now|1000\n//|drv_old_bash_1|0|940|1|/dev/pts/9|bash|||/home/dev\n__drover_now|1000\n";
        let sessions = parse_list(output).unwrap();
        assert_eq!(sessions.len(), 2);
        let api = &sessions[0];
        assert_eq!((api.name.as_str(), api.order), ("api", Some(2)));
        assert_eq!(api.tabs[0].kind, TabKind::Claude);
        assert!(api.tabs[0].attached);
        assert_eq!(api.tabs[0].idle_seconds, 10);
        assert_eq!(api.tabs[0].title, "l'été; $(id)");
        assert_eq!(api.tabs[0].directory, "/srv/a|pi");
        assert_eq!(api.tabs[1].kind, TabKind::Bash);
        assert!(!api.tabs[1].attached);
        assert_eq!(sessions[1].name, "old");
        assert_eq!(next_index(&sessions, "api"), 3);
    }

    #[test]
    fn an_engine_of_another_contract_is_reported_and_not_driven() {
        let output = "__drover_engine|drover-engine 0.9.0 contract 2\n//|drv_api_bash_1|0|1|1|/dev/pts/3||||/srv\n__drover_now|5\n";
        assert!(matches!(parse_list(output), Err(CoreError::EngineVersion)));
        assert!(list_command().contains(
            "[ -z \"$e\" ] || { echo \"__drover_engine|$(\"$e\" version 2>/dev/null)\"; \"$e\" list 2>/dev/null || echo __drover_engine_failed; }; ! command -v tmux >/dev/null 2>&1 || { tmux -u list-sessions"
        ));
    }
}
