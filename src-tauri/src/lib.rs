mod speaking;
mod voice;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use drover_core::config::ConfigStore;
use drover_core::engine_cli::RECOMMENDED;
use drover_core::hooks::{HookAction, HookAgent, Hooks};
use drover_core::key_file::{KeyCandidate, KeyPick};
#[cfg(mobile)]
use drover_core::keys::KeyState;
use drover_core::keys::{DeviceKeyVault, KeyStatus, SecretStore, SelectedStore};
use drover_core::machines::{Machine, MachineChange, MachineTest, NewMachine};
use drover_core::names::TabKind;
use drover_core::reply::ReplyAction;
use drover_core::settings::{Language, Settings};
use drover_core::ssh::Probe;
use drover_core::theme::{Appearance, CustomTheme, ThemeName};
use drover_core::tmux::{Listing, Session, Tab};
use drover_core::{CoreError, Drover, StoredKey, TerminalEvent, TerminalSink};
use drover_voice::dictation::Started;
use drover_voice::listening::End;
use drover_voice::settings::Transcriber;
use drover_voice::speech::{FreeSilence, Limits};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, State};

const TERMINAL_DATA_EVENT: &str = "terminal:data";
const TERMINAL_EXIT_EVENT: &str = "terminal:exit";

type Shared<'a> = State<'a, Arc<Drover>>;

#[derive(Clone, Serialize)]
struct TerminalData {
    id: u64,
    data: String,
}

#[derive(Clone, Serialize)]
struct TerminalExit {
    id: u64,
    lost: bool,
}

#[cfg(target_os = "android")]
fn device_lock(data_dir: &Path) -> Arc<drover_core::device_lock::DeviceLock> {
    drover_core::device_lock::DeviceLock::new(
        Box::new(drover_core::device_lock::Keystore),
        data_dir,
    )
}

