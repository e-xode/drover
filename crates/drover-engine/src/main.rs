use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    drover_engine::cli::run(std::env::args().skip(1).collect())
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("drover-engine: unsupported_system");
    ExitCode::FAILURE
}
