use crate::ask::{self, Reply};
use crate::config::ConfigStore;
use crate::engine_bundle::{
    bundled_engine, bundled_engine_for, bundled_system, bundled_systems, BundledEngine,
};
use crate::engine_cli::{self, Survey, Version};
use crate::error::CoreError;
use crate::hooks::{self, HookChange, Hooks};
use crate::images;
use crate::key_file::{self, KeyCandidate, KeyPick, PickedKey};
use crate::keys::{
    decode_stored, encode_unprotected, install_command, DeviceKeyVault, KeyState, KeyStatus,
};
use crate::local::{LocalEngine, LocalTerminal};
use crate::machines::{
    new_machine_id, validate_host, validate_port, validate_user, Machine, MachineChange,
    MachineTest, NewMachine, SignInMethod, LABEL_MAX,
};
use crate::names::{
    automatic_number, session_name_for, through_sh, tmux_name, validate_session_name,
    validate_tmux_name, TabKind,
};
use crate::passwords::{Destination, Password, PasswordBook};
use crate::reply::{self, ReplyAction};
use crate::settings::{Language, Settings};
use crate::shared::{Due, Held as HeldNames, Reached, SharedStore, Sharing};
use crate::shelf::{key_name, KeyShelf};
use crate::ssh::{
    parse_host_key, probe_host_key, Connection, Credential, ExecOutput, Held, HostKeyInfo, Probe,
    TerminalOutput, TerminalReader, TerminalWriter,
};
use crate::theme::{Appearance, CustomTheme, ThemeName};
use crate::tmux::{self, Listing, Session, Tab};
use crate::watch::Watch;
use crate::windows_cli::{self, Remote, Shell};
use russh::keys::{PrivateKey, PublicKey};
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, MutexGuard, Notify};

const NO_FLOOR: Version = (0, 0, 0);
const LOCAL_PATIENCE: Duration = Duration::from_secs(20);
const INSTALL_PATIENCE: Duration = Duration::from_secs(90);
const UNANSWERED_PASSWORDS: u8 = 2;
const PASSWORD_EXPIRED: &str = "Password change required but no TTY available";

pub enum TerminalEvent {
    Data(Vec<u8>),
    Exit { lost: bool },
}

pub type TerminalSink = Arc<dyn Fn(u64, TerminalEvent) + Send + Sync>;

type MachineLink = Arc<Mutex<LinkState>>;

#[derive(Debug, Clone, Copy)]
enum Stop {
    KeyRefused,
    PasswordRefused,
    PasswordUnavailable,
    PasswordSecondStep,
    PasswordExpired,
    Unanswered,
}

impl Stop {
    fn after(err: &CoreError) -> Option<Self> {
        match err {
            CoreError::AuthFailed => Some(Stop::KeyRefused),
            CoreError::PasswordRefused => Some(Stop::PasswordRefused),
            CoreError::PasswordUnavailable => Some(Stop::PasswordUnavailable),
            CoreError::PasswordSecondStep => Some(Stop::PasswordSecondStep),
            CoreError::PasswordExpired => Some(Stop::PasswordExpired),
            _ => None,
        }
    }

    fn error(self) -> CoreError {
        match self {
            Stop::KeyRefused => CoreError::AuthFailed,
            Stop::PasswordRefused => CoreError::PasswordRefused,
            Stop::PasswordUnavailable => CoreError::PasswordUnavailable,
            Stop::PasswordSecondStep => CoreError::PasswordSecondStep,
            Stop::PasswordExpired => CoreError::PasswordExpired,
            Stop::Unanswered => CoreError::Unreachable(
                "the machine did not answer after the password was sent".to_string(),
            ),
        }
    }
}

#[derive(Default)]
struct LinkState {
    connection: Option<Arc<Connection>>,
    stopped: Option<Stop>,
    unanswered: u8,
    remote: Option<Remote>,
    local: Option<bool>,
}

impl LinkState {
    fn try_again(&mut self) {
        self.stopped = None;
        self.unanswered = 0;
    }
}

enum TerminalLink {
    Remote(TerminalWriter),
    Framed(TerminalWriter),
    Local(LocalTerminal),
}

struct OpenTerminal {
    link: TerminalLink,
    closing: Notify,
}

impl OpenTerminal {
    async fn write(&self, data: Vec<u8>) -> Result<(), CoreError> {
        match &self.link {
            TerminalLink::Remote(writer) => writer.write(data).await,
            TerminalLink::Framed(writer) => writer.write(ask::input_frames(&data)).await,
            TerminalLink::Local(terminal) => terminal.write(&data),
        }
    }

    async fn resize(&self, cols: u32, rows: u32) -> Result<(), CoreError> {
        match &self.link {
            TerminalLink::Remote(writer) => writer.resize(cols, rows).await,
            TerminalLink::Framed(writer) => writer.write(ask::resize_frame(cols, rows)).await,
            TerminalLink::Local(terminal) => terminal.resize(cols, rows),
        }
    }

    async fn close(&self) {
        match &self.link {
            TerminalLink::Remote(writer) | TerminalLink::Framed(writer) => writer.close().await,
            TerminalLink::Local(terminal) => terminal.close(),
        }
        self.closing.notify_one();
    }
}

#[derive(Clone)]
enum Asker {
    Local(Arc<LocalEngine>),
    Windows(Arc<Connection>, Shell),
}

enum Way {
    Sh,
    Asked(Asker),
}

enum Keeper {
    Here(Arc<LocalEngine>),
    Shell,
    Engine(Asker),
}

enum Keeping {
    By(Keeper),
    Never,
    NotNow,
}

#[derive(Clone, Copy, PartialEq)]
enum Effect {
    Reads,
    Changes,
}

async fn executed(
    connection: &Connection,
    command: &str,
    effect: Effect,
) -> Result<ExecOutput, CoreError> {
    match effect {
        Effect::Reads => connection.exec(command).await,
        Effect::Changes => connection.change(command).await,
    }
}

fn may_run_again(connection: &Connection, effect: Effect) -> bool {
    let broken = connection.is_closed() || !connection.has_terminals();
    broken && !(effect == Effect::Changes && connection.was_given_up())
}

async fn locally<T: Send + 'static>(
    engine: &Arc<LocalEngine>,
    patience: Duration,
    job: impl FnOnce(&LocalEngine) -> Result<T, CoreError> + Send + 'static,
) -> Result<T, CoreError> {
    let worker = engine.clone();
    let working = tokio::task::spawn_blocking(move || job(&worker));
    match tokio::time::timeout(patience, working).await {
        Ok(done) => done.map_err(|err| CoreError::Io(err.to_string()))?,
        Err(_) => {
            engine.stop();
            Err(CoreError::EngineUnreachable)
        }
    }
}

impl Asker {
    fn hold(&self) -> Option<Held<'_>> {
        match self {
            Asker::Windows(connection, _) => Some(connection.hold()),
            Asker::Local(_) => None,
        }
    }

    async fn ask(&self, requests: Vec<String>) -> Result<Vec<Reply>, CoreError> {
        match self {
            Asker::Local(engine) => {
                locally(engine, LOCAL_PATIENCE, move |engine| engine.ask(&requests)).await
            }
            Asker::Windows(connection, shell) => {
                let asked = requests.len();
                let command = windows_cli::ask_command(*shell);
                let output = connection
                    .exec_with_input(&command, requests.concat().into_bytes())
                    .await?;
                let replies = ask::replies(&output.stdout);
                match replies.len() {
                    0 => Err(CoreError::EngineRequired),
                    answered if answered == asked => Ok(replies),
                    _ => Err(CoreError::EngineUnreachable),
                }
            }
        }
    }

    async fn ask_for(
        &self,
        effect: Effect,
        requests: Vec<String>,
    ) -> Result<Vec<Reply>, CoreError> {
        match self {
            Asker::Local(engine) if effect == Effect::Changes => {
                locally(engine, LOCAL_PATIENCE, move |engine| {
                    engine.ask_once(&requests)
                })
                .await
            }
            _ => self.ask(requests).await,
        }
    }

    async fn one(&self, request: String) -> Result<Reply, CoreError> {
        let mut replies = self.ask(vec![request]).await?;
        replies.pop().ok_or(CoreError::EngineUnreachable)
    }

    async fn done(&self, request: String) -> Result<(), CoreError> {
        ask::accepted(self.one(request).await?).map(drop)
    }

    fn system(&self) -> &'static str {
        match self {
            Asker::Local(engine) => engine.system(),
            Asker::Windows(..) => windows_cli::SYSTEM,
        }
    }

    fn needed(&self) -> Version {
        match self {
            Asker::Local(engine) => engine.needed(),
            Asker::Windows(..) => windows_cli::NEEDED,
        }
    }

    fn judged(
        &self,
        found: Option<&str>,
        offered: &str,
        floor: Version,
    ) -> Result<Survey, CoreError> {
        engine_cli::judge_needing(found, offered, self.needed().max(floor))
    }

    fn floor_at_a_click(&self, floor: Version) -> Version {
        match self {
            Asker::Local(_) => floor,
            Asker::Windows(..) => floor.max(windows_cli::SHARING),
        }
    }

    fn listed(&self, version: Reply, rows: Reply) -> Result<Listing, CoreError> {
        let lacks_names =
            matches!(self, Asker::Windows(..)) && ask::older_than(&version, windows_cli::SHARING);
        let mut listing = ask::listing(version, rows, self.needed())?;
        listing.lacks_names = lacks_names;
        Ok(listing)
    }

    async fn without_engine(&self, state: CoreError) -> Listing {
        let mut listing = Listing::needing(state);
        if let Asker::Local(engine) = self {
            let asked = locally(engine, LOCAL_PATIENCE, |engine| Ok(engine.needs_update()));
            listing.outdated = asked.await.unwrap_or(false);
        }
        listing
    }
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

async fn ask_to_order(asker: &Asker, writes: Vec<(u32, Vec<&str>)>) -> Result<(), CoreError> {
    let requests = writes
        .into_iter()
        .map(|(position, names)| ask::order(position, &names))
        .collect::<Result<Vec<_>, _>>()?;
    let _held = asker.hold();
    let replies = asker.ask(requests).await?;
    replies
        .into_iter()
        .try_for_each(|reply| ask::accepted(reply).map(drop))
}

fn says_the_password_expired(output: &ExecOutput) -> bool {
    output.status != Some(0) && output.stderr.contains(PASSWORD_EXPIRED)
}

fn is_the_saved_machine(machine: &Machine, test: &MachineTest, host_key: &PublicKey) -> bool {
    machine.sign_in == SignInMethod::Password
        && machine.host == test.host
        && machine.port == test.port
        && machine.user == test.user
        && parse_host_key(&machine.host_key)
            .is_ok_and(|saved| saved.key_data() == host_key.key_data())
}

async fn release(mut state: MutexGuard<'_, LinkState>) {
    let outdated = std::mem::take(&mut *state).connection;
    drop(state);
    if let Some(connection) = outdated {
        connection.close().await;
    }
}

