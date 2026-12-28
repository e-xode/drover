use crate::config::ConfigStore;
use crate::engine_bundle::{bundled_engine, bundled_system, BundledEngine};
use crate::engine_cli::{self, Survey};
use crate::error::CoreError;
use crate::images;
use crate::key_file::{self, KeyCandidate};
use crate::keys::{decode_stored, install_command, DeviceKeyVault, KeyStatus};
use crate::machines::{
    new_machine_id, validate_host, validate_port, validate_user, Machine, MachineChange,
    MachineTest, NewMachine, LABEL_MAX,
};
use crate::names::{
    automatic_number, through_sh, tmux_name, validate_session_name, validate_tmux_name, TabKind,
};
use crate::settings::Settings;
use crate::shelf::{key_name, KeyShelf};
use crate::ssh::{
    next_output, parse_host_key, probe_host_key, Connection, ExecOutput, HostKeyInfo, Probe,
    TerminalOutput, TerminalWriter,
};
use crate::tmux::{self, Listing, Session, Tab};
use russh::keys::{PrivateKey, PublicKey};
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Notify};

const REFUSAL_LIMIT: usize = 3;
const REFUSAL_WINDOW: Duration = Duration::from_secs(600);

pub enum TerminalEvent {
    Data(Vec<u8>),
    Exit,
}

pub type TerminalSink = Arc<dyn Fn(u64, TerminalEvent) + Send + Sync>;

type MachineLink = Arc<Mutex<LinkState>>;

#[derive(Default)]
struct LinkState {
    connection: Option<Arc<Connection>>,
    refused: bool,
}

type PerEndpoint<T> = HashMap<(String, u16), T>;
type Gate = Arc<tokio::sync::Mutex<()>>;

#[derive(Default)]
struct Refusals {
    times: std::sync::Mutex<PerEndpoint<Vec<Instant>>>,
    gates: std::sync::Mutex<PerEndpoint<Gate>>,
}

impl Refusals {
    fn recent(
        &self,
        host: &str,
        port: u16,
        change: impl FnOnce(&mut Vec<Instant>),
    ) -> Result<usize, CoreError> {
        let mut known = self
            .times
            .lock()
            .map_err(|_| CoreError::Io("the refusal count is unavailable".to_string()))?;
        let times = known.entry((host.to_ascii_lowercase(), port)).or_default();
        times.retain(|time| time.elapsed() < REFUSAL_WINDOW);
        change(times);
        Ok(times.len())
    }

    fn gate(&self, host: &str, port: u16) -> Result<Gate, CoreError> {
        let mut gates = self
            .gates
            .lock()
            .map_err(|_| CoreError::Io("the refusal count is unavailable".to_string()))?;
        Ok(gates
            .entry((host.to_ascii_lowercase(), port))
            .or_default()
            .clone())
    }

    async fn open(
        &self,
        host: &str,
        port: u16,
        user: &str,
        host_key: &PublicKey,
        device_key: Arc<PrivateKey>,
    ) -> Result<Connection, CoreError> {
        let gate = self.gate(host, port)?;
        let _turn = gate.lock().await;
        if self.recent(host, port, |_| {})? >= REFUSAL_LIMIT {
            return Err(CoreError::AttemptsPaused);
        }
        let outcome = Connection::open(host, port, user, host_key, device_key).await;
        match &outcome {
            Ok(_) => self.recent(host, port, Vec::clear)?,
            Err(CoreError::AuthFailed) => {
                self.recent(host, port, |times| times.push(Instant::now()))?
            }
            Err(_) => 0,
        };
        outcome
    }
}

struct OpenTerminal {
    writer: TerminalWriter,
    closing: Notify,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredKey {
    pub name: String,
    pub public_key: String,
    pub install_command: String,
}

impl StoredKey {
    fn new(name: String, key: &PrivateKey) -> Result<Self, CoreError> {
        let public_key = key.public_key().to_openssh()?;
        Ok(Self {
            name,
            install_command: install_command(&public_key),
            public_key,
        })
    }

    fn unreadable(name: String) -> Self {
        Self {
            name,
            public_key: String::new(),
            install_command: String::new(),
        }
    }

