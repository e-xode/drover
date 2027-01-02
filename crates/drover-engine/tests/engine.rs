#![cfg(target_os = "linux")]

use drover_core::tmux::{parse_list, Session, StateKind, StateName, TabState};
use drover_engine::failure::Failure;
use drover_engine::kept::{self, Entry, Kept};
use drover_engine::protocol::{
    read_frame, read_line, resize_payload, write_frame, write_reply, Frame, Request, Size,
    INPUT_FRAME, RESIZE_FRAME,
};
use drover_engine::pty::{open_pair, set_size};
use drover_engine::runtime::{own_uid, Runtime, BASE_VARIABLE, GENERATION};
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File, Permissions};
use std::io::{BufReader, ErrorKind, Read, Write};
use std::os::unix::fs::{symlink, FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::Weak;
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(40);
const SNAPSHOT_BEGINS: &str = "\x1bc\x1b[3J\x1b[?2026h";
const SNAPSHOT_ENDS: &str = "\x1b[?2026l";
const USUAL: Size = Size { cols: 80, rows: 24 };
const RATE: usize = 4 << 20;

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

fn processor_seconds(process: u32) -> f64 {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).unwrap();
    let fields: Vec<&str> = stat
        .rsplit(')')
        .next()
        .unwrap()
        .split_whitespace()
        .collect();
    (fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()) as f64 / 100.0
}

fn resident_megabytes(process: u32) -> f64 {
    let status = fs::read_to_string(format!("/proc/{process}/status")).unwrap();
    let line = status
        .lines()
        .find(|line| line.starts_with("VmRSS:"))
        .unwrap();
    line.split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<f64>()
        .unwrap()
        / 1024.0
}

struct Engine {
    base: TempDir,
    home: TempDir,
    _copy: Arc<TempDir>,
}

fn disposable_account() -> bool {
    env::var_os("CI").is_some()
        || ["/.dockerenv", "/run/.containerenv"]
            .iter()
            .any(|mark| Path::new(mark).exists())
}

fn copy_of_the_engine() -> Arc<TempDir> {
    static COPY: Mutex<Weak<TempDir>> = Mutex::new(Weak::new());
    let mut shared = COPY.lock().unwrap_or_else(PoisonError::into_inner);
    shared.upgrade().unwrap_or_else(|| {
        let folder = Arc::new(tempfile::tempdir().unwrap());
        let copied = Command::new("cp")
            .arg(env!("CARGO_BIN_EXE_drover-engine"))
            .arg(folder.path())
            .status()
            .unwrap();
        assert!(copied.success());
        *shared = Arc::downgrade(&folder);
        folder
    })
}

impl Engine {
    fn new() -> Self {
        let engine = Self {
            base: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            _copy: copy_of_the_engine(),
        };
        let copy = engine._copy.path().join("drover-engine");
        fs::hard_link(copy, engine.program()).unwrap();
        engine
    }

    fn program(&self) -> PathBuf {
        self.home.path().join("drover-engine")
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(self.program());
        command
            .args(arguments)
            .env(BASE_VARIABLE, self.base.path())
            .env("HOME", self.home.path())
            .env("SSH_AUTH_SOCK", "/run/agent.example.test")
            .env("SSH_CONNECTION", "192.0.2.1 50000 192.0.2.2 22")
            .env_remove("CLAUDE_CODE_ENTRYPOINT");
        command
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arguments:?}: {errors}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn refused(&self, arguments: &[&str]) -> (i32, String) {
        let output = self.run(arguments);
        let errors = String::from_utf8(output.stderr).unwrap();
        (output.status.code().unwrap(), errors.trim().to_string())
    }

    fn sessions(&self) -> Vec<Session> {
        parse_list(&self.ok(&["list"])).unwrap().sessions
    }

    fn folder(&self) -> PathBuf {
        self.base.path().join(format!("drover-{}", own_uid()))
    }

    fn directory(&self) -> PathBuf {
        self.folder().join(GENERATION)
    }

    fn state(&self, tab: &str) -> Option<TabState> {
        let sessions = self.sessions();
        let mut tabs = sessions.iter().flat_map(|session| &session.tabs);
        tabs.find(|listed| listed.tmux_name == tab).unwrap().state
    }

    fn wait_for_state(&self, tab: &str, name: Option<StateName>) -> Option<TabState> {
        wait_for("the state of the tab", || {
            Some(self.state(tab)).filter(|state| state.map(|state| state.name) == name)
        })
    }

    fn socket(&self) -> PathBuf {
        self.directory().join("engine.sock")
    }

    fn daemons(&self) -> Vec<u32> {
        let variable = format!("{BASE_VARIABLE}={}\0", self.base.path().display());
        let serving = |process: &u32| {
            let line = fs::read(format!("/proc/{process}/cmdline")).unwrap_or_default();
            let environment = fs::read(format!("/proc/{process}/environ")).unwrap_or_default();
            line.ends_with(format!("\0serve\0{GENERATION}\0").as_bytes())
                && String::from_utf8_lossy(&environment).contains(&variable)
        };
        let entries = fs::read_dir("/proc").unwrap();
        let processes = entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
        processes.filter(serving).collect()
    }

    fn daemon(&self) -> u32 {
        let daemons = self.daemons();
        assert_eq!(daemons.len(), 1, "{daemons:?}");
        daemons[0]
    }

    fn attached(&self, tab: &str) -> bool {
        let sessions = self.sessions();
        let mut tabs = sessions.iter().flat_map(|session| &session.tabs);
        tabs.find(|listed| listed.tmux_name == tab)
            .unwrap()
            .attached
    }

    fn wait_until_gone(&self) {
        wait_for("the daemon to leave", || {
            (self.daemons().is_empty() && !self.socket().exists()).then_some(())
        });
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let stopped = self.run(&["stop"]);
        if !stopped.status.success() {
            eprintln!("stop: {}", String::from_utf8_lossy(&stopped.stderr));
        }
    }
}

struct Client {
    master: File,
    process: Child,
    output: Receiver<Vec<u8>>,
    seen: Vec<u8>,
    checked: usize,
    paused: Arc<AtomicBool>,
}

impl Client {
    fn attach(engine: &Engine, tab: &str, size: Size) -> Self {
        let (master, slave, _) = open_pair().unwrap();
        set_size(&master, size).unwrap();
        let process = engine
            .command(&["attach", tab])
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave))
            .spawn()
            .unwrap();
        let master = File::from(master);
        let mut reader = master.try_clone().unwrap();
        let (sender, output) = channel();
        let paused = Arc::new(AtomicBool::new(false));
        let waiting = paused.clone();
        thread::spawn(move || {
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                if waiting.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                match reader.read(&mut buffer) {
                    Ok(read) if read > 0 && sender.send(buffer[..read].to_vec()).is_ok() => {}
                    _ => break,
                }
            }
        });
        let mut client = Self {
            master,
            process,
            output,
            seen: Vec::new(),
            checked: 0,
            paused,
        };
        client.wait(SNAPSHOT_ENDS);
        client
    }

    fn send(&mut self, text: &str) {
        self.master.write_all(text.as_bytes()).unwrap();
    }

    fn receive(&mut self, patience: Duration) -> bool {
        match self.output.recv_timeout(patience) {
            Ok(bytes) => {
                self.seen.extend_from_slice(&bytes);
                true
            }
            Err(_) => false,
        }
    }

    fn wait(&mut self, marker: &str) -> String {
        let deadline = Instant::now() + PATIENCE;
        let start = self.checked;
        let mut from = start;
        loop {
            let unread = &self.seen[from..];
            if let Some(found) = unread
                .windows(marker.len())
                .position(|window| window == marker.as_bytes())
            {
                self.checked = from + found + marker.len();
                return String::from_utf8_lossy(&self.seen[start..self.checked]).into_owned();
            }
            from = self.seen.len().saturating_sub(marker.len()).max(start);
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                self.receive(left),
                "timed out waiting for {marker:?} after {:?}",
                self.tail()
            );
        }
    }

    fn tail(&self) -> String {
        let start = self.seen.len().saturating_sub(400).max(self.checked);
        String::from_utf8_lossy(&self.seen[start..]).into_owned()
    }

    fn settle(&mut self) {
        while self.receive(Duration::from_millis(300)) {}
    }

    fn viewer(&self, size: Size) -> vt100::Parser {
        let mut viewer = vt100::Parser::new(
            size.rows.try_into().unwrap(),
            size.cols.try_into().unwrap(),
            50_000,
        );
        viewer.process(&self.seen);
        viewer
    }

    fn snapshots(&self) -> usize {
        let text = String::from_utf8_lossy(&self.seen);
        text.matches(SNAPSHOT_BEGINS).count()
    }

    fn detach(mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }

    fn ended(&mut self) -> bool {
        wait_for("the client to end", || self.process.try_wait().unwrap()).success()
    }
}

struct Framed {
    process: Child,
    keys: ChildStdin,
    screen: Receiver<Vec<u8>>,
}

impl Framed {
    fn attach(engine: &Engine, tab: &str, size: Size) -> Self {
        let (cols, rows) = (size.cols.to_string(), size.rows.to_string());
        let mut process = engine
            .command(&["attach", tab, "--frames", "--cols", &cols, "--rows", &rows])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let keys = process.stdin.take().unwrap();
        let screen = watched(process.stdout.take().unwrap());
        read_until(&screen, &mut Vec::new(), SNAPSHOT_ENDS);
        Self {
            process,
            keys,
            screen,
        }
    }

    fn send(&mut self, text: &str) {
        write_frame(&mut self.keys, INPUT_FRAME, text.as_bytes()).unwrap();
    }

    fn resize(&mut self, size: Size) {
        write_frame(&mut self.keys, RESIZE_FRAME, &resize_payload(size)).unwrap();
    }

    fn settle(&self) {
        while self.screen.recv_timeout(Duration::from_millis(500)).is_ok() {}
    }

    fn leave(mut self) {
        drop(self.keys);
        assert!(self.process.wait().unwrap().success());
    }
}

fn terminal_of(engine: &Engine, tab: &str) -> String {
    let listed = engine.ok(&["list"]);
    let start = format!("//|{tab}|");
    let row = listed
        .lines()
        .find(|line| line.starts_with(&start))
        .unwrap();
    row.split('|').nth(5).unwrap().to_string()
}

fn wait_for_the_size(terminal: &str, size: Size) {
    let wanted = format!("{} {}", size.rows, size.cols);
    wait_for(&format!("the size {wanted}"), || {
        let told = Command::new("stty")
            .args(["-F", terminal, "size"])
            .output()
            .unwrap();
        (String::from_utf8_lossy(&told.stdout).trim() == wanted).then_some(())
    });
}

const WIDE: Size = Size {
    cols: 160,
    rows: 50,
};
const NARROW: Size = Size { cols: 45, rows: 30 };
const TURNED: Size = Size { cols: 90, rows: 20 };
const REPLY_OF_A_TERMINAL: &str = "\x1b[0n";

