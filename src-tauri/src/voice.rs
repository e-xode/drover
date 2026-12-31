use crate::blocking;
use drover_core::keys::Secret;
use drover_core::settings::Language;
use drover_core::CoreError;
use drover_voice::dictation::{Dictation, Started};
use drover_voice::key::KeyCell;
use drover_voice::service::{Service, VoiceState};
use drover_voice::settings::Transcriber;
use drover_voice::speech::Listening;
use std::path::Path;
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{Manager, State, Webview};

pub type Shared<'a> = State<'a, Arc<Voice>>;

const ENDING: &str = r#"{"ending":true}"#;

pub struct Voice {
    service: Arc<Service>,
    pub dictation: Dictation,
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
        #[cfg(not(target_os = "android"))]
        self.keyword.stop();
    }
}

fn tell(live: &Channel, message: String) {
    if let Err(err) = live.send(InvokeResponseBody::Json(message)) {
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
    app.manage(Arc::new(Voice {
        dictation: Dictation::new(service.clone()),
        service,
        keyword: Default::default(),
        keyword_folder: folder,
    }));
}

#[cfg(target_os = "android")]
pub fn setup(app: &tauri::App, data_dir: &Path) {
    let key = key_cell(&app.config().identifier);
    let service = Arc::new(Service::new(data_dir, key, true));
    app.manage(Arc::new(Voice {
        dictation: Dictation::new(service.clone()),
        service,
    }));
}

#[cfg(not(target_os = "android"))]
fn microphone(
    _webview: Webview,
    _voice: &Arc<Voice>,
) -> drover_voice::microphone::SystemMicrophone {
    drover_voice::microphone::SystemMicrophone
}

#[cfg(target_os = "android")]
fn microphone(webview: Webview, voice: &Arc<Voice>) -> android::PluginMicrophone {
    android::PluginMicrophone {
        webview,
        voice: voice.clone(),
    }
}

pub async fn record(
    voice: &Arc<Voice>,
    webview: Webview,
    language: Language,
    hands_free: bool,
    live: Channel,
) -> Result<Started, CoreError> {
    let listening = if hands_free {
        Listening::HandsFree
    } else {
        Listening::Button
    };
    let take = voice.dictation.begin(listening, language);
    let voice = voice.clone();
    blocking(move || {
        let ending = move || tell(&live, ENDING.to_string());
        voice
            .dictation
            .open(&take, &microphone(webview, &voice), ending)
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
        blocking(move || voice.dictation.choose(transcriber)).await
    };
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
    use drover_voice::phone::{refusal, Line};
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
    }

    #[derive(Deserialize)]
    struct Told {
        pcm: Option<String>,
        event: Option<String>,
    }

    pub struct PluginMicrophone {
        pub webview: Webview,
        pub voice: Arc<Voice>,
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

    fn hear(line: &Line, voice: &Voice, body: InvokeResponseBody) {
        let told = body.deserialize::<Told>().ok();
        let (pcm, event) = told.map_or((None, None), |told| (told.pcm, told.event));
        match pcm.and_then(|pcm| STANDARD.decode(pcm).ok()) {
            Some(sound) => line.sound(&sound),
            None => line.ended(event.as_deref(), || {
                voice.dictation.cancel();
            }),
        }
    }

    impl Microphone for PluginMicrophone {
        fn open(&self, blocks: Sender<Block>) -> Result<Guard, CoreError> {
            let line = Line::new(blocks);
            let (heard, voice) = (line.clone(), self.voice.clone());
            let live = Channel::new(move |body| {
                hear(&heard, &voice, body);
                Ok(())
            });
            self.webview
                .state::<crate::Dictation>()
                .0
                .run_mobile_plugin_with_webview::<IgnoredAny>(
                    &self.webview,
                    "startMicrophone",
                    Asked { live },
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
