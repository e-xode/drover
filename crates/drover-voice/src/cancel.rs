use crate::microphone::Block;
use crate::wav::SAMPLE_RATE;
use drover_core::CoreError;
use sonora_aec3::block::Block as Sixtyfour;
use sonora_aec3::block_framer::BlockFramer;
use sonora_aec3::block_processor::BlockProcessor;
use sonora_aec3::common::SUB_FRAME_LENGTH;
use sonora_aec3::config::EchoCanceller3Config;
use sonora_aec3::frame_blocker::FrameBlocker;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const FRAME: usize = SAMPLE_RATE as usize / 100;
const PATIENCE: Duration = Duration::from_millis(60);
const FORGOTTEN: Duration = Duration::from_secs(1);
const MOST_AHEAD: usize = 100;
const SATURATED: u16 = 32_700;

pub(crate) enum Sound {
    Microphone(Block),
    Played(Block),
    ReadingOver,
}

struct Pair {
    heard: Block,
    played: Block,
}

#[derive(Default)]
struct Pairs {
    heard_rest: Vec<i16>,
    played_rest: Vec<i16>,
    waiting: VecDeque<(Instant, Block)>,
    ahead: VecDeque<Block>,
    ready: VecDeque<Pair>,
    began: bool,
    aligned: bool,
    owed: usize,
    owing_since: Option<Instant>,
}

fn frames(rest: &mut Vec<i16>, block: &[i16]) -> Vec<Block> {
    rest.extend_from_slice(block);
    let whole = rest.len() - rest.len() % FRAME;
    let cut = rest[..whole].chunks(FRAME).map(<[i16]>::to_vec).collect();
    rest.drain(..whole);
    cut
}

impl Pairs {
    fn heard(&mut self, block: &[i16], now: Instant) {
        self.began = true;
        for frame in frames(&mut self.heard_rest, block) {
            self.waiting.push_back((now, frame));
        }
        self.match_up();
    }

    fn played(&mut self, block: &[i16], now: Instant) {
        if !self.began {
            return;
        }
        self.forgive(now);
        for frame in frames(&mut self.played_rest, block) {
            if self.owed > 0 {
                self.owed -= 1;
            } else {
                self.ahead.push_back(frame);
            }
        }
        if self.owed == 0 {
            self.owing_since = None;
        }
        if !self.aligned && !self.ahead.is_empty() {
            while self.waiting.len() > self.ahead.len() {
                self.go_without();
            }
            self.aligned = true;
        }
        self.match_up();
        while self.ahead.len() > MOST_AHEAD {
            self.ahead.pop_front();
        }
    }

    fn next(&mut self, now: Instant) -> Option<Pair> {
        while self.deadline().is_some_and(|deadline| now >= deadline) {
            self.go_without();
            if self.aligned {
                self.owed += 1;
                self.owing_since.get_or_insert(now);
            }
        }
        self.forgive(now);
        self.ready.pop_front()
    }

    fn deadline(&self) -> Option<Instant> {
        self.waiting.front().map(|(since, _)| *since + PATIENCE)
    }

    fn rest(self) -> Block {
        self.waiting
            .into_iter()
            .flat_map(|(_, frame)| frame)
            .chain(self.heard_rest)
            .collect()
    }

    fn forgive(&mut self, now: Instant) {
        let unpaid = self
            .owing_since
            .is_some_and(|since| now.duration_since(since) >= FORGOTTEN);
        if unpaid {
            self.owed = 0;
            self.owing_since = None;
            self.aligned = false;
        }
    }

    fn go_without(&mut self) {
        if let Some((_, heard)) = self.waiting.pop_front() {
            self.ready.push_back(Pair {
                heard,
                played: vec![0; FRAME],
            });
        }
    }

    fn match_up(&mut self) {
        while !self.waiting.is_empty() && !self.ahead.is_empty() {
            if let (Some((_, heard)), Some(played)) =
                (self.waiting.pop_front(), self.ahead.pop_front())
            {
                self.ready.push_back(Pair { heard, played });
            }
        }
    }
}

struct Canceller {
    processor: BlockProcessor,
    render_blocker: FrameBlocker,
    render_block: Sixtyfour,
    capture_blocker: FrameBlocker,
    capture_block: Sixtyfour,
    framer: BlockFramer,
    half: Vec<Vec<Vec<f32>>>,
}