#[test]
fn a_tab_takes_the_size_of_the_client_last_used_and_gives_it_back_when_that_one_leaves() {
    let engine = Engine::new();
    let tab = "drv_api_bash_1";
    engine.ok(&["new", tab]);
    let terminal = terminal_of(&engine, tab);

    let mut wide = Framed::attach(&engine, tab, WIDE);
    wait_for_the_size(&terminal, WIDE);
    let mut narrow = Client::attach(&engine, tab, NARROW);
    wait_for_the_size(&terminal, NARROW);

    wide.send(REPLY_OF_A_TERMINAL);
    wide.settle();
    wait_for_the_size(&terminal, NARROW);

    wide.send("\r");
    wait_for_the_size(&terminal, WIDE);
    narrow.send(REPLY_OF_A_TERMINAL);
    narrow.settle();
    wait_for_the_size(&terminal, WIDE);
    narrow.send("\r");
    wait_for_the_size(&terminal, NARROW);

    narrow.detach();
    wait_for_the_size(&terminal, WIDE);

    let mut turned = Framed::attach(&engine, tab, NARROW);
    wait_for_the_size(&terminal, NARROW);
    wide.resize(WIDE);
    wait_for_the_size(&terminal, WIDE);
    turned.resize(TURNED);
    wait_for_the_size(&terminal, TURNED);

    wide.leave();
    wait_for_the_size(&terminal, TURNED);
    turned.leave();
    wait_for("both clients to be forgotten", || {
        (!engine.attached(tab)).then_some(())
    });
    wait_for_the_size(&terminal, TURNED);
    engine.ok(&["kill", tab]);
    engine.wait_until_gone();
}

fn answer_as_a_daemon_that_keeps_the_last_size(engine: &Engine) -> Receiver<Frame> {
    let listener = listen_as_a_daemon(engine);
    let (sender, received) = channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let Ok(line) = read_line(&mut reader) else {
                continue;
            };
            if !matches!(Request::parse(&line), Ok(Request::Attach { .. })) {
                continue;
            }
            write_reply(&mut stream, &Ok(SNAPSHOT_ENDS.to_string())).unwrap();
            while let Ok(Some(frame)) = read_frame(&mut reader) {
                if sender.send(frame).is_err() {
                    return;
                }
            }
        }
    });
    received
}

#[test]
fn a_key_typed_to_an_older_daemon_says_the_size_of_its_terminal_first() {
    let engine = Engine::new();
    let frames = answer_as_a_daemon_that_keeps_the_last_size(&engine);
    let mut client = Client::attach(&engine, "drv_api_bash_1", WIDE);
    let next = || frames.recv_timeout(PATIENCE).unwrap();
    client.send("x");
    assert!(matches!(next(), Frame::Resize(size) if size == WIDE));
    assert!(matches!(next(), Frame::Input(keys) if keys == b"x"));
    client.send(REPLY_OF_A_TERMINAL);
    assert!(matches!(next(), Frame::Input(keys) if keys == REPLY_OF_A_TERMINAL.as_bytes()));
    client.send("y");
    assert!(matches!(next(), Frame::Resize(size) if size == WIDE));
    assert!(matches!(next(), Frame::Input(keys) if keys == b"y"));
    client.detach();
}

fn processes() -> Vec<u32> {
    let entries = fs::read_dir("/proc").unwrap();
    entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect()
}

fn running(command: &str) -> Vec<u32> {
    let line = format!("{}\0", command.replace(' ', "\0"));
    let matches = |process: &u32| {
        fs::read(format!("/proc/{process}/cmdline")).is_ok_and(|found| found == line.as_bytes())
    };
    processes().into_iter().filter(matches).collect()
}

fn state_and_parent(process: u32) -> Option<(String, u32)> {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).ok()?;
    let mut fields = stat.rsplit(')').next()?.split_whitespace();
    Some((fields.next()?.to_string(), fields.next()?.parse().ok()?))
}

fn dead_children(parent: u32) -> Vec<u32> {
    let dead = |process: &u32| state_and_parent(*process) == Some(("Z".to_string(), parent));
    processes().into_iter().filter(dead).collect()
}

fn open_terminals(process: u32) -> usize {
    let links = fs::read_dir(format!("/proc/{process}/fd")).unwrap();
    links
        .filter_map(|link| fs::read_link(link.ok()?.path()).ok())
        .filter(|target| target == Path::new("/dev/ptmx") || target == Path::new("/dev/pts/ptmx"))
        .count()
}

fn threads(process: u32) -> usize {
    fs::read_dir(format!("/proc/{process}/task"))
        .unwrap()
        .count()
}

fn end(processes: &[u32]) {
    for process in processes {
        let ended = Command::new("kill")
            .args(["-9", &process.to_string()])
            .status();
        if !ended.is_ok_and(|status| status.success()) {
            eprintln!("process {process} had already ended");
        }
    }
}

fn numbers(viewer: &vt100::Parser) -> Vec<u32> {
    let mut capture = String::new();
    let range = vt100::capture::BasicFormattedCaptureRange::Full(&mut Default::default());
    viewer
        .screen()
        .write_contents_formatted_basic(&mut capture, range)
        .unwrap();
    let plain: String = vt100::capture::basic_formatted_to_plain(&capture).collect();
    plain
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn consecutive(numbers: &[u32]) -> bool {
    numbers.windows(2).all(|pair| pair[1] == pair[0] + 1)
}

#[test]
fn a_tab_lives_through_detaching_resizing_renaming_and_ending() {
    let engine = Engine::new();
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("it's here; $(id)");
    fs::create_dir(&folder).unwrap();
    let folder = folder.to_str().unwrap();
    assert!(engine.ok(&["version"]).ends_with(" contract 1\n"));
    engine.ok(&[
        "new",
        "drv_api_bash_1",
        "--directory",
        folder,
        "--cols",
        "80",
        "--rows",
        "24",
    ]);
    let listed = engine.sessions();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "api");
    assert_eq!(listed[0].tabs[0].tmux_name, "drv_api_bash_1");
    assert_eq!(listed[0].tabs[0].directory, folder);
    assert!(!listed[0].tabs[0].attached);

    let mut first = Client::attach(&engine, "drv_api_bash_1", USUAL);
    first.send("echo marker-$((6*7))\r");
    first.wait("marker-42");
    assert!(engine.sessions()[0].tabs[0].attached);
    first.detach();
    wait_for("the detached client to be forgotten", || {
        (!engine.sessions()[0].tabs[0].attached).then_some(())
    });

    let wide = Size {
        cols: 100,
        rows: 30,
    };
    let mut second = Client::attach(&engine, "drv_api_bash_1", wide);
    assert!(String::from_utf8_lossy(&second.seen).contains("marker-42"));
    assert_eq!(second.snapshots(), 1);
    second.send("stty size\r");
    second.wait("30 100");
    set_size(
        &second.master,
        Size {
            cols: 120,
            rows: 40,
        },
    )
    .unwrap();
    wait_for("the new size to reach the shell", || {
        second.send("stty size\r");
        second.settle();
        String::from_utf8_lossy(&second.seen)
            .contains("40 120")
            .then_some(())
    });

    engine.ok(&["title", "drv_api_bash_1", "  l'été; rm ~  "]);
    engine.ok(&["order", "2", "drv_api_bash_1", "drv_absent_bash_1"]);
    let listed = engine.sessions();
    assert_eq!(listed[0].tabs[0].title, "l'été; rm ~");
    assert_eq!(listed[0].order, Some(2));
    engine.ok(&["title", "drv_api_bash_1"]);
    assert_eq!(engine.sessions()[0].tabs[0].title, "");

    engine.ok(&["new", "drv_other_bash_1"]);
    assert_eq!(
        engine.refused(&["rename", "drv_api_bash_1", "drv_other_bash_1"]),
        (4, "drover-engine: name_taken".into())
    );
    engine.ok(&[
        "rename",
        "drv_api_bash_1",
        "drv_web_bash_1",
        "drv_absent_bash_1",
        "drv_web_bash_2",
    ]);
    assert_eq!(engine.refused(&["has", "drv_api_bash_1"]).0, 3);
    engine.ok(&["has", "drv_web_bash_1"]);
    assert_eq!(engine.refused(&["has", "drv_web_bash_2"]).0, 3);
    assert_eq!(
        engine.refused(&["new", "drv_web_bash_1"]),
        (4, "drover-engine: name_taken".into())
    );
    assert_eq!(
        engine
            .refused(&[
                "new",
                "drv_web_bash_3",
                "--directory",
                "/nonexistent/folder"
            ])
            .0,
        5
    );
    assert_eq!(engine.refused(&["kill", "drv_absent_bash_1"]).0, 3);
    assert_eq!(
        engine.refused(&["attach", "drv_web_bash_1"]),
        (1, "drover-engine: not_a_terminal".into())
    );
    second.send("echo still-$((1+1))\r");
    second.wait("still-2");

    engine.ok(&["kill", "drv_other_bash_1"]);
    second.send("exit\r");
    assert!(second.ended());
    engine.wait_until_gone();
    assert!(engine.sessions().is_empty());
    assert_eq!(engine.refused(&["has", "drv_web_bash_1"]).0, 3);
}

#[test]
fn an_agent_tab_types_the_name_of_its_agent() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::new();
    engine.ok(&["new", "drv_api_claude_1"]);
    let mut client = Client::attach(&engine, "drv_api_claude_1", USUAL);
    client.settle();
    assert!(String::from_utf8_lossy(&client.seen).contains("claude"));
    engine.ok(&["kill", "drv_api_claude_1"]);
    assert!(client.ended());
    engine.wait_until_gone();
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn the_engine_is_reachable_by_its_user_only() {
    let engine = Engine::new();
    assert!(engine.ok(&["list"]).starts_with("__drover_now|"));
    assert_eq!(engine.refused(&["has", "drv_api_bash_1"]).0, 3);
    engine.ok(&["stop"]);
    assert!(!engine.folder().exists());

    engine.ok(&["new", "drv_api_bash_1"]);
    assert_eq!(mode(&engine.folder()), 0o700);
    assert_eq!(mode(&engine.directory()), 0o700);
    assert_eq!(mode(&engine.socket()), 0o600);
    assert!(fs::symlink_metadata(engine.socket())
        .unwrap()
        .file_type()
        .is_socket());
    let entries: Vec<String> = fs::read_dir(engine.directory())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(entries, ["engine.sock"]);
    let folders: BTreeSet<String> = fs::read_dir(engine.folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        folders,
        BTreeSet::from([GENERATION.into(), "sessions".into()])
    );

    let unsafe_runtime = (1, "drover-engine: unsafe_runtime".to_string());
    for folder in [engine.folder(), engine.directory()] {
        for open in [0o755, 0o750, 0o701] {
            fs::set_permissions(&folder, Permissions::from_mode(open)).unwrap();
            assert_eq!(engine.refused(&["list"]), unsafe_runtime);
            assert_eq!(engine.refused(&["new", "drv_api_bash_2"]), unsafe_runtime);
        }
        fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
    }
    fs::set_permissions(engine.socket(), Permissions::from_mode(0o666)).unwrap();
    assert_eq!(engine.refused(&["list"]), unsafe_runtime);
    fs::set_permissions(engine.socket(), Permissions::from_mode(0o600)).unwrap();
    assert_eq!(engine.sessions().len(), 1);

    let linked = Engine::new();
    let elsewhere = tempfile::tempdir().unwrap();
    fs::set_permissions(elsewhere.path(), Permissions::from_mode(0o700)).unwrap();
    symlink(elsewhere.path(), linked.folder()).unwrap();
    assert_eq!(linked.refused(&["new", "drv_api_bash_1"]), unsafe_runtime);
    assert_eq!(linked.refused(&["list"]), unsafe_runtime);
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert!(linked.daemons().is_empty());

    let linked_inside = Engine::new();
    fs::create_dir(linked_inside.folder()).unwrap();
    fs::set_permissions(linked_inside.folder(), Permissions::from_mode(0o700)).unwrap();
    symlink(elsewhere.path(), linked_inside.directory()).unwrap();
    assert_eq!(
        linked_inside.refused(&["new", "drv_api_bash_1"]),
        unsafe_runtime
    );
    assert_eq!(linked_inside.refused(&["list"]), unsafe_runtime);
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert!(linked_inside.daemons().is_empty());

    let planted = Engine::new();
    for folder in [planted.folder(), planted.directory()] {
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(planted.socket(), b"").unwrap();
    fs::set_permissions(planted.socket(), Permissions::from_mode(0o600)).unwrap();
    assert_eq!(planted.refused(&["list"]), unsafe_runtime);

    let relative = Command::new(env!("CARGO_BIN_EXE_drover-engine"))
        .args(["list"])
        .env(BASE_VARIABLE, "relative/place")
        .output()
        .unwrap();
    assert_eq!(relative.status.code(), Some(1));
}

#[test]
fn simultaneous_commands_start_one_daemon_that_leaves_when_empty() {
    let engine = Engine::new();
    let names: Vec<String> = (1..=8)
        .map(|index| format!("drv_many_bash_{index}"))
        .collect();
    thread::scope(|scope| {
        for name in &names {
            let engine = &engine;
            scope.spawn(move || engine.ok(&["new", name]));
        }
    });
    assert_eq!(engine.sessions()[0].tabs.len(), 8);
    assert_eq!(engine.daemons().len(), 1);
    let mut client = Client::attach(&engine, &names[0], USUAL);
    for name in &names {
        engine.ok(&["kill", name]);
    }
    assert!(client.ended());
    engine.wait_until_gone();

    engine.ok(&["new", "drv_again_bash_1"]);
    assert_eq!(engine.daemons().len(), 1);
    engine.ok(&["stop"]);
    engine.wait_until_gone();
    engine.ok(&["stop"]);
}

#[test]
fn a_tab_ends_with_its_shell_even_when_a_child_keeps_the_terminal() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_stays_bash_1"]);
    engine.ok(&["new", "drv_leaves_bash_1"]);
    let daemon = engine.daemon();
    let mut client = Client::attach(&engine, "drv_leaves_bash_1", USUAL);
    client.send("sleep 31338 &\r");
    let orphans = wait_for("the background child", || {
        Some(running("sleep 31338")).filter(|found| !found.is_empty())
    });
    client.send("exit\r");
    assert!(client.ended());
    wait_for("the tab to be forgotten", || {
        (engine.refused(&["has", "drv_leaves_bash_1"]).0 == 3).then_some(())
    });
    wait_for("the daemon to let go of the terminal", || {
        (open_terminals(daemon) == 1).then_some(())
    });
    end(&orphans);
    assert!(dead_children(daemon).is_empty());
    assert_eq!(engine.sessions()[0].tabs.len(), 1);
    assert_eq!(engine.daemon(), daemon);
}