fn read_output(connection: &Connection, output: ExecOutput) -> Result<String, CoreError> {
    if connection.signed_in_with_password() && says_the_password_expired(&output) {
        return Err(CoreError::PasswordExpired);
    }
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
    passwords: PasswordBook,
    picked: std::sync::Mutex<Option<PickedKey>>,
    config: ConfigStore,
    connections: Mutex<HashMap<String, MachineLink>>,
    terminals: Arc<Mutex<HashMap<u64, Arc<OpenTerminal>>>>,
    next_terminal: AtomicU64,
    watches: std::sync::Mutex<HashMap<String, Watch>>,
    offered: Option<&'static str>,
    local: Option<Arc<LocalEngine>>,
    carried: Vec<&'static str>,
    shared: SharedStore,
    publishing: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

async fn copied_to_windows(
    connection: &Connection,
    script: impl Fn(windows_cli::Copy) -> Result<String, CoreError>,
    binary: &[u8],
) -> Result<ExecOutput, CoreError> {
    let through_scp = windows_cli::Copy::Scp;
    let command = windows_cli::encoded(&script(through_scp)?)?;
    let answered = connection
        .upload(&command, through_scp.sent(binary))
        .await?;
    let answered = windows_cli::without_scp_answers(answered);
    if !windows_cli::lacks_scp(&answered) {
        return Ok(answered);
    }
    let by_lines = windows_cli::Copy::Lines;
    let command = windows_cli::encoded(&script(by_lines)?)?;
    connection.upload(&command, by_lines.sent(binary)).await
}

impl Drover {
    pub fn new(vault: DeviceKeyVault, config: ConfigStore) -> Self {
        let shared = SharedStore::at(config.sibling("shared.json"));
        Self {
            shared,
            publishing: Mutex::new(HashMap::new()),
            vault,
            shelf: None,
            passwords: PasswordBook::default(),
            picked: std::sync::Mutex::new(None),
            config,
            connections: Mutex::new(HashMap::new()),
            terminals: Arc::new(Mutex::new(HashMap::new())),
            next_terminal: AtomicU64::new(1),
            watches: std::sync::Mutex::new(HashMap::new()),
            offered: bundled_system(),
            local: None,
            carried: bundled_systems(),
        }
    }

    pub fn on_this_computer(self, home: &Path, local_data: &Path) -> Self {
        match LocalEngine::of_this_computer(home, local_data) {
            Some(engine) if self.carried.contains(&engine.system()) => {
                self.with_local_engine(engine)
            }
            _ => self,
        }
    }

    pub fn with_local_engine(mut self, engine: LocalEngine) -> Self {
        self.carried.push(engine.system());
        self.local = Some(Arc::new(engine));
        self
    }

    pub fn carrying_engine_for(mut self, system: &'static str) -> Self {
        self.carried.push(system);
        self
    }

    fn local_machine(&self) -> Result<Option<Machine>, CoreError> {
        Ok(self
            .config
            .list()?
            .into_iter()
            .find(|machine| machine.local))
    }

    pub fn local_available(&self) -> Result<bool, CoreError> {
        Ok(self.local.is_some() && self.local_machine()?.is_none())
    }

    pub fn machine_add_local(&self, label: &str) -> Result<Machine, CoreError> {
        let label = valid_label(label)?;
        if self.local.is_none() {
            return Err(CoreError::EngineUnsupported);
        }
        if self.local_machine()?.is_some() {
            return Err(CoreError::InvalidInput("local".to_string()));
        }
        let machine = Machine::on_this_computer(label);
        self.config.add(machine.clone())?;
        Ok(machine)
    }

    pub fn offering_engine_for(mut self, system: Option<&'static str>) -> Self {
        self.offered = system;
        self
    }

    pub fn with_shelf(mut self, shelf: Box<dyn KeyShelf>) -> Self {
        self.shelf = Some(shelf);
        self
    }

    pub fn with_password_shelf(mut self, shelf: Box<dyn KeyShelf>) -> Self {
        self.passwords = PasswordBook::on(shelf);
        self
    }

    fn keeps_passwords(&self) -> bool {
        self.passwords.shelf().is_some_and(|shelf| {
            shelf
                .takes_secrets()
                .unwrap_or_else(|| self.vault.protects_at_rest())
        })
    }

    fn password_of(&self, machine: &Machine) -> Result<Password, CoreError> {
        let refused = self.config.password_refused(&machine.id)?;
        let destination = Destination::of(machine);
        self.passwords
            .load(&machine.id, &destination, refused, || {
                self.keeps_passwords()
            })?
            .ok_or(CoreError::PasswordNeeded)
    }

    fn keep_password(&self, machine: &Machine, password: Password) -> Result<(), CoreError> {
        let destination = Destination::of(machine);
        let stores = self.keeps_passwords();
        if self
            .passwords
            .keep(&machine.id, destination, password, stores)?
        {
            self.config.set_password_refused(&machine.id, false)?;
        }
        Ok(())
    }

    fn bind_to_first_host_key(
        &self,
        unverified: &Machine,
        trusted: &HostKeyInfo,
    ) -> Result<(), CoreError> {
        let destination = Destination::of(unverified);
        let Some(password) = self.passwords.typed(&unverified.id, &destination)? else {
            if !self.forget_password(&unverified.id)? {
                self.config.set_password_refused(&unverified.id, true)?;
            }
            return Ok(());
        };
        let verified = Machine {
            host_key: trusted.public_key.clone(),
            host_key_fingerprint: trusted.fingerprint.clone(),
            ..unverified.clone()
        };
        self.keep_password(&verified, password)
    }

    fn drop_refused_password(&self, machine_id: &str) -> Result<(), CoreError> {
        let marked = self.config.set_password_refused(machine_id, true);
        self.forget_password(machine_id).map(drop).and(marked)
    }

    fn forget_password(&self, machine_id: &str) -> Result<bool, CoreError> {
        self.passwords.forget(machine_id, || self.keeps_passwords())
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
            let secret = match self.shelf()?.load(&name) {
                Err(CoreError::KeyLocked) => {
                    keys.push(StoredKey::unreadable(name));
                    continue;
                }
                Ok(None) => continue,
                Ok(Some(secret)) => secret,
                Err(err) => return Err(err),
            };
            keys.push(match decode_stored(&secret) {
                Ok(key) => StoredKey::new(name, &key)?,
                Err(_) => StoredKey::unreadable(name),
            });
        }
        Ok(keys)
    }

    fn picked(&self) -> Result<std::sync::MutexGuard<'_, Option<PickedKey>>, CoreError> {
        self.picked
            .lock()
            .map_err(|_| CoreError::KeyStore("the picked key is unavailable".to_string()))
    }

    pub fn key_pick(&self, bytes: crate::keys::Secret, hint: &str) -> Result<KeyPick, CoreError> {
        let mut picked = self.picked()?;
        *picked = None;
        let key = PickedKey::new(bytes, hint)?;
        let described = key.describe();
        *picked = Some(key);
        Ok(described)
    }

    pub fn key_pick_drop(&self) -> Result<(), CoreError> {
        *self.picked()? = None;
        Ok(())
    }

    fn key_from(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
    ) -> Result<(PrivateKey, String), CoreError> {
        if let Some(picked) = self
            .picked()?
            .as_ref()
            .filter(|picked| picked.is_named_by(path))
        {
            return Ok((picked.read(file_passphrase)?, picked.name().to_string()));
        }
        let path = key_file::resolve_path(path, home);
        let key = key_file::read_key(&path, file_passphrase)?;
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok((key, file_name.into_owned()))
    }

    fn forget_picked(&self, path: &str) -> Result<(), CoreError> {
        let mut picked = self.picked()?;
        if picked.as_ref().is_some_and(|key| key.is_named_by(path)) {
            *picked = None;
        }
        Ok(())
    }

    pub fn key_preview(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
    ) -> Result<StoredKey, CoreError> {
        let (key, _) = self.key_from(home, path, file_passphrase)?;
        StoredKey::new(String::new(), &key)
    }

    pub fn key_add(
        &self,
        home: &Path,
        path: &str,
        file_passphrase: Option<&str>,
    ) -> Result<StoredKey, CoreError> {
        let (key, file_name) = self.key_from(home, path, file_passphrase)?;
        let known = self.key_list()?;
        if let Some(same) = known.iter().find(|stored| stored.holds(&key)) {
            self.forget_picked(path)?;
            return Ok(same.clone());
        }
        let (name, already_shelved) = self.free_key_name(&file_name, &key)?;
        if !already_shelved {
            self.shelve(&name, &key)?;
        }
        self.config.add_key(&name)?;
        self.forget_picked(path)?;
        StoredKey::new(name, &key)
    }

    fn shelve(&self, name: &str, key: &PrivateKey) -> Result<(), CoreError> {
        let saved = self.shelf()?.save(name, &encode_unprotected(key)?);
        let kept = saved.is_ok()
            && self
                .shelved_key(name)
                .ok()
                .flatten()
                .is_some_and(|shelved| {
                    shelved.public_key().key_data() == key.public_key().key_data()
                });
        if kept {
            return Ok(());
        }
        let removed = self.shelf()?.delete(name);
        saved?;
        removed?;
        Err(CoreError::KeyStore(
            "the key was not stored as written".to_string(),
        ))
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
        let previous = self.config.get(id)?;
        if previous.local {
            return Err(CoreError::InvalidInput("machine".to_string()));
        }
        let sign_in = change.sign_in.unwrap_or(previous.sign_in);
        change.sign_in = Some(sign_in);
        match sign_in {
            SignInMethod::Key => self.require_known_key(&change.key)?,
            SignInMethod::Password => change.key.clear(),
        }
        let moved = change.host != previous.host || change.port != previous.port;
        change.host_key = match (moved, change.host_key.as_deref()) {
            (true, Some(line)) => {
                Some(HostKeyInfo::from_public_key(&parse_host_key(line)?)?.public_key)
            }
            (true, None) => return Err(CoreError::HostKeyUnknown),
            (false, Some(line))
                if sign_in == SignInMethod::Password
                    && change.password.is_some()
                    && parse_host_key(line).is_ok_and(|given| {
                        parse_host_key(&previous.host_key)
                            .is_ok_and(|saved| saved.key_data() == given.key_data())
                    }) =>
            {
                None
            }
            (false, Some(_)) => return Err(CoreError::InvalidInput("hostKey".to_string())),
            (false, None) => None,
        };
        let typed = change
            .password
            .take()
            .filter(|_| sign_in == SignInMethod::Password);
        let retargeted = moved || change.user != previous.user;
        let lacks_the_password = sign_in == SignInMethod::Password && typed.is_none();
        if lacks_the_password && (previous.sign_in != SignInMethod::Password || retargeted) {
            return Err(CoreError::PasswordNeeded);
        }
        let retyped = typed.is_some();
        let erases = match sign_in {
            SignInMethod::Key => previous.sign_in == SignInMethod::Password,
            SignInMethod::Password => retargeted,
        };
        let link = self.link(id).await;
        let mut held = match retyped || erases {
            true => Some(link.lock().await),
            false => None,
        };
        if erases && self.forget_password(id)? && sign_in == SignInMethod::Key {
            self.config.set_password_refused(id, false)?;
        }
        let (kept_before, kept_after) = match retargeted {
            true => (None, typed),
            false => (typed, None),
        };
        if let Some(password) = kept_before {
            self.keep_password(&previous, password)?;
        }
        let machine = match self.config.update_machine(id, &change) {
            Ok(machine) => machine,
            Err(err) => {
                if retyped && !retargeted {
                    self.forget_password(id)?;
                }
                return Err(err);
            }
        };
        let kept = kept_after.map_or(Ok(()), |password| self.keep_password(&machine, password));
        let signs_in_otherwise =
            machine.key != previous.key || machine.sign_in != previous.sign_in || retyped;
        if retargeted || signs_in_otherwise {
            let state = match held.take() {
                Some(state) => state,
                None => link.lock().await,
            };
            release(state).await;
        }
        if moved || machine.user != previous.user {
            self.shared.forget(&self.config, id);
        }
        if machine.key != previous.key {
            self.forget_unused_key(&previous.key)?;
        }
        if machine.label != previous.label {
            self.shared.renamed(&self.config, id);
        }
        kept.map(|()| machine)
    }

    pub async fn machine_reconnect(&self, id: &str) -> Result<(), CoreError> {
        self.config.get(id)?;
        self.link(id).await.lock().await.try_again();
        Ok(())
    }

    pub async fn machine_check(&self, id: &str) -> Result<(), CoreError> {
        self.config.get(id)?;
        let held = self.link(id).await.lock().await.connection.clone();
        let Some(connection) = held else {
            return Ok(());
        };
        if !connection.answers_now().await {
            self.give_up(id, &connection).await;
        }
        Ok(())
    }

    async fn give_up(&self, id: &str, silent: &Arc<Connection>) {
        silent.give_up();
        self.drop_broken(id, silent).await;
    }

    pub async fn machine_test(&self, home: &Path, test: MachineTest) -> Result<(), CoreError> {
        validate_host(&test.host)?;
        validate_user(&test.user)?;
        validate_port(test.port)?;
        let host_key = parse_host_key(&test.host_key)?;
        if test.sign_in == SignInMethod::Password {
            return self.password_test(&test, &host_key).await;
        }
        let device_key = match &test.file {
            Some(file) => Arc::new(
                self.key_from(home, &file.path, file.file_passphrase.as_deref())?
                    .0,
            ),
            None => {
                self.require_known_key(&test.key)?;
                self.machine_key(&test.key)?
            }
        };
        let credential = Credential::Key(device_key);
        let connection =
            Connection::open(&test.host, test.port, &test.user, &host_key, credential).await?;
        self.checked(connection).await
    }

    async fn password_test(
        &self,
        test: &MachineTest,
        host_key: &PublicKey,
    ) -> Result<(), CoreError> {
        let Some(typed) = &test.password else {
            return self.stored_password_test(test, host_key).await;
        };
        let credential = Credential::Password {
            password: Arc::new(typed.clone()),
            sent: Arc::default(),
        };
        let connection =
            Connection::open(&test.host, test.port, &test.user, host_key, credential).await?;
        self.checked(connection).await
    }

    async fn stored_password_test(
        &self,
        test: &MachineTest,
        host_key: &PublicKey,
    ) -> Result<(), CoreError> {
        let id = test
            .machine_id
            .as_deref()
            .ok_or(CoreError::PasswordNeeded)?;
        let link = self.link(id).await;
        let mut current = link.lock().await;
        let saved = self.config.get(id)?;
        if !is_the_saved_machine(&saved, test, host_key) {
            return Err(CoreError::PasswordNeeded);
        }
        let sent = Arc::new(AtomicBool::new(false));
        let credential = Credential::Password {
            password: Arc::new(self.password_of(&saved)?),
            sent: sent.clone(),
        };
        let opened =
            Connection::open(&test.host, test.port, &test.user, host_key, credential).await;
        let connection = match opened {
            Ok(connection) => connection,
            Err(err) => {
                let password_sent = sent.load(Ordering::SeqCst);
                return Err(self.failed_sign_in(id, &mut current, err, password_sent));
            }
        };
        current.try_again();
        drop(current);
        self.checked(connection).await
    }

    fn failed_sign_in(
        &self,
        machine_id: &str,
        link: &mut LinkState,
        failed: CoreError,
        password_sent: bool,
    ) -> CoreError {
        link.stopped = Stop::after(&failed);
        match failed {
            CoreError::PasswordRefused => self
                .drop_refused_password(machine_id)
                .err()
                .unwrap_or(failed),
            CoreError::Unreachable(_) | CoreError::Timeout | CoreError::Ssh(_) if password_sent => {
                link.unanswered = link.unanswered.saturating_add(1);
                if link.unanswered >= UNANSWERED_PASSWORDS {
                    link.stopped = Some(Stop::Unanswered);
                }
                failed
            }
            _ => failed,
        }
    }

    async fn checked(&self, connection: Connection) -> Result<(), CoreError> {
        let connection = Arc::new(connection);
        let checked = self.check(&connection).await;
        connection.close().await;
        checked
    }

    async fn check(&self, connection: &Arc<Connection>) -> Result<(), CoreError> {
        if let Remote::Windows(shell) = self.remote_of(connection).await? {
            let asker = Asker::Windows(connection.clone(), shell);
            return asker.one(ask::version()).await.map(drop);
        }
        let command = through_sh(&tmux::check_command(self.offered));
        let output = connection.exec(&command).await?;
        match tmux::refusal(&read_output(connection, output)?) {
            Err(err @ (CoreError::TmuxMissing | CoreError::EngineRequired)) => Err(err),
            _ => Ok(()),
        }
    }

    fn carries(&self, system: &str) -> bool {
        self.carried.contains(&system)
    }

    async fn remote_of(&self, connection: &Connection) -> Result<Remote, CoreError> {
        if !connection.is_windows() || !self.carries(windows_cli::SYSTEM) {
            return Ok(Remote::Sh);
        }
        let output = connection.exec(&windows_cli::probe_command()).await?;
        Ok(windows_cli::read_probe(&output))
    }

    async fn is_local(&self, machine_id: &str) -> Result<bool, CoreError> {
        let link = self.link(machine_id).await;
        if let Some(known) = link.lock().await.local {
            return Ok(known);
        }
        let local = self.config.get(machine_id)?.local;
        link.lock().await.local = Some(local);
        Ok(local)
    }

    async fn way(&self, machine_id: &str) -> Result<Way, CoreError> {
        if self.is_local(machine_id).await? {
            let engine = self.local.clone().ok_or(CoreError::EngineUnsupported)?;
            return Ok(Way::Asked(Asker::Local(engine)));
        }
        let connection = self.connection(machine_id).await?;
        if !connection.is_windows() || !self.carries(windows_cli::SYSTEM) {
            return Ok(Way::Sh);
        }
        let link = self.link(machine_id).await;
        let known = link.lock().await.remote;
        let remote = match known {
            Some(remote) => remote,
            None => {
                let probed = self.remote_of(&connection).await?;
                link.lock().await.remote = Some(probed);
                probed
            }
        };
        Ok(match remote {
            Remote::Sh => Way::Sh,
            Remote::Windows(shell) => Way::Asked(Asker::Windows(connection, shell)),
        })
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
        let mut status = self.vault.status()?;
        if status.state != KeyState::Locked
            && (self.machine_keys_are_closed()? || self.passwords_are_closed()?)
        {
            status.state = KeyState::Locked;
            status.needs_passphrase = false;
        }
        Ok(self.with_password_keeping(status))
    }

    fn with_password_keeping(&self, mut status: KeyStatus) -> KeyStatus {
        status.keeps_passwords = self.keeps_passwords();
        status
    }

    fn passwords_open_with_device_lock(&self) -> bool {
        self.passwords
            .shelf()
            .is_some_and(|shelf| shelf.opens_with_device_lock())
    }

    fn passwords_are_closed(&self) -> Result<bool, CoreError> {
        if !self.passwords_open_with_device_lock() {
            return Ok(false);
        }
        for machine in self.config.list()? {
            if machine.sign_in == SignInMethod::Password
                && matches!(self.password_of(&machine), Err(CoreError::KeyLocked))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lock_shelf(&self) -> Option<&dyn KeyShelf> {
        self.shelf
            .as_deref()
            .filter(|shelf| shelf.opens_with_device_lock())
    }

    fn machine_keys_are_closed(&self) -> Result<bool, CoreError> {
        let Some(shelf) = self.lock_shelf() else {
            return Ok(false);
        };
        for name in self.config.keys()? {
            if matches!(shelf.load(&name), Err(CoreError::KeyLocked)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn key_move_to_device_lock(&self) -> Result<KeyStatus, CoreError> {
        self.vault.move_to_device_lock()?;
        self.key_status()
    }

    pub fn key_move_failed(&self) -> Result<KeyStatus, CoreError> {
        self.vault.note_a_failed_move();
        self.key_status()
    }

    pub fn key_create(
        &self,
        passphrase: Option<&str>,
        replace_unreadable: bool,
    ) -> Result<KeyStatus, CoreError> {
        let status = self.vault.create(passphrase, replace_unreadable)?;
        Ok(self.with_password_keeping(status))
    }

    pub fn key_unlock(&self, passphrase: &str) -> Result<KeyStatus, CoreError> {
        if self.lock_shelf().is_none() && !self.passwords_open_with_device_lock() {
            let status = self.vault.unlock(passphrase)?;
            return Ok(self.with_password_keeping(status));
        }
        let status = self.vault.status()?;
        let asks_a_passphrase = status.needs_passphrase && passphrase.is_empty();
        if status.state == KeyState::Locked && !asks_a_passphrase {
            self.vault.unlock(passphrase)?;
        }
        self.key_status()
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
        let (key, _) = self.key_from(home, path, file_passphrase)?;
        let status = self.vault.import(key, passphrase, replace)?;
        self.forget_picked(path)?;
        Ok(self.with_password_keeping(status))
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

    pub fn set_language(&self, language: Language) -> Result<Settings, CoreError> {
        self.config.set_language(language)
    }

    pub fn appearance(&self) -> Result<Appearance, CoreError> {
        Ok(self.config.settings()?.appearance())
    }

    pub fn choose_theme(&self, name: ThemeName) -> Result<Appearance, CoreError> {
        Ok(self.config.set_theme(name)?.appearance())
    }

    pub fn customize_theme(&self, custom: CustomTheme) -> Result<Appearance, CoreError> {
        Ok(self.config.set_custom_theme(custom)?.appearance())
    }

    pub fn machines_list(&self) -> Result<Vec<Machine>, CoreError> {
        self.config.list()
    }

    pub async fn machine_probe(&self, host: &str, port: u16) -> Result<Probe, CoreError> {
        validate_host(host)?;
        validate_port(port)?;
        let probe = probe_host_key(host, port).await?;
        Ok(Probe {
            windows_engine: self.carries(windows_cli::SYSTEM),
            ..probe
        })
    }

    pub fn machine_add(&self, new: NewMachine) -> Result<Machine, CoreError> {
        let label = valid_label(&new.label)?;
        validate_host(&new.host)?;
        validate_user(&new.user)?;
        validate_port(new.port)?;
        let sign_in = new.sign_in;
        let key = match sign_in {
            SignInMethod::Key => {
                self.require_known_key(&new.key)?;
                new.key
            }
            SignInMethod::Password => String::new(),
        };
        let host_key = HostKeyInfo::from_public_key(&parse_host_key(&new.host_key)?)?;
        let machine = Machine {
            id: new_machine_id(),
            label,
            host: new.host,
            port: new.port,
            user: new.user,
            host_key: host_key.public_key,
            host_key_fingerprint: host_key.fingerprint,
            key,
            sign_in,
            local: false,
        };
        let typed = new.password.filter(|_| sign_in == SignInMethod::Password);
        if let Some(password) = typed {
            self.keep_password(&machine, password)?;
        }
        if let Err(err) = self.config.add(machine.clone()) {
            if sign_in == SignInMethod::Password {
                self.forget_password(&machine.id)?;
            }
            return Err(err);
        }
        Ok(machine)
    }

    pub fn machine_rename(&self, id: &str, label: &str) -> Result<Machine, CoreError> {
        self.shared.rename(&self.config, id, &valid_label(label)?)
    }

    pub fn machines_order(&self, ids: &[String]) -> Result<Vec<Machine>, CoreError> {
        self.shared.order(&self.config, ids)
    }

    pub fn shared_due(&self) -> Result<Vec<String>, CoreError> {
        self.shared.all_waiting(&self.config)
    }

    pub fn shared_waits(&self, machine_id: &str) -> bool {
        self.shared
            .waits(&self.config, machine_id)
            .unwrap_or_else(|err| {
                self.shared.report(err);
                false
            })
    }

    pub async fn shared_publish(&self, machine_id: &str) -> Result<(), CoreError> {
        let turn = self
            .publishing
            .lock()
            .await
            .entry(machine_id.to_string())
            .or_default()
            .clone();
        let _held = turn.lock().await;
        if self.shared.due(&self.config, machine_id)?.is_none() {
            return Ok(());
        }
        let sent_to = Reached::of(&self.config.get(machine_id)?);
        let written = match self.keeping(machine_id).await {
            Ok(Keeping::Never) => return self.shared.unsupported(&self.config, machine_id),
            Ok(Keeping::NotNow) => {
                self.shared.write_failed(machine_id);
                return Ok(());
            }
            Ok(Keeping::By(keeper)) => {
                let Some(due) = self.shared.sending(&self.config, machine_id)? else {
                    return Ok(());
                };
                self.write_names(machine_id, keeper, &due)
                    .await
                    .map(|held| (due, held))
            }
            Err(err) => Err(err),
        };
        match written {
            Ok((due, held)) => {
                self.shared
                    .answered(&self.config, machine_id, &sent_to, &due, &held)
            }
            Err(err) => {
                self.shared.write_failed(machine_id);
                Err(err)
            }
        }
    }

    async fn lacks_windows_engine(&self, machine_id: &str) -> bool {
        if self.carries(windows_cli::SYSTEM) {
            return false;
        }
        let link = self.link(machine_id).await;
        let current = link.lock().await;
        current
            .connection
            .as_ref()
            .is_some_and(|connection| connection.is_windows())
    }

    async fn keeping(&self, machine_id: &str) -> Result<Keeping, CoreError> {
        let asker = match self.way(machine_id).await? {
            Way::Asked(Asker::Local(engine)) => return Ok(Keeping::By(Keeper::Here(engine))),
            Way::Asked(asker) => asker,
            Way::Sh if self.lacks_windows_engine(machine_id).await => return Ok(Keeping::Never),
            Way::Sh => return Ok(Keeping::By(Keeper::Shell)),
        };
        let version = match asker.one(ask::version()).await {
            Ok(version) => version,
            Err(CoreError::EngineRequired) => return Ok(Keeping::NotNow),
            Err(err) => return Err(err),
        };
        Ok(
            match engine_cli::read_version(ask::accepted(version)?.trim()) {
                Ok(installed) if installed >= windows_cli::SHARING => {
                    Keeping::By(Keeper::Engine(asker))
                }
                Ok(_) => Keeping::Never,
                Err(_) => Keeping::NotNow,
            },
        )
    }

    async fn write_names(
        &self,
        machine_id: &str,
        keeper: Keeper,
        due: &Due,
    ) -> Result<HeldNames, CoreError> {
        let said = match keeper {
            Keeper::Here(engine) => {
                let due = due.clone();
                return locally(&engine, LOCAL_PATIENCE, move |engine| engine.hold(&due)).await;
            }
            Keeper::Engine(asker) => {
                let _held = asker.hold();
                let mut said = String::new();
                for reply in asker.ask(ask::names(due)?).await? {
                    said = ask::accepted(reply)?;
                }
                said
            }
            Keeper::Shell => {
                let command = tmux::share_command(due)?;
                self.change(machine_id, &command).await?
            }
        };
        tmux::read_share(&said).ok_or_else(|| {
            CoreError::RemoteCommand("the machine did not say the name it holds".to_string())
        })
    }

    async fn follow_shared(
        &self,
        machine_id: &str,
        stamp: u64,
        heard: Option<HeldNames>,
        lacks_names: bool,
    ) -> Sharing {
        let mut sharing = Sharing::default();
        if let Err(err) = self
            .merge_shared(machine_id, stamp, heard, lacks_names, &mut sharing)
            .await
        {
            sharing.sharing_failure = Some(err);
        }
        self.shared.fill(&mut sharing);
        sharing
    }

    async fn merge_shared(
        &self,
        machine_id: &str,
        stamp: u64,
        heard: Option<HeldNames>,
        lacks_names: bool,
        sharing: &mut Sharing,
    ) -> Result<(), CoreError> {
        let heard = if self.is_local(machine_id).await? {
            match &self.local {
                Some(engine) => locally(engine, LOCAL_PATIENCE, |engine| engine.held()).await?,
                None => None,
            }
        } else if lacks_names || self.lacks_windows_engine(machine_id).await {
            self.shared.unsupported(&self.config, machine_id)?;
            None
        } else {
            heard
        };
        if let Some(heard) = heard {
            sharing.machines_changed =
                self.shared
                    .receive(&self.config, machine_id, stamp, &heard)?;
        }
        Ok(())
    }

    pub async fn machine_remove(&self, id: &str) -> Result<(), CoreError> {
        let removed = self.config.get(id)?;
        let key = removed.key;
        if removed.sign_in == SignInMethod::Password {
            self.forget_password(id)?;
        }
        self.config.remove(id)?;
        if let (true, Some(engine)) = (removed.local, &self.local) {
            engine.stop();
        }
        self.drop_connection(id).await;
        self.connections.lock().await.remove(id);
        self.publishing.lock().await.remove(id);
        self.shared.forget(&self.config, id);
        self.forget_unused_key(&key)?;
        Ok(())
    }

    pub async fn machine_trust_host_key(
        &self,
        id: &str,
        host_key: &str,
    ) -> Result<Machine, CoreError> {
        let info = HostKeyInfo::from_public_key(&parse_host_key(host_key)?)?;
        let link = self.link(id).await;
        let state = link.lock().await;
        let known = self.config.get(id)?;
        if known.sign_in == SignInMethod::Password {
            if known.host_key.is_empty() {
                self.bind_to_first_host_key(&known, &info)?;
            } else if known.host_key_fingerprint != info.fingerprint {
                self.forget_password(id)?;
            }
        }
        let machine = self.config.replace_host_key(id, &info.public_key)?;
        release(state).await;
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
        release(link.lock().await).await;
    }

    async fn drop_broken(&self, id: &str, broken: &Arc<Connection>) {
        let link = self.link(id).await;
        let mut current = link.lock().await;
        let held = current.connection.as_ref();
        if held.is_some_and(|held| Arc::ptr_eq(held, broken)) {
            current.connection = None;
            current.remote = None;
            drop(current);
            broken.close().await;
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
        if let Some(stop) = current.stopped {
            return Err(stop.error());
        }
        let machine = self.config.get(machine_id)?;
        if machine.local {
            return Err(CoreError::InvalidInput("machine".to_string()));
        }
        if machine.host_key.is_empty() {
            return Err(CoreError::HostKeyUnknown);
        }
        let sent = Arc::new(AtomicBool::new(false));
        let credential = match machine.sign_in {
            SignInMethod::Key => Credential::Key(self.machine_key(&machine.key)?),
            SignInMethod::Password => Credential::Password {
                password: Arc::new(self.password_of(&machine)?),
                sent: sent.clone(),
            },
        };
        let host_key = parse_host_key(&machine.host_key)?;
        let opened = Connection::open(
            &machine.host,
            machine.port,
            &machine.user,
            &host_key,
            credential,
        )
        .await;
        let connection = match opened {
            Ok(connection) => Arc::new(connection),
            Err(err) => {
                let password_sent = sent.load(Ordering::SeqCst);
                return Err(self.failed_sign_in(machine_id, &mut current, err, password_sent));
            }
        };
        current.unanswered = 0;
        current.connection = Some(connection.clone());
        current.remote = None;
        Ok(connection)
    }

    async fn run(&self, machine_id: &str, script: &str) -> Result<String, CoreError> {
        self.sent(machine_id, script, Effect::Reads).await
    }

    async fn change(&self, machine_id: &str, script: &str) -> Result<String, CoreError> {
        self.sent(machine_id, script, Effect::Changes).await
    }

    async fn sent(
        &self,
        machine_id: &str,
        script: &str,
        effect: Effect,
    ) -> Result<String, CoreError> {
        let command = through_sh(script);
        let command = command.as_str();
        let mut connection = self.connection(machine_id).await?;
        let output = match executed(&connection, command, effect).await {
            Ok(output) => output,
            Err(CoreError::Ssh(_)) if may_run_again(&connection, effect) => {
                self.drop_broken(machine_id, &connection).await;
                connection = self.connection(machine_id).await?;
                executed(&connection, command, effect).await?
            }
            Err(err) => return Err(err),
        };
        let read = read_output(&connection, output);
        if matches!(read, Err(CoreError::PasswordExpired)) {
            self.stop_on_expiry(machine_id, &connection).await;
        }
        read
    }

    async fn stop_on_expiry(&self, id: &str, expired: &Arc<Connection>) {
        if expired.has_terminals() {
            return;
        }
        self.link(id).await.lock().await.stopped = Some(Stop::PasswordExpired);
        self.drop_broken(id, expired).await;
    }

    pub async fn image_upload(&self, machine_id: &str, data: Vec<u8>) -> Result<String, CoreError> {
        let file_name = images::file_name(&data)?;
        match self.way(machine_id).await? {
            Way::Sh => {}
            Way::Asked(Asker::Local(engine)) => {
                return locally(&engine, LOCAL_PATIENCE, move |engine| {
                    engine.save_image(&file_name, &data)
                })
                .await
            }
            Way::Asked(Asker::Windows(..)) => {
                return Err(CoreError::RemoteCommand(
                    "an image cannot be pasted to a Windows machine yet".to_string(),
                ))
            }
        }
        let command = through_sh(&images::upload_command(&file_name));
        let connection = self.connection(machine_id).await?;
        let output = connection.upload(&command, data).await?;
        match output.status {
            Some(0) => images::uploaded_path(&output.stdout, &file_name),
            _ => Err(CoreError::RemoteCommand(output.stderr.trim().to_string())),
        }
    }

    pub async fn engine_install(&self, machine_id: &str) -> Result<(), CoreError> {
        self.engine_install_needing(machine_id, NO_FLOOR).await
    }

    pub async fn engine_install_needing(
        &self,
        machine_id: &str,
        floor: Version,
    ) -> Result<(), CoreError> {
        let engine = match self.way(machine_id).await? {
            Way::Sh => bundled_engine()?,
            Way::Asked(asker) => bundled_engine_for(asker.system())?,
        };
        self.engine_install_from_needing(machine_id, &engine, floor)
            .await?;
        self.shared.reachable_again(machine_id);
        Ok(())
    }

    pub async fn hooks(&self, machine_id: &str, change: HookChange) -> Result<Hooks, CoreError> {
        let told = match self.way(machine_id).await? {
            Way::Sh => {
                let command = engine_cli::hooks_command(change);
                match change {
                    Some(_) => self.change(machine_id, &command).await?,
                    None => self.run(machine_id, &command).await?,
                }
            }
            Way::Asked(asker) => {
                let _held = change.and_then(|_| asker.hold());
                let mut requests = vec![ask::version()];
                requests.extend(ask::hooks(change));
                match asker.ask(requests).await {
                    Ok(replies) => match replies.split_first() {
                        Some((version, rest)) => hooks::versioned(version) + &hooks::told(rest),
                        None => return Err(CoreError::EngineUnreachable),
                    },
                    Err(CoreError::EngineRequired | CoreError::EngineUnusable) => {
                        format!("{}\n", hooks::NO_ENGINE_MARKER)
                    }
                    Err(err) => return Err(err),
                }
            }
        };
        Ok(hooks::read(&told))
    }

    pub async fn tab_reply(
        &self,
        machine_id: &str,
        tmux_name: &str,
        action: ReplyAction,
    ) -> Result<Option<String>, CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let _held = asker.hold();
            let request = ask::reply(tmux_name, action)?;
            let requests = vec![ask::version(), request];
            return match asker.ask_for(Effect::Changes, requests).await {
                Ok(mut replies) => {
                    let told = replies.pop().ok_or(CoreError::EngineUnreachable)?;
                    let version = replies.pop().ok_or(CoreError::EngineUnreachable)?;
                    reply::answered(&version, told)
                }
                Err(CoreError::EngineRequired | CoreError::EngineUnusable) => {
                    Err(CoreError::ReplyEngine)
                }
                Err(err) => Err(err),
            };
        }
        let command = engine_cli::reply_command(tmux_name, action)?;
        reply::read(&self.change(machine_id, &command).await?)
    }

    async fn install_on_windows(
        &self,
        asker: &Asker,
        connection: &Connection,
        engine: &BundledEngine,
        floor: Version,
    ) -> Result<(), CoreError> {
        let installed = match asker.one(ask::version()).await {
            Ok(reply) => Some(ask::accepted(reply)?),
            Err(CoreError::EngineRequired) => None,
            Err(err) => return Err(err),
        };
        let found = installed.as_deref().map(str::trim);
        let floor = asker.floor_at_a_click(floor);
        let replaced = match asker.judged(found, engine.version, floor)? {
            Survey::Installed => return Ok(()),
            Survey::Absent => None,
            Survey::Replaceable(installed) => Some(installed),
        };
        for file in engine.console {
            let script = |copy| {
                windows_cli::console_script(file.name, file.sha256, replaced.is_some(), copy)
            };
            let output = copied_to_windows(connection, script, file.binary).await?;
            windows_cli::read_placed(&output, file.name)?;
        }
        let script =
            |copy| windows_cli::install_script(engine.sha256, engine.version, replaced, copy);
        engine_cli::read_install(&copied_to_windows(connection, script, engine.binary).await?)
    }

    async fn install_asked(
        &self,
        asker: Asker,
        engine: &BundledEngine,
        floor: Version,
    ) -> Result<(), CoreError> {
        if engine.system != asker.system() {
            return Err(CoreError::EngineUnsupported);
        }
        match &asker {
            Asker::Windows(connection, _) => {
                self.install_on_windows(&asker, connection, engine, floor)
                    .await
            }
            Asker::Local(local) => {
                let engine = *engine;
                locally(local, INSTALL_PATIENCE, move |local| {
                    local.install_needing(&engine, floor)
                })
                .await
            }
        }
    }

    pub async fn engine_install_from(
        &self,
        machine_id: &str,
        engine: &BundledEngine,
    ) -> Result<(), CoreError> {
        self.engine_install_from_needing(machine_id, engine, NO_FLOOR)
            .await
    }

    async fn engine_install_from_needing(
        &self,
        machine_id: &str,
        engine: &BundledEngine,
        floor: Version,
    ) -> Result<(), CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            return self.install_asked(asker, engine, floor).await;
        }
        let install = engine_cli::install_command(engine.sha256)?;
        let survey = self.run(machine_id, &engine_cli::survey_command()).await?;
        let needed = engine_cli::NEEDED.max(floor);
        let surveyed =
            engine_cli::read_survey_needing(&survey, engine.system, engine.version, needed)?;
        let command = match surveyed {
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

    async fn asked_list(&self, asker: &Asker, before: Effect) -> Result<Listing, CoreError> {
        match asker
            .ask_for(before, vec![ask::version(), ask::list()])
            .await
        {
            Ok(replies) => {
                let mut replies = replies.into_iter();
                match (replies.next(), replies.next()) {
                    (Some(version), Some(rows)) => asker.listed(version, rows),
                    _ => Err(CoreError::EngineUnreachable),
                }
            }
            Err(state @ (CoreError::EngineRequired | CoreError::EngineUnusable)) => {
                Ok(asker.without_engine(state).await)
            }
            Err(err) => Err(err),
        }
    }

    pub async fn sessions_list(&self, machine_id: &str) -> Result<Listing, CoreError> {
        let stamp = self.shared.stamp(machine_id);
        match self.listed_now(machine_id).await {
            Ok(mut listing) => {
                let heard = listing.held.take();
                let lacks_names = listing.lacks_names;
                listing.sharing =
                    Box::pin(self.follow_shared(machine_id, stamp, heard, lacks_names)).await;
                Ok(listing)
            }
            Err(err) => {
                self.shared.reachable_again(machine_id);
                Err(err)
            }
        }
    }

    async fn listed_now(&self, machine_id: &str) -> Result<Listing, CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            return self.asked_list(&asker, Effect::Reads).await;
        }
        let asked = self.watching(machine_id, |watch| watch.asks(Instant::now()))?;
        let command = if asked {
            tmux::list_command_asking_claude(self.offered)
        } else {
            tmux::list_command(self.offered)
        };
        let output = self.run(machine_id, &command).await?;
        let (mut listing, glance) = tmux::read_list(&output)?;
        self.watching(machine_id, |watch| {
            watch.follow(&mut listing, asked, &glance)
        })?;
        Ok(listing)
    }

    async fn sessions_at_a_click(&self, machine_id: &str) -> Result<Listing, CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            return self.asked_list(&asker, Effect::Changes).await;
        }
        let command = tmux::list_command(self.offered);
        tmux::parse_list(&self.run(machine_id, &command).await?)
    }

    fn watching<T>(
        &self,
        machine_id: &str,
        look: impl FnOnce(&mut Watch) -> T,
    ) -> Result<T, CoreError> {
        let mut watches = self
            .watches
            .lock()
            .map_err(|_| CoreError::Io("the states of the tabs are unavailable".to_string()))?;
        Ok(look(watches.entry(machine_id.to_string()).or_default()))
    }

    pub async fn session_rename(
        &self,
        machine_id: &str,
        session: &str,
        typed: &str,
    ) -> Result<String, CoreError> {
        if automatic_number(typed.trim()).is_some() {
            return Err(CoreError::InvalidName(typed.to_string()));
        }
        let written = session_name_for(typed)?;
        let name = written.as_str();
        if session == name {
            return Ok(written);
        }
        let sessions = whole(self.sessions_at_a_click(machine_id).await?)?;
        if sessions.iter().any(|known| known.name == name) {
            return Err(CoreError::SessionExists);
        }
        let Some(current) = sessions.iter().find(|known| known.name == session) else {
            return Err(CoreError::InvalidInput("session".to_string()));
        };
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let mut pairs = Vec::new();
            for tab in &current.tabs {
                let created = validate_tmux_name(&tab.tmux_name)?;
                let renamed = tmux_name(name, created.kind, created.index)?;
                pairs.push((tab.tmux_name.clone(), renamed));
            }
            let _held = asker.hold();
            asker.done(ask::rename(&pairs)?).await?;
            return Ok(written);
        }
        let command = tmux::rename_command(name, &current.tabs)?;
        let output = self.change(machine_id, &command).await?;
        if output
            .lines()
            .any(|line| line.trim() == tmux::NAME_TAKEN_MARKER)
        {
            return Err(CoreError::SessionExists);
        }
        tmux::refusal(&output)?;
        Ok(written)
    }

    pub async fn session_delete(&self, machine_id: &str, session: &str) -> Result<(), CoreError> {
        validate_session_name(session)?;
        let sessions = whole(self.sessions_at_a_click(machine_id).await?)?;
        let Some(deleted) = sessions.iter().find(|known| known.name == session) else {
            return Ok(());
        };
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let _held = asker.hold();
            let mut saved = Ok(());
            for tab in &deleted.tabs {
                match asker.one(ask::kill(&tab.tmux_name)?).await? {
                    Err(code) if code == ask::UNKNOWN_TAB => {}
                    reply => match ask::accepted(reply) {
                        Ok(_) => {}
                        Err(unsaved @ CoreError::EngineListUnsaved) => saved = Err(unsaved),
                        Err(refused) => return Err(refused),
                    },
                }
            }
            return saved;
        }
        let command = tmux::session_kill_command(&deleted.tabs)?;
        tmux::refusal(&self.change(machine_id, &command).await?)
    }

    pub async fn sessions_order(
        &self,
        machine_id: &str,
        names: &[String],
    ) -> Result<(), CoreError> {
        let mut sessions = whole(self.sessions_at_a_click(machine_id).await?)?;
        if sessions.is_empty() {
            return Ok(());
        }
        sessions.sort_by_key(|session| {
            names
                .iter()
                .position(|name| *name == session.name)
                .unwrap_or(names.len())
        });
        self.write_order(machine_id, &sessions).await
    }

    pub async fn session_hide(
        &self,
        machine_id: &str,
        session: &str,
        hidden: bool,
    ) -> Result<(), CoreError> {
        validate_session_name(session)?;
        let sessions = whole(self.sessions_at_a_click(machine_id).await?)?;
        let Some(target) = sessions.iter().find(|known| known.name == session) else {
            return Err(CoreError::InvalidInput("session".to_string()));
        };
        if let Way::Asked(asker) = self.way(machine_id).await? {
            return ask_to_order(&asker, tmux::hiding_writes(&target.tabs, hidden)).await;
        }
        let command = tmux::hide_command(&target.tabs, hidden)?;
        tmux::refusal(&self.change(machine_id, &command).await?)
    }

    pub async fn tabs_order(
        &self,
        machine_id: &str,
        session: &str,
        names: &[String],
    ) -> Result<(), CoreError> {
        let mut sessions = whole(self.sessions_at_a_click(machine_id).await?)?;
        let Some(arranged) = sessions.iter_mut().find(|known| known.name == session) else {
            return Err(CoreError::InvalidInput("session".to_string()));
        };
        arranged.tabs.sort_by_key(|tab| {
            names
                .iter()
                .position(|name| *name == tab.tmux_name)
                .unwrap_or(names.len())
        });
        self.write_order(machine_id, &sessions).await
    }

    async fn write_order(&self, machine_id: &str, sessions: &[Session]) -> Result<(), CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            return ask_to_order(&asker, tmux::order_writes(sessions)).await;
        }
        let command = tmux::order_command(sessions)?;
        tmux::refusal(&self.change(machine_id, &command).await?)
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
            hidden: false,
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
        let order = tmux::next_order(&existing, session);
        let mut tab = self
            .start_tab(machine_id, name, directory.as_deref(), order, cols, rows)
            .await?;
        tab.order = tmux::rank(tab.order);
        Ok(tab)
    }

    async fn sessions_for_a_new_tab(&self, machine_id: &str) -> Result<Vec<Session>, CoreError> {
        let listing = self.sessions_at_a_click(machine_id).await?;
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
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let request = ask::new_tab(&name, directory, order, cols, rows)?;
            let _held = asker.hold();
            return match asker.one(request).await? {
                Err(code) if code == ask::DIRECTORY_MISSING => Err(CoreError::DirectoryMissing(
                    directory.unwrap_or_default().to_string(),
                )),
                reply => ask::accepted(reply).map(|_| Tab {
                    tmux_name: name,
                    kind: created.kind,
                    index: created.index,
                    attached: false,
                    idle_seconds: 0,
                    title: String::new(),
                    directory: directory.unwrap_or_default().to_string(),
                    engine: true,
                    state: None,
                    pid: None,
                    order,
                }),
            };
        }
        let command = tmux::create_command(&name, directory, order, cols, rows, self.offered)?;
        let output = self.change(machine_id, &command).await?;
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
            pid: None,
            order,
        })
    }

    pub async fn tab_rename(
        &self,
        machine_id: &str,
        tmux_name: &str,
        title: &str,
    ) -> Result<(), CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let _held = asker.hold();
            return asker.done(ask::title(tmux_name, title)?).await;
        }
        let command = tmux::title_command(tmux_name, title)?;
        tmux::refusal(&self.change(machine_id, &command).await?)
    }

    pub async fn tab_kill(&self, machine_id: &str, tmux_name: &str) -> Result<(), CoreError> {
        if let Way::Asked(asker) = self.way(machine_id).await? {
            let _held = asker.hold();
            return match asker.one(ask::kill(tmux_name)?).await? {
                Err(code) if code == ask::UNKNOWN_TAB => Ok(()),
                reply => ask::accepted(reply).map(drop),
            };
        }
        self.change(machine_id, &tmux::kill_command(tmux_name)?)
            .await?;
        Ok(())
    }

    async fn open_remote(
        &self,
        machine_id: &str,
        tmux_name: &str,
        cols: u32,
        rows: u32,
        history: u32,
    ) -> Result<(TerminalLink, TerminalReader), CoreError> {
        let command = through_sh(&tmux::attach_command(tmux_name, history)?);
        let connection = self.connection(machine_id).await?;
        let (writer, reader) = match connection.open_terminal(&command, cols, rows).await {
            Ok(pair) => pair,
            Err(CoreError::Ssh(_)) if connection.is_closed() || !connection.has_terminals() => {
                self.drop_broken(machine_id, &connection).await;
                self.connection(machine_id)
                    .await?
                    .open_terminal(&command, cols, rows)
                    .await?
            }
            Err(err) => return Err(err),
        };
        Ok((TerminalLink::Remote(writer), reader))
    }

    async fn follow(
        &self,
        id: u64,
        link: TerminalLink,
        mut reader: TerminalReader,
        sink: TerminalSink,
    ) {
        let open = Arc::new(OpenTerminal {
            link,
            closing: Notify::new(),
        });
        self.terminals.lock().await.insert(id, open.clone());
        let terminals = self.terminals.clone();
        tokio::spawn(async move {
            let lost = loop {
                tokio::select! {
                    _ = open.closing.notified() => break false,
                    output = reader.output() => match output {
                        TerminalOutput::Data(data) => sink(id, TerminalEvent::Data(data)),
                        TerminalOutput::Closed => break false,
                        TerminalOutput::Lost => break true,
                    },
                }
            };
            terminals.lock().await.remove(&id);
            sink(id, TerminalEvent::Exit { lost });
        });
    }

    async fn open_local(
        &self,
        id: u64,
        engine: Arc<LocalEngine>,
        words: Vec<String>,
        sink: TerminalSink,
    ) -> Result<(), CoreError> {
        let terminals = self.terminals.clone();
        let mut known = self.terminals.lock().await;
        let output = move |bytes: Option<Vec<u8>>| match bytes {
            Some(data) => sink(id, TerminalEvent::Data(data)),
            None => {
                terminals.blocking_lock().remove(&id);
                sink(id, TerminalEvent::Exit { lost: false });
            }
        };
        let link = TerminalLink::Local(engine.open_terminal(&words, output)?);
        let open = OpenTerminal {
            link,
            closing: Notify::new(),
        };
        known.insert(id, Arc::new(open));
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
        let way = self.way(machine_id).await?;
        let id = self.next_terminal.fetch_add(1, Ordering::Relaxed);
        match way {
            Way::Sh => {
                let (link, reader) = self
                    .open_remote(machine_id, tmux_name, cols, rows, history)
                    .await?;
                self.follow(id, link, reader, sink).await;
            }
            Way::Asked(Asker::Windows(connection, shell)) => {
                let command = windows_cli::attach_command(shell, tmux_name, cols, rows, history)?;
                let (writer, reader) = connection.open_stream(&command).await?;
                self.follow(id, TerminalLink::Framed(writer), reader, sink)
                    .await;
            }
            Way::Asked(Asker::Local(engine)) => {
                let words = ask::attach_words(tmux_name, cols, rows, history)?;
                self.open_local(id, engine, words, sink).await?;
            }
        }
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
        self.terminal(id).await?.write(data).await
    }

    pub async fn terminal_resize(&self, id: u64, cols: u32, rows: u32) -> Result<(), CoreError> {
        self.terminal(id).await?.resize(cols, rows).await
    }

    pub async fn terminal_close(&self, id: u64) -> Result<(), CoreError> {
        close_entry(
            &self.terminals,
            id,
            |open| async move { open.close().await },
        )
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
    use crate::hooks::{HookAction, HookAgent};
    use crate::keys::SelectedStore;
    use crate::stub_machine::{SignIn, StubMachine, STUB_PASSWORD};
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
            .key_create(Some("a long passphrase"), false)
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
                    sign_in: SignInMethod::Key,
                    password: None,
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

    type Exits = Arc<std::sync::Mutex<Vec<bool>>>;

    fn exit_collector() -> (TerminalSink, Exits) {
        let exits = Exits::default();
        let seen = exits.clone();
        let sink: TerminalSink = Arc::new(move |_, event| {
            if let TerminalEvent::Exit { lost } = event {
                seen.lock().unwrap().push(lost);
            }
        });
        (sink, exits)
    }

    async fn exits_after(exits: &Exits, expected: usize) -> Vec<bool> {
        for _ in 0..500 {
            if exits.lock().unwrap().len() >= expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        exits.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn a_windows_engine_over_ssh_is_to_update_below_the_one_with_one_list_of_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let connection = drover.connection(&machine.id).await.unwrap();
        let asker = Asker::Windows(connection, Shell::Backslash);
        let said = |version: &str| format!("drover-engine {version} contract 1 build 26100");
        let rows = "//|drv_api_claude_1|0|5|1|||||C:\\work\n__drover_now|9\n";
        let listed = |version: &str| {
            asker
                .listed(Ok(format!("{}\n", said(version))), Ok(rows.to_string()))
                .unwrap()
        };
        assert!(listed("0.10.4").outdated && listed("0.28.0").outdated);
        assert!(!listed("0.29.0").outdated);
        for (installed, version) in [("0.10.4", (0, 10, 4)), ("0.28.0", (0, 28, 0))] {
            assert_eq!(
                asker
                    .judged(Some(&said(installed)), "0.29.0", NO_FLOOR)
                    .unwrap(),
                Survey::Replaceable(version)
            );
        }
        for (installed, offered) in [
            ("0.29.0", "0.29.0"),
            ("0.29.0", "0.28.0"),
            ("0.28.0", "0.28.0"),
            ("0.10.4", "0.10.4"),
        ] {
            assert_eq!(
                asker
                    .judged(Some(&said(installed)), offered, NO_FLOOR)
                    .unwrap(),
                Survey::Installed,
                "{installed} {offered}"
            );
        }
        assert_eq!(
            asker.judged(None, "0.29.0", NO_FLOOR).unwrap(),
            Survey::Absent
        );
    }

    #[tokio::test]
    async fn a_refused_channel_keeps_the_connection_and_its_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let (sink, exits) = exit_collector();
        let terminal = drover
            .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, sink.clone())
            .await
            .unwrap();

        stub.refuse_channels();
        assert!(matches!(
            drover.sessions_list(&machine.id).await,
            Err(CoreError::Ssh(_))
        ));
        assert!(matches!(
            drover
                .terminal_open(&machine.id, "drv_a_bash_2", 80, 24, sink)
                .await,
            Err(CoreError::Ssh(_))
        ));

        assert_eq!(stub.connections(), 1);
        assert!(drover.terminal_write(terminal, b"x".to_vec()).await.is_ok());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(exits.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_refused_channel_drops_a_connection_that_holds_no_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let _ = drover.sessions_list(&machine.id).await;
        assert_eq!(stub.connections(), 1);

        stub.refuse_channels();
        assert!(matches!(
            drover.sessions_list(&machine.id).await,
            Err(CoreError::Ssh(_))
        ));
        assert_eq!(stub.connections(), 2);
    }

    #[tokio::test]
    async fn a_check_drops_a_silent_link_and_loses_its_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let (sink, exits) = exit_collector();
        drover
            .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, sink)
            .await
            .unwrap();

        stub.freeze();
        drover.machine_check(&machine.id).await.unwrap();

        assert_eq!(exits_after(&exits, 1).await, vec![true]);
        let link = drover.link(&machine.id).await;
        assert!(link.lock().await.connection.is_none());
        assert_eq!(stub.connections(), 1);
    }

    #[tokio::test]
    async fn a_check_keeps_a_link_that_answers() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let (sink, exits) = exit_collector();
        let terminal = drover
            .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, sink)
            .await
            .unwrap();

        drover.machine_check(&machine.id).await.unwrap();

        assert!(drover.terminal_write(terminal, b"x".to_vec()).await.is_ok());
        assert!(exits.lock().unwrap().is_empty());
        assert_eq!(stub.connections(), 1);
    }

    #[tokio::test]
    async fn a_check_contacts_no_machine_without_a_connection_and_lifts_no_refusal() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let (port, accepted) = counted_port().await;
        let machine = drover
            .machine_add(machine_at("refused", port, &host_key))
            .unwrap();

        drover.machine_check(&machine.id).await.unwrap();
        drover.link(&machine.id).await.lock().await.stopped = Some(Stop::KeyRefused);
        drover.machine_check(&machine.id).await.unwrap();

        assert!(matches!(
            drover.sessions_list(&machine.id).await,
            Err(CoreError::AuthFailed)
        ));
        assert_eq!(accepted.load(Ordering::SeqCst), 0);
    }

    const SOON: Duration = Duration::from_millis(400);
    const LISTED: &str = "//|drv_a_bash_1|0|5|1|/dev/pts/1|bash|||/home/dev\n";

    #[derive(Debug, Clone, Copy)]
    enum Asked {
        List,
        HookStates,
        HookChange,
        Reply,
        SessionCreate,
        TabCreate,
        SessionRename,
        SessionsOrder,
        SessionHide,
        TabsOrder,
        TabRename,
        TabKill,
        SessionDelete,
    }

    const READS: [(Asked, u16); 2] = [(Asked::List, 0), (Asked::HookStates, 0)];

    const CHANGES: [(Asked, u16); 11] = [
        (Asked::HookChange, 0),
        (Asked::Reply, 0),
        (Asked::SessionCreate, 1),
        (Asked::TabCreate, 1),
        (Asked::SessionRename, 1),
        (Asked::SessionsOrder, 1),
        (Asked::SessionHide, 1),
        (Asked::TabsOrder, 1),
        (Asked::TabRename, 0),
        (Asked::TabKill, 0),
        (Asked::SessionDelete, 1),
    ];

    async fn asked(drover: &Drover, id: &str, what: Asked) -> Result<(), CoreError> {
        let tabs = ["drv_a_bash_1".to_string()];
        let install = Some((HookAction::Install, HookAgent::Copilot));
        match what {
            Asked::List => drover.sessions_list(id).await.map(drop),
            Asked::HookStates => drover.hooks(id, None).await.map(drop),
            Asked::HookChange => drover.hooks(id, install).await.map(drop),
            Asked::Reply => drover
                .tab_reply(id, "drv_a_claude_1", ReplyAction::Take)
                .await
                .map(drop),
            Asked::SessionCreate => drover.session_create(id, 80, 24).await.map(drop),
            Asked::TabCreate => drover
                .tab_create(id, "a", TabKind::Bash, None, 80, 24)
                .await
                .map(drop),
            Asked::SessionRename => drover.session_rename(id, "a", "b").await.map(drop),
            Asked::SessionsOrder => drover.sessions_order(id, &["a".to_string()]).await,
            Asked::SessionHide => drover.session_hide(id, "a", true).await,
            Asked::TabsOrder => drover.tabs_order(id, "a", &tabs).await,
            Asked::TabRename => drover.tab_rename(id, "drv_a_bash_1", "title").await,
            Asked::TabKill => drover.tab_kill(id, "drv_a_bash_1").await,
            Asked::SessionDelete => drover.session_delete(id, "a").await,
        }
    }

    async fn sent_and_waiting(
        stub: &StubMachine,
        pending: &mut (impl Future<Output = Result<(), CoreError>> + Unpin),
        commands: u64,
        what: Asked,
    ) {
        let done = tokio::time::timeout(SOON, pending).await;
        assert!(done.is_err(), "{what:?} ended: {done:?}");
        assert_eq!(stub.commands(), commands, "{what:?}");
    }

    async fn holds_while_waiting(stub: StubMachine, what: Asked, answered: u16) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let (mut drover, _) = plain_drover(dir.path());
        drover.carried = vec![windows_cli::SYSTEM];
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let connection = drover.connection(&machine.id).await.unwrap();
        stub.hang_after(answered.into());
        let mut pending = Box::pin(asked(&drover, &machine.id, what));
        sent_and_waiting(&stub, &mut pending, u64::from(answered) + 1, what).await;
        let held = connection.is_held();
        drop(pending);
        assert!(!connection.is_held(), "{what:?}");
        held
    }

    #[tokio::test]
    async fn a_session_name_with_shell_text_is_never_hidden_or_shown() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let (port, accepted) = counted_port().await;
        let machine = drover
            .machine_add(machine_at("refused", port, &host_key))
            .unwrap();
        for refused in ["a;id", "a'$(id)'", "a b", "a|b"] {
            assert!(
                drover
                    .session_hide(&machine.id, refused, true)
                    .await
                    .is_err(),
                "{refused}"
            );
        }
        assert_eq!(accepted.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_command_that_changes_a_machine_holds_its_link_and_no_read_does() {
        let cases = READS
            .iter()
            .map(|case| (case, false))
            .chain(CHANGES.iter().map(|case| (case, true)));
        for (&(what, before), changes) in cases {
            let stub = StubMachine::start().await;
            stub.answer_with(LISTED);
            let held = holds_while_waiting(stub, what, before).await;
            assert_eq!(held, changes, "{what:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_same_is_true_of_a_windows_machine() {
        let engine = "drover-engine 9.9.9 contract 1 build 26100";
        let rows = "//|drv_a_bash_1|0|5|1|||||C:\\work";
        let replies = format!("ok\n{engine}\n//end\nok\n{rows}\n//end\n");
        let probe = 1;
        let cases = READS
            .iter()
            .map(|case| (case, false))
            .chain(CHANGES.iter().map(|case| (case, true)));
        for (&(what, before), changes) in cases {
            let stub = StubMachine::start_windows().await;
            stub.answer_with(&replies);
            let held = holds_while_waiting(stub, what, before + probe).await;
            assert_eq!(held, changes, "{what:?}");
        }
    }

    #[tokio::test]
    async fn a_check_keeps_the_link_while_a_change_is_in_flight() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let (sink, exits) = exit_collector();
        drover
            .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, sink)
            .await
            .unwrap();
        stub.hang_commands();
        let mut kill = Box::pin(asked(&drover, &machine.id, Asked::TabKill));
        sent_and_waiting(&stub, &mut kill, 1, Asked::TabKill).await;
        stub.freeze();

        drover.machine_check(&machine.id).await.unwrap();
        let link = drover.link(&machine.id).await;
        assert!(link.lock().await.connection.is_some());
        assert!(exits.lock().unwrap().is_empty());

        drop(kill);
        drover.machine_check(&machine.id).await.unwrap();
        assert!(link.lock().await.connection.is_none());
        assert_eq!(exits_after(&exits, 1).await, vec![true]);
    }

    #[tokio::test]
    async fn a_change_on_a_link_given_up_by_the_check_is_not_sent_again() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let connection = drover.connection(&machine.id).await.unwrap();
        stub.hang_commands();
        let mut kill = Box::pin(asked(&drover, &machine.id, Asked::TabKill));
        sent_and_waiting(&stub, &mut kill, 1, Asked::TabKill).await;

        drover.give_up(&machine.id, &connection).await;

        let outcome = tokio::time::timeout(SOON, &mut kill).await;
        assert!(matches!(outcome, Ok(Err(CoreError::Ssh(_)))), "{outcome:?}");
        assert_eq!((stub.commands(), stub.connections()), (1, 1));
    }

    #[tokio::test]
    async fn a_read_on_a_link_given_up_by_the_check_is_sent_again() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let connection = drover.connection(&machine.id).await.unwrap();
        stub.hang_commands();
        let mut listing = Box::pin(asked(&drover, &machine.id, Asked::List));
        sent_and_waiting(&stub, &mut listing, 1, Asked::List).await;

        drover.give_up(&machine.id, &connection).await;

        sent_and_waiting(&stub, &mut listing, 2, Asked::List).await;
        assert_eq!(stub.connections(), 2);
    }

    #[tokio::test]
    async fn a_late_failure_does_not_undo_the_wait_after_a_refusal() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let broken = drover.connection(&machine.id).await.unwrap();
        {
            let link = drover.link(&machine.id).await;
            let mut current = link.lock().await;
            current.connection = None;
            current.stopped = Some(Stop::KeyRefused);
        }

        drover.drop_broken(&machine.id, &broken).await;

        assert!(matches!(
            drover.connection(&machine.id).await,
            Err(CoreError::AuthFailed)
        ));
        assert_eq!(stub.connections(), 1);
    }

    #[tokio::test]
    async fn an_exit_is_lost_only_when_the_link_went_away() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        let (sink, exits) = exit_collector();

        drover
            .terminal_open(&machine.id, "drv_a_bash_1", 80, 24, sink.clone())
            .await
            .unwrap();
        stub.end_terminals(1).await;
        assert_eq!(exits_after(&exits, 1).await, [false]);

        let closed = drover
            .terminal_open(&machine.id, "drv_a_bash_2", 80, 24, sink.clone())
            .await
            .unwrap();
        drover.terminal_close(closed).await.unwrap();
        assert_eq!(exits_after(&exits, 2).await, [false, false]);

        drover
            .terminal_open(&machine.id, "drv_a_bash_3", 80, 24, sink)
            .await
            .unwrap();
        stub.cut();
        assert_eq!(exits_after(&exits, 3).await, [false, false, true]);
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

    #[tokio::test]
    async fn this_computer_is_added_once_with_a_name_only_and_is_never_connected_to() {
        let dir = tempfile::tempdir().unwrap();
        let (bare, host_key) = plain_drover(dir.path());
        assert!(!bare.local_available().unwrap());
        assert!(matches!(
            bare.machine_add_local("Desk"),
            Err(CoreError::EngineUnsupported)
        ));
        let engine = LocalEngine::at(
            crate::local::LINUX,
            dir.path().join("engine/drover-engine"),
            dir.path().join("images"),
        );
        let drover = bare.with_local_engine(engine);
        assert!(drover.local_available().unwrap());
        assert!(drover.machine_add_local(" ").is_err());
        let added = drover.machine_add_local(" Desk ").unwrap();
        assert_eq!(added.label, "Desk");
        assert!(added.local && added.host.is_empty() && added.host_key.is_empty());
        assert!(!drover.local_available().unwrap());
        assert!(matches!(
            drover.machine_add_local("Again"),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(
            drover.machines_list().unwrap(),
            std::slice::from_ref(&added)
        );

        let listing = drover.sessions_list(&added.id).await.unwrap();
        assert_eq!(
            listing.engine.map(|state| state.code()),
            Some("engine_required")
        );
        assert!(listing.sessions.is_empty());
        assert!(matches!(
            drover.session_create(&added.id, 80, 24).await,
            Err(CoreError::EngineRequired)
        ));
        assert!(matches!(
            drover.engine_install(&added.id).await,
            Err(CoreError::EngineNotBundled)
        ));
        assert!(!dir.path().join("engine").exists());

        assert!(matches!(
            drover.connection(&added.id).await,
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            drover.machine_trust_host_key(&added.id, &host_key).await,
            Err(CoreError::InvalidInput(_))
        ));
        let mut moved = change_of(&added, |change| {
            change.host = "dev.example.test".to_string();
            change.port = 22;
            change.user = "dev".to_string();
        });
        moved.host_key = Some(host_key);
        assert!(matches!(
            drover.machine_update(&added.id, moved).await,
            Err(CoreError::InvalidInput(_))
        ));
        let renamed = drover.machine_rename(&added.id, "Laptop").unwrap();
        assert!(renamed.local && renamed.label == "Laptop");
        drover.machine_remove(&added.id).await.unwrap();
        assert!(drover.local_available().unwrap());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_list_that_cannot_be_saved_does_not_stop_a_session_from_being_deleted() {
        use std::os::unix::fs::PermissionsExt;
        const UNSAVING: &str = "#!/bin/sh\n[ \"$1\" = ask ] || { echo 'drover-engine 0.29.0 contract 1'; exit 0; }\nwhile read -r line; do printf '%s\\n' \"$line\" >> \"$0.asked\"; case \"$line\" in version) printf 'ok\\ndrover-engine 0.29.0 contract 1\\n//end\\n';; list) printf 'ok\\n//|drv_a_bash_1|0|5|1|||||/srv\\n//|drv_a_bash_2|0|5|1|||||/srv\\n__drover_now|9\\n//end\\n';; kill*) printf 'no list_not_saved\\n//end\\n';; *) printf 'no protocol\\n//end\\n';; esac; done\n";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("drover-engine");
        std::fs::write(&file, UNSAVING).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let engine = LocalEngine::at(crate::local::LINUX, file, dir.path().join("images"));
        let drover = plain_drover(dir.path()).0.with_local_engine(engine);
        let computer = drover.machine_add_local("Desk").unwrap();

        let deleted = drover.session_delete(&computer.id, "a").await;
        assert_eq!(deleted.unwrap_err().code(), "engine_list_unsaved");
        let asked = std::fs::read_to_string(dir.path().join("drover-engine.asked")).unwrap();
        let killed: Vec<&str> = asked
            .lines()
            .filter_map(|line| line.strip_prefix("kill\t"))
            .collect();
        assert_eq!(killed, ["drv_a_bash_1", "drv_a_bash_2"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_listing_made_to_change_something_is_not_asked_again_of_another_engine() {
        use std::os::unix::fs::PermissionsExt;
        const LEFT_ELEVATED: &str = "#!/bin/sh\n[ \"$1\" = ask ] || { echo 'drover-engine 0.26.0 contract 1'; exit 0; }\nif [ -e \"$0.lowered\" ]; then said=ok; else said=no; : > \"$0.lowered\"; fi\nwhile read -r line; do printf '%s\\n' \"$line\" >> \"$0.asked\"; case \"$line\" in version) printf 'ok\\ndrover-engine 0.26.0 contract 1\\n//end\\n';; list) [ $said = ok ] || { printf 'no not_lowered\\n//end\\n'; exit 0; }; printf 'ok\\n//|drv_a_bash_1|0|5|1|||||/srv\\n__drover_now|9\\n//end\\n';; *) printf 'ok\\n//end\\n';; esac; done\n";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("drover-engine");
        std::fs::write(&file, LEFT_ELEVATED).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let engine = LocalEngine::at(crate::local::LINUX, file, dir.path().join("images"));
        let drover = plain_drover(dir.path()).0.with_local_engine(engine);
        let computer = drover.machine_add_local("Desk").unwrap();
        let asked = || std::fs::read_to_string(dir.path().join("drover-engine.asked")).unwrap();

        let refused = drover.session_delete(&computer.id, "a").await;
        assert_eq!(refused.unwrap_err().code(), "engine_not_lowered");
        assert_eq!(asked().matches("list\n").count(), 1);
        assert!(!asked().contains("kill"));

        drover.session_delete(&computer.id, "a").await.unwrap();
        assert_eq!(asked().matches("kill\tdrv_a_bash_1\n").count(), 1);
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
            sign_in: None,
            password: None,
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
            .key_create(Some("a long passphrase"), false)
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
            sign_in: SignInMethod::Key,
            password: None,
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
    async fn a_refused_machine_is_not_contacted_again_until_asked() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let (port, accepted) = counted_port().await;
        let machine = drover
            .machine_add(machine_at("refused", port, &host_key))
            .unwrap();

        drover.link(&machine.id).await.lock().await.stopped = Some(Stop::KeyRefused);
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

        drover.machine_reconnect(&machine.id).await.unwrap();
        assert!(drover.sessions_list(&machine.id).await.is_err());
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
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
            sign_in: SignInMethod::Key,
            password: None,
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

    #[derive(Default, Clone)]
    struct TextOnlyShelf(MemoryShelf);

    impl KeyShelf for TextOnlyShelf {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            self.0.load(name)
        }
        fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
            self.0
                .save(name, String::from_utf8_lossy(secret).as_bytes())
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.0.delete(name)
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn a_machine_key_survives_a_keychain_that_only_keeps_text() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = TextOnlyShelf::default();
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        )
        .with_shelf(Box::new(shelf.clone()));
        let added = drover
            .key_add(dir.path(), &key_file_in(dir.path(), "id_work"), None)
            .unwrap();
        let listed = drover.key_list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].public_key, added.public_key);
        assert!(!added.public_key.is_empty());
    }

    #[derive(Default, Clone)]
    struct DamagingShelf(MemoryShelf);

    impl KeyShelf for DamagingShelf {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            self.0.load(name)
        }
        fn save(&self, name: &str, _secret: &[u8]) -> Result<(), CoreError> {
            self.0.save(name, b"damaged")
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.0.delete(name)
        }
    }

    #[test]
    fn a_machine_key_that_was_not_stored_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = DamagingShelf::default();
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        )
        .with_shelf(Box::new(shelf.clone()));
        let file = key_file_in(dir.path(), "id_work");
        assert!(matches!(
            drover.key_add(dir.path(), &file, None),
            Err(CoreError::KeyStore(_))
        ));
        assert!(shelf.0 .0.lock().unwrap().is_empty());
        assert!(drover.key_list().unwrap().is_empty());
    }

    fn drover_under(dir: &Path, lock: &crate::fake_lock::FakeLock) -> Drover {
        Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir, Some(lock.store(dir))))),
            ConfigStore::new(dir.join("config.json")),
        )
        .with_shelf(Box::new(crate::shelf::RememberingShelf::new(
            lock.shelf(dir),
        )))
    }

    fn private_lines(dir: &Path, name: &str) -> Vec<String> {
        std::fs::read_to_string(dir.join(name))
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn one_approval_opens_the_default_key_and_every_machine_key() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let first = drover_under(dir.path(), &lock);
        let created = first.key_create(None, false).unwrap();
        let file = key_file_in(dir.path(), "id_work");
        first.key_add(dir.path(), &file, None).unwrap();

        lock.close();
        let started = drover_under(dir.path(), &lock);
        let locked = started.key_status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(!locked.needs_passphrase && locked.device_lock);
        assert!(matches!(started.key_unlock(""), Err(CoreError::KeyLocked)));
        assert!(matches!(
            started.machine_key("id_work"),
            Err(CoreError::KeyLocked)
        ));
        let listed = started.key_list().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].public_key.is_empty());

        lock.open();
        let opened = started.key_unlock("").unwrap();
        assert_eq!(opened.state, KeyState::Ready);
        assert_eq!(opened.public_key, created.public_key);
        lock.close();
        assert!(started.machine_key("id_work").is_ok());
        assert!(started.machine_key("").is_ok());
        assert_eq!(started.key_status().unwrap().state, KeyState::Ready);
        assert!(!started.key_list().unwrap()[0].public_key.is_empty());
    }

    #[test]
    fn machine_keys_alone_are_opened_by_the_same_approval() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let file = key_file_in(dir.path(), "id_work");
        drover_under(dir.path(), &lock)
            .key_add(dir.path(), &file, None)
            .unwrap();

        lock.close();
        let started = drover_under(dir.path(), &lock);
        let locked = started.key_status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(!locked.needs_passphrase);
        assert_eq!(started.key_unlock("").unwrap().state, KeyState::Locked);

        lock.open();
        assert_eq!(started.key_unlock("").unwrap().state, KeyState::Missing);
        lock.close();
        assert!(started.machine_key("id_work").is_ok());
        assert_eq!(started.key_status().unwrap().state, KeyState::Missing);
    }

    #[test]
    fn erased_machine_keys_are_gone_and_a_file_picked_again_starts_afresh() {
        erased_machine_keys_start_afresh(true);
    }

    #[test]
    fn machine_keys_erased_while_the_application_runs_start_afresh_without_a_restart() {
        erased_machine_keys_start_afresh(false);
    }

    fn erased_machine_keys_start_afresh(restarted: bool) {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let file = key_file_in(dir.path(), "id_work");
        let first = drover_under(dir.path(), &lock);
        first.key_create(None, false).unwrap();
        first.key_add(dir.path(), &file, None).unwrap();
        lock.erase();
        if restarted {
            lock.restart();
        }

        let started = drover_under(dir.path(), &lock);
        assert_eq!(started.key_status().unwrap().state, KeyState::Unreadable);
        assert!(started.key_list().unwrap().is_empty());
        assert!(matches!(
            started.machine_key("id_work"),
            Err(CoreError::KeyUnknown)
        ));
        assert!(lock.holds("device-key"));

        started.key_add(dir.path(), &file, None).unwrap();
        assert!(!lock.holds("device-key") && lock.holds("machine-key/id_work-2"));
        assert_eq!(started.key_status().unwrap().state, KeyState::Missing);
        lock.restart();
        let later = drover_under(dir.path(), &lock);
        assert!(later.machine_key("id_work-2").is_ok());
    }

    #[test]
    fn a_key_that_did_not_reach_the_lock_asks_its_passphrase_again_after_the_approval() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        )
        .key_create(Some("correct horse"), false)
        .unwrap();
        let first = drover_under(dir.path(), &lock);
        first.key_unlock("correct horse").unwrap();
        assert!(!first.key_move_to_device_lock().unwrap().move_failed);
        lock.restart();
        lock.close();

        let started = drover_under(dir.path(), &lock);
        let closed = started.key_status().unwrap();
        assert_eq!(closed.state, KeyState::Locked);
        assert!(!closed.needs_passphrase);
        lock.lose("device-key");
        lock.open();
        let asked = started.key_unlock("").unwrap();
        assert_eq!(asked.state, KeyState::Locked);
        assert!(asked.needs_passphrase);
        let opened = started.key_unlock("correct horse").unwrap();
        assert_eq!(opened.state, KeyState::Ready);
        assert!(started.key_move_failed().unwrap().move_failed);
    }

    #[test]
    fn a_machine_key_refused_without_a_lock_leaves_the_erased_keys_as_they_are() {
        for restarted in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let lock = crate::fake_lock::FakeLock::default();
            let file = key_file_in(dir.path(), "id_work");
            let first = drover_under(dir.path(), &lock);
            first.key_create(None, false).unwrap();
            first.key_add(dir.path(), &file, None).unwrap();
            lock.erase();
            lock.set_without_lock(true);
            if restarted {
                lock.restart();
            }

            let started = drover_under(dir.path(), &lock);
            assert!(matches!(
                started.key_add(dir.path(), &file, None),
                Err(CoreError::KeyStore(_))
            ));
            assert!(lock.holds("device-key") && lock.holds("machine-key/id_work"));
            assert_eq!(started.key_status().unwrap().state, KeyState::Unreadable);

            lock.restart();
            let later = drover_under(dir.path(), &lock);
            assert_eq!(later.key_status().unwrap().state, KeyState::Unreadable);
            assert!(matches!(
                later.key_create(None, true),
                Err(CoreError::PassphraseTooShort(_))
            ));
            let bare = later.key_status().unwrap();
            assert_eq!(bare.state, KeyState::Missing);
            assert!(bare.needs_passphrase);
            let created = later.key_create(Some("correct horse"), false).unwrap();
            assert_eq!(created.storage, "passphrase");
        }
    }

    #[test]
    fn a_picked_key_waits_in_one_slot_until_used_or_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = MemoryShelf::default();
        let drover = Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None))),
            ConfigStore::new(dir.path().join("config.json")),
        )
        .with_shelf(Box::new(shelf.clone()));
        let bytes = |name: &str| {
            crate::keys::Secret::new(std::fs::read(key_file_in(dir.path(), name)).unwrap())
        };

        assert!(matches!(
            drover.key_pick(crate::keys::Secret::new(b"not a key".to_vec()), "notes.txt"),
            Err(CoreError::KeyFileUnsupported)
        ));
        let first = drover.key_pick(bytes("id_first"), "id_first").unwrap();
        assert!(drover.key_preview(dir.path(), &first.path, None).is_ok());
        let second = drover.key_pick(bytes("id_second"), "id_second").unwrap();
        assert!(matches!(
            drover.key_preview(dir.path(), &first.path, None),
            Err(CoreError::KeyFileUnreadable)
        ));
        let previewed = drover.key_preview(dir.path(), &second.path, None).unwrap();
        assert!(drover.key_preview(dir.path(), &second.path, None).is_ok());

        let added = drover.key_add(dir.path(), &second.path, None).unwrap();
        assert_eq!(added.name, "id_second");
        assert_eq!(added.public_key, previewed.public_key);
        assert!(matches!(
            drover.key_preview(dir.path(), &second.path, None),
            Err(CoreError::KeyFileUnreadable)
        ));

        let third = drover.key_pick(bytes("id_third"), "id_third").unwrap();
        drover.key_pick_drop().unwrap();
        assert!(matches!(
            drover.key_add(dir.path(), &third.path, None),
            Err(CoreError::KeyFileUnreadable)
        ));
        let fourth = drover.key_pick(bytes("id_fourth"), "id_fourth").unwrap();
        assert!(matches!(
            drover.key_pick(crate::keys::Secret::new(Vec::new()), "empty"),
            Err(CoreError::KeyFileUnsupported)
        ));
        assert!(matches!(
            drover.key_preview(dir.path(), &fourth.path, None),
            Err(CoreError::KeyFileUnreadable)
        ));
    }

    #[test]
    fn nothing_returned_to_the_interface_holds_key_material() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let drover = drover_under(dir.path(), &lock);
        let file = key_file_in(dir.path(), "id_work");
        let secret = private_lines(dir.path(), "id_work");
        assert!(secret.len() > 2);
        let bytes = crate::keys::Secret::new(std::fs::read(&file).unwrap());

        let pick = drover
            .key_pick(bytes, "content://provider/id_work")
            .unwrap();
        let returned = [
            serde_json::to_string(&pick).unwrap(),
            serde_json::to_string(&drover.key_preview(dir.path(), &pick.path, None).unwrap())
                .unwrap(),
            serde_json::to_string(&drover.key_import(dir.path(), &pick.path, None, None, false))
                .unwrap(),
            serde_json::to_string(&drover.key_pick(
                crate::keys::Secret::new(std::fs::read(&file).unwrap()),
                "id_work",
            ))
            .unwrap(),
            serde_json::to_string(&drover.key_add(dir.path(), &file, None).unwrap()).unwrap(),
            serde_json::to_string(&drover.key_status().unwrap()).unwrap(),
            serde_json::to_string(&drover.key_list().unwrap()).unwrap(),
        ];
        for text in &returned {
            assert!(!text.contains("PRIVATE KEY"));
            assert!(!text.contains("content://"));
            for line in &secret {
                assert!(!text.contains(line.as_str()));
            }
        }
        assert!(returned[2].contains("ssh-ed25519 "));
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

    #[derive(Default, Clone)]
    struct Keychain(MemoryShelf);

    impl Keychain {
        fn held(&self) -> Vec<Vec<u8>> {
            self.0 .0.lock().unwrap().values().cloned().collect()
        }
    }

    impl KeyShelf for Keychain {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            self.0.load(name)
        }
        fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
            self.0.save(name, secret)
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.0.delete(name)
        }
        fn takes_secrets(&self) -> Option<bool> {
            Some(true)
        }
    }

    struct BrokenKeychain {
        inner: Keychain,
        loses_writes: bool,
    }

    impl KeyShelf for BrokenKeychain {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            self.inner.load(name)
        }
        fn save(&self, name: &str, _secret: &[u8]) -> Result<(), CoreError> {
            if self.loses_writes {
                return self.inner.save(name, b"damaged");
            }
            Err(CoreError::KeyStore("made-up failure".to_string()))
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.inner.delete(name)
        }
        fn takes_secrets(&self) -> Option<bool> {
            Some(true)
        }
    }

    const MISTYPED: &str = "mistyped password";

    fn password(typed: &str) -> Password {
        Password::new(typed.to_string()).unwrap()
    }

    fn opened_with(dir: &Path, shelf: impl KeyShelf + 'static) -> Drover {
        Drover::new(
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir, None))),
            ConfigStore::new(dir.join("config.json")),
        )
        .with_password_shelf(Box::new(shelf))
    }

    fn password_machine(stub: &StubMachine, typed: &str) -> NewMachine {
        NewMachine {
            sign_in: SignInMethod::Password,
            password: Some(password(typed)),
            ..machine_at("stub", stub.port, &stub.host_key)
        }
    }

    fn stored_test(machine: &Machine) -> MachineTest {
        MachineTest {
            host: machine.host.clone(),
            port: machine.port,
            user: machine.user.clone(),
            host_key: machine.host_key.clone(),
            key: String::new(),
            file: None,
            sign_in: SignInMethod::Password,
            password: None,
            machine_id: Some(machine.id.clone()),
        }
    }

    async fn signing_in(drover: &Drover, id: &str) -> &'static str {
        drover
            .connection(id)
            .await
            .map_or_else(|err| err.code(), |_| "signed_in")
    }

    async fn ten_at_once(drover: &Arc<Drover>, id: &str) -> Vec<&'static str> {
        let asked: Vec<_> = (0..10)
            .map(|_| {
                let (drover, id) = (drover.clone(), id.to_string());
                tokio::spawn(async move { signing_in(&drover, &id).await })
            })
            .collect();
        let mut answers = Vec::new();
        for one in asked {
            answers.push(one.await.unwrap());
        }
        answers
    }

    #[tokio::test]
    async fn a_password_is_kept_and_sent_once_for_every_request() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = Arc::new(opened_with(dir.path(), keychain.clone()));
        let mut new = password_machine(&stub, STUB_PASSWORD);
        new.key = "id_unknown".to_string();

        let machine = drover.machine_add(new).unwrap();

        assert!(machine.key.is_empty() && machine.sign_in == SignInMethod::Password);
        let stored = keychain.held();
        assert_eq!(stored.len(), 1);
        assert!(stored[0].ends_with(STUB_PASSWORD.as_bytes()));
        assert_eq!(ten_at_once(&drover, &machine.id).await, ["signed_in"; 10]);
        assert_eq!(stub.passwords_received(), 1);

        let restarted = opened_with(dir.path(), keychain);
        assert_eq!(signing_in(&restarted, &machine.id).await, "signed_in");
        assert_eq!(stub.passwords_received(), 2);
    }

    #[tokio::test]
    async fn a_saved_password_is_never_sent_to_a_machine_with_another_host_key() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let other = StubMachine::start().await;
        let drover = opened_with(dir.path(), Keychain::default());
        let mut new = password_machine(&stub, STUB_PASSWORD);
        new.host_key.clone_from(&other.host_key);
        let machine = drover.machine_add(new).unwrap();

        assert_eq!(signing_in(&drover, &machine.id).await, "host_key_changed");
        assert_eq!(stub.passwords_received(), 0);
    }

    #[tokio::test]
    async fn a_refused_password_is_forgotten_and_never_sent_again_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = Arc::new(opened_with(dir.path(), keychain.clone()));
        let machine = drover
            .machine_add(password_machine(&stub, MISTYPED))
            .unwrap();

        let answers = ten_at_once(&drover, &machine.id).await;

        assert_eq!(answers, ["password_refused"; 10]);
        assert_eq!(stub.passwords_received(), 1);
        assert!(keychain.held().is_empty());
        let restarted = opened_with(dir.path(), keychain);
        assert_eq!(signing_in(&restarted, &machine.id).await, "password_needed");
        drover.machine_reconnect(&machine.id).await.unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "password_needed");
        assert_eq!(stub.passwords_received(), 1);

        drover
            .machine_update(
                &machine.id,
                change_of(&machine, |change| {
                    change.password = Some(password(STUB_PASSWORD))
                }),
            )
            .await
            .unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
        assert_eq!(stub.passwords_received(), 2);
    }

    #[tokio::test]
    async fn two_sends_without_an_answer_stop_until_the_user_asks() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::HangsUpOnPassword).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        for _ in 0..4 {
            assert_eq!(signing_in(&drover, &machine.id).await, "unreachable");
        }

        assert_eq!(stub.passwords_received(), 2);
        assert_eq!(stub.connections(), 2);
        assert_eq!(keychain.held().len(), 1);
        drover.machine_reconnect(&machine.id).await.unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "unreachable");
        assert_eq!(stub.passwords_received(), 3);
    }

    #[tokio::test]
    async fn a_second_sign_in_step_stops_and_keeps_the_password() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::CodeAfterPassword).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        for _ in 0..3 {
            assert_eq!(
                signing_in(&drover, &machine.id).await,
                "password_second_step"
            );
        }

        assert_eq!(stub.passwords_received(), 1);
        assert_eq!(keychain.held().len(), 1);
    }

    #[tokio::test]
    async fn a_new_address_port_or_user_needs_the_password_typed_again() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), Keychain::default());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        let written = std::fs::read(dir.path().join("config.json")).unwrap();

        let changes: [fn(&mut MachineChange, &str); 3] = [
            |change, host_key| {
                change.host = "moved.example.test".to_string();
                change.host_key = Some(host_key.to_string());
            },
            |change, host_key| {
                change.port = 2222;
                change.host_key = Some(host_key.to_string());
            },
            |change, _| change.user = "other".to_string(),
        ];
        for change in changes {
            let refused = drover
                .machine_update(
                    &machine.id,
                    change_of(&machine, |wanted| change(wanted, &stub.host_key)),
                )
                .await;
            assert!(matches!(refused, Err(CoreError::PasswordNeeded)));
        }
        assert_eq!(
            std::fs::read(dir.path().join("config.json")).unwrap(),
            written
        );

        let renamed = drover
            .machine_update(
                &machine.id,
                change_of(&machine, |change| {
                    change.label = "renamed".to_string();
                    change.sign_in = None;
                }),
            )
            .await
            .unwrap();
        assert_eq!(renamed.sign_in, SignInMethod::Password);
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
    }

    #[tokio::test]
    async fn the_stored_password_is_tried_only_on_the_machine_it_was_saved_for() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let other = StubMachine::start().await;
        let drover = opened_with(dir.path(), Keychain::default());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        let changes: [fn(&mut MachineTest); 5] = [
            |test| test.host = "localhost".to_string(),
            |test| test.port = 2222,
            |test| test.user = "other".to_string(),
            |test| test.machine_id = None,
            |test| test.host_key.clear(),
        ];
        for (number, change) in changes.into_iter().enumerate() {
            let mut test = stored_test(&machine);
            change(&mut test);
            let refused = drover.machine_test(dir.path(), test).await;
            assert!(refused.is_err(), "{number}");
        }
        let mut test = stored_test(&machine);
        test.host_key.clone_from(&other.host_key);
        assert!(matches!(
            drover.machine_test(dir.path(), test).await,
            Err(CoreError::PasswordNeeded)
        ));
        assert_eq!(stub.passwords_received(), 0);

        drover
            .machine_test(dir.path(), stored_test(&machine))
            .await
            .unwrap();
        assert_eq!(stub.passwords_received(), 1);
    }

    #[tokio::test]
    async fn a_refused_test_forgets_the_stored_password_and_not_for_a_typed_one() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, MISTYPED))
            .unwrap();

        let mut typed = stored_test(&machine);
        typed.password = Some(password("another mistake"));
        assert!(matches!(
            drover.machine_test(dir.path(), typed).await,
            Err(CoreError::PasswordRefused)
        ));
        assert_eq!(keychain.held().len(), 1);

        assert!(matches!(
            drover.machine_test(dir.path(), stored_test(&machine)).await,
            Err(CoreError::PasswordRefused)
        ));
        assert!(keychain.held().is_empty());
        assert_eq!(signing_in(&drover, &machine.id).await, "password_refused");
        assert_eq!(stub.passwords_received(), 2);
    }

    #[tokio::test]
    async fn without_protected_storage_a_password_is_asked_at_each_opening() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = MemoryShelf::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), shelf.clone());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        assert!(!drover.key_status().unwrap().keeps_passwords);
        assert!(shelf.0.lock().unwrap().is_empty());
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
        let restarted = opened_with(dir.path(), shelf);
        assert_eq!(signing_in(&restarted, &machine.id).await, "password_needed");
        assert_eq!(stub.passwords_received(), 1);
        let kept = opened_with(dir.path(), Keychain::default());
        assert!(kept.key_status().unwrap().keeps_passwords);
    }

    #[tokio::test]
    async fn a_password_that_cannot_be_stored_saves_nothing() {
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        for loses_writes in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let keychain = Keychain::default();
            let drover = opened_with(
                dir.path(),
                BrokenKeychain {
                    inner: keychain.clone(),
                    loses_writes,
                },
            );

            let refused = drover.machine_add(password_machine(&stub, STUB_PASSWORD));

            assert!(matches!(refused, Err(CoreError::PasswordStore)));
            assert!(keychain.held().is_empty());
            assert!(drover.machines_list().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn a_password_is_erased_when_the_configuration_cannot_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        drover.machines_list().unwrap();
        std::fs::create_dir(dir.path().join("config.json.tmp")).unwrap();

        let refused = drover.machine_add(password_machine(&stub, STUB_PASSWORD));

        assert!(matches!(refused, Err(CoreError::Io(_))));
        assert!(keychain.held().is_empty());
    }

    #[tokio::test]
    async fn a_password_goes_with_its_machine_and_with_a_change_to_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let first = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        let second = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        drover.machine_remove(&first.id).await.unwrap();
        assert_eq!(keychain.held().len(), 1);
        let keyed = drover
            .machine_update(
                &second.id,
                change_of(&second, |change| change.sign_in = Some(SignInMethod::Key)),
            )
            .await
            .unwrap();
        assert!(keychain.held().is_empty());
        assert!(matches!(
            drover
                .machine_update(
                    &second.id,
                    change_of(&keyed, |change| {
                        change.sign_in = Some(SignInMethod::Password)
                    })
                )
                .await,
            Err(CoreError::PasswordNeeded)
        ));
    }

    #[tokio::test]
    async fn an_expired_password_is_told_apart_and_not_tried_again_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), Keychain::default());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        stub.expire_password();

        for _ in 0..3 {
            assert!(matches!(
                drover.sessions_list(&machine.id).await,
                Err(CoreError::PasswordExpired)
            ));
        }

        assert_eq!(stub.passwords_received(), 1);
        assert_eq!(stub.commands(), 1);
    }

    #[tokio::test]
    async fn an_accepted_new_host_key_gets_no_password_until_it_is_typed_again() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let former = StubMachine::start().await;
        let drover = opened_with(dir.path(), keychain.clone());
        let mut new = password_machine(&stub, STUB_PASSWORD);
        new.host_key.clone_from(&former.host_key);
        let machine = drover.machine_add(new).unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "host_key_changed");
        drover
            .machine_trust_host_key(&machine.id, &machine.host_key)
            .await
            .unwrap();
        assert_eq!(keychain.held().len(), 1);

        let trusted = drover
            .machine_trust_host_key(&machine.id, &stub.host_key)
            .await
            .unwrap();

        assert!(keychain.held().is_empty());
        assert_eq!(signing_in(&drover, &machine.id).await, "password_needed");
        let restarted = opened_with(dir.path(), keychain);
        assert_eq!(signing_in(&restarted, &machine.id).await, "password_needed");
        assert!(matches!(
            drover.machine_test(dir.path(), stored_test(&trusted)).await,
            Err(CoreError::PasswordNeeded)
        ));
        assert_eq!(stub.passwords_received(), 0);

        drover
            .machine_update(
                &machine.id,
                change_of(&trusted, |change| {
                    change.password = Some(password(STUB_PASSWORD))
                }),
            )
            .await
            .unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
        assert_eq!(stub.passwords_received(), 1);
    }

    #[derive(Clone, Default)]
    struct WatchedKeychain {
        inner: Keychain,
        config: std::path::PathBuf,
        saved_beside: Arc<std::sync::Mutex<Vec<String>>>,
        closed: Arc<AtomicBool>,
        stuck: Arc<AtomicBool>,
        silent: Arc<AtomicBool>,
    }

    impl WatchedKeychain {
        fn answers(&self) -> Result<(), CoreError> {
            if self.silent.load(Ordering::SeqCst) {
                return Err(CoreError::KeyStore("made-up silence".to_string()));
            }
            Ok(())
        }

        fn beside(dir: &Path) -> Self {
            Self {
                config: dir.join("config.json"),
                ..Self::default()
            }
        }
    }

    impl KeyShelf for WatchedKeychain {
        fn load(&self, name: &str) -> Result<Option<crate::keys::Secret>, CoreError> {
            self.answers()?;
            let kept = self.inner.load(name)?;
            if kept.is_some() && self.closed.load(Ordering::SeqCst) {
                return Err(CoreError::KeyLocked);
            }
            Ok(kept)
        }
        fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
            let written = std::fs::read_to_string(&self.config).unwrap_or_default();
            self.saved_beside.lock().unwrap().push(written);
            self.answers()?;
            self.inner.save(name, secret)
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            if self.stuck.load(Ordering::SeqCst) {
                return Err(CoreError::KeyStore("made-up failure".to_string()));
            }
            self.answers()?;
            self.inner.delete(name)
        }
        fn takes_secrets(&self) -> Option<bool> {
            Some(!self.silent.load(Ordering::SeqCst))
        }
    }

    fn moved_to(machine: &Machine, stub: &StubMachine) -> MachineChange {
        change_of(machine, |change| {
            change.port = stub.port;
            change.host_key = Some(stub.host_key.clone());
            change.password = Some(password(STUB_PASSWORD));
        })
    }

    #[tokio::test]
    async fn a_new_target_is_written_before_its_password_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let other = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();

        drover
            .machine_update(&machine.id, moved_to(&machine, &other))
            .await
            .unwrap();

        let beside = keychain.saved_beside.lock().unwrap().clone();
        assert_eq!(beside.len(), 2);
        assert!(beside[1].contains(&other.port.to_string()));
        assert!(!beside[1].contains(&stub.port.to_string()));
    }

    #[tokio::test]
    async fn a_keychain_that_closes_while_storing_keeps_no_password() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let other = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        keychain.closed.store(true, Ordering::SeqCst);

        let refused = drover.machine_add(password_machine(&stub, STUB_PASSWORD));

        assert!(matches!(refused, Err(CoreError::KeyLocked)));
        assert!(keychain.inner.held().is_empty());
        assert!(drover.machines_list().unwrap().is_empty());

        keychain.closed.store(false, Ordering::SeqCst);
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        keychain.closed.store(true, Ordering::SeqCst);

        let refused = drover
            .machine_update(&machine.id, moved_to(&machine, &other))
            .await;

        assert!(matches!(refused, Err(CoreError::KeyLocked)));
        assert!(keychain.inner.held().is_empty());
        assert_eq!(drover.machines_list().unwrap()[0].port, other.port);

        keychain.closed.store(false, Ordering::SeqCst);
        drover
            .machine_update(&machine.id, moved_to(&machine, &other))
            .await
            .unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
        assert_eq!(other.passwords_received(), 1);
        assert_eq!(stub.passwords_received(), 0);
    }

    #[tokio::test]
    async fn a_password_that_cannot_be_erased_leaves_its_machine_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let first = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        let second = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        let to_a_key = || change_of(&second, |change| change.sign_in = Some(SignInMethod::Key));
        keychain.stuck.store(true, Ordering::SeqCst);

        assert!(matches!(
            drover.machine_remove(&first.id).await,
            Err(CoreError::PasswordStore)
        ));
        assert!(matches!(
            drover.machine_update(&second.id, to_a_key()).await,
            Err(CoreError::PasswordStore)
        ));
        let listed = drover.machines_list().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[1].sign_in, SignInMethod::Password);

        keychain.stuck.store(false, Ordering::SeqCst);
        drover.machine_remove(&first.id).await.unwrap();
        drover.machine_update(&second.id, to_a_key()).await.unwrap();
        assert!(keychain.inner.held().is_empty());
    }

    #[tokio::test]
    async fn a_refused_password_that_cannot_be_erased_is_never_sent_again() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, MISTYPED))
            .unwrap();
        keychain.stuck.store(true, Ordering::SeqCst);

        assert_eq!(signing_in(&drover, &machine.id).await, "password_store");
        drover.machine_reconnect(&machine.id).await.unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "password_needed");
        drover.reset_connections().await;
        assert_eq!(signing_in(&drover, &machine.id).await, "password_needed");
        let restarted = opened_with(dir.path(), keychain.clone());
        assert_eq!(signing_in(&restarted, &machine.id).await, "password_needed");
        assert!(matches!(
            restarted
                .machine_test(dir.path(), stored_test(&machine))
                .await,
            Err(CoreError::PasswordNeeded)
        ));
        assert_eq!(stub.passwords_received(), 1);

        restarted
            .machine_update(
                &machine.id,
                change_of(&machine, |change| {
                    change.password = Some(password(STUB_PASSWORD))
                }),
            )
            .await
            .unwrap();
        assert_eq!(signing_in(&restarted, &machine.id).await, "signed_in");
        let later = opened_with(dir.path(), keychain);
        assert_eq!(signing_in(&later, &machine.id).await, "signed_in");
    }

    #[tokio::test]
    async fn a_password_typed_before_a_first_host_key_is_kept_when_that_key_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = Keychain::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let new = password_machine(&stub, STUB_PASSWORD);
        let machine = Machine {
            host: new.host,
            port: new.port,
            user: new.user,
            sign_in: SignInMethod::Password,
            local: false,
            ..Machine::on_this_computer("stub".to_string())
        };
        ConfigStore::new(dir.path().join("config.json"))
            .add(machine.clone())
            .unwrap();
        let drover = opened_with(dir.path(), keychain.clone());

        drover
            .machine_update(
                &machine.id,
                change_of(&machine, |change| {
                    change.password = Some(password(STUB_PASSWORD))
                }),
            )
            .await
            .unwrap();
        drover
            .machine_trust_host_key(&machine.id, &stub.host_key)
            .await
            .unwrap();

        assert_eq!(keychain.held().len(), 1);
        assert_eq!(signing_in(&drover, &machine.id).await, "signed_in");
        let reopened = opened_with(dir.path(), keychain);
        assert_eq!(signing_in(&reopened, &machine.id).await, "signed_in");
        assert_eq!(stub.passwords_received(), 2);
    }

    #[tokio::test]
    async fn a_password_left_by_a_silent_keychain_never_follows_a_moved_machine() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let other = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), keychain.clone());
        let machine = drover
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        keychain.silent.store(true, Ordering::SeqCst);
        drover
            .machine_update(&machine.id, moved_to(&machine, &other))
            .await
            .unwrap();
        keychain.silent.store(false, Ordering::SeqCst);

        let reopened = opened_with(dir.path(), keychain.clone());

        assert_eq!(signing_in(&reopened, &machine.id).await, "password_needed");
        assert_eq!(other.passwords_received(), 0);
        assert!(keychain.inner.held().is_empty());
    }

    #[tokio::test]
    async fn a_password_left_by_a_silent_keychain_never_follows_a_new_host_key() {
        let dir = tempfile::tempdir().unwrap();
        let keychain = WatchedKeychain::beside(dir.path());
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let former = StubMachine::start().await;
        let drover = opened_with(dir.path(), keychain.clone());
        let mut new = password_machine(&stub, STUB_PASSWORD);
        new.host_key.clone_from(&former.host_key);
        let machine = drover.machine_add(new).unwrap();
        keychain.silent.store(true, Ordering::SeqCst);
        drover
            .machine_trust_host_key(&machine.id, &stub.host_key)
            .await
            .unwrap();
        keychain.silent.store(false, Ordering::SeqCst);

        let reopened = opened_with(dir.path(), keychain.clone());

        assert_eq!(signing_in(&reopened, &machine.id).await, "password_needed");
        assert_eq!(stub.passwords_received(), 0);
        assert!(keychain.inner.held().is_empty());
    }

    fn edit_the_only_machine(dir: &Path, port: Option<u16>) {
        let path = dir.join("config.json");
        let mut written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entry = written["machines"][0].as_object_mut().unwrap();
        entry.remove("hostKey").unwrap();
        if let Some(port) = port {
            entry.insert("port".to_string(), port.into());
        }
        std::fs::write(&path, written.to_string()).unwrap();
    }

    #[tokio::test]
    async fn a_stored_password_does_not_follow_a_host_key_removed_by_hand() {
        for (moved, silent) in [(true, false), (true, true), (false, false), (false, true)] {
            let dir = tempfile::tempdir().unwrap();
            let keychain = WatchedKeychain::beside(dir.path());
            let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
            let other = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
            let machine = opened_with(dir.path(), keychain.clone())
                .machine_add(password_machine(&stub, STUB_PASSWORD))
                .unwrap();
            let now = if moved { &other } else { &stub };
            edit_the_only_machine(dir.path(), moved.then_some(other.port));
            let drover = opened_with(dir.path(), keychain.clone());
            keychain.silent.store(silent, Ordering::SeqCst);
            drover
                .machine_trust_host_key(&machine.id, &now.host_key)
                .await
                .unwrap();
            keychain.silent.store(false, Ordering::SeqCst);

            for opened in [drover, opened_with(dir.path(), keychain.clone())] {
                assert_eq!(
                    signing_in(&opened, &machine.id).await,
                    "password_needed",
                    "moved {moved}, silent {silent}"
                );
            }
            assert_eq!(now.passwords_received(), 0);
        }
    }

    #[tokio::test]
    async fn a_change_to_a_key_takes_the_refusal_mark_away() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), Keychain::default());
        let machine = drover
            .machine_add(password_machine(&stub, MISTYPED))
            .unwrap();
        let written = || std::fs::read_to_string(dir.path().join("config.json")).unwrap();
        assert_eq!(signing_in(&drover, &machine.id).await, "password_refused");
        assert!(written().contains("passwordRefused"));

        drover
            .machine_update(
                &machine.id,
                change_of(&machine, |change| change.sign_in = Some(SignInMethod::Key)),
            )
            .await
            .unwrap();

        assert!(!written().contains("passwordRefused"));
        assert!(!written().contains("signIn"));
    }

    #[tokio::test]
    async fn a_key_machine_that_says_a_password_expired_is_not_read_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start().await;
        let (drover, _) = plain_drover(dir.path());
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        stub.expire_password();

        for _ in 0..2 {
            assert!(matches!(
                drover.sessions_list(&machine.id).await,
                Err(CoreError::RemoteCommand(_))
            ));
        }

        assert_eq!(stub.commands(), 2);
    }

    #[tokio::test]
    async fn one_approval_opens_the_stored_passwords() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let under =
            || drover_under(dir.path(), &lock).with_password_shelf(lock.password_shelf(dir.path()));
        let machine = under()
            .machine_add(password_machine(&stub, STUB_PASSWORD))
            .unwrap();
        assert!(lock.holds(&format!("machine-password/{}", machine.id)));

        lock.close();
        let started = under();
        let locked = started.key_status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(!locked.needs_passphrase && locked.keeps_passwords);
        assert_eq!(started.key_unlock("").unwrap().state, KeyState::Locked);
        assert_eq!(signing_in(&started, &machine.id).await, "key_locked");

        lock.open();
        assert_eq!(started.key_unlock("").unwrap().state, KeyState::Missing);
        lock.close();
        assert_eq!(signing_in(&started, &machine.id).await, "signed_in");

        lock.open();
        lock.erase();
        lock.restart();
        lock.set_without_lock(true);
        let unlocked_phone = under();
        assert!(!unlocked_phone.key_status().unwrap().keeps_passwords);
        assert_eq!(
            signing_in(&unlocked_phone, &machine.id).await,
            "password_needed"
        );
    }

    #[tokio::test]
    async fn nothing_returned_or_written_holds_a_password() {
        let dir = tempfile::tempdir().unwrap();
        let stub = StubMachine::start_signing_in(SignIn::PasswordMethod).await;
        let drover = opened_with(dir.path(), Keychain::default());
        let typed = serde_json::json!({
            "label": "stub",
            "host": "127.0.0.1",
            "port": stub.port,
            "user": "dev",
            "hostKey": stub.host_key,
            "signIn": "password",
            "password": MISTYPED,
        });
        let new: NewMachine = serde_json::from_value(typed).unwrap();
        let described = format!("{new:?}");
        let machine = drover.machine_add(new).unwrap();
        let refused = drover.connection(&machine.id).await.err().unwrap();
        drover.machine_reconnect(&machine.id).await.unwrap();
        let needed = drover.connection(&machine.id).await.err().unwrap();
        let change = change_of(&machine, |change| {
            change.password = Some(password(MISTYPED))
        });
        let mut returned = vec![
            described,
            format!("{change:?}"),
            serde_json::to_string(&machine).unwrap(),
            serde_json::to_string(&drover.machine_update(&machine.id, change).await.unwrap())
                .unwrap(),
            std::fs::read_to_string(dir.path().join("config.json")).unwrap(),
            serde_json::to_string(&drover.machines_list().unwrap()).unwrap(),
            serde_json::to_string(&drover.key_status().unwrap()).unwrap(),
        ];
        for err in [refused, needed] {
            returned.push(format!("{err} {err:?}"));
            returned.push(serde_json::to_string(&err).unwrap());
        }
        for text in &returned {
            assert!(!text.contains(MISTYPED), "{text}");
        }
        assert!(returned[2].contains(r#""signIn":"password""#));
    }

    fn holding(name: &str, rank: &str) -> String {
        format!("__drover_machine_account|default|/home/dev\n__drover_machine_name|{name}\n__drover_machine_rank|{rank}\n{LISTED}__drover_now|9\n")
    }

    fn label_of(drover: &Drover, id: &str) -> String {
        drover.config.get(id).unwrap().label
    }

    #[tokio::test]
    async fn a_listing_adopts_the_name_of_the_machine() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("Forge", "5"));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();

        let listing = drover.sessions_list(&machine.id).await.unwrap();

        assert!(listing.sharing.machines_changed);
        assert_eq!(label_of(&drover, &machine.id), "Forge");
        assert_eq!(drover.config.get(&machine.id).unwrap().host, "127.0.0.1");
        assert_eq!(stub.commands(), 1);
        assert!(!drover.shared_waits(&machine.id));
        let listing = drover.sessions_list(&machine.id).await.unwrap();
        assert!(!listing.sharing.machines_changed);
    }

    #[tokio::test]
    async fn a_machine_that_holds_nothing_is_given_its_name_and_place_after_the_listing() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("", ""));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();

        let listing = drover.sessions_list(&machine.id).await.unwrap();

        assert!(!listing.sharing.machines_changed);
        assert_eq!(stub.commands(), 1);
        assert_eq!(
            drover.shared_due().unwrap(),
            std::slice::from_ref(&machine.id)
        );
        stub.answer_with(&holding("stub", "1048576"));
        drover.shared_publish(&machine.id).await.unwrap();
        assert_eq!(stub.commands(), 2);
        assert!(drover.shared_due().unwrap().is_empty());
        drover.sessions_list(&machine.id).await.unwrap();
        assert!(!drover.shared_waits(&machine.id));
        assert_eq!(stub.commands(), 3);
    }

    #[tokio::test]
    async fn a_listing_answers_before_anything_waiting_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("stub", "5"));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        drover.sessions_list(&machine.id).await.unwrap();
        drover.machine_rename(&machine.id, "Forge").unwrap();

        drover.sessions_list(&machine.id).await.unwrap();

        assert_eq!(stub.commands(), 2);
        assert!(drover.shared_waits(&machine.id));
        stub.answer_with(&holding("Forge", "5"));
        drover.shared_publish(&machine.id).await.unwrap();
        assert_eq!(stub.commands(), 3);
        assert!(!drover.shared_waits(&machine.id));
    }

    #[tokio::test]
    async fn a_write_another_device_beat_reaches_the_interface_at_the_next_listing() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("stub", "5"));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        drover.sessions_list(&machine.id).await.unwrap();
        drover.machine_rename(&machine.id, "Ours").unwrap();

        stub.answer_with(&holding("Theirs", "5"));
        drover.shared_publish(&machine.id).await.unwrap();

        assert_eq!(label_of(&drover, &machine.id), "Theirs");
        assert!(drover.shared_due().unwrap().is_empty());
        let listing = drover.sessions_list(&machine.id).await.unwrap();
        assert!(listing.sharing.machines_changed);
        let listing = drover.sessions_list(&machine.id).await.unwrap();
        assert!(!listing.sharing.machines_changed);
    }

    #[tokio::test]
    async fn a_write_the_machine_does_not_confirm_is_tried_again_later() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("", ""));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        drover.sessions_list(&machine.id).await.unwrap();

        stub.answer_with("nothing it was asked for\n");
        assert!(matches!(
            drover.shared_publish(&machine.id).await,
            Err(CoreError::RemoteCommand(_))
        ));
        assert!(!drover.shared_waits(&machine.id));
    }

    #[tokio::test]
    async fn a_change_to_a_machine_that_is_off_is_kept_and_sent_when_it_answers() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, host_key) = plain_drover(dir.path());
        let machine = drover
            .machine_add(machine_at("off", closed_port().await, &host_key))
            .unwrap();

        drover.machine_rename(&machine.id, "Later").unwrap();

        assert!(drover.shared_publish(&machine.id).await.is_err());
        assert!(!drover.shared_waits(&machine.id));
        assert!(drover.sessions_list(&machine.id).await.is_err());
        assert_eq!(
            drover.shared_due().unwrap(),
            std::slice::from_ref(&machine.id)
        );
        assert_eq!(label_of(&drover, &machine.id), "Later");
    }

    #[tokio::test]
    async fn a_new_account_and_a_removal_forget_what_was_shared() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start().await;
        stub.answer_with(&holding("Forge", "5"));
        let machine = drover
            .machine_add(machine_at("stub", stub.port, &stub.host_key))
            .unwrap();
        drover.sessions_list(&machine.id).await.unwrap();
        let adopted = drover.config.get(&machine.id).unwrap();

        drover
            .machine_update(
                &machine.id,
                change_of(&adopted, |change| change.user = "other".to_string()),
            )
            .await
            .unwrap();

        assert!(drover.shared_due().unwrap().is_empty());
        stub.answer_with(&holding("", ""));
        drover.sessions_list(&machine.id).await.unwrap();
        let due = drover.shared.due(&drover.config, &machine.id).unwrap();
        let name = due.unwrap().name.unwrap();
        assert_eq!((name.value.as_str(), name.over), ("Forge", None));
        drover.machine_remove(&machine.id).await.unwrap();
        assert!(drover.shared_due().unwrap().is_empty());
        let kept = std::fs::read_to_string(dir.path().join("shared.json")).unwrap();
        assert!(!kept.contains(&machine.id));
    }

    #[tokio::test]
    async fn a_windows_machine_keeps_its_name_and_is_sent_nothing_for_it() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, _) = plain_drover(dir.path());
        let stub = StubMachine::start_windows().await;
        stub.answer_with(&holding("Forge", "5"));
        let machine = drover
            .machine_add(machine_at("desk", stub.port, &stub.host_key))
            .unwrap();

        let listing = drover.sessions_list(&machine.id).await.unwrap();

        assert!(!listing.sharing.machines_changed);
        assert_eq!(label_of(&drover, &machine.id), "desk");
        let sent = stub.commands();
        drover.machine_rename(&machine.id, "Desk").unwrap();
        assert!(drover.shared_due().unwrap().is_empty());
        drover.shared_publish(&machine.id).await.unwrap();
        assert_eq!(stub.commands(), sent);
    }

    fn said_by_an_engine(bodies: &[&str]) -> String {
        bodies
            .iter()
            .map(|body| format!("ok\n{body}//end\n"))
            .collect()
    }

    fn engine_of(version: &str) -> String {
        format!("drover-engine {version} contract 1 build 26100\n")
    }

    fn engine_names(name: &str, rank: &str) -> String {
        format!("__drover_machine_account|DESK|C:\\x\n__drover_machine_name|{name}\n__drover_machine_rank|{rank}\n")
    }

    fn engine_listing(version: &str, held: &str) -> String {
        let rows = format!("{held}//|drv_a_bash_1|0|5|1|||||C:\\work\n__drover_now|9\n");
        said_by_an_engine(&[&engine_of(version), &rows])
    }

    async fn windows_desk(dir: &std::path::Path) -> (Arc<Drover>, StubMachine, String) {
        let (mut drover, _) = plain_drover(dir);
        drover.carried = vec![windows_cli::SYSTEM];
        let stub = StubMachine::start_windows().await;
        let machine = drover
            .machine_add(machine_at("desk", stub.port, &stub.host_key))
            .unwrap();
        (Arc::new(drover), stub, machine.id)
    }

    #[tokio::test]
    async fn a_windows_engine_without_the_words_is_sent_none_and_is_shared_once_updated() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, stub, id) = windows_desk(dir.path()).await;
        stub.answer_in_turn(&["no probe line\n"]);
        stub.answer_with(&engine_listing("0.33.0", ""));

        let listing = drover.sessions_list(&id).await.unwrap();

        assert_eq!(listing.sessions.len(), 1);
        let sent = stub.commands();
        drover.machine_rename(&id, "Desk").unwrap();
        drover.shared_publish(&id).await.unwrap();
        assert!(drover.shared_due().unwrap().is_empty());
        assert_eq!(stub.commands(), sent);

        stub.answer_with(&engine_listing("0.34.0", &engine_names("Tower", "5")));
        drover.sessions_list(&id).await.unwrap();
        assert_eq!(label_of(&drover, &id), "Tower");
    }

    #[tokio::test]
    async fn a_windows_engine_is_read_at_a_listing_and_written_after_its_version_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, stub, id) = windows_desk(dir.path()).await;
        stub.answer_in_turn(&["no probe line\n"]);
        stub.answer_with(&engine_listing("0.34.0", &engine_names("Tower", "5")));

        drover.sessions_list(&id).await.unwrap();

        assert_eq!(label_of(&drover, &id), "Tower");
        let sent = stub.commands();
        drover.machine_rename(&id, "Forge").unwrap();
        stub.answer_in_turn(&[
            &said_by_an_engine(&[&engine_of("0.34.0")]),
            &said_by_an_engine(&[&engine_names("Forge", "5")]),
        ]);
        drover.shared_publish(&id).await.unwrap();
        assert_eq!(stub.commands(), sent + 2);
        assert!(drover.shared_due().unwrap().is_empty());
        assert_eq!(label_of(&drover, &id), "Forge");
    }

    #[tokio::test]
    async fn a_windows_machine_that_holds_nothing_is_given_its_name_and_place() {
        let dir = tempfile::tempdir().unwrap();
        let (drover, stub, id) = windows_desk(dir.path()).await;
        stub.answer_in_turn(&["no probe line\n"]);
        stub.answer_with(&engine_listing("0.34.0", &engine_names("", "")));

        drover.sessions_list(&id).await.unwrap();

        assert_eq!(drover.shared_due().unwrap(), std::slice::from_ref(&id));
        let sent = stub.commands();
        stub.answer_in_turn(&[
            &said_by_an_engine(&[&engine_of("0.34.0")]),
            &said_by_an_engine(&[&engine_names("desk", ""), &engine_names("desk", "1048576")]),
        ]);
        drover.shared_publish(&id).await.unwrap();
        assert_eq!(stub.commands(), sent + 2);
        assert!(drover.shared_due().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_click_replaces_a_windows_engine_that_cannot_share_and_never_by_an_older_one() {
        let cases = [
            ("0.29.0", "0.34.0", true),
            ("0.33.0", "0.34.0", true),
            ("0.34.0", "0.35.0", false),
            ("0.33.0", "0.33.0", false),
            ("0.33.0", "0.32.5", false),
        ];
        for (installed, offered, replaced) in cases {
            let dir = tempfile::tempdir().unwrap();
            let (drover, stub, id) = windows_desk(dir.path()).await;
            stub.answer_in_turn(&["no probe line\n"]);
            stub.answer_with(&said_by_an_engine(&[&engine_of(installed)]));
            let engine = BundledEngine {
                system: windows_cli::SYSTEM,
                version: offered,
                binary: b"MZ",
                sha256: "0000000000000000000000000000000000000000000000000000000000000000",
                console: &[],
            };

            let outcome = drover.engine_install_from(&id, &engine).await;

            assert_eq!(stub.commands() > 2, replaced, "{installed} {offered}");
            assert_eq!(outcome.is_ok(), !replaced, "{installed} {offered}");
        }
    }

    #[tokio::test]
    async fn a_listing_says_which_windows_engine_a_click_would_update_and_changes_nothing_else() {
        for (version, updatable) in [("0.29.0", true), ("0.33.0", true), ("0.34.0", false)] {
            let dir = tempfile::tempdir().unwrap();
            let (drover, stub, id) = windows_desk(dir.path()).await;
            stub.answer_in_turn(&["no probe line\n"]);
            stub.answer_with(&engine_listing(version, ""));

            let listing = drover.sessions_list(&id).await.unwrap();

            assert_eq!(listing.lacks_names, updatable, "{version}");
            assert!(!listing.outdated && listing.engine.is_none(), "{version}");
            assert_eq!(listing.sessions.len(), 1, "{version}");
            let said = serde_json::to_value(&listing).unwrap();
            assert_eq!(said["lacksNames"], updatable, "{version}");
        }
    }

    #[tokio::test]
    async fn a_change_an_engine_cannot_take_yet_is_kept() {
        let version = said_by_an_engine(&[&engine_of("0.34.0")]);
        let cases: [(&[&str], bool); 3] = [
            (&[&version, "no not_lowered\n//end\n"], true),
            (&[""], false),
            (&["no unsafe_runtime\n//end\n"], true),
        ];
        for (answers, fails) in cases {
            let dir = tempfile::tempdir().unwrap();
            let (drover, stub, id) = windows_desk(dir.path()).await;
            stub.answer_in_turn(&["no probe line\n"]);
            stub.answer_with(&engine_listing("0.34.0", &engine_names("desk", "5")));
            drover.sessions_list(&id).await.unwrap();
            drover.machine_rename(&id, "Forge").unwrap();

            stub.answer_in_turn(answers);
            let written = drover.shared_publish(&id).await;

            assert_eq!(written.is_err(), fails, "{answers:?}");
            assert!(!drover.shared_waits(&id));
            drover.shared.reachable_again(&id);
            assert!(drover.shared_waits(&id), "{answers:?}");
            assert_eq!(label_of(&drover, &id), "Forge");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn this_computer_is_read_and_written_without_a_connection() {
        use std::os::unix::fs::PermissionsExt;
        const LISTING: &str = "#!/bin/sh\n[ \"$1\" = ask ] || { echo 'drover-engine 0.29.0 contract 1'; exit 0; }\nwhile read -r line; do case \"$line\" in version) printf 'ok\\ndrover-engine 0.29.0 contract 1\\n//end\\n';; list) printf 'ok\\n__drover_now|9\\n//end\\n';; *) printf 'ok\\n//end\\n';; esac; done\n";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("drover-engine");
        std::fs::write(&file, LISTING).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
        let engine = LocalEngine::at(crate::local::LINUX, file, dir.path().join("images"))
            .keeping_the_names_of_an_account(dir.path(), "");
        let drover = plain_drover(dir.path()).0.with_local_engine(engine);
        let computer = drover.machine_add_local("This computer").unwrap();
        let folder = dir.path().join(".local/share/drover/machine");
        let kept = |kind: &str| std::fs::read_to_string(folder.join(format!("default.{kind}")));

        drover.sessions_list(&computer.id).await.unwrap();
        assert!(!folder.exists());
        drover.shared_publish(&computer.id).await.unwrap();
        assert_eq!(kept("rank").unwrap(), "1048576\n");
        assert!(kept("name").is_err());
        drover.machine_rename(&computer.id, "Desk").unwrap();
        drover.shared_publish(&computer.id).await.unwrap();
        assert_eq!(kept("name").unwrap(), "Desk\n");
        let mode = std::fs::metadata(folder.join("default.name")).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o600);
        std::fs::write(folder.join("default.name"), "Tower\n").unwrap();
        let listing = drover.sessions_list(&computer.id).await.unwrap();
        assert!(listing.sharing.machines_changed);
        assert_eq!(label_of(&drover, &computer.id), "Tower");
        std::fs::remove_file(folder.join("default.name")).unwrap();
        drover.sessions_list(&computer.id).await.unwrap();
        assert!(kept("name").is_err());
        drover.shared_publish(&computer.id).await.unwrap();
        assert_eq!(kept("name").unwrap(), "Tower\n");

        drover.machine_rename(&computer.id, "Ours").unwrap();
        std::fs::write(folder.join("default.name"), "Theirs\n").unwrap();
        drover.shared_publish(&computer.id).await.unwrap();
        assert_eq!(kept("name").unwrap(), "Theirs\n");
        assert_eq!(label_of(&drover, &computer.id), "Theirs");
    }

    #[tokio::test]
    async fn a_shared_file_that_cannot_be_used_fails_nothing_else() {
        for damaged in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let shared = dir.path().join("shared.json");
            if damaged {
                std::fs::write(&shared, "not json").unwrap();
                std::fs::create_dir_all(dir.path().join("shared.json.bak/held")).unwrap();
            } else {
                std::fs::create_dir(&shared).unwrap();
            }
            let (drover, _) = plain_drover(dir.path());
            let stub = StubMachine::start().await;
            stub.answer_with(&holding("Forge", "5"));
            assert!(drover.machines_list().unwrap().is_empty());
            let machine = drover
                .machine_add(machine_at("stub", stub.port, &stub.host_key))
                .unwrap();
            let other = drover
                .machine_add(machine_at("other", closed_port().await, &stub.host_key))
                .unwrap();

            let listing = drover.sessions_list(&machine.id).await.unwrap();

            assert_eq!(listing.sessions.len(), 1);
            assert!(listing.sharing.sharing_failure.is_some());
            assert!(!drover.shared_waits(&machine.id));
            drover.machine_rename(&machine.id, "Desk").unwrap();
            let order = [other.id.clone(), machine.id.clone()];
            drover.machines_order(&order).unwrap();
            let renamed = drover.config.get(&machine.id).unwrap();
            drover
                .machine_update(
                    &machine.id,
                    change_of(&renamed, |change| {
                        change.user = "other".to_string();
                        change.label = "Moved".to_string();
                    }),
                )
                .await
                .unwrap();
            drover.machine_remove(&other.id).await.unwrap();
            assert_eq!(label_of(&drover, &machine.id), "Moved");
            assert_eq!(drover.machines_list().unwrap().len(), 1);
        }
    }
}
