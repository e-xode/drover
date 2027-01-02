#![cfg(windows)]

use drover_engine::protocol::{resize_payload, write_frame, Size, INPUT_FRAME, RESIZE_FRAME};
use drover_engine::runtime::BASE_VARIABLE;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(90);
const TAB: &str = "drv_api_bash_1";
const AGENT_TABS: [(&str, &str); 2] = [
    ("claude", "drv_api_claude_2"),
    ("opencode", "drv_api_opencode_3"),
];
const POLICY_VARIABLE: &str = "PSExecutionPolicyPreference";
const HOST_VARIABLE: &str = "DROVER_TEST_CONPTY";
const HOST_LIBRARY: &str = "conpty.dll";
const HOST_PROGRAM: &str = "OpenConsole.exe";
const HOST_PROCESS: &str = "OpenConsole";
const ATTRIBUTES_REQUESTS: [&[u8]; 2] = [b"\x1b[c", b"\x1b[0c"];
const ATTRIBUTES_REPLY: &str = "\x1b[?1;2c";
const MODE_REQUEST: &[u8] = b"\x1b[?2026$p";
const POSITION_REQUEST: &[u8] = b"\x1b[6n";
const POSITION_REPLY: &str = "\x1b[1;1R";
const MODE_REPLY: &str = "\x1b[?2026;2$y";
const QUERY: &str = "\x1b]7501;?";
const REPLY_IN_HEX: &str = "1b5d373530313b3f1b5c";
const SOON: Duration = Duration::from_secs(15);
static ENGINES: AtomicU32 = AtomicU32::new(0);

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn packaged_console() -> Option<PathBuf> {
    env::var_os(HOST_VARIABLE).map(PathBuf::from)
}

fn count(all: &[u8], wanted: &[u8]) -> usize {
    all.windows(wanted.len())
        .filter(|window| *window == wanted)
        .count()
}

fn within(limit: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while !check() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

fn unhexed(text: &str) -> String {
    let digits = text.as_bytes().chunks(2);
    let bytes: Vec<u8> = digits
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).escape_debug().to_string()
}

fn noted(subject: &str, what: &str, value: impl std::fmt::Display) {
    let console = if packaged_console().is_some() {
        "package"
    } else {
        "system"
    };
    println!("NOTE|{console}|{subject}|{what}|{value}");
}

struct Engine {
    namespace: String,
    home: TempDir,
}

impl Engine {
    fn new() -> Self {
        let engine = Self {
            namespace: format!(
                "test-{}-{}",
                std::process::id(),
                ENGINES.fetch_add(1, Ordering::Relaxed)
            ),
            home: tempfile::tempdir().unwrap(),
        };
        fs::copy(env!("CARGO_BIN_EXE_drover-engine"), engine.program()).unwrap();
        if let Some(folder) = packaged_console() {
            for file in [HOST_LIBRARY, HOST_PROGRAM] {
                fs::copy(folder.join(file), engine.home.path().join(file)).unwrap();
            }
        }
        engine
    }

    fn program(&self) -> PathBuf {
        self.home.path().join("drover-engine.exe")
    }

    fn folder(&self) -> String {
        self.home.path().to_str().unwrap().to_string()
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(self.program());
        command
            .args(arguments)
            .env(BASE_VARIABLE, &self.namespace)
            .env("SSH_CONNECTION", "192.0.2.1 50000 192.0.2.2 22");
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

    fn rows(&self) -> Vec<Vec<String>> {
        let listed = self.ok(&["list"]);
        let rows = listed.lines().filter(|line| line.starts_with("//|"));
        rows.map(|row| row.split('|').skip(1).map(String::from).collect())
            .collect()
    }

    fn row(&self, tab: &str) -> Vec<String> {
        let rows = self.rows();
        rows.into_iter().find(|row| row[0] == tab).unwrap()
    }

    fn state(&self, tab: &str) -> Option<String> {
        let listed = self.ok(&["list"]);
        let marker = format!("//state|{tab}|");
        let state = listed.lines().find_map(|line| line.strip_prefix(&marker));
        state.map(|state| state.split('|').next().unwrap().to_string())
    }

    fn kill_daemons(&self) {
        for daemon in self.daemons() {
            let ended = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg(format!("Stop-Process -Force -Id {daemon}"))
                .status()
                .unwrap();
            assert!(ended.success());
        }
        wait_for("the daemon to be gone", || {
            self.daemons().is_empty().then_some(())
        });
    }

    fn written(&self, tab: &str) -> Option<(String, String)> {
        let folder = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("drover-engine");
        let suffix = format!("-{}.tabs", self.namespace);
        let start = format!("{tab}\t");
        fs::read_dir(folder).ok()?.flatten().find_map(|file| {
            if !file.file_name().to_string_lossy().ends_with(&suffix) {
                return None;
            }
            let text = fs::read_to_string(file.path()).ok()?;
            let line = text.lines().find(|line| line.starts_with(&start))?;
            let mut fields = line.split('\t').skip(3);
            Some((fields.next()?.to_string(), fields.next()?.to_string()))
        })
    }

    fn daemons(&self) -> Vec<u32> {
        self.started("drover-engine", &self.program())
    }

    fn hosts(&self) -> Vec<u32> {
        self.started(HOST_PROCESS, &self.home.path().join(HOST_PROGRAM))
    }

    fn started(&self, name: &str, program: &Path) -> Vec<u32> {
        let script = format!(
            "Get-Process -Name {name} -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | ForEach-Object {{ $_.Id }}",
            program.display()
        );
        let listed = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        listed
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let stopped = self.run(&["stop"]);
        if !stopped.status.success() {
            eprintln!("stop: {}", String::from_utf8_lossy(&stopped.stderr));
        }
        let deadline = Instant::now() + PATIENCE;
        while !self.daemons().is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(500));
        }
    }
}