#[cfg(target_os = "ios")]
fn device_lock(data_dir: &Path) -> Arc<drover_core::device_lock::DeviceLock> {
    use drover_core::device_lock::{AppleItems, DeviceLock, ItemSafe};
    DeviceLock::new(Box::new(ItemSafe::new(AppleItems, data_dir)), data_dir)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYCHAIN_SERVICE: &str = "dev.exode.drover";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const RENAMING_PATIENCE: drover_core::data_folders::Patience =
    drover_core::data_folders::Patience {
        attempts: 10,
        pause: std::time::Duration::from_millis(200),
    };

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn settle_data_folders<R: tauri::Runtime>(context: &mut tauri::Context<R>) {
    use drover_core::data_folders::{settle, Home, EARLIER_IDENTIFIER};
    let roots = [dirs::data_local_dir(), dirs::data_dir()];
    let settled = settle(
        roots.into_iter().flatten(),
        &context.config().identifier,
        RENAMING_PATIENCE,
    );
    for remark in &settled.remarks {
        eprintln!("{remark}");
    }
    if settled.home == Home::Earlier {
        context.config_mut().identifier = EARLIER_IDENTIFIER.to_string();
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn settle_data_folders<R: tauri::Runtime>(_context: &mut tauri::Context<R>) {}

fn build_vault(data_dir: &Path) -> DeviceKeyVault {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let keychain: Option<Box<dyn SecretStore>> = Some(Box::new(
        drover_core::keys::KeyringStore::new(KEYCHAIN_SERVICE, "device-key"),
    ));
    #[cfg(mobile)]
    let keychain: Option<Box<dyn SecretStore>> = Some(Box::new(
        drover_core::device_lock::LockStore::new(device_lock(data_dir)),
    ));
    DeviceKeyVault::new(Box::new(SelectedStore::new(data_dir, keychain)))
}

fn home_dir(app: &AppHandle) -> Result<PathBuf, CoreError> {
    app.path()
        .home_dir()
        .map_err(|err| CoreError::Io(err.to_string()))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn config_store(app: &tauri::App, data_dir: &Path) -> tauri::Result<ConfigStore> {
    let config = app.path().home_dir()?.join(".drover").join("config.json");
    Ok(ConfigStore::new(config).with_legacy(data_dir.join("machines.json")))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn config_store(_app: &tauri::App, data_dir: &Path) -> tauri::Result<ConfigStore> {
    Ok(ConfigStore::new(data_dir.join("config.json")).with_legacy(data_dir.join("machines.json")))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn with_machine_keys(drover: Drover, _data_dir: &Path) -> Drover {
    use drover_core::shelf::KeychainShelf;
    drover
        .with_shelf(Box::new(KeychainShelf::new(KEYCHAIN_SERVICE)))
        .with_password_shelf(Box::new(KeychainShelf::of_passwords(KEYCHAIN_SERVICE)))
}

#[cfg(target_os = "android")]
fn with_machine_keys(drover: Drover, data_dir: &Path) -> Drover {
    use drover_core::device_lock::LockShelf;
    drover
        .with_shelf(Box::new(drover_core::shelf::RememberingShelf::new(
            Box::new(LockShelf::new(device_lock(data_dir))),
        )))
        .with_password_shelf(Box::new(LockShelf::of_passwords(device_lock(data_dir))))
}

#[cfg(target_os = "ios")]
fn with_machine_keys(drover: Drover, data_dir: &Path) -> Drover {
    use drover_core::device_lock::LockShelf;
    drover.with_password_shelf(Box::new(LockShelf::of_passwords(device_lock(data_dir))))
}

#[cfg(desktop)]
fn with_this_computer(app: &tauri::App, drover: Drover) -> tauri::Result<Drover> {
    let paths = app.path();
    Ok(drover.on_this_computer(&paths.home_dir()?, &paths.local_data_dir()?))
}

#[cfg(mobile)]
fn with_this_computer(_app: &tauri::App, drover: Drover) -> tauri::Result<Drover> {
    Ok(drover)
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, CoreError> + Send + 'static,
) -> Result<T, CoreError> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|err| CoreError::KeyStore(err.to_string()))?
}

#[derive(Clone, Default, Deserialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct Approval {
    title: String,
    subtitle: String,
}

#[cfg(mobile)]
const APPROVAL_TITLE: &str = "Drover";

#[cfg(target_os = "android")]
const STILL_CLOSED: CoreError = CoreError::KeyNeedsCode;

#[cfg(target_os = "ios")]
const STILL_CLOSED: CoreError = CoreError::KeyLocked;

#[cfg(target_os = "android")]
async fn approve(app: &AppHandle, approval: &Option<Approval>) -> Result<(), CoreError> {
    use tauri_plugin_biometric::{AuthOptions, BiometricExt};
    let app = app.clone();
    let texts = approval.clone().unwrap_or_default();
    blocking(move || {
        let written = |text: String| Some(text).filter(|text| !text.trim().is_empty());
        let options = AuthOptions {
            allow_device_credential: true,
            title: written(texts.title).or_else(|| Some(APPROVAL_TITLE.to_string())),
            subtitle: written(texts.subtitle),
            confirmation_required: Some(true),
            ..Default::default()
        };
        app.biometric()
            .authenticate(String::new(), options)
            .map_err(|_| CoreError::KeyLocked)
    })
    .await
}

#[cfg(target_os = "ios")]
async fn approve(_app: &AppHandle, approval: &Option<Approval>) -> Result<(), CoreError> {
    let reason = approval
        .as_ref()
        .map(|texts| texts.title.clone())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| APPROVAL_TITLE.to_string());
    blocking(move || drover_core::device_lock::approve(&reason)).await
}

#[cfg(mobile)]
fn code_only(err: CoreError) -> CoreError {
    match err {
        CoreError::KeyLocked => STILL_CLOSED,
        other => other,
    }
}

#[cfg(mobile)]
fn awaits_approval(status: &KeyStatus) -> bool {
    status.state == KeyState::Locked && !status.needs_passphrase
}

#[cfg(mobile)]
async fn approval_opens(drover: &Arc<Drover>) -> bool {
    let drover = drover.clone();
    let status = blocking(move || drover.key_status()).await;
    !matches!(status, Ok(status) if status.state == KeyState::Locked && status.needs_passphrase)
}

#[cfg(mobile)]
async fn approved<T, F, Fut>(
    app: &AppHandle,
    drover: &Arc<Drover>,
    approval: &Option<Approval>,
    attempt: F,
) -> Result<T, CoreError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, CoreError>>,
{
    match attempt().await {
        Err(CoreError::KeyLocked) if approval_opens(drover).await => {
            approve(app, approval).await?;
            attempt().await.map_err(code_only)
        }
        attempted => attempted,
    }
}

#[cfg(desktop)]
async fn approved<T, F, Fut>(
    _app: &AppHandle,
    _drover: &Arc<Drover>,
    _approval: &Option<Approval>,
    attempt: F,
) -> Result<T, CoreError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, CoreError>>,
{
    attempt().await
}

#[cfg(mobile)]
async fn unlock(
    app: &AppHandle,
    drover: Arc<Drover>,
    passphrase: String,
    approval: Option<Approval>,
) -> Result<KeyStatus, CoreError> {
    let attempt = || {
        let drover = drover.clone();
        let passphrase = passphrase.clone();
        blocking(move || drover.key_unlock(&passphrase))
    };
    let opened = match attempt().await {
        Ok(status) if !awaits_approval(&status) => status,
        Ok(_) | Err(CoreError::KeyLocked) => {
            approve(app, &approval).await?;
            attempt().await.map_err(code_only)?
        }
        Err(err) => return Err(err),
    };
    if awaits_approval(&opened) {
        return Err(STILL_CLOSED);
    }
    if opened.state != KeyState::Ready || !opened.moves_to_device_lock {
        return Ok(opened);
    }
    let moving = || {
        let drover = drover.clone();
        blocking(move || drover.key_move_to_device_lock())
    };
    let moved = approved(app, &drover, &approval, moving).await;
    match moved {
        Ok(moved) => Ok(moved),
        Err(CoreError::KeyLocked) => Ok(opened),
        Err(_) => blocking(move || drover.key_move_failed()).await,
    }
}

#[cfg(desktop)]
async fn unlock(
    _app: &AppHandle,
    drover: Arc<Drover>,
    passphrase: String,
    _approval: Option<Approval>,
) -> Result<KeyStatus, CoreError> {
    blocking(move || drover.key_unlock(&passphrase)).await
}

#[cfg(target_os = "android")]
fn pick(app: &AppHandle, drover: &Drover) -> Result<Option<KeyPick>, CoreError> {
    use drover_core::key_file::MAX_KEY_FILE;
    use std::io::Read;
    use tauri_plugin_dialog::DialogExt;
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let Some(file) = app.dialog().file().blocking_pick_file() else {
        return Ok(None);
    };
    let hint = file.to_string();
    let mut options = OpenOptions::new();
    options.read(true);
    let opened = app
        .fs()
        .open(file, options)
        .map_err(|_| CoreError::KeyFileUnreadable)?;
    let room = MAX_KEY_FILE + 1;
    let mut bytes = drover_core::keys::Secret::new(Vec::with_capacity(room as usize));
    opened
        .take(room)
        .read_to_end(&mut bytes)
        .map_err(|_| CoreError::KeyFileUnreadable)?;
    drover.key_pick(bytes, &hint).map(Some)
}

#[cfg(not(target_os = "android"))]
fn pick(_app: &AppHandle, _drover: &Drover) -> Result<Option<KeyPick>, CoreError> {
    Err(CoreError::InvalidInput("pick".to_string()))
}

#[tauri::command]
async fn key_pick(app: AppHandle, drover: Shared<'_>) -> Result<Option<KeyPick>, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || {
        pick(&app, &drover).or_else(|err| {
            drover.key_pick_drop()?;
            Err(err)
        })
    })
    .await
}

