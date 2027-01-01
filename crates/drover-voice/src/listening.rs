use crate::dictation::{Dictation, Started, Take, STALL, TICK};
use crate::gate::{Gate, Turnstile};
use crate::microphone::{Block, Guard, Microphone};
use crate::service::Service;
use crate::speech::{hush_samples, Ears, Listening, Turn};
use crate::wav;
use drover_core::settings::Language;
use drover_core::CoreError;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const MOST_WAITING: usize = 5;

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
    Ended(End),
}

type Tell = Box<dyn Fn(Told) + Send + Sync>;

pub struct Session {
    language: Language,
    hush: AtomicUsize,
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

fn capture(
    session: &Session,
    mut ears: Ears,
    blocks: &Receiver<Block>,
    sentences: &SyncSender<Vec<i16>>,
    stall: Duration,
) {
    let mut last = Instant::now();
    let mut hearing = false;
    while !session.over() {
        match blocks.recv_timeout(TICK) {
            Ok(block) => {
                last = Instant::now();
                ears.hush(session.hush.swap(0, Ordering::SeqCst));
                hear(session, &mut ears, &block, sentences, &mut hearing);
            }
            Err(RecvTimeoutError::Timeout) if last.elapsed() < stall => {}
            Err(_) => {
                session.end(End::Failed(CoreError::MicrophoneUnavailable));
            }
        }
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
    stall: Duration,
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
            stall: STALL,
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
        tell: impl Fn(Told) + Send + Sync + 'static,
    ) -> Option<Arc<Session>> {
        let _one_at_a_time = self.swapping();
        let session = Arc::new(Session {
            language,
            hush: AtomicUsize::new(0),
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
        let started = self.start(session, microphone);
        if !matches!(started, Ok(Started::Recording)) {
            session.close(None);
        }
        started
    }

    fn start(
        &self,
        session: &Arc<Session>,
        microphone: &dyn Microphone,
    ) -> Result<Started, CoreError> {
        self.service.ready()?;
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
        self.listen(session.clone(), open, blocks);
        Ok(Started::Recording)
    }

    fn listen(&self, session: Arc<Session>, open: Open, blocks: Receiver<Block>) {
        let (sentences, waiting) = sync_channel(MOST_WAITING);
        let ears = (self.ears)(Listening::Free);
        let stall = self.stall;
        let captured = session.clone();
        std::thread::spawn(move || {
            let _answered = Answered(captured.clone());
            capture(&captured, ears, &blocks, &sentences, stall);
            let Open { guard, _turn } = open;
            drop(guard);
            drop(_turn);
        });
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
    use crate::settings::Transcriber;
    use crate::speech::tests::{loud, BUTTON};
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
        Set {
            _folder: folder,
            server,
            dictation,
            free,
        }
    }

    #[derive(Clone, Default)]
    struct Hand(Arc<Mutex<Option<Sender<Block>>>>);

    struct Held(Hand);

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
            .begin(&set.dictation, ticket, Language::Auto, move |told| {
                let _ = sender.send(told);
            })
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
            .begin(&set.dictation, ticket, Language::Auto, |_| {})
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
