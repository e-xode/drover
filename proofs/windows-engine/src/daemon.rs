use std::env;
use std::io::{self, Write};
use std::process;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::hash::find;
use crate::report::encode_all;
use crate::sys::{self, Console, PipeServer};
use crate::{handshake, osc};

struct Tab {
    console: Console,
    screen: Arc<Mutex<Vec<u8>>>,
}

impl Tab {
    fn open() -> io::Result<Tab> {
        let shell = env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".to_string());
        let (console, chunks) = Console::open(&shell, 120, 30)?;
        let screen = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::clone(&screen);
        let mut input = console.input.try_clone()?;
        thread::spawn(move || {
            let mut scanned = 0;
            for (_, bytes) in chunks {
                if let Ok(mut seen) = shared.lock() {
                    seen.extend_from_slice(&bytes);
                    sys::answer_device_attributes(&seen, &mut scanned, &mut input);
                }
            }
        });
        Ok(Tab { console, screen })
    }

    fn length(&self) -> usize {
        self.screen.lock().map(|seen| seen.len()).unwrap_or(0)
    }

    fn compute(&mut self, number: u32) -> bool {
        let from = self.length();
        if let Err(error) = self
            .console
            .input
            .write_all(format!("set /a 700000+{number}\r").as_bytes())
        {
            eprintln!("tab input not written: {error}");
            return false;
        }
        let wanted = (700_000 + number).to_string();
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            let found = self
                .screen
                .lock()
                .map(|seen| find(&seen[from.min(seen.len())..], wanted.as_bytes()).is_some())
                .unwrap_or(false);
            if found {
                return true;
            }
            thread::sleep(Duration::from_millis(50));
        }
        false
    }
}

fn tab_state(tab: &Result<Tab, String>) -> String {
    match tab {
        Ok(tab) => format!(
            "tab_pid={} tab_alive={}",
            tab.console.pid,
            tab.console.alive()
        ),
        Err(error) => format!(
            "tab_pid=none tab_alive=false tab_error={}",
            error.replace(' ', "_")
        ),
    }
}

pub fn serve(name: &str) -> io::Result<()> {
    let server = PipeServer::create(name)?;
    let started = Instant::now();
    let mut tab = Tab::open().map_err(|error| error.to_string());
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(40 * 60));
        process::exit(0);
    });
    loop {
        let mut stop = false;
        server.serve_one(&mut |request| {
            let mut words = request.split_whitespace();
            match words.next() {
                Some("status") => format!(
                    "pid={} uptime_ms={} {} {}",
                    process::id(),
                    started.elapsed().as_millis(),
                    tab_state(&tab),
                    sys::job_report()
                ),
                Some("tab") => {
                    let number = words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
                    let computed = tab.as_mut().map(|tab| tab.compute(number)).unwrap_or(false);
                    format!("tab_ok={computed} {}", tab_state(&tab))
                }
                Some("osc") => {
                    let mut lines = osc::run("file");
                    lines.extend(osc::run("records"));
                    encode_all(&lines)
                }
                Some("handshake") => encode_all(&handshake::run()),
                Some("stop") => {
                    stop = true;
                    "stopping".to_string()
                }
                _ => "unknown request".to_string(),
            }
        })?;
        if stop {
            return Ok(());
        }
    }
}

pub fn spawn(name: &str, mode: &str) -> i32 {
    let executable = match env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            println!("spawn_error=own path unknown: {error}");
            return 2;
        }
    };
    let command = format!("\"{}\" daemon {name}", executable.display());
    match sys::spawn_detached(&command, mode != "plain", mode == "inherit") {
        Ok(pid) => {
            let status = match sys::pipe_ask(name, "status", Duration::from_secs(8)) {
                Ok(Some(status)) => status,
                Ok(None) => "none".to_string(),
                Err(error) => format!("unreadable: {error}"),
            };
            println!("spawned={pid} {status}");
            0
        }
        Err(error) => {
            println!("spawn_error={error}");
            2
        }
    }
}

pub fn ask(name: &str, request: &str, patience: Duration) -> i32 {
    match sys::pipe_ask(name, request, patience) {
        Ok(Some(reply)) => {
            println!("{reply}");
            0
        }
        Ok(None) => {
            println!("absent");
            3
        }
        Err(error) => {
            println!("ask_error={error}");
            4
        }
    }
}