#[tauri::command]
async fn key_pick_drop(drover: Shared<'_>) -> Result<(), CoreError> {
    drover.key_pick_drop()
}

#[cfg(target_os = "android")]
const ANDROID_PACKAGE: &str = "net.e_xode.drover";

#[cfg(target_os = "android")]
struct Dictation(tauri::plugin::PluginHandle<tauri::Wry>);

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct DictationAsked {
    language: Language,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordingAsked {
    language: Language,
    live: tauri::ipc::Channel,
    silence: u32,
    longest: u32,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListeningAsked {
    language: Language,
    live: tauri::ipc::Channel,
    silence_ms: u32,
}

#[cfg(target_os = "android")]
#[derive(Serialize)]
struct ListeningLeft {
    over: bool,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct Dictated {
    text: Option<String>,
}

#[cfg(target_os = "android")]
fn dictation() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("dictation")
        .setup(|app, api| {
            let handle = api.register_android_plugin(ANDROID_PACKAGE, "DictationPlugin")?;
            app.manage(Dictation(handle));
            Ok(())
        })
        .build()
}

#[cfg(target_os = "android")]
struct Clipboard(tauri::plugin::PluginHandle<tauri::Wry>);

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct ClipboardText {
    text: Option<String>,
}

#[cfg(target_os = "android")]
fn clipboard() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("clipboard")
        .setup(|app, api| {
            let handle = api.register_android_plugin(ANDROID_PACKAGE, "ClipboardPlugin")?;
            app.manage(Clipboard(handle));
            Ok(())
        })
        .build()
}

#[cfg(target_os = "android")]
#[tauri::command]
async fn clipboard_read(webview: tauri::Webview) -> Result<String, CoreError> {
    webview
        .state::<Clipboard>()
        .0
        .run_mobile_plugin_with_webview_async::<ClipboardText>(&webview, "read", ())
        .await
        .map(|read| read.text.unwrap_or_default())
        .map_err(|_| CoreError::InvalidInput("clipboard_read".to_string()))
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
async fn clipboard_read() -> Result<String, CoreError> {
    Err(CoreError::InvalidInput("clipboard_read".to_string()))
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum RecordingState {
    Recording,
    Sheet,
    Cancelled,
}

#[cfg(target_os = "android")]
#[derive(Deserialize)]
struct RecordingStarted {
    state: RecordingState,
}

#[cfg(target_os = "android")]
fn dictation_error(err: tauri::plugin::mobile::PluginInvokeError) -> CoreError {
    use tauri::plugin::mobile::PluginInvokeError;
    match err {
        PluginInvokeError::InvokeRejected(refused) => match refused.code.as_deref() {
            Some("unavailable") => CoreError::DictationUnavailable,
            Some("nothing") => CoreError::DictationNothing,
            Some("denied") => CoreError::DictationDenied,
            _ => CoreError::DictationFailed,
        },
        _ => CoreError::DictationFailed,
    }
}

#[cfg(target_os = "android")]
async fn ask_plugin<T: serde::de::DeserializeOwned>(
    webview: &tauri::Webview,
    command: &str,
    payload: impl Serialize,
) -> Result<T, CoreError> {
    webview
        .state::<Dictation>()
        .0
        .run_mobile_plugin_with_webview_async::<T>(webview, command, payload)
        .await
        .map_err(dictation_error)
}

#[cfg(target_os = "android")]
async fn hear(webview: tauri::Webview, language: Language) -> Result<Option<String>, CoreError> {
    ask_plugin::<Dictated>(&webview, "dictate", DictationAsked { language })
        .await
        .map(|dictated| dictated.text)
}

#[cfg(not(target_os = "android"))]
async fn hear(_webview: tauri::Webview, _language: Language) -> Result<Option<String>, CoreError> {
    Err(CoreError::InvalidInput("dictate".to_string()))
}

#[tauri::command]
async fn dictate(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
    language: Language,
) -> Result<Option<String>, CoreError> {
    match voice.transcriber()? {
        Transcriber::Device => hear(webview, language).await,
        _ => Err(CoreError::DictationUnavailable),
    }
}

#[cfg(target_os = "android")]
async fn start_recording(
    webview: tauri::Webview,
    language: Language,
    limits: Limits,
    live: tauri::ipc::Channel,
) -> Result<RecordingState, CoreError> {
    ask_plugin::<RecordingStarted>(
        &webview,
        "startRecording",
        RecordingAsked {
            language,
            live,
            silence: limits.silence(),
            longest: limits.longest(),
        },
    )
    .await
    .map(|started| started.state)
}

#[cfg(not(target_os = "android"))]
async fn start_recording(
    _webview: tauri::Webview,
    _language: Language,
    _limits: Limits,
    _live: tauri::ipc::Channel,
) -> Result<RecordingState, CoreError> {
    Err(CoreError::InvalidInput("dictation_start".to_string()))
}

#[cfg(target_os = "android")]
async fn recorded(webview: tauri::Webview) -> Result<Option<String>, CoreError> {
    ask_plugin::<Dictated>(&webview, "recorded", ())
        .await
        .map(|dictated| dictated.text)
}

#[cfg(not(target_os = "android"))]
async fn recorded(_webview: tauri::Webview) -> Result<Option<String>, CoreError> {
    Err(CoreError::InvalidInput("dictation_heard".to_string()))
}

#[cfg(target_os = "android")]
async fn end_recording(webview: tauri::Webview, command: &str) -> Result<(), CoreError> {
    ask_plugin::<()>(&webview, command, ()).await
}

#[cfg(not(target_os = "android"))]
async fn end_recording(_webview: tauri::Webview, command: &str) -> Result<(), CoreError> {
    Err(CoreError::InvalidInput(command.to_string()))
}

#[tauri::command]
async fn dictation_start(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
    language: Language,
    live: tauri::ipc::Channel,
    silence: Option<u32>,
    longest: Option<u32>,
) -> Result<RecordingState, CoreError> {
    let limits = Limits::new(silence, longest);
    match voice.transcriber()? {
        Transcriber::Off => Err(CoreError::DictationUnavailable),
        Transcriber::Device => {
            voice.dictation.forget();
            start_recording(webview, language, limits, live).await
        }
        Transcriber::Server => voice::record(voice.inner(), webview, language, limits, live)
            .await
            .map(|started| match started {
                Started::Recording => RecordingState::Recording,
                Started::Cancelled => RecordingState::Cancelled,
            }),
    }
}

#[tauri::command]
async fn dictation_heard(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
) -> Result<Option<String>, CoreError> {
    match voice::heard(voice.inner()).await {
        Some(heard) => heard,
        None => recorded(webview).await,
    }
}

#[tauri::command]
async fn dictation_stop(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
) -> Result<(), CoreError> {
    if voice.dictation.stop() {
        Ok(())
    } else {
        end_recording(webview, "stopRecording").await
    }
}

#[tauri::command]
async fn dictation_cancel(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
) -> Result<(), CoreError> {
    if voice.dictation.cancel() {
        Ok(())
    } else {
        end_recording(webview, "cancelRecording").await
    }
}

#[cfg(target_os = "android")]
async fn start_phone_listening(
    webview: tauri::Webview,
    language: Language,
    silence: FreeSilence,
    live: tauri::ipc::Channel,
) -> Result<(), CoreError> {
    ask_plugin::<()>(
        &webview,
        "startFree",
        ListeningAsked {
            language,
            live,
            silence_ms: silence.millis(),
        },
    )
    .await
}

#[cfg(not(target_os = "android"))]
async fn start_phone_listening(
    _webview: tauri::Webview,
    _language: Language,
    _silence: FreeSilence,
    _live: tauri::ipc::Channel,
) -> Result<(), CoreError> {
    Err(CoreError::InvalidInput("listening_start".to_string()))
}

#[cfg(target_os = "android")]
async fn stop_phone_listening(webview: tauri::Webview, over: bool) -> Result<(), CoreError> {
    ask_plugin::<()>(&webview, "stopFree", ListeningLeft { over }).await
}

#[cfg(not(target_os = "android"))]
async fn stop_phone_listening(_webview: tauri::Webview, _over: bool) -> Result<(), CoreError> {
    Ok(())
}

#[tauri::command]
async fn listening_start(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
    speech: speaking::Shared<'_>,
    language: Language,
    live: tauri::ipc::Channel,
    watch: Option<voice::WatchKind>,
    silence: Option<u32>,
) -> Result<(), CoreError> {
    let ticket = voice.free.ticket();
    let silence = FreeSilence::new(silence);
    let transcriber = voice.transcriber()?;
    if transcriber != Transcriber::Off && !matches!(watch, Some(voice::WatchKind::Check)) {
        voice.keep(true);
        speech.keep(true);
    }
    match (transcriber, watch) {
        (Transcriber::Off, _) => Err(CoreError::DictationUnavailable),
        (transcriber, Some(kind)) => {
            let goes_on = kind.goes_on(transcriber);
            let voice = voice.inner();
            voice::watch_reading(voice, webview, language, ticket, goes_on, silence, live).await
        }
        (Transcriber::Device, None) if !voice.free.still_wanted(ticket) => Ok(()),
        (Transcriber::Device, None) => {
            voice.dictation.forget();
            voice.free.stop();
            start_phone_listening(webview, language, silence, live).await
        }
        (Transcriber::Server, None) => {
            voice::listen_freely(voice.inner(), webview, language, ticket, silence, live).await
        }
    }
}

#[tauri::command]
async fn listening_stop(
    webview: tauri::Webview,
    voice: voice::Shared<'_>,
    speech: speaking::Shared<'_>,
    over: bool,
) -> Result<(), CoreError> {
    voice.free.interrupt(End::Stopped);
    if over {
        voice.keep(false);
        speech.keep(false);
    }
    stop_phone_listening(webview, over).await
}

#[tauri::command]
async fn listening_hush(voice: voice::Shared<'_>, milliseconds: u32) -> Result<(), CoreError> {
    voice.dictation.hush(milliseconds);
    voice.free.hush(milliseconds);
    Ok(())
}

#[cfg(target_os = "android")]
fn drop_phone_listening(webview: &tauri::Webview) {
    let webview = webview.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = stop_phone_listening(webview, true).await {
            eprintln!("{err}");
        }
    });
}

#[tauri::command]
async fn key_status(drover: Shared<'_>) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_status()).await
}

#[tauri::command]
async fn key_create(
    app: AppHandle,
    drover: Shared<'_>,
    passphrase: Option<String>,
    replace_unreadable: bool,
    approval: Option<Approval>,
) -> Result<KeyStatus, CoreError> {
    let attempt = || {
        let drover = drover.inner().clone();
        let passphrase = passphrase.clone();
        blocking(move || drover.key_create(passphrase.as_deref(), replace_unreadable))
    };
    approved(&app, drover.inner(), &approval, attempt).await
}

#[tauri::command]
async fn key_unlock(
    app: AppHandle,
    drover: Shared<'_>,
    passphrase: Option<String>,
    approval: Option<Approval>,
) -> Result<KeyStatus, CoreError> {
    let passphrase = passphrase.unwrap_or_default();
    unlock(&app, drover.inner().clone(), passphrase, approval).await
}

#[tauri::command]
async fn key_candidates(
    app: AppHandle,
    drover: Shared<'_>,
) -> Result<Vec<KeyCandidate>, CoreError> {
    let home = home_dir(&app)?;
    let drover = drover.inner().clone();
    blocking(move || Ok(drover.key_candidates(&home))).await
}

#[tauri::command]
async fn key_import(
    app: AppHandle,
    drover: Shared<'_>,
    path: String,
    file_passphrase: Option<String>,
    passphrase: Option<String>,
    replace: bool,
    approval: Option<Approval>,
) -> Result<KeyStatus, CoreError> {
    let home = home_dir(&app)?;
    let attempt = || {
        let vault = drover.inner().clone();
        let (home, path) = (home.clone(), path.clone());
        let (file_passphrase, passphrase) = (file_passphrase.clone(), passphrase.clone());
        blocking(move || {
            vault.key_import(
                &home,
                &path,
                file_passphrase.as_deref(),
                passphrase.as_deref(),
                replace,
            )
        })
    };
    let status = approved(&app, drover.inner(), &approval, attempt).await?;
    drover.reset_connections().await;
    Ok(status)
}

#[tauri::command]
async fn key_list(drover: Shared<'_>) -> Result<Vec<StoredKey>, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_list()).await
}

#[tauri::command]
async fn key_add(
    app: AppHandle,
    drover: Shared<'_>,
    path: String,
    file_passphrase: Option<String>,
    approval: Option<Approval>,
) -> Result<StoredKey, CoreError> {
    let home = home_dir(&app)?;
    let attempt = || {
        let drover = drover.inner().clone();
        let (home, path, file_passphrase) = (home.clone(), path.clone(), file_passphrase.clone());
        blocking(move || drover.key_add(&home, &path, file_passphrase.as_deref()))
    };
    approved(&app, drover.inner(), &approval, attempt).await
}

#[tauri::command]
async fn key_preview(
    app: AppHandle,
    drover: Shared<'_>,
    path: String,
    file_passphrase: Option<String>,
) -> Result<StoredKey, CoreError> {
    let home = home_dir(&app)?;
    let drover = drover.inner().clone();
    blocking(move || drover.key_preview(&home, &path, file_passphrase.as_deref())).await
}

#[tauri::command]
async fn key_release(drover: Shared<'_>, name: String) -> Result<(), CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_release(&name)).await
}

#[tauri::command]
async fn machine_update(
    app: AppHandle,
    drover: Shared<'_>,
    machine_id: String,
    change: MachineChange,
    approval: Option<Approval>,
) -> Result<Machine, CoreError> {
    let attempt = || drover.machine_update(&machine_id, change.clone());
    let machine = approved(&app, drover.inner(), &approval, attempt).await?;
    publish_one(drover.inner(), machine_id);
    Ok(machine)
}

#[tauri::command]
async fn machine_reconnect(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.machine_reconnect(&machine_id).await
}

#[tauri::command]
async fn machine_check(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.machine_check(&machine_id).await
}

#[tauri::command]
async fn machine_test(
    app: AppHandle,
    drover: Shared<'_>,
    test: MachineTest,
    approval: Option<Approval>,
) -> Result<(), CoreError> {
    let home = home_dir(&app)?;
    let attempt = || drover.machine_test(&home, test.clone());
    approved(&app, drover.inner(), &approval, attempt).await
}

#[tauri::command]
async fn settings_get(drover: Shared<'_>) -> Result<Settings, CoreError> {
    drover.settings()
}

#[tauri::command]
async fn settings_language(drover: Shared<'_>, language: Language) -> Result<Settings, CoreError> {
    drover.set_language(language)
}

#[tauri::command]
async fn theme_get(drover: Shared<'_>) -> Result<Appearance, CoreError> {
    drover.appearance()
}

#[tauri::command]
async fn theme_choose(drover: Shared<'_>, name: ThemeName) -> Result<Appearance, CoreError> {
    drover.choose_theme(name)
}

#[tauri::command]
async fn theme_customize(drover: Shared<'_>, custom: CustomTheme) -> Result<Appearance, CoreError> {
    drover.customize_theme(custom)
}

#[tauri::command]
async fn machines_list(drover: Shared<'_>) -> Result<Vec<Machine>, CoreError> {
    drover.machines_list()
}

#[tauri::command]
async fn machine_probe(drover: Shared<'_>, host: String, port: u16) -> Result<Probe, CoreError> {
    drover.machine_probe(&host, port).await
}

#[tauri::command]
async fn machine_add(
    app: AppHandle,
    drover: Shared<'_>,
    machine: NewMachine,
    approval: Option<Approval>,
) -> Result<Machine, CoreError> {
    let attempt = || {
        let drover = drover.inner().clone();
        let machine = machine.clone();
        blocking(move || drover.machine_add(machine))
    };
    approved(&app, drover.inner(), &approval, attempt).await
}

#[tauri::command]
async fn local_available(drover: Shared<'_>) -> Result<bool, CoreError> {
    drover.local_available()
}

#[tauri::command]
async fn machine_add_local(drover: Shared<'_>, label: String) -> Result<Machine, CoreError> {
    drover.machine_add_local(&label)
}

#[tauri::command]
async fn machine_remove(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.machine_remove(&machine_id).await
}

#[tauri::command]
async fn machine_trust_host_key(
    app: AppHandle,
    drover: Shared<'_>,
    machine_id: String,
    host_key: String,
    approval: Option<Approval>,
) -> Result<Machine, CoreError> {
    let attempt = || drover.machine_trust_host_key(&machine_id, &host_key);
    approved(&app, drover.inner(), &approval, attempt).await
}

#[tauri::command]
async fn engine_install(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.engine_install(&machine_id).await
}

#[tauri::command]
async fn engine_update(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover
        .engine_install_needing(&machine_id, RECOMMENDED)
        .await
}

#[tauri::command]
async fn hooks_list(drover: Shared<'_>, machine_id: String) -> Result<Hooks, CoreError> {
    drover.hooks(&machine_id, None).await
}

#[tauri::command]
async fn hook_set(
    drover: Shared<'_>,
    machine_id: String,
    agent: HookAgent,
    installed: bool,
) -> Result<Hooks, CoreError> {
    let action = if installed {
        HookAction::Install
    } else {
        HookAction::Remove
    };
    drover.hooks(&machine_id, Some((action, agent))).await
}

#[tauri::command]
async fn sessions_list(drover: Shared<'_>, machine_id: String) -> Result<Listing, CoreError> {
    let listing = drover.sessions_list(&machine_id).await?;
    if drover.shared_waits(&machine_id) {
        publish_one(drover.inner(), machine_id);
    }
    Ok(listing)
}

fn publish_shared(drover: &Arc<Drover>) {
    let due = match drover.shared_due() {
        Ok(due) => due,
        Err(err) => {
            eprintln!("{err}");
            return;
        }
    };
    for machine_id in due {
        publish_one(drover, machine_id);
    }
}

fn publish_one(drover: &Arc<Drover>, machine_id: String) {
    let drover = drover.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = drover.shared_publish(&machine_id).await {
            eprintln!("{err}");
        }
    });
}

