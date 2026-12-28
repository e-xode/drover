#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{client, daemon, procfs, pty, runtime, tab};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{client, daemon, runtime, shell, tab};
