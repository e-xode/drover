#![cfg(windows)]

mod console;
mod handle;
mod identity;
mod pipe;
mod process;

pub use console::{open, write_without_waiting, Console, Host, Shell, Terminal};
pub use identity::{Identity, Level};
pub use pipe::{Listener, Pipe};
pub use process::{build_number, confinement, processes, start_detached, Confinement, Process};
