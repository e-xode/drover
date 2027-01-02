#[cfg(target_os = "ios")]
mod approval;
#[cfg(target_os = "ios")]
mod keychain;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod lifetime;
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
mod status;

#[cfg(target_os = "ios")]
pub use approval::{approve, available, forget};
#[cfg(target_os = "ios")]
pub use keychain::{read, remove, write};
pub use status::AppleError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    UserPresence,
    Unlocked,
}