#[test]
fn nothing_of_a_killed_tab_survives_a_shell_that_ignores_the_hangup() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_stays_bash_1"]);
    engine.ok(&["new", "drv_deaf_bash_1"]);
    let daemon = engine.daemon();
    let mut client = Client::attach(&engine, "drv_deaf_bash_1", USUAL);
    client.send("trap '' HUP; exec sleep 31339\r");
    wait_for("the shell to be replaced", || {
        Some(running("sleep 31339")).filter(|found| !found.is_empty())
    });
    engine.ok(&["kill", "drv_deaf_bash_1"]);
    assert!(client.ended());
    assert_eq!(engine.refused(&["has", "drv_deaf_bash_1"]).0, 3);
    wait_for("the deaf shell to be ended", || {
        running("sleep 31339").is_empty().then_some(())
    });
    wait_for("the daemon to let go of the terminal", || {
        (open_terminals(daemon) == 1 && dead_children(daemon).is_empty()).then_some(())
    });
    assert_eq!(engine.daemon(), daemon);
}

fn signal(process: u32, name: &str) {
    let sent = Command::new("kill")
        .args([name, &process.to_string()])
        .status();
    assert!(sent.unwrap().success());
}

#[test]
fn a_socket_removed_from_its_folder_is_put_back_by_the_same_daemon() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_kept_bash_1"]);
    let daemon = engine.daemon();
    let mut client = Client::attach(&engine, "drv_kept_bash_1", USUAL);
    let busy = threads(daemon);

    for _ in 0..3 {
        fs::remove_file(engine.socket()).unwrap();
        assert_eq!(engine.sessions()[0].tabs.len(), 1);
        assert_eq!(mode(&engine.socket()), 0o600);
    }
    let aside = engine.base.path().join("moved aside");
    for moved in [engine.directory(), engine.folder()] {
        fs::rename(moved, &aside).unwrap();
        assert_eq!(engine.sessions()[0].tabs.len(), 1);
        fs::remove_dir_all(&aside).unwrap();
    }
    if let Err(error) = fs::remove_dir_all(engine.directory()) {
        eprintln!("the folder was refilled before it could be removed: {error}");
    }
    thread::scope(|scope| {
        for index in 2..=5 {
            let engine = &engine;
            scope.spawn(move || engine.ok(&["new", &format!("drv_kept_bash_{index}")]));
        }
    });
    assert_eq!(engine.sessions()[0].tabs.len(), 5);
    assert_eq!(mode(&engine.folder()), 0o700);
    assert_eq!(mode(&engine.directory()), 0o700);
    assert_eq!(mode(&engine.socket()), 0o600);
    assert_eq!(engine.daemon(), daemon);
    wait_for("the listeners that were replaced to end", || {
        (threads(daemon) <= busy + 8).then_some(())
    });
    let entries: Vec<_> = fs::read_dir(engine.directory()).unwrap().collect();
    assert_eq!(entries.len(), 1);

    client.send("echo alive-$((40+2))\r");
    client.wait("alive-42");
    engine.ok(&["stop"]);
    assert!(client.ended());
    engine.wait_until_gone();
}

#[test]
fn no_second_daemon_starts_while_one_has_lost_its_folder() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_elder_bash_1"]);
    let elder = engine.daemon();
    signal(elder, "-STOP");
    fs::remove_dir_all(engine.directory()).unwrap();
    let unreachable = (1, "drover-engine: unreachable".to_string());
    assert_eq!(engine.refused(&["list"]), unreachable);
    assert_eq!(engine.refused(&["new", "drv_newcomer_bash_1"]), unreachable);
    assert_eq!(engine.refused(&["serve"]), unreachable);
    assert_eq!(engine.daemon(), elder);
    signal(elder, "-CONT");
    assert_eq!(engine.ok(&["serve"]), "ready\n");
    assert_eq!(engine.daemon(), elder);
    engine.ok(&["new", "drv_newcomer_bash_1"]);
    assert_eq!(engine.sessions().len(), 2);
    assert_eq!(engine.daemon(), elder);
    assert_eq!(mode(&engine.socket()), 0o600);
}

#[test]
fn a_daemon_that_cannot_be_reached_is_not_taken_for_no_tab() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_hidden_bash_1"]);
    let daemon = engine.daemon();
    signal(daemon, "-STOP");
    fs::remove_file(engine.socket()).unwrap();
    let unreachable = (1, "drover-engine: unreachable".to_string());
    assert_eq!(engine.refused(&["list"]), unreachable);
    assert_eq!(engine.refused(&["has", "drv_hidden_bash_1"]), unreachable);
    assert_eq!(engine.refused(&["new", "drv_hidden_bash_2"]), unreachable);
    signal(daemon, "-CONT");
    wait_for("the socket to be put back", || {
        engine.socket().exists().then_some(())
    });
    assert_eq!(engine.sessions()[0].tabs.len(), 1);
    assert_eq!(engine.daemon(), daemon);
}

#[test]
fn a_foreground_program_that_ignores_the_hangup_ends_with_its_tab() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_stays_bash_1"]);
    engine.ok(&["new", "drv_stubborn_bash_1"]);
    let mut client = Client::attach(&engine, "drv_stubborn_bash_1", USUAL);
    client.send("sh -c \"trap '' HUP; sleep 31340\"\r");
    wait_for("the stubborn program", || {
        Some(running("sleep 31340")).filter(|found| !found.is_empty())
    });
    engine.ok(&["kill", "drv_stubborn_bash_1"]);
    assert!(client.ended());
    wait_for("the stubborn program to be ended", || {
        running("sleep 31340").is_empty().then_some(())
    });
}

#[test]
fn a_tab_does_not_inherit_the_connection_that_started_the_daemon() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_fresh_bash_1"]);
    let mut client = Client::attach(&engine, "drv_fresh_bash_1", USUAL);
    client.send("echo \"agent=[$SSH_AUTH_SOCK] term=[$TERM]\"\r");
    client.wait("agent=[] term=[xterm-256color]");
}

#[test]
fn a_tab_keeps_the_agent_of_a_daemon_started_outside_a_connection() {
    let engine = Engine::new();
    let started = engine
        .command(&["new", "drv_desk_bash_1"])
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_CLIENT")
        .env_remove("SSH_TTY")
        .output()
        .unwrap();
    assert!(started.status.success());
    let mut client = Client::attach(&engine, "drv_desk_bash_1", USUAL);
    client.send("echo \"agent=[$SSH_AUTH_SOCK] from=[$SSH_CONNECTION]\"\r");
    client.wait("agent=[/run/agent.example.test] from=[]");
}

#[test]
fn a_client_that_leaves_before_its_answer_is_not_counted() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_brief_bash_1"]);
    for _ in 0..20 {
        let mut stream = UnixStream::connect(engine.socket()).unwrap();
        let request = Request::Attach {
            name: "drv_brief_bash_1".into(),
            size: USUAL,
            history: 0,
        };
        stream.write_all(request.encode().as_bytes()).unwrap();
    }
    wait_for("the clients that left to be forgotten", || {
        (!engine.attached("drv_brief_bash_1")).then_some(())
    });
}

#[test]
fn listing_does_not_wait_for_a_tab_that_floods_costly_sequences() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_costly_bash_1"]);
    engine.ok(&["new", "drv_quiet_bash_1"]);
    let mut client = Client::attach(&engine, "drv_costly_bash_1", USUAL);
    client.send("yes $'x\\e[65535b' | head -n 400; echo costly-$((40+2))\r");
    let mut listed = 0;
    while !String::from_utf8_lossy(&client.seen).contains("costly-42") && listed < 400 {
        assert_eq!(engine.sessions().len(), 2);
        listed += 1;
        client.receive(Duration::from_millis(20));
    }
    eprintln!("measure lists answered during a flood of costly sequences: {listed}");
    assert!(listed >= 20, "{listed}");
    client.wait("costly-42");
    let mut fresh = Client::attach(&engine, "drv_costly_bash_1", USUAL);
    fresh.settle();
    client.settle();
    assert_eq!(
        client.viewer(USUAL).screen().contents(),
        fresh.viewer(USUAL).screen().contents()
    );
}

