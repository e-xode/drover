use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::hash::{base64, encoded_script, escape, sha256, tar_archive};
use crate::noise::{Noise, Verifier};
use crate::report::Line;
use crate::{handshake, osc};

const FOLDER: &str = "drover-proof";
const BACKSLASH_PREFIX: &str = r"AppData\Local\drover-proof\";
const SLASH_PREFIX: &str = "AppData/Local/drover-proof/";
const STREAM_SIZE: u64 = 100 * 1024 * 1024;
const SHELL_KEY: &str = r"HKLM\SOFTWARE\OpenSSH";

struct Server {
    label: String,
    port: String,
    version: String,
}

struct Kept {
    port: String,
    user: String,
    name: String,
    pid: String,
    tab_pid: String,
    context: String,
    since: Instant,
}

struct Outcome {
    code: Option<i32>,
    out: Vec<u8>,
    err: Vec<u8>,
    elapsed: Duration,
    timed_out: bool,
}

impl Outcome {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).trim().to_string()
    }

    fn describe(&self) -> String {
        format!(
            "exit {}{}, output \"{}\", errors \"{}\"",
            self.code
                .map(|code| code.to_string())
                .unwrap_or_else(|| "none".to_string()),
            if self.timed_out {
                " (stopped at the time limit)"
            } else {
                ""
            },
            escape(self.text().as_bytes(), 200),
            escape(String::from_utf8_lossy(&self.err).trim().as_bytes(), 300)
        )
    }
}

#[derive(Default)]
struct Driver {
    runner: String,
    ssh: String,
    key: String,
    known_hosts: String,
    admin: String,
    standard: String,
    binary: String,
    summary: String,
    servers: Vec<Server>,
    shells: Vec<(String, String)>,
    results: Vec<String>,
    failures: usize,
    kept: Vec<Kept>,
    installed: Vec<String>,
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            if let Err(error) = pipe.read_to_end(&mut bytes) {
                eprintln!("output not read to its end: {error}");
            }
        }
        bytes
    })
}

fn wait(child: &mut Child, started: Instant, limit: Duration) -> (Option<i32>, bool) {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false),
            Ok(None) => {}
            Err(error) => {
                eprintln!("process state unknown: {error}");
                return (None, false);
            }
        }
        if started.elapsed() > limit {
            if let Err(error) = child.kill() {
                eprintln!("process not stopped: {error}");
            }
            let _ = child.wait();
            return (None, true);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn run(mut command: Command, input: Stdio, limit: Duration) -> Outcome {
    command
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Outcome {
                code: None,
                out: Vec::new(),
                err: format!("not started: {error}").into_bytes(),
                elapsed: Duration::ZERO,
                timed_out: false,
            }
        }
    };
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let (code, timed_out) = wait(&mut child, started, limit);
    let elapsed = started.elapsed();
    Outcome {
        code,
        out: out.join().unwrap_or_default(),
        err: err.join().unwrap_or_default(),
        elapsed,
        timed_out,
    }
}

fn run_fed(mut command: Command, bytes: Vec<u8>, limit: Duration) -> Outcome {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Outcome {
                code: None,
                out: Vec::new(),
                err: format!("not started: {error}").into_bytes(),
                elapsed: Duration::ZERO,
                timed_out: false,
            }
        }
    };
    let feeder = child.stdin.take().map(|mut pipe| {
        thread::spawn(move || {
            if let Err(error) = pipe.write_all(&bytes) {
                eprintln!("input not written to its end: {error}");
            }
        })
    });
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let (code, timed_out) = wait(&mut child, started, limit);
    let elapsed = started.elapsed();
    if let Some(feeder) = feeder {
        let _ = feeder.join();
    }
    Outcome {
        code,
        out: out.join().unwrap_or_default(),
        err: err.join().unwrap_or_default(),
        elapsed,
        timed_out,
    }
}

fn field(text: &str, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    text.split_whitespace()
        .find_map(|word| word.strip_prefix(&prefix))
        .map(str::to_string)
}

