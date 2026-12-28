#![cfg(windows)]

mod console;
mod handle;
mod identity;
mod pipe;
mod process;

pub use console::{open, Console, Host, Shell, Terminal};
pub use identity::{Identity, Level};
pub use pipe::{Feed, Listener, Pipe};
pub use process::{build_number, confinement, processes, start_detached, Confinement, Process};