struct Client {
    process: Child,
    input: ChildStdin,
    output: Receiver<Vec<u8>>,
    seen: Vec<u8>,
    answering: bool,
    attributes_given: usize,
    modes_given: usize,
    positions_given: usize,
}

impl Client {
    fn answering(engine: &Engine, tab: &str, size: Size) -> Self {
        let mut client = Self::attach(engine, tab, size);
        client.answering = true;
        client
    }

    fn attach(engine: &Engine, tab: &str, size: Size) -> Self {
        let (cols, rows) = (size.cols.to_string(), size.rows.to_string());
        let mut process = engine
            .command(&["attach", tab, "--frames", "--cols", &cols, "--rows", &rows])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let mut stream = process.stdout.take().unwrap();
        let (sender, output) = channel();
        thread::spawn(move || {
            let mut buffer = vec![0u8; 64 * 1024];
            while let Ok(read) = stream.read(&mut buffer) {
                if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        Self {
            process,
            input,
            output,
            seen: Vec::new(),
            answering: false,
            attributes_given: 0,
            modes_given: 0,
            positions_given: 0,
        }
    }

    fn send(&mut self, text: &str) {
        write_frame(&mut self.input, INPUT_FRAME, text.as_bytes()).unwrap();
        self.input.flush().unwrap();
    }

    fn resize(&mut self, size: Size) {
        write_frame(&mut self.input, RESIZE_FRAME, &resize_payload(size)).unwrap();
        self.input.flush().unwrap();
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen).into_owned()
    }

    fn attributes_asked(&self) -> usize {
        let asked = ATTRIBUTES_REQUESTS.iter();
        asked.map(|request| count(&self.seen, request)).sum()
    }

    fn positions_asked(&self) -> usize {
        count(&self.seen, POSITION_REQUEST)
    }

    fn answer_as_a_window_would(&mut self) {
        for _ in self.attributes_given..self.attributes_asked() {
            self.send(ATTRIBUTES_REPLY);
            self.attributes_given += 1;
        }
        for _ in self.modes_given..count(&self.seen, MODE_REQUEST) {
            self.send(MODE_REPLY);
            self.modes_given += 1;
        }
        for _ in self.positions_given..self.positions_asked() {
            self.send(POSITION_REPLY);
            self.positions_given += 1;
        }
    }

    fn comes(&mut self, wanted: &str, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        while !self.text().contains(wanted) {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(bytes) => self.seen.extend(bytes),
                Err(_) => return false,
            }
            if self.answering {
                self.answer_as_a_window_would();
            }
        }
        true
    }

    fn wait_for(&mut self, wanted: &str) {
        let came = self.comes(wanted, PATIENCE);
        assert!(came, "{wanted:?} never came: {:?}", self.text());
    }

    fn wait_for_the_end(mut self) {
        wait_for("the client to leave", || {
            self.process.try_wait().unwrap().map(drop)
        });
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Ok(None) = self.process.try_wait() {
            self.process.kill().unwrap_or_default();
            self.process.wait().map(drop).unwrap_or_default();
        }
    }
}

const USUAL: Size = Size {
    cols: 100,
    rows: 30,
};
const WIDE: Size = Size {
    cols: 132,
    rows: 43,
};

#[test]
fn a_tab_outlives_its_clients_keeps_its_history_and_ends_with_its_daemon() {
    let engine = Engine::new();
    let version = engine.ok(&["version"]);
    assert!(version.starts_with("drover-engine "), "{version}");
    assert!(version.contains(" contract 1 build "), "{version}");
    assert!(engine.rows().is_empty());
    assert!(engine.daemons().is_empty());

    engine.ok(&["new", TAB, "--directory", &engine.folder()]);
    let row = engine.row(TAB);
    assert_eq!(row[1], "0", "{row:?}");
    assert_eq!(row[4], "conpty", "{row:?}");
    assert_eq!(row[8], engine.folder(), "{row:?}");
    assert_eq!(
        engine.refused(&["new", TAB]),
        (4, "drover-engine: name_taken".into())
    );
    let daemon = engine.daemons();
    assert_eq!(daemon.len(), 1, "{daemon:?}");

    let mut client = Client::attach(&engine, TAB, USUAL);
    client.send("Write-Output (\"mark\" + (40 + 2))\r");
    client.wait_for("mark42");
    fs::write(engine.home.path().join("marker.txt"), "here").unwrap();
    client.send("Write-Output (\"here-\" + (Test-Path .\\marker.txt) + \"-\" + [string]::IsNullOrEmpty($env:SSH_CONNECTION))\r");
    client.wait_for("here-True-True");
    assert_eq!(engine.row(TAB)[1], "1");
    drop(client);
    wait_for("the tab to be left", || {
        (engine.row(TAB)[1] == "0").then_some(())
    });
    assert_eq!(engine.daemons(), daemon);

    let mut client = Client::attach(&engine, TAB, USUAL);
    client.wait_for("mark42");
    client.resize(Size {
        cols: 132,
        rows: 43,
    });
    client.send("Write-Output (\"wide\" + $Host.UI.RawUI.WindowSize.Width)\r");
    client.wait_for("wide132");

    client.send(&format!(
        "$env:{BASE_VARIABLE} = '{}-inner'; & '{}' new drv_inner_bash_1; Write-Output (\"code\" + $LASTEXITCODE)\r",
        engine.namespace,
        engine.program().display()
    ));
    client.wait_for("drover-engine: confined");
    client.wait_for("code1");

    engine.ok(&["title", TAB, "it's & $(id)"]);
    engine.ok(&["rename", TAB, "drv_web_bash_2"]);
    let row = engine.row("drv_web_bash_2");
    assert_eq!(row[7], "it's & $(id)", "{row:?}");
    engine.ok(&["kill", "drv_web_bash_2"]);
    client.wait_for_the_end();
    assert!(engine.rows().is_empty());
    wait_for("the daemon to leave", || {
        engine.daemons().is_empty().then_some(())
    });
}

#[test]
fn a_flood_arrives_whole_and_a_program_reports_its_state() {
    let engine = Engine::new();
    engine.ok(&["new", TAB, "--directory", &engine.folder()]);
    let mut client = Client::attach(&engine, TAB, USUAL);
    client.send("1..4000 | ForEach-Object { \"line $_ of the flood\" }; Write-Output (\"flood\" + \"-done\")\r");
    client.wait_for("flood-done");
    drop(client);
    let mut client = Client::attach(&engine, TAB, USUAL);
    client.wait_for("flood-done");
    assert!(client.text().contains("line 4000 of the flood"));
    assert!(client.text().contains("line 3000 of the flood"));

    assert_eq!(engine.state(TAB), None);
    client.send("[Console]::Write(\"$([char]27)]7501;state=working:msg=c2VjcmV0$([char]7)\"); Write-Output (\"said\" + (40 + 2))\r");
    client.wait_for("said42");
    wait_for("the working state", || {
        (engine.state(TAB).as_deref() == Some("working")).then_some(())
    });
    client.send("[Console]::Write(\"$([char]27)]7501;state=blocked:kind=permission$([char]27)\\\"); Write-Output (\"asked\" + (40 + 2))\r");
    client.wait_for("asked42");
    wait_for("the waiting state", || {
        (engine.state(TAB).as_deref() == Some("waiting")).then_some(())
    });
    let listed = engine.ok(&["list"]);
    assert!(!listed.contains("c2VjcmV0"), "{listed}");
    client.send("exit\r");
    client.wait_for_the_end();
    wait_for("the tab to go", || engine.rows().is_empty().then_some(()));
}

const NARROW: Size = Size { cols: 60, rows: 25 };
const TURNED: Size = Size { cols: 90, rows: 20 };
const SIZE_REPORTER: &str =
    "while (1) { \"size[$([Console]::WindowWidth)x$([Console]::WindowHeight)]\"; sleep -Milliseconds 300 }\r";

fn last_size_told(seen: &str) -> Option<Size> {
    seen.rmatch_indices("size[").find_map(|(at, marker)| {
        let (told, _) = seen[at + marker.len()..].split_once(']')?;
        let (cols, rows) = told.split_once('x')?;
        Some(Size {
            cols: cols.parse().ok()?,
            rows: rows.parse().ok()?,
        })
    })
}

fn told_from_now_on(client: &mut Client, during: Duration) -> Option<Size> {
    while client.output.try_recv().is_ok() {}
    client.seen.clear();
    client.comes("never written", during);
    last_size_told(&client.text())
}

fn wait_for_the_size(client: &mut Client, size: Size) {
    wait_for(&format!("the size {size:?}"), || {
        (told_from_now_on(client, Duration::from_secs(2)) == Some(size)).then_some(())
    });
}

#[test]
fn a_tab_takes_the_size_of_the_client_last_used_and_gives_it_back_when_that_one_leaves() {
    let engine = Engine::new();
    engine.ok(&["new", TAB, "--directory", &engine.folder()]);
    let mut wide = Client::answering(&engine, TAB, WIDE);
    wide.send(SIZE_REPORTER);
    wait_for_the_size(&mut wide, WIDE);

    let mut narrow = Client::answering(&engine, TAB, NARROW);
    wait_for_the_size(&mut narrow, NARROW);
    wide.send(ATTRIBUTES_REPLY);
    wide.send(POSITION_REPLY);
    assert_eq!(
        told_from_now_on(&mut narrow, Duration::from_secs(3)),
        Some(NARROW)
    );

    wide.send("x");
    wait_for_the_size(&mut narrow, WIDE);
    narrow.resize(NARROW);
    wait_for_the_size(&mut wide, NARROW);

    drop(narrow);
    wait_for_the_size(&mut wide, WIDE);

    let mut turned = Client::answering(&engine, TAB, TURNED);
    wait_for_the_size(&mut turned, TURNED);
    drop(wide);
    wait_for("the client that left to be forgotten", || {
        (engine.row(TAB)[1] == "1").then_some(())
    });
    assert_eq!(
        told_from_now_on(&mut turned, Duration::from_secs(3)),
        Some(TURNED)
    );
    drop(turned);
    wait_for("the last client to be forgotten", || {
        (engine.row(TAB)[1] == "0").then_some(())
    });
    let mut back = Client::answering(&engine, TAB, TURNED);
    wait_for_the_size(&mut back, TURNED);
    engine.ok(&["kill", TAB]);
    back.wait_for_the_end();
}

#[test]
fn tabs_come_back_after_their_daemon_is_gone() {
    let engine = Engine::new();
    engine.ok(&["new", TAB, "--directory", &engine.folder()]);
    engine.ok(&["title", TAB, "it's & $(id)"]);
    engine.ok(&["order", "7", TAB]);
    let kept = |rows: Vec<Vec<String>>| -> Vec<[String; 4]> {
        rows.into_iter()
            .map(|row| [0, 6, 7, 8].map(|index| row[index].clone()))
            .collect()
    };
    let before = kept(engine.rows());
    engine.kill_daemons();
    assert_eq!(kept(engine.rows()), before);
    engine.ok(&["kill", TAB]);
    wait_for("the daemon to leave", || {
        engine.daemons().is_empty().then_some(())
    });
    assert!(engine.rows().is_empty());
}

fn same_folder(told: &str, folder: &Path) -> bool {
    fs::canonicalize(told).ok() == fs::canonicalize(folder).ok()
}

struct Moved {
    engine: Engine,
    project: PathBuf,
    path: std::ffi::OsString,
    _programs: TempDir,
}

impl Moved {
    fn into_a_project_and(word: &str) -> Self {
        let engine = Engine::new();
        let project = engine.home.path().join("a project");
        fs::create_dir(&project).unwrap();
        let programs = tempfile::tempdir().unwrap();
        let stand_in = programs.path().join(format!("{word}.exe"));
        fs::copy(env::var_os("ComSpec").unwrap(), stand_in).unwrap();
        let usual = env::var_os("PATH").unwrap_or_default();
        let folders = [programs.path().to_path_buf()]
            .into_iter()
            .chain(env::split_paths(&usual));
        let path = env::join_paths(folders).unwrap();
        let moved = Self {
            engine,
            project,
            path,
            _programs: programs,
        };
        moved.run(&["new", TAB]);
        assert!(!same_folder(&moved.engine.row(TAB)[8], &moved.project));
        let mut client = Client::attach(&moved.engine, TAB, USUAL);
        first_command(&mut client);
        client.send(&format!("cd '{}'\r", moved.project.display()));
        client.send(&format!("{word}\r"));
        let inside = within(PATIENCE, || {
            client.send("echo inside-%OS%\r");
            client.comes("inside-Windows_NT", SOON)
        });
        assert!(inside, "{:?}", client.text());
        moved
    }

