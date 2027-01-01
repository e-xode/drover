use crate::wav::SAMPLE_RATE;
use earshot::Detector;

const FRAME: usize = 256;
const SECOND: usize = SAMPLE_RATE as usize;
const KEPT_BEFORE: usize = SECOND * 3 / 10;
const VOICE_SCORE: f32 = 0.5;
const ONSET_FRAMES: usize = 3;
const LEAST_VOICED: usize = SECOND * 3 / 10;
const LONGEST_DEAF_MS: u32 = 500;
const LONGEST_HUSH_MS: u32 = 2_000;
pub(crate) const LONGEST: usize = SECOND * 120;

pub fn deaf_samples(millis: u32) -> usize {
    SECOND / 1_000 * millis.min(LONGEST_DEAF_MS) as usize
}

pub(crate) fn hush_samples(millis: u32) -> usize {
    SECOND / 1_000 * millis.min(LONGEST_HUSH_MS) as usize
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listening {
    Button,
    HandsFree,
    Free,
}

impl Listening {
    fn silence_after_speech(self) -> usize {
        match self {
            Listening::Button => SECOND * 6,
            Listening::HandsFree => SECOND * 3,
            Listening::Free => SECOND * 2,
        }
    }

    fn wait_for_speech(self) -> Option<usize> {
        match self {
            Listening::Button => Some(SECOND * 6),
            Listening::HandsFree => Some(SECOND * 8),
            Listening::Free => None,
        }
    }
}

pub enum Turn {
    Going,
    Done(Vec<i16>),
    Nothing,
}

type Voiced = Box<dyn FnMut(&[i16]) -> bool + Send>;

pub struct Ears {
    listening: Listening,
    voiced: Voiced,
    held: Vec<i16>,
    analysed: usize,
    heard: usize,
    voiced_in_a_row: usize,
    voiced_in_all: usize,
    silent: usize,
    speaking: bool,
    deaf: usize,
    muted: usize,
}

impl Ears {
    pub fn new(listening: Listening) -> Self {
        let mut detector = Box::new(Detector::default());
        Self::with(
            listening,
            Box::new(move |frame| detector.predict_i16(frame) >= VOICE_SCORE),
        )
    }

    pub(crate) fn with(listening: Listening, voiced: Voiced) -> Self {
        Self {
            listening,
            voiced,
            held: Vec::new(),
            analysed: 0,
            heard: 0,
            voiced_in_a_row: 0,
            voiced_in_all: 0,
            silent: 0,
            speaking: false,
            deaf: 0,
            muted: 0,
        }
    }

    pub fn deafened(mut self, samples: usize) -> Self {
        self.hush(samples);
        self
    }

    pub(crate) fn hush(&mut self, samples: usize) {
        self.deaf = self.deaf.max(samples);
    }

    pub fn feed(&mut self, block: &[i16]) -> Turn {
        let muted = self.deaf.min(block.len());
        self.deaf -= muted;
        self.muted += muted;
        let start = self.held.len();
        self.held.extend_from_slice(block);
        self.held[start..start + muted].fill(0);
        while self.held.len() - self.analysed >= FRAME {
            self.analyse();
            if let Some(over) = self.over() {
                return over;
            }
        }
        Turn::Going
    }

    pub fn stop(mut self) -> Turn {
        self.taken()
    }

    fn analyse(&mut self) {
        let frame = &self.held[self.analysed..self.analysed + FRAME];
        let voice = (self.voiced)(frame);
        self.analysed += FRAME;
        self.heard += FRAME;
        let muted = self.muted.min(FRAME);
        self.muted -= muted;
        self.silent += FRAME - muted;
        self.voiced_in_a_row = if voice { self.voiced_in_a_row + 1 } else { 0 };
        if voice {
            self.voiced_in_all += FRAME;
        }
        if self.voiced_in_a_row >= ONSET_FRAMES {
            self.speaking = true;
            self.silent = 0;
        }
        if !self.speaking {
            self.voiced_in_all = self.voiced_in_a_row * FRAME;
            if self.listening == Listening::Free {
                self.heard = 0;
            }
            let kept = KEPT_BEFORE + self.voiced_in_a_row * FRAME;
            let older = self.analysed.saturating_sub(kept);
            self.held.drain(..older);
            self.analysed -= older;
        }
    }

    fn over(&mut self) -> Option<Turn> {
        let ended = if self.speaking {
            self.silent >= self.listening.silence_after_speech()
        } else {
            self.listening
                .wait_for_speech()
                .is_some_and(|wait| self.heard >= wait)
        };
        (ended || self.heard >= LONGEST).then(|| self.taken())
    }

    fn taken(&mut self) -> Turn {
        let free = self.listening == Listening::Free;
        let later = if free {
            self.held.split_off(self.analysed)
        } else {
            Vec::new()
        };
        let sentence = std::mem::replace(&mut self.held, later);
        let said = self.speaking && (!free || self.voiced_in_all >= LEAST_VOICED);
        self.analysed = 0;
        self.heard = 0;
        self.voiced_in_a_row = 0;
        self.voiced_in_all = 0;
        self.silent = 0;
        self.speaking = false;
        if said {
            Turn::Done(sentence)
        } else {
            Turn::Nothing
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn loud(listening: Listening) -> Ears {
        Ears::with(listening, Box::new(|frame| frame[0].unsigned_abs() > 1_000))
    }

    fn sound(frames: usize, level: i16) -> Vec<i16> {
        vec![level; frames * FRAME]
    }

    fn until_over(ears: &mut Ears, level: i16) -> (usize, Turn) {
        for frames in 1.. {
            match ears.feed(&sound(1, level)) {
                Turn::Going => {}
                over => return (frames * FRAME, over),
            }
        }
        unreachable!()
    }

    fn spoken(turn: Turn) -> Vec<i16> {
        match turn {
            Turn::Done(samples) => samples,
            _ => panic!("speech was expected"),
        }
    }

    #[test]
    fn keeps_a_little_of_what_came_before_the_speech() {
        let mut ears = loud(Listening::Button);
        assert!(matches!(ears.feed(&sound(100, 7)), Turn::Going));
        assert!(matches!(ears.feed(&sound(10, 5_000)), Turn::Going));
        let held = spoken(ears.stop());
        let before = held.iter().take_while(|sample| **sample == 7).count();
        assert!(
            (KEPT_BEFORE..KEPT_BEFORE + FRAME).contains(&before),
            "{before}"
        );
        assert_eq!(held.len() - before, 10 * FRAME);
    }

    #[test]
    fn ends_after_the_silence_of_its_kind() {
        for (listening, seconds) in [(Listening::HandsFree, 3), (Listening::Button, 6)] {
            let mut ears = loud(listening);
            assert!(matches!(ears.feed(&sound(20, 5_000)), Turn::Going));
            let (silence, over) = until_over(&mut ears, 0);
            assert!((seconds * SECOND..seconds * SECOND + FRAME).contains(&silence));
            assert!(spoken(over).len() >= 20 * FRAME + silence);
        }
    }

    #[test]
    fn a_single_noise_neither_starts_nor_prolongs() {
        let mut ears = loud(Listening::HandsFree);
        for _ in 0..50 {
            assert!(matches!(ears.feed(&sound(2, 5_000)), Turn::Going));
            assert!(matches!(ears.feed(&sound(2, 0)), Turn::Going));
        }
        assert!(matches!(ears.stop(), Turn::Nothing));

        let mut ears = loud(Listening::HandsFree);
        assert!(matches!(ears.feed(&sound(10, 5_000)), Turn::Going));
        let mut frames = 0;
        let over = loop {
            frames += 1;
            let level = if frames % 20 == 0 { 5_000 } else { 0 };
            match ears.feed(&sound(1, level)) {
                Turn::Going => {}
                over => break over,
            }
        };
        assert!(frames * FRAME < 3 * SECOND + FRAME);
        assert!(matches!(over, Turn::Done(_)));
    }

    #[test]
    fn gives_up_when_nobody_speaks() {
        for (listening, seconds) in [(Listening::HandsFree, 8), (Listening::Button, 6)] {
            let (silence, over) = until_over(&mut loud(listening), 0);
            assert!((seconds * SECOND..seconds * SECOND + FRAME).contains(&silence));
            assert!(matches!(over, Turn::Nothing));
        }
    }

    #[test]
    fn stops_at_two_minutes_with_what_it_holds() {
        let (length, over) = until_over(&mut loud(Listening::Button), 5_000);
        assert!((LONGEST..LONGEST + FRAME).contains(&length));
        assert_eq!(spoken(over).len(), length);
    }

    fn pass(ears: &mut Ears, frames: usize, level: i16) -> Vec<Vec<i16>> {
        let mut sentences = Vec::new();
        for _ in 0..frames {
            if let Turn::Done(samples) = ears.feed(&sound(1, level)) {
                sentences.push(samples);
            }
        }
        sentences
    }

    #[test]
    fn free_listening_ends_a_sentence_after_two_seconds_and_takes_the_next_one() {
        let mut ears = loud(Listening::Free);
        for _ in 0..2 {
            assert!(pass(&mut ears, 30, 5_000).is_empty());
            let (silence, over) = until_over(&mut ears, 0);
            assert!((2 * SECOND..2 * SECOND + FRAME).contains(&silence));
            assert!(spoken(over).len() >= 30 * FRAME + silence);
        }
    }

    #[test]
    fn free_listening_outlasts_ten_minutes_of_silence() {
        let mut ears = loud(Listening::Free);
        for _ in 0..600 * SECOND / FRAME {
            assert!(matches!(ears.feed(&sound(1, 0)), Turn::Going));
        }
        pass(&mut ears, 30, 5_000);
        let (_, over) = until_over(&mut ears, 0);
        assert!(spoken(over).len() < 3 * SECOND);
    }

    #[test]
    fn free_listening_drops_a_voice_of_200_milliseconds() {
        let mut ears = loud(Listening::Free);
        pass(&mut ears, SECOND / 5 / FRAME, 5_000);
        let (_, over) = until_over(&mut ears, 0);
        assert!(matches!(over, Turn::Nothing));
    }

    #[test]
    fn free_listening_cuts_a_sentence_at_two_minutes_and_goes_on() {
        let mut ears = loud(Listening::Free);
        pass(&mut ears, 10 * SECOND / FRAME, 0);
        let (length, over) = until_over(&mut ears, 5_000);
        assert!((LONGEST..LONGEST + ONSET_FRAMES * FRAME).contains(&length));
        assert!(spoken(over).len() >= LONGEST);
        pass(&mut ears, 30, 5_000);
        let (_, over) = until_over(&mut ears, 0);
        assert!(matches!(over, Turn::Done(_)));
    }

    #[test]
    fn free_listening_keeps_what_follows_a_sentence_for_the_next_one() {
        let mut ears = loud(Listening::Free);
        let mut block = sound(30, 5_000);
        block.extend(sound(3 * SECOND / FRAME, 0));
        block.extend(sound(30, 5_000));
        block.extend(sound(3 * SECOND / FRAME, 0));
        assert!(matches!(ears.feed(&block), Turn::Done(_)));
        assert!(matches!(ears.feed(&[]), Turn::Done(_)));
        assert!(matches!(ears.feed(&[]), Turn::Going));
    }

    #[test]
    fn deaf_samples_never_start_speech() {
        for listening in [Listening::Button, Listening::Free] {
            let mut ears = loud(listening).deafened(deaf_samples(250));
            assert!(matches!(ears.feed(&sound(15, 5_000)), Turn::Going));
            assert!(matches!(ears.stop(), Turn::Nothing), "deaf");
        }
        assert_eq!(deaf_samples(250), SECOND / 4);
        assert_eq!(deaf_samples(9_000), SECOND / 2);
    }

    #[test]
    fn a_hush_loses_neither_the_sentence_begun_before_it_nor_the_next_one() {
        let mut ears = loud(Listening::Free);
        assert!(pass(&mut ears, 12, 5_000).is_empty());
        ears.hush(hush_samples(9_000));
        assert!(pass(&mut ears, 2 * SECOND / FRAME, 5_000).is_empty());
        assert!(pass(&mut ears, 12, 5_000).is_empty());
        let (_, over) = until_over(&mut ears, 0);
        assert!(matches!(over, Turn::Done(_)));
        ears.hush(hush_samples(500));
        assert!(pass(&mut ears, SECOND / 2 / FRAME, 5_000).is_empty());
        assert!(pass(&mut ears, 30, 5_000).is_empty());
        let (_, over) = until_over(&mut ears, 0);
        assert!(matches!(over, Turn::Done(_)));
        assert_eq!(hush_samples(9_000), 2 * SECOND);
    }

    fn tones(notes: &[(u32, f32)]) -> Vec<i16> {
        let mut sound = Vec::new();
        for &(frequency, seconds) in notes {
            let length = (SECOND as f32 * seconds) as usize;
            sound.extend((0..length).map(|at| {
                let turn = at as f32 * frequency as f32 / SECOND as f32;
                ((turn * std::f32::consts::TAU).sin() * 0.25 * f32::from(i16::MAX)) as i16
            }));
        }
        sound
    }

    #[test]
    fn the_detector_takes_none_of_the_sounds_of_the_application_for_a_sentence() {
        let start: &[(u32, f32)] = &[(740, 0.05), (1109, 0.08)];
        let sent: &[(u32, f32)] = &[(1047, 0.05), (1568, 0.05)];
        let cancelled: &[(u32, f32)] = &[(880, 0.06), (659, 0.08)];
        let unsent: &[(u32, f32)] = &[(988, 0.06), (740, 0.06), (587, 0.14)];
        let ended: &[(u32, f32)] = &[(1047, 0.1), (698, 0.1)];
        for (name, notes) in [
            ("start", start),
            ("sent", sent),
            ("cancelled", cancelled),
            ("unsent", unsent),
            ("ended", ended),
        ] {
            let mut ears = Ears::new(Listening::Free);
            let mut heard = tones(notes);
            ears.hush(heard.len() + SECOND / 10);
            heard.extend(vec![0; SECOND * 3]);
            let mut turn = ears.feed(&heard);
            while !matches!(turn, Turn::Going) {
                assert!(!matches!(turn, Turn::Done(_)), "{name}");
                turn = ears.feed(&[]);
            }
            assert!(matches!(ears.stop(), Turn::Nothing), "{name}");
        }
    }

    #[test]
    fn the_detector_hears_no_speech_in_silence_or_a_steady_hum() {
        let hum: Vec<i16> = (0..SECOND * 9)
            .map(|at| ((at % 320) as i16 - 160) * 2)
            .collect();
        for sound in [vec![0; SECOND * 9], hum] {
            let mut ears = Ears::new(Listening::HandsFree);
            assert!(matches!(ears.feed(&sound), Turn::Nothing));
        }
    }
}
