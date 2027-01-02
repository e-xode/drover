use crate::address::{same_origin, Address};
use crate::key::{check_key, KeyCell};
use crate::service::{failure, locked, now, recent, refusals, Line, Memory, MOST_REFUSALS};
use crate::settings::{read_settings, word, write_settings};
use drover_core::keys::Secret;
use drover_core::CoreError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

pub const SPEECH_FILE: &str = "speech.json";
const ROUTE: &str = "/audio/speech";
const MODEL: &str = "tts-1";
const NAME: &str = "alloy";
const FORMAT: &str = if cfg!(target_os = "linux") {
    "wav"
} else {
    "mp3"
};
const TEST_TEXT: &str = "Drover.";
const LONGEST_CALL: Duration = Duration::from_secs(60);
const MAX_SOUND: u64 = 8 * 1024 * 1024;
const MAX_INPUT: usize = 4_096;
const TICK: Duration = Duration::from_millis(50);

pub fn holds_a_sound(base64: &str) -> bool {
    !base64.is_empty() && base64.len() as u64 <= MAX_SOUND.div_ceil(3) * 4
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechVoice {
    #[default]
    Off,
    Device,
    Server,
}

impl SpeechVoice {
    #[cfg(any(target_os = "android", target_os = "windows"))]
    pub const CHOICES: &'static [Self] = &[Self::Off, Self::Device, Self::Server];
    #[cfg(not(any(target_os = "android", target_os = "windows")))]
    pub const CHOICES: &'static [Self] = &[Self::Off, Self::Server];
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct SpeechSettings {
    voice: SpeechVoice,
    address: String,
    model: String,
    name: String,
    refused: bool,
    refusals: Vec<u64>,
}

struct SpeechFile {
    path: PathBuf,
}

impl SpeechFile {
    fn load(&self) -> Result<SpeechSettings, CoreError> {
        let mut settings: SpeechSettings = read_settings(&self.path, SPEECH_FILE)?;
        if !SpeechVoice::CHOICES.contains(&settings.voice) {
            settings.voice = SpeechVoice::Off;
        }
        Ok(settings)
    }

    fn save(&self, settings: &SpeechSettings) -> Result<(), CoreError> {
        write_settings(&self.path, settings)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechState {
    pub voice: SpeechVoice,
    pub choices: &'static [SpeechVoice],
    pub address: String,
    pub model: String,
    pub name: String,
    pub has_key: bool,
    pub refused: bool,
}

struct Call {
    address: Address,
    model: String,
    name: String,
    key: Secret,
    changes: u64,
}

enum Reply {
    Sound(Vec<u8>),
    Refused,
}

pub struct SpeechService {
    settings: Arc<SpeechFile>,
    key: Box<dyn KeyCell>,
    memory: Arc<Mutex<Memory>>,
    calling: Mutex<()>,
    cancelled: AtomicU64,
    hushed: AtomicU64,
    pub(crate) line: Line,
}

fn or_usual(value: String, usual: &str) -> String {
    if value.is_empty() {
        usual.to_string()
    } else {
        value
    }
}

fn may_call(settings: &SpeechSettings, memory: &Memory) -> Result<(), CoreError> {
    if settings.voice != SpeechVoice::Server {
        Err(CoreError::DictationUnavailable)
    } else if settings.address.is_empty() {
        Err(CoreError::VoiceAddress)
    } else if settings.refused || memory.refused {
        Err(CoreError::VoiceKeyRefused)
    } else if refusals(&settings.refusals, memory).len() >= MOST_REFUSALS {
        Err(CoreError::VoicePaused)
    } else {
        Ok(())
    }
}

fn remember_refusal(file: &SpeechFile, memory: &Mutex<Memory>, changes: u64) {
    let mut memory = locked(memory);
    let settings = file.load();
    let mut kept = match &settings {
        Ok(settings) => refusals(&settings.refusals, &memory),
        Err(_) => recent(&memory.refusals),
    };
    kept.push(now());
    memory.refusals = kept;
    let still_the_same_key = memory.changes == changes;
    memory.refused |= still_the_same_key;
    let saved = settings.and_then(|mut settings| {
        settings.refused |= still_the_same_key;
        settings.refusals = memory.refusals.clone();
        file.save(&settings)
    });
    if let Err(err) = saved {
        eprintln!("{err}");
    }
}

fn unreadable(err: ureq::Error) -> CoreError {
    match err {
        ureq::Error::BodyExceedsLimit(_) => CoreError::SpeechTooLong,
        other => failure(other),
    }
}

impl Line {
    fn say(&self, call: &Call, text: &str) -> Result<Reply, CoreError> {
        let url = format!("{}{ROUTE}", call.address.as_str());
        let body = serde_json::json!({
            "model": call.model,
            "voice": call.name,
            "input": text,
            "response_format": FORMAT,
        })
        .to_string();
        let mut response = self.send(
            &url,
            &call.key,
            "application/json",
            body.as_bytes(),
            LONGEST_CALL,
        )?;
        match response.status().as_u16() {
            401 | 403 => Ok(Reply::Refused),
            413 => Err(CoreError::VoiceTooLong),
            200 => {
                let sound = response
                    .body_mut()
                    .with_config()
                    .limit(MAX_SOUND)
                    .read_to_vec()
                    .map_err(unreadable)?;
                if sound.is_empty() {
                    return Err(CoreError::VoiceFailed);
                }
                Ok(Reply::Sound(sound))
            }
            _ => Err(CoreError::VoiceFailed),
        }
    }
}

impl SpeechService {
    pub fn new(data_dir: &Path, key: Box<dyn KeyCell>) -> Self {
        Self {
            settings: Arc::new(SpeechFile {
                path: data_dir.join(SPEECH_FILE),
            }),
            key,
            memory: Arc::default(),
            calling: Mutex::default(),
            cancelled: AtomicU64::new(0),
            hushed: AtomicU64::new(0),
            line: Line::new(LONGEST_CALL),
        }
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        locked(&self.memory)
    }

    pub fn state(&self) -> Result<SpeechState, CoreError> {
        let settings = self.settings.load()?;
        let refused = settings.refused || self.memory().refused;
        let has_key = settings.voice == SpeechVoice::Server
            && !settings.address.is_empty()
            && self.key.load()?.is_some();
        Ok(SpeechState {
            voice: settings.voice,
            choices: SpeechVoice::CHOICES,
            address: settings.address,
            model: settings.model,
            name: settings.name,
            has_key,
            refused,
        })
    }

    pub fn voice(&self) -> Result<SpeechVoice, CoreError> {
        Ok(self.settings.load()?.voice)
    }

    pub fn keep(&self, keeping: bool) {
        self.line.keep(keeping);
    }

    pub fn choose(&self, voice: SpeechVoice) -> Result<SpeechState, CoreError> {
        if !SpeechVoice::CHOICES.contains(&voice) {
            return Err(CoreError::InvalidInput("voice".to_string()));
        }
        self.cancel();
        self.keep(false);
        {
            let _memory = self.memory();
            let mut settings = self.settings.load()?;
            settings.voice = voice;
            self.settings.save(&settings)?;
        }
        self.state()
    }

    pub fn set_address(
        &self,
        address: &str,
        model: &str,
        name: &str,
    ) -> Result<SpeechState, CoreError> {
        let address = Address::parse(address)?;
        let (model, name) = (word(model, "model")?, word(name, "name")?);
        self.keep(false);
        {
            let mut memory = self.memory();
            let mut settings = self.settings.load()?;
            let kept = Address::parse(&settings.address)
                .is_ok_and(|former| same_origin(&former, &address));
            if !kept {
                self.key.clear()?;
                memory.changes += 1;
            }
            settings.address = address.as_str().to_string();
            settings.model = model;
            settings.name = name;
            self.settings.save(&settings)?;
        }
        self.state()
    }

    pub fn set_key(&self, key: Option<Secret>, address: &str) -> Result<SpeechState, CoreError> {
        if let Some(key) = &key {
            check_key(key)?;
        }
        self.keep(false);
        {
            let mut memory = self.memory();
            match key {
                None => self.key.clear()?,
                Some(key) => {
                    let mut settings = self.settings.load()?;
                    let saved = Address::parse(&settings.address)?;
                    if Address::parse(address)?.as_str() != saved.as_str() {
                        return Err(CoreError::VoiceAddress);
                    }
                    self.key.save(&key)?;
                    settings.refused = false;
                    settings.refusals = refusals(&settings.refusals, &memory);
                    self.settings.save(&settings)?;
                    memory.refused = false;
                }
            }
            memory.changes += 1;
        }
        self.state()
    }

    pub fn test(&self, ticket: u64) -> Result<SpeechState, CoreError> {
        self.fetch(ticket, TEST_TEXT)?;
        self.state()
    }

    pub fn ticket(&self) -> u64 {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }

    pub fn utterance(&self) -> u64 {
        self.hushed.load(Ordering::SeqCst)
    }

    pub fn hush(&self) {
        self.hushed.fetch_add(1, Ordering::SeqCst);
    }

    pub fn still_to_say(&self, utterance: u64) -> bool {
        self.utterance() == utterance
    }

    pub fn fetch(&self, ticket: u64, text: &str) -> Result<Vec<u8>, CoreError> {
        self.call(text, || self.ticket() == ticket)
    }

    fn call(&self, text: &str, wanted: impl Fn() -> bool) -> Result<Vec<u8>, CoreError> {
        let text: String = text.trim().chars().take(MAX_INPUT).collect();
        if text.is_empty() {
            return Err(CoreError::InvalidInput("text".to_string()));
        }
        let _turn = self.calling.lock().unwrap_or_else(PoisonError::into_inner);
        if !wanted() {
            return Err(CoreError::DictationNothing);
        }
        let answer = self.send_aside(self.prepare()?, text);
        loop {
            let told = answer.recv_timeout(TICK);
            if !wanted() {
                return Err(CoreError::DictationNothing);
            }
            match told {
                Ok(Ok(Reply::Sound(sound))) => return Ok(sound),
                Ok(Ok(Reply::Refused)) => return Err(CoreError::VoiceKeyRefused),
                Ok(Err(err)) => return Err(err),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(CoreError::VoiceFailed),
            }
        }
    }

    fn send_aside(&self, call: Call, text: String) -> Receiver<Result<Reply, CoreError>> {
        let (line, file, memory) = (
            self.line.clone(),
            self.settings.clone(),
            self.memory.clone(),
        );
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            let reply = line.say(&call, &text);
            if matches!(reply, Ok(Reply::Refused)) {
                remember_refusal(&file, &memory, call.changes);
            }
            let _ = sender.send(reply);
        });
        answer
    }

    fn prepare(&self) -> Result<Call, CoreError> {
        let memory = self.memory();
        let settings = self.settings.load()?;
        may_call(&settings, &memory)?;
        Ok(Call {
            address: Address::parse(&settings.address)?,
            model: or_usual(settings.model, MODEL),
            name: or_usual(settings.name, NAME),
            key: self.key.load()?.ok_or(CoreError::VoiceKeyMissing)?,
            changes: memory.changes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::MAX_WORD;
    use crate::stub::{Answer, Cell, Server, KEY};

    struct Set {
        folder: tempfile::TempDir,
        server: Server,
        cell: Cell,
        service: Arc<SpeechService>,
    }

    fn key() -> Option<Secret> {
        Some(Secret::new(KEY.as_bytes().to_vec()))
    }

    fn set(answer: Answer) -> Set {
        let folder = tempfile::tempdir().expect("a folder");
        let server = Server::start(answer);
        let cell = Cell::default();
        let service = Arc::new(server.speech_service(folder.path(), &cell));
        service
            .set_address(&server.address, "", "")
            .expect("an address");
        service.set_key(key(), &server.address).expect("a key");
        service.choose(SpeechVoice::Server).expect("a choice");
        Set {
            folder,
            server,
            cell,
            service,
        }
    }

    fn fetch(set: &Set, text: &str) -> Result<Vec<u8>, &'static str> {
        let ticket = set.service.ticket();
        set.service.fetch(ticket, text).map_err(|err| err.code())
    }

    fn written(set: &Set) -> String {
        std::fs::read_to_string(set.folder.path().join(SPEECH_FILE)).expect("the settings")
    }

    #[test]
    fn starts_off_and_keeps_no_key_in_its_state_or_its_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let fresh = SpeechService::new(folder.path(), Box::new(Cell::default()));
        let state = serde_json::to_value(fresh.state().expect("a state")).expect("json");
        assert_eq!(state["voice"], "off");
        assert_eq!(state["hasKey"], false);
        assert_eq!(state["model"], "");

        let set = set(Answer::ok("sound"));
        let state = serde_json::to_string(&set.service.state().expect("a state")).expect("json");
        assert!(state.contains(r#""hasKey":true"#));
        assert!(!state.contains(KEY));
        assert!(!written(&set).contains(KEY));
        assert_eq!(set.cell.held().as_deref(), Some(KEY.as_bytes()));
    }

    #[test]
    fn asks_for_the_sound_with_the_usual_words_when_none_were_typed() {
        let set = set(Answer::ok("sound"));
        assert_eq!(fetch(&set, "  Hello \"you\"  "), Ok(b"sound".to_vec()));
        let request = set.server.requests().remove(0);
        assert!(request.head.starts_with("POST /private-path/audio/speech "));
        assert!(request
            .head
            .to_lowercase()
            .contains("content-type: application/json"));
        assert!(request.head.contains(&format!("Bearer {KEY}")));
        for part in [
            r#""model":"tts-1""#,
            r#""voice":"alloy""#,
            r#""input":"Hello \"you\"""#,
            &format!(r#""response_format":"{FORMAT}""#),
        ] {
            assert!(request.holds(part.as_bytes()), "{part}");
        }
        assert!(!request.holds(KEY.as_bytes()));
    }

    #[test]
    fn sends_the_model_and_voice_that_were_typed() {
        let set = set(Answer::ok("sound"));
        let state = set
            .service
            .set_address(&set.server.address, " own-model ", "own-voice")
            .expect("a state");
        assert!(state.has_key);
        assert_eq!(state.model, "own-model");
        fetch(&set, "a").expect("a sound");
        let request = set.server.requests().remove(0);
        assert!(request.holds(br#""model":"own-model""#));
        assert!(request.holds(br#""voice":"own-voice""#));
        for (model, name) in [("a\nb", ""), ("", &*"n".repeat(MAX_WORD + 1))] {
            assert!(set
                .service
                .set_address(&set.server.address, model, name)
                .is_err());
        }
    }

    #[test]
    fn another_server_forgets_the_key() {
        let set = set(Answer::ok("sound"));
        let state = set
            .service
            .set_address("https://voice.example.test/v1", "", "")
            .expect("a state");
        assert!(!state.has_key);
        assert_eq!(set.cell.held(), None);
        assert_eq!(fetch(&set, "a"), Err("voice_key_missing"));
        assert!(set.service.set_key(key(), &set.server.address).is_err());
    }

    #[test]
    fn a_redirection_is_not_followed() {
        let set = set(Answer::redirect());
        assert_eq!(fetch(&set, "a"), Err("voice_failed"));
        assert_eq!(set.server.requests().len(), 1);
    }

    #[test]
    fn a_refused_key_is_not_sent_again_and_three_refusals_pause() {
        let set = set(Answer::status(401));
        for _ in 0..MOST_REFUSALS {
            assert_eq!(fetch(&set, "a"), Err("voice_key_refused"));
            assert_eq!(fetch(&set, "a"), Err("voice_key_refused"));
            assert!(set.service.state().expect("a state").refused);
            set.service
                .set_key(key(), &set.server.address)
                .expect("a key");
        }
        assert_eq!(fetch(&set, "a"), Err("voice_paused"));
        assert_eq!(set.server.requests().len(), MOST_REFUSALS);
        assert!(!written(&set).contains(KEY));
    }

    #[test]
    fn a_kept_connection_serves_the_next_reply_until_a_change_or_the_end() {
        let set = set(Answer::ok("sound"));
        set.service.keep(true);
        assert!(fetch(&set, "a").is_ok() && fetch(&set, "b").is_ok());
        assert_eq!(set.server.connections(), 1);
        set.service.choose(SpeechVoice::Server).expect("a choice");
        set.server.wait_until_open(0);
        set.service.keep(true);
        assert!(fetch(&set, "a").is_ok());
        set.service
            .set_key(key(), &set.server.address)
            .expect("a key");
        set.server.wait_until_open(0);
        set.service.keep(true);
        assert!(fetch(&set, "a").is_ok());
        set.service
            .set_address(&set.server.address, "own-model", "")
            .expect("an address");
        set.server.wait_until_open(0);
        set.service.keep(true);
        assert!(fetch(&set, "a").is_ok());
        set.service.keep(false);
        set.server.wait_until_open(0);
    }

    #[test]
    fn a_sound_that_is_too_long_is_refused() {
        let set = set(Answer::Endless);
        assert_eq!(fetch(&set, "a"), Err("speech_long"));
        set.server.answers(Answer::status(413));
        assert_eq!(fetch(&set, "a"), Err("voice_too_long"));
        set.server.answers(Answer::ok(""));
        assert_eq!(fetch(&set, "a"), Err("voice_failed"));
    }

    #[test]
    fn takes_back_no_sound_longer_than_one_it_can_give() {
        let longest = (MAX_SOUND as usize).div_ceil(3) * 4;
        assert!(holds_a_sound(&"a".repeat(longest)));
        assert!(!holds_a_sound(&"a".repeat(longest + 1)));
        assert!(!holds_a_sound(""));
    }

    #[test]
    fn a_cancelled_fetch_gives_nothing() {
        let set = set(Answer::Silence);
        let ticket = set.service.ticket();
        let service = set.service.clone();
        let fetched = std::thread::spawn(move || service.fetch(ticket, "a"));
        set.server.wait_for_a_request();
        set.service.cancel();
        let told = fetched.join().expect("a fetch").map_err(|err| err.code());
        assert_eq!(told, Err("dictation_nothing"));
        set.server.answers(Answer::ok("sound"));
        assert_eq!(fetch(&set, "a"), Ok(b"sound".to_vec()));
        assert!(set.service.fetch(ticket, "a").is_err());
    }

    #[test]
    fn a_cancelled_test_gives_nothing() {
        let set = set(Answer::Silence);
        let ticket = set.service.ticket();
        let service = set.service.clone();
        let tested = std::thread::spawn(move || service.test(ticket).map(drop));
        set.server.wait_for_a_request();
        set.service.cancel();
        let told = tested.join().expect("a test").map_err(|err| err.code());
        assert_eq!(told, Err("dictation_nothing"));
        set.server.answers(Answer::ok("sound"));
        assert!(set.service.test(set.service.ticket()).is_ok());
        assert!(set.service.test(ticket).is_err());
    }

    #[test]
    fn a_hush_drops_what_was_asked_before_it_and_no_fetch() {
        let set = set(Answer::ok("sound"));
        let (utterance, ticket) = (set.service.utterance(), set.service.ticket());
        assert!(set.service.still_to_say(utterance));
        set.service.hush();
        assert!(!set.service.still_to_say(utterance));
        assert!(set.service.still_to_say(set.service.utterance()));
        assert!(set.service.fetch(ticket, "a").is_ok());
    }

    #[test]
    fn nothing_is_asked_when_off_or_with_nothing_to_say() {
        let set = set(Answer::ok("sound"));
        assert_eq!(fetch(&set, " \n "), Err("invalid_input"));
        set.service.choose(SpeechVoice::Off).expect("a choice");
        assert_eq!(fetch(&set, "a"), Err("dictation_unavailable"));
        assert!(set.server.requests().is_empty());
    }
}