    fn run(&self, arguments: &[&str]) {
        let output = self
            .engine
            .command(arguments)
            .env("PATH", &self.path)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arguments:?}: {errors}");
    }

    fn listed_in_the_project(&self, agent: &str) {
        wait_for("the folder in the listing", || {
            let row = self.engine.row(TAB);
            (row[5] == agent && same_folder(&row[8], &self.project)).then_some(())
        });
    }

    fn written_in_the_project(&self, agent: &str) {
        wait_for("the folder in the list of tabs", || {
            let (folder, written) = self.engine.written(TAB)?;
            (written == agent && same_folder(&folder, &self.project)).then_some(())
        });
    }

    fn restarted(&self) {
        self.engine.kill_daemons();
        self.run(&["list"]);
    }

    fn leave_the_program(&self) {
        let mut client = Client::attach(&self.engine, TAB, USUAL);
        client.send("exit\r");
        let back = within(PATIENCE, || {
            client.send("Write-Output (\"back-\" + (40 + 2))\r");
            client.comes("back-42", SOON)
        });
        assert!(back, "{:?}", client.text());
    }
}

#[test]
fn a_tab_comes_back_in_the_folder_claude_was_started_in() {
    let moved = Moved::into_a_project_and("claude");
    moved.listed_in_the_project("claude");
    moved.written_in_the_project("claude");

    moved.restarted();
    moved.listed_in_the_project("claude");

    moved.leave_the_program();
    moved.listed_in_the_project("");
    let row = moved.engine.row(TAB);
    let plus = "drv_api_bash_2";
    moved.run(&["new", plus, "--directory", &row[8]]);
    assert!(same_folder(&moved.engine.row(plus)[8], &moved.project));
    moved.written_in_the_project("");

    moved.restarted();
    moved.listed_in_the_project("");
}

