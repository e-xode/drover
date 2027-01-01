use crate::gate::{Gate, Turnstile};
use crate::microphone::{Block, Guard, Microphone};
use crate::service::{Service, VoiceState};
use crate::settings::Transcriber;
use crate::speech::{hush_samples, Ears, Listening, Turn};
use crate::wav;
use drover_core::settings::Language;
use drover_core::CoreError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub(crate) const TICK: Duration = Duration::from_millis(50);
pub(crate) const STALL: Duration = Duration::from_secs(5);

type Heard = Result<Option<String>, CoreError>;

type Ending = Box<dyn FnOnce() + Send>;

struct Captured {
    sound: Result<Option<Vec<i16>>, CoreError>,
    by_itself: bool,
}

pub enum Started {
    Recording,
    Cancelled,
}

enum Outcome {
    Pending,
    Ready(Heard),
    Collected,
}

pub struct Take {
    listening: Listening,
    language: Language,
    hush: AtomicUsize,
    stopped: AtomicBool,
    cancelled: AtomicBool,
    outcome: Mutex<Outcome>,
    settled: Condvar,
}

impl Take {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn outcome(&self) -> std::sync::MutexGuard<'_, Outcome> {
        self.outcome.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(&self, heard: Heard) {
        let mut outcome = self.outcome();
        if matches!(*outcome, Outcome::Pending) {
            *outcome = Outcome::Ready(heard);
            self.settled.notify_all();
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut outcome = self.outcome();
        if !matches!(*outcome, Outcome::Collected) {
            *outcome = Outcome::Ready(Ok(None));
            self.settled.notify_all();
        }
    }

    fn wait(&self) -> Heard {
        let mut outcome = self
            .settled
            .wait_while(self.outcome(), |outcome| {
                matches!(outcome, Outcome::Pending)
            })
            .unwrap_or_else(PoisonError::into_inner);
        match std::mem::replace(&mut *outcome, Outcome::Collected) {
            Outcome::Ready(heard) => heard,
            _ => Ok(None),
        }
    }
}

struct Open {
    guard: Guard,
    _turn: Turnstile,
}

struct Answered(Arc<Take>);

impl Drop for Answered {
    fn drop(&mut self) {
        self.0.settle(Err(CoreError::VoiceFailed));
    }
}

pub struct Dictation {
    pub(crate) service: Arc<Service>,
    current: Mutex<Option<Arc<Take>>>,
    pub(crate) microphone: Arc<Gate>,
    ears: fn(Listening) -> Ears,
    stall: Duration,
}

fn said(turn: Turn) -> Result<Option<Vec<i16>>, CoreError> {
    match turn {
        Turn::Done(samples) => Ok(Some(samples)),
        _ => Err(CoreError::DictationNothing),
    }
}

impl Captured {
    fn asked(sound: Result<Option<Vec<i16>>, CoreError>) -> Self {
        Self {
            sound,
            by_itself: false,
        }
    }

