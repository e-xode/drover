use crate::address::{same_origin, Address};
use crate::key::{check_key, KeyCell};
use crate::settings::{word, SettingsFile, Transcriber, VoiceSettings};
use crate::wav;
use drover_core::keys::Secret;
use drover_core::settings::Language;
use drover_core::CoreError;
use rustls::crypto::CryptoProvider;
use serde::Serialize;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http::header::{AUTHORIZATION, CONTENT_TYPE, EXPECT};
use ureq::http::{HeaderValue, Response, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body, Proxy, ProxyProtocol};
use zeroize::Zeroizing;

const ROUTE: &str = "/audio/transcriptions";
const CONNECT: Duration = Duration::from_secs(10);
const REPLY_BASE: Duration = Duration::from_secs(30);
const REPLY_PER_AUDIO_SECOND: Duration = Duration::from_secs(3);
const LONGEST_CALL: Duration = Duration::from_secs(1830);
const LONGEST_IDLE: Duration = Duration::from_secs(60);
const TAIL_ROOM: usize = 128;
const MAX_REPLY: u64 = 256 * 1024;
const MAX_TEXT: usize = 20_000;
const REFUSAL_WINDOW: u64 = 600;
pub(crate) const MOST_REFUSALS: usize = 3;
const TICK: Duration = Duration::from_millis(50);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceState {
    pub transcriber: Transcriber,
    pub choices: &'static [Transcriber],
    pub address: String,
    pub model: String,
    pub has_key: bool,
    pub refused: bool,
}

#[derive(Default)]
pub(crate) struct Memory {
    pub(crate) refused: bool,
    pub(crate) refusals: Vec<u64>,
    pub(crate) changes: u64,
}

#[derive(Default)]
struct Kept {
    keeping: bool,
    agent: Option<Agent>,
    used: Option<Instant>,
    watched: bool,
}

#[derive(Clone)]
pub(crate) struct Line {
    pub(crate) roots: RootCerts,
    pub(crate) proxy: Option<Proxy>,
    pub(crate) longest_call: Duration,
    pub(crate) idle: Duration,
    kept: Arc<Mutex<Kept>>,
}

struct Call {
    address: Address,
    model: String,
    key: Secret,
    changes: u64,
}

enum Reply {
    Text(String),
    Refused,
}