#[tauri::command]
async fn machine_rename(
    drover: Shared<'_>,
    machine_id: String,
    label: String,
) -> Result<Machine, CoreError> {
    let machine = drover.machine_rename(&machine_id, &label)?;
    publish_one(drover.inner(), machine_id);
    Ok(machine)
}

#[tauri::command]
async fn machines_order(drover: Shared<'_>, ids: Vec<String>) -> Result<Vec<Machine>, CoreError> {
    let machines = drover.machines_order(&ids)?;
    publish_shared(drover.inner());
    Ok(machines)
}

#[tauri::command]
async fn sessions_order(
    drover: Shared<'_>,
    machine_id: String,
    names: Vec<String>,
) -> Result<(), CoreError> {
    drover.sessions_order(&machine_id, &names).await
}

#[tauri::command]
async fn session_hide(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    hidden: bool,
) -> Result<(), CoreError> {
    drover.session_hide(&machine_id, &session, hidden).await
}

#[tauri::command]
async fn tabs_order(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    names: Vec<String>,
) -> Result<(), CoreError> {
    drover.tabs_order(&machine_id, &session, &names).await
}

#[tauri::command]
async fn session_rename(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    name: String,
) -> Result<String, CoreError> {
    drover.session_rename(&machine_id, &session, &name).await
}

