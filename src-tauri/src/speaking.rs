use crate::blocking;
use drover_core::keys::Secret;
use drover_core::settings::Language;
use drover_core::CoreError;
use drover_voice::key::KeyCell;
use drover_voice::speaking::{holds_a_sound, SpeechService, SpeechState, SpeechVoice};
use std::path::Path;
use std::sync::Arc;
use tauri::ipc::Response;
use tauri::{Manager, State, Webview};

pub type Shared<'a> = State<'a, Arc<SpeechService>>;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Played {
    Ended,
    Stopped,
    Unavailable,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn key_cell(identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::KeychainCell::speech(identifier))
}

#[cfg(target_os = "ios")]
fn key_cell(_identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::AppleCell::SPEECH)
}

#[cfg(target_os = "android")]
fn key_cell(_identifier: &str) -> Box<dyn KeyCell> {
    Box::new(drover_voice::key::AndroidCell::SPEECH)
}

pub fn setup(app: &tauri::App, data_dir: &Path) {
    let key = key_cell(&app.config().identifier);
    app.manage(Arc::new(SpeechService::new(data_dir, key)));
}

pub fn leave(webview: &Webview) {
    if let Some(speech) = webview.try_state::<Arc<SpeechService>>() {
        speech.cancel();
        speech.keep(false);
        quiet(webview, &speech);
    }
}

fn quiet(webview: &Webview, speech: &SpeechService) {
    speech.hush();
    quiet_the_phone(webview);
}

#[cfg(target_os = "android")]
fn quiet_the_phone(webview: &Webview) {
    let webview = webview.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = android::hush(&webview).await {
            eprintln!("{err}");
        }
    });
}

#[cfg(not(target_os = "android"))]
fn quiet_the_phone(_webview: &Webview) {}

#[cfg(target_os = "android")]
mod android {
    use super::Played;
    use crate::ask_plugin;
    use drover_core::settings::Language;
    use drover_core::CoreError;
    use serde::{Deserialize, Serialize};
    use tauri::Webview;

    #[derive(Serialize)]
    struct Said {
        text: String,
        language: Option<Language>,
    }

    #[derive(Serialize)]
    struct Sound {
        sound: String,
    }

    #[derive(Deserialize)]
    struct Outcome {
        outcome: Played,
    }

    #[derive(Deserialize)]
    struct Available {
        available: bool,
    }

    pub async fn speak(
        webview: &Webview,
        text: String,
        language: Option<Language>,
    ) -> Result<(), CoreError> {
        ask_plugin::<()>(webview, "speak", Said { text, language }).await
    }

    pub async fn play(webview: &Webview, sound: String) -> Result<Played, CoreError> {
        ask_plugin::<Outcome>(webview, "playSound", Sound { sound })
            .await
            .map(|told| told.outcome)
            .map_err(|err| {
                eprintln!("{err}");
                CoreError::VoiceFailed
            })
    }

    pub async fn hush(webview: &Webview) -> Result<(), CoreError> {
        ask_plugin::<()>(webview, "stopSpeaking", ()).await
    }

    pub async fn available(webview: &Webview) -> Result<bool, CoreError> {
        ask_plugin::<Available>(webview, "speechAvailable", ())
            .await
            .map(|told| told.available)
    }
}

#[cfg(not(target_os = "android"))]
mod android {
    use super::Played;
    use drover_core::settings::Language;
    use drover_core::CoreError;
    use tauri::Webview;

    pub async fn speak(
        _webview: &Webview,
        _text: String,
        _language: Option<Language>,
    ) -> Result<(), CoreError> {
        Err(CoreError::InvalidInput("speech_speak".to_string()))
    }

    pub async fn play(_webview: &Webview, _sound: String) -> Result<Played, CoreError> {
        Err(CoreError::InvalidInput("speech_play".to_string()))
    }

    pub async fn hush(_webview: &Webview) -> Result<(), CoreError> {
        Ok(())
    }

    pub async fn available(_webview: &Webview) -> Result<bool, CoreError> {
        Ok(false)
    }
}

async fn answer(
    speech: Shared<'_>,
    job: impl FnOnce(&SpeechService) -> Result<SpeechState, CoreError> + Send + 'static,
) -> Result<SpeechState, CoreError> {
    let service = speech.inner().clone();
    blocking(move || job(&service)).await
}

#[tauri::command]
pub async fn speech_get(speech: Shared<'_>) -> Result<SpeechState, CoreError> {
    answer(speech, SpeechService::state).await
}

#[tauri::command]
pub async fn speech_choose(
    webview: Webview,
    speech: Shared<'_>,
    voice: SpeechVoice,
) -> Result<SpeechState, CoreError> {
    let service = speech.inner().clone();
    let chosen = answer(speech, move |service| service.choose(voice)).await;
    quiet(&webview, &service);
    chosen
}

#[tauri::command]
pub async fn speech_address(
    speech: Shared<'_>,
    address: String,
    model: String,
    name: String,
) -> Result<SpeechState, CoreError> {
    answer(speech, move |service| {
        service.set_address(&address, &model, &name)
    })
    .await
}

#[tauri::command]
pub async fn speech_key(
    speech: Shared<'_>,
    key: Option<String>,
    address: Option<String>,
) -> Result<SpeechState, CoreError> {
    let key = key.map(|key| Secret::new(key.into_bytes()));
    let address = address.unwrap_or_default();
    answer(speech, move |service| service.set_key(key, &address)).await
}

#[tauri::command]
pub async fn speech_test(speech: Shared<'_>) -> Result<SpeechState, CoreError> {
    let ticket = speech.ticket();
    answer(speech, move |service| service.test(ticket)).await
}

#[tauri::command]
pub async fn speech_fetch(speech: Shared<'_>, text: String) -> Result<Response, CoreError> {
    let service = speech.inner().clone();
    let ticket = service.ticket();
    blocking(move || service.fetch(ticket, &text))
        .await
        .map(Response::new)
}

#[tauri::command]
pub async fn speech_cancel(speech: Shared<'_>) -> Result<(), CoreError> {
    speech.cancel();
    Ok(())
}

#[tauri::command]
pub async fn speech_speak(
    webview: Webview,
    speech: Shared<'_>,
    text: String,
    language: Option<Language>,
) -> Result<(), CoreError> {
    let service = speech.inner().clone();
    let utterance = service.utterance();
    let reader = service.clone();
    match blocking(move || reader.voice()).await? {
        SpeechVoice::Device if service.still_to_say(utterance) => {
            android::speak(&webview, text, language).await
        }
        SpeechVoice::Device => Ok(()),
        _ => Err(CoreError::DictationUnavailable),
    }
}

#[tauri::command]
pub async fn speech_play(
    webview: Webview,
    speech: Shared<'_>,
    sound: String,
) -> Result<Played, CoreError> {
    if !holds_a_sound(&sound) {
        return Err(CoreError::InvalidInput("sound".to_string()));
    }
    let service = speech.inner().clone();
    let utterance = service.utterance();
    let reader = service.clone();
    match blocking(move || reader.voice()).await? {
        SpeechVoice::Server if service.still_to_say(utterance) => {
            android::play(&webview, sound).await
        }
        SpeechVoice::Server => Ok(Played::Stopped),
        _ => Err(CoreError::DictationUnavailable),
    }
}

#[tauri::command]
pub async fn speech_hush(webview: Webview, speech: Shared<'_>) -> Result<(), CoreError> {
    speech.hush();
    android::hush(&webview).await
}

#[tauri::command]
pub async fn speech_device(webview: Webview) -> Result<bool, CoreError> {
    android::available(&webview).await
}
