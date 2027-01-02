#[cfg(all(feature = "keyring-store", target_os = "ios"))]
compile_error!("keyring-store keeps nothing on iOS: use drover-apple there");

pub mod ask;
pub mod config;
pub mod data_folders;
pub mod device_lock;
pub mod engine_bundle;
pub mod engine_cli;
pub mod error;
#[cfg(test)]
mod fake_lock;
pub mod hooks;
pub mod images;
pub mod key_file;
pub mod keys;
pub mod local;
pub mod machines;
pub mod manager;
pub mod names;
pub mod passwords;
pub mod reply;
pub mod settings;
pub mod shared;
pub mod shelf;
pub mod ssh;
#[cfg(test)]
mod stub_machine;
pub mod theme;
pub mod tmux;
mod watch;
pub mod windows_cli;

pub use error::CoreError;
pub use manager::{Drover, StoredKey, TerminalEvent, TerminalSink};