#[test]
fn a_flood_is_capped_and_ends_with_exact_screen_and_history() {
    let engine = Engine::new();
    let size = Size {
        cols: 120,
        rows: 40,
    };
    let last = 600_000;
    engine.ok(&["new", "drv_flood_bash_1", "--cols", "120", "--rows", "40"]);
    let mut fast = Client::attach(&engine, "drv_flood_bash_1", size);
    fast.settle();
    let daemon = engine.daemons()[0];
    let before = fast.seen.len();
    let started = (Instant::now(), processor_seconds(daemon));
    fast.send(&format!("seq 1 {last}; echo flood-$((40+2))\r"));
    fast.wait("flood-42");
    let elapsed = started.0.elapsed().as_secs_f64();
    let busy = processor_seconds(daemon) - started.1;
    let received = fast.seen.len() - before;
    fast.settle();
    thread::sleep(Duration::from_secs(1));
    let calm = processor_seconds(daemon);
    thread::sleep(Duration::from_secs(1));
    let afterwards = processor_seconds(daemon) - calm;
    eprintln!(
        "measure P3 daemon during a flood: {:.2} cores, then {:.0} ms of processor in the second that follows; target 1 core, then rest",
        busy / elapsed,
        afterwards * 1000.0
    );
    assert!(afterwards <= 0.05, "{afterwards}");
    eprintln!(
        "measure F4 flood: {:.1} MB produced, {:.1} MB received in {elapsed:.2} s, {} snapshots",
        (1..=last)
            .map(|number: u32| number.to_string().len() + 2)
            .sum::<usize>() as f64
            / 1e6,
        received as f64 / 1e6,
        fast.snapshots()
    );
    assert!(
        received as f64 <= RATE as f64 * (elapsed + 1.0),
        "{received} bytes in {elapsed} s"
    );

    let mut fresh = Client::attach(&engine, "drv_flood_bash_1", size);
    fresh.settle();
    let reference = fresh.viewer(size);
    let kept = numbers(&reference);
    assert!(kept.len() >= 10_000, "{}", kept.len());
    assert!(consecutive(&kept));
    assert_eq!(kept.last(), Some(&last));
    assert_eq!(
        fast.viewer(size).screen().contents(),
        reference.screen().contents()
    );
    let followed = numbers(&fast.viewer(size));
    assert!(consecutive(
        &followed[followed.len().saturating_sub(5000)..]
    ));
    assert_eq!(followed.last(), Some(&last));
}

#[test]
fn a_client_that_stops_reading_is_resynchronised() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_slow_bash_1"]);
    let mut slow = Client::attach(&engine, "drv_slow_bash_1", USUAL);
    let mut watcher = Client::attach(&engine, "drv_slow_bash_1", USUAL);
    slow.settle();
    slow.paused.store(true, Ordering::Relaxed);
    watcher.send("seq 1 400000; echo slow-$((40+2))\r");
    watcher.wait("slow-42");
    watcher.settle();
    slow.paused.store(false, Ordering::Relaxed);
    slow.wait("slow-42");
    slow.settle();
    assert!(slow.snapshots() >= 2, "{}", slow.snapshots());
    assert!(slow.seen.len() < 2_000_000, "{}", slow.seen.len());
    assert_eq!(
        slow.viewer(USUAL).screen().contents(),
        watcher.viewer(USUAL).screen().contents()
    );
    let followed = numbers(&slow.viewer(USUAL));
    assert!(consecutive(&followed));
    assert_eq!(followed.last(), Some(&400_000));
}

#[test]
fn measures_processor_and_memory_at_rest_and_the_echo_of_a_key() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_rest_bash_1"]);
    let daemon = engine.daemons()[0];
    thread::sleep(Duration::from_secs(1));
    eprintln!(
        "measure M1 daemon with one idle tab: {:.1} MB resident, target 10 when empty",
        resident_megabytes(daemon)
    );
    for index in 2..=10 {
        engine.ok(&["new", &format!("drv_rest_bash_{index}")]);
    }
    thread::sleep(Duration::from_secs(2));
    let rest = processor_seconds(daemon);
    thread::sleep(Duration::from_secs(3));
    let used = processor_seconds(daemon) - rest;
    eprintln!(
        "measure P1 daemon with 10 idle tabs: {:.0} ms of processor in 3 s, target 10 ms in 10 s",
        used * 1000.0
    );
    assert!(used <= 0.05, "{used}");

    for index in 11..=30 {
        engine.ok(&["new", &format!("drv_rest_bash_{index}")]);
    }
    thread::sleep(Duration::from_secs(2));
    let before = processor_seconds(daemon);
    for _ in 0..50 {
        assert_eq!(engine.sessions()[0].tabs.len(), 30);
    }
    let each = (processor_seconds(daemon) - before) / 50.0;
    eprintln!(
        "measure P5 list of 30 tabs: {:.1} ms of daemon processor each, target 5",
        each * 1000.0
    );
    eprintln!(
        "measure daemon with 30 idle tabs: {:.1} MB resident",
        resident_megabytes(daemon)
    );
    assert!(each <= 0.05, "{each}");

    let mut client = Client::attach(&engine, "drv_rest_bash_1", USUAL);
    client.settle();
    let mut delays: Vec<Duration> = (0..100)
        .map(|_| {
            let pressed = Instant::now();
            client.send("x");
            client.wait("x");
            pressed.elapsed()
        })
        .collect();
    delays.sort();
    eprintln!(
        "measure F2 echo of a key: {:.2} ms at the 95th percentile, {:.2} ms median, target 5",
        delays[94].as_secs_f64() * 1000.0,
        delays[49].as_secs_f64() * 1000.0
    );

    let relay = client.process.id();
    let before = processor_seconds(relay);
    thread::sleep(Duration::from_secs(3));
    let used = processor_seconds(relay) - before;
    eprintln!("measure attach at rest, reading its size ten times a second: {:.0} ms of processor in 3 s, {:.1} MB resident", used * 1000.0, resident_megabytes(relay));
    assert!(used <= 0.1, "{used}");
}

#[test]
fn a_tab_says_what_its_program_reports_until_that_program_leaves() {
    let engine = Engine::new();
    let tab = "drv_told_bash_1";
    engine.ok(&["new", tab]);
    let mut client = Client::attach(&engine, tab, USUAL);
    assert_eq!(engine.state(tab), None);

    client.send(
        "sh -c \"printf '\\033]7501;state=working:msg=c2VjcmV0:title=dGl0bGU\\007'; sleep 31341\"\r",
    );
    let working = engine
        .wait_for_state(tab, Some(StateName::Working))
        .unwrap();
    assert_eq!(working.kind, None);
    assert_eq!(engine.state(tab), Some(working));
    let listed = engine.ok(&["list"]);
    assert!(
        !listed.contains("c2VjcmV0") && !listed.contains("dGl0bGU"),
        "{listed}"
    );
    assert!(listed.contains(&format!("\n//state|{tab}|working||{}\n", working.since)));
    client.send("\x1a");
    engine.wait_for_state(tab, None);
    client.send("kill %1\r");
    wait_for("the stopped program to end", || {
        running("sleep 31341").is_empty().then_some(())
    });

    client.send(
        "sh -c \"printf '\\033]7501;state=blocked:kind=permission:id=tool\\007'; sleep 31342\"\r",
    );
    let waiting = engine
        .wait_for_state(tab, Some(StateName::Waiting))
        .unwrap();
    assert_eq!(waiting.kind, Some(StateKind::Permission));
    client.send("\x03");
    engine.wait_for_state(tab, None);

    client.send("printf '\\033]7501;state=error:id=job\\007\\033]7501;state=done\\007'\r");
    engine.wait_for_state(tab, Some(StateName::Failed));
    client.send("printf '\\033]7501;state=clear:id=job\\007'\r");
    let done = engine.wait_for_state(tab, Some(StateName::Done)).unwrap();
    assert_eq!(engine.state(tab), Some(done));
    client.send("printf '\\033]7501;state=working\\007\\033]7501;state=done\\007'\r");
    let again = wait_for("a later end of work", || {
        engine.state(tab).filter(|state| state.since != done.since)
    });
    assert_eq!(again.name, StateName::Done);
    assert!(again.since > done.since);
    client.send("printf '\\033c'\r");
    engine.wait_for_state(tab, None);

    client.send("echo typed-$((40+2)); sleep 1; printf '\\033]7501;state=error\\007'\r");
    client.wait("typed-42");
    client.detach();
    engine.wait_for_state(tab, Some(StateName::Failed));
}

#[test]
fn a_program_that_asks_is_answered_on_its_input_and_nothing_is_added_to_its_output() {
    let engine = Engine::new();
    let tab = "drv_asks_bash_1";
    engine.ok(&["new", tab]);
    let reply = engine.home.path().join("reply");
    let asking = format!(
        "stty raw -echo; printf '\\033]7501;?\\007'; head -c 10 > {}; stty sane; echo asked-$((40+2))\r",
        reply.display()
    );
    let mut client = Client::attach(&engine, tab, USUAL);
    client.send(&asking);
    client.wait("asked-42");
    assert_eq!(fs::read(&reply).unwrap(), b"\x1b]7501;?\x1b\\");
    client.settle();
    let seen = String::from_utf8_lossy(&client.seen).into_owned();
    assert_eq!(seen.matches("\x1b]7501;?").count(), 1, "{seen:?}");
    assert!(engine.state(tab).is_none());

    fs::remove_file(&reply).unwrap();
    client.send(&format!("echo typed-$((40+2)); sleep 2; {asking}"));
    client.wait("typed-42");
    client.detach();
    let answered = wait_for("the reply with no window attached", || {
        fs::read(&reply).ok().filter(|reply| reply.len() == 10)
    });
    assert_eq!(answered, b"\x1b]7501;?\x1b\\");
}

fn queries_in(seen: &[u8]) -> usize {
    String::from_utf8_lossy(seen)
        .matches("\x1b]7501;?\x1b\\")
        .count()
}

#[test]
fn a_reply_that_comes_back_as_a_query_is_not_answered_again() {
    let engine = Engine::new();
    let tab = "drv_echo_bash_1";
    engine.ok(&["new", tab]);
    let mut client = Client::attach(&engine, tab, USUAL);
    let query = "printf '\\033]7501;?\\033\\\\'";

    client.send(&format!(
        "stty -echoctl; {query}; sleep 1; stty sane; echo echoed-$((40+2))\r"
    ));
    client.wait("echoed-42");
    assert_eq!(queries_in(&client.seen), 1, "the terminal echoed a reply");

    let from = client.seen.len();
    client.send(&format!(
        "stty raw -echo; {query}; timeout --foreground 1 cat; stty sane; echo copied-$((40+2))\r"
    ));
    client.wait("copied-42");
    let copied = queries_in(&client.seen[from..]);
    assert!((2..=3).contains(&copied), "{copied} queries");

    let from = client.seen.len();
    client.send(&format!(
        "stty -echoctl; {query}; sleep 1; stty sane; echo shown-$((40+2))\r"
    ));
    client.wait("shown-42");
    assert_eq!(queries_in(&client.seen[from..]), 1);
    assert_eq!(engine.sessions().len(), 1);
}

#[test]
fn a_program_whose_input_is_full_gets_no_reply_and_its_output_is_still_read() {
    const FLOOD: usize = 8 << 20;
    let engine = Engine::new();
    let tab = "drv_full_bash_1";
    engine.ok(&["new", tab]);
    let mut client = Client::attach(&engine, tab, USUAL);
    client.send(
        "stty raw -echo; sleep 5; printf '\\033]7501;?\\007'; echo unblocked-$((40+2)); sleep 31343\r",
    );
    wait_for("the program that does not read its input", || {
        Some(running("sleep 5")).filter(|found| !found.is_empty())
    });
    let mut flood = UnixStream::connect(engine.socket()).unwrap();
    let request = Request::Attach {
        name: tab.into(),
        size: USUAL,
        history: 0,
    };
    flood.write_all(request.encode().as_bytes()).unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counted = accepted.clone();
    thread::spawn(move || {
        let chunk = vec![b'x'; 32 * 1024];
        while counted.load(Ordering::Relaxed) < FLOOD
            && write_frame(&mut flood, INPUT_FRAME, &chunk).is_ok()
        {
            counted.fetch_add(chunk.len(), Ordering::Relaxed);
        }
    });
    client.wait("unblocked-42");
    let held = accepted.load(Ordering::Relaxed);
    eprintln!(
        "measure input accepted for a program that does not read: {:.2} MB of {:.0}",
        held as f64 / 1e6,
        FLOOD as f64 / 1e6
    );
    assert!(held < FLOOD, "the input was never full: {held}");
    assert_eq!(engine.sessions().len(), 1);
}