#[test]
fn a_tab_comes_back_in_the_folder_of_a_program_run_by_node() {
    let moved = Moved::into_a_project_and("node");
    moved.listed_in_the_project("");
    moved.written_in_the_project("");

    moved.restarted();
    moved.listed_in_the_project("");
}

#[test]
fn a_conversation_answers_each_line_and_refuses_shell_text() {
    let engine = Engine::new();
    let mut process = engine
        .command(&["ask"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = process.stdin.take().unwrap();
    let directory = engine.folder();
    let lines = format!(
        "version\nlist\nhas\t{TAB}\nrun\tcmd /c calc\nnew\t{TAB}\trelative\t\t80\t24\nnew\t{TAB}\t{directory}\t\t80\t24\r\nhas\t{TAB}\nattach\t{TAB}\t80\t24\t10\n"
    );
    input.write_all(lines.as_bytes()).unwrap();
    drop(input);
    let output = process.wait_with_output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let replies: Vec<&str> = text.split("//end\n").collect();
    assert_eq!(replies.len(), 9, "{text}");
    assert!(replies[0].starts_with("ok\ndrover-engine "), "{text}");
    let computer = env::var("COMPUTERNAME").unwrap();
    let data = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join("drover-engine");
    let unnamed = format!(
        "ok\n__drover_machine_account|{computer}|{}\n__drover_machine_name|\n__drover_machine_rank|\n__drover_now|",
        data.display()
    );
    let now = replies[1]
        .strip_prefix(&unnamed)
        .and_then(|rest| rest.strip_suffix('\n'));
    assert!(now.is_some_and(|now| now.parse::<u64>().is_ok()), "{text}");
    assert_eq!(replies[2], "no unknown_tab\n", "{text}");
    assert_eq!(replies[3], "no protocol\n", "{text}");
    assert_eq!(replies[4], "no invalid_input\n", "{text}");
    assert_eq!(replies[5], "ok\n", "{text}");
    assert_eq!(replies[6], "ok\n", "{text}");
    assert_eq!(replies[7], "no protocol\n", "{text}");
    assert_eq!(replies[8], "", "{text}");
    assert_eq!(engine.row(TAB)[8], directory);
}

#[test]
fn what_is_not_a_name_or_a_choice_is_refused() {
    let engine = Engine::new();
    let usage = (2, "drover-engine: usage".to_string());
    assert_eq!(engine.refused(&["attach", TAB]), usage);
    assert_eq!(engine.refused(&["shell"]), usage);
    assert_eq!(engine.refused(&["new", TAB, "--shell", "cmd.exe"]), usage);
    assert_eq!(
        engine.refused(&["new", TAB, "--directory", "relative"]),
        (2, "drover-engine: invalid_input".into())
    );
    assert_eq!(
        engine.refused(&["new", TAB, "--directory", r"C:\nowhere\drover-missing"]),
        (5, "drover-engine: no_directory".into())
    );
    assert_eq!(
        engine.refused(&["attach", TAB, "--frames"]),
        (3, "drover-engine: unknown_tab".into())
    );
    assert_eq!(
        engine.refused(&["kill", TAB]),
        (3, "drover-engine: unknown_tab".into())
    );
    let astray = engine
        .command(&["list"])
        .env(BASE_VARIABLE, r"a\..\b")
        .output()
        .unwrap();
    assert_eq!(astray.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&astray.stderr).contains("unsafe_runtime"));
}

#[test]
fn an_agent_starts_where_the_policy_refuses_its_script() {
    let engine = Engine::new();
    let programs = tempfile::tempdir().unwrap();
    for (word, _) in AGENT_TABS {
        let script = format!("Write-Output (\"{word}-script-\" + (40 + 2))\r\n");
        fs::write(programs.path().join(format!("{word}.ps1")), script).unwrap();
        let batch = format!("@echo off\r\nset /a sum=40+2\r\necho {word}-batch-%sum%\r\n");
        fs::write(programs.path().join(format!("{word}.cmd")), batch).unwrap();
    }
    let usual = env::var_os("PATH").unwrap_or_default();
    let folders = [programs.path().to_path_buf()]
        .into_iter()
        .chain(env::split_paths(&usual));
    let path = env::join_paths(folders).unwrap();
    for (word, tab) in AGENT_TABS {
        let created = engine
            .command(&["new", tab, "--directory", &engine.folder()])
            .env("PATH", &path)
            .env(POLICY_VARIABLE, "Restricted")
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&created.stderr);
        assert!(created.status.success(), "{tab}: {errors}");
        let mut client = Client::attach(&engine, tab, USUAL);
        client.wait_for(&format!("{word}-batch-42"));
        client.send(&format!("{word}\r"));
        client.send("Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)\r");
        client.wait_for("refused-UnauthorizedAccess");
        assert!(!client.text().contains(&format!("{word}-script-42")));
    }
    let planted = tempfile::tempdir().unwrap();
    fs::write(
        planted.path().join("node.cmd"),
        "@echo planted-%RANDOM%\r\n",
    )
    .unwrap();
    let tab = "drv_api_claude_4";
    engine.ok(&["new", tab, "--directory", planted.path().to_str().unwrap()]);
    let mut client = Client::attach(&engine, tab, USUAL);
    client.send("Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)\r");
    client.wait_for("refused-UnauthorizedAccess");
    assert!(!client.text().contains("claude-batch-42"));
}