#[tauri::command]
async fn session_delete(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
) -> Result<(), CoreError> {
    drover.session_delete(&machine_id, &session).await
}

#[tauri::command]
async fn session_create(
    drover: Shared<'_>,
    machine_id: String,
    cols: u32,
    rows: u32,
) -> Result<Session, CoreError> {
    drover.session_create(&machine_id, cols, rows).await
}

#[tauri::command]
async fn tab_create(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    kind: TabKind,
    from_tab: Option<String>,
    cols: u32,
    rows: u32,
) -> Result<Tab, CoreError> {
    drover
        .tab_create(&machine_id, &session, kind, from_tab.as_deref(), cols, rows)
        .await
}

#[tauri::command]
async fn tab_rename(
    drover: Shared<'_>,
    machine_id: String,
    tmux_name: String,
    title: String,
) -> Result<(), CoreError> {
    drover.tab_rename(&machine_id, &tmux_name, &title).await
}

#[tauri::command]
async fn tab_reply(
    drover: Shared<'_>,
    machine_id: String,
    tab: String,
    action: ReplyAction,
) -> Result<Option<String>, CoreError> {
    drover.tab_reply(&machine_id, &tab, action).await
}

#[tauri::command]
async fn tab_kill(
    drover: Shared<'_>,
    machine_id: String,
    tmux_name: String,
) -> Result<(), CoreError> {
    drover.tab_kill(&machine_id, &tmux_name).await
}

