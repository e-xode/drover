use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::hash::{escape, find};
use crate::report::{note, verdict, Line};
use crate::sys::{self, Console};

const BELL: &[u8] = b"\x07";
const STRING_END: &[u8] = b"\x1b\\";

struct Case {
    label: &'static str,
    terminator: &'static [u8],
    split: bool,
    long: bool,
}

const CASES: [Case; 5] = [
    Case {
        label: "BEL, one write",
        terminator: BELL,
        split: false,
        long: false,
    },
    Case {
        label: "ST, one write",
        terminator: STRING_END,
        split: false,
        long: false,
    },
    Case {
        label: "BEL, split inside the text",
        terminator: BELL,
        split: true,
        long: false,
    },
    Case {
        label: "ST, split between ESC and backslash",
        terminator: STRING_END,
        split: true,
        long: false,
    },
    Case {
        label: "ST, one write, 1000 characters",
        terminator: STRING_END,
        split: false,
        long: true,
    },
];

const FORMS: [(&str, &[u8]); 6] = [
    ("plain text", b"plain-7501"),
    ("cursor key sequence", b"\x1b[A"),
    ("bracketed paste", b"\x1b[200~7501;reply\x1b[201~"),
    ("private CSI report", b"\x1b[?7501;2$y"),
    ("DCS string", b"\x1bP7501;reply\x1b\\"),
    ("APC string", b"\x1b_7501;reply\x1b\\"),
];

fn body(kind: &str, index: usize) -> Vec<u8> {
    let mut text = format!("\x1b]7501;{kind}-{index};working;permission");
    if CASES[index].long {
        text.push(';');
        text.extend((0..1000).map(|position| (b'a' + (position % 26) as u8) as char));
    }
    text.into_bytes()
}

fn parts(kind: &str, index: usize) -> Vec<Vec<u8>> {
    let case = &CASES[index];
    let mut whole = body(kind, index);
    whole.extend_from_slice(case.terminator);
    if !case.split {
        return vec![whole];
    }
    let cut = if case.terminator == STRING_END {
        whole.len() - 1
    } else {
        whole.len() / 2
    };
    vec![whole[..cut].to_vec(), whole[cut..].to_vec()]
}

fn terminator_after(data: &[u8], kind: &str, index: usize) -> Option<&'static str> {
    let wanted = body(kind, index);
    let rest = &data[find(data, &wanted)? + wanted.len()..];
    if rest.starts_with(BELL) {
        Some("BEL")
    } else if rest.starts_with(STRING_END) {
        Some("ST")
    } else if rest.len() < 2 {
        None
    } else {
        Some("no terminator")
    }
}