    fn by_itself(turn: Turn) -> Self {
        Self {
            sound: said(turn),
            by_itself: true,
        }
    }
}

fn hear(take: &Take, ears: &mut Ears, block: &[i16]) -> Turn {
    ears.hush(take.hush.swap(0, Ordering::SeqCst));
    ears.feed(block)
}

fn capture(take: &Take, mut ears: Ears, blocks: &Receiver<Block>, stall: Duration) -> Captured {
    let mut last = Instant::now();
    loop {
        if take.cancelled() {
            return Captured::asked(Ok(None));
        }
        if take.stopped.load(Ordering::SeqCst) {
            while let Ok(block) = blocks.try_recv() {
                match hear(take, &mut ears, &block) {
                    Turn::Going => {}
                    over => return Captured::asked(said(over)),
                }
            }
            return Captured::asked(said(ears.stop()));
        }
        match blocks.recv_timeout(TICK) {
            Ok(block) => {
                last = Instant::now();
                match hear(take, &mut ears, &block) {
                    Turn::Going => {}
                    over => return Captured::by_itself(over),
                }
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < stall => {}
            Err(_) => return Captured::asked(Err(CoreError::MicrophoneUnavailable)),
        }
    }
}

impl Dictation {
    pub fn new(service: Arc<Service>) -> Self {
        Self {
            service,
            current: Mutex::default(),
            microphone: Arc::default(),
            ears: Ears::new,
            stall: STALL,
        }
    }

    fn current(&self) -> Option<Arc<Take>> {
        self.current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn drop_take(&self, take: &Arc<Take>) {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if current.as_ref().is_some_and(|held| Arc::ptr_eq(held, take)) {
            current.take();
        }
    }

    pub fn begin(&self, listening: Listening, language: Language) -> Arc<Take> {
        let take = Arc::new(Take {
            listening,
            language,
            hush: AtomicUsize::new(0),
            stopped: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            outcome: Mutex::new(Outcome::Pending),
            settled: Condvar::new(),
        });
        let former = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(take.clone());
        if let Some(former) = former {
            former.cancel();
        }
        take
    }

    pub fn open(
        &self,
        take: &Arc<Take>,
        microphone: &dyn Microphone,
        ending: impl FnOnce() + Send + 'static,
    ) -> Result<Started, CoreError> {
        let started = self.start(take, microphone, Box::new(ending));
        if !matches!(started, Ok(Started::Recording)) {
            self.drop_take(take);
        }
        started
    }

    fn start(
        &self,
        take: &Arc<Take>,
        microphone: &dyn Microphone,
        ending: Ending,
    ) -> Result<Started, CoreError> {
        self.service.ready()?;
        let Some(turn) = Gate::enter(&self.microphone, || take.cancelled()) else {
            return Ok(Started::Cancelled);
        };
        let (sender, blocks) = channel();
        let open = Open {
            guard: microphone.open(sender)?,
            _turn: turn,
        };
        if take.cancelled() {
            return Ok(Started::Cancelled);
        }
        self.listen(take.clone(), open, blocks, ending);
        Ok(Started::Recording)
    }

    fn listen(&self, take: Arc<Take>, open: Open, blocks: Receiver<Block>, ending: Ending) {
        let service = self.service.clone();
        let ears = (self.ears)(take.listening);
        let stall = self.stall;
        std::thread::spawn(move || {
            let _answered = Answered(take.clone());
            let captured = capture(&take, ears, &blocks, stall);
            let Open { guard, _turn } = open;
            drop(guard);
            drop(_turn);
            if captured.by_itself && !take.cancelled() {
                ending();
            }
            let heard = captured.sound.and_then(|sound| {
                let Some(samples) = sound else {
                    return Ok(None);
                };
                let sound = wav::encode(&samples);
                drop(samples);
                let text = service.transcribe_if(sound, take.language, || !take.cancelled())?;
                Ok(Some(text).filter(|text| !text.is_empty()))
            });
            take.settle(heard);
        });
    }

    pub fn running(&self) -> bool {
        self.current().is_some()
    }

    pub fn heard(&self) -> Option<Heard> {
        let take = self.current()?;
        let heard = take.wait();
        self.drop_take(&take);
        Some(heard)
    }

    pub fn hush(&self, millis: u32) {
        if let Some(take) = self.current() {
            take.hush.fetch_max(hush_samples(millis), Ordering::SeqCst);
        }
    }

    pub fn stop(&self) -> bool {
        self.current()
            .inspect(|take| take.stopped.store(true, Ordering::SeqCst))
            .is_some()
    }

    pub fn cancel(&self) -> bool {
        self.current().inspect(|take| take.cancel()).is_some()
    }

    pub fn choose(&self, transcriber: Transcriber) -> Result<VoiceState, CoreError> {
        let chosen = self.service.choose(transcriber);
        self.cancel();
        chosen
    }

    pub fn forget(&self) {
        let former = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(former) = former {
            former.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone::Line;
    use crate::speech::tests::{loud, BUTTON};
    use crate::stub::{speech, Answer, Cell, Server, Voice, KEY};
    use drover_core::keys::Secret;
    use std::sync::mpsc::Sender;

    struct Set {
        _folder: tempfile::TempDir,
        server: Server,
        service: Arc<Service>,
        dictation: Dictation,
    }

    fn set(answer: Answer) -> Set {
        let folder = tempfile::tempdir().expect("a folder");
        let server = Server::start(answer);
        let service = Arc::new(server.service(folder.path(), &Cell::default()));
        service
            .set_address(&server.address, "")
            .expect("an address");
        service
            .set_key(Some(Secret::new(KEY.as_bytes().to_vec())), &server.address)
            .expect("a key");
        service.choose(Transcriber::Server).expect("a choice");
        let mut dictation = Dictation::new(service.clone());
        dictation.ears = loud;
        Set {
            _folder: folder,
            server,
            service,
            dictation,
        }
    }

    fn start(set: &Set, microphone: &Voice) -> Result<Started, CoreError> {
        let take = set.dictation.begin(BUTTON, Language::Auto);
        set.dictation.open(&take, microphone, || {})
    }

    fn told(set: &Set, microphone: &Voice) -> Receiver<usize> {
        let (ending, endings) = channel();
        let watched = microphone.clone();
        let take = set.dictation.begin(BUTTON, Language::Auto);
        let started = set.dictation.open(&take, microphone, move || {
            let _ = ending.send(watched.open_now());
        });
        assert!(matches!(started, Ok(Started::Recording)));
        endings
    }

    fn recording(set: &Set, microphone: &Voice) {
        assert!(matches!(start(set, microphone), Ok(Started::Recording)));
    }

    fn code(heard: Option<Heard>) -> &'static str {
        match heard {
            Some(Err(err)) => err.code(),
            _ => "",
        }
    }

    fn text(heard: Option<Heard>) -> Option<String> {
        heard.and_then(Result::ok).flatten()
    }

    #[derive(Default)]
    struct Phone(Mutex<Option<Line>>);

    impl Phone {
        fn line(&self) -> Line {
            let line = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            line.clone().expect("an open line")
        }
    }

    struct Silent;

    impl crate::microphone::Held for Silent {}

    impl Microphone for Phone {
        fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Line::new(blocks));
            Ok(Box::new(Silent))
        }
    }

    fn on_a_phone(set: &Set) -> Line {
        let phone = Phone::default();
        let take = set.dictation.begin(BUTTON, Language::Auto);
        let started = set.dictation.open(&take, &phone, || {});
        assert!(matches!(started, Ok(Started::Recording)));
        let line = phone.line();
        say(&line);
        line
    }

    fn say(line: &Line) {
        for block in speech() {
            let sound: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
            line.sound(&sound);
        }
    }

    #[test]
    fn the_sound_of_a_phone_brings_the_text() {
        let set = set(Answer::text("yes"));
        let _line = on_a_phone(&set);
        set.dictation.stop();
        assert_eq!(text(set.dictation.heard()).as_deref(), Some("yes"));
    }

    #[test]
    fn a_phone_that_takes_the_microphone_back_drops_the_words() {
        for event in ["left", "stopped"] {
            let set = set(Answer::text("yes"));
            on_a_phone(&set).ended(Some(event), || {
                set.dictation.cancel();
            });
            assert!(matches!(set.dictation.heard(), Some(Ok(None))), "{event}");
            assert!(set.server.requests().is_empty(), "{event}");
        }
    }

    #[test]
    fn a_microphone_lost_on_a_phone_is_said() {
        let set = set(Answer::text("yes"));
        on_a_phone(&set).ended(Some("microphone_unavailable"), || {
            set.dictation.cancel();
        });
        assert_eq!(code(set.dictation.heard()), "microphone_unavailable");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_hushed_dictation_does_not_hear_what_comes_during_the_hush() {
        let set = set(Answer::text("yes"));
        let phone = Phone::default();
        let take = set.dictation.begin(BUTTON, Language::Auto);
        let started = set.dictation.open(&take, &phone, || {});
        assert!(matches!(started, Ok(Started::Recording)));
        set.dictation.hush(500);
        say(&phone.line());
        set.dictation.stop();
        assert_eq!(code(set.dictation.heard()), "dictation_nothing");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_tap_ends_the_capture_and_brings_the_text() {
        let set = set(Answer::text("run the tests"));
        let microphone = Voice::says(speech());
        recording(&set, &microphone);
        assert!(set.dictation.stop());
        assert_eq!(
            text(set.dictation.heard()).as_deref(),
            Some("run the tests")
        );
        assert_eq!(microphone.open_now(), 0);
        assert_eq!(set.server.requests().len(), 1);
        assert!(!set.dictation.running());
        assert!(set.dictation.heard().is_none());
    }

    #[test]
    fn a_long_silence_ends_the_capture_by_itself() {
        let set = set(Answer::text("yes"));
        let mut sound = speech();
        sound.push(vec![0; 16_000 * 7]);
        recording(&set, &Voice::says(sound));
        assert_eq!(text(set.dictation.heard()).as_deref(), Some("yes"));
    }

    #[test]
    fn without_speech_nothing_is_sent() {
        let set = set(Answer::text("yes"));
        let microphone = Voice::says(vec![vec![0; 16_000]]);
        recording(&set, &microphone);
        set.dictation.stop();
        assert_eq!(code(set.dictation.heard()), "dictation_nothing");
        assert!(set.server.requests().is_empty());
        assert_eq!(microphone.open_now(), 0);
    }

    #[test]
    fn an_empty_text_brings_nothing_and_no_error() {
        let set = set(Answer::text(" \n"));
        recording(&set, &Voice::says(speech()));
        set.dictation.stop();
        assert!(matches!(set.dictation.heard(), Some(Ok(None))));
        assert_eq!(set.server.requests().len(), 1);
    }

    #[test]
    fn a_cancel_closes_the_microphone_and_sends_nothing() {
        let set = set(Answer::text("yes"));
        let microphone = Voice::says(speech());
        recording(&set, &microphone);
        assert!(set.dictation.cancel());
        assert!(matches!(set.dictation.heard(), Some(Ok(None))));
        recording(&set, &Voice::says(speech()));
        assert!(set.server.requests().is_empty());
        assert_eq!(microphone.open_now(), 0);
        set.dictation.forget();
    }

    #[test]
    fn a_cancel_during_the_request_resolves_what_was_waiting_at_once() {
        let set = set(Answer::Silence);
        recording(&set, &Voice::says(speech()));
        set.dictation.stop();
        std::thread::scope(|scope| {
            let (answered, answers) = channel();
            let dictation = &set.dictation;
            scope.spawn(move || answered.send(matches!(dictation.heard(), Some(Ok(None)))));
            set.server.wait_for_a_request();
            assert!(answers.recv_timeout(Duration::from_millis(100)).is_err());
            assert!(dictation.cancel());
            assert_eq!(answers.recv_timeout(Duration::from_secs(1)), Ok(true));
        });
        let asked = Instant::now();
        recording(&set, &Voice::says(speech()));
        assert!(asked.elapsed() < Duration::from_secs(1));
        set.dictation.forget();
    }

    #[test]
    fn choosing_another_transcriber_drops_the_recording() {
        let set = set(Answer::text("yes"));
        let microphone = Voice::says(speech());
        recording(&set, &microphone);
        assert!(set.dictation.choose(Transcriber::Off).is_ok());
        assert!(matches!(set.dictation.heard(), Some(Ok(None))));
        let asked = Instant::now();
        while microphone.open_now() > 0 {
            assert!(asked.elapsed() < Duration::from_secs(1), "still recording");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(set.server.requests().is_empty());
        let started = start(&set, &Voice::says(speech()));
        assert!(matches!(started, Err(CoreError::DictationUnavailable)));
    }

    #[test]
    fn says_it_is_ending_when_it_stops_by_itself() {
        let set = set(Answer::Silence);
        let mut sound = speech();
        sound.push(vec![0; 16_000 * 7]);
        let endings = told(&set, &Voice::says(sound));
        assert_eq!(endings.recv_timeout(Duration::from_secs(5)), Ok(0));
        set.server.wait_for_a_request();
        set.dictation.forget();

        let endings = told(&set, &Voice::says(vec![vec![0; 16_000 * 7]]));
        assert_eq!(endings.recv_timeout(Duration::from_secs(5)), Ok(0));
        assert_eq!(code(set.dictation.heard()), "dictation_nothing");
    }

    #[test]
    fn says_nothing_of_an_ending_that_was_asked_for() {
        let set = set(Answer::text("yes"));
        let endings = told(&set, &Voice::says(speech()));
        set.dictation.stop();
        assert_eq!(text(set.dictation.heard()).as_deref(), Some("yes"));
        assert!(endings.recv().is_err());

        let endings = told(&set, &Voice::says(speech()));
        set.dictation.cancel();
        assert!(endings.recv_timeout(Duration::from_secs(5)).is_err());

        let endings = told(&set, &Voice::lost());
        assert_eq!(code(set.dictation.heard()), "microphone_unavailable");
        assert!(endings.recv().is_err());
    }

    #[test]
    fn a_cancel_before_the_microphone_opens_leaves_it_closed() {
        let set = set(Answer::text("yes"));
        let microphone = Voice::says(speech());
        let take = set.dictation.begin(BUTTON, Language::Auto);
        set.dictation.cancel();
        let started = set.dictation.open(&take, &microphone, || {});
        assert!(matches!(started, Ok(Started::Cancelled)));
        assert_eq!(microphone.opened(), 0);
        assert!(!set.dictation.running());
    }

    #[test]
    fn a_new_dictation_gives_up_the_former_one() {
        let set = set(Answer::text("yes"));
        let former = Voice::says(speech());
        recording(&set, &former);
        recording(&set, &Voice::says(speech()));
        assert_eq!(former.open_now(), 0);
        set.dictation.stop();
        assert_eq!(text(set.dictation.heard()).as_deref(), Some("yes"));
    }

    #[test]
    fn a_lost_microphone_is_said() {
        let set = set(Answer::text("yes"));
        recording(&set, &Voice::lost());
        assert_eq!(code(set.dictation.heard()), "microphone_unavailable");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_microphone_gone_quiet_is_lost() {
        let mut set = set(Answer::text("yes"));
        set.dictation.stall = Duration::from_millis(200);
        let microphone = Voice::says(Vec::new());
        recording(&set, &microphone);
        assert_eq!(code(set.dictation.heard()), "microphone_unavailable");
        assert_eq!(microphone.open_now(), 0);
    }

    #[test]
    fn a_microphone_that_does_not_open_is_said() {
        let set = set(Answer::text("yes"));
        let started = start(&set, &Voice::broken());
        assert!(matches!(started, Err(CoreError::MicrophoneUnavailable)));
        assert!(!set.dictation.running());
    }

    #[test]
    fn a_refused_key_is_said_before_the_microphone_opens() {
        let set = set(Answer::status(401));
        assert_eq!(
            set.service.test().err().map(|err| err.code()),
            Some("voice_key_refused")
        );
        let microphone = Voice::says(speech());
        let started = start(&set, &microphone);
        assert!(matches!(started, Err(CoreError::VoiceKeyRefused)));
        assert_eq!(microphone.opened(), 0);
    }
}
