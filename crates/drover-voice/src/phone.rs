use crate::listening::End;
use crate::microphone::{samples, Block};
use drover_core::CoreError;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const STOPPED: &str = "stopped";
const LEFT: &str = "left";
const DENIED: &str = "denied";
const VOICED: &str = "voiced";

pub fn refusal(code: Option<&str>) -> CoreError {
    match code {
        Some(DENIED) => CoreError::DictationDenied,
        _ => CoreError::MicrophoneUnavailable,
    }
}

pub fn ending(event: Option<&str>) -> End {
    match event {
        Some(LEFT) => End::Left,
        _ => End::Stopped,
    }
}

pub fn voice_began(event: Option<&str>) -> bool {
    event == Some(VOICED)
}

#[derive(Clone)]
pub struct Line(Arc<Mutex<Option<Sender<Block>>>>);

impl Line {
    pub fn new(blocks: Sender<Block>) -> Self {
        Self(Arc::new(Mutex::new(Some(blocks))))
    }

    fn sender(&self) -> MutexGuard<'_, Option<Sender<Block>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn sound(&self, little_endian: &[u8]) {
        if let Some(sender) = self.sender().as_ref() {
            let _ = sender.send(samples(little_endian));
        }
    }

    pub fn ended(&self, event: Option<&str>, give_up: impl FnOnce()) {
        let dropped = matches!(event, Some(LEFT | STOPPED));
        let open = self.sender().is_some();
        if dropped && open {
            give_up();
        }
        self.close();
    }

    pub fn close(&self) {
        self.sender().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::Limits;
    use crate::wav::SAMPLE_RATE;
    use std::sync::mpsc::channel;

    const UNAVAILABLE: &str = "microphone_unavailable";
    const STREAM: &str = include_str!("../../../src-tauri/android/MicrophoneStream.kt");
    const PLUGIN: &str = include_str!("../../../src-tauri/android/DictationPlugin.kt");

    fn gave_up(line: &Line, event: Option<&str>) -> bool {
        let mut given_up = false;
        line.ended(event, || given_up = true);
        given_up
    }

    #[test]
    fn maps_both_refusals_of_the_phone() {
        assert_eq!(refusal(Some("denied")).code(), "dictation_denied");
        for code in [Some("microphone_unavailable"), Some("other"), None] {
            assert_eq!(refusal(code).code(), "microphone_unavailable");
        }
    }

    #[test]
    fn a_phone_left_is_not_a_microphone_taken_back() {
        assert!(matches!(ending(Some(LEFT)), End::Left));
        assert!(matches!(ending(Some(STOPPED)), End::Stopped));
    }

    #[test]
    fn only_its_own_word_says_that_the_voice_began() {
        assert!(voice_began(Some(VOICED)));
        for event in [Some(STOPPED), Some(LEFT), Some(UNAVAILABLE), None] {
            assert!(!voice_began(event), "{event:?}");
        }
    }

    #[test]
    fn only_a_capture_taken_away_is_given_up_and_once() {
        for (event, dropped) in [
            (Some("stopped"), true),
            (Some("left"), true),
            (Some("microphone_unavailable"), false),
            (None, false),
        ] {
            let (sender, blocks) = channel();
            let line = Line::new(sender);
            line.sound(&[1, 0, 254, 255]);
            assert_eq!(gave_up(&line, event), dropped, "{event:?}");
            assert!(!gave_up(&line, event), "{event:?}");
            line.sound(&[1, 0]);
            assert_eq!(blocks.iter().collect::<Vec<_>>(), [vec![1, -2]]);
        }
    }

    #[test]
    fn the_phone_says_what_is_read_here() {
        for said in [
            format!("NO_MICROPHONE = \"{UNAVAILABLE}\""),
            format!("STOPPED = \"{STOPPED}\""),
            "RATE = 16_000".to_string(),
            "READ = RATE / 10".to_string(),
            "ByteOrder.LITTLE_ENDIAN".to_string(),
            "AudioFormat.ENCODING_PCM_16BIT".to_string(),
            "Base64.NO_WRAP".to_string(),
        ] {
            assert!(STREAM.contains(&said), "{said}");
        }
        for said in [
            format!("stop(\"{LEFT}\")"),
            format!("\"the microphone was refused\", \"{DENIED}\""),
            "fun startMicrophone(".to_string(),
            "fun stopMicrophone(".to_string(),
            "var live: Channel?".to_string(),
            "put(\"pcm\", pcm)".to_string(),
            "put(\"event\", event)".to_string(),
            format!("tellEvent(it, \"{VOICED}\")"),
        ] {
            assert!(PLUGIN.contains(&said), "{said}");
        }
    }

    #[test]
    fn the_phone_stops_only_after_the_longest_capture() {
        let blocks: usize = STREAM
            .split_once("MOST_BLOCKS = ")
            .and_then(|(_, rest)| rest.lines().next())
            .and_then(|number| number.replace('_', "").parse().ok())
            .expect("the limit of the phone");
        let longest = SAMPLE_RATE as usize * Limits::MOST_SECONDS as usize;
        assert!(blocks * (SAMPLE_RATE as usize / 10) > longest);
    }
}
