#![cfg(any(target_os = "linux", windows))]
#![forbid(unsafe_code)]

pub mod claude;
pub mod cli;
pub mod conversation;
pub mod emulator;
pub mod failure;
pub mod history;
pub mod hooks;
pub mod json;
pub mod keeper;
pub mod kept;
pub mod machine;
pub mod mirror;
pub mod names;
pub mod outbox;
mod platform;
pub mod protocol;
pub mod reply;
pub mod scanner;
pub mod status;
pub mod windows_text;

pub use platform::*;

pub const CONTRACT: u32 = 1;
