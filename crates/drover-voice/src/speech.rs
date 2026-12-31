use crate::wav::SAMPLE_RATE;
use earshot::Detector;

const FRAME: usize = 256;
const SECOND: usize = SAMPLE_RATE as usize;
const KEPT_BEFORE: usize = SECOND * 3 / 10;
const VOICE_SCORE: f32 = 0.5;
const ONSET_FRAMES: usize = 3;
pub(crate) const LONGEST: usize = SECOND * 120;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listening {
    Button,
    HandsFree,
}

impl Listening {
    fn silence_after_speech(self) -> usize {
        match self {
            Listening::Button => SECOND * 6,
            Listening::HandsFree => SECOND * 3,
        }
    }

    fn wait_for_speech(self) -> usize {
        match self {
            Listening::Button => SECOND * 6,
            Listening::HandsFree => SECOND * 8,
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
    silent: usize,
    speaking: bool,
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
            silent: 0,
            speaking: false,
        }
    }

    pub fn feed(&mut self, block: &[i16]) -> Turn {
        self.held.extend_from_slice(block);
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
        self.silent += FRAME;
        self.voiced_in_a_row = if voice { self.voiced_in_a_row + 1 } else { 0 };
        if self.voiced_in_a_row >= ONSET_FRAMES {
            self.speaking = true;
            self.silent = 0;
        }
        if !self.speaking {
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
            self.heard >= self.listening.wait_for_speech()
        };
        (ended || self.heard >= LONGEST).then(|| self.taken())
    }

    fn taken(&mut self) -> Turn {
        if self.speaking {
            Turn::Done(std::mem::take(&mut self.held))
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
