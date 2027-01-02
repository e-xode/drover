use crate::dictation::{Dictation, Started, Take, STALL, TICK};
use crate::gate::{Gate, Turnstile};
use crate::microphone::{Block, Guard, Microphone};
use crate::service::Service;
use crate::settings::Transcriber;
use crate::speech::{hush_samples, Ears, FreeSilence, Listening, Turn, Watch, Way};
use crate::wav;
use drover_core::settings::Language;
use drover_core::CoreError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const MOST_WAITING: usize = 5;
const WATCHED_STEP_MS: u32 = 100;
const LONGEST_WATCH: Duration = Duration::from_secs(180);

#[derive(Debug)]
pub enum End {
    Stopped,
    Left,
    Failed(CoreError),
}

#[derive(Debug)]
pub enum Told {
    Hearing(bool),
    Transcribing(bool),
    Sentence(String),
    Failed(CoreError),
    Watched(u32),
    Interrupted,
    Ended(End),
}

pub struct Reading {
    pub way: Way,
    pub goes_on: bool,
    pub same_output: Box<dyn Fn() -> bool + Send>,
}

struct Watching {
    watch: Watch,
    goes_on: bool,
    same_output: Box<dyn Fn() -> bool + Send>,
    longest: Duration,
}

enum Overheard {
    Voice(Vec<i16>),
    GivenUp,
    Over,
}

type Tell = Box<dyn Fn(Told) + Send + Sync>;

pub struct Session {
    language: Language,
    silence: FreeSilence,
    hush: AtomicUsize,
    voiced: AtomicBool,
    over: Mutex<bool>,
    teller: Tell,
}

impl Session {
    fn over_lock(&self) -> MutexGuard<'_, bool> {
        self.over.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn over(&self) -> bool {
        *self.over_lock()
    }

    fn tell(&self, told: Told) {
        let over = self.over_lock();
        if !*over {
            (self.teller)(told);
        }
    }

    fn close(&self, last: Option<Told>) -> bool {
        let mut over = self.over_lock();
        if *over {
            return false;
        }
        *over = true;
        if let Some(told) = last {
            (self.teller)(told);
        }
        true
    }

    fn end(&self, why: End) -> bool {
        self.close(Some(Told::Ended(why)))
    }
}

struct Answered(Arc<Session>);

impl Drop for Answered {
    fn drop(&mut self) {
        self.0.end(End::Failed(CoreError::VoiceFailed));
    }
}

struct Open {
    guard: Guard,
    _turn: Turnstile,
}

fn ends_listening(err: &CoreError) -> bool {
    matches!(
        err,
        CoreError::DictationUnavailable
            | CoreError::VoiceAddress
            | CoreError::VoiceKeyRefused
            | CoreError::VoiceKeyMissing
            | CoreError::VoicePaused
    )
}

fn queue(session: &Session, sentences: &SyncSender<Vec<i16>>, sentence: Vec<i16>) {
    if sentences.try_send(sentence).is_err() {
        session.tell(Told::Failed(CoreError::VoiceFailed));
    }
}

fn note(session: &Session, hearing: &mut bool, speaking: bool) {
    if *hearing != speaking {
        *hearing = speaking;
        session.tell(Told::Hearing(speaking));
    }
}

fn hear(
    session: &Session,
    ears: &mut Ears,
    block: &[i16],
    sentences: &SyncSender<Vec<i16>>,
    hearing: &mut bool,
) {
    let mut turn = ears.feed(block);
    loop {
        match turn {
            Turn::Going => break,
            Turn::Done(samples) => {
                note(session, hearing, ears.speaking());
                queue(session, sentences, samples);
            }
            Turn::Nothing => {}
        }
        turn = ears.feed(&[]);
    }
    note(session, hearing, ears.speaking());
}

fn next_block(
    session: &Session,
    blocks: &Receiver<Block>,
    last: &mut Instant,
    stall: Duration,
) -> Option<Block> {
    match blocks.recv_timeout(TICK) {
        Ok(block) => {
            *last = Instant::now();
            Some(block)
        }
        Err(RecvTimeoutError::Timeout) if last.elapsed() < stall => None,
        Err(_) => {
            session.end(End::Failed(CoreError::MicrophoneUnavailable));
            None
        }
    }
}