    fn holds(&self, key: &PrivateKey) -> bool {
        PublicKey::from_openssh(&self.public_key)
            .is_ok_and(|stored| stored.key_data() == key.public_key().key_data())
    }
}

fn valid_label(label: &str) -> Result<String, CoreError> {
    let label = label.trim();
    if label.is_empty() || label.chars().count() > LABEL_MAX || label.chars().any(char::is_control)
    {
        return Err(CoreError::InvalidInput("label".to_string()));
    }
    Ok(label.to_string())
}

fn whole(listing: Listing) -> Result<Vec<Session>, CoreError> {
    match listing.engine {
        None | Some(CoreError::EngineRequired | CoreError::EngineUnusable) => Ok(listing.sessions),
        Some(hidden) => Err(hidden),
    }
}

fn read_output(connection: &Connection, output: ExecOutput) -> Result<String, CoreError> {
    engine_cli::refused(&output)?;
    match output.status {
        Some(0) => Ok(output.stdout),
        _ if connection.is_windows() => Err(CoreError::WindowsMachine),
        _ => Err(CoreError::RemoteCommand(output.stderr.trim().to_string())),
    }
}

pub struct Drover {
    vault: DeviceKeyVault,
    shelf: Option<Box<dyn KeyShelf>>,
    config: ConfigStore,
    connections: Mutex<HashMap<String, MachineLink>>,
    terminals: Arc<Mutex<HashMap<u64, Arc<OpenTerminal>>>>,
    next_terminal: AtomicU64,
    refusals: Refusals,
    offered: Option<&'static str>,
}

impl Drover {
    pub fn new(vault: DeviceKeyVault, config: ConfigStore) -> Self {
        Self {
            vault,
            shelf: None,
            config,
            connections: Mutex::new(HashMap::new()),
            terminals: Arc::new(Mutex::new(HashMap::new())),
            next_terminal: AtomicU64::new(1),
            refusals: Refusals::default(),
            offered: bundled_system(),
        }
    }

    pub fn offering_engine_for(mut self, system: Option<&'static str>) -> Self {
        self.offered = system;
        self
    }

    pub fn with_shelf(mut self, shelf: Box<dyn KeyShelf>) -> Self {
        self.shelf = Some(shelf);
        self
    }

    fn shelf(&self) -> Result<&dyn KeyShelf, CoreError> {
        self.shelf
            .as_deref()
            .ok_or_else(|| CoreError::KeyStore("no system keychain".to_string()))
    }

    fn shelved_key(&self, name: &str) -> Result<Option<PrivateKey>, CoreError> {
        self.shelf()?
            .load(name)?
            .map(|secret| decode_stored(&secret))
            .transpose()
    }

    fn machine_key(&self, name: &str) -> Result<Arc<PrivateKey>, CoreError> {
        if name.is_empty() {
            return self.vault.private_key();
        }
        self.shelved_key(name)?
            .map(Arc::new)
            .ok_or(CoreError::KeyUnknown)
    }

    pub fn key_list(&self) -> Result<Vec<StoredKey>, CoreError> {
        if self.shelf.is_none() {
            return Ok(Vec::new());
        }
        let mut keys = Vec::new();
        for name in self.config.keys()? {
            let Some(secret) = self.shelf()?.load(&name)? else {
                continue;
            };
            keys.push(match decode_stored(&secret) {
                Ok(key) => StoredKey::new(name, &key)?,
                Err(_) => StoredKey::unreadable(name),
            });
        }
        Ok(keys)
    }

    pub fn key_preview(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
    ) -> Result<StoredKey, CoreError> {
        let key = key_file::read_key(&key_file::resolve_path(path, home), file_passphrase)?;
        StoredKey::new(String::new(), &key)
    }

    pub fn key_add(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
    ) -> Result<StoredKey, CoreError> {
        let path = key_file::resolve_path(path, home);
        let key = key_file::read_key(&path, file_passphrase)?;
        let known = self.key_list()?;
        if let Some(same) = known.iter().find(|stored| stored.holds(&key)) {
            return Ok(same.clone());
        }
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let (name, already_shelved) = self.free_key_name(&file_name, &key)?;
        if !already_shelved {
            self.shelf()?.save(&name, &key.to_bytes()?)?;
            if self.shelved_key(&name)?.is_none() {
                return Err(CoreError::KeyStore(
                    "the key was not stored as written".to_string(),
                ));
            }
        }
        self.config.add_key(&name)?;
        StoredKey::new(name, &key)
    }

    fn free_key_name(
        &self,
        file_name: &str,
        key: &PrivateKey,
    ) -> Result<(String, bool), CoreError> {
        let listed = self.config.keys()?;
        let mut taken = listed.clone();
        taken.extend(self.config.list()?.into_iter().map(|machine| machine.key));
        loop {
            let name = key_name(file_name, &taken);
            let Some(secret) = self.shelf()?.load(&name)? else {
                return Ok((name, false));
            };
            let same = decode_stored(&secret).is_ok_and(|shelved| {
                shelved.public_key().key_data() == key.public_key().key_data()
            });
            if same {
                return Ok((name, true));
            }
            taken.push(name);
        }
    }

    fn require_known_key(&self, name: &str) -> Result<(), CoreError> {
        if name.is_empty() || self.config.keys()?.iter().any(|known| known == name) {
            Ok(())
        } else {
            Err(CoreError::KeyUnknown)
        }
    }

