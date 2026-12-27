use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use drover_core::keys::{DeviceKeyVault, KeyStatus, PassphraseFileStore};
use drover_core::machines::{Machine, MachineStore, NewMachine};
use drover_core::names::TabKind;
use drover_core::ssh::HostKeyInfo;
use drover_core::tmux::{Session, Tab};
use drover_core::{CoreError, Drover, TerminalEvent, TerminalSink};
use serde::Serialize;
use std::path::Path;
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
}

fn build_vault(data_dir: &Path) -> DeviceKeyVault {
    let file = PassphraseFileStore::new(data_dir.join("device_key"));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        if !file.exists() {
            let keyring = drover_core::keys::KeyringStore::new("dev.exode.drover", "device-key");
            if keyring.is_available() {
                return DeviceKeyVault::new(Box::new(keyring));
            }
        }
    }
    DeviceKeyVault::new(Box::new(file))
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
) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_create(passphrase.as_deref())).await
}

#[tauri::command]
async fn key_unlock(drover: Shared<'_>, passphrase: String) -> Result<KeyStatus, CoreError> {
    let drover = drover.inner().clone();
    blocking(move || drover.key_unlock(&passphrase)).await
}

#[tauri::command]
async fn machines_list(drover: Shared<'_>) -> Result<Vec<Machine>, CoreError> {
    drover.machines_list()
}

#[tauri::command]
async fn machine_probe(
    drover: Shared<'_>,
    host: String,
    port: u16,
) -> Result<HostKeyInfo, CoreError> {
    drover.machine_probe(&host, port).await
}

#[tauri::command]
async fn machine_add(drover: Shared<'_>, machine: NewMachine) -> Result<Machine, CoreError> {
    drover.machine_add(machine)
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
async fn sessions_list(drover: Shared<'_>, machine_id: String) -> Result<Vec<Session>, CoreError> {
    drover.sessions_list(&machine_id).await
}

#[tauri::command]
async fn tab_create(
    drover: Shared<'_>,
    machine_id: String,
    session: String,
    kind: TabKind,
    directory: Option<String>,
    cols: u32,
    rows: u32,
) -> Result<Tab, CoreError> {
    drover
        .tab_create(
            &machine_id,
            &session,
            kind,
            directory.as_deref(),
            cols,
            rows,
        )
        .await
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
            TerminalEvent::Exit => app.emit(TERMINAL_EXIT_EVENT, TerminalExit { id }),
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
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let drover = Drover::new(
                build_vault(&data_dir),
                MachineStore::new(data_dir.join("machines.json")),
            );
            app.manage(Arc::new(drover));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            key_status,
            key_create,
            key_unlock,
            machines_list,
            machine_probe,
            machine_add,
            machine_remove,
            machine_trust_host_key,
            sessions_list,
            tab_create,
            tab_kill,
            terminal_open,
            terminal_write,
            terminal_resize,
            terminal_close
        ])
        .run(tauri::generate_context!())
        .expect("error while running Drover");
}