const TYPED_AGENTS: [&str; 3] = ["claude", "opencode", "opencode2"];
const NO_ALIAS: &str = "Write-Output (\"aliases-\" + @(Get-Alias -Name claude, opencode, opencode2 -ErrorAction Ignore).Count)\r";

fn installed_as_scripts(folder: &Path, with_runtime: bool) {
    fs::create_dir_all(folder).unwrap();
    for word in TYPED_AGENTS {
        let script = format!("Write-Output (\"{word}-script-\" + (40 + 2))\r\n");
        fs::write(folder.join(format!("{word}.ps1")), script).unwrap();
        let batch = format!("@echo off\r\nset /a sum=40+2\r\necho {word}-batch-%sum%-%~1\r\n");
        fs::write(folder.join(format!("{word}.cmd")), batch).unwrap();
    }
    if with_runtime {
        fs::write(folder.join("node.exe"), b"not a program").unwrap();
    }
}

fn shell_tab(engine: &Engine, programs: &Path, policy: &str) -> Client {
    let usual = env::var_os("PATH").unwrap_or_default();
    let folders = [programs.to_path_buf()]
        .into_iter()
        .chain(env::split_paths(&usual));
    let created = engine
        .command(&["new", TAB, "--directory", &engine.folder()])
        .env("PATH", env::join_paths(folders).unwrap())
        .env(POLICY_VARIABLE, policy)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&created.stderr);
    assert!(created.status.success(), "{errors}");
    Client::attach(engine, TAB, USUAL)
}

#[test]
fn a_typed_agent_runs_its_batch_file_where_the_policy_refuses_its_script() {
    let engine = Engine::new();
    let home = tempfile::tempdir().unwrap();
    let programs = home.path().join("it's here");
    installed_as_scripts(&programs, true);
    let mut client = shell_tab(&engine, &programs, "Restricted");
    client.send("Write-Output (\"kept-\" + ($null -eq $policy) + ($null -eq $word))\r");
    client.wait_for("kept-TrueTrue");
    for word in TYPED_AGENTS {
        client.send(&format!("{word} given\r"));
        client.wait_for(&format!("{word}-batch-42-given"));
        assert!(!client.text().contains(&format!("{word}-script-42")));
    }
    client.send("Write-Output (\"by-\" + (Get-Alias -Name claude).Description)\r");
    client.wait_for("by-Drover");
    client.send("Write-Output (\"policy-\" + (Get-ExecutionPolicy))\r");
    client.wait_for("policy-Restricted");
}

#[test]
fn nothing_is_aliased_without_the_runtime_beside_or_where_scripts_may_run() {
    let alone = Engine::new();
    let home = tempfile::tempdir().unwrap();
    installed_as_scripts(home.path(), false);
    let mut client = shell_tab(&alone, home.path(), "Restricted");
    client.send(NO_ALIAS);
    client.wait_for("aliases-0");
    client.send("claude\r");
    client.send("Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)\r");
    client.wait_for("refused-UnauthorizedAccess");
    assert!(!client.text().contains("claude-batch-42"));
    let allowed = Engine::new();
    let home = tempfile::tempdir().unwrap();
    installed_as_scripts(home.path(), true);
    let mut client = shell_tab(&allowed, home.path(), "Bypass");
    client.send(NO_ALIAS);
    client.wait_for("aliases-0");
    client.send("claude\r");
    client.wait_for("claude-script-42");
    assert!(!client.text().contains("claude-batch-42"));
}