    pub async fn machine_update(
        &self,
        id: &str,
        mut change: MachineChange,
    ) -> Result<Machine, CoreError> {
        change.label = valid_label(&change.label)?;
        validate_host(&change.host)?;
        validate_user(&change.user)?;
        validate_port(change.port)?;
        self.require_known_key(&change.key)?;
        let previous = self.config.get(id)?;
        let moved = change.host != previous.host || change.port != previous.port;
        change.host_key = match (moved, change.host_key.as_deref()) {
            (true, Some(line)) => {
                Some(HostKeyInfo::from_public_key(&parse_host_key(line)?)?.public_key)
            }
            (true, None) => return Err(CoreError::HostKeyUnknown),
            (false, Some(_)) => return Err(CoreError::InvalidInput("hostKey".to_string())),
            (false, None) => None,
        };
        let machine = self.config.update_machine(id, &change)?;
        if moved || machine.user != previous.user || machine.key != previous.key {
            self.drop_connection(id).await;
        }
        if machine.key != previous.key {
            self.forget_unused_key(&previous.key)?;
        }
        Ok(machine)
    }

    pub async fn machine_reconnect(&self, id: &str) -> Result<(), CoreError> {
        self.config.get(id)?;
        self.link(id).await.lock().await.refused = false;
        Ok(())
    }

    pub async fn machine_test(&self, home: &Path, test: MachineTest) -> Result<(), CoreError> {
        validate_host(&test.host)?;
        validate_user(&test.user)?;
        validate_port(test.port)?;
        let host_key = parse_host_key(&test.host_key)?;
        let device_key = match &test.file {
            Some(file) => Arc::new(key_file::read_key(
                &key_file::resolve_path(&file.path, home),
                file.file_passphrase.as_deref(),
            )?),
            None => {
                self.require_known_key(&test.key)?;
                self.machine_key(&test.key)?
            }
        };
        let connection = self
            .refusals
            .open(&test.host, test.port, &test.user, &host_key, device_key)
            .await?;
        let command = through_sh(&tmux::check_command(self.offered));
        let checked = match connection.exec(&command).await {
            Ok(output) => read_output(&connection, output),
            Err(err) => Err(err),
        };
        connection.close().await;
        match tmux::refusal(&checked?) {
            Err(err @ (CoreError::TmuxMissing | CoreError::EngineRequired)) => Err(err),
            _ => Ok(()),
        }
    }

    pub fn key_release(&self, name: &str) -> Result<(), CoreError> {
        self.forget_unused_key(name)
    }

    fn forget_unused_key(&self, name: &str) -> Result<(), CoreError> {
        if name.is_empty() || self.shelf.is_none() || !self.config.release_key(name)? {
            return Ok(());
        }
        self.shelf()?.delete(name)
    }

    pub fn key_status(&self) -> Result<KeyStatus, CoreError> {
        self.vault.status()
    }

    pub fn key_create(&self, passphrase: Option<&str>) -> Result<KeyStatus, CoreError> {
        self.vault.create(passphrase)
    }

    pub fn key_unlock(&self, passphrase: &str) -> Result<KeyStatus, CoreError> {
        self.vault.unlock(passphrase)
    }

    pub fn key_candidates(&self, home: &Path) -> Vec<KeyCandidate> {
        key_file::candidates(&home.join(".ssh"))
    }

    pub fn key_import(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
        passphrase: Option<&str>,
        replace: bool,
    ) -> Result<KeyStatus, CoreError> {
        let key = key_file::read_key(&key_file::resolve_path(path, home), file_passphrase)?;
        self.vault.import(key, passphrase, replace)
    }

    pub async fn reset_connections(&self) {
        let links: Vec<MachineLink> = self
            .connections
            .lock()
            .await
            .drain()
            .map(|(_, link)| link)
            .collect();
        tokio::spawn(async move {
            for link in links {
                let previous = link.lock().await.connection.take();
                if let Some(connection) = previous {
                    connection.close().await;
                }
            }
        });
    }

    pub fn settings(&self) -> Result<Settings, CoreError> {
        self.config.settings()
    }

    pub fn machines_list(&self) -> Result<Vec<Machine>, CoreError> {
        self.config.list()
    }

    pub async fn machine_probe(&self, host: &str, port: u16) -> Result<Probe, CoreError> {
        validate_host(host)?;
        validate_port(port)?;
        probe_host_key(host, port).await
    }