struct Earlier {
    tabs: Arc<Mutex<BTreeSet<String>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

fn held(tabs: &BTreeSet<String>, name: &str) -> Result<String, Failure> {
    if tabs.contains(name) {
        Ok(String::new())
    } else {
        Err(Failure::UnknownTab)
    }
}

fn answer_as_an_earlier_daemon(
    request: Request,
    tabs: &mut BTreeSet<String>,
) -> Result<String, Failure> {
    match request {
        Request::List => Ok(tabs
            .iter()
            .map(|name| format!("//|{name}|0|1|1|/dev/pts/9||||/srv/old\n"))
            .collect()),
        Request::Has(name) | Request::Title { name, .. } => held(tabs, &name),
        Request::Kill(name) => {
            let kept = held(tabs, &name)?;
            tabs.remove(&name);
            Ok(kept)
        }
        Request::Rename(pairs) => {
            if pairs.iter().any(|(_, renamed)| tabs.contains(renamed)) {
                return Err(Failure::NameTaken);
            }
            for (old, renamed) in pairs {
                if tabs.remove(&old) {
                    tabs.insert(renamed);
                }
            }
            Ok(String::new())
        }
        Request::Order { .. } => Ok(String::new()),
        Request::Stop => {
            tabs.clear();
            Ok(String::new())
        }
        Request::Attach { name, .. } => {
            held(tabs, &name).map(|_| format!("from the earlier daemon{SNAPSHOT_ENDS}"))
        }
        Request::New { .. }
        | Request::Report { .. }
        | Request::Hooks { .. }
        | Request::Said { .. }
        | Request::Reply { .. }
        | Request::Machine(_) => Err(Failure::Protocol),
    }
}

impl Earlier {
    fn start(engine: &Engine, names: &[&str]) -> Self {
        let socket = engine.folder().join("engine.sock");
        fs::create_dir(engine.folder()).unwrap();
        fs::set_permissions(engine.folder(), Permissions::from_mode(0o700)).unwrap();
        let listener = UnixListener::bind(&socket).unwrap();
        fs::set_permissions(&socket, Permissions::from_mode(0o600)).unwrap();
        let earlier = Self {
            tabs: Arc::new(Mutex::new(
                names.iter().map(|name| name.to_string()).collect(),
            )),
            asked: Arc::new(Mutex::new(Vec::new())),
        };
        let (tabs, asked) = (earlier.tabs.clone(), earlier.asked.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let Ok(line) = read_line(&mut reader) else {
                    continue;
                };
                asked
                    .lock()
                    .unwrap()
                    .push(line.trim_end().replace('\t', " "));
                let reply = Request::parse(&line).and_then(|request| {
                    answer_as_an_earlier_daemon(request, &mut tabs.lock().unwrap())
                });
                if let Err(error) = write_reply(&mut stream, &reply) {
                    eprintln!("the earlier daemon could not answer: {error}");
                }
            }
        });
        earlier
    }

    fn tabs(&self) -> Vec<String> {
        self.tabs.lock().unwrap().iter().cloned().collect()
    }

    fn was_asked(&self, request: &str) -> bool {
        let asked = self.asked.lock().unwrap();
        asked.iter().any(|line| line.starts_with(request))
    }
}

fn tabs_of(engine: &Engine) -> Vec<String> {
    let sessions = engine.sessions();
    let tabs = sessions.iter().flat_map(|session| &session.tabs);
    tabs.map(|tab| tab.tmux_name.clone()).collect()
}

#[test]
fn tabs_of_an_earlier_daemon_are_driven_beside_those_of_this_one() {
    let engine = Engine::new();
    let earlier = Earlier::start(&engine, &["drv_old_bash_1", "drv_old_claude_2"]);
    let taken = (4, "drover-engine: name_taken".to_string());
    assert_eq!(tabs_of(&engine), ["drv_old_bash_1", "drv_old_claude_2"]);
    engine.ok(&["has", "drv_old_bash_1"]);
    assert_eq!(engine.refused(&["has", "drv_old_bash_3"]).0, 3);
    assert_eq!(engine.refused(&["kill", "drv_old_bash_3"]).0, 3);
    assert_eq!(engine.refused(&["new", "drv_old_bash_1"]), taken);
    assert!(engine.daemons().is_empty());
    assert!(!engine.directory().exists());

    engine.ok(&["new", "drv_old_bash_3"]);
    assert_eq!(engine.daemons().len(), 1);
    assert_eq!(
        tabs_of(&engine),
        ["drv_old_bash_1", "drv_old_claude_2", "drv_old_bash_3"]
    );
    assert_eq!(earlier.tabs(), ["drv_old_bash_1", "drv_old_claude_2"]);
    assert_eq!(engine.refused(&["new", "drv_old_bash_3"]), taken);
    engine.ok(&["has", "drv_old_bash_3"]);
    engine.ok(&["has", "drv_old_claude_2"]);
    engine.ok(&["title", "drv_old_bash_1", "kept"]);
    engine.ok(&["title", "drv_old_bash_3", "started"]);
    engine.ok(&["order", "3", "drv_old_bash_1", "drv_old_bash_3"]);
    let listed = engine.sessions();
    assert_eq!(listed[0].order, Some(3));
    let names: Vec<_> = listed[0]
        .tabs
        .iter()
        .map(|tab| tab.tmux_name.as_str())
        .collect();
    assert_eq!(
        names,
        ["drv_old_bash_3", "drv_old_bash_1", "drv_old_claude_2"]
    );
    assert_eq!(listed[0].tabs[0].title, "started");
    assert!(earlier.was_asked("title drv_old_bash_1 kept"));
    assert!(earlier.was_asked("order 3 drv_old_bash_1 drv_old_bash_3"));
    assert!(!earlier.was_asked("title drv_old_bash_3"));
    assert!(!earlier.was_asked("new"));

    assert_eq!(
        engine.refused(&["rename", "drv_old_bash_3", "drv_old_bash_1"]),
        taken
    );
    assert_eq!(
        engine.refused(&["rename", "drv_old_bash_1", "drv_old_bash_3"]),
        taken
    );
    engine.ok(&[
        "rename",
        "drv_old_bash_1",
        "drv_both_bash_1",
        "drv_old_bash_3",
        "drv_both_bash_3",
    ]);
    assert_eq!(earlier.tabs(), ["drv_both_bash_1", "drv_old_claude_2"]);
    assert_eq!(
        tabs_of(&engine),
        ["drv_both_bash_3", "drv_both_bash_1", "drv_old_claude_2"]
    );

    let client = Client::attach(&engine, "drv_both_bash_1", USUAL);
    assert!(String::from_utf8_lossy(&client.seen).contains("from the earlier daemon"));
    client.detach();

    engine.ok(&["kill", "drv_both_bash_1"]);
    engine.ok(&["kill", "drv_both_bash_3"]);
    assert_eq!(earlier.tabs(), ["drv_old_claude_2"]);
    engine.wait_until_gone();
    assert_eq!(tabs_of(&engine), ["drv_old_claude_2"]);
    engine.ok(&["stop"]);
    assert!(earlier.tabs().is_empty());
    assert!(engine.sessions().is_empty());
}

fn listen_as_a_daemon(engine: &Engine) -> UnixListener {
    for folder in [engine.folder(), engine.directory()] {
        fs::create_dir_all(&folder).unwrap();
        fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
    }
    let listener = UnixListener::bind(engine.socket()).unwrap();
    fs::set_permissions(engine.socket(), Permissions::from_mode(0o600)).unwrap();
    listener
}

fn leave_as_a_client_arrives(engine: &Engine) -> thread::JoinHandle<()> {
    let listener = listen_as_a_daemon(engine);
    let socket = engine.socket();
    thread::spawn(move || {
        let arrived = listener.accept().unwrap();
        fs::remove_file(&socket).unwrap();
        drop(listener);
        drop(arrived);
    })
}

#[test]
fn a_daemon_that_leaves_as_a_client_arrives_is_taken_for_no_daemon() {
    let engine = Engine::new();
    let unknown = (3, "drover-engine: unknown_tab".to_string());
    let name = "drv_a_bash_1";
    let refused: [&[&str]; 4] = [
        &["has", name],
        &["kill", name],
        &["title", name, "late"],
        &["attach", name, "--frames"],
    ];
    for arguments in refused {
        let leaving = leave_as_a_client_arrives(&engine);
        assert_eq!(engine.refused(arguments), unknown, "{arguments:?}");
        leaving.join().unwrap();
    }
    let leaving = leave_as_a_client_arrives(&engine);
    assert!(engine.sessions().is_empty());
    leaving.join().unwrap();
    let leaving = leave_as_a_client_arrives(&engine);
    engine.ok(&["new", name]);
    leaving.join().unwrap();
    assert_eq!(tabs_of(&engine), [name]);
}

