use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use drover_core::config::ConfigStore;
use drover_core::engine_cli::REPORTING;
use drover_core::hooks::{HookAction, HookAgent, Hooks};
use drover_core::key_file::KeyCandidate;
use drover_core::keys::{DeviceKeyVault, KeyStatus, SecretStore, SelectedStore};
use drover_core::machines::{Machine, MachineChange, MachineTest, NewMachine};
use drover_core::names::TabKind;
use drover_core::settings::{Language, Settings};
use drover_core::ssh::Probe;
use drover_core::theme::{Appearance, CustomTheme, ThemeName};
use drover_core::tmux::{Listing, Session, Tab};
use drover_core::{CoreError, Drover, StoredKey, TerminalEvent, TerminalSink};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const KEYCHAIN_SERVICE: &str = "dev.exode.drover";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const RENAMING_PATIENCE: drover_core::data_folders::Patience =
    drover_core::data_folders::Patience {
        attempts: 10,
        pause: std::time::Duration::from_millis(200),
    };

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn settle_data_folders<R: tauri::Runtime>(
    context: &mut tauri::Context<R>,
) -> Result<(), CoreError> {
    use drover_core::data_folders::{settle, Home, EARLIER_IDENTIFIER};
    let roots = [dirs::data_local_dir(), dirs::data_dir()];
    let settled = settle(
        roots.into_iter().flatten(),
        &context.config().identifier,
        RENAMING_PATIENCE,
    )?;
    for remark in &settled.remarks {
        eprintln!("{remark}");
    }
    if settled.home == Home::Earlier {
        context.config_mut().identifier = EARLIER_IDENTIFIER.to_string();
    }
    Ok(())
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn settle_data_folders<R: tauri::Runtime>(
    _context: &mut tauri::Context<R>,
) -> Result<(), CoreError> {
    Ok(())
}

fn build_vault(data_dir: &Path) -> DeviceKeyVault {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let keychain: Option<Box<dyn SecretStore>> = Some(Box::new(
        drover_core::keys::KeyringStore::new(KEYCHAIN_SERVICE, "device-key"),
    ));
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let keychain: Option<Box<dyn SecretStore>> = None;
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
fn with_machine_keys(drover: Drover) -> Drover {
    drover.with_shelf(Box::new(drover_core::shelf::KeychainShelf::new(
        KEYCHAIN_SERVICE,
    )))
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn with_machine_keys(drover: Drover) -> Drover {
    drover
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

#[tauri::command]
async fn key_status(drover: Shared<'_>) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_status()).await
}

#[tauri::command]
async fn key_create(
    drover: Shared<'_>,
    passphrase: Option<String>,
    replace_unreadable: bool,
) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_create(passphrase.as_deref(), replace_unreadable)).await
}

#[tauri::command]
async fn key_unlock(drover: Shared<'_>, passphrase: String) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_unlock(&passphrase)).await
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
) -> Result<KeyStatus, CoreError> {
    let home = home_dir(&app)?;
    let vault = drover.inner().clone();
    let status = blocking(move || {
        vault.key_import(
            &home,
            &path,
            file_passphrase.as_deref(),
            passphrase.as_deref(),
            replace,
        )
    })
    .await?;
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
) -> Result<StoredKey, CoreError> {
    let home = home_dir(&app)?;
    let drover = drover.inner().clone();
    blocking(move || drover.key_add(&home, &path, file_passphrase.as_deref())).await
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
    drover: Shared<'_>,
    machine_id: String,
    change: MachineChange,
) -> Result<Machine, CoreError> {
    drover.machine_update(&machine_id, change).await
}

#[tauri::command]
async fn machine_reconnect(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.machine_reconnect(&machine_id).await
}

#[tauri::command]
async fn machine_test(
    app: AppHandle,
    drover: Shared<'_>,
    test: MachineTest,
) -> Result<(), CoreError> {
    let home = home_dir(&app)?;
    drover.machine_test(&home, test).await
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
async fn machine_add(drover: Shared<'_>, machine: NewMachine) -> Result<Machine, CoreError> {
    drover.machine_add(machine)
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
    drover: Shared<'_>,
    machine_id: String,
    host_key: String,
) -> Result<Machine, CoreError> {
    drover.machine_trust_host_key(&machine_id, &host_key).await
}

#[tauri::command]
async fn engine_install(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.engine_install(&machine_id).await
}

#[tauri::command]
async fn engine_update(drover: Shared<'_>, machine_id: String) -> Result<(), CoreError> {
    drover.engine_install_needing(&machine_id, REPORTING).await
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
    drover.sessions_list(&machine_id).await
}

#[tauri::command]
async fn machine_rename(
    drover: Shared<'_>,
    machine_id: String,
    label: String,
) -> Result<Machine, CoreError> {
    drover.machine_rename(&machine_id, &label)
}

#[tauri::command]
async fn machines_order(drover: Shared<'_>, ids: Vec<String>) -> Result<Vec<Machine>, CoreError> {
    drover.machines_order(&ids)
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
async fn session_rename(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    name: String,
) -> Result<(), CoreError> {
    drover.session_rename(&machine_id, &session, &name).await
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
    settle_data_folders(&mut context)
        .expect("error while taking over the data of an earlier Drover");
    tauri::Builder::default()
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let drover = Drover::new(build_vault(&data_dir), config_store(app, &data_dir)?);
            let drover = with_this_computer(app, drover)?;
            app.manage(Arc::new(with_machine_keys(drover)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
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
            session_rename,
            session_create,
            tab_create,
            tab_rename,
            tab_kill,
            terminal_open,
            terminal_write,
            image_upload,
            window_fullscreen,
            terminal_resize,
            terminal_close
        ])
        .run(context)
        .expect("error while running Drover");
}