fn write_parts(target: &mut dyn Write, pieces: Vec<Vec<u8>>) -> io::Result<()> {
    let count = pieces.len();
    for (position, piece) in pieces.into_iter().enumerate() {
        target.write_all(&piece)?;
        target.flush()?;
        if position + 1 < count {
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

pub fn child(mode: &str, result: &str) -> io::Result<()> {
    sys::prepare_console()?;
    let (sender, received) = channel();
    let records = mode == "records";
    thread::spawn(move || {
        let mut input = sys::raw_stdin();
        let mut buffer = [0u8; 4096];
        loop {
            let bytes = if records {
                sys::read_console_records()
            } else {
                input
                    .read(&mut buffer)
                    .map(|count| buffer[..count].to_vec())
            };
            match bytes {
                Ok(bytes) => {
                    if sender.send(bytes).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("console input not read: {error}");
                    break;
                }
            }
        }
    });
    let mut output = io::stdout();
    let mut lines = String::new();
    for index in 0..CASES.len() {
        write!(output, "before-{index} ")?;
        write_parts(&mut output, parts("report", index))?;
        write!(output, " after-{index}\r\n")?;
        output.flush()?;
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while terminator_after(&got, "reply", index).is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            match received.recv_timeout(left) {
                Ok(bytes) => got.extend_from_slice(&bytes),
                Err(_) => break,
            }
        }
        let hex: String = got.iter().map(|byte| format!("{byte:02x}")).collect();
        lines.push_str(&format!("{index} {hex}\n"));
    }
    for (index, (_, form)) in FORMS.iter().enumerate() {
        write!(output, "extra-{index}\r\n")?;
        output.flush()?;
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while find(&got, form).is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            match received.recv_timeout(left) {
                Ok(bytes) => got.extend_from_slice(&bytes),
                Err(_) => break,
            }
        }
        let hex: String = got.iter().map(|byte| format!("{byte:02x}")).collect();
        lines.push_str(&format!("x{index} {hex}\n"));
    }
    fs::write(result, lines)
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .filter_map(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok())
        .collect()
}

pub fn run(mode: &str) -> Vec<Line> {
    let outward = format!("0.3 program to engine ({mode} input)");
    let inward = format!("0.3 engine to program ({mode} input)");
    let failed = |text: String| {
        vec![
            verdict(&outward, false, text.clone()),
            verdict(&inward, false, text),
        ]
    };
    let executable = match env::current_exe() {
        Ok(path) => path,
        Err(error) => return failed(format!("own path unknown: {error}")),
    };
    let result = env::temp_dir().join(format!(
        "drover-proof-osc-{}-{mode}.txt",
        std::process::id()
    ));
    let _ = fs::remove_file(&result);
    let command = format!(
        "\"{}\" osc-child {mode} \"{}\"",
        executable.display(),
        result.display()
    );
    let (mut console, chunks) = match Console::open(&command, 120, 30) {
        Ok(opened) => opened,
        Err(error) => return failed(format!("pseudoconsole not opened: {error}")),
    };
    let mut seen = Vec::new();
    let mut scanned = 0;
    let mut replied = [false; CASES.len()];
    let mut offered = [false; FORMS.len()];
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut quiet_since_exit = None;
    while Instant::now() < deadline {
        match chunks.recv_timeout(Duration::from_millis(50)) {
            Ok((_, bytes)) => {
                seen.extend_from_slice(&bytes);
                sys::answer_device_attributes(&seen, &mut scanned, &mut console.input);
                quiet_since_exit = None;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                if !console.alive() {
                    let since = *quiet_since_exit.get_or_insert_with(Instant::now);
                    if since.elapsed() > Duration::from_millis(500) {
                        break;
                    }
                }
            }
        }
        for (index, done) in offered.iter_mut().enumerate() {
            if !*done && find(&seen, format!("extra-{index}").as_bytes()).is_some() {
                *done = true;
                if let Err(error) = console.input.write_all(FORMS[index].1) {
                    eprintln!("form {index} not written: {error}");
                }
            }
        }
        for (index, done) in replied.iter_mut().enumerate() {
            if !*done && find(&seen, format!("after-{index}").as_bytes()).is_some() {
                *done = true;
                if let Err(error) = write_parts(&mut console.input, parts("reply", index)) {
                    eprintln!("reply {index} not written: {error}");
                }
            }
        }
    }
    let finished = console.wait(Duration::from_secs(1));
    let forms_sent = offered;
    if !finished {
        console.kill();
    }
    drop(console);
    while let Ok((_, bytes)) = chunks.recv_timeout(Duration::from_millis(200)) {
        seen.extend_from_slice(&bytes);
    }

    let received = fs::read_to_string(&result).unwrap_or_default();
    let _ = fs::remove_file(&result);
    let mut lines = Vec::new();
    let mut outward_count = 0;
    let mut inward_count = 0;
    for (index, case) in CASES.iter().enumerate() {
        let out = terminator_after(&seen, "report", index);
        let position = |text: String| find(&seen, text.as_bytes());
        let report_at = find(&seen, &body("report", index));
        let ordered = match (
            position(format!("before-{index}")),
            report_at,
            position(format!("after-{index}")),
        ) {
            (Some(before), Some(report), Some(after)) => before < report && report < after,
            _ => false,
        };
        let out_ok = matches!(out, Some("BEL") | Some("ST"));
        outward_count += usize::from(out_ok);
        let got = received
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{index} ")))
            .map(unhex)
            .unwrap_or_default();
        let back = terminator_after(&got, "reply", index);
        let back_ok = matches!(back, Some("BEL") | Some("ST"));
        inward_count += usize::from(back_ok);
        lines.push(note(format!(
            "OSC case {index} ({}): engine saw {}{}; program read {}",
            case.label,
            out.map(|end| format!("the text intact, then {end}"))
                .unwrap_or_else(|| "nothing".to_string()),
            if out_ok {
                if ordered {
                    ", in order with the text around it"
                } else {
                    ", not in order with the text around it"
                }
            } else {
                ""
            },
            back.map(|end| format!("the reply intact, then {end}"))
                .unwrap_or_else(|| format!("no reply, only \"{}\"", escape(&got, 120))),
        )));
    }
    for (index, (label, form)) in FORMS.iter().enumerate() {
        let got = received
            .lines()
            .find_map(|line| line.strip_prefix(&format!("x{index} ")))
            .map(unhex)
            .unwrap_or_default();
        lines.push(note(format!(
            "other form {index} ({label}, \"{}\") written to the pseudoconsole input{}: program read {}",
            escape(form, 60),
            if forms_sent[index] { "" } else { " was never sent" },
            if find(&got, form).is_some() {
                "it intact".to_string()
            } else {
                format!("\"{}\"", escape(&got, 120))
            }
        )));
    }
    if outward_count < CASES.len() {
        lines.push(note(format!(
            "console output was \"{}\"",
            escape(&seen, 700)
        )));
    }
    lines.push(verdict(
        &outward,
        outward_count == CASES.len(),
        format!(
            "OSC 7501 written by a program reaches the pseudoconsole output whole in {outward_count} of {} cases",
            CASES.len()
        ),
    ));
    lines.push(verdict(
        &inward,
        inward_count == CASES.len() && finished,
        format!(
            "OSC 7501 written to the pseudoconsole input reaches the program whole in {inward_count} of {} cases{}",
            CASES.len(),
            if finished { "" } else { "; the program did not end" }
        ),
    ));
    lines
}
