#![forbid(unsafe_code)]

pub mod address;
#[cfg(target_os = "linux")]
mod cancel;
pub mod dictation;
mod gate;
pub mod key;
#[cfg(target_os = "linux")]
mod linux;
pub mod listening;
pub mod microphone;
pub mod output;
pub mod phone;
pub mod resample;
pub mod service;
pub mod settings;
pub mod speaking;
pub mod speech;
#[cfg(test)]
mod stub;
pub mod wav;
#[cfg(target_os = "windows")]
mod windows;
