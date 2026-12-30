use drover_core::config::ConfigStore;
use drover_core::engine_bundle::{bundled_engine_for, BundledEngine, WINDOWS};
use drover_core::keys::{DeviceKeyVault, PassphraseFileStore};
use drover_core::machines::NewMachine;
use drover_core::names::TabKind;
use drover_core::tmux::{Listing, Session, StateKind, StateName, TabState};
use drover_core::{Drover, TerminalEvent, TerminalSink};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PASSPHRASE: &str = "windows passphrase";
const ENGINE_FILE: &str = "drover-engine.exe";
const OLDER_VERSION: &str = "0.10.3";
const LEVEL_ASKED: &str = "\"level-\" + [int](\"$(whoami /groups)\" -match 'S-1-16-8192') + [int](\"$(whoami /groups)\" -match 'S-1-16-12288')\r";
const MEDIUM_AND_NOT_HIGH: &str = "level-10";
const WIDER: (u32, u32) = (132, 40);
const LISTING_TRIES: u32 = 5;
const LISTING_PAUSE: Duration = Duration::from_secs(5);

struct Target {
    host: String,
    port: u16,
    user: String,
    authorized_keys: PathBuf,
    engine_folder: PathBuf,
    older_engine: Option<PathBuf>,
}

fn target() -> Option<Target> {
    let named = |name: &str| std::env::var(format!("DROVER_TEST_WINDOWS_{name}")).ok();
    Some(Target {
        host: named("SSH_HOST")?,
        port: named("SSH_PORT")?.parse().ok()?,
        user: named("SSH_USER")?,
        authorized_keys: named("AUTHORIZED_KEYS")?.into(),
        engine_folder: named("ENGINE_FOLDER")?.into(),
        older_engine: named("OLDER_ENGINE").map(PathBuf::from),
    })
}

fn required() -> bool {
    std::env::var("DROVER_TEST_REQUIRED").is_ok()
}

fn drover_in(dir: &Path) -> Drover {
    Drover::new(
        DeviceKeyVault::new(Box::new(PassphraseFileStore::new(dir.join("device_key")))),
        ConfigStore::new(dir.join("config.json")),
    )
}

fn kept<T: ?Sized + ToOwned>(value: &T) -> &'static T
where
    T::Owned: Into<Box<T>>,
{
    Box::leak(value.to_owned().into())
}

fn sha256_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn digest_on_disk(target: &Target, file: &str) -> String {
    let path = target.engine_folder.join(file);
    match std::fs::read(&path) {
        Ok(bytes) => sha256_of(&bytes),
        Err(err) => panic!("{} cannot be read: {err}", path.display()),
    }
}

fn started() -> Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

fn reached(step: &str) {
    eprintln!("[{:>6.1} s] {step}", started().elapsed().as_secs_f32());
}

async fn first_listing(drover: &Drover, machine: &str) -> Listing {
    for attempt in 1..LISTING_TRIES {
        match drover.sessions_list(machine).await {
            Err(err) if ["machine_busy", "timeout"].contains(&err.code()) => {
                reached(&format!("listing {attempt} ended in {}", err.code()));
                tokio::time::sleep(LISTING_PAUSE).await;
            }
            listed => return listed.unwrap(),
        }
    }
    drover.sessions_list(machine).await.unwrap()
}

type Captured = Arc<Mutex<Vec<u8>>>;

fn collector() -> (TerminalSink, Captured) {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let seen = bytes.clone();
    let sink: TerminalSink = Arc::new(move |_, event| {
        if let TerminalEvent::Data(data) = event {
            seen.lock().unwrap().extend_from_slice(&data);
        }
    });
    (sink, bytes)
}

fn shown(bytes: &Captured) -> String {
    String::from_utf8_lossy(&bytes.lock().unwrap()).into_owned()
}