    pub fn machine_add(&self, new: NewMachine) -> Result<Machine, CoreError> {
        let label = valid_label(&new.label)?;
        validate_host(&new.host)?;
        validate_user(&new.user)?;
        validate_port(new.port)?;
        self.require_known_key(&new.key)?;
        let host_key = HostKeyInfo::from_public_key(&parse_host_key(&new.host_key)?)?;
        let machine = Machine {
            id: new_machine_id(),
            label,
            host: new.host,
            port: new.port,
            user: new.user,
            host_key: host_key.public_key,
            host_key_fingerprint: host_key.fingerprint,
            key: new.key,
        };
        self.config.add(machine.clone())?;
        Ok(machine)
    }

    pub fn machine_rename(&self, id: &str, label: &str) -> Result<Machine, CoreError> {
        self.config.rename_machine(id, &valid_label(label)?)
    }

    pub fn machines_order(&self, ids: &[String]) -> Result<Vec<Machine>, CoreError> {
        self.config.order_machines(ids)
    }

    pub async fn machine_remove(&self, id: &str) -> Result<(), CoreError> {
        let key = self.config.get(id)?.key;
        self.config.remove(id)?;
        self.drop_connection(id).await;
        self.connections.lock().await.remove(id);
        self.forget_unused_key(&key)?;
        Ok(())
    }

    pub async fn machine_trust_host_key(
        &self,
        id: &str,
        host_key: &str,
    ) -> Result<Machine, CoreError> {
        let info = HostKeyInfo::from_public_key(&parse_host_key(host_key)?)?;
        let machine = self.config.replace_host_key(id, &info.public_key)?;
        self.drop_connection(id).await;
        Ok(machine)
    }