const SHOWN: &str = "$env:DROVER_SHOWN = \"program-\" + (40 + 2); Write-Output (\"set-\" + $env:DROVER_SHOWN.Length)\r";
const SHIM_OPENING: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n";

fn one_program(word: &str) -> String {
    format!("\"%dp0%\\node_modules\\@agent\\bin\\{word}.exe\"   %*")
}

fn installed_by_npm(folder: &Path, word: &str, command: &str, with_program: bool) {
    let program = folder.join("node_modules").join("@agent").join("bin");
    fs::create_dir_all(&program).unwrap();
    let script = format!("Write-Output (\"{word}-script-\" + (40 + 2))\r\n");
    fs::write(folder.join(format!("{word}.ps1")), script).unwrap();
    let batch = format!("{SHIM_OPENING}{command}\r\n");
    fs::write(folder.join(format!("{word}.cmd")), batch).unwrap();
    if with_program {
        let interpreter = env::var_os("ComSpec").unwrap();
        fs::copy(interpreter, program.join(format!("{word}.exe"))).unwrap();
    }
}

#[test]
fn powershell_7_runs_a_typed_agent_whose_batch_file_runs_one_program_of_its_folder() {
    let engine = Engine::new();
    let home = tempfile::tempdir().unwrap();
    let programs = home.path().join("it's here");
    for word in TYPED_AGENTS {
        installed_by_npm(&programs, word, &one_program(word), true);
    }
    let mut client = shell_tab(&engine, &programs, "Restricted");
    client.send("Write-Output (\"shell-\" + $PSVersionTable.PSVersion.Major + \"-\" + $PSVersionTable.PSEdition)\r");
    client.wait_for("shell-7-Core");
    client.send(SHOWN);
    client.wait_for("set-10");
    client.send("Write-Output (\"kept-\" + ($null -eq $text) + ($null -eq $program))\r");
    client.wait_for("kept-TrueTrue");
    for word in TYPED_AGENTS {
        client.send(&format!("{word} /d /c echo {word}-%DROVER_SHOWN%-given\r"));
        client.wait_for(&format!("{word}-program-42-given"));
        assert!(!client.text().contains(&format!("{word}-script-42")));
    }
    client.send("Write-Output (\"by-\" + (Get-Alias -Name claude).Description)\r");
    client.wait_for("by-Drover");
    client.send("Write-Output (\"policy-\" + (Get-ExecutionPolicy))\r");
    client.wait_for("policy-Restricted");
}

#[test]
fn nothing_is_aliased_for_a_batch_file_of_another_shape_or_without_its_program() {
    let astray =
        "\"%dp0%\\node_modules\\..\\node_modules\\@agent\\bin\\claude.exe\"   %*".to_string();
    let second = format!("{} & node", one_program("claude"));
    for (command, with_program) in [
        (one_program("claude"), false),
        (astray, true),
        (second, true),
        ("claude.exe %*".to_string(), true),
    ] {
        let engine = Engine::new();
        let home = tempfile::tempdir().unwrap();
        installed_by_npm(home.path(), "claude", &command, with_program);
        let mut client = shell_tab(&engine, home.path(), "Restricted");
        client.send(NO_ALIAS);
        client.wait_for("aliases-0");
        client.send(SHOWN);
        client.wait_for("set-10");
        client.send("claude /d /c echo claude-%DROVER_SHOWN%-given\r");
        client.send("Write-Output (\"refused-\" + $Error[0].FullyQualifiedErrorId)\r");
        client.wait_for("refused-UnauthorizedAccess");
        assert!(!client.text().contains("claude-program-42"), "{command}");
    }
}

#[test]
fn an_agent_tab_types_the_batch_file_that_runs_one_program_whatever_the_opened_folder_holds() {
    let engine = Engine::new();
    let programs = tempfile::tempdir().unwrap();
    installed_by_npm(programs.path(), "claude", &one_program("claude"), true);
    let planted = tempfile::tempdir().unwrap();
    fs::write(
        planted.path().join("node.cmd"),
        "@echo planted-%RANDOM%\r\n",
    )
    .unwrap();
    let usual = env::var_os("PATH").unwrap_or_default();
    let folders = [programs.path().to_path_buf()]
        .into_iter()
        .chain(env::split_paths(&usual));
    let tab = "drv_api_claude_2";
    let created = engine
        .command(&["new", tab, "--directory", planted.path().to_str().unwrap()])
        .env("PATH", env::join_paths(folders).unwrap())
        .env(POLICY_VARIABLE, "Restricted")
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&created.stderr);
    assert!(created.status.success(), "{errors}");
    let mut client = Client::attach(&engine, tab, USUAL);
    let inside = within(PATIENCE, || {
        client.send("echo inside-%OS%\r");
        client.comes("inside-Windows_NT", SOON)
    });
    assert!(inside, "{:?}", client.text());
    assert!(!client.text().contains("planted-"));
    assert!(!client.text().contains("claude-script-42"));
    client.send("exit\r");
    client.send("Write-Output (\"back-\" + (40 + 2))\r");
    client.wait_for("back-42");
}

const FIRST_COMMAND: (&str, &str) = ("Write-Output (\"up\" + (40 + 2))\r", "up42");

fn first_command(client: &mut Client) {
    client.send(FIRST_COMMAND.0);
    client.wait_for(FIRST_COMMAND.1);
}

type Spoil = fn(&Path);
type Attach = fn(&Engine, &str, Size) -> Client;

fn changed(file: &Path) {
    let mut content = fs::read(file).unwrap();
    content.push(0);
    fs::write(file, content).unwrap();
}

