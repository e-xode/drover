use crate::blocking;
use drover_core::keys::Secret;
use drover_core::settings::Language;
use drover_core::CoreError;
use drover_voice::dictation::{Dictation, Started};
use drover_voice::key::KeyCell;
use drover_voice::listening::{End, FreeListening, Reading, Told};
use drover_voice::microphone::Microphone;
use drover_voice::output::Output;
use drover_voice::service::{Service, VoiceState};
use drover_voice::settings::Transcriber;
use drover_voice::speech::{FreeSilence, Limits, Listening, Way};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody, IpcResponse};
use tauri::{Manager, State, Webview};

pub type Shared<'a> = State<'a, Arc<Voice>>;

const ENDING: &str = r#"{"ending":true}"#;

pub struct Voice {
    service: Arc<Service>,
    pub dictation: Dictation,
    pub free: FreeListening,
}

impl Voice {
    pub fn transcriber(&self) -> Result<Transcriber, CoreError> {
        self.service.transcriber()
    }

    pub fn keep(&self, keeping: bool) {
        self.service.keep(keeping);
    }

    pub fn leave(&self) {
        self.dictation.forget();
        self.free.leave();
        self.keep(false);
    }
}

fn tell(live: &Channel, message: String) {
    if let Err(err) = live.send(InvokeResponseBody::Json(message)) {
        eprintln!("{err}");
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WatchKind {
    Reading,
    Check,
}

impl WatchKind {
    pub fn goes_on(self, transcriber: Transcriber) -> bool {
        matches!((self, transcriber), (Self::Reading, Transcriber::Server))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Said {
    Hearing(bool),
    Transcribing(bool),
    Sentence(String),
    Failed(&'static str),
    Watched(u32),
    Interrupted(bool),
    Ended(&'static str),
}

impl From<Told> for Said {
    fn from(told: Told) -> Self {
        match told {
            Told::Hearing(on) => Said::Hearing(on),
            Told::Transcribing(on) => Said::Transcribing(on),
            Told::Sentence(text) => Said::Sentence(text),
            Told::Failed(err) => Said::Failed(err.code()),
            Told::Watched(milliseconds) => Said::Watched(milliseconds),
            Told::Interrupted => Said::Interrupted(true),
            Told::Ended(End::Stopped) => Said::Ended("stopped"),
            Told::Ended(End::Left) => Said::Ended("left"),
            Told::Ended(End::Failed(err)) => Said::Ended(err.code()),
        }
    }
}

fn pass_on(live: &Channel, told: Told) {
    if let Err(err) = Said::from(told).body().and_then(|body| live.send(body)) {
        eprintln!("{err}");
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn key_cell(identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::KeychainCell::new(identifier))
}

#[cfg(target_os = "ios")]
fn key_cell(_identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::AppleCell::VOICE)
}

#[cfg(target_os = "android")]
fn key_cell(_identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::AndroidCell::VOICE)
}

pub fn setup(app: &tauri::App, data_dir: &Path) {
    let key = key_cell(&app.config().identifier);
    let service = Arc::new(Service::new(data_dir, key));
    let dictation = Dictation::new(service.clone());
    app.manage(Arc::new(Voice {
        free: FreeListening::beside(&dictation),
        dictation,
        service,
    }));
}

#[cfg(not(target_os = "android"))]
fn microphone(
    _webview: Webview,
    _voice: &Arc<Voice>,
    _free: bool,
) -> drover_voice::microphone::SystemMicrophone {
    drover_voice::microphone::SystemMicrophone
}

#[cfg(target_os = "android")]
fn microphone(webview: Webview, voice: &Arc<Voice>, free: bool) -> android::PluginMicrophone {
    android::PluginMicrophone {
        webview,
        voice: voice.clone(),
        free,
        watch: false,
        cancelled: false,
    }
}

#[cfg(not(target_os = "android"))]
fn watching_microphone(_webview: Webview, _voice: &Arc<Voice>, way: Way) -> Box<dyn Microphone> {
    if way.cancels_echo() {
        Box::new(drover_voice::microphone::EchoCancelledMicrophone)
    } else {
        Box::new(drover_voice::microphone::SystemMicrophone)
    }
}

#[cfg(target_os = "android")]
fn watching_microphone(webview: Webview, voice: &Arc<Voice>, way: Way) -> Box<dyn Microphone> {
    Box::new(android::PluginMicrophone {
        webview,
        voice: voice.clone(),
        free: true,
        watch: true,
        cancelled: way.cancels_echo(),
    })
}

#[cfg(not(target_os = "android"))]
fn current_output(_webview: &Webview) -> Result<Output, CoreError> {
    Ok(drover_voice::output::system())
}

#[cfg(target_os = "android")]
fn current_output(webview: &Webview) -> Result<Output, CoreError> {
    android::output(webview)
}

fn watched(
    voice: &Arc<Voice>,
    webview: Webview,
    goes_on: bool,
) -> Result<(Box<dyn Microphone>, Reading), CoreError> {
    let output = current_output(&webview)?;
    let way = output.way().ok_or(CoreError::MicrophoneUnavailable)?;
    let microphone = watching_microphone(webview.clone(), voice, way);
    let reading = Reading {
        way,
        goes_on,
        same_output: Box::new(move || {
            current_output(&webview).is_ok_and(|now| now.same_as(&output))
        }),
    };
    Ok((microphone, reading))
}

pub async fn watch_reading(
    voice: &Arc<Voice>,
    webview: Webview,
    language: Language,
    ticket: usize,
    goes_on: bool,
    silence: FreeSilence,
    live: Channel,
) -> Result<(), CoreError> {
    let report = move |told| pass_on(&live, told);
    let begun = voice
        .free
        .begin(&voice.dictation, ticket, language, silence, report);
    let Some(session) = begun else {
        return Ok(());
    };
    let voice = voice.clone();
    blocking(move || {
        let (microphone, reading) =
            watched(&voice, webview, goes_on).inspect_err(|_| voice.free.abandon(&session))?;
        voice
            .free
            .open_watching(&session, microphone.as_ref(), reading)
            .map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn voice_output(webview: Webview) -> Result<Output, CoreError> {
    blocking(move || current_output(&webview)).await
}

pub async fn record(
    voice: &Arc<Voice>,
    webview: Webview,
    language: Language,
    limits: Limits,
    live: Channel,
) -> Result<Started, CoreError> {
    let take = voice
        .free
        .begin_dictation(&voice.dictation, Listening::Button(limits), language);
    let voice = voice.clone();
    blocking(move || {
        let ending = move || tell(&live, ENDING.to_string());
        voice
            .dictation
            .open(&take, &microphone(webview, &voice, false), ending)
    })
    .await
}

pub async fn listen_freely(
    voice: &Arc<Voice>,
    webview: Webview,
    language: Language,
    ticket: usize,
    silence: FreeSilence,
    live: Channel,
) -> Result<(), CoreError> {
    let report = move |told| pass_on(&live, told);
    let begun = voice
        .free
        .begin(&voice.dictation, ticket, language, silence, report);
    let Some(session) = begun else {
        return Ok(());
    };
    let voice = voice.clone();
    blocking(move || {
        voice
            .free
            .open(&session, &microphone(webview, &voice, true))
            .map(|_| ())
    })
    .await
}

pub async fn heard(voice: &Arc<Voice>) -> Option<Result<Option<String>, CoreError>> {
    if !voice.dictation.running() {
        return None;
    }
    let voice = voice.clone();
    Some(blocking(move || voice.dictation.heard().unwrap_or(Ok(None))).await)
}

async fn answer(
    voice: Shared<'_>,
    job: impl FnOnce(&Service) -> Result<VoiceState, CoreError> + Send + 'static,
) -> Result<VoiceState, CoreError> {
    let service = voice.service.clone();
    blocking(move || job(&service)).await
}

#[tauri::command]
pub async fn voice_get(voice: Shared<'_>) -> Result<VoiceState, CoreError> {
    answer(voice, Service::state).await
}

#[tauri::command]
pub async fn voice_choose(
    webview: Webview,
    voice: Shared<'_>,
    transcriber: Transcriber,
) -> Result<VoiceState, CoreError> {
    let chosen = {
        let voice = voice.inner().clone();
        blocking(move || {
            let chosen = voice.dictation.choose(transcriber);
            voice.free.interrupt(End::Stopped);
            chosen
        })
        .await
    };
    if let Err(err) = crate::stop_phone_listening(webview, true).await {
        eprintln!("{err}");
    }
    chosen
}

#[tauri::command]
pub async fn voice_address(
    voice: Shared<'_>,
    address: String,
    model: String,
) -> Result<VoiceState, CoreError> {
    answer(voice, move |service| service.set_address(&address, &model)).await
}

#[tauri::command]
pub async fn voice_key(
    voice: Shared<'_>,
    key: Option<String>,
    address: Option<String>,
) -> Result<VoiceState, CoreError> {
    let key = key.map(|key| Secret::new(key.into_bytes()));
    let address = address.unwrap_or_default();
    answer(voice, move |service| service.set_key(key, &address)).await
}

#[tauri::command]
pub async fn voice_test(voice: Shared<'_>) -> Result<VoiceState, CoreError> {
    answer(voice, Service::test).await
}

#[cfg(target_os = "android")]
mod android {
    use super::Voice;
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use drover_core::CoreError;
    use drover_voice::microphone::{Block, Guard, Microphone};
    use drover_voice::output::Output;
    use drover_voice::phone::{ending, refusal, voice_began, Line};
    use serde::de::IgnoredAny;
    use serde::{Deserialize, Serialize};
    use std::sync::mpsc::Sender;
    use std::sync::Arc;
    use tauri::ipc::{Channel, InvokeResponseBody};
    use tauri::plugin::mobile::PluginInvokeError;
    use tauri::{Manager, Webview};

    #[derive(Serialize)]
    struct Asked {
        live: Channel,
        free: bool,
        watch: bool,
        cancelled: bool,
    }

    #[derive(Deserialize)]
    struct Told {
        pcm: Option<String>,
        event: Option<String>,
    }

    pub struct PluginMicrophone {
        pub webview: Webview,
        pub voice: Arc<Voice>,
        pub free: bool,
        pub watch: bool,
        pub cancelled: bool,
    }

    pub fn output(webview: &Webview) -> Result<Output, CoreError> {
        webview
            .state::<crate::Dictation>()
            .0
            .run_mobile_plugin::<Output>("voiceOutput", ())
            .map_err(|err| {
                eprintln!("{err}");
                CoreError::MicrophoneUnavailable
            })
    }

    struct Listened {
        webview: Webview,
        line: Line,
    }

    fn refused(err: PluginInvokeError) -> CoreError {
        let code = match &err {
            PluginInvokeError::InvokeRejected(refused) => refused.code.clone(),
            _ => None,
        };
        eprintln!("{err}");
        refusal(code.as_deref())
    }

    fn over(voice: &Voice, free: bool, event: Option<&str>) {
        if free {
            voice.free.interrupt(ending(event));
        } else {
            voice.dictation.cancel();
        }
    }

    fn hear(line: &Line, voice: &Voice, free: bool, body: InvokeResponseBody) {
        let told = body.deserialize::<Told>().ok();
        let (pcm, event) = told.map_or((None, None), |told| (told.pcm, told.event));
        match pcm.and_then(|pcm| STANDARD.decode(pcm).ok()) {
            Some(sound) => line.sound(&sound),
            None if voice_began(event.as_deref()) => voice.free.voiced(),
            None => line.ended(event.as_deref(), || over(voice, free, event.as_deref())),
        }
    }

    impl Microphone for PluginMicrophone {
        fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
            let line = Line::new(blocks);
            let (heard, voice, free) = (line.clone(), self.voice.clone(), self.free);
            let live = Channel::new(move |body| {
                hear(&heard, &voice, free, body);
                Ok(())
            });
            self.webview
                .state::<crate::Dictation>()
                .0
                .run_mobile_plugin_with_webview::<IgnoredAny>(
                    &self.webview,
                    "startMicrophone",
                    Asked {
                        live,
                        free: self.free,
                        watch: self.watch,
                        cancelled: self.cancelled,
                    },
                )
                .map_err(refused)?;
            Ok(Box::new(Listened {
                webview: self.webview.clone(),
                line,
            }))
        }
    }

    impl drover_voice::microphone::Held for Listened {}

    impl Drop for Listened {
        fn drop(&mut self) {
            self.line.close();
            let stopped = self
                .webview
                .state::<crate::Dictation>()
                .0
                .run_mobile_plugin::<IgnoredAny>("stopMicrophone", ());
            if let Err(err) = stopped {
                eprintln!("{err}");
            }
        }
    }
}