#[test]
fn a_stop_that_meets_a_leaving_daemon_is_not_sent_to_the_next_one() {
    let engine = Engine::new();
    let leaving = listen_as_a_daemon(&engine);
    let next_socket = engine.directory().join("next.sock");
    let next = UnixListener::bind(&next_socket).unwrap();
    fs::set_permissions(&next_socket, Permissions::from_mode(0o600)).unwrap();
    next.set_nonblocking(true).unwrap();
    let socket = engine.socket();
    let replaced = thread::spawn(move || {
        let arrived = leaving.accept().unwrap();
        fs::rename(&next_socket, &socket).unwrap();
        drop(leaving);
        drop(arrived);
    });
    engine.ok(&["stop"]);
    replaced.join().unwrap();
    assert_eq!(next.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    fs::remove_file(engine.socket()).unwrap();
}

fn watched(mut output: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (sender, received) = channel();
    thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        while let Ok(read) = output.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    received
}

fn read_until(output: &Receiver<Vec<u8>>, seen: &mut Vec<u8>, marker: &str) {
    let deadline = Instant::now() + PATIENCE;
    while !String::from_utf8_lossy(seen).contains(marker) {
        let left = deadline.saturating_duration_since(Instant::now());
        match output.recv_timeout(left) {
            Ok(bytes) => seen.extend_from_slice(&bytes),
            Err(_) => panic!("no {marker:?} in {:?}", String::from_utf8_lossy(seen)),
        }
    }
}

#[test]
fn one_conversation_and_a_framed_attachment_drive_a_tab_without_a_terminal() {
    let engine = Engine::new();
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("it's here; $(id)");
    fs::create_dir(&folder).unwrap();
    let mut helper = engine
        .command(&["ask"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = helper.stdin.take().unwrap();
    let replies = watched(helper.stdout.take().unwrap());
    let mut answers = Vec::new();
    let mut ask = |request: &str| {
        requests.write_all(request.as_bytes()).unwrap();
        let before = answers.len();
        while !answers[before..].ends_with(b"//end\n") {
            read_until(&replies, &mut answers, "//end\n");
        }
        String::from_utf8(answers.split_off(before)).unwrap()
    };
    let version = ask("version\n");
    assert!(version.starts_with("ok\ndrover-engine "), "{version}");
    assert!(version.ends_with(" contract 1\n//end\n"), "{version}");
    assert_eq!(ask("list\n").lines().next(), Some("ok"));
    let created = format!(
        "new\tdrv_api_bash_1\t{}\t\t80\t24\n",
        folder.to_str().unwrap()
    );
    assert_eq!(ask(&created), "ok\n//end\n");
    assert_eq!(ask(&created), "no name_taken\n//end\n");
    assert_eq!(ask("run\tsh -c id\n"), "no protocol\n//end\n");
    assert_eq!(
        ask("attach\tdrv_api_bash_1\t80\t24\t100\n"),
        "no protocol\n//end\n"
    );
    assert_eq!(ask("title\tdrv_api_bash_1\tl'été; $(id)\n"), "ok\n//end\n");
    let listed = ask("list\n");
    let listing = parse_list(listed.strip_prefix("ok\n").unwrap()).unwrap();
    assert_eq!(listing.sessions[0].tabs[0].title, "l'été; $(id)");
    assert_eq!(
        listing.sessions[0].tabs[0].directory,
        folder.to_str().unwrap()
    );

    let mut attached = engine
        .command(&[
            "attach",
            "drv_api_bash_1",
            "--frames",
            "--cols",
            "100",
            "--rows",
            "30",
            "--history",
            "1000",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut keys = attached.stdin.take().unwrap();
    let screen = watched(attached.stdout.take().unwrap());
    let mut seen = Vec::new();
    read_until(&screen, &mut seen, SNAPSHOT_ENDS);
    write_frame(&mut keys, INPUT_FRAME, b"echo framed-$((6*7)); stty size\r").unwrap();
    read_until(&screen, &mut seen, "framed-42");
    read_until(&screen, &mut seen, "30 100");
    drop(keys);
    assert!(attached.wait().unwrap().success());
    assert_eq!(ask("kill\tdrv_api_bash_1\n"), "ok\n//end\n");
    drop(requests);
    assert!(helper.wait().unwrap().success());
    engine.wait_until_gone();
}

#[test]
fn the_engine_and_the_application_pin_the_same_console_files() {
    assert_eq!(
        drover_engine::windows_text::CONSOLE_FILES,
        drover_core::engine_bundle::CONSOLE_FILES
    );
}

#[test]
fn a_hook_tells_the_state_of_the_tab_it_runs_in_and_of_no_other() {
    let engine = Engine::new();
    let (tab, other) = ("drv_hook_bash_1", "drv_hook_bash_2");
    engine.ok(&["new", tab]);
    engine.ok(&["new", other]);
    let program = engine.program();
    let reporter = program.to_str().unwrap();
    let mut client = Client::attach(&engine, tab, USUAL);

    client.send(&format!(
        "sh -c \"{reporter} report waiting permission </dev/null; echo told-$((40+2)); sleep 31351\"\r"
    ));
    client.wait("told-42");
    let waiting = engine
        .wait_for_state(tab, Some(StateName::Waiting))
        .unwrap();
    assert_eq!(waiting.kind, Some(StateKind::Permission));
    assert_eq!(engine.state(other), None);
    client.send("\x03");
    engine.wait_for_state(tab, None);

    client.send(&format!("{reporter} report done; echo said-$((40+3))\r"));
    client.wait("said-43");
    engine.wait_for_state(tab, Some(StateName::Done));
    client.send(&format!("{reporter} report failed; echo said-$((40+4))\r"));
    client.wait("said-44");
    engine.wait_for_state(tab, Some(StateName::Failed));
    client.send(&format!("{reporter} report clear; echo said-$((40+5))\r"));
    client.wait("said-45");
    engine.wait_for_state(tab, None);

    client.send(&format!(
        "{reporter} report working extra; {reporter} report; {reporter} report idle; echo quiet-$?-$((40+6))\r"
    ));
    client.wait("quiet-0-46");
    assert_eq!(engine.state(tab), None);
    client.send("echo \"tab=[${#DROVER_TAB}]\"; DROVER_TAB='x; id' ");
    client.send(&format!(
        "{reporter} report working; echo kept-$?-$((40+7))\r"
    ));
    client.wait("kept-0-47");
    assert_eq!(engine.state(tab), None);
    assert_eq!(engine.state(other), None);
}

#[test]
fn a_report_outside_a_tab_does_nothing_prints_nothing_and_succeeds() {
    let engine = Engine::new();
    let tab = "drv_out_bash_1";
    engine.ok(&["new", tab]);
    let cases: [(&[&str], Option<&str>); 8] = [
        (&["said"], None),
        (&["said"], Some("ffff-ffff-0")),
        (&["report", "working"], None),
        (&["report", "working"], Some(tab)),
        (&["report", "working"], Some("ffff-ffff-0")),
        (&["report", "nonsense"], Some("ffff-ffff-0")),
        (&["report"], None),
        (&["report", "waiting", "permission", "more"], None),
    ];
    for (words, token) in cases {
        let mut command = engine.command(words);
        command.env_remove("DROVER_TAB");
        if let Some(token) = token {
            command.env("DROVER_TAB", token);
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{words:?}");
        assert!(
            output.stdout.is_empty() && output.stderr.is_empty(),
            "{words:?}"
        );
    }
    assert_eq!(engine.state(tab), None);
    let none = Engine::new();
    let output = none
        .command(&["report", "working"])
        .env("DROVER_TAB", "1-2-3")
        .output()
        .unwrap();
    assert!(output.status.success() && output.stdout.is_empty() && output.stderr.is_empty());
    assert!(none.daemons().is_empty());
}

#[test]
fn a_hook_is_written_for_an_agent_that_is_there_and_taken_back() {
    let engine = Engine::new();
    let absent = "//hook|claude|none\n//hook|copilot|none\n//hook|grok|none\n";
    assert_eq!(engine.ok(&["hooks", "status"]), absent);
    assert_eq!(
        engine.refused(&["hooks", "install", "copilot"]),
        (1, "drover-engine: no_agent".to_string())
    );
    let folder = engine.home.path().join(".copilot");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        engine.ok(&["hooks", "install", "copilot"]),
        "//hook|copilot|installed\n"
    );
    let file = folder.join("hooks").join("drover.json");
    let written = fs::read_to_string(&file).unwrap();
    let reporter = format!("\"bash\": \"{} report ", engine.program().display());
    assert_eq!(written.matches(&reporter).count(), 8, "{written}");
    let program = engine.program().display().to_string();
    let told = format!("{program} report working >/dev/null 2>&1 || :");
    assert!(written.contains(&told), "{written}");
    for stand_in in ["/nowhere/drover-engine", "/bin/false", "/bin/ls"] {
        let ran = Command::new("/bin/sh")
            .args(["-c", &told.replace(&program, stand_in)])
            .output()
            .unwrap();
        assert!(ran.status.success(), "{stand_in}");
        assert!(ran.stdout.is_empty() && ran.stderr.is_empty(), "{stand_in}");
    }
    assert_eq!(mode(&file), 0o600);
    assert_eq!(
        engine.ok(&["hooks", "install", "copilot"]),
        "//hook|copilot|installed\n"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), written);

    let mut helper = engine
        .command(&["ask"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = helper.stdin.take().unwrap();
    requests
        .write_all(b"hooks\tstatus\t\nhooks\tremove\tcopilot\nhooks\tinstall\t../x\n")
        .unwrap();
    drop(requests);
    let answered = helper.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8(answered.stdout).unwrap(),
        "ok\n//hook|claude|none\n//hook|copilot|installed\n//hook|grok|none\n//end\nok\n//hook|copilot|absent\n//end\nno invalid_input\n//end\n"
    );
    assert!(!file.exists());
    assert!(engine.daemons().is_empty());
    assert!(!folder.join("hooks").exists());

    fs::create_dir(folder.join("hooks")).unwrap();
    fs::write(&file, "{}").unwrap();
    assert_eq!(
        engine.ok(&["hooks", "status", "copilot"]),
        "//hook|copilot|other\n"
    );
    for action in ["install", "remove"] {
        assert_eq!(
            engine.refused(&["hooks", action, "copilot"]),
            (1, "drover-engine: hook_taken".to_string())
        );
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
}

#[test]
fn the_plugin_of_claude_is_written_where_claude_is_and_taken_back() {
    let engine = Engine::new();
    let folder = engine.home.path().join(".claude");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        engine.ok(&["hooks", "install", "claude"]),
        "//hook|claude|installed\n"
    );
    let skill = folder.join("skills").join("drover");
    let file = skill.join(".claude-plugin").join("plugin.json");
    assert_eq!(mode(&file), 0o600);
    let written = fs::read_to_string(&file).unwrap();
    let told = format!("{} said >/dev/null 2>&1 || :", engine.program().display());
    assert!(written.contains(&told), "{written}");
    let missing = told.replace(&engine.program().display().to_string(), "/nowhere/engine");
    let ran = Command::new("/bin/sh")
        .args(["-c", &missing])
        .output()
        .unwrap();
    assert!(ran.status.success() && ran.stdout.is_empty() && ran.stderr.is_empty());
    assert_eq!(
        engine.ok(&["hooks", "remove", "claude"]),
        "//hook|claude|absent\n"
    );
    assert!(!skill.exists());
    assert!(folder.join("skills").is_dir());
    assert!(engine.daemons().is_empty());
}

fn files_holding(folder: &Path, text: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            files_holding(&entry.path(), text, found);
        } else if kind.is_file() && entry.file_name() != "drover-engine" {
            let content = fs::read(entry.path()).unwrap_or_default();
            if String::from_utf8_lossy(&content).contains(text) {
                found.push(entry.path());
            }
        }
    }
}

#[test]
fn the_last_reply_is_kept_for_an_armed_tab_until_it_is_taken_or_left() {
    const SECRET: &str = "reply-7f3a";
    let engine = Engine::new();
    let (tab, other) = ("drv_said_claude_1", "drv_said_claude_2");
    engine.ok(&["new", tab]);
    engine.ok(&["new", other]);
    let events = tempfile::tempdir().unwrap();
    let event = events.path().join("event.json");
    let message = format!(r#"{SECRET}\n//end\n|b"#);
    fs::write(
        &event,
        format!(r#"{{"hook_event_name":"Stop","last_assistant_message":"{message}"}}"#),
    )
    .unwrap();
    let say = format!(
        "{} said < {}; ",
        engine.program().display(),
        event.display()
    );
    let mut client = Client::attach(&engine, tab, USUAL);
    let mut count = 0;
    let mut typed = |client: &mut Client, before: &str| {
        count += 1;
        client.send(&format!("{before}echo told-$?-$((100+{count}))\r"));
        client.wait(&format!("told-0-{}", 100 + count));
    };
    let take = || engine.ok(&["reply", tab, "take"]);
    let told = format!("//reply|{message}\n");

    typed(&mut client, &say);
    assert_eq!(take(), "");
    assert_eq!(engine.ok(&["reply", tab, "arm"]), "");
    assert_eq!(take(), "");
    typed(&mut client, &say);
    assert_eq!(engine.ok(&["reply", other, "take"]), "");
    assert_eq!(take(), told);
    assert_eq!(take(), "");

    let said_of = |name: &str, message: &str| {
        let file = events.path().join(name);
        fs::write(
            &file,
            format!(r#"{{"hook_event_name":"Stop","last_assistant_message":"{message}"}}"#),
        )
        .unwrap();
        format!("{} said < {}; ", engine.program().display(), file.display())
    };
    let dash = said_of("dash.json", r"\u2014");
    let nested = said_of("nested.json", "nested");
    typed(&mut client, &say);
    typed(&mut client, &dash);
    typed(
        &mut client,
        &format!("CLAUDE_CODE_ENTRYPOINT=sdk-cli {nested}"),
    );
    assert_eq!(take(), told);

    typed(&mut client, &say);
    let reporter = format!("{} report done; ", engine.program().display());
    typed(&mut client, &reporter);
    assert_eq!(take(), told);
    let cleared = format!("{} report clear; ", engine.program().display());
    typed(&mut client, &cleared);
    typed(&mut client, &say);
    thread::sleep(Duration::from_millis(2_500));
    typed(&mut client, &reporter);
    assert_eq!(take(), "");

    typed(&mut client, &say);
    assert_eq!(engine.ok(&["reply", tab, "off"]), "");
    assert_eq!(take(), "");

    engine.ok(&["reply", tab, "arm"]);
    typed(&mut client, &say);
    let mut holding = Vec::new();
    for folder in [engine.base.path(), engine.home.path()] {
        files_holding(folder, SECRET, &mut holding);
    }
    assert!(holding.is_empty(), "{holding:?}");
    client.detach();
    wait_for("the window to leave", || {
        (!engine.attached(tab)).then_some(())
    });
    assert_eq!(take(), "");

    assert_eq!(engine.ok(&["reply", tab, "arm"]), "");
    let mut client = Client::attach(&engine, tab, USUAL);
    typed(&mut client, &say);
    assert_eq!(take(), "");
    client.detach();

    assert_eq!(
        engine.refused(&["reply", "drv_none_claude_1", "arm"]),
        (3, "drover-engine: unknown_tab".to_string())
    );
    assert_eq!(engine.refused(&["reply", tab, "read"]).0, 2);
}

const STAND_IN_CLAUDE: &str = r#"#!/bin/sh
registry="$HOME/running"
if [ "$1" = agents ]; then
    printf '['
    separator=
    for entry in "$registry"/*; do
        process=${entry##*/}
        [ -d "/proc/$process" ] || continue
        printf '%s{"pid":%s,"kind":"interactive","sessionId":"%s","cwd":"%s"}' \
            "$separator" "$process" "$(cat "$entry")" "$(readlink "/proc/$process/cwd")"
        separator=,
    done
    printf ']\n'
    exit
fi
id=$(printf '00000000-0000-4000-8000-%012d' "$$")
if [ "$1" = --resume ] && [ -n "$2" ]; then id=$2; fi
mkdir -p "$registry" "$HOME/.claude/projects/stand-in"
: > "$HOME/.claude/projects/stand-in/$id.jsonl"
echo "$id" > "$registry/$$"
echo "claude $*|$(pwd)" >> "$HOME/typed"
echo "stand-in claude is here"
sleep 31415
:
"#;

const STAND_IN_OPENCODE: &str = r#"#!/bin/sh
echo "opencode $*|$(pwd)" >> "$HOME/typed"
echo "stand-in opencode is here"
sleep 31415
:
"#;

impl Engine {
    fn with_agents() -> Self {
        let engine = Self::new();
        let programs = engine.home.path().join("bin");
        fs::create_dir(&programs).unwrap();
        for (name, script) in [("claude", STAND_IN_CLAUDE), ("opencode", STAND_IN_OPENCODE)] {
            fs::write(programs.join(name), script).unwrap();
            fs::set_permissions(programs.join(name), Permissions::from_mode(0o755)).unwrap();
        }
        let profile = format!("PATH={}:$PATH\n", programs.display());
        fs::write(engine.home.path().join(".profile"), profile).unwrap();
        engine
    }

    fn typed(&self) -> Vec<String> {
        let typed = fs::read_to_string(self.home.path().join("typed")).unwrap_or_default();
        let mut lines: Vec<String> = typed.lines().map(str::to_string).collect();
        lines.sort();
        lines
    }

    fn forget_typed(&self) {
        fs::remove_file(self.home.path().join("typed")).unwrap();
    }

    fn list_file(&self) -> PathBuf {
        let folder = self.folder().join("sessions");
        let mut files = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|end| end == "tabs"));
        let file = files.next().unwrap();
        assert_eq!(files.next(), None);
        file
    }

    fn kept(&self) -> String {
        fs::read_to_string(self.list_file()).unwrap()
    }

    fn wait_until_kept(&self, what: &str, holds: impl Fn(&str) -> bool) -> String {
        wait_for(what, || Some(self.kept()).filter(|kept| holds(kept)))
    }

    fn cut_off(&self) {
        let daemon = self.daemon();
        end(&[daemon]);
        self.wait_until_cut_off();
    }

    fn wait_until_cut_off(&self) {
        wait_for("the daemon to be gone", || {
            let refused = UnixStream::connect(self.socket()).is_err();
            (self.daemons().is_empty() && refused).then_some(())
        });
    }

    fn rows(&self) -> Vec<(String, String, String, String)> {
        let mut rows = Vec::new();
        for session in self.sessions() {
            let order = session.order.map(|order| order.to_string());
            for tab in session.tabs {
                rows.push((
                    tab.tmux_name,
                    order.clone().unwrap_or_default(),
                    tab.title,
                    tab.directory,
                ));
            }
        }
        rows.sort();
        rows
    }
}

fn shell_of(engine: &Engine) -> u32 {
    let daemon = engine.daemon();
    let child =
        |process: &u32| state_and_parent(*process).is_some_and(|(_, parent)| parent == daemon);
    let shells: Vec<u32> = processes().into_iter().filter(child).collect();
    assert_eq!(shells.len(), 1, "{shells:?}");
    shells[0]
}

#[test]
fn tabs_come_back_after_their_daemon_and_shells_are_gone() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    let place = tempfile::tempdir().unwrap();
    let work = place.path().join("it's here; $(id) | été");
    let elsewhere = place.path().join("elsewhere");
    fs::create_dir(&work).unwrap();
    fs::create_dir(&elsewhere).unwrap();
    let (work, elsewhere) = (work.to_str().unwrap(), elsewhere.to_str().unwrap());
    for tab in [
        "drv_api_claude_1",
        "drv_api_claude_2",
        "drv_api_opencode_1",
        "drv_web_bash_1",
    ] {
        engine.ok(&["new", tab, "--directory", work]);
    }
    engine.ok(&["title", "drv_api_claude_2", "l'été $(id)"]);
    engine.ok(&["order", "7", "drv_web_bash_1"]);
    let mut client = Client::attach(&engine, "drv_web_bash_1", USUAL);
    client.send(&format!("cd {elsewhere} && echo moved-$((6*7))\r"));
    client.wait("moved-42");
    let kept = engine.wait_until_kept("the conversations and the folder", |kept| {
        kept.matches("-4000-8000-").count() == 2 && kept.contains(&format!("\t{elsewhere}\t"))
    });
    drop(client);
    let before = engine.rows();
    let mut conversations: Vec<&str> = kept
        .lines()
        .filter_map(|line| line.rsplit('\t').next())
        .filter(|id| id.contains("-4000-8000-"))
        .collect();
    conversations.sort_unstable();
    assert_ne!(conversations[0], conversations[1]);
    engine.forget_typed();

    engine.cut_off();
    assert_eq!(engine.rows(), before);
    let expected = [
        format!("claude --resume {}|{work}", conversations[0]),
        format!("claude --resume {}|{work}", conversations[1]),
        format!("opencode --continue|{work}"),
    ];
    wait_for("the agents to be typed again", || {
        (engine.typed() == expected).then_some(())
    });

    engine.forget_typed();
    let daemon = engine.daemon();
    let ended = Command::new("kill").arg(daemon.to_string()).status();
    assert!(ended.unwrap().success());
    engine.wait_until_cut_off();
    assert_eq!(engine.rows(), before);
    wait_for("the agents to be typed once more", || {
        (engine.typed() == expected).then_some(())
    });
}

#[test]
fn a_restored_agent_that_is_left_after_its_word_was_typed_is_no_longer_kept() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    engine.ok(&["new", "drv_a_opencode_1"]);
    wait_for("the agent to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
    engine.wait_until_kept("the agent", |kept| kept.contains("\topencode\t"));
    engine.forget_typed();
    engine.cut_off();
    engine.ok(&["list"]);
    wait_for("the agent to be typed again", || {
        (engine.typed().len() == 1).then_some(())
    });
    let mut client = Client::attach(&engine, "drv_a_opencode_1", USUAL);
    thread::sleep(Duration::from_secs(8));
    client.send("\x03");
    client.send("echo left-$((6*7))\r");
    client.wait("left-42");
    engine.wait_until_kept("the agent to be left", |kept| {
        !kept.contains("\topencode\t")
    });
}

#[test]
fn a_tab_that_was_closed_or_left_does_not_come_back() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_a_bash_1"]);
    engine.ok(&["new", "drv_b_bash_1"]);
    engine.ok(&["new", "drv_c_bash_1"]);
    engine.ok(&["kill", "drv_a_bash_1"]);
    let mut client = Client::attach(&engine, "drv_b_bash_1", USUAL);
    client.settle();
    client.send("exit\r");
    assert!(client.ended());
    engine.wait_until_kept("the left tab to be forgotten", |kept| {
        !kept.contains("drv_b_bash_1")
    });
    engine.cut_off();
    assert_eq!(tabs_of(&engine), ["drv_c_bash_1"]);
    engine.ok(&["kill", "drv_c_bash_1"]);
    engine.wait_until_gone();
    assert!(engine.sessions().is_empty());
    assert!(engine.daemons().is_empty());
}

#[test]
fn a_shell_that_is_killed_is_opened_again_once() {
    let engine = Engine::new();
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().to_str().unwrap();
    engine.ok(&["new", "drv_a_bash_1", "--directory", folder]);
    engine.ok(&["title", "drv_a_bash_1", "work"]);
    thread::sleep(Duration::from_secs(1));
    let first = shell_of(&engine);
    end(&[first]);
    wait_for("the tab to be opened again", || {
        let rows = engine.rows();
        (rows.len() == 1 && shell_of(&engine) != first).then_some(())
    });
    assert_eq!(engine.rows()[0].2, "work");
    assert_eq!(engine.rows()[0].3, folder);
    thread::sleep(Duration::from_secs(1));
    end(&[shell_of(&engine)]);
    engine.wait_until_gone();
    assert!(engine.kept().contains("drv_a_bash_1"));
    assert_eq!(tabs_of(&engine), ["drv_a_bash_1"]);
}

#[test]
fn a_tab_whose_folder_is_gone_opens_at_home_and_keeps_its_folder() {
    let engine = Engine::new();
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("gone");
    fs::create_dir(&folder).unwrap();
    let folder = folder.to_str().unwrap().to_string();
    engine.ok(&["new", "drv_a_bash_1", "--directory", &folder]);
    engine.cut_off();
    fs::remove_dir(&folder).unwrap();
    assert_eq!(engine.rows()[0].3, engine.home.path().to_str().unwrap());
    let mut client = Client::attach(&engine, "drv_a_bash_1", USUAL);
    client.send("echo here-$((6*7))\r");
    client.wait("here-42");
    thread::sleep(Duration::from_secs(7));
    assert!(engine.kept().contains(&folder), "{}", engine.kept());
    drop(client);
}

#[test]
fn a_daemon_that_dies_young_three_times_is_not_started_again_by_a_listing() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    engine.ok(&["new", "drv_a_opencode_1"]);
    wait_for("the agent to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
    for life in 2..=4 {
        engine.cut_off();
        assert_eq!(tabs_of(&engine), ["drv_a_opencode_1"]);
        wait_for("the agent to be typed again", || {
            (engine.typed().len() == life).then_some(())
        });
    }
    engine.cut_off();
    assert_eq!(tabs_of(&engine), ["drv_a_opencode_1"]);
    engine.ok(&["has", "drv_a_opencode_1"]);
    assert_eq!(engine.refused(&["has", "drv_x_bash_1"]).0, 3);
    assert!(engine.daemons().is_empty());
    engine.ok(&["new", "drv_b_bash_1"]);
    assert_eq!(tabs_of(&engine), ["drv_a_opencode_1", "drv_b_bash_1"]);
    thread::sleep(Duration::from_secs(3));
    assert_eq!(engine.typed().len(), 4);
    assert!(engine.kept().contains("\topencode\t"), "{}", engine.kept());
    engine.cut_off();
    assert!(engine.daemons().is_empty());
    engine.ok(&["kill", "drv_a_opencode_1"]);
    assert_eq!(tabs_of(&engine), ["drv_b_bash_1"]);
    assert_eq!(engine.typed().len(), 4);
}

#[test]
fn a_tab_the_user_already_types_in_is_given_no_word() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    engine.ok(&["new", "drv_a_claude_1"]);
    engine.ok(&["new", "drv_a_claude_2"]);
    engine.wait_until_kept("both conversations", |kept| {
        kept.matches("-4000-8000-").count() == 2
    });
    engine.forget_typed();
    engine.cut_off();
    engine.ok(&["list"]);
    let mut client = Client::attach(&engine, "drv_a_claude_2", USUAL);
    client.send("echo early-$((6*7))");
    thread::sleep(Duration::from_secs(3));
    client.send("-end\r");
    client.wait("early-42-end");
    assert_eq!(engine.typed().len(), 1, "{:?}", engine.typed());
    assert_eq!(engine.kept().matches("-4000-8000-").count(), 2);
}