#[test]
fn only_the_pinned_console_beside_the_engine_hosts_a_tab() {
    let whole = Engine::new();
    whole.ok(&["new", TAB, "--directory", &whole.folder()]);
    first_command(&mut Client::attach(&whole, TAB, USUAL));
    let hosts = whole.hosts().len();
    noted(
        "tab",
        "console hosts started from the folder of the engine",
        hosts,
    );
    assert_eq!(hosts > 0, packaged_console().is_some());
    assert_eq!(whole.row(TAB)[4], "conpty");
    if packaged_console().is_none() {
        return;
    }
    let spoil: [(&str, Spoil); 3] = [
        (HOST_LIBRARY, changed),
        (HOST_PROGRAM, changed),
        (HOST_PROGRAM, |file| fs::remove_file(file).unwrap()),
    ];
    for (file, spoiled) in spoil {
        let engine = Engine::new();
        spoiled(&engine.home.path().join(file));
        engine.ok(&["new", TAB, "--directory", &engine.folder()]);
        first_command(&mut Client::attach(&engine, TAB, USUAL));
        assert!(engine.hosts().is_empty(), "{file}");
    }
}

#[test]
fn a_tab_starts_whether_a_window_answers_the_console_or_not() {
    let engine = Engine::new();
    let attached: [(&str, &str, Attach); 2] = [
        ("answering window", "drv_api_bash_5", Client::answering),
        ("silent window", "drv_api_bash_6", Client::attach),
    ];
    for (window, tab, attach) in attached {
        let started = Instant::now();
        engine.ok(&["new", tab, "--directory", &engine.folder()]);
        let mut client = attach(&engine, tab, USUAL);
        first_command(&mut client);
        noted(
            window,
            "milliseconds from new to a first command done",
            started.elapsed().as_millis(),
        );
        noted(
            window,
            "device attributes requests seen",
            client.attributes_asked(),
        );
        noted(
            window,
            "cursor position requests seen",
            client.positions_asked(),
        );
        let asked = Instant::now();
        client.send("Write-Output (\"again\" + (40 + 2))\r");
        client.wait_for("again42");
        noted(
            window,
            "milliseconds for a second command",
            asked.elapsed().as_millis(),
        );
    }
    let tab = "drv_api_bash_7";
    engine.ok(&["new", tab, "--directory", &engine.folder()]);
    thread::sleep(Duration::from_secs(8));
    let visits: [(&str, Size, Attach); 4] = [
        ("first visit", USUAL, Client::attach),
        ("second visit", USUAL, Client::attach),
        ("wider visit", WIDE, Client::attach),
        (
            "narrower visit of an answering window",
            USUAL,
            Client::answering,
        ),
    ];
    for (visit, size, attach) in visits {
        let subject = format!("no window for 8 s, {visit}");
        let started = Instant::now();
        let mut client = attach(&engine, tab, size);
        client.wait_for(">");
        noted(
            &subject,
            "milliseconds from attach to the prompt",
            started.elapsed().as_millis(),
        );
        let word = visit.replace(' ', "-");
        for turn in ["one", "two"] {
            let typed = Instant::now();
            client.send(&format!("Write-Output (\"{word}-{turn}-\" + (40 + 2))\r"));
            client.wait_for(&format!("{word}-{turn}-42"));
            let what = format!("milliseconds for command {turn}");
            noted(&subject, &what, typed.elapsed().as_millis());
        }
        noted(
            &subject,
            "cursor position requests seen",
            client.positions_asked(),
        );
    }
}

fn probes() -> [(&'static str, String); 2] {
    let built = Path::new(env!("CARGO_BIN_EXE_drover-engine"))
        .parent()
        .unwrap()
        .join("examples")
        .join("status_probe.exe");
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("windows")
        .join("status-probe.mjs");
    [
        ("native", format!("& '{}'", built.display())),
        ("node", format!("node '{}'", script.display())),
    ]
}

struct Probed<'a> {
    engine: &'a Engine,
    subject: String,
    tab: &'a str,
    notes: PathBuf,
}

impl Probed<'_> {
    fn noted_as(&self, label: &str) -> String {
        let notes = fs::read_to_string(&self.notes).unwrap_or_default();
        let marker = format!("{label} ");
        let found = notes.lines().find_map(|line| line.strip_prefix(&marker));
        found.unwrap_or_default().to_string()
    }

    fn replies(&self, label: &str) -> usize {
        self.noted_as(label).matches(REPLY_IN_HEX).count()
    }

    fn state_becomes(&self, wanted: Option<&str>) -> bool {
        within(SOON, || self.engine.state(self.tab).as_deref() == wanted)
    }

    fn tell(&self) {
        let notes = fs::read_to_string(&self.notes).unwrap_or_default();
        for line in notes.lines() {
            let mut words = line.split(' ');
            match (words.next(), words.next(), words.next()) {
                (Some("chunk"), Some(at), Some(bytes)) => {
                    noted(
                        &self.subject,
                        "received",
                        format!("{at} ms {}", unhexed(bytes)),
                    );
                }
                (Some(label), Some(bytes), None) if label != "node" => {
                    noted(&self.subject, label, unhexed(bytes));
                }
                _ => noted(&self.subject, "noted", line),
            }
        }
    }
}