fn load(half: &mut [Vec<Vec<f32>>], samples: &[i16]) {
    for (slot, sample) in half[0][0].iter_mut().zip(samples) {
        *slot = f32::from(*sample);
    }
}

impl Canceller {
    fn new() -> Self {
        let config = EchoCanceller3Config::default();
        Self {
            processor: BlockProcessor::new(&config, SAMPLE_RATE as usize, 1, 1),
            render_blocker: FrameBlocker::new(1, 1),
            render_block: Sixtyfour::new(1, 1),
            capture_blocker: FrameBlocker::new(1, 1),
            capture_block: Sixtyfour::new(1, 1),
            framer: BlockFramer::new(1, 1),
            half: vec![vec![vec![0.0; SUB_FRAME_LENGTH]]],
        }
    }

    fn clean(&mut self, pair: &Pair) -> Block {
        self.render(&pair.played);
        self.capture(&pair.heard)
    }

    fn render(&mut self, played: &[i16]) {
        for samples in played.as_chunks::<SUB_FRAME_LENGTH>().0 {
            load(&mut self.half, samples);
            self.render_blocker
                .insert_owned_sub_frame_and_extract_block(&self.half, &mut self.render_block);
            self.processor.buffer_render(&self.render_block);
        }
        if self.render_blocker.is_block_available() {
            self.render_blocker.extract_block(&mut self.render_block);
            self.processor.buffer_render(&self.render_block);
        }
    }

    fn capture(&mut self, heard: &[i16]) -> Block {
        let saturated = heard
            .iter()
            .any(|sample| sample.unsigned_abs() >= SATURATED);
        let mut cleaned = Vec::with_capacity(heard.len());
        for samples in heard.as_chunks::<SUB_FRAME_LENGTH>().0 {
            load(&mut self.half, samples);
            self.capture_blocker
                .insert_owned_sub_frame_and_extract_block(&self.half, &mut self.capture_block);
            self.processor
                .process_capture(false, saturated, None, &mut self.capture_block);
            self.framer
                .insert_block_and_extract_sub_frame(&self.capture_block, &mut self.half);
            cleaned.extend(self.half[0][0].iter().map(|sample| sample.round() as i16));
        }
        if self.capture_blocker.is_block_available() {
            self.capture_blocker.extract_block(&mut self.capture_block);
            self.processor
                .process_capture(false, saturated, None, &mut self.capture_block);
            self.framer.insert_block(&self.capture_block);
        }
        cleaned
    }
}

pub(crate) fn start(cleaned: Sender<Block>) -> Result<Sender<Sound>, CoreError> {
    let (sounds, arriving) = channel();
    std::thread::Builder::new()
        .name("echo-canceller".to_string())
        .spawn(move || cancel(&arriving, &cleaned))
        .map_err(|err| {
            eprintln!("{err}");
            CoreError::MicrophoneUnavailable
        })?;
    Ok(sounds)
}