fn overhear(
    session: &Session,
    watching: &mut Watching,
    blocks: &Receiver<Block>,
    stall: Duration,
) -> Overheard {
    let since = Instant::now();
    let mut last = since;
    let mut told = 0;
    session.tell(Told::Watched(told));
    while !session.over() {
        if since.elapsed() >= watching.longest {
            return Overheard::GivenUp;
        }
        let Some(block) = next_block(session, blocks, &mut last, stall) else {
            continue;
        };
        if session.voiced.swap(false, Ordering::SeqCst) {
            watching.watch.voiced();
        }
        watching.watch.hush(session.hush.swap(0, Ordering::SeqCst));
        let confirmed = watching.watch.feed(&block);
        let best = watching.watch.best_ms();
        if best >= told + WATCHED_STEP_MS {
            told = best;
            session.tell(Told::Watched(told));
        }
        if let Some(sound) = confirmed {
            return if (watching.same_output)() {
                Overheard::Voice(sound)
            } else {
                Overheard::GivenUp
            };
        }
    }
    Overheard::Over
}

fn capture(
    session: &Session,
    mut ears: Ears,
    opening: &[i16],
    blocks: &Receiver<Block>,
    sentences: &SyncSender<Vec<i16>>,
    stall: Duration,
) {
    let mut last = Instant::now();
    let mut hearing = false;
    hear(session, &mut ears, opening, sentences, &mut hearing);
    while !session.over() {
        let Some(block) = next_block(session, blocks, &mut last, stall) else {
            continue;
        };
        ears.hush(session.hush.swap(0, Ordering::SeqCst));
        hear(session, &mut ears, &block, sentences, &mut hearing);
    }
}

fn follow(
    session: &Session,
    watching: Option<Watching>,
    mut open: Open,
    ears: Ears,
    blocks: &Receiver<Block>,
    sentences: &SyncSender<Vec<i16>>,
    stall: Duration,
) {
    let Some(mut watching) = watching else {
        return capture(session, ears, &[], blocks, sentences, stall);
    };
    match overhear(session, &mut watching, blocks, stall) {
        Overheard::Voice(sound) => {
            open.guard.reading_over();
            session.tell(Told::Interrupted);
            if watching.goes_on {
                capture(session, ears, &sound, blocks, sentences, stall);
            } else {
                drop(open);
                session.end(End::Stopped);
            }
        }
        Overheard::GivenUp => {
            drop(open);
            session.end(End::Stopped);
        }
        Overheard::Over => {}
    }
}

fn transcribe(session: &Session, service: &Service, sentences: &Receiver<Vec<i16>>) {
    let mut next = sentences.recv().ok();
    while let Some(samples) = next.filter(|_| !session.over()) {
        session.tell(Told::Transcribing(true));
        let sound = wav::encode(&samples);
        drop(samples);
        let heard = service.transcribe_if(sound, session.language, || !session.over());
        next = sentences.try_recv().ok();
        if next.is_none() {
            session.tell(Told::Transcribing(false));
        }
        match heard {
            Ok(text) if text.is_empty() => {}
            Ok(text) => session.tell(Told::Sentence(text)),
            Err(err) if ends_listening(&err) => {
                session.end(End::Failed(err));
            }
            Err(err) => session.tell(Told::Failed(err)),
        }
        next = next.or_else(|| sentences.recv().ok());
    }
}

pub struct FreeListening {
    service: Arc<Service>,
    microphone: Arc<Gate>,
    current: Mutex<Option<Arc<Session>>>,
    swapping: Mutex<()>,
    left: AtomicUsize,
    ears: fn(Listening) -> Ears,
    watches: fn(Way) -> Watch,
    stall: Duration,
    longest_watch: Duration,
}

