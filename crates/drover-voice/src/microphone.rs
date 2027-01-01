use drover_core::CoreError;
use std::sync::mpsc::Sender;

pub type Block = Vec<i16>;

pub trait Held: Send {
    fn reading_over(&mut self) {}
}

pub type Guard = Box<dyn Held>;

pub trait Microphone: Send + Sync {
    fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError>;
}

pub fn samples(little_endian: &[u8]) -> Block {
    little_endian
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect()
}

pub struct SystemMicrophone;

impl Microphone for SystemMicrophone {
    fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
        open_system(blocks)
    }
}

pub struct EchoCancelledMicrophone;

impl Microphone for EchoCancelledMicrophone {
    fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
        open_echo_cancelled(blocks)
    }
}

#[cfg(target_os = "linux")]
use crate::linux::open_cancelled as open_echo_cancelled;
#[cfg(target_os = "windows")]
use crate::windows::open_cancelled as open_echo_cancelled;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn open_echo_cancelled(_blocks: Sender<Block>) -> Result<Guard, CoreError> {
    Err(CoreError::MicrophoneUnavailable)
}

#[cfg(target_os = "linux")]
use crate::linux::open as open_system;
#[cfg(target_os = "windows")]
use crate::windows::open as open_system;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn open_system(_blocks: Sender<Block>) -> Result<Guard, CoreError> {
    Err(CoreError::MicrophoneUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian_samples() {
        assert_eq!(samples(&[1, 0, 254, 255, 9]), [1, -2]);
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    #[ignore = "opens the microphone of the computer"]
    fn hears_the_microphone_and_closes_it() -> Result<(), CoreError> {
        use std::time::Duration;
        let (blocks, heard) = std::sync::mpsc::channel();
        let guard = SystemMicrophone.open(blocks)?;
        let mut samples = 0;
        while samples < 16_000 {
            samples += heard
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| CoreError::MicrophoneUnavailable)?
                .len();
        }
        drop(guard);
        while heard.recv_timeout(Duration::from_secs(3)).is_ok() {}
        assert!(matches!(
            heard.recv_timeout(Duration::from_secs(3)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        ));
        Ok(())
    }
}
