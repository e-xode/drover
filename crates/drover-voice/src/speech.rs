use crate::wav::SAMPLE_RATE;
use earshot::Detector;
use std::collections::VecDeque;

const FRAME: usize = 256;
const SECOND: usize = SAMPLE_RATE as usize;
const KEPT_BEFORE: usize = SECOND * 3 / 10;
const VOICE_SCORE: f32 = 0.5;
const ONSET_FRAMES: usize = 3;
const LEAST_VOICED: usize = SECOND * 3 / 10;
const LONGEST_HUSH_MS: u32 = 2_000;
const LEAST_SILENCE: u32 = 3;
const MOST_SILENCE: u32 = 10;
const LEAST_LONGEST: u32 = 120;
const LEAST_WAIT: u32 = 6;
const FREE_SILENCES_MS: [u32; 4] = [1_000, 1_500, 2_000, 3_000];
const KEPT_AFTER: usize = SECOND * 3 / 10;
const FREE_LONGEST: u32 = 300;
const WATCH_SCORE: f32 = 0.8;
const KEPT_WATCHING: usize = SECOND * 3 / 2;

pub(crate) fn hush_samples(millis: u32) -> usize {
    SECOND / 1_000 * millis.min(LONGEST_HUSH_MS) as usize
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    silence: u32,
    longest: u32,
}

impl Limits {
    pub const MOST_SECONDS: u32 = 600;
    pub const USUAL: Self = Self {
        silence: 6,
        longest: 300,
    };

    pub fn new(silence: Option<u32>, longest: Option<u32>) -> Self {
        Self {
            silence: silence
                .unwrap_or(Self::USUAL.silence)
                .clamp(LEAST_SILENCE, MOST_SILENCE),
            longest: longest
                .unwrap_or(Self::USUAL.longest)
                .clamp(LEAST_LONGEST, Self::MOST_SECONDS),
        }
    }

    pub fn silence(self) -> u32 {
        self.silence
    }

    pub fn longest(self) -> u32 {
        self.longest
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::USUAL
    }
}