async fn wait_for(bytes: &Captured, needle: &str) -> bool {
    for _ in 0..300 {
        if shown(bytes).contains(needle) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn type_in(drover: &Drover, terminal: u64, text: &str) {
    drover
        .terminal_write(terminal, text.as_bytes().to_vec())
        .await
        .unwrap();
}

async fn sessions_of(drover: &Drover, machine: &str) -> Vec<Session> {
    let listing = drover.sessions_list(machine).await.unwrap();
    assert!(listing.engine.is_none(), "{:?}", listing.engine);
    listing.sessions
}

async fn tab_state(drover: &Drover, machine: &str, name: StateName) -> TabState {
    let mut last = Vec::new();
    for _ in 0..150 {
        last = sessions_of(drover, machine).await;
        let state = last.first().and_then(|session| session.tabs[0].state);
        if let Some(state) = state.filter(|state| state.name == name) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("the tab never told {name:?}: {last:?}");
}

async fn a_wrong_host_key_is_refused(drover: &Drover, target: &Target) {
    let elsewhere = tempfile::tempdir().unwrap();
    let another = drover_in(elsewhere.path())
        .key_create(Some(PASSPHRASE), false)
        .unwrap()
        .public_key
        .unwrap();
    let machine = drover
        .machine_add(NewMachine {
            label: "another host key".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: another,
            key: String::new(),
        })
        .unwrap();
    reached("the wrong host key is offered");
    let refusal = drover.sessions_list(&machine.id).await.unwrap_err();
    assert_eq!(refusal.code(), "host_key_changed");
    let refusal = drover.engine_install(&machine.id).await.unwrap_err();
    assert_eq!(refusal.code(), "host_key_changed");
    assert!(!target.engine_folder.exists());
    drover.machine_remove(&machine.id).await.unwrap();
}

async fn an_older_engine_is_replaced_and_an_older_offer_changes_nothing(
    drover: &Drover,
    machine: &str,
    target: &Target,
    engine: &BundledEngine,
) {
    let Some(file) = &target.older_engine else {
        assert!(!required(), "no older Windows engine was given");
        eprintln!("skipped: no older engine to replace");
        drover.engine_install(machine).await.unwrap();
        return;
    };
    let binary = kept(std::fs::read(file).unwrap().as_slice());
    let older = BundledEngine {
        system: engine.system,
        version: OLDER_VERSION,
        binary,
        sha256: kept(sha256_of(binary).as_str()),
        console: engine.console,
    };
    assert_ne!(older.sha256, engine.sha256);
    reached("an older engine is being installed");
    drover.engine_install_from(machine, &older).await.unwrap();
    assert_eq!(digest_on_disk(target, ENGINE_FILE), older.sha256);
    reached("the older engine is installed");
    let listed = drover.sessions_list(machine).await.unwrap();
    assert!(listed.outdated && listed.engine.is_none() && listed.sessions.is_empty());

    reached("the older engine is listed as to update");
    drover.engine_install(machine).await.unwrap();
    assert_eq!(digest_on_disk(target, ENGINE_FILE), engine.sha256);
    reached("the older engine is replaced");
    let listed = drover.sessions_list(machine).await.unwrap();
    assert!(!listed.outdated && listed.engine.is_none() && listed.sessions.is_empty());

    reached("the older engine is offered again");
    drover.engine_install_from(machine, &older).await.unwrap();
    assert_eq!(digest_on_disk(target, ENGINE_FILE), engine.sha256);
    eprintln!("an engine {OLDER_VERSION} was replaced, and offering it again changed nothing");
}

fn the_three_files_are_the_carried_ones(target: &Target, engine: &BundledEngine) {
    assert_eq!(digest_on_disk(target, ENGINE_FILE), engine.sha256);
    assert_eq!(engine.console.len(), 2);
    for file in engine.console {
        assert_eq!(
            digest_on_disk(target, file.name),
            file.sha256,
            "{}",
            file.name
        );
    }
    let mut present: Vec<String> = std::fs::read_dir(&target.engine_folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with(".aside."))
        .collect();
    present.sort_by_key(|name| name.to_lowercase());
    assert_eq!(present, ["conpty.dll", ENGINE_FILE, "OpenConsole.exe"]);
}

async fn the_size_follows(drover: &Drover, terminal: u64, bytes: &Captured) {
    let (cols, rows) = WIDER;
    drover.terminal_resize(terminal, cols, rows).await.unwrap();
    let told = format!("wide-{cols}-{rows}");
    for _ in 0..10 {
        type_in(
            drover,
            terminal,
            "\"wide-\" + $Host.UI.RawUI.WindowSize.Width + \"-\" + $Host.UI.RawUI.WindowSize.Height\r",
        )
        .await;
        for _ in 0..20 {
            if shown(bytes).contains(&told) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    panic!("the tab never got {told}: {:?}", shown(bytes));
}

async fn a_tab_tells_its_state(drover: &Drover, machine: &str, terminal: u64, bytes: &Captured) {
    type_in(
        drover,
        terminal,
        "[Console]::Write(\"$([char]27)]7501;state=blocked:kind=question:msg=c2VjcmV0$([char]7)\"); \"told-\" + (40 + 2)\r",
    )
    .await;
    assert!(wait_for(bytes, "told-42").await, "{:?}", shown(bytes));
    let waiting = tab_state(drover, machine, StateName::Waiting).await;
    assert_eq!(waiting.kind, Some(StateKind::Question));
    type_in(
        drover,
        terminal,
        "[Console]::Write(\"$([char]27)]7501;state=done$([char]7)\")\r",
    )
    .await;
    let done = tab_state(drover, machine, StateName::Done).await;
    assert!(done.kind.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_windows_machine_keeps_sessions_over_ssh() {
    let Some(target) = target() else {
        assert!(
            !required(),
            "DROVER_TEST_REQUIRED is set but the DROVER_TEST_WINDOWS_* variables are incomplete"
        );
        eprintln!("skipped: DROVER_TEST_WINDOWS_* not set");
        return;
    };
    let Ok(engine) = bundled_engine_for(WINDOWS) else {
        assert!(
            !required(),
            "DROVER_TEST_REQUIRED is set but this build carries no Windows engine"
        );
        eprintln!("skipped: built without the bundled-windows-engine feature");
        return;
    };
    eprintln!(
        "client: {} {}, server: {}@{}:{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        target.user,
        target.host,
        target.port
    );
    let dir = tempfile::tempdir().unwrap();
    let drover = drover_in(dir.path());
    let public_key = drover
        .key_create(Some(PASSPHRASE), false)
        .unwrap()
        .public_key
        .unwrap();
    std::fs::write(&target.authorized_keys, format!("{public_key}\n")).unwrap();

    let probe = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap();
    assert!(probe.windows && probe.windows_engine);
    assert!(probe.host_key.fingerprint.starts_with("SHA256:"));
    assert!(probe
        .check_command
        .starts_with(r"ssh-keygen -lf C:\ProgramData\ssh\ssh_host_"));
    assert!(!target.engine_folder.exists());
    a_wrong_host_key_is_refused(&drover, &target).await;

    let machine = drover
        .machine_add(NewMachine {
            label: "windows".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: probe.host_key.public_key.clone(),
            key: String::new(),
        })
        .unwrap();
    let machine = machine.id.as_str();

    reached("the machine is added");
    let listed = first_listing(&drover, machine).await;
    let state = listed.engine.as_ref().map(|state| state.code());
    assert_eq!(state, Some("engine_required"));
    assert!(listed.sessions.is_empty() && !listed.outdated);
    reached("the machine is listed without an engine");
    let refused = drover.session_create(machine, 80, 24).await.unwrap_err();
    assert_eq!(refused.code(), "engine_required");
    assert!(!target.engine_folder.exists());

    an_older_engine_is_replaced_and_an_older_offer_changes_nothing(
        &drover, machine, &target, &engine,
    )
    .await;
    the_three_files_are_the_carried_ones(&target, &engine);
    reached("the three files were checked");
    drover.engine_install(machine).await.unwrap();
    the_three_files_are_the_carried_ones(&target, &engine);

    reached("the engine is installed");
    let created = drover.session_create(machine, 80, 24).await.unwrap();
    let tab = created.tabs[0].tmux_name.clone();
    assert!(created.tabs[0].engine);
    let (sink, bytes) = collector();
    let terminal = drover
        .terminal_open(machine, &tab, 80, 24, sink)
        .await
        .unwrap();
    reached("a terminal is open");
    type_in(&drover, terminal, "\"mark-\" + (40 + 2)\r").await;
    assert!(wait_for(&bytes, "mark-42").await, "{:?}", shown(&bytes));
    reached("the marker was read");
    the_size_follows(&drover, terminal, &bytes).await;
    reached("the size followed");
    a_tab_tells_its_state(&drover, machine, terminal, &bytes).await;
    reached("the tab told its states");
    type_in(&drover, terminal, "\"kept-\" + (50 + 5)\r").await;
    assert!(wait_for(&bytes, "kept-55").await, "{:?}", shown(&bytes));

    reached("the session is being left");
    drover.terminal_close(terminal).await.unwrap();
    drover.reset_connections().await;
    drop(drover);

    let back = drover_in(dir.path());
    back.key_unlock(PASSPHRASE).unwrap();
    reached("a new client is listing");
    let found = sessions_of(&back, machine).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].name, created.name);
    assert_eq!(found[0].tabs[0].tmux_name, tab);
    let (sink, again) = collector();
    let terminal = back
        .terminal_open(machine, &tab, WIDER.0, WIDER.1, sink)
        .await
        .unwrap();
    assert!(wait_for(&again, "kept-55").await, "{:?}", shown(&again));
    reached("the session was found again with what it showed");
    type_in(&back, terminal, "\"back-\" + (60 + 6)\r").await;
    assert!(wait_for(&again, "back-66").await, "{:?}", shown(&again));
    back.terminal_close(terminal).await.unwrap();

    reached("the terminal is closed");
    back.tab_kill(machine, &tab).await.unwrap();
    for _ in 0..50 {
        if sessions_of(&back, machine).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(sessions_of(&back, machine).await.is_empty());
    back.reset_connections().await;
    eprintln!(
        "a session was opened, left and found again as {}",
        target.user
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tab_opened_at_the_pc_is_used_over_ssh() {
    let given = target().zip(std::env::var("DROVER_TEST_WINDOWS_PC_TAB").ok());
    let Some((target, tab)) = given else {
        eprintln!("skipped: no tab of the PC was given");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let drover = drover_in(dir.path());
    let public_key = drover
        .key_create(Some(PASSPHRASE), false)
        .unwrap()
        .public_key
        .unwrap();
    let mut keys = std::fs::OpenOptions::new()
        .append(true)
        .open(&target.authorized_keys)
        .unwrap();
    write!(keys, "\n{public_key}\n").unwrap();
    drop(keys);
    let probe = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap();
    let machine = drover
        .machine_add(NewMachine {
            label: "windows".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: probe.host_key.public_key,
            key: String::new(),
        })
        .unwrap();
    let machine = machine.id.as_str();
    let sessions = sessions_of(&drover, machine).await;
    let listed = sessions
        .iter()
        .flat_map(|session| &session.tabs)
        .any(|listed| listed.tmux_name == tab);
    assert!(listed, "{sessions:?}");
    let (sink, bytes) = collector();
    let terminal = drover
        .terminal_open(machine, &tab, 120, 30, sink)
        .await
        .unwrap();
    assert!(wait_for(&bytes, "PS ").await, "{:?}", shown(&bytes));
    reached("the tab of the PC is open");
    type_in(&drover, terminal, LEVEL_ASKED).await;
    assert!(
        wait_for(&bytes, MEDIUM_AND_NOT_HIGH).await,
        "{:?}",
        shown(&bytes)
    );
    drover.terminal_close(terminal).await.unwrap();
    drover.reset_connections().await;
    println!("a tab opened at the PC was used over SSH");
}

const TERMINAL_QUERIES: [(&str, &str); 4] = [
    ("\x1b[c", "\x1b[?1;2c"),
    ("\x1b[0c", "\x1b[?1;2c"),
    ("\x1b[6n", "\x1b[1;1R"),
    ("\x1b[?2026$p", "\x1b[?2026;2$y"),
];
const AGENT_PATIENCE: Duration = Duration::from_secs(150);
const KEY_PATIENCE: Duration = Duration::from_secs(30);
const SETTLING: Duration = Duration::from_secs(5);

struct Agent {
    kind: TabKind,
    name: &'static str,
    first_screen: &'static [&'static str],
    key: &'static str,
    answer: &'static str,
}

const STARTED_AGENTS: [Agent; 2] = [
    Agent {
        kind: TabKind::Claude,
        name: "Claude Code",
        first_screen: &["textstyle", "getstarted", "welcometoclaude"],
        key: "\x1b[B",
        answer: "\u{276f}",
    },
    Agent {
        kind: TabKind::Opencode,
        name: "OpenCode",
        first_screen: &["askanything"],
        key: "zqproof",
        answer: "zqproof",
    },
];

fn drawn(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(read) = chars.next() {
        if read != '\x1b' {
            if read == '\n' || !read.is_control() {
                out.push(read);
            }
            continue;
        }
        match chars.next() {
            Some('[') => {
                if let Some(end) = chars.find(|end| ('\x40'..='\x7e').contains(end)) {
                    match end {
                        'H' | 'f' => out.push('\n'),
                        'C' => out.push(' '),
                        _ => {}
                    }
                }
            }
            Some(']' | 'P' | '_' | '^') => {
                if chars.find(|end| matches!(end, '\x07' | '\x1b')) == Some('\x1b') {
                    chars.next();
                }
            }
            Some('(' | ')') => {
                chars.next();
            }
            _ => {}
        }
    }
    out
}

fn squeezed(text: &str) -> String {
    text.chars()
        .filter(|read| !read.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

struct Screen<'a> {
    drover: &'a Drover,
    terminal: u64,
    bytes: Captured,
    answered: [usize; 4],
}

impl<'a> Screen<'a> {
    async fn open(drover: &'a Drover, machine: &str, tab: &str) -> Screen<'a> {
        let (sink, bytes) = collector();
        let terminal = drover
            .terminal_open(machine, tab, 120, 40, sink)
            .await
            .unwrap();
        Screen {
            drover,
            terminal,
            bytes,
            answered: [0; 4],
        }
    }

    fn mark(&self) -> usize {
        self.bytes.lock().unwrap().len()
    }

    fn since(&self, mark: usize) -> String {
        drawn(&self.bytes.lock().unwrap()[mark..])
    }

    async fn answer_the_queries(&mut self) {
        let seen = shown(&self.bytes);
        for (index, (query, reply)) in TERMINAL_QUERIES.iter().enumerate() {
            let asked = seen.matches(query).count();
            for _ in self.answered[index]..asked {
                type_in(self.drover, self.terminal, reply).await;
            }
            self.answered[index] = asked;
        }
    }

    async fn shows(&mut self, mark: usize, needles: &[&str], limit: Duration) -> bool {
        let begun = Instant::now();
        while begun.elapsed() < limit {
            self.answer_the_queries().await;
            let text = squeezed(&self.since(mark));
            if needles.iter().any(|needle| text.contains(needle)) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        false
    }

    async fn settle(&mut self) {
        let begun = Instant::now();
        while begun.elapsed() < SETTLING {
            self.answer_the_queries().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }

    fn print(&self, label: &str, mark: usize) {
        let text = self.since(mark);
        let mut lines: Vec<&str> = text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty())
            .collect();
        lines.dedup();
        println!("--- screen: {label}");
        for line in &lines[lines.len().saturating_sub(70)..] {
            println!("{line}");
        }
        println!("--- end of screen");
    }

    async fn has_no_administrator_level(&mut self) -> bool {
        let mark = self.mark();
        type_in(self.drover, self.terminal, LEVEL_ASKED).await;
        self.shows(mark, &[MEDIUM_AND_NOT_HIGH], KEY_PATIENCE).await
    }

    async fn leave_the_agent(&mut self) -> bool {
        for _ in 0..6 {
            let mark = self.mark();
            type_in(self.drover, self.terminal, "\x03").await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            type_in(self.drover, self.terminal, "\x03").await;
            if self.shows(mark, &["psc:\\"], Duration::from_secs(5)).await {
                self.settle().await;
                return true;
            }
        }
        false
    }
}

async fn tried(screen: &mut Screen<'_>, agent: &Agent) -> Vec<String> {
    let mut failures = Vec::new();
    let name = agent.name;
    if !screen.shows(0, agent.first_screen, AGENT_PATIENCE).await {
        screen.print(&format!("{name}, no first screen"), 0);
        return vec![format!("{name} drew no first screen")];
    }
    screen.settle().await;
    screen.print(&format!("{name}, first screen"), 0);
    reached(&format!("{name} drew its first screen"));

    let mark = screen.mark();
    type_in(screen.drover, screen.terminal, agent.key).await;
    if screen.shows(mark, &[agent.answer], KEY_PATIENCE).await {
        reached(&format!("{name} answered a typed key"));
    } else {
        failures.push(format!("{name} did not answer a typed key"));
    }
    screen.settle().await;
    screen.print(&format!("{name}, after the key"), mark);

    let mark = screen.mark();
    if !screen.leave_the_agent().await {
        failures.push(format!("{name} was not left"));
    } else if screen.has_no_administrator_level().await {
        reached(&format!("the tab of {name} has no administrator level"));
    } else {
        failures.push(format!("the tab of {name} did not show a medium level"));
    }
    screen.print(&format!("{name}, after leaving it"), mark);
    failures
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_tabs_of_a_lowered_session_draw_their_first_screen() {
    let asked = std::env::var("DROVER_TEST_WINDOWS_AGENTS").ok();
    let Some((target, _)) = target().zip(asked) else {
        eprintln!("skipped: the agents were not asked for");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let drover = drover_in(dir.path());
    let public_key = drover
        .key_create(Some(PASSPHRASE), false)
        .unwrap()
        .public_key
        .unwrap();
    std::fs::write(&target.authorized_keys, format!("{public_key}\n")).unwrap();
    let probe = drover
        .machine_probe(&target.host, target.port)
        .await
        .unwrap();
    let machine = drover
        .machine_add(NewMachine {
            label: "windows".to_string(),
            host: target.host.clone(),
            port: target.port,
            user: target.user.clone(),
            host_key: probe.host_key.public_key,
            key: String::new(),
        })
        .unwrap();
    let machine = machine.id.as_str();
    first_listing(&drover, machine).await;
    drover.engine_install(machine).await.unwrap();
    let session = drover.session_create(machine, 120, 40).await.unwrap();

    let mut shell = Screen::open(&drover, machine, &session.tabs[0].tmux_name).await;
    assert!(shell.shows(0, &["psc:\\"], AGENT_PATIENCE).await);
    let mark = shell.mark();
    type_in(
        &drover,
        shell.terminal,
        "\"shell-\" + $PSVersionTable.PSVersion.Major + \"-\" + (Get-ExecutionPolicy)\r",
    )
    .await;
    shell.settle().await;
    shell.print("the shell of a tab", mark);
    assert!(shell.has_no_administrator_level().await);
    reached("the shell tab has no administrator level");
    drover.terminal_close(shell.terminal).await.unwrap();

    let mut failures = Vec::new();
    for agent in &STARTED_AGENTS {
        let tab = drover
            .tab_create(machine, &session.name, agent.kind, None, 120, 40)
            .await
            .unwrap();
        let mut screen = Screen::open(&drover, machine, &tab.tmux_name).await;
        failures.extend(tried(&mut screen, agent).await);
        drover.terminal_close(screen.terminal).await.unwrap();
        drover.tab_kill(machine, &tab.tmux_name).await.unwrap();
    }
    drover.reset_connections().await;
    assert!(failures.is_empty(), "{failures:?}");
    println!("both agents drew their screen in a lowered session");
}
