#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

pub mod cli;
pub mod client;
pub mod daemon;
pub mod emulator;
pub mod failure;
pub mod history;
pub mod names;
pub mod outbox;
pub mod procfs;
pub mod protocol;
pub mod pty;
pub mod runtime;
pub mod scanner;
pub mod status;
pub mod tab;

pub const CONTRACT: u32 = 1;