impl FreeListening {
    pub fn beside(dictation: &Dictation) -> Self {
        Self {
            service: dictation.service.clone(),
            microphone: dictation.microphone.clone(),
            current: Mutex::default(),
            swapping: Mutex::default(),
            left: AtomicUsize::new(0),
            ears: Ears::new,
            watches: Watch::new,
            stall: STALL,
            longest_watch: LONGEST_WATCH,
        }
    }

    fn current(&self) -> MutexGuard<'_, Option<Arc<Session>>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn swapping(&self) -> MutexGuard<'_, ()> {
        self.swapping.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn ticket(&self) -> usize {
        self.left.load(Ordering::SeqCst)
    }

    pub fn still_wanted(&self, ticket: usize) -> bool {
        self.ticket() == ticket
    }

    pub fn leave(&self) {
        let mut current = self.current();
        self.left.fetch_add(1, Ordering::SeqCst);
        if let Some(former) = current.take() {
            former.close(None);
        }
    }

    pub fn begin_dictation(
        &self,
        dictation: &Dictation,
        listening: Listening,
        language: Language,
    ) -> Arc<Take> {
        let _one_at_a_time = self.swapping();
        self.interrupt(End::Stopped);
        dictation.begin(listening, language)
    }

    pub fn begin(
        &self,
        dictation: &Dictation,
        ticket: usize,
        language: Language,
        silence: FreeSilence,
        tell: impl Fn(Told) + Send + Sync + 'static,
    ) -> Option<Arc<Session>> {
        let _one_at_a_time = self.swapping();
        let session = Arc::new(Session {
            language,
            silence,
            hush: AtomicUsize::new(0),
            voiced: AtomicBool::new(false),
            over: Mutex::new(false),
            teller: Box::new(tell),
        });
        let former = {
            let mut current = self.current();
            if !self.still_wanted(ticket) {
                return None;
            }
            current.replace(session.clone())
        };
        dictation.forget();
        if let Some(former) = former {
            former.end(End::Stopped);
        }
        Some(session)
    }

    pub fn open(
        &self,
        session: &Arc<Session>,
        microphone: &dyn Microphone,
    ) -> Result<Started, CoreError> {
        self.start(session, microphone, None)
    }

    pub fn open_watching(
        &self,
        session: &Arc<Session>,
        microphone: &dyn Microphone,
        reading: Reading,
    ) -> Result<Started, CoreError> {
        let watching = Watching {
            watch: (self.watches)(reading.way),
            goes_on: reading.goes_on,
            same_output: reading.same_output,
            longest: self.longest_watch,
        };
        self.start(session, microphone, Some(watching))
    }

    pub fn abandon(&self, session: &Session) {
        session.close(None);
    }

    fn start(
        &self,
        session: &Arc<Session>,
        microphone: &dyn Microphone,
        watching: Option<Watching>,
    ) -> Result<Started, CoreError> {
        let started = self.record(session, microphone, watching);
        if !matches!(started, Ok(Started::Recording)) {
            session.close(None);
        }
        started
    }

    fn record(
        &self,
        session: &Arc<Session>,
        microphone: &dyn Microphone,
        watching: Option<Watching>,
    ) -> Result<Started, CoreError> {
        let goes_on = watching.as_ref().is_none_or(|watching| watching.goes_on);
        if watching.is_some() && self.service.transcriber()? == Transcriber::Off {
            return Err(CoreError::DictationUnavailable);
        }
        if goes_on {
            self.service.ready()?;
        }
        let Some(turn) = Gate::enter(&self.microphone, || session.over()) else {
            return Ok(Started::Cancelled);
        };
        let (sender, blocks) = channel();
        let open = Open {
            guard: microphone.open(sender)?,
            _turn: turn,
        };
        if session.over() {
            return Ok(Started::Cancelled);
        }
        self.listen(session.clone(), open, blocks, watching);
        Ok(Started::Recording)
    }

    fn listen(
        &self,
        session: Arc<Session>,
        open: Open,
        blocks: Receiver<Block>,
        watching: Option<Watching>,
    ) {
        let (sentences, waiting) = sync_channel(MOST_WAITING);
        let ears = (self.ears)(Listening::Free(session.silence));
        let stall = self.stall;
        let transcribes = watching.as_ref().is_none_or(|watching| watching.goes_on);
        let captured = session.clone();
        std::thread::spawn(move || {
            let _answered = Answered(captured.clone());
            follow(&captured, watching, open, ears, &blocks, &sentences, stall);
        });
        if !transcribes {
            return;
        }
        let service = self.service.clone();
        std::thread::spawn(move || {
            let _answered = Answered(session.clone());
            transcribe(&session, &service, &waiting);
        });
    }

    pub fn hush(&self, millis: u32) {
        if let Some(session) = self.current().as_ref() {
            session
                .hush
                .fetch_max(hush_samples(millis), Ordering::SeqCst);
        }
    }

    pub fn voiced(&self) {
        if let Some(session) = self.current().as_ref() {
            session.voiced.store(true, Ordering::SeqCst);
        }
    }

    pub fn stop(&self) -> bool {
        let former = self.current().take();
        former.is_some_and(|session| session.close(None))
    }

    pub fn interrupt(&self, why: End) -> bool {
        let former = self.current().take();
        former.is_some_and(|session| session.end(why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::tests::{loud, loud_watch, BUTTON};
    use crate::speech::FreeSilence;
    use crate::stub::{speech, Answer, Cell, Server, Voice, KEY};
    use drover_core::keys::Secret;
    use std::sync::mpsc::Sender;

    struct Set {
        _folder: tempfile::TempDir,
        server: Server,
        dictation: Dictation,
        free: FreeListening,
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
        let dictation = Dictation::new(service);
        let mut free = FreeListening::beside(&dictation);
        free.ears = loud;
        free.watches = loud_watch;
        Set {
            _folder: folder,
            server,
            dictation,
            free,
        }
    }

    #[derive(Clone, Default)]
    struct Hand(Arc<Mutex<Option<Sender<Block>>>>, Arc<AtomicUsize>);

    struct Held(Hand);

    impl crate::microphone::Held for Held {
        fn reading_over(&mut self) {
            self.0 .1.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.0.sender().take();
        }
    }

    impl Hand {
        fn sender(&self) -> MutexGuard<'_, Option<Sender<Block>>> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn push(&self, blocks: Vec<Block>) {
            let sender = self.sender().clone().expect("an open microphone");
            for block in blocks {
                sender.send(block).expect("a listener");
            }
        }

        fn open_now(&self) -> bool {
            self.sender().is_some()
        }

        fn readings_over(&self) -> usize {
            self.1.load(Ordering::SeqCst)
        }
    }

    impl Microphone for Hand {
        fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
            *self.sender() = Some(blocks);
            Ok(Box::new(Held(self.clone())))
        }
    }

    fn quiet() -> Vec<Block> {
        vec![vec![0; 1_600]; 25]
    }

    fn sentence() -> Vec<Block> {
        let mut sound = speech();
        sound.extend(quiet());
        sound
    }

    fn begun(set: &Set) -> (Arc<Session>, Receiver<Told>) {
        let (sender, told) = channel();
        let ticket = set.free.ticket();
        let session = set
            .free
            .begin(
                &set.dictation,
                ticket,
                Language::Auto,
                FreeSilence::USUAL,
                move |told| {
                    let _ = sender.send(told);
                },
            )
            .expect("a session");
        (session, told)
    }

    fn dictating(set: &Set) -> Arc<Take> {
        set.free
            .begin_dictation(&set.dictation, BUTTON, Language::Auto)
    }

    fn listen(set: &Set, microphone: &dyn Microphone) -> Receiver<Told> {
        let (session, told) = begun(set);
        assert!(matches!(
            set.free.open(&session, microphone),
            Ok(Started::Recording)
        ));
        told
    }

    fn next_of_all(told: &Receiver<Told>) -> Told {
        told.recv_timeout(Duration::from_secs(5))
            .expect("something told")
    }

    fn next(told: &Receiver<Told>) -> Told {
        loop {
            match next_of_all(told) {
                Told::Hearing(_) => {}
                other => return other,
            }
        }
    }

    fn next_sentence(told: &Receiver<Told>) -> String {
        loop {
            match next(told) {
                Told::Sentence(text) => return text,
                Told::Transcribing(_) => {}
                other => panic!("a sentence was expected, not {other:?}"),
            }
        }
    }

    fn wait_until(done: impl Fn() -> bool) {
        let asked = Instant::now();
        while !done() {
            assert!(asked.elapsed() < Duration::from_secs(5), "never came");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn two_sentences_come_from_one_opening_of_the_microphone() {
        let set = set(Answer::text("yes"));
        let mut sound = sentence();
        sound.extend(sentence());
        let microphone = Voice::says(sound);
        let told = listen(&set, &microphone);
        assert_eq!(next_sentence(&told), "yes");
        assert_eq!(next_sentence(&told), "yes");
        assert_eq!(microphone.opened(), 1);
        assert_eq!(microphone.open_now(), 1);
        assert!(set.free.stop());
        wait_until(|| microphone.open_now() == 0);
    }

    #[test]
    fn a_sentence_waits_for_the_silence_of_its_listening() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let (sender, told) = channel();
        let ticket = set.free.ticket();
        let silence = FreeSilence::new(Some(3_000));
        let session = set
            .free
            .begin(
                &set.dictation,
                ticket,
                Language::Auto,
                silence,
                move |told| {
                    let _ = sender.send(told);
                },
            )
            .expect("a session");
        assert!(matches!(
            set.free.open(&session, &microphone),
            Ok(Started::Recording)
        ));
        microphone.push(sentence());
        assert!(matches!(next_of_all(&told), Told::Hearing(true)));
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
        assert!(set.server.requests().is_empty());
        microphone.push(quiet());
        assert_eq!(next_sentence(&told), "yes");
        set.free.stop();
    }

    #[test]
    fn speech_is_told_when_it_starts_and_before_its_sentence_is_sent() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(speech());
        assert!(matches!(next_of_all(&told), Told::Hearing(true)));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        microphone.push(quiet());
        assert!(matches!(next_of_all(&told), Told::Hearing(false)));
        assert!(matches!(next_of_all(&told), Told::Transcribing(true)));
        assert_eq!(next_sentence(&told), "yes");
        set.free.stop();
    }

    #[test]
    fn a_sentence_spoken_during_a_transcription_arrives_second() {
        let set = set(Answer::late_text("first"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(sentence());
        set.server.wait_for_a_request();
        set.server.answers(Answer::text("second"));
        microphone.push(sentence());
        assert_eq!(next_sentence(&told), "first");
        assert_eq!(next_sentence(&told), "second");
        set.free.stop();
    }

    #[test]
    fn the_sixth_waiting_sentence_is_refused() {
        let set = set(Answer::Silence);
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(sentence());
        set.server.wait_for_a_request();
        for _ in 0..MOST_WAITING + 1 {
            microphone.push(sentence());
        }
        assert!(matches!(next(&told), Told::Transcribing(true)));
        assert!(matches!(next(&told), Told::Failed(CoreError::VoiceFailed)));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        set.free.stop();
    }

    #[test]
    fn a_stop_during_a_transcription_tells_nothing_more() {
        let set = set(Answer::late_text("too late"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(sentence());
        assert!(matches!(next(&told), Told::Transcribing(true)));
        set.server.wait_for_a_request();
        assert!(set.free.stop());
        assert!(!set.free.stop());
        assert!(told.recv_timeout(Duration::from_secs(1)).is_err());
        wait_until(|| !microphone.open_now());
    }

    #[test]
    fn an_interruption_says_why_once() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        assert!(set.free.interrupt(End::Left));
        assert!(!set.free.interrupt(End::Stopped));
        assert!(matches!(next(&told), Told::Ended(End::Left)));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        wait_until(|| !microphone.open_now());
    }

    #[test]
    fn a_refused_key_ends_the_listening() {
        let set = set(Answer::status(401));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(sentence());
        assert!(matches!(next(&told), Told::Transcribing(true)));
        assert!(matches!(next(&told), Told::Transcribing(false)));
        assert!(matches!(
            next(&told),
            Told::Ended(End::Failed(CoreError::VoiceKeyRefused))
        ));
        wait_until(|| !microphone.open_now());
    }

    #[test]
    fn another_failure_is_said_and_the_listening_goes_on() {
        let set = set(Answer::status(500));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        microphone.push(sentence());
        assert!(matches!(next(&told), Told::Transcribing(true)));
        assert!(matches!(next(&told), Told::Transcribing(false)));
        assert!(matches!(next(&told), Told::Failed(CoreError::VoiceFailed)));
        set.server.answers(Answer::text("yes"));
        microphone.push(sentence());
        assert_eq!(next_sentence(&told), "yes");
        set.free.stop();
    }

    #[test]
    fn a_microphone_gone_quiet_ends_the_listening() {
        let mut set = set(Answer::text("yes"));
        set.free.stall = Duration::from_millis(200);
        let microphone = Voice::says(Vec::new());
        let told = listen(&set, &microphone);
        assert!(matches!(
            next(&told),
            Told::Ended(End::Failed(CoreError::MicrophoneUnavailable))
        ));
        wait_until(|| microphone.open_now() == 0);
    }

    #[test]
    fn a_dictation_started_during_free_listening_gets_the_microphone() {
        let set = set(Answer::text("yes"));
        let free = Hand::default();
        let told = listen(&set, &free);
        let take = dictating(&set);
        assert!(matches!(next(&told), Told::Ended(End::Stopped)));
        let microphone = Voice::says(speech());
        assert!(matches!(
            set.dictation.open(&take, &microphone, || {}),
            Ok(Started::Recording)
        ));
        assert!(!free.open_now());
        set.dictation.forget();
    }

    #[test]
    fn a_dictation_overtaken_by_a_listening_does_not_wait_for_the_microphone() {
        let set = set(Answer::text("yes"));
        let take = dictating(&set);
        let free = Hand::default();
        let _told = listen(&set, &free);
        let microphone = Voice::says(speech());
        assert!(matches!(
            set.dictation.open(&take, &microphone, || {}),
            Ok(Started::Cancelled)
        ));
        assert_eq!(microphone.opened(), 0);
        assert!(free.open_now());
        set.free.stop();
    }

    #[test]
    fn a_listening_overtaken_by_a_dictation_does_not_wait_for_the_microphone() {
        let set = set(Answer::text("yes"));
        let (session, _told) = begun(&set);
        let take = dictating(&set);
        assert!(matches!(
            set.dictation.open(&take, &Voice::says(speech()), || {}),
            Ok(Started::Recording)
        ));
        let free = Hand::default();
        assert!(matches!(
            set.free.open(&session, &free),
            Ok(Started::Cancelled)
        ));
        assert!(!free.open_now());
        set.dictation.forget();
    }

    #[test]
    fn a_stop_before_the_microphone_opens_leaves_it_closed() {
        let set = set(Answer::text("yes"));
        let microphone = Voice::says(speech());
        let (session, _told) = begun(&set);
        set.free.stop();
        assert!(matches!(
            set.free.open(&session, &microphone),
            Ok(Started::Cancelled)
        ));
        assert_eq!(microphone.opened(), 0);
    }

    #[test]
    fn a_start_asked_before_the_interface_left_opens_nothing() {
        let set = set(Answer::text("yes"));
        let ticket = set.free.ticket();
        set.free.leave();
        assert!(!set.free.still_wanted(ticket));
        assert!(set
            .free
            .begin(
                &set.dictation,
                ticket,
                Language::Auto,
                FreeSilence::USUAL,
                |_| {}
            )
            .is_none());
    }

    #[test]
    fn a_transcriber_turned_off_ends_the_listening() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        set.dictation.choose(Transcriber::Off).expect("a choice");
        microphone.push(sentence());
        assert!(matches!(next(&told), Told::Transcribing(true)));
        assert!(matches!(next(&told), Told::Transcribing(false)));
        assert!(matches!(
            next(&told),
            Told::Ended(End::Failed(CoreError::DictationUnavailable))
        ));
        wait_until(|| !microphone.open_now());
    }

    fn voice(milliseconds: usize, level: i16) -> Vec<Block> {
        vec![vec![level; 16 * milliseconds]]
    }

    fn overheard(
        set: &Set,
        microphone: &Hand,
        way: Way,
        goes_on: bool,
        same: bool,
    ) -> Receiver<(Told, bool)> {
        let (sender, told) = channel();
        let open = microphone.clone();
        let ticket = set.free.ticket();
        let session = set
            .free
            .begin(
                &set.dictation,
                ticket,
                Language::Auto,
                FreeSilence::USUAL,
                move |told| {
                    let _ = sender.send((told, open.open_now()));
                },
            )
            .expect("a session");
        let reading = Reading {
            way,
            goes_on,
            same_output: Box::new(move || same),
        };
        assert!(matches!(
            set.free.open_watching(&session, microphone, reading),
            Ok(Started::Recording)
        ));
        assert!(matches!(
            told.recv_timeout(Duration::from_secs(5)),
            Ok((Told::Watched(0), true))
        ));
        told
    }

    fn after_watching(told: &Receiver<(Told, bool)>) -> (Told, bool) {
        loop {
            match told
                .recv_timeout(Duration::from_secs(5))
                .expect("something told")
            {
                (Told::Watched(_) | Told::Hearing(_), _) => {}
                other => return other,
            }
        }
    }

    fn only_watched(told: &Receiver<(Told, bool)>) -> u32 {
        let mut best = 0;
        while let Ok((told, _)) = told.recv_timeout(Duration::from_millis(300)) {
            match told {
                Told::Watched(milliseconds) => {
                    assert!(milliseconds >= best + 100, "{milliseconds} after {best}");
                    best = milliseconds;
                }
                other => panic!("only the watch was expected, not {other:?}"),
            }
        }
        best
    }

    #[test]
    fn nothing_is_sent_while_watching() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, true);
        microphone.push(voice(400, 5_000));
        microphone.push(quiet());
        assert!(only_watched(&told) >= 300);
        assert!(set.server.requests().is_empty());
        set.free.stop();
        wait_until(|| !microphone.open_now());
    }

    #[test]
    fn a_voice_of_600_milliseconds_interrupts_once() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, true);
        microphone.push(voice(600, 5_000));
        assert!(matches!(after_watching(&told), (Told::Interrupted, true)));
        microphone.push(voice(600, 5_000));
        microphone.push(quiet());
        assert!(matches!(
            after_watching(&told),
            (Told::Transcribing(true), _)
        ));
        assert!(matches!(
            after_watching(&told),
            (Told::Transcribing(false), _)
        ));
        assert!(matches!(after_watching(&told), (Told::Sentence(_), true)));
        set.free.stop();
    }