#[test]
fn nothing_is_typed_into_a_program_that_holds_the_front_of_a_restored_shell() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    engine.ok(&["new", "drv_a_opencode_1"]);
    wait_for("the agent to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
    let profile = engine.home.path().join(".profile");
    let usual = fs::read_to_string(&profile).unwrap();
    fs::write(&profile, format!("{usual}cat > \"$HOME/swallowed\"\n")).unwrap();
    engine.forget_typed();
    engine.cut_off();
    engine.ok(&["list"]);
    thread::sleep(Duration::from_secs(8));
    let swallowed = fs::read_to_string(engine.home.path().join("swallowed")).unwrap();
    assert_eq!(swallowed, "");
    assert!(engine.kept().contains("\topencode\t"), "{}", engine.kept());
    fs::write(&profile, usual).unwrap();
    engine.cut_off();
    engine.ok(&["list"]);
    wait_for("the agent kept for the next restore to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
}

#[test]
fn a_program_the_profile_left_in_the_background_does_not_hold_the_restore() {
    if !disposable_account() {
        eprintln!("skipped: an agent is only started in a container or on a CI runner");
        return;
    }
    let engine = Engine::with_agents();
    engine.ok(&["new", "drv_a_opencode_1"]);
    wait_for("the agent to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
    let profile = engine.home.path().join(".profile");
    let usual = fs::read_to_string(&profile).unwrap();
    fs::write(&profile, format!("{usual}sleep 60 &\n")).unwrap();
    engine.forget_typed();
    engine.cut_off();
    engine.ok(&["list"]);
    wait_for("the agent to be typed", || {
        (engine.typed().len() == 1).then_some(())
    });
}

#[test]
fn the_agent_of_another_account_is_not_kept_as_an_agent() {
    if !disposable_account() || own_uid() != 0 {
        eprintln!("skipped: another account is only borrowed by root in a container");
        return;
    }
    let engine = Engine::new();
    let shared = tempfile::tempdir().unwrap();
    fs::set_permissions(shared.path(), Permissions::from_mode(0o755)).unwrap();
    let program = shared.path().join("claude");
    fs::write(&program, "while :; do echo tick; sleep 1; done\n").unwrap();
    fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    engine.ok(&["new", "drv_a_bash_1"]);
    let mut client = Client::attach(&engine, "drv_a_bash_1", USUAL);
    client.send(&format!(
        "setpriv --reuid=65534 --regid=65534 --clear-groups sh {}\r",
        program.display()
    ));
    client.wait("tick\r\ntick\r\ntick");
    assert!(!engine.kept().contains("\tclaude"), "{}", engine.kept());
}

#[test]
fn a_list_that_cannot_be_saved_is_said_by_the_listing_and_by_a_deletion() {
    let engine = Engine::new();
    fs::create_dir_all(engine.folder()).unwrap();
    fs::set_permissions(engine.folder(), Permissions::from_mode(0o700)).unwrap();
    fs::write(engine.folder().join("sessions"), "").unwrap();
    engine.ok(&["new", "drv_a_bash_1"]);
    engine.ok(&["new", "drv_b_bash_1"]);
    assert!(engine.ok(&["list"]).contains("//unsaved|1\n"));
    assert_eq!(
        engine.refused(&["kill", "drv_a_bash_1"]),
        (1, "drover-engine: list_not_saved".to_string())
    );
    assert_eq!(tabs_of(&engine), ["drv_b_bash_1"]);
}

fn older_daemon_listing(engine: &Engine, names: &'static [&'static str]) {
    let listener = listen_as_a_daemon(engine);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let Ok(line) = read_line(&mut reader) else {
                continue;
            };
            let reply = match Request::parse(&line) {
                Ok(Request::List) => Ok(names
                    .iter()
                    .map(|name| format!("//|{name}|0|1|1|/dev/pts/999||||/srv\n"))
                    .collect()),
                Ok(Request::Has(_)) => Err(Failure::UnknownTab),
                Ok(Request::Kill(_) | Request::Rename(_)) => Ok(String::new()),
                _ => Err(Failure::Protocol),
            };
            if let Err(error) = write_reply(&mut stream, &reply) {
                eprintln!("the older daemon could not answer: {error}");
            }
        }
    });
}