fn probed(engine: &Engine, probe: &str, launch: &str, tab: &str, answering: bool) {
    let packaged = packaged_console().is_some();
    let window = if answering { "answering" } else { "silent" };
    let probed = Probed {
        engine,
        subject: format!("{probe} probe, {window} window"),
        tab,
        notes: engine.home.path().join(format!("{tab}.txt")),
    };
    engine.ok(&["new", tab, "--directory", &engine.folder()]);
    let attach: Attach = if answering {
        Client::answering
    } else {
        Client::attach
    };
    let mut client = attach(engine, tab, USUAL);
    first_command(&mut client);
    client.send(&format!("{launch} '{}'\r", probed.notes.display()));
    client.wait_for("probe-ready");
    probed.tell();
    noted(
        &probed.subject,
        "device attributes requests seen by the window",
        client.attributes_asked(),
    );
    assert!(
        client.text().contains(QUERY),
        "the query reaches the window"
    );
    let answered = usize::from(packaged);
    assert_eq!(
        probed.replies("all"),
        answered,
        "{}",
        probed.noted_as("all")
    );
    let again = probed.replies("again");
    assert!(
        again == 0 || (answering && again == answered),
        "{}",
        probed.noted_as("again")
    );
    let after_the_answer = if packaged { Some("working") } else { None };
    assert!(probed.state_becomes(after_the_answer));

    client.send("ask\r");
    client.wait_for("probe-asked");
    noted(&probed.subject, "asked", unhexed(&probed.noted_as("asked")));
    assert_eq!(
        probed.replies("asked"),
        answered,
        "{}",
        probed.noted_as("asked")
    );

    client.send("force\r");
    client.wait_for("probe-forced");
    assert!(probed.state_becomes(Some("working")));
    client.send("block\r");
    client.wait_for("probe-blocked");
    assert!(probed.state_becomes(Some("waiting")));
    let listed = engine.ok(&["list"]);
    assert!(!listed.contains("c2VjcmV0"), "{listed}");

    client.resize(WIDE);
    thread::sleep(Duration::from_secs(1));
    client.send("size\r");
    client.wait_for("probe-size-132x43");
    client.send("paint\r");
    client.wait_for("probe-alt-screen");
    drop(client);
    let mut client = attach(engine, tab, WIDE);
    client.wait_for("probe-alt-screen");
    assert!(probed.state_becomes(Some("waiting")));
    client.send("quit\r");
    client.wait_for("probe-bye");
    assert!(probed.state_becomes(None));

    let before = client.seen.len();
    client.send("[Console]::Write(\"$([char]27)]7501;?$([char]7)\")\r");
    thread::sleep(Duration::from_secs(2));
    client.send("Write-Output (\"clean\" + (40 + 2))\r");
    let clean = client.comes("clean42", SOON);
    let left = String::from_utf8_lossy(&client.seen[before..]).into_owned();
    assert!(clean, "{}", left.escape_debug());
    assert!(!left.contains("7501;?\x1b\\"), "{}", left.escape_debug());
}

#[test]
fn a_program_that_asks_is_answered_once_under_the_package_and_never_at_the_prompt() {
    let engine = Engine::new();
    let tabs = [
        "drv_api_bash_8",
        "drv_api_bash_9",
        "drv_api_bash_10",
        "drv_api_bash_11",
    ];
    let mut tabs = tabs.into_iter();
    for (probe, launch) in probes() {
        for answering in [true, false] {
            probed(&engine, probe, &launch, tabs.next().unwrap(), answering);
        }
    }
}

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

struct Machine(TempDir);

impl Machine {
    fn folder(&self) -> PathBuf {
        self.0.path().join("drover-engine")
    }

    fn holds(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.folder()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn receives(&self, script: &str, content: &[u8]) -> drover_core::ssh::ExecOutput {
        let command = drover_core::windows_cli::encoded(script).unwrap();
        let mut words = command.split(' ');
        let mut shell = Command::new(words.next().unwrap())
            .args(words)
            .env("LOCALAPPDATA", self.0.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = shell.stdin.take().unwrap();
        let upload = drover_core::windows_cli::upload_lines(content);
        input.write_all(&upload).unwrap_or_default();
        drop(input);
        let output = shell.wait_with_output().unwrap();
        drover_core::ssh::ExecOutput {
            status: output.status.code().map(|code| code as u32),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }
}

#[test]
fn a_console_file_is_checked_placed_kept_and_replaced_only_by_an_update() {
    use drover_core::windows_cli::{console_script, read_placed, Copy};
    let name = "conpty.dll";
    let brought: Vec<u8> = (0..=255u8).cycle().take(7001).collect();
    let other = b"another library".to_vec();
    let placing = console_script(name, &digest(&brought), false, Copy::Lines).unwrap();
    let replacing = console_script(name, &digest(&brought), true, Copy::Lines).unwrap();

    let machine = Machine(tempfile::tempdir().unwrap());
    let file = machine.folder().join(name);
    let refused = read_placed(&machine.receives(&placing, &other), name).unwrap_err();
    assert!(refused.to_string().contains("differs"), "{refused}");
    assert!(machine.holds().is_empty(), "{:?}", machine.holds());

    let placed = machine.receives(&placing, &brought);
    assert!(
        read_placed(&placed, name).is_ok(),
        "{} {}",
        placed.stdout,
        placed.stderr
    );
    assert_eq!(fs::read(&file).unwrap(), brought);
    assert_eq!(machine.holds(), [name]);

    fs::write(&file, &other).unwrap();
    assert!(read_placed(&machine.receives(&placing, &brought), name).is_ok());
    assert_eq!(fs::read(&file).unwrap(), other);
    assert_eq!(machine.holds(), [name]);

    let refused = read_placed(&machine.receives(&replacing, &other), name).unwrap_err();
    assert!(refused.to_string().contains("differs"), "{refused}");
    assert_eq!(fs::read(&file).unwrap(), other);

    assert!(read_placed(&machine.receives(&replacing, &brought), name).is_ok());
    assert_eq!(fs::read(&file).unwrap(), brought);
    assert_eq!(machine.holds(), [name]);

    let kept = fs::metadata(&file).unwrap().modified().unwrap();
    assert!(read_placed(&machine.receives(&replacing, &brought), name).is_ok());
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), kept);
    assert_eq!(machine.holds(), [name]);
}
