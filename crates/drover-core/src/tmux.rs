use crate::engine_cli;
use crate::error::CoreError;
use crate::names::{
    automatic_name, automatic_number, parse_tmux_name, quote_directory, sh_quote, tmux_name,
    typed_name, valid_title, validate_tmux_name, TabKind, AGENT_COMMANDS,
};
use crate::shared::{shareable_name, Due, Held, Sharing, HELD_MAX, RANK_MAX};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub const NO_TMUX_MARKER: &str = "__drover_no_tmux";
pub const NO_DIRECTORY_MARKER: &str = "__drover_no_directory";
pub const NAME_TAKEN_MARKER: &str = "__drover_name_taken";
const NOW_MARKER: &str = "__drover_now";
const SESSION_MARKER: &str = "//";
const STATE_MARKER: &str = "//state";
const TMUX_ROWS_MARKER: &str = "__drover_tmux";
const FOREGROUND_MARKER: &str = "__drover_foreground";
const STARTING_SECONDS: u64 = 10;
const ACCOUNT_MARKER: &str = "__drover_machine_account";
const NAME_MARKER: &str = "__drover_machine_name";
const RANK_MARKER: &str = "__drover_machine_rank";
const MACHINE_FILES: &str = r#"_m=; IFS= read -r _m 2>/dev/null </etc/machine-id; case "$_m" in *[!0-9a-fA-F]*) _m=;; esac; [ ${#_m} -eq 32 ] || _m=default; _d="$HOME/.local/share/drover/machine/$_m""#;
const FOREGROUND_LEADER: &str = r#"$1 == $2 && $2 == $3 { p = $5; sub(/.*\//, "", p); if (p ~ /^(node|bun|sh|bash|python|python3|python3[.][0-9]+)$/) { p = ""; for (i = 6; i <= 8; i++) if ($i != "" && substr($i, 1, 1) != "-") { p = $i; break } sub(/.*\//, "", p) } k = "";"#;
const FOREGROUND_FOUND: &str = r#" if (k != "") print "__drover_foreground|" $4 "|" k "|" $1 }"#;
const AGENT_MARKER: &str = "__drover_agent";
const ANSWERED_MARKER: &str = "__drover_agents";
const AGENT_FILTER: &str = r#"{ n = length($0); for (i = 1; i <= n; i++) { c = substr($0, i, 1); if (s) { if (c == "\\") i++; else if (c == "\"") { s = 0; if (d == 2 && o) { if (!a) k = t; else if (k == "status") u = t; else if (k == "waitingFor") w = t } } else if (length(t) < 32) t = t c; continue } if (c == "\"") { s = 1; t = ""; continue } if (c == "{" || c == "[") { d++; if (d == 1) l = (c == "["); if (d == 2) { o = (l && c == "{"); a = 0; k = ""; p = ""; u = ""; w = "" } continue } if (c == "}" || c == "]") { if (d == 2 && o && c == "}") { o = 0; m = ""; if (u == "waiting" && (w == "permission prompt" || w == "sandbox request")) m = "permission"; if (u == "waiting" && w == "input needed") m = "question"; if (p ~ /^[0-9]+$/ && length(p) < 10 && (u == "busy" || u == "waiting" || u == "idle")) print "__drover_agent|" p "|" u "|" m } d--; if (d == 0) { if (l) print "__drover_agents"; exit } continue } if (d != 2 || !o) continue; if (c == ":") a = 1; else if (c == ",") { a = 0; k = "" } else if (a && k == "pid" && c !~ /[ \t\r]/) p = p c } }"#;
const CLAUDE_QUESTION: &str = r#"if command -v timeout >/dev/null 2>&1; then _claude="$(command -v claude 2>/dev/null)"; case "$_claude" in /*) ;; *) _claude="$HOME/.local/bin/claude";; esac; [ ! -x "$_claude" ] || { _mawk=; case "$(awk -W version 2>&1 </dev/null)" in mawk*) _mawk="-W interactive";; esac; (cd / && CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 exec timeout -k 1 3 "$_claude" agents --json </dev/null 2>/dev/null) | LC_ALL=C timeout -k 1 5 awk $_mawk"#;
const HAS_TMUX: &str = "command -v tmux >/dev/null 2>&1";
const SILENT_EXIT: &str = "exit 1";

fn guard() -> String {
    format!(
        "{}; [ \"$x\" != lost ] || {{ {}; }}; [ -n \"$e\" ] || [ \"$x\" = other ] || {HAS_TMUX} || {{ [ -n \"$x\" ] && echo {} || echo {NO_TMUX_MARKER}; exit 0; }}",
        engine_cli::locate(),
        engine_cli::LOST,
        engine_cli::UNUSABLE_MARKER
    )
}

fn verdict(offered: Option<&str>) -> String {
    let unusable = engine_cli::UNUSABLE_MARKER;
    let without_engine = match offered {
        Some(system) => format!(
            r#"elif [ "$(uname -sm)" = {} ]; then r=1; if [ "$x" = unusable ]; then echo {unusable}; else echo {}; fi; elif ! {HAS_TMUX}; then r=1; echo {NO_TMUX_MARKER}"#,
            sh_quote(system),
            engine_cli::REQUIRED_MARKER
        ),
        None => format!(
            r#"elif ! {HAS_TMUX}; then r=1; if [ "$x" = unusable ]; then echo {unusable}; else echo {NO_TMUX_MARKER}; fi"#
        ),
    };
    format!(
        r#"r=; case "$x" in lost) r=1; if [ -e {} ]; then echo {}; else echo {}; fi;; other) r=1; echo {};; *) if [ -n "$e" ]; then :; {without_engine}; fi;; esac"#,
        engine_cli::PATH,
        engine_cli::FAILED_MARKER,
        engine_cli::LOST_MARKER,
        engine_cli::OTHER_MARKER
    )
}

fn survey(offered: Option<&str>) -> String {
    format!("{}; {}", engine_cli::locate(), verdict(offered))
}

pub fn check_command(offered: Option<&str>) -> String {
    survey(offered)
}

fn marks(output: &str, marker: &str) -> bool {
    output.lines().any(|line| line.trim() == marker)
}

pub fn refusal(output: &str) -> Result<(), CoreError> {
    if marks(output, NO_TMUX_MARKER) {
        return Err(CoreError::TmuxMissing);
    }
    engine_cli::check_listed(output)
}