    async fn link(&self, id: &str) -> MachineLink {
        self.connections
            .lock()
            .await
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    async fn drop_connection(&self, id: &str) {
        let link = self.link(id).await;
        let previous = std::mem::take(&mut *link.lock().await);
        if let Some(connection) = previous.connection {
            connection.close().await;
        }
    }

    async fn connection(&self, machine_id: &str) -> Result<Arc<Connection>, CoreError> {
        let link = self.link(machine_id).await;
        let mut current = link.lock().await;
        if let Some(existing) = current.connection.as_ref() {
            if !existing.is_closed() {
                return Ok(existing.clone());
            }
        }
        if current.refused {
            return Err(CoreError::AuthFailed);
        }
        let machine = self.config.get(machine_id)?;
        if machine.host_key.is_empty() {
            return Err(CoreError::HostKeyUnknown);
        }
        let device_key = self.machine_key(&machine.key)?;
        let host_key = parse_host_key(&machine.host_key)?;
        let opened = self
            .refusals
            .open(
                &machine.host,
                machine.port,
                &machine.user,
                &host_key,
                device_key,
            )
            .await;
        let connection = match opened {
            Ok(connection) => Arc::new(connection),
            Err(err) => {
                current.refused = matches!(err, CoreError::AuthFailed);
                return Err(err);
            }
        };
        current.connection = Some(connection.clone());
        Ok(connection)
    }

    async fn run(&self, machine_id: &str, script: &str) -> Result<String, CoreError> {
        let command = through_sh(script);
        let command = command.as_str();
        let mut connection = self.connection(machine_id).await?;
        let output = match connection.exec(command).await {
            Ok(output) => output,
            Err(CoreError::Ssh(_)) => {
                self.drop_connection(machine_id).await;
                connection = self.connection(machine_id).await?;
                connection.exec(command).await?
            }
            Err(err) => return Err(err),
        };
        read_output(&connection, output)
    }

    pub async fn image_upload(&self, machine_id: &str, data: Vec<u8>) -> Result<String, CoreError> {
        let file_name = images::file_name(&data)?;
        let command = through_sh(&images::upload_command(&file_name));
        let connection = self.connection(machine_id).await?;
        let output = connection.upload(&command, data).await?;
        match output.status {
            Some(0) => images::uploaded_path(&output.stdout, &file_name),
            _ => Err(CoreError::RemoteCommand(output.stderr.trim().to_string())),
        }
    }

    pub async fn engine_install(&self, machine_id: &str) -> Result<(), CoreError> {
        let engine = bundled_engine()?;
        self.engine_install_from(machine_id, &engine).await
    }

    pub async fn engine_install_from(
        &self,
        machine_id: &str,
        engine: &BundledEngine,
    ) -> Result<(), CoreError> {
        let install = engine_cli::install_command(engine.sha256)?;
        let survey = self.run(machine_id, &engine_cli::survey_command()).await?;
        let command = match engine_cli::read_survey(&survey, engine.system, engine.version)? {
            Survey::Installed => return Ok(()),
            Survey::Absent => install,
            Survey::Replaceable(installed) => {
                engine_cli::replace_command(engine.sha256, installed, engine.version)?
            }
        };
        let connection = self.connection(machine_id).await?;
        let output = connection
            .upload(&through_sh(&command), engine.binary.to_vec())
            .await?;
        engine_cli::read_install(&output)
    }

    pub async fn sessions_list(&self, machine_id: &str) -> Result<Listing, CoreError> {
        let command = tmux::list_command(self.offered);
        let output = self.run(machine_id, &command).await?;
        tmux::parse_list(&output)
    }

    pub async fn session_rename(
        &self,
        machine_id: &str,
        session: &str,
        name: &str,
    ) -> Result<(), CoreError> {
        validate_session_name(name)?;
        if session == name {
            return Ok(());
        }
        if automatic_number(name).is_some() {
            return Err(CoreError::InvalidName(name.to_string()));
        }
        let sessions = whole(self.sessions_list(machine_id).await?)?;
        if sessions.iter().any(|known| known.name == name) {
            return Err(CoreError::SessionExists);
        }
        let Some(current) = sessions.iter().find(|known| known.name == session) else {
            return Err(CoreError::InvalidInput("session".to_string()));
        };
        let command = tmux::rename_command(name, &current.tabs)?;
        let output = self.run(machine_id, &command).await?;
        if output
            .lines()
            .any(|line| line.trim() == tmux::NAME_TAKEN_MARKER)
        {
            return Err(CoreError::SessionExists);
        }
        tmux::refusal(&output)
    }

    pub async fn sessions_order(
        &self,
        machine_id: &str,
        names: &[String],
    ) -> Result<(), CoreError> {
        let mut sessions = whole(self.sessions_list(machine_id).await?)?;
        if sessions.is_empty() {
            return Ok(());
        }
        sessions.sort_by_key(|session| {
            names
                .iter()
                .position(|name| *name == session.name)
                .unwrap_or(names.len())
        });
        let command = tmux::order_command(&sessions)?;
        tmux::refusal(&self.run(machine_id, &command).await?)
    }

    pub async fn session_create(
        &self,
        machine_id: &str,
        cols: u32,
        rows: u32,
    ) -> Result<Session, CoreError> {
        let existing = self.sessions_for_a_new_tab(machine_id).await?;
        let name = tmux::next_automatic_name(&existing);
        let tab_name = tmux_name(&name, TabKind::Bash, 1)?;
        let tab = self
            .start_tab(machine_id, tab_name, None, None, cols, rows)
            .await?;
        Ok(Session {
            label: name.clone(),
            name,
            order: None,
            tabs: vec![tab],
        })
    }

    pub async fn tab_create(
        &self,
        machine_id: &str,
        session: &str,
        kind: TabKind,
        from_tab: Option<&str>,
        cols: u32,
        rows: u32,
    ) -> Result<Tab, CoreError> {
        validate_session_name(session)?;
        let existing = self.sessions_for_a_new_tab(machine_id).await?;
        let current = existing.iter().find(|s| s.name == session);
        let directory = current
            .and_then(|s| {
                s.tabs
                    .iter()
                    .find(|tab| Some(tab.tmux_name.as_str()) == from_tab)
                    .or_else(|| s.tabs.first())
            })
            .map(|tab| tab.directory.clone());
        let index = tmux::next_index(&existing, session);
        let name = tmux_name(session, kind, index)?;
        let order = current.and_then(|s| s.order);
        self.start_tab(machine_id, name, directory.as_deref(), order, cols, rows)
            .await
    }

    async fn sessions_for_a_new_tab(&self, machine_id: &str) -> Result<Vec<Session>, CoreError> {
        let listing = self.sessions_list(machine_id).await?;
        match listing.engine {
            Some(refusal) => Err(refusal),
            None => Ok(listing.sessions),
        }
    }

    async fn start_tab(
        &self,
        machine_id: &str,
        name: String,
        directory: Option<&str>,
        order: Option<u32>,
        cols: u32,
        rows: u32,
    ) -> Result<Tab, CoreError> {
        let created = validate_tmux_name(&name)?;
        let command = tmux::create_command(&name, directory, order, cols, rows, self.offered)?;
        let output = self.run(machine_id, &command).await?;
        tmux::refusal(&output)?;
        if output
            .lines()
            .any(|line| line.trim() == tmux::NO_DIRECTORY_MARKER)
        {
            return Err(CoreError::DirectoryMissing(
                directory.unwrap_or_default().to_string(),
            ));
        }
        Ok(Tab {
            tmux_name: name,
            kind: created.kind,
            index: created.index,
            attached: false,
            idle_seconds: 0,
            title: String::new(),
            directory: directory.unwrap_or_default().to_string(),
            engine: !tmux::started_in_tmux(&output),
            state: None,
        })
    }

    pub async fn tab_rename(
        &self,
        machine_id: &str,
        tmux_name: &str,
        title: &str,
    ) -> Result<(), CoreError> {
        let command = tmux::title_command(tmux_name, title)?;
        tmux::refusal(&self.run(machine_id, &command).await?)
    }

    pub async fn tab_kill(&self, machine_id: &str, tmux_name: &str) -> Result<(), CoreError> {
        self.run(machine_id, &tmux::kill_command(tmux_name)?)
            .await?;
        Ok(())
    }

    pub async fn terminal_open(
        &self,
        machine_id: &str,
        tmux_name: &str,
        cols: u32,
        rows: u32,
        sink: TerminalSink,
    ) -> Result<u64, CoreError> {
        let history = self.config.settings()?.terminal.scrollback;
        let command = through_sh(&tmux::attach_command(tmux_name, history)?);
        let connection = self.connection(machine_id).await?;
        let (writer, mut reader) = match connection.open_terminal(&command, cols, rows).await {
            Ok(pair) => pair,
            Err(CoreError::Ssh(_)) => {
                self.drop_connection(machine_id).await;
                self.connection(machine_id)
                    .await?
                    .open_terminal(&command, cols, rows)
                    .await?
            }
            Err(err) => return Err(err),
        };
        let id = self.next_terminal.fetch_add(1, Ordering::Relaxed);
        let open = Arc::new(OpenTerminal {
            writer,
            closing: Notify::new(),
        });
        self.terminals.lock().await.insert(id, open.clone());
        let terminals = self.terminals.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = open.closing.notified() => break,
                    output = next_output(&mut reader) => match output {
                        TerminalOutput::Data(data) => sink(id, TerminalEvent::Data(data)),
                        TerminalOutput::Closed => break,
                    },
                }
            }
            terminals.lock().await.remove(&id);
            sink(id, TerminalEvent::Exit);
        });
        Ok(id)
    }

    async fn terminal(&self, id: u64) -> Result<Arc<OpenTerminal>, CoreError> {
        self.terminals
            .lock()
            .await
            .get(&id)
            .cloned()
            .ok_or(CoreError::TerminalNotFound)
    }

    pub async fn terminal_write(&self, id: u64, data: Vec<u8>) -> Result<(), CoreError> {
        self.terminal(id).await?.writer.write(data).await
    }

    pub async fn terminal_resize(&self, id: u64, cols: u32, rows: u32) -> Result<(), CoreError> {
        self.terminal(id).await?.writer.resize(cols, rows).await
    }

    pub async fn terminal_close(&self, id: u64) -> Result<(), CoreError> {
        close_entry(&self.terminals, id, |open| async move {
            open.writer.close().await;
            open.closing.notify_one();
        })
        .await;
        Ok(())
    }
}