#[tauri::command]
async fn terminal_open(
    app: AppHandle,
    drover: Shared<'_>,
    machine_id: String,
    tmux_name: String,
    cols: u32,
    rows: u32,
) -> Result<u64, CoreError> {
    let sink: TerminalSink = Arc::new(move |id, event| {
        let _ = match event {
            TerminalEvent::Data(bytes) => app.emit(
                TERMINAL_DATA_EVENT,
                TerminalData {
                    id,
                    data: STANDARD.encode(bytes),
                },
            ),
            TerminalEvent::Exit { lost } => {
                app.emit(TERMINAL_EXIT_EVENT, TerminalExit { id, lost })
            }
        };
    });
    drover
        .terminal_open(&machine_id, &tmux_name, cols, rows, sink)
        .await
}

#[tauri::command]
async fn terminal_write(drover: Shared<'_>, id: u64, data: String) -> Result<(), CoreError> {
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| CoreError::InvalidInput("data".to_string()))?;
    drover.terminal_write(id, bytes).await
}

#[tauri::command]
async fn image_upload(
    drover: Shared<'_>,
    machine_id: String,
    data: String,
) -> Result<String, CoreError> {
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| CoreError::InvalidInput("data".to_string()))?;
    drover.image_upload(&machine_id, bytes).await
}