pub fn started_in_tmux(output: &str) -> bool {
    marks(output, TMUX_ROWS_MARKER)
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StateName {
    Working,
    Waiting,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StateKind {
    Permission,
    Question,
    Auth,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct TabState {
    pub name: StateName,
    pub kind: Option<StateKind>,
    pub since: u64,
}

fn state_name(word: &str) -> Option<StateName> {
    match word {
        "working" => Some(StateName::Working),
        "waiting" => Some(StateName::Waiting),
        "done" => Some(StateName::Done),
        "failed" => Some(StateName::Failed),
        _ => None,
    }
}

fn state_kind(word: &str) -> Option<StateKind> {
    match word {
        "permission" => Some(StateKind::Permission),
        "question" => Some(StateKind::Question),
        "auth" => Some(StateKind::Auth),
        _ => None,
    }
}

fn read_state(line: &str) -> Option<(&str, TabState)> {
    let record = line.strip_prefix(STATE_MARKER)?.strip_prefix('|')?;
    let fields: Vec<&str> = record.split('|').collect();
    let [tab, word, kind, since] = fields[..] else {
        return None;
    };
    let name = state_name(word)?;
    let kind = state_kind(kind).filter(|_| name == StateName::Waiting);
    let since = since.parse().ok()?;
    Some((tab, TabState { name, kind, since }))
}

fn note_state(sessions: &mut [Session], line: &str) {
    let Some((name, state)) = read_state(line) else {
        return;
    };
    let mut tabs = sessions.iter_mut().flat_map(|session| &mut session.tabs);
    if let Some(tab) = tabs.find(|tab| tab.engine && tab.tmux_name == name) {
        tab.state = Some(state);
    }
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
    pub engine: bool,
    pub state: Option<TabState>,
    #[serde(skip)]
    pub pid: Option<u32>,
    #[serde(skip)]
    pub order: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub name: String,
    pub label: String,
    #[serde(skip)]
    pub order: Option<u32>,
    pub hidden: bool,
    pub tabs: Vec<Tab>,
}

#[derive(Debug, Serialize)]
pub struct Listing {
    pub sessions: Vec<Session>,
    pub engine: Option<CoreError>,
    pub outdated: bool,
    pub unsaved: bool,
    #[serde(rename = "windowsBuild")]
    pub windows_build: Option<u32>,
    #[serde(skip)]
    pub held: Option<Held>,
    #[serde(rename = "lacksNames")]
    pub lacks_names: bool,
    #[serde(flatten)]
    pub sharing: Sharing,
}

impl Listing {
    pub fn needing(engine: CoreError) -> Self {
        Self {
            sessions: Vec::new(),
            engine: Some(engine),
            outdated: false,
            unsaved: false,
            windows_build: None,
            held: None,
            lacks_names: false,
            sharing: Sharing::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Busy,
    Waiting(Option<StateKind>),
    Idle,
}

#[derive(Debug, Default)]
pub struct Glance {
    pub now: u64,
    pub answered: bool,
    pub seen: HashMap<u32, Seen>,
}

fn foreground_filter() -> String {
    let known: String = AGENT_COMMANDS
        .iter()
        .map(|(word, kind)| format!(r#" if (p == "{word}") k = "{}";"#, kind.as_str()))
        .collect();
    format!("{FOREGROUND_LEADER}{known}{FOREGROUND_FOUND}")
}

fn line_reader() -> String {
    format!(
        r#"_line() {{ _l=; [ ! -f "$1" ] || _l="$(head -c {HELD_MAX} "$1" 2>/dev/null | {{ IFS= read -r _r; _c="$(printf '\r')"; printf %s "${{_r%"$_c"}}"; }})"; }}"#
    )
}

fn held_lines() -> String {
    format!(
        r#"_line "$_d.name"; _n="$_l"; _line "$_d.rank"; printf '{ACCOUNT_MARKER}|%s|%s\n{NAME_MARKER}|%s\n{RANK_MARKER}|%s\n' "$_m" "$HOME" "$_n" "$_l""#
    )
}

fn held_report() -> String {
    format!("{MACHINE_FILES}; {}; {}", line_reader(), held_lines())
}

pub fn share_command(due: &Due) -> Result<String, CoreError> {
    let reader = line_reader();
    let mut script = format!(
        r#"{MACHINE_FILES}; {reader}; umask 077; mkdir -p "${{_d%/*}}" || exit 1; keep() {{ _f="$_d.$1"; shift; [ ! -e "$_f" ] || {{ [ -f "$_f" ] && head -c 1 "$_f" >/dev/null 2>&1; }} || exit 1; _line "$_f"; _ok=; [ -n "$_l" ] || _ok=1; for _o in "$@"; do [ "$_l" != "$_o" ] || _ok=1; done; [ -n "$_ok" ] || return 0; printf '%s\n' "$1" >"$_f.$$" && mv -f "$_f.$$" "$_f" || {{ rm -f "$_f.$$"; exit 1; }}; }}"#
    );
    if let Some(write) = &due.name {
        if !shareable_name(&write.value) {
            return Err(CoreError::InvalidInput("label".to_string()));
        }
        script.push_str(&format!("; keep name {}", sh_quote(&write.value)));
        for old in write.replaceable() {
            script.push_str(&format!(" {}", sh_quote(&old)));
        }
    }
    if let Some(write) = &due.rank {
        if !(1..=RANK_MAX).contains(&write.value) {
            return Err(CoreError::InvalidInput("rank".to_string()));
        }
        script.push_str(&format!("; keep rank {}", write.value));
        for old in write.replaceable() {
            script.push_str(&format!(" {}", sh_quote(&old)));
        }
    }
    script.push_str(&format!("; {}", held_lines()));
    Ok(script)
}

pub fn read_share(output: &str) -> Option<Held> {
    read_held(output)
}

fn marked_first<'a>(output: &'a str, marker: &str) -> Option<&'a str> {
    output
        .lines()
        .find_map(|line| line.strip_prefix(marker)?.strip_prefix('|'))
}

fn read_held(output: &str) -> Option<Held> {
    Some(Held {
        account: marked_first(output, ACCOUNT_MARKER)?.to_string(),
        name: marked_first(output, NAME_MARKER)?.to_string(),
        rank: marked_first(output, RANK_MARKER)?.to_string(),
    })
}

fn list_script(offered: Option<&str>, question: &str) -> String {
    let foreground = foreground_filter();
    let held = held_report();
    format!(
        "{held}; {}; {}; ! {HAS_TMUX} || {{ echo {TMUX_ROWS_MARKER}; tmux -u list-sessions -F '{SESSION_MARKER}|#{{session_name}}|#{{session_attached}}|#{{session_activity}}|#{{session_created}}|#{{pane_tty}}|#{{pane_current_command}}|#{{@drover_order}}|#{{@drover_title}}|#{{?pane_current_path,#{{pane_current_path}},#{{session_path}}}}' 2>/dev/null; ps -A -ww -o pid= -o pgid= -o tpgid= -o tty= -o args= 2>/dev/null | awk '{foreground}'; {question}}}; echo \"{NOW_MARKER}|$(date +%s)\"",
        survey(offered),
        engine_cli::LIST
    )
}

pub fn list_command(offered: Option<&str>) -> String {
    list_script(offered, "")
}

pub fn list_command_asking_claude(offered: Option<&str>) -> String {
    list_script(
        offered,
        &format!("{CLAUDE_QUESTION} '{AGENT_FILTER}' 2>/dev/null; }}; fi; "),
    )
}

fn read_leader(record: &str) -> Option<(&str, (&str, Option<u32>))> {
    let mut fields = record.split('|');
    let tty = fields.next()?;
    let program = fields.next()?;
    let pid = fields.next().and_then(|pid| pid.trim().parse().ok());
    Some((tty, (program, pid)))
}

fn read_seen(line: &str) -> Option<(u32, Seen)> {
    let record = line.strip_prefix(AGENT_MARKER)?.strip_prefix('|')?;
    let fields: Vec<&str> = record.split('|').collect();
    let [pid, status, kind] = fields[..] else {
        return None;
    };
    let seen = match status {
        "busy" => Seen::Busy,
        "waiting" => Seen::Waiting(state_kind(kind)),
        "idle" => Seen::Idle,
        _ => return None,
    };
    Some((pid.parse().ok()?, seen))
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn agent(word: &str) -> Option<TabKind> {
    let name = program(word);
    TabKind::agent(name).or_else(|| TabKind::running(name))
}

fn running_kind(current: &str, foreground: &str, from_engine: bool) -> Option<TabKind> {
    let shown = if from_engine {
        agent(current)
    } else {
        TabKind::running(program(current))
    };
    shown.or_else(|| agent(foreground.trim()))
}

fn folder_name(directory: &str) -> &str {
    let trimmed = directory.trim_end_matches('/');
    match trimmed.rsplit('/').next() {
        Some(name) if !name.is_empty() => name,
        _ => "/",
    }
}

fn label_sessions(sessions: &mut [Session]) {
    let mut taken = HashSet::new();
    for session in sessions.iter_mut() {
        if automatic_number(&session.name).is_none() {
            session.label = typed_name(&session.name).unwrap_or_else(|| session.name.clone());
            taken.insert(session.label.clone());
        }
    }
    for session in sessions {
        if automatic_number(&session.name).is_some() {
            session.label = free_label(session, &mut taken);
        }
    }
}

fn free_label(session: &Session, taken: &mut HashSet<String>) -> String {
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
    label
}

fn place_by_name(session: &Session) -> String {
    match automatic_number(&session.name) {
        Some(_) => session.name.clone(),
        None => session.label.to_lowercase(),
    }
}

const HIDDEN_FROM: u32 = 1_000_000_000;
const UNRANKED: u32 = u32::MAX;

fn placement(written: Option<u32>) -> (Option<u32>, bool) {
    match written {
        None | Some(0 | UNRANKED) => (None, false),
        Some(value) if value >= HIDDEN_FROM => {
            let rank = value - HIDDEN_FROM;
            (Some(rank).filter(|rank| *rank > 0), true)
        }
        rank => (rank, false),
    }
}

fn written(rank: Option<u32>, hidden: bool) -> u32 {
    if hidden {
        HIDDEN_FROM.saturating_add(rank.unwrap_or(0))
    } else {
        rank.unwrap_or(UNRANKED)
    }
}

pub fn rank(written: Option<u32>) -> Option<u32> {
    placement(written).0
}

pub fn parse_list(output: &str) -> Result<Listing, CoreError> {
    read_list(output).map(|(listing, _)| listing)
}

pub fn read_list(output: &str) -> Result<(Listing, Glance), CoreError> {
    let engine = match refusal(output) {
        Err(CoreError::TmuxMissing) => return Err(CoreError::TmuxMissing),
        state => state.err(),
    };
    let now: u64 = output
        .lines()
        .filter_map(|line| line.strip_prefix(&format!("{NOW_MARKER}|")))
        .filter_map(|value| value.trim().parse().ok())
        .next_back()
        .unwrap_or(0);
    let leaders: HashMap<&str, (&str, Option<u32>)> = output
        .lines()
        .filter_map(|line| line.strip_prefix(&format!("{FOREGROUND_MARKER}|")))
        .filter_map(read_leader)
        .collect();
    let seen = output.lines().filter_map(read_seen).collect();
    let mut sessions: Vec<Session> = Vec::new();
    let mut from_engine = true;
    for line in output.lines() {
        from_engine &= line.trim() != TMUX_ROWS_MARKER;
        if from_engine {
            note_state(&mut sessions, line);
        }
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
        let (leader, pid) = leaders
            .get(tty.strip_prefix("/dev/").unwrap_or(tty))
            .copied()
            .unwrap_or(("", None));
        let age = now.saturating_sub(created.parse().unwrap_or(now));
        let kind =
            running_kind(current, leader, from_engine).unwrap_or(if age < STARTING_SECONDS {
                tab_name.kind
            } else {
                TabKind::Bash
            });
        let (order, hidden) = placement(order.parse().ok());
        let tab = Tab {
            tmux_name: name.to_string(),
            kind,
            index: tab_name.index,
            attached: attached != "0",
            idle_seconds: now.saturating_sub(activity.parse().unwrap_or(now)),
            title: title.to_string(),
            directory: directory.to_string(),
            engine: from_engine,
            state: None,
            pid: pid.filter(|_| agent(leader.trim()) == Some(TabKind::Claude)),
            order,
        };
        match sessions.iter_mut().find(|s| s.name == tab_name.session) {
            Some(session) => {
                session.order = session.order.into_iter().chain(order).min();
                session.hidden |= hidden;
                session.tabs.push(tab);
            }
            None => sessions.push(Session {
                name: tab_name.session,
                label: String::new(),
                order,
                hidden,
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
    sessions.sort_by_cached_key(place_by_name);
    for session in &mut sessions {
        session
            .tabs
            .sort_by_key(|tab| tab.order.unwrap_or(u32::MAX));
    }
    sessions.sort_by_key(|session| session.order.unwrap_or(u32::MAX));
    let outdated = engine.is_none() && engine_cli::outdated(output);
    let unsaved = output
        .lines()
        .any(|line| line.trim() == engine_cli::UNSAVED_ROW);
    let listing = Listing {
        sessions,
        engine,
        outdated,
        unsaved,
        windows_build: None,
        held: read_held(output),
        lacks_names: false,
        sharing: Sharing::default(),
    };
    let answered = marks(output, ANSWERED_MARKER);
    let glance = Glance {
        now,
        answered,
        seen,
    };
    Ok((listing, glance))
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

const ORDER_SPAN: u32 = 1000;

fn in_creation_order(tabs: &[Tab]) -> bool {
    tabs.windows(2)
        .all(|pair| (pair[0].index, &pair[0].tmux_name) <= (pair[1].index, &pair[1].tmux_name))
}

type Writes<'a> = Vec<(u32, Vec<&'a str>)>;

fn gather<'a>(writes: &mut Writes<'a>, number: u32, name: &'a str) {
    match writes.last_mut() {
        Some((last, names)) if *last == number => names.push(name),
        _ => writes.push((number, vec![name])),
    }
}

pub fn order_writes(sessions: &[Session]) -> Vec<(u32, Vec<&str>)> {
    let mut writes = Writes::new();
    for (position, session) in (1u32..).zip(sessions) {
        let first = position.saturating_mul(ORDER_SPAN);
        let arranged = !in_creation_order(&session.tabs);
        for (place, tab) in (1u32..).zip(&session.tabs) {
            let number = if arranged {
                first.saturating_add(place.min(ORDER_SPAN - 1))
            } else {
                first
            };
            let number = written(Some(number), session.hidden);
            gather(&mut writes, number, &tab.tmux_name);
        }
    }
    writes
}

pub fn hiding_writes(tabs: &[Tab], hidden: bool) -> Vec<(u32, Vec<&str>)> {
    let mut writes = Writes::new();
    for tab in tabs {
        gather(&mut writes, written(tab.order, hidden), &tab.tmux_name);
    }
    writes
}

pub fn next_order(sessions: &[Session], session: &str) -> Option<u32> {
    let current = sessions.iter().find(|s| s.name == session)?;
    let rank = next_rank(&current.tabs);
    if current.hidden {
        return Some(written(rank, true));
    }
    rank
}

fn next_rank(tabs: &[Tab]) -> Option<u32> {
    let highest = tabs.iter().filter_map(|tab| tab.order).max()?;
    if tabs.iter().all(|tab| tab.order == Some(highest)) {
        return Some(highest);
    }
    let last_of_span = (highest / ORDER_SPAN)
        .saturating_mul(ORDER_SPAN)
        .saturating_add(ORDER_SPAN - 1);
    Some(highest.saturating_add(1).min(last_of_span))
}

pub fn create_command(
    tmux_name: &str,
    directory: Option<&str>,
    order: Option<u32>,
    cols: u32,
    rows: u32,
    offered: Option<&str>,
) -> Result<String, CoreError> {
    let tab = validate_tmux_name(tmux_name)?;
    let cols = cols.clamp(20, 500);
    let rows = rows.clamp(5, 300);
    let mut script = format!(r#"{}; [ -z "$r" ] || exit 0; "#, survey(offered));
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
        "if [ -n \"$e\" ]; then {engine}; else echo {TMUX_ROWS_MARKER}; {start}; fi"
    ));
    Ok(script)
}

fn either(tmux_name: &str, engine: &str, tmux: &str, lost: &str) -> Result<String, CoreError> {
    Ok(format!(
        "{}; case $? in 0) {engine};; 1) {tmux};; *) if tmux has-session -t '={tmux_name}' 2>/dev/null; then {tmux}; else {lost}; fi;; esac",
        engine_cli::owns(tmux_name)?
    ))
}

pub fn rename_command(session: &str, tabs: &[Tab]) -> Result<String, CoreError> {
    let taken = format!("{{ echo {NAME_TAKEN_MARKER}; exit 0; }}");
    let mut checks = Vec::new();
    let mut renames = Vec::new();
    for tab in tabs {
        let created = validate_tmux_name(&tab.tmux_name)?;
        let renamed = tmux_name(session, created.kind, created.index)?;
        checks.push(format!(
            "{}; case $? in 0) {taken};; 1) ! tmux has-session -t '={renamed}' 2>/dev/null || {taken};; *) {};; esac",
            engine_cli::owns(&renamed)?,
            engine_cli::LOST
        ));
        let current = &tab.tmux_name;
        renames.push(format!(
            "{{ {}; case $? in 0) {};; 1) ! tmux has-session -t '={current}' 2>/dev/null || tmux rename-session -t '={current}' {renamed};; *) {};; esac; }}",
            engine_cli::owns(current)?,
            engine_cli::rename_command(current, &renamed)?,
            engine_cli::LOST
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
    for (position, names) in order_writes(sessions) {
        writes.push(engine_cli::order_command(position, &names)?);
        for name in names {
            writes.push(format!(
                "{{ ! tmux has-session -t '={name}' 2>/dev/null || tmux set-option -t '={name}:' @drover_order {position}; }}"
            ));
        }
    }
    Ok(format!("{}; {}", guard(), writes.join(" && ")))
}

pub fn hide_command(tabs: &[Tab], hidden: bool) -> Result<String, CoreError> {
    let mut writes = Vec::new();
    for tab in tabs {
        let name = &tab.tmux_name;
        let number = written(tab.order, hidden);
        writes.push(format!(
            "{{ {}; case $? in 0) {};; 1) ! tmux has-session -t '={name}' 2>/dev/null || tmux set-option -t '={name}:' @drover_order {number};; *) {};; esac; }}",
            engine_cli::owns(name)?,
            engine_cli::place_command(number, name)?,
            engine_cli::LOST
        ));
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
        either(tmux_name, &engine, &tmux, engine_cli::LOST)?
    ))
}

pub fn kill_command(tmux_name: &str) -> Result<String, CoreError> {
    let engine = engine_cli::kill_command(tmux_name)?;
    let tmux = format!("tmux kill-session -t '={tmux_name}'");
    Ok(format!(
        "{}; {}",
        engine_cli::locate(),
        either(tmux_name, &engine, &tmux, engine_cli::LOST)?
    ))
}

pub fn session_kill_command(tabs: &[Tab]) -> Result<String, CoreError> {
    let mut kills = Vec::new();
    for tab in tabs {
        let name = &tab.tmux_name;
        kills.push(format!(
            "{{ {}; case $? in 0) m=\"$({} 2>&1)\" || {{ printf '%s\\n' \"$m\" >&2; case \"$m\" in *'{}') ;; *) false;; esac; }};; 1) ! tmux has-session -t '={name}' 2>/dev/null || tmux kill-session -t '={name}';; *) {};; esac; }}",
            engine_cli::owns(name)?,
            engine_cli::kill_command(name)?,
            engine_cli::UNSAVED_LIST,
            engine_cli::LOST
        ));
    }
    Ok(format!("{}; {}", guard(), kills.join(" && ")))
}

pub fn attach_command(tmux_name: &str, history: u32) -> Result<String, CoreError> {
    let engine = engine_cli::attach_command(tmux_name, history)?;
    let tmux = format!(
        "tmux set-option -w -t '={tmux_name}:' allow-passthrough on 2>/dev/null; exec tmux -u attach-session -t '={tmux_name}'"
    );
    Ok(format!(
        "{}; {}",
        engine_cli::locate(),
        either(tmux_name, &engine, &tmux, SILENT_EXIT)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::session_name_for;
    use crate::ssh::ExecOutput;

    fn row(name: &str, created: u64, tty: u32, current: &str, directory: &str) -> String {
        format!("//|{name}|0|1000|{created}|/dev/pts/{tty}|{current}|||{directory}\n")
    }

    fn ordered(name: &str, order: &str, directory: &str) -> String {
        format!("//|{name}|0|1000|1|/dev/pts/1|bash|{order}||{directory}\n")
    }

    const OFFERED: Option<&str> = Some("Linux x86_64");

    fn listing(rows: &str) -> Vec<Session> {
        parse_list(&format!("{rows}__drover_now|1000\n"))
            .unwrap()
            .sessions
    }

    #[test]
    fn a_list_the_engine_could_not_save_is_said_beside_its_sessions() {
        let row = "//|drv_api_bash_1|0|5|1|/dev/pts/1||||/srv";
        let listing = parse_list(&format!("{row}\n//unsaved|1\n")).unwrap();
        assert!(listing.unsaved && listing.engine.is_none());
        assert_eq!(listing.sessions.len(), 1);
        assert!(!parse_list(row).unwrap().unsaved);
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
            ("opencode2", "", TabKind::Opencode),
            ("node", "opencode2", TabKind::Opencode),
            ("opencode3", "", TabKind::Bash),
            ("bash", "claude", TabKind::Claude),
            ("vim", "", TabKind::Bash),
            ("bash", "", TabKind::Bash),
            ("codex", "", TabKind::Codex),
            ("node", "copilot", TabKind::Copilot),
            ("cursor", "", TabKind::Cursor),
            ("python3", "hermes", TabKind::Hermes),
            ("agy", "", TabKind::Antigravity),
            ("antigravity", "", TabKind::Antigravity),
            ("agent", "", TabKind::Bash),
            ("codex2", "", TabKind::Bash),
            ("node", "bash", TabKind::Bash),
        ];
        let by_tmux = [
            ("cursor-agent", "", TabKind::Cursor),
            ("cursor", "", TabKind::Bash),
            ("antigravity", "", TabKind::Bash),
            ("node", "cursor", TabKind::Cursor),
            ("grok", "", TabKind::Grok),
            ("kilocode", "", TabKind::Kilo),
            ("kilo;id", "", TabKind::Bash),
        ];
        for (current, leader, expected) in by_tmux {
            let rows = row("drv_x_bash_1", 1, 4, current, "/srv");
            let sessions = listing(&format!(
                "__drover_tmux\n{rows}__drover_foreground|pts/4|{leader}\n"
            ));
            assert_eq!(sessions[0].tabs[0].kind, expected, "{current} / {leader}");
        }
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
            "16 16 16 pts/7 node /usr/local/bin/opencode2 --continue",
            "17 17 17 pts/8 opencode2",
            "18 18 18 pts/9 opencode3",
            "19 19 19 pts/10 codex --model not-to-be-read",
            "20 20 20 pts/11 /usr/bin/python3.14 /home/dev/.local/bin/hermes",
            "21 21 21 pts/12 python3 -m kimi",
            "22 22 22 pts/13 python3 pi.py",
            "23 23 23 pts/14 cursor-agent",
            "24 24 24 pts/15 cursor",
            "25 25 25 pts/16 agy",
            "26 26 26 pts/17 python3x /x/hermes",
            "27 27 27 pts/18 node /x/kilocode",
            "28 28 28 pts/19 agent",
            "29 29 29 pts/20 vim copilot",
        ];
        assert!(!foreground_filter().contains('\''));
        let mut filter = Command::new("awk")
            .arg(foreground_filter())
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
            "__drover_foreground|pts/1|opencode|10\n__drover_foreground|pts/3|claude|12\n__drover_foreground|pts/5|claude|14\n__drover_foreground|pts/7|opencode|16\n__drover_foreground|pts/8|opencode|17\n__drover_foreground|pts/10|codex|19\n__drover_foreground|pts/11|hermes|20\n__drover_foreground|pts/12|kimi|21\n__drover_foreground|pts/14|cursor|23\n__drover_foreground|pts/16|antigravity|25\n__drover_foreground|pts/18|kilo|27\n"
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
        assert!(parse_list("__drover_now|5\n").unwrap().sessions.is_empty());
    }

    #[test]
    fn create_command_quotes_the_directory_and_starts_the_agent() {
        let command = create_command(
            "drv_api_claude_1",
            Some("~/it's here"),
            None,
            120,
            40,
            OFFERED,
        )
        .unwrap();
        assert!(command.contains("-c \"$HOME\"/'it'\\''s here'"));
        assert!(command.contains("send-keys -t drv_api_claude_1 -l 'claude'"));
        assert!(command.contains("set-option -t drv_api_claude_1 status off"));
        let bash = create_command("drv_api_bash_2", None, None, 1, 1, OFFERED).unwrap();
        assert!(bash.contains("-x 20 -y 5"));
        assert!(!bash.contains("send-keys"));
        assert!(!bash.contains("@drover_order"));
        let placed = create_command("drv_api_bash_3", None, Some(2), 80, 24, OFFERED).unwrap();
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
        assert!(command.contains("set-option -t '=drv_web_bash_1:' @drover_order 1000; } && "));
        assert!(command.contains("set-option -t '=drv_web_claude_2:' @drover_order 1000; } && "));
        assert!(command.ends_with("set-option -t '=drv_api_bash_1:' @drover_order 2000; }"));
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
        assert!(command.contains(
            "rename-session -t '=drv_api_bash_1' drv_web_bash_1;; *) echo 'drover-engine: unreachable' >&2; exit 1;; esac; } && { own drv_api_claude_2; case $? in "
        ));
        let engine_check = command
            .find("own drv_web_claude_2; case $? in 0) { echo __drover_name_taken; exit 0; };; 1) ! tmux has-session")
            .unwrap();
        let engine_rename = command
            .find("0) \"$e\" rename drv_api_bash_1 drv_web_bash_1;; 1)")
            .unwrap();
        assert!(engine_check < engine_rename);
        assert!(rename_command("a;id", &sessions[0].tabs).is_err());
    }

    #[test]
    fn a_tab_title_is_quoted_bounded_and_removable() {
        let command = title_command("drv_api_bash_1", "  l'été #{x}; rm ~  ").unwrap();
        assert!(command.ends_with(
"0) \"$e\" title drv_api_bash_1 'l'\\''été #{x}; rm ~';; 1) tmux -u set-option -t '=drv_api_bash_1:' @drover_title 'l'\\''été #{x}; rm ~';; *) if tmux has-session -t '=drv_api_bash_1' 2>/dev/null; then tmux -u set-option -t '=drv_api_bash_1:' @drover_title 'l'\\''été #{x}; rm ~'; else echo 'drover-engine: unreachable' >&2; exit 1; fi;; esac"
        ));
        let trailing = title_command("drv_api_bash_1", "a;").unwrap();
        assert!(trailing.contains("@drover_title 'a\\;';; *)"));
        assert!(trailing.contains("0) \"$e\" title drv_api_bash_1 'a;';; 1)"));
        let removed = title_command("drv_api_bash_1", "  ").unwrap();
        assert!(removed.contains(
            "0) \"$e\" title drv_api_bash_1;; 1) tmux -u set-option -u -t '=drv_api_bash_1:' @drover_title;; *)"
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
        assert!(create_command("main; rm -rf ~", None, None, 80, 24, OFFERED).is_err());
        assert!(kill_command("main").is_err());
        assert!(attach_command("drv_a_bash_1;id", 5000).is_err());
    }

    #[test]
    fn a_machine_with_neither_the_engine_nor_tmux_is_told_apart_before_anything_runs() {
        let guard = format!(
            "{}; [ \"$x\" != lost ] || {{ echo 'drover-engine: unreachable' >&2; exit 1; }}; [ -n \"$e\" ] || [ \"$x\" = other ] || command -v tmux >/dev/null 2>&1 || {{ [ -n \"$x\" ] && echo __drover_engine_unusable || echo __drover_no_tmux; exit 0; }}; ",
            engine_cli::locate()
        );
        assert!(guard.starts_with(
            "e=\"$HOME/.local/share/drover/engine/drover-engine\"; x=; v=; if [ -x \"$e\" ]; then v=\"$(\"$e\" version 2>/dev/null)\"; case \"$v\" in *\" contract 1\") ;; \"\") x=unusable; e=;; *) x=other; e=;; esac; elif [ -e \"$e\" ]; then x=unusable; e=; else e=; fi; held() { _s=\"${DROVER_ENGINE_RUNTIME_DIR:-/tmp}\"; _s=\"${_s%/}/drover-$(id -u)\"; [ -d \"$_s\" ] && [ -O \"$_s\" ] && [ -r /proc/net/unix ] || return 1; for _k in \"$_s/engine.sock\" \"$_s/2/engine.sock\"; do [ -S \"$_k\" ] && [ -O \"$_k\" ] || continue; while read -r _a _b _c _f _t _g _i _p; do [ \"$_f\" != 00010000 ] || [ \"$_p\" != \"$_k\" ] || return 0; done < /proc/net/unix; done; return 1; }; [ -n \"$e\" ] || [ \"$x\" = other ] || ! held || x=lost; own() {"
        ));
        let commands = [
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
    fn the_system_the_engine_is_offered_on_reaches_the_script_quoted() {
        let hostile = "Linux'; touch /tmp/x; '$(id)";
        let quoted = r#"[ "$(uname -sm)" = 'Linux'\''; touch /tmp/x; '\''$(id)' ]"#;
        for command in [
            list_command(Some(hostile)),
            list_command_asking_claude(Some(hostile)),
            check_command(Some(hostile)),
            create_command("drv_api_bash_1", None, None, 80, 24, Some(hostile)).unwrap(),
        ] {
            assert!(command.contains(quoted), "{command}");
        }
        assert!(!check_command(None).contains("uname"));
    }

    #[test]
    fn a_new_tab_goes_to_the_engine_when_it_is_installed_and_to_tmux_otherwise() {
        let command = create_command(
            "drv_api_claude_1",
            Some("~/it's; $(id)"),
            Some(2),
            9999,
            1,
            OFFERED,
        )
        .unwrap();
        assert!(command.contains("[ -z \"$r\" ] || exit 0; [ -d \"$HOME\"/'it'\\''s; $(id)' ] || { echo __drover_no_directory; exit 0; }; if [ -n \"$e\" ]; then \"$e\" new drv_api_claude_1 --cols 500 --rows 5 --directory \"$HOME\"/'it'\\''s; $(id)' --order 2; else echo __drover_tmux; tmux -u new-session -d -s drv_api_claude_1 -x 500 -y 5 -c \"$HOME\"/'it'\\''s; $(id)' && "));
        assert!(command.ends_with("tmux send-keys -t drv_api_claude_1 Enter; fi"));
        assert!(
            create_command("drv_api_bash_1", Some("/srv/a\nb"), None, 80, 24, OFFERED).is_err()
        );
    }

    #[test]
    fn a_renamed_session_is_shown_and_placed_as_it_was_typed() {
        let written = |typed: &str| session_name_for(typed).unwrap();
        let rows: String = [written("Zed"), written("Api"), "beta".into()]
            .iter()
            .map(|session| row(&format!("drv_{session}_bash_1"), 1, 1, "bash", "/srv/x"))
            .chain([row("drv_auto--1_bash_1", 1, 1, "bash", "/srv/Api")])
            .collect();
        let sessions = listing(&rows);
        let shown: Vec<&str> = sessions
            .iter()
            .map(|session| session.label.as_str())
            .collect();
        assert_eq!(shown, ["Api", "Api-2", "beta", "Zed"]);
        let name = written("e-xode.Audio Synth");
        let command = rename_command(&name, &sessions[0].tabs).unwrap();
        assert!(command.contains(&format!("drv_{name}_bash_1")));
        assert!(!command.contains("Audio") && !command.contains("e-xode"));
    }

    #[test]
    fn every_tab_of_a_deleted_session_is_stopped_where_it_lives() {
        let tabs = listing(&format!(
            "{}{}",
            ordered("drv_api_claude_1", "", "/srv"),
            ordered("drv_api_bash_2", "", "/srv")
        ));
        let command = session_kill_command(&tabs[0].tabs).unwrap();
        assert!(command.starts_with(&guard()));
        for name in ["drv_api_claude_1", "drv_api_bash_2"] {
            assert!(command.contains(&format!(
                "{{ own {name}; case $? in 0) m=\"$(\"$e\" kill {name} 2>&1)\" || {{ printf '%s\\n' \"$m\" >&2; case \"$m\" in *'drover-engine: list_not_saved') ;; *) false;; esac; }};; 1) ! tmux has-session -t '={name}' 2>/dev/null || tmux kill-session -t '={name}';; *) "
            )));
        }
        let mut hostile = tabs[0].tabs.clone();
        hostile[1].tmux_name = "drv_api_bash_2; id".to_string();
        assert!(session_kill_command(&hostile).is_err());
    }

    #[test]
    fn a_tab_is_reached_where_it_lives() {
        let attach = attach_command("drv_api_bash_1", 5000).unwrap();
        assert!(attach.ends_with(
            "own drv_api_bash_1; case $? in 0) exec \"$e\" attach drv_api_bash_1 --history 5000;; 1) tmux set-option -w -t '=drv_api_bash_1:' allow-passthrough on 2>/dev/null; exec tmux -u attach-session -t '=drv_api_bash_1';; *) if tmux has-session -t '=drv_api_bash_1' 2>/dev/null; then tmux set-option -w -t '=drv_api_bash_1:' allow-passthrough on 2>/dev/null; exec tmux -u attach-session -t '=drv_api_bash_1'; else exit 1; fi;; esac"
        ));
        let kill = kill_command("drv_api_bash_1").unwrap();
        assert!(kill.ends_with(
            "own drv_api_bash_1; case $? in 0) \"$e\" kill drv_api_bash_1;; 1) tmux kill-session -t '=drv_api_bash_1';; *) if tmux has-session -t '=drv_api_bash_1' 2>/dev/null; then tmux kill-session -t '=drv_api_bash_1'; else echo 'drover-engine: unreachable' >&2; exit 1; fi;; esac"
        ));
        assert!(!attach.contains("__drover") && !attach.contains("echo"));
    }

    #[test]
    fn the_order_reaches_the_engine_and_tmux() {
        let sessions = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "", "/srv"),
            ordered("drv_web_claude_2", "", "/srv")
        ));
        let command = order_command(&sessions).unwrap();
        assert!(command.contains("{ [ -z \"$e\" ] || \"$e\" order 1000 drv_web_bash_1 drv_web_claude_2 2>/dev/null || :; } && { ! tmux has-session -t '=drv_web_bash_1' 2>/dev/null || "));
    }

    #[test]
    fn a_rearranged_session_gives_each_tab_its_own_number() {
        let sessions = listing(&format!(
            "{}{}{}",
            ordered("drv_web_bash_1", "1002", "/srv/first"),
            ordered("drv_web_claude_2", "1001", "/srv/second"),
            ordered("drv_api_bash_1", "2000", "/srv")
        ));
        assert_eq!(
            order_writes(&sessions),
            [
                (1001, vec!["drv_web_claude_2"]),
                (1002, vec!["drv_web_bash_1"]),
                (2000, vec!["drv_api_bash_1"]),
            ]
        );
        let command = order_command(&sessions).unwrap();
        assert!(command.contains("\"$e\" order 1001 drv_web_claude_2 2>/dev/null"));
        assert!(command.contains("\"$e\" order 1002 drv_web_bash_1 2>/dev/null"));
        let mut hostile = sessions.clone();
        hostile[0].tabs[1].tmux_name = "main;id".to_string();
        assert!(order_command(&hostile).is_err());
    }

    #[test]
    fn moving_a_tab_does_not_rename_its_session() {
        let rows = format!(
            "{}{}",
            ordered("drv_auto--1_bash_1", "1002", "/srv/first"),
            ordered("drv_auto--1_bash_2", "1001", "/srv/second")
        );
        let sessions = listing(&rows);
        assert_eq!(sessions[0].label, "first");
        assert_eq!(sessions[0].order, Some(1001));
        assert_eq!(sessions[0].tabs[0].tmux_name, "drv_auto--1_bash_2");
    }

    #[test]
    fn a_new_tab_lands_after_the_last_one() {
        let together = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "3000", "/srv"),
            ordered("drv_web_bash_2", "3000", "/srv")
        ));
        assert_eq!(next_order(&together, "web"), Some(3000));
        let arranged = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "3002", "/srv"),
            ordered("drv_web_bash_2", "3001", "/srv")
        ));
        assert_eq!(next_order(&arranged, "web"), Some(3003));
        let full = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "3999", "/srv"),
            ordered("drv_web_bash_2", "3001", "/srv")
        ));
        assert_eq!(next_order(&full, "web"), Some(3999));
        assert_eq!(next_order(&arranged, "other"), None);
        assert_eq!(
            next_order(&listing(&ordered("drv_web_bash_1", "", "/srv")), "web"),
            None
        );
    }

    fn placed(sessions: &[Session]) -> Vec<(&str, Option<u32>, bool)> {
        sessions
            .iter()
            .map(|session| (session.name.as_str(), session.order, session.hidden))
            .collect()
    }

    #[test]
    fn a_written_number_says_the_rank_and_whether_the_session_is_hidden() {
        let sessions = listing(
            &[
                ordered("drv_a_bash_1", "3000", "/srv"),
                ordered("drv_b_bash_1", "1000001000", "/srv"),
                ordered("drv_c_bash_1", "", "/srv"),
                ordered("drv_d_bash_1", "4294967295", "/srv"),
                ordered("drv_e_bash_1", "1000000000", "/srv"),
            ]
            .concat(),
        );
        assert_eq!(
            placed(&sessions),
            [
                ("b", Some(1000), true),
                ("a", Some(3000), false),
                ("c", None, false),
                ("d", None, false),
                ("e", None, true),
            ]
        );
        assert_eq!(sessions[0].tabs[0].order, Some(1000));
        assert_eq!(sessions[4].tabs[0].order, None);
        assert_eq!(serde_json::to_value(&sessions[0]).unwrap()["hidden"], true);
        assert_eq!(serde_json::to_value(&sessions[1]).unwrap()["hidden"], false);
        for (rank, hidden) in [
            (Some(1), false),
            (Some(2002), true),
            (None, false),
            (None, true),
        ] {
            assert_eq!(placement(Some(written(rank, hidden))), (rank, hidden));
        }
    }

    #[test]
    fn one_hidden_tab_hides_its_whole_session() {
        let sessions = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "", "/srv"),
            ordered("drv_web_claude_2", "1000000000", "/srv")
        ));
        assert_eq!(placed(&sessions), [("web", None, true)]);
    }

    #[test]
    fn a_reorder_leaves_a_hidden_session_hidden() {
        let mut sessions = listing(&format!(
            "{}{}{}",
            ordered("drv_web_bash_1", "1000001000", "/srv"),
            ordered("drv_web_claude_2", "1000001000", "/srv"),
            ordered("drv_api_bash_1", "2000", "/srv")
        ));
        sessions.reverse();
        assert_eq!(
            order_writes(&sessions),
            [
                (1000, vec!["drv_api_bash_1"]),
                (1_000_002_000, vec!["drv_web_bash_1", "drv_web_claude_2"]),
            ]
        );
        sessions[1].tabs.reverse();
        assert_eq!(
            order_writes(&sessions)[1..],
            [
                (1_000_002_001, vec!["drv_web_claude_2"]),
                (1_000_002_002, vec!["drv_web_bash_1"]),
            ]
        );
    }

    #[test]
    fn hiding_and_showing_keep_the_rank_of_each_tab() {
        let ranked = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "3002", "/srv"),
            ordered("drv_web_bash_2", "3001", "/srv")
        ));
        assert_eq!(
            hiding_writes(&ranked[0].tabs, true),
            [
                (1_000_003_001, vec!["drv_web_bash_2"]),
                (1_000_003_002, vec!["drv_web_bash_1"]),
            ]
        );
        let shown = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "1000003002", "/srv"),
            ordered("drv_web_bash_2", "1000003001", "/srv")
        ));
        assert_eq!(
            hiding_writes(&shown[0].tabs, false),
            [
                (3001, vec!["drv_web_bash_2"]),
                (3002, vec!["drv_web_bash_1"]),
            ]
        );
        let unranked = listing(&ordered("drv_web_bash_1", "1000000000", "/srv"));
        assert_eq!(
            hiding_writes(&unranked[0].tabs, false),
            [(u32::MAX, vec!["drv_web_bash_1"])]
        );
        assert_eq!(
            hiding_writes(&unranked[0].tabs, true),
            [(1_000_000_000, vec!["drv_web_bash_1"])]
        );
    }

    #[test]
    fn a_new_tab_of_a_hidden_session_is_hidden_too() {
        let next = |numbers: &[&str]| {
            let rows: String = (1..)
                .zip(numbers)
                .map(|(index, number)| ordered(&format!("drv_web_bash_{index}"), number, "/srv"))
                .collect();
            next_order(&listing(&rows), "web")
        };
        assert_eq!(next(&["1000000000"]), Some(1_000_000_000));
        assert_eq!(next(&["1000003000", "1000003000"]), Some(1_000_003_000));
        assert_eq!(next(&["1000003002", "1000003001"]), Some(1_000_003_003));
        assert_eq!(next(&["1000003999", "1000003001"]), Some(1_000_003_999));
        assert_eq!(next(&["4294967295"]), None);
        assert_eq!(rank(next(&["1000003000"])), Some(3000));
        assert_eq!(rank(next(&["1000000000"])), None);
    }

    #[test]
    fn hiding_a_session_writes_its_tabs_and_refuses_shell_text() {
        let sessions = listing(&format!(
            "{}{}",
            ordered("drv_web_bash_1", "3000", "/srv"),
            ordered("drv_api_bash_1", "", "/srv")
        ));
        let command = hide_command(&sessions[0].tabs, true).unwrap();
        assert!(command.starts_with(&guard()));
        assert!(command.ends_with(
            "{ own drv_web_bash_1; case $? in 0) \"$e\" order 1000003000 drv_web_bash_1;; 1) ! tmux has-session -t '=drv_web_bash_1' 2>/dev/null || tmux set-option -t '=drv_web_bash_1:' @drover_order 1000003000;; *) echo 'drover-engine: unreachable' >&2; exit 1;; esac; }"
        ));
        assert!(!command.contains("drv_api"));
        for refused in ["main", "drv_web_bash_1; id", "drv_web_bash_1'$(id)'"] {
            let mut hostile = sessions[0].tabs.clone();
            hostile[0].tmux_name = refused.to_string();
            assert!(hide_command(&hostile, true).is_err(), "{refused}");
        }
    }

    #[test]
    fn the_list_of_the_engine_is_read_like_the_list_of_tmux() {
        let output = "__drover_engine|drover-engine 0.7.0 contract 1\n//|drv_api_bash_1|1|990|100|/dev/pts/3|claude|2|l'été; $(id)|/srv/a|pi\n//|drv_api_bash_2|0|1000|998|/dev/pts/4||2||/srv/api\n//|main|0|1000|1|/dev/pts/5||||/srv\n__drover_now|1000\n//|drv_old_bash_1|0|940|1|/dev/pts/9|bash|||/home/dev\n__drover_now|1000\n";
        let listed = parse_list(output).unwrap();
        assert!(listed.engine.is_none());
        let sessions = listed.sessions;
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
    fn an_engine_of_another_contract_is_reported_beside_the_tmux_sessions() {
        let output = "__drover_engine_other\n__drover_tmux\n//|drv_api_bash_1|0|1|1|/dev/pts/3||||/srv\n__drover_now|5\n";
        let listed = parse_list(output).unwrap();
        assert!(matches!(listed.engine, Some(CoreError::EngineVersion)));
        assert_eq!(listed.sessions.len(), 1);
        assert!(list_command(OFFERED).contains(
            "*) echo __drover_engine_failed;; esac; fi; ! command -v tmux >/dev/null 2>&1 || { echo __drover_tmux; tmux -u list-sessions"
        ));
    }

    #[test]
    fn each_tab_says_whether_the_engine_or_tmux_keeps_it() {
        let output = "//|drv_api_bash_1|0|1|1|/dev/pts/1||||/srv\n__drover_now|5\n__drover_tmux\n//|drv_api_bash_2|0|1|1|/dev/pts/2|bash|||/srv\n__drover_now|5\n";
        let kept: Vec<bool> = parse_list(output).unwrap().sessions[0]
            .tabs
            .iter()
            .map(|tab| tab.engine)
            .collect();
        assert_eq!(kept, [true, false]);
        assert!(started_in_tmux("__drover_tmux\n"));
        assert!(!started_in_tmux(""));
    }

    #[test]
    fn a_state_is_read_for_a_tab_the_engine_listed_and_for_no_other() {
        let output = "__drover_engine|drover-engine 0.29.0 contract 1\n\
            //|drv_api_claude_1|1|990|100|/dev/pts/3|claude|2||/srv/a|b\n\
            //state|drv_api_claude_1|waiting|permission|1767000000123\n\
            //|drv_api_bash_2|0|1000|998|/dev/pts/4||2||/srv/api\n\
            //state|drv_api_bash_2|done|question|42\n\
            //|drv_api_bash_3|0|1000|998|/dev/pts/5||2||/srv/api\n\
            //state|drv_api_bash_3|sleeping||42\n\
            //state|drv_api_bash_3|working||soon\n\
            //state|drv_api_bash_3|working||42|more\n\
            //state|drv_api_bash_3|working|42\n\
            //state |drv_api_bash_3|working||42\n\
            //state|drv_ghost_bash_1|working||42\n\
            //state|drv_old_bash_1|failed||42\n\
            //|drv_api_bash_4|0|1000|998|/dev/pts/6||2||/srv/api\n\
            //state|drv_api_bash_4|failed||7\n\
            //state|drv_api_bash_4|working|auth|8\n\
            __drover_now|1000\n\
            __drover_tmux\n\
            //|drv_old_bash_1|0|940|1|/dev/pts/9|bash|||/home/dev\n\
            //state|drv_old_bash_1|working||42\n\
            //state|drv_api_bash_3|working||42\n\
            __drover_now|1000\n";
        let listed = parse_list(output).unwrap();
        assert!(!listed.outdated);
        let names: Vec<&str> = listed.sessions.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["api", "old"]);
        let api = &listed.sessions[0].tabs;
        assert_eq!(api.len(), 4);
        assert_eq!(api[0].directory, "/srv/a|b");
        assert_eq!(
            api[0].state,
            Some(TabState {
                name: StateName::Waiting,
                kind: Some(StateKind::Permission),
                since: 1_767_000_000_123,
            })
        );
        assert_eq!(
            api[1].state,
            Some(TabState {
                name: StateName::Done,
                kind: None,
                since: 42,
            })
        );
        assert_eq!(api[2].state, None);
        assert_eq!(
            api[3].state,
            Some(TabState {
                name: StateName::Working,
                kind: None,
                since: 8,
            })
        );
        assert_eq!(listed.sessions[1].tabs[0].state, None);
        assert_eq!(
            serde_json::to_value(&api[0]).unwrap()["state"],
            serde_json::json!({ "name": "waiting", "kind": "permission", "since": 1_767_000_000_123_u64 })
        );
        assert_eq!(
            serde_json::to_value(&api[1]).unwrap()["state"],
            serde_json::json!({ "name": "done", "kind": null, "since": 42 })
        );
        assert!(serde_json::to_value(&api[2]).unwrap()["state"].is_null());
    }

    #[test]
    fn an_engine_older_than_the_needed_one_is_outdated_and_blocks_nothing() {
        let rows = "//|drv_api_bash_1|0|1|1|/dev/pts/3||||/srv\n__drover_now|5\n";
        let older = parse_list(&format!(
            "__drover_engine|drover-engine 0.8.0 contract 1\n{rows}"
        ))
        .unwrap();
        assert!(older.outdated && older.engine.is_none());
        assert_eq!(older.sessions[0].tabs[0].state, None);
        let listed = serde_json::to_value(&older).unwrap();
        assert_eq!(listed["outdated"], true);
        assert!(listed["engine"].is_null());
        let needed = parse_list(&format!(
            "__drover_engine|drover-engine 0.29.0 contract 1\n{rows}"
        ))
        .unwrap();
        assert!(!needed.outdated);
        assert!(!parse_list(rows).unwrap().outdated);
        let unreachable =
            parse_list("__drover_engine|drover-engine 0.8.0 contract 1\n__drover_engine_failed\n")
                .unwrap();
        assert!(!unreachable.outdated && unreachable.engine.is_some());
    }

    #[test]
    fn a_tmux_tab_carries_the_pid_of_the_claude_in_front_and_the_interface_never_gets_it() {
        let output = "__drover_tmux\n\
            //|drv_api_claude_1|0|1|1|/dev/pts/1|claude|||/srv\n\
            //|drv_api_bash_2|0|1|1|/dev/pts/2|bash|||/srv\n\
            //|drv_api_bash_3|0|1|1|/dev/pts/3|node|||/srv\n\
            //|drv_api_claude_4|0|1|1|/dev/pts/4|claude|||/srv\n\
            //|drv_api_claude_5|0|1|1|/dev/pts/5|claude|||/srv\n\
            __drover_foreground|pts/1|claude|4242\n\
            __drover_foreground|pts/2|claude|43 \n\
            __drover_foreground|pts/3|opencode|44\n\
            __drover_foreground|pts/5|claude|-5\n\
            __drover_agent|4242|waiting|permission\n\
            __drover_agent|43|waiting|later\n\
            __drover_agent|44|idle|\n\
            __drover_agent|45|busy|\n\
            __drover_agent|46|sleeping|\n\
            __drover_agent|47|busy\n\
            __drover_agent|4294967296|busy|\n\
            __drover_agent |48|busy|\n\
            __drover_agents\n\
            __drover_now|1000\n";
        let (listing, glance) = read_list(output).unwrap();
        let tabs = &listing.sessions[0].tabs;
        let pids: Vec<Option<u32>> = tabs.iter().map(|tab| tab.pid).collect();
        assert_eq!(pids, [Some(4242), Some(43), None, None, None]);
        assert_eq!(tabs[1].kind, TabKind::Claude);
        assert!(tabs.iter().all(|tab| tab.state.is_none()));
        assert!(serde_json::to_value(&tabs[0]).unwrap().get("pid").is_none());
        assert_eq!(glance.now, 1000);
        assert!(glance.answered);
        assert!(
            !read_list(&output.replace("agents\n", "agents|\n"))
                .unwrap()
                .1
                .answered
        );
        let mut seen: Vec<(u32, Seen)> = glance.seen.into_iter().collect();
        seen.sort_by_key(|(pid, _)| *pid);
        assert_eq!(
            seen,
            [
                (43, Seen::Waiting(None)),
                (44, Seen::Idle),
                (45, Seen::Busy),
                (4242, Seen::Waiting(Some(StateKind::Permission))),
            ]
        );
    }

    #[test]
    fn claude_is_asked_only_by_the_listing_that_says_so() {
        let plain = list_command(OFFERED);
        assert!(!plain.contains("agents") && !plain.contains("__drover_agent"));
        let asking = list_command_asking_claude(OFFERED);
        assert!(asking.contains(
            r#"; if command -v timeout >/dev/null 2>&1; then _claude="$(command -v claude 2>/dev/null)"; case "$_claude" in /*) ;; *) _claude="$HOME/.local/bin/claude";; esac; [ ! -x "$_claude" ] || { _mawk=; case "$(awk -W version 2>&1 </dev/null)" in mawk*) _mawk="-W interactive";; esac; (cd / && CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 exec timeout -k 1 3 "$_claude" agents --json </dev/null 2>/dev/null) | LC_ALL=C timeout -k 1 5 awk $_mawk '{ n = length($0);"#
        ));
        assert!(asking
            .ends_with(r#"p = p c } }' 2>/dev/null; }; fi; }; echo "__drover_now|$(date +%s)""#));
        assert!(!asking.contains("--all"));
        assert!(!AGENT_FILTER.contains('\''));
        assert_eq!(
            asking.replace(
                &format!("{CLAUDE_QUESTION} '{AGENT_FILTER}' 2>/dev/null; }}; fi; "),
                ""
            ),
            plain
        );
    }

    #[cfg(unix)]
    mod on_a_machine {
        use super::*;
        use crate::names::through_sh;
        use crate::shared::Write;
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;
        use std::path::{Path, PathBuf};
        use std::process::Command;

        const WORKING: &str = "case \"$1\" in version) echo 'drover-engine 0.7.0 contract 1';; list) echo '//|drv_new_bash_1|0|1|1|/dev/pts/2||||/srv';; has) exit 3;; esac";
        const DEAF: &str = "case \"$1\" in version) echo 'drover-engine 0.7.0 contract 1';; *) echo 'drover-engine: unreachable' >&2; exit 1;; esac";
        const SOMEONE_ELSE: u32 = 65534;
        const SHARED_FOLDER: &str = "/dev/shm";
        const FOREIGN: &str = "exit 126";
        const HALTING: &str = "case \"$1\" in version) echo 'drover-engine 0.7.0 contract 1';; has) case \"$2\" in drv_old_*) exit 0;; *) exit 3;; esac;; rename) echo \"$2\" >> \"$HOME/asked\"; exit 1;; esac";
        const UNSAFE: &str = "case \"$1\" in version) echo 'drover-engine 0.7.0 contract 1';; *) echo 'drover-engine: unsafe_runtime' >&2; exit 1;; esac";
        const NEWER: &str = "echo \"$1\" >> \"$HOME/asked\"; echo 'drover-engine 0.9.0 contract 2'";
        const TMUX: &str = "case \"$*\" in *list-sessions*) for s in \"$HOME\"/sessions/*; do [ ! -e \"$s\" ] || echo \"//|${s##*/}|0|1|1|/dev/pts/1|bash|||/srv\"; done;; *has-session*) n=\"${*##*=}\"; [ -e \"$HOME/sessions/${n%% *}\" ];; *new-session*) : > \"$HOME/sessions/$5\";; *rename-session*) [ ! -e \"$HOME/refuses-${3#=}\" ] || exit 1; mv \"$HOME/sessions/${3#=}\" \"$HOME/sessions/$4\";; *attach-session*) echo attached-to-tmux;; *kill-session*) n=\"${*##*=}\"; rm \"$HOME/sessions/$n\"; echo killed-in-tmux;; esac";
        const ELSEWHERE: [&str; 4] = [
            "Linux aarch64",
            "Linux armv7l",
            "Darwin arm64",
            "Darwin x86_64",
        ];

        fn program(path: &Path, body: &str) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }

        type Shown = (Vec<String>, Option<&'static str>);

        fn shown(names: &[&str], state: Option<&'static str>) -> Shown {
            (names.iter().map(|name| name.to_string()).collect(), state)
        }

        struct Machine(tempfile::TempDir);

        impl Machine {
            fn new(engine: Option<&str>, tmux_session: bool) -> Self {
                let home = tempfile::tempdir().unwrap();
                program(&home.path().join("bin/tmux"), TMUX);
                if let Some(body) = engine {
                    program(
                        &home.path().join(".local/share/drover/engine/drover-engine"),
                        body,
                    );
                }
                fs::create_dir(home.path().join("sessions")).unwrap();
                if tmux_session {
                    fs::write(home.path().join("sessions/drv_old_bash_1"), "").unwrap();
                }
                Self(home).on("Linux x86_64")
            }

            fn on(self, system: &str) -> Self {
                let uname =
                    format!("echo asked >> \"$HOME/uname\"; [ \"$*\" = -sm ] && echo '{system}'");
                program(&self.0.path().join("bin/uname"), &uname);
                self
            }

            fn without_tmux(self) -> Self {
                fs::remove_file(self.0.path().join("bin/tmux")).unwrap();
                self.lacking("tmux")
            }

            fn lacking(self, tool: &str) -> Self {
                let tools = self.0.path().join("tools");
                fs::create_dir(&tools).unwrap();
                for folder in ["/usr/bin", "/bin"] {
                    for entry in fs::read_dir(folder).unwrap() {
                        let name = entry.unwrap().file_name();
                        if name != tool && fs::symlink_metadata(tools.join(&name)).is_err() {
                            let source = Path::new(folder).join(&name);
                            std::os::unix::fs::symlink(source, tools.join(&name)).unwrap();
                        }
                    }
                }
                self
            }

            fn runtime_folder(&self) -> PathBuf {
                self.0
                    .path()
                    .join(format!("drover-{}", self.runs("id -u").1.trim()))
            }

            fn with_a_daemon_socket(self) -> (Self, UnixListener) {
                let folder = self.runtime_folder();
                fs::create_dir(&folder).unwrap();
                let socket = UnixListener::bind(folder.join("engine.sock")).unwrap();
                (self, socket)
            }

            fn with_a_daemon_socket_of_the_newer_generation(self) -> (Self, UnixListener) {
                let folder = self.runtime_folder().join("2");
                fs::create_dir_all(&folder).unwrap();
                let socket = UnixListener::bind(folder.join("engine.sock")).unwrap();
                (self, socket)
            }

            fn with_the_socket_of_a_dead_daemon(self) -> Self {
                let (machine, socket) = self.with_a_daemon_socket();
                drop(socket);
                assert!(machine.runtime_folder().join("engine.sock").exists());
                machine
            }

            fn with_a_listening_socket_in_a_folder_of_another_account(
                self,
            ) -> (Self, UnixListener, Option<PathBuf>) {
                let folder = self.runtime_folder();
                if self.runs("id -u").1.trim() == "0" {
                    fs::create_dir(&folder).unwrap();
                    let socket = UnixListener::bind(folder.join("engine.sock")).unwrap();
                    std::os::unix::fs::chown(&folder, Some(SOMEONE_ELSE), None).unwrap();
                    return (self, socket, None);
                }
                let left = Path::new(SHARED_FOLDER).join("engine.sock");
                std::os::unix::fs::symlink(SHARED_FOLDER, &folder).unwrap();
                let _ = fs::remove_file(&left);
                let socket = UnixListener::bind(folder.join("engine.sock")).unwrap();
                (self, socket, Some(left))
            }

            fn hooks(&self, change: crate::hooks::HookChange) -> crate::hooks::Hooks {
                let (ran, said) = self.runs(&engine_cli::hooks_command(change));
                assert!(ran, "{said}");
                crate::hooks::read(&said)
            }

            fn tmux_tabs(&self) -> Vec<String> {
                let mut tabs: Vec<String> = fs::read_dir(self.0.path().join("sessions"))
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect();
                tabs.sort();
                tabs
            }

            fn runs(&self, script: &str) -> (bool, String) {
                self.runs_with_runtime_in(script, self.0.path().to_str().unwrap())
            }

            fn runs_with_runtime_in(&self, script: &str, runtime: &str) -> (bool, String) {
                let home = self.0.path().display();
                let path = if self.0.path().join("tools").exists() {
                    format!("{home}/bin:{home}/tools")
                } else {
                    format!("{home}/bin:/usr/bin:/bin")
                };
                let output = Command::new("/bin/sh")
                    .arg("-c")
                    .arg(script)
                    .env("HOME", self.0.path())
                    .env("DROVER_ENGINE_RUNTIME_DIR", runtime)
                    .env("PATH", path)
                    .output()
                    .unwrap();
                let mut said = String::from_utf8(output.stdout).unwrap();
                said.push_str(&String::from_utf8(output.stderr).unwrap());
                (output.status.success(), said)
            }

            fn answers(&self, script: &str) -> Result<String, &'static str> {
                let (done, said) = self.runs(script);
                let output = ExecOutput {
                    status: Some(u32::from(!done)),
                    stdout: said.clone(),
                    stderr: said.clone(),
                };
                engine_cli::refused(&output).map_err(|refused| refused.code())?;
                assert!(done, "{said}");
                Ok(said)
            }

            fn shows(&self, offered: Option<&str>) -> Shown {
                let said = self.answers(&list_command(offered)).unwrap();
                let listed = parse_list(&said).unwrap();
                let names = listed.sessions.into_iter().map(|session| session.name);
                (names.collect(), listed.engine.map(|state| state.code()))
            }

            fn checks(&self, offered: Option<&str>) -> Result<(), &'static str> {
                let said = self.answers(&check_command(offered))?;
                refusal(&said).map_err(|refused| refused.code())
            }

            fn creates(&self, tab: &str, offered: Option<&str>) -> Result<(), &'static str> {
                let script = create_command(tab, None, None, 80, 24, offered).unwrap();
                let said = self.answers(&script)?;
                refusal(&said).map_err(|refused| refused.code())
            }

            fn refuses_to_create(&self, offered: Option<&str>, code: &str) {
                let before = self.tmux_tabs();
                assert_eq!(self.creates("drv_x_bash_1", offered).unwrap_err(), code);
                assert_eq!(self.tmux_tabs(), before);
            }

            fn keeps_its_tmux_tab_usable(&self) {
                let attach = attach_command("drv_old_bash_1", 5000).unwrap();
                assert_eq!(self.runs(&attach), (true, "attached-to-tmux\n".to_string()));
                let kill = kill_command("drv_old_bash_1").unwrap();
                assert_eq!(self.runs(&kill), (true, "killed-in-tmux\n".to_string()));
            }
        }

        fn heard(said: &str) -> Held {
            parse_list(said).unwrap().held.unwrap()
        }

        fn write<T: Clone>(value: T, over: Option<T>) -> Option<Write<T>> {
            Some(Write {
                value,
                over,
                unanswered: Vec::new(),
            })
        }

        fn naming(name: &str, over: Option<&str>) -> String {
            share_command(&Due {
                name: write(name.to_string(), over.map(str::to_string)),
                rank: None,
            })
            .unwrap()
        }

        fn placing(rank: u64, over: Option<u64>) -> String {
            share_command(&Due {
                name: None,
                rank: write(rank, over),
            })
            .unwrap()
        }

        fn ran(machine: &Machine, script: &str) -> Held {
            let (done, said) = machine.runs(&through_sh(script));
            assert!(done, "{said}");
            read_share(&said).unwrap()
        }

        fn names_folder(machine: &Machine) -> PathBuf {
            machine.0.path().join(".local/share/drover/machine")
        }

        fn name_file(machine: &Machine) -> PathBuf {
            fs::read_dir(names_folder(machine))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.extension().is_some_and(|kind| kind == "name"))
                .unwrap()
        }

        fn values(held: &Held) -> (&str, &str) {
            (held.name.as_str(), held.rank.as_str())
        }

        #[test]
        fn a_machine_says_the_name_and_rank_it_holds_with_or_without_an_engine() {
            let engine = "case \"$1\" in version) echo 'drover-engine 0.33.0 contract 1';; list) echo '//|drv_api_bash_1|0|1|1|||||/srv';; esac";
            for machine in [Machine::new(None, true), Machine::new(Some(engine), false)] {
                let said = machine.answers(&list_command(None)).unwrap();
                let first = heard(&said);
                assert_eq!(values(&first), ("", ""));
                assert!(first
                    .account
                    .ends_with(&format!("|{}", machine.0.path().display())));
                assert_eq!(parse_list(&said).unwrap().sessions.len(), 1);
                let due = Due {
                    name: write("Dev".to_string(), None),
                    rank: write(2048, None),
                };
                let answered = ran(&machine, &share_command(&due).unwrap());
                assert_eq!(values(&answered), ("Dev", "2048"));
                assert_eq!(answered.account, first.account);
                let said = machine.answers(&list_command(None)).unwrap();
                assert_eq!(values(&heard(&said)), ("Dev", "2048"));
            }
        }

        #[test]
        fn the_name_and_rank_are_written_privately_and_one_at_a_time() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("Dev", None));
            ran(&machine, &placing(7, None));
            let mut files: Vec<(String, u32)> = fs::read_dir(names_folder(&machine))
                .unwrap()
                .map(|entry| {
                    let entry = entry.unwrap();
                    let mode = entry.metadata().unwrap().permissions().mode() & 0o777;
                    let name = entry.file_name().into_string().unwrap();
                    (name.split_once('.').unwrap().1.to_string(), mode)
                })
                .collect();
            files.sort();
            assert_eq!(
                files,
                [("name".to_string(), 0o600), ("rank".to_string(), 0o600)]
            );
        }

        #[test]
        fn a_write_replaces_only_the_value_the_device_has_seen() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("Theirs", None));
            ran(&machine, &placing(9, None));
            for refused in [naming("Ours", Some("Old")), naming("Ours", None)] {
                assert_eq!(values(&ran(&machine, &refused)), ("Theirs", "9"));
            }
            for refused in [placing(3, Some(5)), placing(3, None)] {
                assert_eq!(values(&ran(&machine, &refused)), ("Theirs", "9"));
            }
            let mixed = Due {
                name: write("Ours".to_string(), Some("Theirs".to_string())),
                rank: write(3, Some(5)),
            };
            let answered = ran(&machine, &share_command(&mixed).unwrap());
            assert_eq!(values(&answered), ("Ours", "9"));
            assert_eq!(
                values(&ran(&machine, &naming("Ours", Some("Old")))),
                ("Ours", "9")
            );
            fs::remove_file(name_file(&machine)).unwrap();
            assert_eq!(
                values(&ran(&machine, &naming("Again", Some("Ours")))),
                ("Again", "9")
            );
        }

        #[test]
        fn a_write_replaces_a_value_sent_before_and_never_answered() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("It's first", None));
            ran(&machine, &placing(3, None));
            let due = Due {
                name: Some(Write {
                    value: "Third".to_string(),
                    over: Some("Old".to_string()),
                    unanswered: vec!["It's first".to_string(), "Second".to_string()],
                }),
                rank: Some(Write {
                    value: 9,
                    over: None,
                    unanswered: vec![3, 5],
                }),
            };
            let answered = ran(&machine, &share_command(&due).unwrap());
            assert_eq!(values(&answered), ("Third", "9"));
        }

        #[test]
        fn a_file_edited_by_hand_is_read_and_written_like_any_other() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("Dev", None));
            let file = name_file(&machine);
            fs::write(&file, "Mine\r\n").unwrap();
            let said = machine.answers(&list_command(None)).unwrap();
            assert_eq!(heard(&said).name, "Mine");
            assert_eq!(ran(&machine, &naming("Next", Some("Other"))).name, "Mine");
            assert_eq!(ran(&machine, &naming("Next", Some("Mine"))).name, "Next");
            for content in ["\nleft\n", "\r\nleft\n", "\n"] {
                fs::write(&file, content).unwrap();
                let said = machine.answers(&list_command(None)).unwrap();
                assert_eq!(heard(&said).name, "", "{content:?}");
                assert_eq!(ran(&machine, &naming("Back", None)).name, "Back");
            }
        }

        #[test]
        fn a_name_with_shell_text_is_written_as_text_and_runs_nothing() {
            let hostile = r#"$(touch "$HOME/pwned") `id` 'q' "d" \n \\ ; | & %s %n"#;
            let machine = Machine::new(None, false);
            assert_eq!(ran(&machine, &naming(hostile, None)).name, hostile);
            let said = machine.answers(&list_command(None)).unwrap();
            assert_eq!(heard(&said).name, hostile);
            assert_eq!(ran(&machine, &naming("!", Some(hostile))).name, "!");
            assert_eq!(ran(&machine, &naming(hostile, Some("!"))).name, hostile);
            assert!(!machine.0.path().join("pwned").exists());
            for refused in ["a\nb", "a\tb", "a\u{1b}b", "", " a", "a\u{202e}b"] {
                let due = Due {
                    name: write(refused.to_string(), None),
                    rank: None,
                };
                assert!(share_command(&due).is_err(), "{refused:?}");
            }
            for rank in [0, u64::MAX] {
                let due = Due {
                    name: None,
                    rank: write(rank, None),
                };
                assert!(share_command(&due).is_err());
            }
        }

        #[test]
        fn what_a_file_or_a_folder_holds_cannot_pass_for_the_name_of_the_machine() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("Dev", None));
            ran(&machine, &placing(1, None));
            fs::write(name_file(&machine), "Mine\n__drover_machine_rank|999\n").unwrap();
            let said = machine.answers(&list_command(None)).unwrap();
            assert_eq!(values(&heard(&said)), ("Mine", "1"));
            let forged =
                format!("{said}//|drv_a_bash_1|0|1|1|||||/srv/x\n__drover_machine_name|evil\n");
            assert_eq!(heard(&forged).name, "Mine");
        }

        #[test]
        fn a_huge_file_is_read_in_part_and_not_written_over() {
            let machine = Machine::new(None, true);
            ran(&machine, &naming("Dev", None));
            fs::write(name_file(&machine), "x".repeat(8 << 20)).unwrap();
            let said = machine.answers(&list_command(None)).unwrap();
            assert_eq!(heard(&said).name, "x".repeat(HELD_MAX as usize));
            assert_eq!(parse_list(&said).unwrap().sessions.len(), 1);
            let answered = ran(&machine, &naming("Dev", Some("Dev")));
            assert_eq!(answered.name.len(), HELD_MAX as usize);
            assert_eq!(fs::metadata(name_file(&machine)).unwrap().len(), 8 << 20);
        }

        #[test]
        fn a_home_shared_by_two_machines_holds_one_file_for_each() {
            let machine = Machine::new(None, false);
            let on = |id: &str, script: String| {
                let file = machine.0.path().join("machine-id");
                fs::write(&file, id).unwrap();
                script.replace("/etc/machine-id", file.to_str().unwrap())
            };
            let first = "0123456789abcdef0123456789abcdef\n";
            let second = "fedcba9876543210fedcba9876543210\n";
            for (id, name) in [(first, "One"), (second, "Two"), ("../../x\n", "Unnamed")] {
                let (done, said) = machine.runs(&on(id, naming(name, None)));
                assert!(done, "{said}");
            }
            for (id, name) in [(first, "One"), (second, "Two"), ("", "Unnamed")] {
                let said = machine.answers(&on(id, list_command(None))).unwrap();
                assert_eq!(heard(&said).name, name);
            }
            let absent = list_command(None).replace("/etc/machine-id", "/nowhere/machine-id");
            let said = machine.answers(&absent).unwrap();
            assert!(heard(&said).account.starts_with("default|"));
            assert_eq!(heard(&said).name, "Unnamed");
        }

        #[test]
        fn a_write_the_machine_cannot_finish_is_said_and_leaves_the_old_name() {
            let machine = Machine::new(None, false);
            ran(&machine, &naming("Dev", None));
            let other = naming("Other", Some("Dev"));
            let full = format!("trap '' XFSZ; ulimit -f 0; {other}");
            assert!(!machine.runs(&full).0);
            let said = machine.answers(&list_command(None)).unwrap();
            assert_eq!(heard(&said).name, "Dev");
            let folder = names_folder(&machine);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            fs::remove_dir_all(&folder).unwrap();
            fs::write(&folder, "").unwrap();
            assert!(!machine.runs(&other).0);
        }

        fn works_with_tmux_alone(machine: &Machine, offered: Option<&str>) {
            assert_eq!(machine.shows(offered), shown(&["old"], None));
            assert_eq!(machine.checks(offered), Ok(()));
            let create = create_command("drv_x_bash_1", None, None, 80, 24, offered).unwrap();
            assert_eq!(machine.runs(&create), (true, "__drover_tmux\n".to_string()));
            let tabs = listing(&row("drv_x_bash_1", 1, 1, "bash", "/srv"));
            let rename = rename_command("y", &tabs[0].tabs).unwrap();
            assert_eq!(machine.runs(&rename), (true, String::new()));
            assert_eq!(machine.tmux_tabs(), ["drv_old_bash_1", "drv_y_bash_1"]);
            let attach = attach_command("drv_y_bash_1", 5000).unwrap();
            assert_eq!(
                machine.runs(&attach),
                (true, "attached-to-tmux\n".to_string())
            );
            let kill = kill_command("drv_y_bash_1").unwrap();
            assert_eq!(machine.runs(&kill), (true, "killed-in-tmux\n".to_string()));
            let whole = session_kill_command(&tabs[0].tabs).unwrap();
            assert_eq!(machine.runs(&whole), (true, String::new()));
            assert_eq!(machine.runs(&create), (true, "__drover_tmux\n".to_string()));
            assert_eq!(machine.runs(&whole), (true, "killed-in-tmux\n".to_string()));
            assert_eq!(machine.tmux_tabs(), ["drv_old_bash_1"]);
        }

        #[test]
        fn a_session_is_hidden_where_each_tab_lives_and_a_failure_is_said() {
            let engine = "case \"$1\" in version) echo 'drover-engine 0.29.0 contract 1';; has) [ \"$2\" = drv_api_bash_2 ] || exit 3;; order) [ ! -e \"$HOME/refuses\" ] || { echo 'drover-engine: invalid_input' >&2; exit 1; }; echo \"$2 $3\" >> \"$HOME/asked\";; esac";
            let machine = Machine::new(Some(engine), false);
            let home = machine.0.path();
            program(
                &home.join("bin/tmux"),
                "case \"$1\" in set-option) echo \"$5 $3\" >> \"$HOME/set\";; esac",
            );
            let tabs = listing(&format!(
                "{}{}",
                ordered("drv_api_claude_1", "2000", "/srv"),
                ordered("drv_api_bash_2", "2000", "/srv")
            ));
            let command = hide_command(&tabs[0].tabs, true).unwrap();
            machine.answers(&command).unwrap();
            assert_eq!(
                fs::read_to_string(home.join("set")).unwrap(),
                "1000002000 =drv_api_claude_1:\n"
            );
            assert_eq!(
                fs::read_to_string(home.join("asked")).unwrap(),
                "1000002000 drv_api_bash_2\n"
            );
            fs::write(home.join("refuses"), "").unwrap();
            let (done, said) = machine.runs(&command);
            assert!(!done && said.contains("invalid_input"), "{said}");
        }

        #[test]
        fn every_tab_of_a_session_is_closed_when_the_list_cannot_be_saved() {
            let body = |refusal: &str| {
                format!(
                    "case \"$1\" in version) echo 'drover-engine 0.29.0 contract 1';; has) exit 0;; kill) echo \"$2\" >> \"$HOME/asked\"; echo 'drover-engine: No space left on device (os error 28)' >&2; echo 'drover-engine: {refusal}' >&2; exit 1;; esac"
                )
            };
            let rows = format!(
                "{}{}",
                row("drv_api_bash_1", 1, 1, "bash", "/srv"),
                row("drv_api_bash_2", 1, 1, "bash", "/srv")
            );
            let command = session_kill_command(&listing(&rows)[0].tabs).unwrap();
            for (refusal, code, asked) in [
                (
                    "list_not_saved",
                    Err("engine_list_unsaved"),
                    "drv_api_bash_1\ndrv_api_bash_2\n",
                ),
                ("unreachable", Err("engine_unreachable"), "drv_api_bash_1\n"),
            ] {
                let machine = Machine::new(Some(&body(refusal)), false);
                assert_eq!(machine.answers(&command).map(drop), code);
                let kills = fs::read_to_string(machine.0.path().join("asked")).unwrap();
                assert_eq!(kills, asked, "{refusal}");
            }
        }

        #[test]
        fn a_server_the_engine_is_offered_on_starts_nothing_new_without_it() {
            let machine = Machine::new(None, true);
            assert_eq!(
                machine.shows(OFFERED),
                shown(&["old"], Some("engine_required"))
            );
            assert_eq!(machine.checks(OFFERED), Err("engine_required"));
            machine.refuses_to_create(OFFERED, "engine_required");
            let tabs = listing(&row("drv_old_bash_1", 1, 1, "bash", "/srv"));
            let rename = rename_command("web", &tabs[0].tabs).unwrap();
            assert_eq!(machine.runs(&rename), (true, String::new()));
            assert_eq!(machine.tmux_tabs(), ["drv_web_bash_1"]);
            let back = rename_command(
                "old",
                &listing(&row("drv_web_bash_1", 1, 1, "bash", "/"))[0].tabs,
            );
            assert_eq!(machine.runs(&back.unwrap()), (true, String::new()));
            machine.keeps_its_tmux_tab_usable();
            assert!(!machine.0.path().join(".local").exists());

            let bare = Machine::new(None, false).without_tmux();
            assert_eq!(bare.shows(OFFERED), shown(&[], Some("engine_required")));
            assert_eq!(bare.checks(OFFERED), Err("engine_required"));
            assert_eq!(
                bare.creates("drv_x_bash_1", OFFERED),
                Err("engine_required")
            );
            assert!(!bare.0.path().join(".local").exists());
        }

        #[test]
        fn a_system_without_the_engine_works_with_tmux_as_before() {
            for system in ELSEWHERE {
                works_with_tmux_alone(&Machine::new(None, true).on(system), OFFERED);
                let bare = Machine::new(None, false).without_tmux().on(system);
                assert_eq!(bare.checks(OFFERED), Err("tmux_missing"), "{system}");
                assert_eq!(
                    bare.creates("drv_x_bash_1", OFFERED),
                    Err("tmux_missing"),
                    "{system}"
                );
                let (_, said) = bare.runs(&list_command(OFFERED));
                assert_eq!(parse_list(&said).unwrap_err().code(), "tmux_missing");
            }
            works_with_tmux_alone(&Machine::new(None, true), None);
        }

        #[test]
        fn a_working_engine_is_driven_without_asking_what_the_system_is() {
            let both = Machine::new(Some(WORKING), true);
            assert_eq!(both.shows(OFFERED), shown(&["new", "old"], None));
            assert_eq!(both.checks(OFFERED), Ok(()));
            let said = both.answers(&list_command(OFFERED)).unwrap();
            let kept: Vec<bool> = parse_list(&said)
                .unwrap()
                .sessions
                .iter()
                .map(|session| session.tabs[0].engine)
                .collect();
            assert_eq!(kept, [true, false]);
            let create = create_command("drv_x_bash_1", None, None, 80, 24, OFFERED).unwrap();
            assert_eq!(both.runs(&create), (true, String::new()));
            assert_eq!(both.tmux_tabs(), ["drv_old_bash_1"]);
            assert!(!both.0.path().join("uname").exists());
        }

        #[test]
        fn a_pane_gets_no_byte_from_an_engine_that_cannot_answer() {
            let attach = attach_command("drv_new_bash_1", 5000).unwrap();
            let lost = Machine::new(Some(DEAF), false);
            assert_eq!(lost.runs(&attach), (false, String::new()));
            let kept = Machine::new(Some(DEAF), true);
            let in_tmux = attach_command("drv_old_bash_1", 5000).unwrap();
            assert_eq!(
                kept.runs(&in_tmux),
                (true, "attached-to-tmux\n".to_string())
            );
        }

        #[test]
        fn an_engine_that_cannot_be_reached_is_said_beside_the_tmux_sessions() {
            let alone = Machine::new(Some(DEAF), false);
            assert_eq!(alone.shows(OFFERED), shown(&[], Some("engine_unreachable")));
            let beside = Machine::new(Some(DEAF), true);
            assert_eq!(
                beside.shows(OFFERED),
                shown(&["old"], Some("engine_unreachable"))
            );
            beside.refuses_to_create(OFFERED, "engine_unreachable");
            let kill = kill_command("drv_old_bash_1").unwrap();
            assert_eq!(beside.runs(&kill), (true, "killed-in-tmux\n".to_string()));
            let (done, said) = alone.runs(&kill);
            assert!(
                !done && said.contains("drover-engine: unreachable"),
                "{said}"
            );
        }

        #[test]
        fn an_engine_file_that_cannot_run_is_never_written_over_nor_offered_again() {
            let foreign = Machine::new(Some(FOREIGN), true);
            let forbidden = Machine::new(Some(WORKING), true);
            let file = forbidden
                .0
                .path()
                .join(".local/share/drover/engine/drover-engine");
            fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
            for machine in [&foreign, &forbidden] {
                assert_eq!(
                    machine.shows(OFFERED),
                    shown(&["old"], Some("engine_unusable"))
                );
                assert_eq!(machine.checks(OFFERED), Err("engine_unusable"));
                machine.refuses_to_create(OFFERED, "engine_unusable");
                machine.keeps_its_tmux_tab_usable();
            }
            let bare = Machine::new(Some(FOREIGN), false).without_tmux();
            assert_eq!(bare.shows(OFFERED), shown(&[], Some("engine_unusable")));
            assert_eq!(
                bare.creates("drv_x_bash_1", OFFERED),
                Err("engine_unusable")
            );
            assert_eq!(bare.checks(None), Err("engine_unusable"));
        }

        #[test]
        fn an_engine_file_that_cannot_run_is_ignored_where_no_engine_is_offered() {
            works_with_tmux_alone(
                &Machine::new(Some(FOREIGN), true).on("Linux aarch64"),
                OFFERED,
            );
            works_with_tmux_alone(&Machine::new(Some(FOREIGN), true), None);
            let bare = Machine::new(Some(FOREIGN), false)
                .without_tmux()
                .on("Linux aarch64");
            assert_eq!(bare.checks(OFFERED), Err("tmux_missing"));
        }

        #[test]
        fn an_engine_that_may_hold_sessions_is_never_called_absent() {
            let (silent, _socket) = Machine::new(Some(FOREIGN), true).with_a_daemon_socket();
            assert_eq!(
                silent.shows(OFFERED),
                shown(&["old"], Some("engine_unreachable"))
            );
            silent.refuses_to_create(OFFERED, "engine_unreachable");
            let attach = attach_command("drv_gone_bash_1", 5000).unwrap();
            assert_eq!(silent.runs(&attach), (false, String::new()));
            let unsafe_folder = Machine::new(Some(UNSAFE), true);
            assert_eq!(
                unsafe_folder.shows(OFFERED),
                shown(&["old"], Some("engine_unsafe"))
            );
            unsafe_folder.refuses_to_create(OFFERED, "engine_unsafe");
            assert_eq!(
                Machine::new(Some(UNSAFE), false).shows(OFFERED),
                shown(&[], Some("engine_unsafe"))
            );
        }

        #[test]
        fn sessions_of_a_daemon_whose_file_is_gone_are_never_reported_as_gone() {
            let attach = attach_command("drv_new_bash_1", 5000).unwrap();
            let (beside, _beside_socket) = Machine::new(None, true).with_a_daemon_socket();
            let (alone, _alone_socket) = Machine::new(None, false)
                .without_tmux()
                .with_a_daemon_socket();
            assert_eq!(beside.shows(OFFERED), shown(&["old"], Some("engine_lost")));
            assert_eq!(alone.shows(OFFERED), shown(&[], Some("engine_lost")));
            for machine in [&beside, &alone] {
                assert_eq!(machine.creates("drv_x_bash_1", OFFERED), Err("engine_lost"));
                assert_eq!(machine.checks(OFFERED), Err("engine_lost"));
                assert_eq!(machine.runs(&attach), (false, String::new()));
                let title = title_command("drv_new_bash_1", "a").unwrap();
                assert_eq!(machine.answers(&title), Err("engine_unreachable"));
            }
            assert_eq!(beside.tmux_tabs(), ["drv_old_bash_1"]);
            beside.keeps_its_tmux_tab_usable();
        }

        #[test]
        fn a_daemon_of_the_newer_generation_whose_file_is_gone_is_not_reported_as_gone() {
            let (machine, socket) =
                Machine::new(None, true).with_a_daemon_socket_of_the_newer_generation();
            assert_eq!(machine.shows(OFFERED), shown(&["old"], Some("engine_lost")));
            assert_eq!(machine.creates("drv_x_bash_1", OFFERED), Err("engine_lost"));
            drop(socket);
            assert_eq!(
                machine.shows(OFFERED),
                shown(&["old"], Some("engine_required"))
            );
        }

        #[test]
        fn the_socket_of_a_dead_daemon_is_not_taken_for_a_running_engine() {
            let machine = Machine::new(None, true).with_the_socket_of_a_dead_daemon();
            assert_eq!(
                machine.shows(OFFERED),
                shown(&["old"], Some("engine_required"))
            );
            works_with_tmux_alone(&machine, None);
            let bare = Machine::new(None, false)
                .without_tmux()
                .on("Linux aarch64")
                .with_the_socket_of_a_dead_daemon();
            assert_eq!(bare.checks(OFFERED), Err("tmux_missing"));
        }

        #[test]
        fn a_listening_socket_in_a_folder_of_another_account_changes_nothing() {
            let (machine, _socket, left) =
                Machine::new(None, true).with_a_listening_socket_in_a_folder_of_another_account();
            let listening = fs::read_to_string("/proc/net/unix").unwrap();
            let bound = machine.runtime_folder().join("engine.sock");
            let seen = listening.contains(bound.to_str().unwrap());
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert!(seen, "the socket of the test is not listed as listening");
                assert_eq!(
                    machine.shows(OFFERED),
                    shown(&["old"], Some("engine_required"))
                );
                works_with_tmux_alone(&machine, None);
            }));
            if let Some(left) = left {
                fs::remove_file(left).unwrap();
            }
            outcome.unwrap();
        }

        #[test]
        fn a_rename_that_fails_on_one_tab_stops_there_and_says_so() {
            let rows = format!(
                "{}{}",
                row("drv_old_bash_1", 1, 1, "bash", "/srv"),
                row("drv_old_bash_2", 1, 2, "bash", "/srv")
            );
            let rename = rename_command("web", &listing(&rows)[0].tabs).unwrap();

            let in_tmux = Machine::new(None, true);
            let sessions = in_tmux.0.path().join("sessions");
            fs::write(sessions.join("drv_old_bash_2"), "").unwrap();
            fs::write(in_tmux.0.path().join("refuses-drv_old_bash_1"), "").unwrap();
            assert!(!in_tmux.runs(&rename).0);
            assert_eq!(in_tmux.tmux_tabs(), ["drv_old_bash_1", "drv_old_bash_2"]);
            fs::remove_file(in_tmux.0.path().join("refuses-drv_old_bash_1")).unwrap();
            assert_eq!(in_tmux.runs(&rename), (true, String::new()));
            assert_eq!(in_tmux.tmux_tabs(), ["drv_web_bash_1", "drv_web_bash_2"]);

            let in_engine = Machine::new(Some(HALTING), false);
            assert!(!in_engine.runs(&rename).0);
            let asked = fs::read_to_string(in_engine.0.path().join("asked")).unwrap();
            assert_eq!(asked, "drv_old_bash_1\n");
        }

        #[test]
        fn a_runtime_folder_written_with_a_closing_slash_is_the_same_folder() {
            let (machine, _socket) = Machine::new(None, true).with_a_daemon_socket();
            let closed = format!("{}/", machine.0.path().display());
            let (done, said) = machine.runs_with_runtime_in(&list_command(OFFERED), &closed);
            assert!(done, "{said}");
            let state = parse_list(&said).unwrap().engine.unwrap();
            assert_eq!(state.code(), "engine_lost");
        }

        #[test]
        fn a_rename_stops_before_touching_anything_when_the_engine_does_not_answer() {
            let machine = Machine::new(Some(DEAF), true);
            let tabs = listing(&row("drv_old_bash_1", 1, 1, "bash", "/srv"));
            let rename = rename_command("web", &tabs[0].tabs).unwrap();
            let (done, said) = machine.runs(&rename);
            assert!(
                !done && said.contains("drover-engine: unreachable"),
                "{said}"
            );
            assert_eq!(machine.tmux_tabs(), ["drv_old_bash_1"]);
            let healthy = Machine::new(Some(WORKING), true);
            assert_eq!(healthy.runs(&rename), (true, String::new()));
            assert_eq!(healthy.tmux_tabs(), ["drv_web_bash_1"]);
        }

        #[test]
        fn an_engine_of_another_contract_is_asked_its_version_and_nothing_else() {
            let beside = Machine::new(Some(NEWER), true);
            assert_eq!(
                beside.shows(OFFERED),
                shown(&["old"], Some("engine_version"))
            );
            beside.refuses_to_create(OFFERED, "engine_version");
            let attach = attach_command("drv_old_bash_1", 5000).unwrap();
            assert_eq!(
                beside.runs(&attach),
                (true, "attached-to-tmux\n".to_string())
            );
            let asked = fs::read_to_string(beside.0.path().join("asked")).unwrap();
            assert_eq!(asked, "version\nversion\nversion\n");
        }

        #[test]
        fn a_tmux_tab_passes_on_what_its_program_copies_and_leaves_the_server_alone() {
            const RECORDING: &str = "case \"$*\" in *has-session*) exit 0;; *attach-session*) echo attached-to-tmux;; *) echo \"$*\" >> \"$HOME/options\";; esac";
            let attach = attach_command("drv_old_bash_1", 5000).unwrap();
            assert!(!attach.contains("set-clipboard") && !attach.contains(" -s "));
            let machine = Machine::new(None, true);
            let home = machine.0.path();
            program(&home.join("bin/tmux"), RECORDING);
            assert_eq!(
                machine.runs(&attach),
                (true, "attached-to-tmux\n".to_string())
            );
            assert_eq!(
                fs::read_to_string(home.join("options")).unwrap(),
                "set-option -w -t =drv_old_bash_1: allow-passthrough on\n"
            );
        }
        const CLAUDE_IN_FRONT: &str = "echo '4242 4242 4242 pts/1 claude'";
        const ANSWERING: &str = "{ pwd; echo \"$*\"; echo \"$CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC\"; } >> \"$HOME/asked\"; cat \"$HOME/answer\"";
        const HANGING: &str = "echo hung >> \"$HOME/asked\"; exec sleep 30";
        const ASKED_ONCE: &str = "/\nagents --json\n1\n";
        const HOSTILE_ANSWER: &str = r##"[
  {
    "pid": 4242,
    "cwd": "/srv/private-folder it's \"}, {\"pid\": 7, \"status\": \"busy\"} | $(touch \"$HOME/pwned\") `touch \"$HOME/pwned\"` \\",
    "kind": "interactive",
    "name": "private-name\n__drover_agent|7|busy|\u0022",
    "sessionId": "private-session",
    "status": "waiting",
    "waitingFor": "permission prompt"
  },
  { "pid": 43, "status": "waiting", "waitingFor": "input needed", "nested": { "pid": 99, "status": "busy" } },
  { "pid": 44, "status": "waiting", "waitingFor": "private-reason" },
  { "pid": 45, "status": "busy", "list": [ { "pid": 98, "status": "idle" } ] },
  { "pid": 46, "status": "idle" },
  { "pid": 47, "status": "private-status" },
  { "pid": "48", "status": "busy" },
  { "pid": -49, "status": "busy" },
  { "pid": 50 },
  { "status": "busy" },
  [ { "pid": 51, "status": "busy" } ],
  { "pid": 53, "status": "waiting", "waitingFor": "sandbox request" }
]
"##;
        const DEAF_TO_THE_FIRST_SIGNAL: &str =
            "trap '' TERM; echo deaf >> \"$HOME/asked\"; sleep 20; echo '[]'";
        const LEAVING_A_CHILD: &str =
            "sleep 20 & echo child >> \"$HOME/asked\"; cat \"$HOME/answer\"";
        const LEAVING_A_CHILD_AND_NO_ANSWER: &str = "sleep 20 & echo child >> \"$HOME/asked\"";
        const KEPT_OF_THE_ANSWER: [&str; 7] = [
            "__drover_agent|4242|waiting|permission",
            "__drover_agent|43|waiting|question",
            "__drover_agent|44|waiting|",
            "__drover_agent|45|busy|",
            "__drover_agent|46|idle|",
            "__drover_agent|53|waiting|permission",
            "__drover_agents",
        ];

        fn with_claude_in_front(machine: Machine, claude: &str, body: &str) -> Machine {
            program(&machine.0.path().join("bin/ps"), CLAUDE_IN_FRONT);
            program(&machine.0.path().join(claude), body);
            machine
        }

        fn asked(machine: &Machine) -> String {
            fs::read_to_string(machine.0.path().join("asked")).unwrap_or_default()
        }

        fn answers_of_claude(said: &str) -> Vec<&str> {
            said.lines()
                .filter(|line| line.starts_with(AGENT_MARKER))
                .collect()
        }

        #[test]
        fn of_what_claude_answers_only_a_pid_a_status_and_a_kind_leave_the_machine() {
            let machine = with_claude_in_front(Machine::new(None, true), "bin/claude", ANSWERING);
            let home = machine.0.path();
            let on_one_line: String = HOSTILE_ANSWER.lines().map(str::trim).collect();
            let compact = on_one_line.replace(": ", ":").replace(", ", ",");
            assert!(compact
                .starts_with(r#"[{"pid":4242,"cwd":"/srv/private-folder it's \"},{\"pid\":7,"#));
            for answer in [HOSTILE_ANSWER, &on_one_line, &compact] {
                fs::write(home.join("answer"), answer).unwrap();
                let said = machine.answers(&list_command_asking_claude(None)).unwrap();
                assert_eq!(answers_of_claude(&said), KEPT_OF_THE_ANSWER, "{answer}");
                assert!(
                    !said.contains("private") && !said.contains("pwned"),
                    "{said}"
                );
                assert!(!home.join("pwned").exists());
                assert_eq!(asked(&machine), ASKED_ONCE);
                fs::remove_file(home.join("asked")).unwrap();
                let (listing, glance) = read_list(&said).unwrap();
                assert!(glance.answered);
                assert_eq!(listing.sessions[0].tabs[0].pid, Some(4242));
                assert_eq!(
                    glance.seen.get(&4242),
                    Some(&Seen::Waiting(Some(StateKind::Permission)))
                );
            }
        }

        #[test]
        fn a_listing_that_does_not_ask_never_starts_claude() {
            let machine = with_claude_in_front(Machine::new(None, true), "bin/claude", ANSWERING);
            fs::write(machine.0.path().join("answer"), HOSTILE_ANSWER).unwrap();
            let said = machine.answers(&list_command(None)).unwrap();
            assert!(answers_of_claude(&said).is_empty());
            assert_eq!(
                read_list(&said).unwrap().0.sessions[0].tabs[0].pid,
                Some(4242)
            );
            assert_eq!(asked(&machine), "");
        }

        #[test]
        fn a_claude_that_hangs_is_stopped_and_the_sessions_are_listed_all_the_same() {
            let machine = with_claude_in_front(Machine::new(None, true), "bin/claude", HANGING);
            let started = std::time::Instant::now();
            let said = machine.answers(&list_command_asking_claude(None)).unwrap();
            assert!(started.elapsed() < std::time::Duration::from_secs(15));
            assert_eq!(asked(&machine), "hung\n");
            assert!(answers_of_claude(&said).is_empty());
            let (listing, glance) = read_list(&said).unwrap();
            assert_eq!(listing.sessions[0].name, "old");
            assert!(glance.seen.is_empty() && !glance.answered);
        }

        fn listed_within(machine: &Machine, seconds: u64) -> String {
            let started = std::time::Instant::now();
            let said = machine.answers(&list_command_asking_claude(None)).unwrap();
            let took = started.elapsed();
            assert!(took < std::time::Duration::from_secs(seconds), "{took:?}");
            assert_eq!(read_list(&said).unwrap().0.sessions[0].name, "old");
            said
        }

        #[test]
        fn a_claude_deaf_to_the_first_signal_or_leaving_a_child_does_not_hold_the_listing() {
            let deaf = with_claude_in_front(
                Machine::new(None, true),
                "bin/claude",
                DEAF_TO_THE_FIRST_SIGNAL,
            );
            let said = listed_within(&deaf, 12);
            assert_eq!(asked(&deaf), "deaf\n");
            assert!(answers_of_claude(&said).is_empty());

            let silent = with_claude_in_front(
                Machine::new(None, true),
                "bin/claude",
                LEAVING_A_CHILD_AND_NO_ANSWER,
            );
            let said = listed_within(&silent, 12);
            assert_eq!(asked(&silent), "child\n");
            assert!(!read_list(&said).unwrap().1.answered);

            let answering =
                with_claude_in_front(Machine::new(None, true), "bin/claude", LEAVING_A_CHILD);
            fs::write(answering.0.path().join("answer"), HOSTILE_ANSWER).unwrap();
            let said = listed_within(&answering, 3);
            assert_eq!(answers_of_claude(&said), KEPT_OF_THE_ANSWER);
        }

        #[test]
        fn claude_is_found_in_the_folder_of_its_installer_and_nothing_is_asked_without_it() {
            let installed = with_claude_in_front(
                Machine::new(None, true).lacking("claude"),
                ".local/bin/claude",
                ANSWERING,
            );
            fs::write(installed.0.path().join("answer"), HOSTILE_ANSWER).unwrap();
            let said = installed
                .answers(&list_command_asking_claude(None))
                .unwrap();
            assert_eq!(answers_of_claude(&said), KEPT_OF_THE_ANSWER);
            assert_eq!(asked(&installed), ASKED_ONCE);

            let absent = Machine::new(None, true).lacking("claude");
            program(&absent.0.path().join("bin/ps"), CLAUDE_IN_FRONT);
            let (done, said) = absent.runs(&list_command_asking_claude(None));
            assert!(done, "{said}");
            assert!(
                !said.contains("claude: ") && !said.contains("not found"),
                "{said}"
            );
            assert_eq!(read_list(&said).unwrap().0.sessions[0].name, "old");

            let unbounded = with_claude_in_front(
                Machine::new(None, true).lacking("timeout"),
                "bin/claude",
                ANSWERING,
            );
            let said = unbounded
                .answers(&list_command_asking_claude(None))
                .unwrap();
            assert!(answers_of_claude(&said).is_empty());
            assert_eq!(asked(&unbounded), "");
            assert_eq!(read_list(&said).unwrap().0.sessions[0].name, "old");
        }

        const AWK_THAT_IS_NOT_MAWK: &str = "if [ \"$1 $2\" = '-W version' ]; then echo 'awk: unknown option -W ignored'; exit 2; fi; [ \"$1\" != -W ] || { echo interactive >> \"$HOME/awk\"; exit 2; }; exec /usr/bin/awk \"$@\"";
        const AWK_THAT_IS_MAWK: &str = "if [ \"$1 $2\" = '-W version' ]; then echo 'mawk 1.3.4 20250131'; exit; fi; [ \"$1\" != -W ] || { echo \"$2\" >> \"$HOME/awk\"; shift 2; }; exec /usr/bin/awk \"$@\"";

        #[test]
        fn only_mawk_is_told_to_read_the_answer_as_it_comes() {
            for (awk, told) in [
                (AWK_THAT_IS_NOT_MAWK, ""),
                (AWK_THAT_IS_MAWK, "interactive\n"),
            ] {
                let machine =
                    with_claude_in_front(Machine::new(None, true), "bin/claude", ANSWERING);
                let home = machine.0.path();
                program(&home.join("bin/awk"), awk);
                fs::write(home.join("answer"), HOSTILE_ANSWER).unwrap();
                let said = machine.answers(&list_command_asking_claude(None)).unwrap();
                assert_eq!(answers_of_claude(&said), KEPT_OF_THE_ANSWER, "{awk}");
                let options = fs::read_to_string(home.join("awk")).unwrap_or_default();
                assert_eq!(options, told, "{awk}");
            }
        }

        #[test]
        fn a_reply_is_asked_of_the_engine_and_read_whatever_it_holds() {
            use crate::reply::{self, ReplyAction};

            const REPLYING: &str = "case \"$1\" in version) echo 'drover-engine 0.31.1 contract 1';; reply) shift; echo \"$*\" >> \"$HOME/asked\"; case \"$1\" in drv_a_bash_1) echo 'drover-engine: unknown_tab' >&2; exit 3;; esac; case \"$2\" in take) printf '%s\\n' '//reply|done\\n//end | $(id)';; esac;; esac";
            const OLDER: &str = "case \"$1\" in version) echo 'drover-engine 0.31.0 contract 1';; *) echo 'drover-engine: usage' >&2; exit 2;; esac";
            let told = |machine: &Machine, tab: &str, action| {
                let command = engine_cli::reply_command(tab, action).unwrap();
                let (ran, said) = machine.runs(&command);
                assert!(ran, "{said}");
                reply::read(&said).map_err(|err| err.code())
            };
            const BEHIND: &str = "case \"$1\" in version) echo 'drover-engine 0.31.1 contract 1';; *) echo 'drover-engine: protocol' >&2; exit 1;; esac";
            let machine = Machine::new(Some(REPLYING), false);
            let tab = "drv_a_claude_1";
            assert_eq!(told(&machine, tab, ReplyAction::Arm), Ok(None));
            assert_eq!(
                told(&machine, tab, ReplyAction::Take),
                Ok(Some("done\n//end | $(id)".to_string()))
            );
            assert_eq!(told(&machine, tab, ReplyAction::Off), Ok(None));
            assert_eq!(
                told(&machine, "drv_a_bash_1", ReplyAction::Arm),
                Err("reply_tmux")
            );
            assert_eq!(
                fs::read_to_string(machine.0.path().join("asked")).unwrap(),
                "drv_a_claude_1 arm\ndrv_a_claude_1 take\ndrv_a_claude_1 off\ndrv_a_bash_1 arm\n"
            );
            let behind = Machine::new(Some(BEHIND), false);
            assert_eq!(told(&behind, tab, ReplyAction::Arm), Err("reply_restart"));
            for without in [Machine::new(Some(OLDER), false), Machine::new(None, false)] {
                assert_eq!(told(&without, tab, ReplyAction::Arm), Err("reply_engine"));
            }
        }

        #[test]
        fn hooks_are_asked_of_the_engine_and_an_older_engine_or_none_is_told_apart() {
            use crate::hooks::{HookAction, HookAgent, HookStanding, HooksEngine};

            const HOOKING: &str = "case \"$1\" in version) echo 'drover-engine 0.12.0 contract 1';; hooks) shift; echo \"$*\" >> \"$HOME/asked\"; if [ \"$2\" = grok ]; then echo 'drover-engine: hook_taken' >&2; exit 1; fi; echo '//hook|copilot|installed';; esac";
            const OLDER: &str = "case \"$1\" in version) echo 'drover-engine 0.9.0 contract 1';; *) echo 'drover-engine: usage' >&2; exit 2;; esac";
            let machine = Machine::new(Some(HOOKING), false);
            let listed = machine.hooks(None);
            assert_eq!(listed.engine, HooksEngine::Ready);
            assert!(!listed.replies);
            assert_eq!(listed.hooks[0].standing, HookStanding::Installed);
            let refused = machine.hooks(Some((HookAction::Install, HookAgent::Grok)));
            assert_eq!(refused.refused, Some("hook_taken"));
            assert_eq!(refused.hooks.len(), 1);
            let removed = machine.hooks(Some((HookAction::Remove, HookAgent::Copilot)));
            assert_eq!(removed.refused, None);
            assert_eq!(
                fs::read_to_string(machine.0.path().join("asked")).unwrap(),
                "status\ninstall grok\nstatus\nremove copilot\nstatus\n"
            );
            let older = Machine::new(Some(OLDER), false).hooks(None);
            assert_eq!(older.engine, HooksEngine::Outdated);
            assert!(older.hooks.is_empty());
            let none = Machine::new(None, false).hooks(None);
            assert_eq!(none.engine, HooksEngine::Absent);
            let command = engine_cli::hooks_command(Some((HookAction::Install, HookAgent::Grok)));
            assert!(command.ends_with(
                r#"if [ -z "$e" ]; then echo __drover_hooks_no_engine; else { "$e" hooks install grok; "$e" hooks status; } 2>&1; fi; :"#
            ));
        }
    }
}
