#![cfg(windows)]

mod capture;
mod console;
mod handle;
mod identity;
mod lower;
mod pipe;
mod process;

pub use capture::{capture, Capture};
pub use console::{open, Console, Host, Job, Shell, Terminal};
pub use identity::{Identity, Level};
pub use lower::run_lowered;
pub use pipe::{Feed, Listener, Pipe};
pub use process::{
    build_number, confinement, folder_of, image_of, latest_started, processes, shutting_down,
    start_detached, Confinement, Process,
};