fn running(pid: &str, image: &str) -> bool {
    let mut command = Command::new("tasklist.exe");
    command.args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]);
    let listing = run(command, Stdio::null(), Duration::from_secs(30))
        .text()
        .to_lowercase();
    listing.contains(&format!("\"{pid}\"")) && listing.contains(image)
}

fn set_default_shell(path: &str) -> bool {
    let mut command = Command::new("reg.exe");
    if path.is_empty() {
        command.args(["delete", SHELL_KEY, "/v", "DefaultShell", "/f"]);
        run(command, Stdio::null(), Duration::from_secs(30));
        return true;
    }
    command.args([
        "add",
        SHELL_KEY,
        "/v",
        "DefaultShell",
        "/t",
        "REG_SZ",
        "/d",
        path,
        "/f",
    ]);
    run(command, Stdio::null(), Duration::from_secs(30)).code == Some(0)
}

pub fn keygen(tool: &str, path: &str) -> i32 {
    let mut command = Command::new(tool);
    command.args([
        "-q",
        "-t",
        "ed25519",
        "-N",
        "",
        "-C",
        "drover-proof",
        "-f",
        path,
    ]);
    let outcome = run(command, Stdio::null(), Duration::from_secs(60));
    if outcome.code == Some(0) {
        return 0;
    }
    eprintln!("key not generated: exit {:?}", outcome.code);
    1
}

impl Driver {
    fn verdict(&mut self, id: &str, context: &str, pass: bool, text: &str) {
        let word = if pass { "PASS" } else { "FAIL" };
        println!("PROOF {id} [{}] [{context}] {word}: {text}", self.runner);
        self.results.push(format!(
            "| {id} | {context} | {word} | {} |",
            text.replace('|', "/")
        ));
        self.failures += usize::from(!pass);
    }

    fn control(&mut self, id: &str, context: &str, predicted: bool, text: &str) {
        let word = if predicted {
            "AS PREDICTED"
        } else {
            "NOT AS PREDICTED"
        };
        println!("CONTROL {id} [{}] [{context}] {word}: {text}", self.runner);
        self.results.push(format!(
            "| {id} (control) | {context} | {word} | {} |",
            text.replace('|', "/")
        ));
    }

    fn note(&self, context: &str, text: &str) {
        println!("  note [{}] [{context}] {text}", self.runner);
    }

    fn relay(&mut self, context: &str, lines: Vec<Line>) {
        for line in lines {
            match line {
                Line::Verdict { id, pass, text } => self.verdict(&id, context, pass, &text),
                Line::Note(text) => self.note(context, &text),
            }
        }
    }

    fn relay_text(&mut self, ids: &[&str], context: &str, outcome: &Outcome) {
        let lines: Vec<Line> = outcome.text().lines().filter_map(Line::decode).collect();
        let verdicts = lines
            .iter()
            .filter(|line| matches!(line, Line::Verdict { .. }))
            .count();
        if verdicts == 0 {
            for id in ids {
                self.verdict(
                    id,
                    context,
                    false,
                    &format!("no result came back: {}", outcome.describe()),
                );
            }
        }
        self.relay(context, lines);
    }

    fn ssh(&self, port: &str, user: &str, remote: &str) -> Command {
        let mut command = Command::new(&self.ssh);
        command.args(["-p", port, "-i", &self.key, "-T"]);
        for option in [
            "BatchMode=yes",
            "IdentitiesOnly=yes",
            "StrictHostKeyChecking=yes",
            "LogLevel=ERROR",
            "ConnectTimeout=20",
            &format!("UserKnownHostsFile={}", self.known_hosts),
        ] {
            command.args(["-o", option]);
        }
        command.arg(format!("{user}@127.0.0.1")).arg(remote);
        command
    }

    fn remote(&self, port: &str, user: &str, remote: &str, seconds: u64) -> Outcome {
        run(
            self.ssh(port, user, remote),
            Stdio::null(),
            Duration::from_secs(seconds),
        )
    }

    fn proof(&self, port: &str, user: &str, arguments: &str, seconds: u64) -> Outcome {
        self.remote(
            port,
            user,
            &format!("{BACKSLASH_PREFIX}proof.exe {arguments}"),
            seconds,
        )
    }