fn cancel(sounds: &Receiver<Sound>, cleaned: &Sender<Block>) {
    let mut pairs = Pairs::default();
    let mut canceller = Canceller::new();
    loop {
        let sound = match pairs.deadline() {
            Some(deadline) => {
                sounds.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => sounds.recv().map_err(RecvTimeoutError::from),
        };
        match sound {
            Ok(Sound::Microphone(block)) => pairs.heard(&block, Instant::now()),
            Ok(Sound::Played(block)) => pairs.played(&block, Instant::now()),
            Ok(Sound::ReadingOver) => return pass_through(pairs.rest(), sounds, cleaned),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Some(pair) = pairs.next(Instant::now()) {
            if cleaned.send(canceller.clean(&pair)).is_err() {
                return;
            }
        }
    }
}

fn pass_through(rest: Block, sounds: &Receiver<Sound>, cleaned: &Sender<Block>) {
    let later = sounds.iter().filter_map(|sound| match sound {
        Sound::Microphone(block) => Some(block),
        Sound::Played(_) | Sound::ReadingOver => None,
    });
    for block in std::iter::once(rest).chain(later) {
        if cleaned.send(block).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{Watch, Way};

    const SECOND: usize = SAMPLE_RATE as usize;
    const ECHO_DELAY: usize = SECOND / 20;
    const SOON: Duration = Duration::from_secs(3);

    fn numbered(number: i16) -> Block {
        vec![number; FRAME]
    }

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    fn taken(pairs: &mut Pairs, now: Instant) -> Vec<(i16, i16)> {
        std::iter::from_fn(|| pairs.next(now))
            .map(|pair| (pair.heard[0], pair.played[0]))
            .collect()
    }

    #[test]
    fn frames_pair_one_to_one_whatever_the_size_of_the_blocks() {
        let now = Instant::now();
        let mut pairs = Pairs::default();
        let heard = [numbered(1), numbered(2), numbered(3)].concat();
        let played = [numbered(-1), numbered(-2), numbered(-3)].concat();
        pairs.heard(&heard[..100], now);
        pairs.heard(&heard[100..200], now);
        pairs.played(&played[..200], now);
        pairs.played(&played[200..350], now);
        pairs.heard(&heard[200..], now);
        pairs.played(&played[350..], now);
        assert_eq!(taken(&mut pairs, now), [(1, -1), (2, -2), (3, -3)]);
    }

    #[test]
    fn played_sound_is_waited_for_no_longer_than_sixty_milliseconds() {
        let start = Instant::now();
        let mut pairs = Pairs::default();
        pairs.heard(&numbered(1), start);
        assert_eq!(pairs.deadline(), Some(at(start, 60)));
        assert_eq!(taken(&mut pairs, at(start, 59)), []);
        assert_eq!(taken(&mut pairs, at(start, 60)), [(1, 0)]);
        assert_eq!(pairs.deadline(), None);
    }

    #[test]
    fn late_played_frames_are_discarded_and_the_alignment_holds() {
        let start = Instant::now();
        let mut pairs = Pairs::default();
        pairs.heard(&numbered(1), start);
        pairs.played(&numbered(-1), start);
        pairs.heard(&numbered(2), at(start, 10));
        pairs.heard(&numbered(3), at(start, 20));
        assert_eq!(taken(&mut pairs, at(start, 90)), [(1, -1), (2, 0), (3, 0)]);
        pairs.heard(&numbered(4), at(start, 100));
        pairs.played(
            &[numbered(-2), numbered(-3), numbered(-4)].concat(),
            at(start, 100),
        );
        assert_eq!(taken(&mut pairs, at(start, 100)), [(4, -4)]);
    }

    #[test]
    fn frames_that_never_come_are_forgotten_after_a_second() {
        let start = Instant::now();
        let mut pairs = Pairs::default();
        let mut paired = Vec::new();
        for number in 0..200_i16 {
            let now = at(start, 10 * number as u64);
            pairs.heard(&numbered(number), now);
            if !(10..20).contains(&number) {
                pairs.played(&numbered(number), now);
            }
            paired.extend(taken(&mut pairs, now));
        }
        assert_eq!(paired[..10], (0..10).map(|n| (n, n)).collect::<Vec<_>>());
        assert!(paired.ends_with(&(190..200).map(|n| (n, n)).collect::<Vec<_>>()));
    }

    #[test]
    fn the_first_played_frame_meets_the_newest_microphone_frame() {
        let start = Instant::now();
        let mut pairs = Pairs::default();
        pairs.played(&numbered(-9), start);
        for number in 1..=4 {
            pairs.heard(&numbered(number), at(start, 10 * number as u64));
        }
        pairs.played(&numbered(-1), at(start, 40));
        assert_eq!(
            taken(&mut pairs, at(start, 40)),
            [(1, 0), (2, 0), (3, 0), (4, -1)]
        );
        pairs.heard(&numbered(5), at(start, 50));
        pairs.played(&numbered(-2), at(start, 50));
        assert_eq!(taken(&mut pairs, at(start, 50)), [(5, -2)]);
    }

    fn noise(samples: usize) -> Vec<i16> {
        let mut state = 0x2545_f491_u32;
        let mut smooth = 0.0_f32;
        (0..samples)
            .map(|at| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let white = (state >> 16) as f32 - 32_768.0;
                smooth = 0.6 * smooth + 0.4 * white;
                let syllable = at as f32 / SECOND as f32 * 4.0 * std::f32::consts::TAU;
                (smooth * (0.25 + 0.15 * syllable.sin())) as i16
            })
            .collect()
    }

    fn echo_of(played: &[i16]) -> Vec<i16> {
        (0..played.len())
            .map(|at| at.checked_sub(ECHO_DELAY).map_or(0, |at| played[at] / 2))
            .collect()
    }

    fn voice(samples: usize) -> Vec<i16> {
        (0..samples)
            .map(|at| {
                let seconds = at as f32 / SECOND as f32;
                let turn = seconds * std::f32::consts::TAU;
                let pitch = 140.0 * turn + 4.0 * (3.0 * turn).sin();
                let harmonics: f32 = (1..=12)
                    .map(|rank| (rank as f32 * pitch).sin() / (rank as f32).sqrt())
                    .sum();
                (harmonics * 2_500.0) as i16
            })
            .collect()
    }

    fn cleaned(heard: &[i16], played: &[i16]) -> Vec<i16> {
        let mut canceller = Canceller::new();
        heard
            .as_chunks::<FRAME>()
            .0
            .iter()
            .zip(played.as_chunks::<FRAME>().0)
            .flat_map(|(heard, played)| {
                canceller.clean(&Pair {
                    heard: heard.to_vec(),
                    played: played.to_vec(),
                })
            })
            .collect()
    }

    fn power(samples: &[i16]) -> f64 {
        samples
            .iter()
            .map(|sample| f64::from(*sample).powi(2))
            .sum::<f64>()
            / samples.len() as f64
    }

    #[test]
    fn the_echo_is_lowered_by_twenty_decibels_after_a_second() {
        let played = noise(3 * SECOND);
        let echo = echo_of(&played);
        let out = cleaned(&echo, &played);
        assert_eq!(out.len(), echo.len());
        let lowered = 10.0 * (power(&echo[SECOND..]) / power(&out[SECOND..]).max(1.0)).log10();
        assert!(lowered >= 20.0, "lowered by {lowered:.1} dB");
    }

    fn confirmed_at(heard: &[i16]) -> Option<usize> {
        let mut watch = Watch::with(Way::SPEAKERS, Box::new(|frame| power(frame) > 90_000.0));
        heard
            .chunks(FRAME)
            .position(|block| watch.feed(block).is_some())
            .map(|block| block * FRAME)
    }

    #[test]
    fn a_voice_over_the_echo_still_confirms_the_watch() {
        let played = noise(5 * SECOND);
        let echo = echo_of(&played);
        assert!(confirmed_at(&echo).is_some());
        assert_eq!(confirmed_at(&cleaned(&echo, &played)), None);
        let mut spoken = echo;
        for (heard, said) in spoken[3 * SECOND..].iter_mut().zip(voice(2 * SECOND)) {
            *heard = heard.saturating_add(said);
        }
        let confirmed = confirmed_at(&cleaned(&spoken, &played)).expect("the voice");
        assert!((3 * SECOND..4 * SECOND).contains(&confirmed), "{confirmed}");
    }

    #[test]
    fn the_thread_cleans_then_passes_the_microphone_through_and_closes_with_its_senders() {
        let (cleaned, out) = channel();
        let sounds = start(cleaned).expect("a thread");
        let send = |sound| sounds.send(sound).expect("a canceller");
        send(Sound::Microphone(numbered(0)));
        send(Sound::Played(numbered(0)));
        assert_eq!(out.recv_timeout(SOON).expect("a frame").len(), FRAME);
        send(Sound::Microphone(numbered(0)));
        assert_eq!(out.recv_timeout(SOON).expect("a frame alone").len(), FRAME);
        send(Sound::Microphone(vec![7; 100]));
        send(Sound::ReadingOver);
        assert_eq!(out.recv_timeout(SOON), Ok(vec![7; 100]));
        send(Sound::Played(numbered(9)));
        send(Sound::Microphone(vec![8; 320]));
        assert_eq!(out.recv_timeout(SOON), Ok(vec![8; 320]));
        drop(sounds);
        assert_eq!(out.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
    }
}
