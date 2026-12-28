#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod daemon;
#[cfg(windows)]
mod drive;
#[cfg(windows)]
mod handshake;
mod hash;
mod noise;
#[cfg(windows)]
mod osc;
mod report;
#[cfg(windows)]
mod stream;
#[cfg(windows)]
mod sys;

#[cfg(not(windows))]
fn main() {
    eprintln!("these proofs run on Windows only");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let code = match words.as_slice() {
        ["noop"] => {
            println!("noop ok");
            0
        }
        ["whereami"] => {
            println!("pid={} {}", std::process::id(), sys::job_report());
            0
        }
        ["digest", path] => match std::fs::read(path) {
            Ok(bytes) => {
                println!("digest {}", hash::sha256(&bytes));
                0
            }
            Err(error) => {
                println!("digest unreadable: {error}");
                1
            }
        },
        ["source", size] => stream::source(size.parse().unwrap_or(0)),
        ["sink", size] => stream::sink(size.parse().unwrap_or(0)),
        ["echo"] => stream::echo(),
        ["spawn", name, mode] => daemon::spawn(name, mode),
        ["daemon", name] => report_failure(daemon::serve(name)),
        ["ask", name, request @ ..] => {
            daemon::ask(name, &request.join(" "), std::time::Duration::from_secs(5))
        }
        ["osc", mode] => print_lines(&osc::run(mode)),
        ["handshake"] => print_lines(&handshake::run()),
        ["osc-child", mode, result] => report_failure(osc::child(mode, result)),
        ["hello-child"] => {
            handshake::child();
            0
        }
        ["keygen", tool, path] => drive::keygen(tool, path),
        ["drive", rest @ ..] => drive::main(rest),
        _ => {
            eprintln!("unknown command");
            2
        }
    };
    std::process::exit(code);
}

#[cfg(windows)]
fn report_failure(result: std::io::Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

#[cfg(windows)]
fn print_lines(lines: &[report::Line]) -> i32 {
    println!("{}", report::encode_all(lines));
    0
}