#[cfg(desktop)]
#[tauri::command]
fn window_fullscreen(window: tauri::WebviewWindow, on: bool) -> tauri::Result<()> {
    window.set_fullscreen(on)
}

#[cfg(mobile)]
#[tauri::command]
fn window_fullscreen(_on: bool) {}

#[tauri::command]
async fn terminal_resize(
    drover: Shared<'_>,
    id: u64,
    cols: u32,
    rows: u32,
) -> Result<(), CoreError> {
    drover.terminal_resize(id, cols, rows).await
}

#[tauri::command]
async fn terminal_close(drover: Shared<'_>, id: u64) -> Result<(), CoreError> {
    drover.terminal_close(id).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    settle_data_folders(&mut context);
    let builder = tauri::Builder::default().plugin(
        tauri_plugin_opener::Builder::new()
            .open_js_links_on_click(false)
            .build(),
    );
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(tauri_plugin_biometric::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(dictation())
        .plugin(clipboard());
    #[cfg(target_os = "ios")]
    let builder = builder.on_window_event(|_, event| {
        if matches!(event, tauri::WindowEvent::Suspended) {
            drover_core::device_lock::forget_approval();
        }
    });
    builder
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            #[cfg(target_os = "ios")]
            {
                if let Err(err) = drover_core::device_lock::exclude_from_backups(&data_dir) {
                    eprintln!("{err}");
                }
                if let Err(err) = drover_core::device_lock::start_in(&data_dir) {
                    eprintln!("{err}");
                }
            }
            let drover = Drover::new(build_vault(&data_dir), config_store(app, &data_dir)?);
            let drover = with_this_computer(app, drover)?;
            app.manage(Arc::new(with_machine_keys(drover, &data_dir)));
            voice::setup(app, &data_dir);
            speaking::setup(app, &data_dir);
            Ok(())
        })
        .on_page_load(|webview, payload| {
            let loading = payload.event() == PageLoadEvent::Started;
            if loading {
                speaking::leave(webview);
            }
            if let Some(voice) = webview.try_state::<Arc<voice::Voice>>().filter(|_| loading) {
                voice.leave();
                #[cfg(target_os = "android")]
                drop_phone_listening(webview);
            }
        })
        .invoke_handler(tauri::generate_handler![
            key_pick,
            key_pick_drop,
            key_status,
            key_create,
            key_unlock,
            key_candidates,
            key_import,
            key_list,
            key_add,
            key_preview,
            key_release,
            machine_update,
            machine_reconnect,
            machine_check,
            machine_test,
            settings_get,
            settings_language,
            theme_get,
            theme_choose,
            theme_customize,
            machines_list,
            machine_probe,
            machine_add,
            local_available,
            machine_add_local,
            machine_remove,
            machine_trust_host_key,
            engine_install,
            engine_update,
            hooks_list,
            hook_set,
            sessions_list,
            machine_rename,
            machines_order,
            sessions_order,
            session_hide,
            tabs_order,
            session_rename,
            session_delete,
            session_create,
            tab_create,
            tab_rename,
            tab_reply,
            tab_kill,
            terminal_open,
            terminal_write,
            image_upload,
            clipboard_read,
            dictate,
            dictation_start,
            dictation_heard,
            dictation_stop,
            dictation_cancel,
            listening_start,
            listening_stop,
            listening_hush,
            voice::voice_get,
            voice::voice_choose,
            voice::voice_address,
            voice::voice_key,
            voice::voice_test,
            voice::voice_output,
            speaking::speech_get,
            speaking::speech_choose,
            speaking::speech_address,
            speaking::speech_key,
            speaking::speech_test,
            speaking::speech_fetch,
            speaking::speech_cancel,
            speaking::speech_speak,
            speaking::speech_play,
            speaking::speech_hush,
            speaking::speech_device,
            window_fullscreen,
            terminal_resize,
            terminal_close
        ])
        .run(context)
        .expect("error while running Drover");
}