pub struct Service {
    settings: Arc<SettingsFile>,
    key: Box<dyn KeyCell>,
    memory: Arc<Mutex<Memory>>,
    calling: Mutex<()>,
    pub(crate) line: Line,
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub(crate) fn recent(refusals: &[u64]) -> Vec<u64> {
    let now = now();
    refusals
        .iter()
        .copied()
        .filter(|at| now < at.saturating_add(REFUSAL_WINDOW) && *at <= now + REFUSAL_WINDOW)
        .collect()
}

pub(crate) fn refusals(saved: &[u64], memory: &Memory) -> Vec<u64> {
    let (kept, held) = (recent(saved), recent(&memory.refusals));
    if held.len() > kept.len() {
        held
    } else {
        kept
    }
}

fn may_call(settings: &VoiceSettings, memory: &Memory) -> Result<(), CoreError> {
    if settings.transcriber != Transcriber::Server {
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

fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{600}'..='\u{605}'
            | '\u{61c}'
            | '\u{6dd}'
            | '\u{70f}'
            | '\u{890}'..='\u{891}'
            | '\u{8e2}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{110bd}'
            | '\u{110cd}'
            | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
    )
}

fn clean(text: &str) -> String {
    let spaced: String = text
        .chars()
        .filter(|c| !unseen(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TEXT)
        .collect()
}

fn form(mut wav: Vec<u8>, language: Language, model: &str) -> (String, Vec<u8>) {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let boundary = format!("drover-voice-{unique:032x}");
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n\
         Content-Type: audio/wav\r\n\r\n"
    );
    wav.reserve(head.len() + boundary.len() * 3 + model.len() + TAIL_ROOM);
    wav.splice(0..0, head.into_bytes());
    let mut body = wav;
    let chosen = match language {
        Language::Auto => None,
        Language::En => Some("en"),
        Language::Fr => Some("fr"),
    };
    if let Some(code) = chosen {
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\n{code}"
            )
            .as_bytes(),
        );
    }
    if !model.is_empty() {
        body.extend_from_slice(
            format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn patience(wav: &[u8]) -> Duration {
    let sound = wav.len().saturating_sub(wav::HEADER);
    let seconds = sound.div_ceil(wav::BYTES_PER_SECOND);
    let seconds = u32::try_from(seconds).unwrap_or(u32::MAX);
    REPLY_BASE.saturating_add(REPLY_PER_AUDIO_SECOND.saturating_mul(seconds))
}

pub(crate) fn bearer(key: &[u8]) -> Result<HeaderValue, CoreError> {
    let text = Zeroizing::new([b"Bearer ", key].concat());
    let mut value =
        HeaderValue::from_bytes(&text).map_err(|_| CoreError::InvalidInput("key".to_string()))?;
    value.set_sensitive(true);
    Ok(value)
}

pub(crate) fn failure(err: ureq::Error) -> CoreError {
    use ureq::Error;
    match err {
        Error::Io(_)
        | Error::Timeout(_)
        | Error::HostNotFound
        | Error::ConnectionFailed
        | Error::Tls(_)
        | Error::Rustls(_) => CoreError::VoiceUnreachable,
        _ => CoreError::VoiceFailed,
    }
}

#[allow(deprecated)]
pub(crate) fn tls_provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

fn held(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

fn close_when_idle(kept: &Arc<Mutex<Kept>>, idle: Duration) {
    let kept = Arc::downgrade(kept);
    std::thread::spawn(move || {
        let mut wait = idle;
        loop {
            std::thread::sleep(wait);
            let Some(kept) = kept.upgrade() else {
                return;
            };
            let mut kept = held(&kept);
            let quiet = kept.used.map_or(idle, |used| used.elapsed());
            if kept.agent.is_some() && quiet < idle {
                wait = idle - quiet;
            } else {
                kept.agent = None;
                kept.watched = false;
                return;
            }
        }
    });
}

impl Line {
    pub(crate) fn new(longest_call: Duration) -> Self {
        Self {
            roots: RootCerts::WebPki,
            proxy: Proxy::try_from_env(),
            longest_call,
            idle: LONGEST_IDLE,
            kept: Arc::default(),
        }
    }

    pub(crate) fn keep(&self, keeping: bool) {
        let mut kept = held(&self.kept);
        kept.keeping = keeping;
        if !keeping {
            kept.agent = None;
        }
    }

    fn fresh(&self, idle_connections: usize) -> Agent {
        let tls = TlsConfig::builder()
            .root_certs(self.roots.clone())
            .unversioned_rustls_crypto_provider(Arc::new(tls_provider()))
            .build();
        Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .max_idle_connections(idle_connections)
            .max_idle_age(self.idle)
            .timeout_connect(Some(CONNECT))
            .proxy(None)
            .tls_config(tls)
            .build()
            .new_agent()
    }

    fn agent(&self) -> (Agent, bool) {
        let mut kept = held(&self.kept);
        if !kept.keeping {
            return (self.fresh(0), false);
        }
        kept.used = Some(Instant::now());
        if let Some(agent) = &kept.agent {
            return (agent.clone(), true);
        }
        let agent = self.fresh(1);
        kept.agent = Some(agent.clone());
        if !std::mem::replace(&mut kept.watched, true) {
            close_when_idle(&self.kept, self.idle);
        }
        (agent, false)
    }

    pub(crate) fn send(
        &self,
        url: &str,
        key: &[u8],
        content_type: &str,
        body: &[u8],
        whole_call: Duration,
    ) -> Result<Response<Body>, CoreError> {
        let proxy = self.proxy_for(url)?;
        let bearer = bearer(key)?;
        let post = |agent: Agent| {
            agent
                .post(url)
                .config()
                .proxy(proxy.clone())
                .timeout_global(Some(whole_call.min(self.longest_call)))
                .build()
                .header(AUTHORIZATION, bearer.clone())
                .header(CONTENT_TYPE, content_type)
                .header(EXPECT, "100-continue")
                .send(body)
        };
        let (agent, used_before) = self.agent();
        match post(agent) {
            Err(ureq::Error::Io(err)) if used_before => {
                eprintln!("{err}");
                held(&self.kept).agent = None;
                post(self.agent().0)
            }
            reply => reply,
        }
        .map_err(failure)
    }

    pub(crate) fn proxy_for(&self, url: &str) -> Result<Option<Proxy>, CoreError> {
        let Some(proxy) = &self.proxy else {
            return Ok(None);
        };
        if url.parse::<Uri>().is_ok_and(|url| proxy.is_no_proxy(&url)) {
            return Ok(None);
        }
        match proxy.protocol() {
            ProxyProtocol::Http | ProxyProtocol::Https => Ok(Some(proxy.clone())),
            _ => Err(CoreError::VoiceUnreachable),
        }
    }

    fn post(&self, call: &Call, wav: Vec<u8>, language: Language) -> Result<Reply, CoreError> {
        let url = format!("{}{ROUTE}", call.address.as_str());
        let waited = patience(&wav);
        let (content_type, body) = form(wav, language, &call.model);
        let mut response = self.send(&url, &call.key, &content_type, &body, waited)?;
        match response.status().as_u16() {
            401 | 403 => Ok(Reply::Refused),
            413 => Err(CoreError::VoiceTooLong),
            200 => {
                let reply = response
                    .body_mut()
                    .with_config()
                    .limit(MAX_REPLY)
                    .read_to_vec()
                    .map_err(failure)?;
                let reply: serde_json::Value =
                    serde_json::from_slice(&reply).map_err(|_| CoreError::VoiceFailed)?;
                reply
                    .get("text")
                    .and_then(|text| text.as_str())
                    .map(|text| Reply::Text(clean(text)))
                    .ok_or(CoreError::VoiceFailed)
            }
            _ => Err(CoreError::VoiceFailed),
        }
    }
}

pub(crate) fn locked(memory: &Mutex<Memory>) -> MutexGuard<'_, Memory> {
    memory.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember_refusal(file: &SettingsFile, memory: &Mutex<Memory>, changes: u64) {
    let mut memory = locked(memory);
    let settings = file.load();
    let mut refusals = match &settings {
        Ok(settings) => refusals(&settings.refusals, &memory),
        Err(_) => recent(&memory.refusals),
    };
    refusals.push(now());
    memory.refusals = refusals;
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

impl Service {
    pub fn new(data_dir: &Path, key: Box<dyn KeyCell>) -> Self {
        Self {
            settings: Arc::new(SettingsFile::new(data_dir)),
            key,
            memory: Arc::default(),
            calling: Mutex::default(),
            line: Line::new(LONGEST_CALL),
        }
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        locked(&self.memory)
    }

    pub fn state(&self) -> Result<VoiceState, CoreError> {
        let settings = self.settings.load()?;
        let refused = settings.refused || self.memory().refused;
        let has_key = settings.transcriber == Transcriber::Server
            && !settings.address.is_empty()
            && self.key.load()?.is_some();
        Ok(VoiceState {
            transcriber: settings.transcriber,
            choices: Transcriber::CHOICES,
            address: settings.address,
            model: settings.model,
            has_key,
            refused,
        })
    }

    pub fn transcriber(&self) -> Result<Transcriber, CoreError> {
        Ok(self.settings.load()?.transcriber)
    }

    pub fn keep(&self, keeping: bool) {
        self.line.keep(keeping);
    }

    pub fn choose(&self, transcriber: Transcriber) -> Result<VoiceState, CoreError> {
        if !Transcriber::CHOICES.contains(&transcriber) {
            return Err(CoreError::InvalidInput("transcriber".to_string()));
        }
        self.keep(false);
        {
            let _memory = self.memory();
            let mut settings = self.settings.load()?;
            settings.transcriber = transcriber;
            self.settings.save(&settings)?;
        }
        self.state()
    }

    pub fn set_address(&self, address: &str, model: &str) -> Result<VoiceState, CoreError> {
        let address = Address::parse(address)?;
        let model = word(model, "model")?;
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
            self.settings.save(&settings)?;
        }
        self.state()
    }

    pub fn set_key(&self, key: Option<Secret>, address: &str) -> Result<VoiceState, CoreError> {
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

    pub fn ready(&self) -> Result<(), CoreError> {
        let memory = self.memory();
        may_call(&self.settings.load()?, &memory)?;
        self.key.load()?.ok_or(CoreError::VoiceKeyMissing)?;
        Ok(())
    }

    pub fn test(&self) -> Result<VoiceState, CoreError> {
        let silence = wav::encode(&[0; wav::SAMPLE_RATE as usize]);
        self.transcribe(&silence, Language::Auto)?;
        self.state()
    }

    pub fn transcribe(&self, wav: &[u8], language: Language) -> Result<String, CoreError> {
        self.transcribe_if(wav.to_vec(), language, || true)
    }

    pub(crate) fn transcribe_if(
        &self,
        wav: Vec<u8>,
        language: Language,
        wanted: impl Fn() -> bool,
    ) -> Result<String, CoreError> {
        let _turn = self.calling.lock().unwrap_or_else(PoisonError::into_inner);
        if !wanted() {
            return Err(CoreError::DictationNothing);
        }
        let answer = self.post_aside(self.prepare()?, wav, language);
        loop {
            match answer.recv_timeout(TICK) {
                Ok(Ok(Reply::Text(text))) => return Ok(text),
                Ok(Ok(Reply::Refused)) => return Err(CoreError::VoiceKeyRefused),
                Ok(Err(err)) => return Err(err),
                Err(RecvTimeoutError::Timeout) if wanted() => {}
                Err(RecvTimeoutError::Timeout) => return Err(CoreError::DictationNothing),
                Err(RecvTimeoutError::Disconnected) => return Err(CoreError::VoiceFailed),
            }
        }
    }

    fn post_aside(
        &self,
        call: Call,
        wav: Vec<u8>,
        language: Language,
    ) -> Receiver<Result<Reply, CoreError>> {
        let (line, file, memory) = (
            self.line.clone(),
            self.settings.clone(),
            self.memory.clone(),
        );
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            let reply = line.post(&call, wav, language);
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
            model: word(&settings.model, "model")?,
            key: self.key.load()?.ok_or(CoreError::VoiceKeyMissing)?,
            changes: memory.changes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{MAX_WORD, VOICE_FILE};
    use crate::speech::Limits;
    use crate::stub::{Answer, Cell, Server, KEY};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    struct Set {
        folder: tempfile::TempDir,
        cell: Cell,
        server: Server,
        service: Service,
    }

    fn set(answer: Answer) -> Set {
        let folder = tempfile::tempdir().expect("a folder");
        let cell = Cell::default();
        let server = Server::start(answer);
        let service = server.service(folder.path(), &cell);
        service
            .set_address(&server.address, "")
            .expect("an address");
        service
            .set_key(Some(secret(KEY)), &server.address)
            .expect("a key");
        service.choose(Transcriber::Server).expect("a choice");
        Set {
            folder,
            cell,
            server,
            service,
        }
    }

    fn secret(text: &str) -> Secret {
        Secret::new(text.as_bytes().to_vec())
    }

    fn code<T>(result: Result<T, CoreError>) -> &'static str {
        match result {
            Ok(_) => "",
            Err(err) => {
                let told = format!("{err} {}", serde_json::to_string(&err).expect("an error"));
                assert!(
                    !told.contains(KEY) && !told.contains("private-path"),
                    "{told}"
                );
                err.code()
            }
        }
    }

    fn call(service: &Service) -> Result<String, CoreError> {
        service.transcribe(&wav::encode(&[0; 160]), Language::Auto)
    }

    #[test]
    fn sends_the_sound_and_reads_the_text_back() {
        let set = set(Answer::text("bonjour\ttout\u{1b}[31m\r\nle   monde\u{9b} "));
        let sound = wav::encode(&[5; 320]);
        let heard = set.service.transcribe(&sound, Language::Auto);
        assert_eq!(heard.ok().as_deref(), Some("bonjour tout [31m le monde"));
        let requests = set.server.requests();
        assert_eq!(requests.len(), 1);
        let head = requests[0].head.to_lowercase();
        assert!(head.starts_with("post /private-path/audio/transcriptions http/1.1\r\n"));
        assert!(head.contains(&format!("authorization: bearer {KEY}\r\n").to_lowercase()));
        assert!(head.contains("content-type: multipart/form-data; boundary=drover-voice-"));
        assert!(requests[0].holds(&sound));
        assert!(requests[0].holds(b"name=\"file\"; filename=\"audio.wav\""));
        assert!(!requests[0].holds(b"name=\"language\""));
        assert!(!requests[0].holds(b"name=\"model\""));
    }

    #[test]
    fn names_the_language_only_when_it_was_chosen() {
        let set = set(Answer::text("yes"));
        for language in [Language::Fr, Language::En] {
            assert_eq!(code(set.service.transcribe(b"sound", language)), "");
        }
        let requests = set.server.requests();
        assert!(requests[0].holds(b"name=\"language\"\r\n\r\nfr\r\n--"));
        assert!(requests[1].holds(b"name=\"language\"\r\n\r\nen\r\n--"));
    }

    #[test]
    fn sends_the_model_that_was_typed() {
        let set = set(Answer::text("yes"));
        let address = &set.server.address;
        let state = set
            .service
            .set_address(address, " own-model ")
            .expect("a state");
        assert!(state.has_key);
        assert_eq!(state.model, "own-model");
        assert_eq!(code(call(&set.service)), "");
        set.service
            .set_address(address, "a \"quoted\" model")
            .expect("a state");
        assert_eq!(code(call(&set.service)), "");
        set.service.set_address(address, "  ").expect("a state");
        assert_eq!(code(call(&set.service)), "");
        let requests = set.server.requests();
        assert!(requests[0].holds(b"name=\"model\"\r\n\r\nown-model\r\n--"));
        assert!(requests[1].holds(b"name=\"model\"\r\n\r\na \"quoted\" model\r\n--"));
        assert!(!requests[2].holds(b"name=\"model\""));
    }

    #[test]
    fn refuses_a_model_that_could_break_the_form() {
        let set = set(Answer::text("yes"));
        set.service
            .set_address(&set.server.address, "own-model")
            .expect("a state");
        for model in ["a\r\n--b", "a\nb", &"m".repeat(MAX_WORD + 1)] {
            let changed = set.service.set_address("https://other.example.test", model);
            assert_eq!(code(changed), "invalid_input", "{model}");
        }
        let kept = set.service.state().expect("a state");
        assert!(kept.has_key);
        assert_eq!(kept.model, "own-model");
        assert_eq!(kept.address, set.server.address);
        let file = set.folder.path().join(VOICE_FILE);
        let settings = VoiceSettings {
            transcriber: Transcriber::Server,
            address: set.server.address.clone(),
            model: "a\r\n--b".to_string(),
            refused: false,
            refusals: Vec::new(),
        };
        std::fs::write(&file, serde_json::to_vec(&settings).expect("json")).expect("written");
        assert_eq!(code(call(&set.service)), "invalid_input");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn another_model_does_not_lift_a_refusal() {
        let set = set(Answer::status(401));
        assert_eq!(code(call(&set.service)), "voice_key_refused");
        let state = set.service.set_address(&set.server.address, "own-model");
        assert!(state.is_ok_and(|state| state.refused && state.has_key));
        assert_eq!(code(call(&set.service)), "voice_key_refused");
        assert_eq!(set.server.requests().len(), 1);
    }

    #[test]
    fn waits_longer_for_a_longer_sound_up_to_a_limit() {
        for (seconds, waited) in [(0, 30), (1, 33), (10, 60), (120, 390), (600, 1830)] {
            let sound = wav::encode(&vec![0; seconds * wav::SAMPLE_RATE as usize]);
            assert_eq!(patience(&sound), Duration::from_secs(waited), "{seconds}");
        }
        assert_eq!(patience(&wav::encode(&[0])), Duration::from_secs(33));
        let longest = vec![0; wav::SAMPLE_RATE as usize * Limits::MOST_SECONDS as usize];
        assert!(patience(&wav::encode(&longest)) <= LONGEST_CALL);
    }

    #[test]
    fn keeps_a_bounded_text() {
        let set = set(Answer::text(&"a".repeat(MAX_TEXT + 100)));
        assert_eq!(
            call(&set.service).map(|text| text.len()).ok(),
            Some(MAX_TEXT)
        );
    }

    #[test]
    fn tests_with_one_second_of_silence() {
        let set = set(Answer::text(""));
        assert_eq!(code(set.service.test()), "");
        assert!(set.server.requests()[0].holds(&wav::encode(&[0; 16_000])));
    }

    #[test]
    fn a_refused_key_is_sent_once_and_never_again_until_a_new_one() {
        for status in [401, 403] {
            let set = set(Answer::status(status));
            assert_eq!(code(call(&set.service)), "voice_key_refused");
            assert_eq!(set.server.requests().len(), 1);
            assert_eq!(code(call(&set.service)), "voice_key_refused");
            assert_eq!(code(set.service.test()), "voice_key_refused");
            assert_eq!(code(set.service.ready()), "voice_key_refused");

            let reopened = set.server.service(set.folder.path(), &set.cell);
            assert!(reopened.state().is_ok_and(|state| state.refused));
            assert_eq!(code(call(&reopened)), "voice_key_refused");
            assert_eq!(set.server.requests().len(), 1);

            set.server.answers(Answer::text("yes"));
            let state = reopened.set_key(Some(secret("another-key")), &set.server.address);
            assert!(state.is_ok_and(|state| !state.refused && state.has_key));
            assert_eq!(code(call(&reopened)), "");
            assert_eq!(set.server.requests().len(), 2);
        }
    }

    #[test]
    fn a_third_refusal_pauses_even_with_a_new_key() {
        let set = set(Answer::status(401));
        for _ in 0..3 {
            assert_eq!(
                code(set.service.set_key(Some(secret(KEY)), &set.server.address)),
                ""
            );
            assert_eq!(code(call(&set.service)), "voice_key_refused");
        }
        assert_eq!(code(call(&set.service)), "voice_key_refused");
        assert_eq!(
            code(set.service.set_key(Some(secret(KEY)), &set.server.address)),
            ""
        );
        assert_eq!(code(call(&set.service)), "voice_paused");
        assert_eq!(code(set.service.test()), "voice_paused");
        let reopened = set.server.service(set.folder.path(), &set.cell);
        assert_eq!(code(call(&reopened)), "voice_paused");
        assert_eq!(set.server.requests().len(), 3);
    }

    #[test]
    fn refusals_older_than_ten_minutes_no_longer_count() {
        let set = set(Answer::text("yes"));
        let file = set.folder.path().join(VOICE_FILE);
        let old = now() - REFUSAL_WINDOW - 1;
        let settings = VoiceSettings {
            transcriber: Transcriber::Server,
            address: set.server.address.clone(),
            model: String::new(),
            refused: false,
            refusals: vec![old; 3],
        };
        std::fs::write(&file, serde_json::to_vec(&settings).expect("json")).expect("written");
        assert_eq!(code(call(&set.service)), "");
    }

    #[test]
    fn anything_but_a_text_is_an_error() {
        for (answer, expected) in [
            (Answer::redirect(), "voice_failed"),
            (Answer::status(500), "voice_failed"),
            (Answer::status(429), "voice_failed"),
            (Answer::status(413), "voice_too_long"),
            (Answer::ok("not json"), "voice_failed"),
            (Answer::ok("{\"words\":\"yes\"}"), "voice_failed"),
            (Answer::ok("{\"text\":3}"), "voice_failed"),
            (Answer::Endless, "voice_failed"),
            (Answer::Silence, "voice_unreachable"),
        ] {
            let mut set = set(answer);
            set.service.line.longest_call = Duration::from_secs(3);
            assert_eq!(code(call(&set.service)), expected);
            assert_eq!(set.server.requests().len(), 1);
            assert!(set.service.state().is_ok_and(|state| !state.refused));
        }
    }

    #[test]
    fn a_server_with_an_unknown_certificate_gets_nothing() {
        let mut set = set(Answer::text("yes"));
        set.service.line.roots = RootCerts::WebPki;
        assert_eq!(code(call(&set.service)), "voice_unreachable");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn sends_nothing_without_an_address_and_a_key() {
        let set = set(Answer::text("yes"));
        assert_eq!(code(set.service.set_key(None, "")), "");
        assert_eq!(code(call(&set.service)), "voice_key_missing");
        assert_eq!(code(set.service.ready()), "voice_key_missing");
        let folder = tempfile::tempdir().expect("a folder");
        let fresh = set.server.service(folder.path(), &Cell::default());
        fresh.choose(Transcriber::Server).expect("a choice");
        assert_eq!(code(call(&fresh)), "voice_address");
        assert_eq!(
            code(fresh.set_key(Some(secret(KEY)), &set.server.address)),
            "voice_address"
        );
        assert_eq!(
            code(fresh.set_key(Some(secret("two words")), "")),
            "invalid_input"
        );
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn a_call_no_longer_wanted_sends_nothing() {
        let set = set(Answer::text("yes"));
        let kept = set
            .service
            .transcribe_if(b"sound".to_vec(), Language::Auto, || false);
        assert!(kept.is_err());
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn another_origin_loses_the_key_before_the_address_is_saved() {
        let set = set(Answer::text("yes"));
        let file = set.folder.path().join(VOICE_FILE);
        set.cell.watch(&file);
        let state = set
            .service
            .set_address("https://other.example.test/private-path", "");
        assert!(state.is_ok_and(|state| !state.has_key));
        assert!(set.cell.seen_at_clear().contains(&set.server.address));
        assert!(set.cell.held().is_none());
    }

    #[test]
    fn another_path_keeps_the_key() {
        let set = set(Answer::text("yes"));
        let state = set
            .service
            .set_address(&format!("{}/v2/", set.server.address), "");
        assert!(state.is_ok_and(|state| state.has_key && state.address.ends_with("/v2")));
    }

    #[test]
    fn the_address_stays_when_the_key_cannot_be_removed() {
        let set = set(Answer::text("yes"));
        set.cell.break_clear();
        let changed = set.service.set_address("https://other.example.test", "");
        assert_eq!(code(changed), "key_store");
        assert!(set
            .service
            .state()
            .is_ok_and(|state| state.address == set.server.address && state.has_key));
    }

    #[test]
    fn an_unreadable_file_is_said_and_left_as_it_is() {
        let set = set(Answer::text("yes"));
        let file = set.folder.path().join(VOICE_FILE);
        std::fs::write(&file, "not json").expect("written");
        assert_eq!(code(set.service.state()), "config_invalid");
        assert_eq!(code(set.service.choose(Transcriber::Off)), "config_invalid");
        assert_eq!(
            code(set.service.set_address("https://other.example.test", "")),
            "config_invalid"
        );
        assert_eq!(
            code(set.service.set_key(Some(secret(KEY)), &set.server.address)),
            "config_invalid"
        );
        assert_eq!(code(call(&set.service)), "config_invalid");
        assert_eq!(
            std::fs::read_to_string(&file).ok().as_deref(),
            Some("not json")
        );
    }

    #[test]
    fn leaves_the_keychain_alone_unless_a_server_transcribes() {
        let folder = tempfile::tempdir().expect("a folder");
        let cell = Cell::default();
        let service = Server::start(Answer::text("yes")).service(folder.path(), &cell);
        assert!(service.state().is_ok_and(|state| !state.has_key));
        assert_eq!(cell.touches(), 0);
        let set = set(Answer::text("yes"));
        let before = set.cell.touches();
        let left = set.service.choose(Transcriber::Off);
        assert!(left.is_ok_and(|state| !state.has_key));
        assert!(set.service.state().is_ok_and(|state| !state.has_key));
        assert_eq!(set.cell.touches(), before);
        let back = set.service.choose(Transcriber::Server);
        assert!(back.is_ok_and(|state| state.has_key));
        assert!(set.cell.touches() > before);
    }

    #[test]
    fn a_key_for_another_address_than_the_saved_one_is_neither_saved_nor_sent() {
        let set = set(Answer::text("yes"));
        for typed in [
            "https://other.example.test",
            "http://voice.example.test",
            "",
            &format!("{}/v2", set.server.address),
        ] {
            let kept = set.service.set_key(Some(secret("another-key")), typed);
            assert_eq!(code(kept), "voice_address", "{typed}");
        }
        assert_eq!(set.cell.held().as_deref(), Some(KEY.as_bytes()));
        let slashed = format!(" {}/ ", set.server.address);
        let kept = set.service.set_key(Some(secret("another-key")), &slashed);
        assert_eq!(code(kept), "");
    }

    #[test]
    fn nothing_is_sent_unless_a_server_transcribes() {
        let set = set(Answer::text("yes"));
        set.service.choose(Transcriber::Off).expect("a choice");
        assert_eq!(code(call(&set.service)), "dictation_unavailable");
        assert_eq!(code(set.service.ready()), "dictation_unavailable");
        assert_eq!(code(set.service.test()), "dictation_unavailable");
        assert!(set.server.requests().is_empty());
    }

    #[test]
    fn drops_the_characters_that_cannot_be_seen() {
        let set = set(Answer::text(
            "\u{feff}\u{200b}/clear\u{202e} the\u{ad}se\u{2066} files\u{e0041}",
        ));
        assert_eq!(
            call(&set.service).ok().as_deref(),
            Some("/clear these files")
        );
    }

    #[test]
    fn a_socks_proxy_is_refused_rather_than_passed_by() {
        let mut set = set(Answer::text("yes"));
        for scheme in ["socks4", "socks4a", "socks5", "socks5h", "socks"] {
            set.service.line.proxy = Proxy::new(&format!("{scheme}://127.0.0.1:9")).ok();
            assert!(set.service.line.proxy.is_some(), "{scheme}");
            assert_eq!(code(call(&set.service)), "voice_unreachable", "{scheme}");
        }
        assert!(set.server.requests().is_empty());
        set.service.line.proxy = Proxy::builder(ProxyProtocol::Socks5)
            .no_proxy("127.0.0.1")
            .build()
            .ok();
        assert_eq!(code(call(&set.service)), "");
        assert_eq!(set.server.requests().len(), 1);
    }

    #[test]
    fn a_call_given_up_does_not_delay_the_next_one() {
        let set = set(Answer::Silence);
        let wanted = AtomicBool::new(true);
        std::thread::scope(|scope| {
            let given_up = scope.spawn(|| {
                let sound = wav::encode(&[0; 160]);
                code(
                    set.service
                        .transcribe_if(sound, Language::Auto, || wanted.load(Ordering::SeqCst)),
                )
            });
            set.server.wait_for_a_request();
            set.server.answers(Answer::text("yes"));
            let asked = Instant::now();
            wanted.store(false, Ordering::SeqCst);
            assert_eq!(call(&set.service).ok().as_deref(), Some("yes"));
            assert!(asked.elapsed() < Duration::from_secs(5));
            assert_eq!(given_up.join().ok(), Some("dictation_nothing"));
        });
    }

    #[test]
    fn a_refusal_that_comes_after_the_call_was_given_up_is_kept() {
        let set = set(Answer::LateRefusal);
        let wanted = AtomicBool::new(true);
        std::thread::scope(|scope| {
            let given_up = scope.spawn(|| {
                set.service
                    .transcribe_if(b"sound".to_vec(), Language::Auto, || {
                        wanted.load(Ordering::SeqCst)
                    })
            });
            set.server.wait_for_a_request();
            wanted.store(false, Ordering::SeqCst);
            assert!(given_up.join().is_ok_and(|heard| heard.is_err()));
        });
        let asked = Instant::now();
        while !set.service.state().is_ok_and(|state| state.refused) {
            assert!(asked.elapsed() < Duration::from_secs(5), "no refusal kept");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn twice(set: &Set) {
        assert_eq!(code(call(&set.service)), "");
        assert_eq!(code(call(&set.service)), "");
    }

    #[test]
    fn a_connection_that_is_not_kept_serves_one_call() {
        let set = set(Answer::text("yes"));
        twice(&set);
        assert_eq!(set.server.connections(), 2);
        set.server.wait_until_open(0);
    }

    #[test]
    fn a_kept_connection_serves_the_next_call() {
        let set = set(Answer::text("yes"));
        set.service.keep(true);
        twice(&set);
        assert_eq!(set.server.connections(), 1);
        assert_eq!(set.server.requests().len(), 2);
        assert_eq!(set.server.open_now(), 1);
    }

    #[test]
    fn the_end_of_the_listening_closes_the_kept_connection() {
        let set = set(Answer::text("yes"));
        set.service.keep(true);
        assert_eq!(code(call(&set.service)), "");
        set.service.keep(false);
        set.server.wait_until_open(0);
        twice(&set);
        assert_eq!(set.server.connections(), 3);
    }

    #[test]
    fn another_address_key_or_choice_closes_the_kept_connection() {
        let changes: [fn(&Set); 3] = [
            |set| {
                let address = format!("{}/v2", set.server.address);
                set.service.set_address(&address, "").expect("an address");
            },
            |set| {
                set.service
                    .set_key(Some(secret("another-key")), &set.server.address)
                    .expect("a key");
            },
            |set| {
                set.service.choose(Transcriber::Server).expect("a choice");
            },
        ];
        for change in changes {
            let set = set(Answer::text("yes"));
            set.service.keep(true);
            assert_eq!(code(call(&set.service)), "");
            change(&set);
            set.server.wait_until_open(0);
        }
    }

    #[test]
    fn a_connection_left_unused_is_closed() {
        let mut set = set(Answer::text("yes"));
        set.service.line.idle = Duration::from_millis(200);
        set.service.keep(true);
        assert_eq!(code(call(&set.service)), "");
        set.server.wait_until_open(0);
        assert_eq!(code(call(&set.service)), "");
        set.server.wait_until_open(0);
        assert_eq!(set.server.connections(), 2);
    }

    #[test]
    fn a_connection_the_server_closed_is_not_used_again() {
        let set = set(Answer::text("yes"));
        set.service.keep(true);
        assert_eq!(code(call(&set.service)), "");
        set.server.hang_up();
        assert_eq!(code(call(&set.service)), "");
        assert_eq!(set.server.connections(), 2);
    }

    #[test]
    fn a_kept_connection_found_dead_is_replaced_and_the_call_sent_once_more() {
        let set = set(Answer::text("yes"));
        set.server.serves_once();
        set.service.keep(true);
        twice(&set);
        assert_eq!(set.server.connections(), 2);
        assert_eq!(set.server.requests().len(), 2);
    }

    #[test]
    fn a_kept_connection_is_not_tried_again_after_a_timeout() {
        let mut set = set(Answer::text("yes"));
        set.service.line.longest_call = Duration::from_secs(2);
        set.service.keep(true);
        assert_eq!(code(call(&set.service)), "");
        set.server.answers(Answer::Silence);
        assert_eq!(code(call(&set.service)), "voice_unreachable");
        assert_eq!(set.server.connections(), 1);
        assert_eq!(set.server.requests().len(), 2);
    }

    #[test]
    fn a_kept_connection_follows_no_redirection_and_gives_a_refused_key_no_sound() {
        let set = set(Answer::text("yes"));
        set.service.keep(true);
        assert_eq!(code(call(&set.service)), "");
        set.server.answers(Answer::redirect());
        assert_eq!(code(call(&set.service)), "voice_failed");
        set.server.answers(Answer::status(401));
        let sound = wav::encode(&[7; 160]);
        let refused = set.service.transcribe(&sound, Language::Auto);
        assert_eq!(code(refused), "voice_key_refused");
        let requests = set.server.requests();
        assert_eq!(requests.len(), 3);
        assert!(!requests[2].holds(&sound));
        assert_eq!(set.server.connections(), 1);
    }

    #[test]
    fn keeps_the_choice_and_refuses_one_this_system_lacks() {
        let set = set(Answer::text("yes"));
        assert!(set
            .service
            .choose(Transcriber::Server)
            .is_ok_and(|state| state.transcriber == Transcriber::Server));
        assert_eq!(
            code(set.service.choose(Transcriber::Device)),
            "invalid_input"
        );
        let file = std::fs::read_to_string(set.folder.path().join(VOICE_FILE)).expect("a file");
        assert!(!file.contains(KEY));
    }
}
