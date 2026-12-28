use std::process::ExitCode;

#[cfg(any(target_os = "linux", windows))]
fn main() -> ExitCode {
    drover_engine::cli::run(std::env::args().skip(1).collect())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() -> ExitCode {
    eprintln!("drover-engine: unsupported_system");
    ExitCode::FAILURE
}