    #[test]
    fn a_confirmed_voice_says_at_once_that_the_reading_is_over() {
        for goes_on in [true, false] {
            let set = set(Answer::text("yes"));
            let microphone = Hand::default();
            let told = overheard(&set, &microphone, Way::HEADSET, goes_on, true);
            microphone.push(quiet());
            assert_eq!(microphone.readings_over(), 0);
            microphone.push(voice(600, 5_000));
            assert!(matches!(after_watching(&told), (Told::Interrupted, _)));
            assert_eq!(microphone.readings_over(), 1);
            set.free.stop();
            wait_until(|| !microphone.open_now());
        }
    }

    #[test]
    fn on_speakers_the_first_second_never_interrupts() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::SPEAKERS, false, true);
        microphone.push(voice(992, 5_000));
        microphone.push(quiet());
        assert_eq!(only_watched(&told), 0);
        microphone.push(voice(640, 5_000));
        assert!(matches!(after_watching(&told), (Told::Interrupted, _)));
    }

    #[test]
    fn the_opening_words_are_in_the_sentence() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, true);
        microphone.push(quiet());
        microphone.push(voice(100, 7_000));
        microphone.push(voice(500, 5_000));
        assert!(matches!(after_watching(&told), (Told::Interrupted, _)));
        microphone.push(quiet());
        set.server.wait_for_a_request();
        let opening: Vec<u8> = vec![7_000_i16; 1_600]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        assert!(set.server.requests()[0].holds(&opening));
        set.free.stop();
    }

    #[test]
    fn a_changed_output_never_interrupts() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, false);
        microphone.push(voice(600, 5_000));
        assert!(matches!(
            after_watching(&told),
            (Told::Ended(End::Stopped), false)
        ));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(set.server.requests().is_empty());
        assert_eq!(microphone.readings_over(), 0);
    }

    #[test]
    fn a_voice_that_begins_late_is_given_its_own_ignored_second() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::SPEAKERS, false, true);
        microphone.push(voice(1_000, 0));
        microphone.push(voice(500, 5_000));
        assert!(only_watched(&told) >= 300);
        set.free.voiced();
        microphone.push(voice(992, 5_000));
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
        microphone.push(voice(608, 5_000));
        assert!(matches!(after_watching(&told), (Told::Interrupted, _)));
    }

    #[test]
    fn a_watch_that_does_not_go_on_closes_the_microphone_before_it_ends() {
        let set = set(Answer::text("yes"));
        set.dictation
            .service
            .set_key(None, &set.server.address)
            .expect("no key");
        assert!(set.dictation.service.ready().is_err());
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, false, true);
        microphone.push(voice(600, 5_000));
        assert!(matches!(after_watching(&told), (Told::Interrupted, _)));
        assert!(matches!(
            after_watching(&told),
            (Told::Ended(End::Stopped), false)
        ));
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_watch_stopped_before_the_microphone_opens_leaves_it_closed() {
        let set = set(Answer::text("yes"));
        let (session, _told) = begun(&set);
        set.free.abandon(&session);
        let microphone = Hand::default();
        let reading = Reading {
            way: Way::HEADSET,
            goes_on: false,
            same_output: Box::new(|| true),
        };
        assert!(matches!(
            set.free.open_watching(&session, &microphone, reading),
            Ok(Started::Cancelled)
        ));
        assert!(!microphone.open_now());
    }

    #[test]
    fn voice_to_text_turned_off_after_the_watch_was_asked_opens_nothing() {
        let set = set(Answer::text("yes"));
        let (session, _told) = begun(&set);
        set.dictation.choose(Transcriber::Off).expect("a choice");
        let microphone = Hand::default();
        let reading = Reading {
            way: Way::HEADSET,
            goes_on: false,
            same_output: Box::new(|| true),
        };
        assert!(matches!(
            set.free.open_watching(&session, &microphone, reading),
            Err(CoreError::DictationUnavailable)
        ));
        assert!(!microphone.open_now());
    }

    #[test]
    fn a_watch_ends_and_closes_the_microphone_after_its_longest_time() {
        let mut set = set(Answer::text("yes"));
        assert_eq!(set.free.longest_watch, Duration::from_secs(180));
        set.free.longest_watch = Duration::from_millis(300);
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, true);
        assert!(matches!(
            after_watching(&told),
            (Told::Ended(End::Stopped), false)
        ));
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_watched_microphone_gone_quiet_ends_the_watch() {
        let mut set = set(Answer::text("yes"));
        set.free.stall = Duration::from_millis(200);
        let microphone = Hand::default();
        let told = overheard(&set, &microphone, Way::HEADSET, true, true);
        assert!(matches!(
            after_watching(&told),
            (
                Told::Ended(End::Failed(CoreError::MicrophoneUnavailable)),
                _
            )
        ));
        wait_until(|| !microphone.open_now());
    }

    #[test]
    fn a_hushed_microphone_hears_nothing_and_then_hears_again() {
        let set = set(Answer::text("yes"));
        let microphone = Hand::default();
        let told = listen(&set, &microphone);
        set.free.hush(500);
        microphone.push(sentence());
        assert!(told.recv_timeout(Duration::from_millis(500)).is_err());
        microphone.push(sentence());
        assert_eq!(next_sentence(&told), "yes");
        assert_eq!(set.server.requests().len(), 1);
        set.free.stop();
    }
}