    fn upload(&self, port: &str, user: &str, target: &str) -> (bool, String) {
        let bytes = match fs::read(&self.binary) {
            Ok(bytes) => bytes,
            Err(error) => {
                return (
                    false,
                    format!("{} not readable on the runner: {error}", self.binary),
                )
            }
        };
        let wanted = sha256(&bytes);
        let copies = [(
            "until the end of its input",
            "",
            "$i.CopyTo($o)".to_string(),
        )];
        let mut failures = Vec::new();
        for (way, option, copy) in copies {
            let script = format!(
                "$ErrorActionPreference='Stop';$d=Join-Path $env:LOCALAPPDATA '{FOLDER}';[void][IO.Directory]::CreateDirectory($d);$t=Join-Path $d '{target}.part';$i=[Console]::OpenStandardInput();$o=[IO.File]::Create($t);{copy};$o.Close();$h=(Get-FileHash -Algorithm SHA256 -LiteralPath $t).Hash.ToLower();Move-Item -Force -LiteralPath $t -Destination (Join-Path $d '{target}');[Console]::Out.Write('uploaded '+$h)"
            );
            let remote = format!(
                "powershell -NoProfile -NonInteractive{option} -EncodedCommand {}",
                encoded_script(&script)
            );
            let outcome = run_fed(
                self.ssh(port, user, &remote),
                bytes.clone(),
                Duration::from_secs(25),
            );
            if outcome.text().contains(&format!("uploaded {wanted}")) {
                let text = format!(
                    "{} bytes piped to an encoded script of {} characters that reads {way} arrived with SHA-256 {}... in {} ms{}",
                    bytes.len(),
                    remote.len(),
                    &wanted[..16],
                    outcome.elapsed.as_millis(),
                    if failures.is_empty() { String::new() } else { format!("; before that: {}", failures.join("; ")) }
                );
                return (true, text);
            }
            let errors = String::from_utf8_lossy(&outcome.err).replace("_x000D__x000A_", " ");
            let tail: String = errors
                .chars()
                .rev()
                .take(500)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            failures.push(format!(
                "reading {way}: exit {:?}{}, output \"{}\", end of the errors \"{}\"",
                outcome.code,
                if outcome.timed_out {
                    " (stopped at the time limit)"
                } else {
                    ""
                },
                escape(outcome.text().as_bytes(), 120),
                escape(tail.as_bytes(), 600)
            ));
        }
        (
            false,
            format!(
                "wanted SHA-256 {}...; {}",
                &wanted[..16],
                failures.join("; ")
            ),
        )
    }

    fn digest_matches(
        &self,
        port: &str,
        user: &str,
        prefix: &str,
        file: &str,
        wanted: &str,
    ) -> (bool, String) {
        let seen = self.remote(
            port,
            user,
            &format!("{prefix}proof.exe digest {SLASH_PREFIX}{file}"),
            60,
        );
        (
            seen.text().contains(&format!("digest {wanted}")),
            seen.describe(),
        )
    }