fn samples_in(seconds: u32) -> usize {
    SECOND * seconds as usize
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FreeSilence(u32);

impl FreeSilence {
    pub const USUAL: Self = Self(1_500);

    pub fn new(millis: Option<u32>) -> Self {
        millis
            .filter(|millis| FREE_SILENCES_MS.contains(millis))
            .map_or(Self::USUAL, Self)
    }

    pub fn millis(self) -> u32 {
        self.0
    }

    fn samples(self) -> usize {
        SECOND / 1_000 * self.0 as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Listening {
    Button(Limits),
    Free(FreeSilence),
}

impl Listening {
    fn free(self) -> bool {
        matches!(self, Listening::Free(_))
    }

    fn silence_after_speech(self) -> usize {
        match self {
            Listening::Button(limits) => samples_in(limits.silence),
            Listening::Free(silence) => silence.samples(),
        }
    }

    fn wait_for_speech(self) -> Option<usize> {
        match self {
            Listening::Button(limits) => Some(samples_in(limits.silence.max(LEAST_WAIT))),
            Listening::Free(_) => None,
        }
    }

    fn longest(self) -> usize {
        match self {
            Listening::Button(limits) => samples_in(limits.longest),
            Listening::Free(_) => samples_in(FREE_LONGEST),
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
    since_voice: usize,
    speaking: bool,
    hushed: usize,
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
            since_voice: 0,
            speaking: false,
            hushed: 0,
            muted: 0,
        }
    }

    pub(crate) fn speaking(&self) -> bool {
        self.speaking
    }

    pub(crate) fn hush(&mut self, samples: usize) {
        self.hushed = self.hushed.max(samples);
    }

    pub fn feed(&mut self, block: &[i16]) -> Turn {
        let muted = self.hushed.min(block.len());
        self.hushed -= muted;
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
        self.since_voice += FRAME;
        if voice {
            self.voiced_in_all += FRAME;
            self.since_voice = 0;
        }
        if self.voiced_in_a_row >= ONSET_FRAMES {
            self.speaking = true;
            self.silent = 0;
        }
        if !self.speaking {
            self.voiced_in_all = self.voiced_in_a_row * FRAME;
            if self.listening.free() {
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
        (ended || self.heard >= self.listening.longest()).then(|| self.taken())
    }

    fn taken(&mut self) -> Turn {
        let free = self.listening.free();
        let later = if free {
            self.held.split_off(self.analysed)
        } else {
            Vec::new()
        };
        let mut sentence = std::mem::replace(&mut self.held, later);
        let tail = if free {
            self.since_voice.saturating_sub(KEPT_AFTER)
        } else {
            0
        };
        sentence.truncate(sentence.len().saturating_sub(tail));
        let said = self.speaking && (!free || self.voiced_in_all >= LEAST_VOICED);
        self.analysed = 0;
        self.heard = 0;
        self.voiced_in_a_row = 0;
        self.voiced_in_all = 0;
        self.silent = 0;
        self.since_voice = 0;
        self.speaking = false;
        if said {
            Turn::Done(sentence)
        } else {
            Turn::Nothing
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Way {
    voiced: usize,
    among: usize,
    ignored: usize,
    cancels_echo: bool,
}

impl Way {
    pub const HEADSET: Self = Self {
        voiced: 30,
        among: 40,
        ignored: 0,
        cancels_echo: false,
    };
    pub const SPEAKERS: Self = Self {
        voiced: 38,
        among: 50,
        ignored: 62,
        cancels_echo: true,
    };

    pub fn cancels_echo(self) -> bool {
        self.cancels_echo
    }
}

pub(crate) struct Watch {
    way: Way,
    voiced: Voiced,
    pending: Vec<i16>,
    kept: VecDeque<i16>,
    recent: VecDeque<bool>,
    ignored: usize,
    best: usize,
    hushed: usize,
}

impl Watch {
    pub(crate) fn new(way: Way) -> Self {
        let mut detector = Box::new(Detector::default());
        Self::with(
            way,
            Box::new(move |frame| detector.predict_i16(frame) >= WATCH_SCORE),
        )
    }

    pub(crate) fn with(way: Way, voiced: Voiced) -> Self {
        Self {
            way,
            voiced,
            pending: Vec::new(),
            kept: VecDeque::new(),
            recent: VecDeque::new(),
            ignored: way.ignored,
            best: 0,
            hushed: 0,
        }
    }

    pub(crate) fn hush(&mut self, samples: usize) {
        self.hushed = self.hushed.max(samples);
    }

    pub(crate) fn voiced(&mut self) {
        if self.way.ignored > 0 {
            self.ignored = self.way.ignored;
            self.recent.clear();
        }
    }

    pub(crate) fn best_ms(&self) -> u32 {
        (self.best * FRAME / (SECOND / 1_000)) as u32
    }

    pub(crate) fn feed(&mut self, block: &[i16]) -> Option<Vec<i16>> {
        let muted = self.hushed.min(block.len());
        self.hushed -= muted;
        let start = self.pending.len();
        self.pending.extend_from_slice(block);
        self.pending[start..start + muted].fill(0);
        let mut analysed = 0;
        while self.pending.len() - analysed >= FRAME {
            let confirmed = self.analyse(analysed);
            analysed += FRAME;
            if confirmed {
                let mut heard: Vec<i16> = self.kept.drain(..).collect();
                heard.extend(self.pending.drain(..).skip(analysed));
                return Some(heard);
            }
        }
        self.pending.drain(..analysed);
        None
    }

    fn analyse(&mut self, at: usize) -> bool {
        let frame = &self.pending[at..at + FRAME];
        let voice = (self.voiced)(frame);
        self.kept.extend(frame);
        let older = self.kept.len().saturating_sub(KEPT_WATCHING);
        self.kept.drain(..older);
        if self.ignored > 0 {
            self.ignored -= 1;
            return false;
        }
        self.recent.push_back(voice);
        if self.recent.len() > self.way.among {
            self.recent.pop_front();
        }
        let voiced = self.recent.iter().filter(|voice| **voice).count();
        self.best = self.best.max(voiced);
        voiced >= self.way.voiced
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const BUTTON: Listening = Listening::Button(Limits::USUAL);
    pub(crate) const FREE: Listening = Listening::Free(FreeSilence::USUAL);
    const LONGEST: usize = SECOND * 300;

    pub(crate) fn loud_watch(way: Way) -> Watch {
        Watch::with(way, Box::new(|frame| frame[0].unsigned_abs() > 1_000))
    }

    #[test]
    fn a_voice_of_400_milliseconds_does_not_interrupt_and_one_of_600_does() {
        let mut watch = loud_watch(Way::HEADSET);
        assert!(watch.feed(&sound(SECOND * 2 / 5 / FRAME, 5_000)).is_none());
        assert_eq!(watch.best_ms(), 400);
        assert!(watch.feed(&sound(SECOND / FRAME, 0)).is_none());
        assert!(watch.feed(&sound(SECOND * 3 / 5 / FRAME, 5_000)).is_some());
        assert_eq!(watch.best_ms(), 480);
    }

    #[test]
    fn speakers_ignore_the_first_second() {
        let mut watch = loud_watch(Way::SPEAKERS);
        assert!(watch.feed(&sound(62, 5_000)).is_none());
        assert_eq!(watch.best_ms(), 0);
        assert!(watch.feed(&sound(37, 5_000)).is_none());
        assert!(watch.feed(&sound(1, 5_000)).is_some());
    }

    #[test]
    fn speakers_ignore_the_first_second_of_a_voice_that_begins_late() {
        let mut watch = loud_watch(Way::SPEAKERS);
        assert!(watch.feed(&sound(200, 0)).is_none());
        assert!(watch.feed(&sound(30, 5_000)).is_none());
        watch.voiced();
        assert!(watch.feed(&sound(62, 5_000)).is_none());
        assert!(watch.feed(&sound(37, 5_000)).is_none());
        assert!(watch.feed(&sound(1, 5_000)).is_some());
    }

    #[test]
    fn a_headset_keeps_what_it_heard_when_the_voice_begins() {
        let mut watch = loud_watch(Way::HEADSET);
        assert!(watch.feed(&sound(29, 5_000)).is_none());
        watch.voiced();
        assert!(watch.feed(&sound(1, 5_000)).is_some());
    }

    #[test]
    fn a_confirmed_voice_comes_with_the_last_second_and_a_half_and_what_followed() {
        let mut watch = loud_watch(Way::HEADSET);
        assert!(watch.feed(&sound(200, 7)).is_none());
        let mut block = sound(30, 5_000);
        block.extend(sound(2, 9));
        let heard = watch.feed(&block).expect("a voice");
        assert_eq!(heard.len(), SECOND * 3 / 2 + 2 * FRAME);
        assert_eq!(
            heard.iter().filter(|sample| **sample == 5_000).count(),
            30 * FRAME
        );
        assert!(heard.ends_with(&sound(2, 9)));
    }

    #[test]
    fn a_hushed_watch_counts_no_voice() {
        let mut watch = loud_watch(Way::HEADSET);
        watch.hush(hush_samples(500));
        assert!(watch.feed(&sound(SECOND * 3 / 5 / FRAME, 5_000)).is_none());
        assert!(watch.best_ms() < 200);
    }

    fn button(silence: u32, longest: u32) -> Ears {
        loud(Listening::Button(Limits::new(Some(silence), Some(longest))))
    }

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
        let mut ears = loud(BUTTON);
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
    fn ends_after_six_seconds_of_silence() {
        let mut ears = loud(BUTTON);
        assert!(matches!(ears.feed(&sound(20, 5_000)), Turn::Going));
        let (silence, over) = until_over(&mut ears, 0);
        assert!((6 * SECOND..6 * SECOND + FRAME).contains(&silence));
        assert_eq!(spoken(over).len(), 20 * FRAME + silence);
    }

    #[test]
    fn a_stop_of_the_button_sends_all_of_the_silence() {
        for silent in [2 * SECOND / FRAME, 10] {
            let mut ears = loud(BUTTON);
            assert!(matches!(ears.feed(&sound(20, 5_000)), Turn::Going));
            assert!(matches!(ears.feed(&sound(silent, 0)), Turn::Going));
            assert_eq!(spoken(ears.stop()).len(), (20 + silent) * FRAME);
        }
    }

    #[test]
    fn a_soft_ending_is_sent_whole_and_does_not_delay_the_end() {
        for (listening, millis) in [(BUTTON, 6_000), (FREE, 1_500)] {
            let mut ears = loud(listening);
            assert!(matches!(ears.feed(&sound(20, 5_000)), Turn::Going));
            assert!(matches!(ears.feed(&sound(1, 0)), Turn::Going));
            for _ in 0..10 {
                assert!(matches!(ears.feed(&sound(2, 7_000)), Turn::Going));
                assert!(matches!(ears.feed(&sound(1, 0)), Turn::Going));
            }
            let (silence, over) = until_over(&mut ears, 0);
            let wanted = SECOND / 1_000 * millis - 31 * FRAME;
            assert!((wanted..wanted + FRAME).contains(&silence), "{millis}");
            let sent = if listening.free() {
                50 * FRAME + KEPT_AFTER
            } else {
                51 * FRAME + silence
            };
            assert_eq!(spoken(over).len(), sent, "{millis}");
        }
    }

    #[test]
    fn a_single_noise_neither_starts_nor_prolongs() {
        let mut ears = loud(BUTTON);
        for _ in 0..50 {
            assert!(matches!(ears.feed(&sound(2, 5_000)), Turn::Going));
            assert!(matches!(ears.feed(&sound(2, 0)), Turn::Going));
        }
        assert!(matches!(ears.stop(), Turn::Nothing));

        let mut ears = loud(BUTTON);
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
        assert!(frames * FRAME < 6 * SECOND + FRAME);
        assert!(matches!(over, Turn::Done(_)));
    }

    #[test]
    fn gives_up_when_nobody_speaks() {
        let (silence, over) = until_over(&mut loud(BUTTON), 0);
        assert!((6 * SECOND..6 * SECOND + FRAME).contains(&silence));
        assert!(matches!(over, Turn::Nothing));
    }

    #[test]
    fn stops_at_five_minutes_with_what_it_holds() {
        let (length, over) = until_over(&mut loud(BUTTON), 5_000);
        assert!((LONGEST..LONGEST + FRAME).contains(&length));
        assert_eq!(spoken(over).len(), length);
    }

    #[test]
    fn ends_after_the_chosen_silence() {
        for seconds in [3, 6, 10] {
            let mut ears = button(seconds, 300);
            assert!(matches!(ears.feed(&sound(20, 5_000)), Turn::Going));
            let (silence, over) = until_over(&mut ears, 0);
            let wanted = seconds as usize * SECOND;
            assert!((wanted..wanted + FRAME).contains(&silence), "{seconds}");
            assert!(matches!(over, Turn::Done(_)), "{seconds}");
        }
    }

    #[test]
    fn waits_six_seconds_for_a_first_word_and_longer_only_with_a_longer_silence() {
        for (silence, wanted) in [(3, 6), (6, 6), (10, 10)] {
            let (waited, over) = until_over(&mut button(silence, 300), 0);
            let wanted = wanted * SECOND;
            assert!((wanted..wanted + FRAME).contains(&waited), "{silence}");
            assert!(matches!(over, Turn::Nothing), "{silence}");
        }
    }

    #[test]
    fn stops_at_the_chosen_length() {
        for seconds in [120, 600] {
            let (length, over) = until_over(&mut button(6, seconds), 5_000);
            let wanted = seconds as usize * SECOND;
            assert!((wanted..wanted + FRAME).contains(&length), "{seconds}");
            assert_eq!(spoken(over).len(), length, "{seconds}");
        }
    }

    #[test]
    fn keeps_the_limits_within_their_bounds() {
        let limits = |silence, longest| {
            let limits = Limits::new(silence, longest);
            (limits.silence(), limits.longest())
        };
        assert_eq!(limits(None, None), (6, 300));
        assert_eq!(limits(Some(0), Some(0)), (3, 120));
        assert_eq!(limits(Some(3), Some(600)), (3, 600));
        assert_eq!(limits(Some(u32::MAX), Some(u32::MAX)), (10, 600));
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
    fn free_listening_ends_a_sentence_after_the_chosen_silence_and_takes_the_next_one() {
        for millis in [1_000, 1_500, 2_000, 3_000] {
            let mut ears = loud(Listening::Free(FreeSilence::new(Some(millis))));
            for _ in 0..2 {
                assert!(pass(&mut ears, 30, 5_000).is_empty());
                let (silence, over) = until_over(&mut ears, 0);
                let wanted = SECOND / 1_000 * millis as usize;
                assert!((wanted..wanted + FRAME).contains(&silence), "{millis}");
                assert_eq!(spoken(over).len(), 30 * FRAME + KEPT_AFTER, "{millis}");
            }
        }
    }

    #[test]
    fn a_silence_that_is_not_offered_is_one_and_a_half_seconds() {
        for (asked, kept) in [
            (None, 1_500),
            (Some(0), 1_500),
            (Some(1_000), 1_000),
            (Some(1_200), 1_500),
            (Some(1_500), 1_500),
            (Some(2_000), 2_000),
            (Some(3_000), 3_000),
            (Some(u32::MAX), 1_500),
        ] {
            assert_eq!(FreeSilence::new(asked).millis(), kept, "{asked:?}");
        }
    }

    #[test]
    fn the_tail_cut_from_a_sentence_takes_nothing_from_the_next_one() {
        let mut ears = loud(FREE);
        let mut block = sound(30, 5_000);
        block.extend(sound(2 * SECOND / FRAME, 0));
        block.extend(sound(30, 7_000));
        block.extend(sound(2 * SECOND / FRAME, 0));
        let first = spoken(ears.feed(&block));
        assert_eq!(first.len(), 30 * FRAME + KEPT_AFTER);
        assert!(first.ends_with(&vec![0; KEPT_AFTER]));
        let second = spoken(ears.feed(&[]));
        let words = second.iter().filter(|sample| **sample == 7_000).count();
        assert_eq!(words, 30 * FRAME);
        assert!(second.ends_with(&vec![0; KEPT_AFTER]));
        assert!(matches!(ears.feed(&[]), Turn::Going));
    }

    #[test]
    fn free_listening_outlasts_ten_minutes_of_silence() {
        let mut ears = loud(FREE);
        for _ in 0..600 * SECOND / FRAME {
            assert!(matches!(ears.feed(&sound(1, 0)), Turn::Going));
        }
        pass(&mut ears, 30, 5_000);
        let (_, over) = until_over(&mut ears, 0);
        assert!(spoken(over).len() < 3 * SECOND);
    }

    #[test]
    fn free_listening_drops_a_voice_of_200_milliseconds() {
        let mut ears = loud(FREE);
        pass(&mut ears, SECOND / 5 / FRAME, 5_000);
        let (_, over) = until_over(&mut ears, 0);
        assert!(matches!(over, Turn::Nothing));
    }

    #[test]
    fn free_listening_cuts_a_sentence_at_five_minutes_and_goes_on() {
        let mut ears = loud(FREE);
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
        let mut ears = loud(FREE);
        let mut block = sound(30, 5_000);
        block.extend(sound(3 * SECOND / FRAME, 0));
        block.extend(sound(30, 5_000));
        block.extend(sound(3 * SECOND / FRAME, 0));
        assert!(matches!(ears.feed(&block), Turn::Done(_)));
        assert!(matches!(ears.feed(&[]), Turn::Done(_)));
        assert!(matches!(ears.feed(&[]), Turn::Going));
    }

    #[test]
    fn hushed_samples_never_start_speech() {
        for listening in [BUTTON, FREE] {
            let mut ears = loud(listening);
            ears.hush(hush_samples(250));
            assert!(matches!(ears.feed(&sound(15, 5_000)), Turn::Going));
            assert!(matches!(ears.stop(), Turn::Nothing), "hushed");
        }
        assert_eq!(hush_samples(250), SECOND / 4);
    }

    #[test]
    fn a_hush_loses_neither_the_sentence_begun_before_it_nor_the_next_one() {
        let mut ears = loud(FREE);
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
    fn a_hush_as_long_as_each_sound_of_the_application_keeps_it_from_the_detector() {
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
            let mut ears = Ears::new(FREE);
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
            let mut ears = Ears::new(BUTTON);
            assert!(matches!(ears.feed(&sound), Turn::Nothing));
        }
    }
}
