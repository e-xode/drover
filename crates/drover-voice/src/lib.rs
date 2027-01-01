#![deny(unsafe_code)]

pub mod address;
pub mod dictation;
mod gate;
pub mod judge;
pub mod key;
#[cfg(not(target_os = "android"))]
pub mod keyword;
#[cfg(target_os = "linux")]
mod linux;
pub mod listening;
pub mod microphone;
pub mod phone;
pub mod resample;
pub mod service;
pub mod settings;
pub mod speech;
#[cfg(test)]
mod stub;
#[cfg(not(target_os = "android"))]
#[allow(unsafe_code)]
pub mod vosk;
pub mod wav;
#[cfg(target_os = "windows")]
mod windows;