    fn other_uploads(
        &mut self,
        port: &str,
        user: &str,
        context: &str,
        prefix: &str,
        tag: &str,
        with_sftp: bool,
    ) {
        let bytes = match fs::read(&self.binary) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("{} not readable on the runner: {error}", self.binary);
                return;
            }
        };
        let wanted = sha256(&bytes);

        let text_file = format!("text-{tag}.bin");
        let script = format!(
            "$ErrorActionPreference='Stop';$d=Join-Path $env:LOCALAPPDATA '{FOLDER}';[void][IO.Directory]::CreateDirectory($d);$t=Join-Path $d '{text_file}';[IO.File]::WriteAllBytes($t,[Convert]::FromBase64String((@($input) -join '')));$h=(Get-FileHash -Algorithm SHA256 -LiteralPath $t).Hash.ToLower();[Console]::Out.Write('uploaded '+$h)"
        );
        let remote = format!(
            "powershell -NoProfile -NonInteractive -EncodedCommand {}",
            encoded_script(&script)
        );
        let lines: Vec<String> = base64(&bytes)
            .as_bytes()
            .chunks(76)
            .map(|line| String::from_utf8_lossy(line).to_string())
            .collect();
        let outcome = run_fed(
            self.ssh(port, user, &remote),
            (lines.join("\r\n") + "\r\n").into_bytes(),
            Duration::from_secs(90),
        );
        let pass = outcome.text().contains(&format!("uploaded {wanted}"));
        self.verdict(
            "0.6 other way: base64 text read by the encoded script",
            context,
            pass,
            &if pass {
                format!(
                    "{} bytes arrived with the right SHA-256 in {} ms",
                    bytes.len(),
                    outcome.elapsed.as_millis()
                )
            } else {
                outcome.describe()
            },
        );

        let archive_file = format!("archive-{tag}.bin");
        let archive = tar_archive(&format!("{SLASH_PREFIX}{archive_file}"), &bytes);
        let outcome = run_fed(
            self.ssh(port, user, "tar -xf -"),
            archive,
            Duration::from_secs(90),
        );
        let (pass, seen) = self.digest_matches(port, user, prefix, &archive_file, &wanted);
        self.verdict(
            "0.6 other way: tar archive on the input of the system's tar",
            context,
            pass,
            &if pass {
                format!(
                    "{} bytes arrived with the right SHA-256 in {} ms",
                    bytes.len(),
                    outcome.elapsed.as_millis()
                )
            } else {
                format!("tar: {}; digest: {seen}", outcome.describe())
            },
        );

        if !with_sftp {
            return;
        }
        let transfer_file = format!("transfer-{tag}.bin");
        let batch = std::env::temp_dir().join(format!("drover-proof-{tag}.sftp"));
        let order = format!(
            "put \"{}\" {SLASH_PREFIX}{transfer_file}\n",
            self.binary.replace('\\', "/")
        );
        if let Err(error) = fs::write(&batch, order) {
            eprintln!("transfer order not written: {error}");
            return;
        }
        let mut command = Command::new(Path::new(&self.ssh).with_file_name("sftp.exe"));
        command
            .args(["-P", port, "-i", &self.key, "-b"])
            .arg(&batch);
        for option in [
            "BatchMode=yes",
            "IdentitiesOnly=yes",
            "StrictHostKeyChecking=yes",
            "LogLevel=ERROR",
        ] {
            command.args(["-o", option]);
        }
        command.args(["-o", &format!("UserKnownHostsFile={}", self.known_hosts)]);
        command.arg(format!("{user}@127.0.0.1"));
        let outcome = run(command, Stdio::null(), Duration::from_secs(90));
        let (pass, seen) = self.digest_matches(port, user, prefix, &transfer_file, &wanted);
        self.verdict(
            "0.6 other way: SFTP",
            context,
            pass,
            &if pass {
                format!(
                    "{} bytes arrived with the right SHA-256 in {} ms",
                    bytes.len(),
                    outcome.elapsed.as_millis()
                )
            } else {
                format!("sftp: {}; digest: {seen}", outcome.describe())
            },
        );
    }

    fn place_by_hand(&self, user: &str) -> bool {
        let folder = format!(r"C:\Users\{user}\AppData\Local\{FOLDER}");
        match fs::create_dir_all(&folder)
            .and_then(|_| fs::copy(&self.binary, Path::new(&folder).join("proof.exe")))
        {
            Ok(_) => true,
            Err(error) => {
                eprintln!("proof program not copied for {user}: {error}");
                false
            }
        }
    }

    fn install(&mut self, server: &Server, user: &str, context: &str) -> bool {
        let first = !self.installed.iter().any(|known| known == user);
        let target = if first {
            "proof.exe".to_string()
        } else {
            format!("upload-{}.bin", server.label)
        };
        let (pass, text) = self.upload(&server.port, user, &target);
        self.verdict(
            "0.6 binary through an encoded script",
            &format!("{context}, shell cmd"),
            pass,
            &text,
        );
        if first {
            if !pass && !self.place_by_hand(user) {
                return false;
            }
            if !pass {
                self.note(
                    context,
                    "the proof program was copied by the runner's administrator instead",
                );
            }
            self.installed.push(user.to_string());
        }
        let tag = format!("{}-{user}", server.label);
        self.other_uploads(
            &server.port,
            user,
            &format!("{context}, shell cmd"),
            BACKSLASH_PREFIX,
            &tag,
            true,
        );
        true
    }

    fn baseline(&self, server: &Server, user: &str) -> Duration {
        self.proof(&server.port, user, "noop", 60);
        self.proof(&server.port, user, "noop", 60).elapsed
    }

    fn session(&mut self, server: &Server, role: &str, user: &str) {
        let context = format!("sshd {} {}, {role}", server.label, server.version);
        let port = server.port.clone();
        let daemon_id = "0.1 daemon outlives the connection";
        let session_id = "0.1 session outlives the connection";
        let prompt_id = "0.2 command ends while the daemon lives";
        if !self.install(server, user, &context) {
            for id in [daemon_id, session_id, prompt_id] {
                self.verdict(
                    id,
                    &context,
                    false,
                    "not run: the proof program could not be placed",
                );
            }
            return;
        }
        let place = self.proof(&port, user, "whereami", 60);
        let label = self.remote(&port, user, "whoami /groups /fo csv /nh", 60);
        let integrity = label
            .text()
            .lines()
            .find(|line| line.contains("Mandatory Label"))
            .and_then(|line| line.split('"').nth(1))
            .unwrap_or("unknown")
            .to_string();
        self.note(
            &context,
            &format!(
                "a command run over SSH has: {}; integrity: {integrity}",
                place.text()
            ),
        );
        let baseline = self.baseline(server, user);

        let name = format!("{user}-{}-kept", server.label);
        let spawned = self.proof(&port, user, &format!("spawn {name} breakaway"), 60);
        let pid = field(&spawned.text(), "spawned");
        let prompt = pid.is_some()
            && !spawned.timed_out
            && spawned.elapsed < baseline + Duration::from_secs(5);
        self.verdict(
            prompt_id,
            &context,
            prompt,
            &format!(
                "the SSH command that started the daemon ended after {} ms (a command that starts nothing: {} ms); {}",
                spawned.elapsed.as_millis(),
                baseline.as_millis(),
                spawned.describe()
            ),
        );
        let Some(pid) = pid else {
            let text = format!(
                "the daemon did not start with breakaway: {}",
                spawned.describe()
            );
            self.verdict(daemon_id, &context, false, &text);
            self.verdict(session_id, &context, false, "not run: no daemon");
            self.other_routes(server, user, &context, baseline);
            return;
        };
        let before = self
            .proof(&port, user, &format!("ask {name} status"), 60)
            .text();
        let typed_before = self
            .proof(&port, user, &format!("ask {name} tab 111"), 60)
            .text();
        thread::sleep(Duration::from_secs(6));
        let seen_alive = running(&pid, "proof.exe");
        let after = self
            .proof(&port, user, &format!("ask {name} status"), 60)
            .text();
        let typed_after = self
            .proof(&port, user, &format!("ask {name} tab 222"), 60)
            .text();

        let same = field(&before, "pid").as_deref() == Some(&pid)
            && field(&after, "pid").as_deref() == Some(&pid);
        self.verdict(
            daemon_id,
            &context,
            same && seen_alive,
            &format!(
                "started as process {pid}; a second connection found \"{before}\"; 6 s after every connection closed the runner's process list {} it and a new connection found \"{after}\"",
                if seen_alive { "still shows" } else { "no longer shows" }
            ),
        );
        let tab_pid = field(&before, "tab_pid").unwrap_or_default();
        let tab_same = !tab_pid.is_empty()
            && tab_pid != "none"
            && field(&after, "tab_pid").as_deref() == Some(&tab_pid);
        let tab_listed = tab_same && running(&tab_pid, "cmd.exe");
        let typed = field(&typed_before, "tab_ok").as_deref() == Some("true")
            && field(&typed_after, "tab_ok").as_deref() == Some("true");
        self.verdict(
            session_id,
            &context,
            tab_same && tab_listed && typed,
            &format!(
                "the shell under the daemon's pseudoconsole computed a sum typed into it before (\"{typed_before}\") and after (\"{typed_after}\") the disconnection, same shell process: {tab_same}, in the process list: {tab_listed}"
            ),
        );
        self.kept.push(Kept {
            port: port.clone(),
            user: user.to_string(),
            name: name.clone(),
            pid,
            tab_pid,
            context: context.clone(),
            since: Instant::now(),
        });

        self.other_routes(server, user, &context, baseline);

        let inside = format!("{context}, inside the daemon after disconnection");
        let signals = self.proof(&port, user, &format!("ask {name} osc"), 150);
        self.relay_text(
            &["0.3 program to engine", "0.3 engine to program"],
            &inside,
            &signals,
        );
        let start = self.proof(&port, user, &format!("ask {name} handshake"), 90);
        self.relay_text(&["0.4 start handshake"], &inside, &start);
    }

    fn other_routes(&mut self, server: &Server, user: &str, context: &str, baseline: Duration) {
        let port = server.port.clone();

        let plain = format!("{user}-{}-plain", server.label);
        let spawned = self.proof(&port, user, &format!("spawn {plain} plain"), 60);
        thread::sleep(Duration::from_secs(3));
        let later = self
            .proof(&port, user, &format!("ask {plain} status"), 60)
            .text();
        let died = later.contains("absent");
        self.control(
            "0.1 without breakaway",
            context,
            died,
            &format!(
                "started with \"{}\"; 3 s after the connection closed a new connection found \"{later}\"",
                escape(spawned.text().as_bytes(), 200)
            ),
        );
        if !died {
            self.proof(&port, user, &format!("ask {plain} stop"), 60);
        }

        let held = format!("{user}-{}-held", server.label);
        let spawned = self.proof(&port, user, &format!("spawn {held} inherit"), 25);
        let hung = spawned.timed_out || spawned.elapsed > baseline + Duration::from_secs(5);
        self.control(
            "0.2 with inherited handles",
            context,
            hung,
            &format!(
                "the SSH command {} after {} ms",
                if spawned.timed_out {
                    "was still open and was stopped"
                } else {
                    "ended"
                },
                spawned.elapsed.as_millis()
            ),
        );
        self.proof(&port, user, &format!("ask {held} stop"), 60);

        let managed = format!("{user}-{}-wmi", server.label);
        let script = format!(
            "$p=Join-Path $env:LOCALAPPDATA '{FOLDER}\\proof.exe';$r=Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{CommandLine=('\"'+$p+'\" daemon {managed}')}};[Console]::Out.Write('return='+$r.ReturnValue+' created='+$r.ProcessId)"
        );
        let created = self.remote(
            &port,
            user,
            &format!(
                "powershell -NoProfile -NonInteractive -EncodedCommand {}",
                encoded_script(&script)
            ),
            90,
        );
        thread::sleep(Duration::from_secs(3));
        let later = self
            .proof(&port, user, &format!("ask {managed} status"), 60)
            .text();
        let survived = field(&later, "pid").is_some()
            && field(&later, "pid") == field(&created.text(), "created");
        println!(
            "INFO fallback through Win32_Process.Create [{}] [{context}] {}: {}; 3 s after the connection closed: \"{later}\"",
            self.runner,
            if survived { "WORKS" } else { "DOES NOT WORK" },
            created.describe()
        );
        self.results.push(format!(
            "| 0.1 fallback Win32_Process.Create (information) | {context} | {} | \"{}\" then \"{later}\" |",
            if survived { "WORKS" } else { "DOES NOT WORK" },
            escape(created.text().as_bytes(), 120)
        ));
        if field(&later, "pid").is_some() {
            self.proof(&port, user, &format!("ask {managed} stop"), 60);
        }
    }

    fn stream(&self, port: &str, user: &str, prefix: &str, mode: &str) -> (bool, String) {
        let arguments = if mode == "echo" {
            mode.to_string()
        } else {
            format!("{mode} {STREAM_SIZE}")
        };
        let mut command = self.ssh(port, user, &format!("{prefix}proof.exe {arguments}"));
        let feeds = mode != "source";
        command
            .stdin(if feeds { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = Instant::now();
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => return (false, format!("{mode}: ssh not started: {error}")),
        };
        let writer = child.stdin.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut noise = Noise::new();
                let mut buffer = vec![0u8; 65536];
                let mut left = STREAM_SIZE;
                while left > 0 {
                    let count = left.min(buffer.len() as u64) as usize;
                    noise.fill(&mut buffer[..count]);
                    if pipe.write_all(&buffer[..count]).is_err() {
                        break;
                    }
                    left -= count as u64;
                }
                STREAM_SIZE - left
            })
        });
        let verify = mode != "sink";
        let mut output = child.stdout.take();
        let reader = thread::spawn(move || {
            let mut check = Verifier::new();
            let mut text = Vec::new();
            let mut buffer = vec![0u8; 65536];
            while let Some(pipe) = output.as_mut() {
                match pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) if verify => check.feed(&buffer[..count]),
                    Ok(count) => {
                        if text.len() < 4096 {
                            text.extend_from_slice(&buffer[..count]);
                        }
                    }
                }
            }
            (check, text)
        });
        let errors = drain(child.stderr.take());
        let (code, timed_out) = wait(&mut child, started, Duration::from_secs(150));
        let seconds = started.elapsed().as_secs_f32();
        let written = writer.map(|writer| writer.join().unwrap_or(0));
        let (check, text) = reader
            .join()
            .unwrap_or_else(|_| (Verifier::new(), Vec::new()));
        let errors = errors.join().unwrap_or_default();
        let text = String::from_utf8_lossy(&text).trim().to_string();
        let pass = code == Some(0)
            && if verify {
                check.count == STREAM_SIZE && check.mismatch.is_none()
            } else {
                text.contains(&format!("sink bytes={STREAM_SIZE} first_mismatch=none"))
            };
        if pass {
            return (
                true,
                format!("{mode}: {STREAM_SIZE} bytes unchanged in {seconds:.1} s"),
            );
        }
        let detail = if verify {
            format!(
                "{} bytes came back, first changed byte at {}",
                check.count,
                check
                    .mismatch
                    .map(|offset| offset.to_string())
                    .unwrap_or_else(|| "none".to_string())
            )
        } else {
            format!("the far side said \"{}\"", escape(text.as_bytes(), 120))
        };
        let state = if timed_out {
            "stopped at the time limit".to_string()
        } else {
            format!("exit {code:?}")
        };
        let sent = written
            .map(|count| format!(", {count} bytes sent"))
            .unwrap_or_default();
        let errors = escape(String::from_utf8_lossy(&errors).trim().as_bytes(), 200);
        (
            false,
            format!("{mode}: {detail}{sent}, {state} after {seconds:.1} s, errors \"{errors}\""),
        )
    }

    fn shells(&mut self) {
        let Some(server) = self.servers.first() else {
            return;
        };
        let port = server.port.clone();
        let label = format!("sshd {} {}", server.label, server.version);
        let user = self.standard.clone();
        let stream_id = "0.5 100 MB through the default shell";
        let upload_id = "0.6 binary through an encoded script";
        for (name, path) in self.shells.clone() {
            let context = format!("{label}, default shell {name}");
            if !set_default_shell(&path) {
                self.verdict(
                    stream_id,
                    &context,
                    false,
                    "not run: the default shell could not be set",
                );
                continue;
            }
            let identity = self.remote(
                &port,
                &user,
                "echo $PSVersionTable.PSVersion.Major $BASH_VERSION %ComSpec%",
                60,
            );
            self.note(
                &context,
                &format!(
                    "the shell answers an echo of three variables with \"{}\"",
                    escape(identity.text().as_bytes(), 160)
                ),
            );
            let mut usable = None;
            for (style, prefix) in [("backslashes", BACKSLASH_PREFIX), ("slashes", SLASH_PREFIX)] {
                let probe = self.remote(&port, &user, &format!("{prefix}proof.exe noop"), 60);
                let works = probe.text().contains("noop ok");
                self.note(
                    &context,
                    &format!(
                        "command text with {style} relative to the home folder {}: {}",
                        if works { "runs" } else { "does not run" },
                        probe.describe()
                    ),
                );
                if works && usable.is_none() {
                    usable = Some(prefix);
                }
            }
            match usable {
                None => self.verdict(
                    stream_id,
                    &context,
                    false,
                    "no relative command text starts the program",
                ),
                Some(prefix) => {
                    let mut pass = true;
                    let mut texts = Vec::new();
                    for mode in ["sink", "source", "echo"] {
                        if mode == "echo" && !pass {
                            texts.push("echo: not run after a failure".to_string());
                            continue;
                        }
                        let (ok, text) = self.stream(&port, &user, prefix, mode);
                        pass &= ok;
                        texts.push(text);
                    }
                    self.verdict(stream_id, &context, pass, &texts.join("; "));
                }
            }
            let (pass, text) = self.upload(&port, &user, &format!("upload-{name}.bin"));
            self.verdict(upload_id, &context, pass, &text);
            if let Some(prefix) = usable {
                self.other_uploads(&port, &user, &context, prefix, &name, false);
            }
        }
        set_default_shell("");
    }

    fn close(&mut self) {
        for kept in std::mem::take(&mut self.kept) {
            let status = self
                .proof(
                    &kept.port,
                    &kept.user,
                    &format!("ask {} status", kept.name),
                    60,
                )
                .text();
            let typed = self
                .proof(
                    &kept.port,
                    &kept.user,
                    &format!("ask {} tab 333", kept.name),
                    60,
                )
                .text();
            let pass = field(&status, "pid").as_deref() == Some(&kept.pid)
                && field(&status, "tab_pid").as_deref() == Some(&kept.tab_pid)
                && field(&typed, "tab_ok").as_deref() == Some("true");
            self.verdict(
                "0.1 session still there at the end",
                &kept.context,
                pass,
                &format!(
                    "{} s and many connections later: \"{status}\", \"{typed}\"",
                    kept.since.elapsed().as_secs()
                ),
            );
            self.proof(
                &kept.port,
                &kept.user,
                &format!("ask {} stop", kept.name),
                60,
            );
        }
    }

    fn write_summary(&self) {
        let mut text = format!(
            "### {}\n\n| Proof | Where | Result | Evidence |\n| --- | --- | --- | --- |\n",
            self.runner
        );
        text.push_str(&self.results.join("\n"));
        text.push('\n');
        if let Err(error) = fs::write(&self.summary, text) {
            eprintln!("summary not written: {error}");
        }
    }
}

