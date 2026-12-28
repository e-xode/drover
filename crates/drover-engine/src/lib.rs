#![cfg(any(target_os = "linux", windows))]
#![forbid(unsafe_code)]

pub mod cli;
pub mod conversation;
pub mod emulator;
pub mod failure;
pub mod history;
pub mod hooks;
pub mod mirror;
pub mod names;
pub mod outbox;
mod platform;
pub mod protocol;
pub mod scanner;
pub mod status;
pub mod windows_text;

pub use platform::*;

pub const CONTRACT: u32 = 1;