fn list_of(engine: &Engine, names: &[&str]) -> PathBuf {
    let runtime = Runtime::under(engine.base.path());
    let file = runtime.kept().unwrap().to_path_buf();
    let entries = names
        .iter()
        .map(|name| Entry {
            name: name.to_string(),
            order: None,
            title: String::new(),
            directory: "/srv".to_string(),
            agent: None,
            conversation: None,
        })
        .collect();
    fs::create_dir_all(engine.folder()).unwrap();
    fs::set_permissions(engine.folder(), Permissions::from_mode(0o700)).unwrap();
    kept::write(&file, &Kept { starts: 0, entries }.encode()).unwrap();
    file
}

fn names_in(file: &Path) -> Vec<String> {
    let list = kept::read(file).unwrap().unwrap();
    list.entries.into_iter().map(|entry| entry.name).collect()
}

#[test]
fn closing_the_last_listed_tab_of_a_session_of_an_older_daemon_forgets_the_session() {
    let engine = Engine::new();
    let file = list_of(&engine, &["drv_a_bash_1", "drv_a_bash_2", "drv_b_bash_1"]);
    older_daemon_listing(&engine, &["drv_b_bash_1"]);
    engine.ok(&["kill", "drv_a_bash_1"]);
    assert_eq!(names_in(&file), ["drv_b_bash_1"]);
}

#[test]
fn closing_a_tab_of_an_older_daemon_that_leaves_starts_no_other_daemon() {
    let engine = Engine::new();
    let file = list_of(&engine, &["drv_a_bash_1", "drv_a_bash_2", "drv_b_bash_1"]);
    let listener = listen_as_a_daemon(&engine);
    let socket = engine.socket();
    let older = thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let Ok(line) = read_line(&mut reader) else {
                continue;
            };
            assert!(matches!(Request::parse(&line), Ok(Request::Kill(_))));
            fs::remove_file(&socket).unwrap();
            write_reply(&mut stream, &Ok(String::new())).unwrap();
            break;
        }
    });
    engine.ok(&["kill", "drv_a_bash_1"]);
    older.join().unwrap();
    assert!(engine.daemons().is_empty());
    assert_eq!(names_in(&file), ["drv_b_bash_1"]);
}

#[test]
fn a_rename_that_happened_is_not_refused_because_the_list_was_not_saved() {
    let engine = Engine::new();
    let file = list_of(&engine, &["drv_a_bash_1"]);
    let folder = file.parent().unwrap();
    let elsewhere = folder.with_extension("elsewhere");
    fs::rename(folder, &elsewhere).unwrap();
    symlink(&elsewhere, folder).unwrap();
    older_daemon_listing(&engine, &["drv_c_bash_1"]);
    engine.ok(&["rename", "drv_a_bash_1", "drv_c_bash_1"]);
    assert_eq!(names_in(&file), ["drv_a_bash_1"]);
    assert!(engine.ok(&["list"]).contains("//unsaved|1\n"));
}

#[test]
fn two_listings_at_once_bring_the_tabs_back_once() {
    let engine = Engine::new();
    for index in 1..=8 {
        engine.ok(&["new", &format!("drv_a_bash_{index}")]);
    }
    engine.cut_off();
    let listings: Vec<Child> = (0..4)
        .map(|_| {
            engine
                .command(&["list"])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for listing in listings {
        let output = listing.wait_with_output().unwrap();
        let listed = String::from_utf8(output.stdout).unwrap();
        assert_eq!(parse_list(&listed).unwrap().sessions[0].tabs.len(), 8);
    }
    engine.daemon();
}

#[test]
fn the_list_is_reserved_to_its_account_and_holds_nothing_of_a_screen() {
    let engine = Engine::new();
    engine.ok(&["new", "drv_a_bash_1"]);
    let mut client = Client::attach(&engine, "drv_a_bash_1", USUAL);
    client.send("echo secret-$((6*7)) && printf '\\033]7501;state=working:msg=c2VjcmV0\\007'\r");
    client.wait("secret-42");
    thread::sleep(Duration::from_secs(7));
    let file = engine.list_file();
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    let kept = engine.kept();
    assert!(
        !kept.contains("secret") && !kept.contains("c2VjcmV0"),
        "{kept}"
    );
    assert_eq!(kept.lines().count(), 2, "{kept}");
    drop(client);
    engine.ok(&["stop"]);
    assert!(!file.exists());
}

#[test]
fn the_tabs_of_a_daemon_that_keeps_no_list_are_taken_over() {
    let engine = Engine::new();
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().to_str().unwrap().to_string();
    let listener = listen_as_a_daemon(&engine);
    let socket = engine.socket();
    let row = format!("//|drv_old_bash_1|0|1|1|/dev/pts/999||4|old|{folder}\n");
    let older = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        read_line(&mut reader).unwrap();
        write_reply(&mut stream, &Ok(row)).unwrap();
        fs::remove_file(&socket).unwrap();
    });
    assert_eq!(tabs_of(&engine), ["drv_old_bash_1"]);
    older.join().unwrap();
    assert!(engine.daemons().is_empty());
    assert_eq!(
        engine.rows(),
        [(
            "drv_old_bash_1".to_string(),
            "4".to_string(),
            "old".to_string(),
            folder
        )]
    );
    engine.daemon();
}
