#[cfg(target_os = "ios")]
mod approval;
#[cfg(target_os = "ios")]
mod backup;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod installation;
#[cfg(target_os = "ios")]
mod keychain;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod lifetime;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod status;

#[cfg(target_os = "ios")]
pub use approval::{approve, available, forget};
#[cfg(target_os = "ios")]
pub use backup::exclude_from_backups;
#[cfg(target_os = "ios")]
pub use keychain::{read, remove, start_in, write};
pub use status::AppleError;

pub const DEVICE_SERVICE: &str = "drover";
pub const VOICE_SERVICE: &str = "drover-voice";
#[cfg(target_os = "ios")]
const SERVICES: [&str; 2] = [DEVICE_SERVICE, VOICE_SERVICE];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    UserPresence,
    Unlocked,
}