pub fn main(arguments: &[&str]) -> i32 {
    let mut driver = Driver::default();
    for pair in arguments.chunks(2) {
        let [name, value] = pair else {
            eprintln!("{} has no value", pair[0]);
            return 2;
        };
        let value = value.to_string();
        match *name {
            "--runner" => driver.runner = value,
            "--ssh" => driver.ssh = value,
            "--key" => driver.key = value,
            "--known-hosts" => driver.known_hosts = value,
            "--admin" => driver.admin = value,
            "--standard" => driver.standard = value,
            "--binary" => driver.binary = value,
            "--summary" => driver.summary = value,
            "--server" => {
                let mut fields = value.splitn(3, '=').map(str::to_string);
                match (fields.next(), fields.next(), fields.next()) {
                    (Some(label), Some(port), Some(version)) => driver.servers.push(Server {
                        label,
                        port,
                        version,
                    }),
                    _ => {
                        eprintln!("--server wants label=port=version");
                        return 2;
                    }
                }
            }
            "--shell" => {
                let (shell, path) = value.split_once('=').unwrap_or((&value, ""));
                driver.shells.push((shell.to_string(), path.to_string()));
            }
            other => {
                eprintln!("unknown option {other}");
                return 2;
            }
        }
    }

    let local = "runner's own process";
    driver.relay(local, osc::run("file"));
    driver.relay(local, osc::run("records"));
    driver.relay(local, handshake::run());

    set_default_shell("");
    let servers = std::mem::take(&mut driver.servers);
    let users = [
        ("administrator", driver.admin.clone()),
        ("standard user", driver.standard.clone()),
    ];
    for server in &servers {
        for (role, user) in &users {
            driver.session(server, role, user);
        }
    }
    driver.servers = servers;
    driver.shells();
    driver.close();
    driver.write_summary();
    println!(
        "{} proof lines failed on {}",
        driver.failures, driver.runner
    );
    i32::from(driver.failures > 0)
}
