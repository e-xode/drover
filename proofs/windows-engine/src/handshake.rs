use std::env;
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, Instant};

use crate::hash::{escape, find};
use crate::report::{note, verdict, Line};
use crate::sys::{self, Console};

const READY: &[u8] = b"READY-7501";

pub fn child() {
    println!("{}", String::from_utf8_lossy(READY));
    thread::sleep(Duration::from_millis(1500));
}

struct Attempt {
    first_byte: Option<u128>,
    ready: Option<u128>,
    asked: bool,
    preamble: Vec<u8>,
}

fn attempt(answer: bool) -> Result<Attempt, String> {
    let executable = env::current_exe().map_err(|error| format!("own path unknown: {error}"))?;
    let started = Instant::now();
    let (mut console, chunks) =
        Console::open(&format!("\"{}\" hello-child", executable.display()), 80, 25)
            .map_err(|error| format!("pseudoconsole not opened: {error}"))?;
    let mut seen = Vec::new();
    let mut scanned = 0;
    let mut outcome = Attempt {
        first_byte: None,
        ready: None,
        asked: false,
        preamble: Vec::new(),
    };
    while started.elapsed() < Duration::from_secs(10) && outcome.ready.is_none() {
        match chunks.recv_timeout(Duration::from_millis(20)) {
            Ok((at, bytes)) => {
                let elapsed = at.duration_since(started).as_millis();
                outcome.first_byte.get_or_insert(elapsed);
                seen.extend_from_slice(&bytes);
                if answer {
                    sys::answer_device_attributes(&seen, &mut scanned, &mut console.input);
                }
                if find(&seen, READY).is_some() {
                    outcome.ready = Some(elapsed);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let end = find(&seen, READY).unwrap_or(seen.len());
    outcome.preamble = seen[..end].to_vec();
    outcome.asked = find(&seen, b"\x1b[c").is_some() || find(&seen, b"\x1b[0c").is_some();
    console.kill();
    Ok(outcome)
}

pub fn run() -> Vec<Line> {
    let id = "0.4 start handshake";
    let mut lines = Vec::new();
    let mut asked = false;
    let mut best = [None::<u128>; 2];
    for (round, answer) in [true, false, true, false].into_iter().enumerate() {
        let outcome = match attempt(answer) {
            Ok(outcome) => outcome,
            Err(error) => {
                lines.push(verdict(id, false, error));
                return lines;
            }
        };
        asked |= outcome.asked;
        let slot = &mut best[usize::from(!answer)];
        *slot = match (*slot, outcome.ready) {
            (Some(known), Some(new)) => Some(known.min(new)),
            (known, new) => known.or(new),
        };
        lines.push(note(format!(
            "start {round} ({}): first byte after {} ms, program text after {} ms, device attributes request {}, bytes before the text \"{}\"",
            if answer { "requests answered" } else { "nothing answered" },
            outcome.first_byte.map(|ms| ms.to_string()).unwrap_or_else(|| "no".to_string()),
            outcome.ready.map(|ms| ms.to_string()).unwrap_or_else(|| "more than 10000".to_string()),
            if outcome.asked { "seen" } else { "not seen" },
            escape(&outcome.preamble, 160),
        )));
    }
    let show = |value: Option<u128>| {
        value
            .map(|ms| format!("{ms} ms"))
            .unwrap_or_else(|| "never".to_string())
    };
    let pass = best[0].is_some_and(|ms| ms < 1000);
    let text = if asked {
        format!(
            "this console host asks for device attributes at start; program text arrives after {} when the engine answers, {} when it does not",
            show(best[0]),
            show(best[1])
        )
    } else {
        format!(
            "this console host sends no device attributes request at start; program text arrives after {} (answering) and {} (silent), no window attached",
            show(best[0]),
            show(best[1])
        )
    };
    lines.push(verdict(id, pass, text));
    lines
}