async fn close_entry<T, Closing: Future<Output = ()>>(
    entries: &Mutex<HashMap<u64, Arc<T>>>,
    id: u64,
    close: impl FnOnce(Arc<T>) -> Closing,
) {
    let removed = entries.lock().await.remove(&id);
    if let Some(entry) = removed {
        close(entry).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::SelectedStore;
    use std::time::{Duration, Instant};
    use tokio::net::TcpListener;

    async fn silent_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        port
    }

    async fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_machine_that_does_not_answer_does_not_block_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let drover = Arc::new(Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        ));
        let any_key = drover
            .key_create(Some("a long passphrase"))
            .unwrap()
            .public_key
            .unwrap();
        let mut ids = Vec::new();
        for (label, port) in [
            ("silent", silent_port().await),
            ("closed", closed_port().await),
        ] {
            let machine = drover
                .machine_add(NewMachine {
                    label: label.to_string(),
                    host: "127.0.0.1".to_string(),
                    port,
                    user: "dev".to_string(),
                    host_key: any_key.clone(),
                    key: String::new(),
                })
                .unwrap();
            ids.push(machine.id);
        }

        let waiting = {
            let drover = drover.clone();
            let silent = ids[0].clone();
            tokio::spawn(async move { drover.sessions_list(&silent).await })
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!waiting.is_finished());

        let started = Instant::now();
        let answer = drover.sessions_list(&ids[1]).await;
        assert!(matches!(answer, Err(CoreError::Unreachable(_))));
        assert!(started.elapsed() < Duration::from_secs(3));
        waiting.abort();
    }

    #[tokio::test]
    async fn a_terminal_that_is_slow_to_close_does_not_hold_the_others() {
        let entries = Arc::new(Mutex::new(HashMap::from([
            (1, Arc::new("stuck")),
            (2, Arc::new("live")),
        ])));
        let closing = {
            let entries = entries.clone();
            tokio::spawn(async move {
                close_entry(&entries, 1, |_| std::future::pending::<()>()).await;
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let others = tokio::time::timeout(Duration::from_secs(1), entries.lock()).await;
        let Ok(others) = others else {
            panic!("the terminals stayed locked while one was closing");
        };
        assert_eq!(others.keys().copied().collect::<Vec<u64>>(), [2]);
        closing.abort();
    }

    #[derive(Default, Clone)]
    struct MemoryShelf(Arc<std::sync::Mutex<HashMap<String, Vec<u8>>>>);

    impl KeyShelf for MemoryShelf {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            Ok(self.0.lock().unwrap().get(name).cloned().map(Into::into))
        }
        fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
            self.0
                .lock()
                .unwrap()
                .insert(name.to_string(), secret.to_vec());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    fn change_of(machine: &Machine, change: impl FnOnce(&mut MachineChange)) -> MachineChange {
        let mut wanted = MachineChange {
            label: machine.label.clone(),
            host: machine.host.clone(),
            port: machine.port,
            user: machine.user.clone(),
            key: machine.key.clone(),
            host_key: None,
        };
        change(&mut wanted);
        wanted
    }

    fn plain_drover(dir: &Path) -> (Drover, String) {
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir, None))),
            ConfigStore::new(dir.join("config.json")),
        );
        let public_key = drover
            .key_create(Some("a long passphrase"))
            .unwrap()
            .public_key
            .unwrap();
        (drover, public_key)
    }

    fn machine_at(label: &str, port: u16, host_key: &str) -> NewMachine {
        NewMachine {
            label: label.to_string(),
            host: "127.0.0.1".to_string(),
            port,
            user: "dev".to_string(),
            host_key: host_key.to_string(),
            key: String::new(),
        }
    }

    async fn counted_port() -> (u16, Arc<AtomicU64>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicU64::new(0));
        let count = accepted.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                count.fetch_add(1, Ordering::SeqCst);
            }
        });
        (port, accepted)
    }

    #[tokio::test]
    async fn an_edit_keeps_the_machine_and_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let first = drover
            .machine_add(machine_at("first", 22, &host_key))
            .unwrap();
        let second = drover
            .machine_add(machine_at("second", 22, &host_key))
            .unwrap();

        let edited = drover
            .machine_update(
                &first.id,
                change_of(&first, |change| {
                    change.label = " renamed ".to_string();
                    change.user = "other".to_string();
                }),
            )
            .await
            .unwrap();
        assert_eq!(edited.id, first.id);
        assert_eq!(
            (edited.label.as_str(), edited.user.as_str()),
            ("renamed", "other")
        );
        assert_eq!(edited.host_key, first.host_key);
        let listed: Vec<String> = drover
            .machines_list()
            .unwrap()
            .into_iter()
            .map(|machine| machine.id)
            .collect();
        assert_eq!(listed, [first.id, second.id]);
    }

    #[tokio::test]
    async fn a_new_address_is_saved_only_with_its_host_key() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let machine = drover
            .machine_add(machine_at("dev", 22, &host_key))
            .unwrap();
        let written = std::fs::read(dir.path().join("config.json")).unwrap();

        for change in [
            change_of(&machine, |change| {
                change.host = "new.example.test".to_string()
            }),
            change_of(&machine, |change| change.port = 2222),
        ] {
            assert!(matches!(
                drover.machine_update(&machine.id, change).await,
                Err(CoreError::HostKeyUnknown)
            ));
        }
        assert!(matches!(
            drover
                .machine_update(
                    &machine.id,
                    change_of(&machine, |change| change.host_key = Some(host_key.clone()))
                )
                .await,
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            drover
                .machine_update(&machine.id, change_of(&machine, |change| change.port = 0))
                .await,
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            drover.machine_add(machine_at("zero", 0, &host_key)),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(
            std::fs::read(dir.path().join("config.json")).unwrap(),
            written
        );

        let moved = drover
            .machine_update(
                &machine.id,
                change_of(&machine, |change| {
                    change.port = 2222;
                    change.host_key = Some(host_key.clone());
                }),
            )
            .await
            .unwrap();
        assert_eq!(moved.port, 2222);
    }

    #[tokio::test]
    async fn a_refusal_and_then_three_of_them_keep_the_machine_from_being_contacted() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let (port, accepted) = counted_port().await;
        let machine = drover
            .machine_add(machine_at("refused", port, &host_key))
            .unwrap();

        drover.link(&machine.id).await.lock().await.refused = true;
        for _ in 0..5 {
            assert!(matches!(
                drover.sessions_list(&machine.id).await,
                Err(CoreError::AuthFailed)
            ));
        }
        assert!(matches!(
            drover
                .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, Arc::new(|_, _| {}))
                .await,
            Err(CoreError::AuthFailed)
        ));
        assert_eq!(accepted.load(Ordering::SeqCst), 0);

        drover.machine_reconnect(&machine.id).await.unwrap();
        assert!(drover.sessions_list(&machine.id).await.is_err());
        assert_eq!(accepted.load(Ordering::SeqCst), 1);

        for _ in 0..REFUSAL_LIMIT {
            drover
                .refusals
                .recent("127.0.0.1", port, |times| times.push(Instant::now()))
                .unwrap();
        }
        drover.machine_reconnect(&machine.id).await.unwrap();
        assert!(matches!(
            drover.sessions_list(&machine.id).await,
            Err(CoreError::AttemptsPaused)
        ));
        let test = MachineTest {
            host: "127.0.0.1".to_string(),
            port,
            user: "dev".to_string(),
            host_key,
            key: String::new(),
            file: None,
        };
        assert!(matches!(
            drover.machine_test(dir.path(), test).await,
            Err(CoreError::AttemptsPaused)
        ));
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_key_another_machine_uses_survives_an_edit() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = MemoryShelf::default();
        let (drover, host_key) = plain_drover(dir.path());
        let drover = drover.with_shelf(Box::new(shelf.clone()));
        let added = drover
            .key_add(dir.path(), &key_file_in(dir.path(), "id_work"), None)
            .unwrap();
        let mut new = machine_at("one", 22, &host_key);
        new.key.clone_from(&added.name);
        let one = drover.machine_add(new).unwrap();
        let mut new = machine_at("two", 22, &host_key);
        new.key.clone_from(&added.name);
        drover.machine_add(new).unwrap();

        drover
            .machine_update(&one.id, change_of(&one, |change| change.key.clear()))
            .await
            .unwrap();
        assert_eq!(drover.key_list().unwrap().len(), 1);
    }

    fn key_file_in(dir: &Path, name: &str) -> String {
        let key = PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
        let path = dir.join(name);
        let pem = key
            .to_openssh(russh::keys::ssh_key::LineEnding::LF)
            .unwrap();
        std::fs::write(&path, &*pem).unwrap();
        path.display().to_string()
    }

    #[tokio::test]
    async fn a_machine_key_lives_as_long_as_a_machine_uses_it() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = MemoryShelf::default();
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        )
        .with_shelf(Box::new(shelf.clone()));
        let file = key_file_in(dir.path(), "id_work");
        let added = drover.key_add(dir.path(), &file, None).unwrap();
        assert_eq!(added.name, "id_work");
        assert_eq!(
            drover.key_add(dir.path(), &file, None).unwrap().name,
            "id_work"
        );
        assert_eq!(drover.key_list().unwrap().len(), 1);

        let machine = |key: &str| NewMachine {
            label: "Dev".to_string(),
            host: "dev.example.test".to_string(),
            port: 22,
            user: "dev".to_string(),
            host_key: added.public_key.clone(),
            key: key.to_string(),
        };
        assert!(matches!(
            drover.machine_add(machine("absent")),
            Err(CoreError::KeyUnknown)
        ));
        let first = drover.machine_add(machine("id_work")).unwrap();
        let second = drover.machine_add(machine("id_work")).unwrap();
        drover.machine_remove(&first.id).await.unwrap();
        assert_eq!(drover.key_list().unwrap().len(), 1);
        drover
            .machine_update(&second.id, change_of(&second, |change| change.key.clear()))
            .await
            .unwrap();
        assert!(drover.key_list().unwrap().is_empty());
        assert!(shelf.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_shelved_key_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = MemoryShelf::default();
        let config = dir.path().join("config.json");
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(config.clone()),
        )
        .with_shelf(Box::new(shelf.clone()));
        std::fs::create_dir(dir.path().join("other")).unwrap();
        let first = key_file_in(dir.path(), "id_work");
        let second = key_file_in(&dir.path().join("other"), "id_work");

        let preview = drover.key_preview(dir.path(), &first, None).unwrap();
        assert!(preview.name.is_empty() && shelf.0.lock().unwrap().is_empty());
        let added = drover.key_add(dir.path(), &first, None).unwrap();
        assert_eq!(preview.public_key, added.public_key);
        let kept = shelf.0.lock().unwrap().get("id_work").cloned();

        std::fs::write(&config, "{}").unwrap();
        let other = drover.key_add(dir.path(), &second, None).unwrap();
        assert_eq!(other.name, "id_work-2");
        assert_eq!(shelf.0.lock().unwrap().get("id_work").cloned(), kept);
        assert_eq!(
            drover.key_add(dir.path(), &first, None).unwrap().name,
            "id_work"
        );

        shelf.save("id_work", b"not a key").unwrap();
        assert_eq!(drover.key_list().unwrap().len(), 2);
        drover.key_release("id_work").unwrap();
        assert_eq!(drover.key_list().unwrap().len(), 1);
    }
}
