use crate::blocking;
use drover_core::keys::Secret;
use drover_core::settings::Language;
use drover_core::CoreError;
use drover_voice::dictation::{Dictation, Started};
use drover_voice::key::KeyCell;
use drover_voice::listening::{End, FreeListening, Told};
use drover_voice::service::{Service, VoiceState};
use drover_voice::settings::Transcriber;
use drover_voice::speech::Listening;
use serde::Serialize;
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
    #[cfg(not(target_os = "android"))]
    pub keyword: drover_voice::keyword::Keyword,
    #[cfg(not(target_os = "android"))]
    keyword_folder: Option<std::path::PathBuf>,
}

impl Voice {
    pub fn transcriber(&self) -> Result<Transcriber, CoreError> {
        self.service.transcriber()
    }

    pub fn leave(&self) {
        self.dictation.forget();
        self.free.leave();
        #[cfg(not(target_os = "android"))]
        self.keyword.stop();
    }
}

fn tell(live: &Channel, message: String) {
    if let Err(err) = live.send(InvokeResponseBody::Json(message)) {
        eprintln!("{err}");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Said {
    Transcribing(bool),
    Sentence(String),
    Failed(&'static str),
    Ended(&'static str),
}

impl From<Told> for Said {
    fn from(told: Told) -> Self {
        match told {
            Told::Transcribing(on) => Said::Transcribing(on),
            Told::Sentence(text) => Said::Sentence(text),
            Told::Failed(err) => Said::Failed(err.code()),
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

#[cfg(not(target_os = "android"))]
fn key_cell(identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::KeychainCell::new(identifier))
}

#[cfg(target_os = "android")]
fn key_cell(_identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::AndroidCell)
}

#[cfg(not(target_os = "android"))]
pub fn setup(app: &tauri::App, data_dir: &Path) {
    let folder = match app.path().resource_dir() {
        Ok(resources) => Some(resources.join("voice")),
        Err(err) => {
            eprintln!("{err}");
            None
        }
    };
    let present = folder.as_deref().is_some_and(drover_voice::vosk::present);
    let key = key_cell(&app.config().identifier);
    let service = Arc::new(Service::new(data_dir, key, present));
    let dictation = Dictation::new(service.clone());
    app.manage(Arc::new(Voice {
        free: FreeListening::beside(&dictation),
        dictation,
        service,
        keyword: Default::default(),
        keyword_folder: folder,
    }));
}

#[cfg(target_os = "android")]
pub fn setup(app: &tauri::App, data_dir: &Path) {
    let key = key_cell(&app.config().identifier);
    let service = Arc::new(Service::new(data_dir, key, true));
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
    }
}

pub async fn record(
    voice: &Arc<Voice>,
    webview: Webview,
    language: Language,
    hands_free: bool,
    deaf: usize,
    live: Channel,
) -> Result<Started, CoreError> {
    let listening = if hands_free {
        Listening::HandsFree
    } else {
        Listening::Button
    };
    let take = voice
        .free
        .begin_dictation(&voice.dictation, listening, language);
    take.deafen(deaf);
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
    deaf: usize,
    ticket: usize,
    live: Channel,
) -> Result<(), CoreError> {
    #[cfg(not(target_os = "android"))]
    voice.keyword.stop();
    let report = move |told| pass_on(&live, told);
    let begun = voice
        .free
        .begin(&voice.dictation, ticket, language, deaf, report);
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

#[cfg(not(target_os = "android"))]
pub async fn watch(voice: &Arc<Voice>, keyword: String, live: Channel) -> Result<(), CoreError> {
    use drover_voice::microphone::SystemMicrophone;
    use drover_voice::vosk::Watcher;

    if voice.transcriber()? != Transcriber::Server {
        return Err(CoreError::DictationUnavailable);
    }
    let folder = voice
        .keyword_folder
        .clone()
        .ok_or(CoreError::KeywordModel)?;
    let voice = voice.clone();
    blocking(move || {
        voice.free.interrupt(End::Stopped);
        voice.keyword.watch(
            Arc::new(SystemMicrophone),
            move || Watcher::open(&folder, &keyword),
            move |ending| tell(&live, format!("{{\"event\":\"{ending}\"}}")),
        )
    })
    .await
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
    if let Err(err) = crate::stop_phone_listening(webview.clone(), true).await {
        eprintln!("{err}");
    }
    if let Err(err) = crate::leave_keyword(webview, voice.inner(), true).await {
        eprintln!("{err}");
    }
    chosen
}

#[tauri::command]
pub async fn voice_address(voice: Shared<'_>, address: String) -> Result<VoiceState, CoreError> {
    answer(voice, move |service| service.set_address(&address)).await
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
    use drover_voice::phone::{ending, refusal, Line};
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
                    },
                )
                .map_err(refused)?;
            Ok(Box::new(Listened {
                webview: self.webview.clone(),
                line,
            }))
        }
    }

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
