use crate::error::CoreError;
use crate::names::sh_quote;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey};
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

pub const MIN_PASSPHRASE: usize = 8;
const KEY_COMMENT: &str = "drover";
const PEM_START: &[u8] = b"-----BEGIN";
const UTF16_PEM_START: &[u8] = b"-\0-\0";

pub type Secret = Zeroizing<Vec<u8>>;

pub trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<Secret>, CoreError>;
    fn save(&self, secret: &[u8]) -> Result<(), CoreError>;
    fn delete(&self) -> Result<(), CoreError>;
    fn protects_at_rest(&self) -> bool;
    fn label(&self) -> &'static str;
    fn opens_with_device_lock(&self) -> bool {
        false
    }
    fn offers_device_lock(&self) -> bool {
        false
    }
    fn move_to_device_lock(&self, _secret: &[u8]) -> Result<(), CoreError> {
        Err(CoreError::KeyStore(
            "no storage under the lock of this device".to_string(),
        ))
    }
    fn forget_erased(&self) -> Result<(), CoreError> {
        Ok(())
    }
}

pub fn write_private(path: &Path, content: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let temporary = path.with_file_name(name);
    match std::fs::remove_file(&temporary) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)?;
    Ok(())
}

pub struct PassphraseFileStore {
    path: PathBuf,
}

impl PassphraseFileStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }
}

impl SecretStore for PassphraseFileStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        write_private(&self.path, secret)
    }

    fn delete(&self) -> Result<(), CoreError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    fn protects_at_rest(&self) -> bool {
        false
    }

    fn label(&self) -> &'static str {
        "passphrase"
    }
}

#[cfg(feature = "keyring-store")]
pub struct KeyringStore {
    service: String,
    account: String,
}

#[cfg(feature = "keyring-store")]
impl KeyringStore {
    pub fn new(service: &str, account: &str) -> Self {
        Self {
            service: service.to_string(),
            account: account.to_string(),
        }
    }

    fn on_plain_thread<T: Send + 'static>(
        &self,
        job: impl FnOnce(keyring::Entry) -> Result<T, keyring::Error> + Send + 'static,
    ) -> Result<T, CoreError> {
        let service = self.service.clone();
        let account = self.account.clone();
        std::thread::spawn(move || keyring::Entry::new(&service, &account).and_then(job))
            .join()
            .map_err(|_| CoreError::KeyStore("keyring thread failed".to_string()))?
            .map_err(|err| match err {
                keyring::Error::TooLong(..) => CoreError::KeyTooLarge,
                other => CoreError::KeyStore(other.to_string()),
            })
    }
}

#[cfg(feature = "keyring-store")]
impl SecretStore for KeyringStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        self.on_plain_thread(|entry| match entry.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(err),
        })
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        let secret = Zeroizing::new(secret.to_vec());
        self.on_plain_thread(move |entry| entry.set_secret(&secret))
    }

    fn delete(&self) -> Result<(), CoreError> {
        self.on_plain_thread(|entry| match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err),
        })
    }

    fn protects_at_rest(&self) -> bool {
        true
    }

    fn label(&self) -> &'static str {
        "keyring"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Storage {
    Keyring,
    Passphrase,
    Moving,
}

impl Storage {
    fn name(self) -> &'static str {
        match self {
            Storage::Keyring => "keyring",
            Storage::Passphrase => "passphrase",
            Storage::Moving => "moving",
        }
    }
}

pub struct SelectedStore {
    marker: PathBuf,
    file: PassphraseFileStore,
    keyring: Option<Box<dyn SecretStore>>,
    chosen: Mutex<Option<Storage>>,
    moved_in_this_run: AtomicBool,
}

impl SelectedStore {
    pub fn new(data_dir: &Path, keyring: Option<Box<dyn SecretStore>>) -> Self {
        Self {
            marker: data_dir.join("device_key.storage"),
            file: PassphraseFileStore::new(data_dir.join("device_key")),
            keyring,
            chosen: Mutex::new(None),
            moved_in_this_run: AtomicBool::new(false),
        }
    }

    fn recorded(&self) -> Result<Option<Storage>, CoreError> {
        match std::fs::read_to_string(&self.marker) {
            Ok(text) if text.trim() == Storage::Keyring.name() => Ok(Some(Storage::Keyring)),
            Ok(text) if text.trim() == Storage::Passphrase.name() => Ok(Some(Storage::Passphrase)),
            Ok(text) if text.trim() == Storage::Moving.name() => Ok(Some(Storage::Moving)),
            Ok(_) => Err(CoreError::KeyStore(
                "the record of where the device key is kept is unreadable".to_string(),
            )),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn record(&self, storage: Storage) -> Result<(), CoreError> {
        write_private(&self.marker, storage.name().as_bytes())
    }

    fn first_choice(&self) -> Result<Storage, CoreError> {
        if self.file.exists() {
            self.record(Storage::Passphrase)?;
            return Ok(Storage::Passphrase);
        }
        match self.keyring.as_ref().map(|keyring| keyring.load()) {
            Some(Ok(Some(_))) => {
                self.record(Storage::Keyring)?;
                Ok(Storage::Keyring)
            }
            Some(Ok(None)) | Some(Err(CoreError::KeysErased)) => Ok(Storage::Keyring),
            Some(Err(CoreError::KeyLocked)) => {
                self.record(Storage::Keyring)?;
                Ok(Storage::Keyring)
            }
            Some(Err(_)) | None => Ok(Storage::Passphrase),
        }
    }

    fn chosen(&self) -> Result<std::sync::MutexGuard<'_, Option<Storage>>, CoreError> {
        self.chosen
            .lock()
            .map_err(|_| CoreError::KeyStore("key storage state is unavailable".to_string()))
    }

    fn may_still_change(&self) -> bool {
        self.keyring
            .as_ref()
            .is_some_and(|keyring| keyring.opens_with_device_lock())
    }

    fn file_holds(&self, moved: &[u8]) -> bool {
        let kept = self.file.load().ok().flatten();
        let kept = kept.and_then(|kept| decode_stored(&kept).ok());
        let moved = decode_stored(moved).ok();
        matches!((kept, moved), (Some(kept), Some(moved)) if same_key(&kept, &moved))
    }

    fn back_to_the_file(&self) -> Result<Option<Storage>, CoreError> {
        self.record(Storage::Passphrase)?;
        Ok(Some(Storage::Passphrase))
    }

    fn end_of_the_move(&self) -> Result<Option<Storage>, CoreError> {
        if !self.file.exists() {
            self.record(Storage::Keyring)?;
            return Ok(Some(Storage::Keyring));
        }
        if self.moved_in_this_run.load(Ordering::SeqCst) {
            return Ok(Some(Storage::Passphrase));
        }
        let Some(keyring) = &self.keyring else {
            return Ok(Some(Storage::Passphrase));
        };
        match keyring.load() {
            Ok(Some(moved)) if self.file_holds(&moved) => {
                self.record(Storage::Keyring)?;
                self.file.delete()?;
                Ok(Some(Storage::Keyring))
            }
            Ok(Some(_)) => {
                keyring.delete()?;
                self.back_to_the_file()
            }
            Ok(None) | Err(CoreError::KeysErased) => self.back_to_the_file(),
            Err(CoreError::KeyLocked) => Ok(None),
            Err(_) => Ok(Some(Storage::Passphrase)),
        }
    }

    fn storage(&self) -> Result<Storage, CoreError> {
        let mut chosen = self.chosen()?;
        if let Some(storage) = *chosen {
            return Ok(storage);
        }
        let recorded = self.recorded()?;
        let settled = recorded.is_some() || !self.may_still_change();
        let storage = match recorded {
            Some(Storage::Keyring) if self.keyring.is_none() => {
                return Err(CoreError::KeyStore(
                    "the device key is kept in a system keychain that is not available here"
                        .to_string(),
                ))
            }
            Some(Storage::Moving) => match self.end_of_the_move()? {
                Some(storage) => storage,
                None => return Ok(Storage::Keyring),
            },
            Some(Storage::Keyring) if self.file.exists() && self.may_still_change() => {
                match self.end_of_the_move()? {
                    Some(storage) => storage,
                    None => return Ok(Storage::Keyring),
                }
            }
            Some(storage) => storage,
            None => self.first_choice()?,
        };
        if settled {
            *chosen = Some(storage);
        }
        Ok(storage)
    }

    fn keychain(&self) -> Result<&dyn SecretStore, CoreError> {
        self.keyring
            .as_deref()
            .ok_or_else(|| CoreError::KeyStore("no system keychain".to_string()))
    }
}

impl SecretStore for SelectedStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        match self.storage()? {
            Storage::Keyring => self.keychain()?.load(),
            Storage::Passphrase | Storage::Moving => self.file.load(),
        }
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        let storage = self.storage()?;
        match storage {
            Storage::Keyring => {
                self.keychain()?.save(secret)?;
                self.record(storage)
            }
            Storage::Passphrase | Storage::Moving => {
                if decode_stored(secret).is_ok_and(|key| !key.is_encrypted()) {
                    return Err(CoreError::KeyStore(
                        "a key without a passphrase is never written to a file".to_string(),
                    ));
                }
                if self.recorded()? == Some(Storage::Moving) {
                    self.keychain()?.delete()?;
                }
                self.record(Storage::Passphrase)?;
                self.moved_in_this_run.store(false, Ordering::SeqCst);
                self.file.save(secret)
            }
        }
    }

    fn delete(&self) -> Result<(), CoreError> {
        match self.storage()? {
            Storage::Keyring => self.keychain()?.delete(),
            Storage::Passphrase | Storage::Moving => self.file.delete(),
        }
    }

    fn protects_at_rest(&self) -> bool {
        matches!(self.storage(), Ok(Storage::Keyring))
    }

    fn label(&self) -> &'static str {
        self.storage().unwrap_or(Storage::Passphrase).name()
    }

    fn opens_with_device_lock(&self) -> bool {
        matches!(self.storage(), Ok(Storage::Keyring)) && self.may_still_change()
    }

    fn offers_device_lock(&self) -> bool {
        matches!(self.storage(), Ok(Storage::Passphrase))
            && !self.moved_in_this_run.load(Ordering::SeqCst)
            && self
                .keyring
                .as_ref()
                .is_some_and(|keyring| keyring.offers_device_lock())
    }

    fn move_to_device_lock(&self, secret: &[u8]) -> Result<(), CoreError> {
        if !self.offers_device_lock() {
            return Err(CoreError::KeyStore(
                "no storage under the lock of this device".to_string(),
            ));
        }
        let keyring = self.keychain()?;
        let holds_another_key = keyring
            .load()?
            .is_some_and(|held| decode_stored(&held).is_ok() && !self.file_holds(&held));
        if holds_another_key {
            return Err(CoreError::KeyStore(
                "the storage under the lock of this device holds another key".to_string(),
            ));
        }
        keyring.save(secret)?;
        let kept = keyring
            .load()
            .ok()
            .flatten()
            .is_some_and(|stored| stored.as_slice() == secret);
        let recorded = if kept {
            self.record(Storage::Moving)
        } else {
            Err(CoreError::KeyStore(
                "the key was not stored as written".to_string(),
            ))
        };
        if let Err(err) = recorded {
            keyring.delete()?;
            return Err(err);
        }
        self.moved_in_this_run.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn forget_erased(&self) -> Result<(), CoreError> {
        if let Some(keyring) = &self.keyring {
            keyring.forget_erased()?;
        }
        match std::fs::remove_file(&self.marker) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        *self.chosen()? = None;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyState {
    Missing,
    Locked,
    Unreadable,
    Ready,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub state: KeyState,
    pub public_key: Option<String>,
    pub needs_passphrase: bool,
    pub storage: &'static str,
    pub install_command: Option<String>,
    pub can_import: bool,
    pub device_lock: bool,
    pub moves_to_device_lock: bool,
    pub move_failed: bool,
    pub keeps_passwords: bool,
    pub system: &'static str,
}

const SYSTEM: &str = if cfg!(target_os = "android") {
    "android"
} else if cfg!(target_os = "ios") {
    "ios"
} else {
    "desktop"
};

pub fn install_command(public_key: &str) -> String {
    format!(
        "mkdir -p ~/.ssh && chmod 700 ~/.ssh && printf '\\n%s\\n' {} >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && echo \"Drover: key added for $(id -un)\"",
        sh_quote(public_key)
    )
}

pub(crate) fn decode_stored(secret: &[u8]) -> Result<PrivateKey, CoreError> {
    if secret.starts_with(PEM_START) {
        return Ok(PrivateKey::from_openssh(secret)?);
    }
    if secret.starts_with(UTF16_PEM_START) {
        let units: Zeroizing<Vec<u16>> = Zeroizing::new(
            secret
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect(),
        );
        let text = Zeroizing::new(
            String::from_utf16(&units)
                .map_err(|_| CoreError::KeyStore("unreadable stored key".to_string()))?,
        );
        return Ok(PrivateKey::from_openssh(text.as_bytes())?);
    }
    Ok(PrivateKey::from_bytes(secret)?)
}

#[cfg(windows)]
pub(crate) fn encode_unprotected(key: &PrivateKey) -> Result<Secret, CoreError> {
    Ok(Zeroizing::new(key.to_bytes()?.to_vec()))
}

#[cfg(not(windows))]
pub(crate) fn encode_unprotected(key: &PrivateKey) -> Result<Secret, CoreError> {
    let text = key.to_openssh(LineEnding::LF)?;
    Ok(Zeroizing::new(text.as_bytes().to_vec()))
}

fn same_key(one: &PrivateKey, other: &PrivateKey) -> bool {
    one.public_key().key_data() == other.public_key().key_data()
}

pub struct DeviceKeyVault {
    store: Box<dyn SecretStore>,
    unlocked: Mutex<Option<Arc<PrivateKey>>>,
    move_failed: AtomicBool,
}

fn public_line(key: &PrivateKey) -> Result<String, CoreError> {
    Ok(key.public_key().to_openssh()?)
}

impl DeviceKeyVault {
    pub fn new(store: Box<dyn SecretStore>) -> Self {
        Self {
            store,
            unlocked: Mutex::new(None),
            move_failed: AtomicBool::new(false),
        }
    }

    pub(crate) fn protects_at_rest(&self) -> bool {
        self.store.protects_at_rest()
    }

    fn cached(&self) -> Option<Arc<PrivateKey>> {
        self.unlocked.lock().ok().and_then(|guard| guard.clone())
    }

    fn remember(&self, key: PrivateKey) -> Arc<PrivateKey> {
        let key = Arc::new(key);
        if let Ok(mut guard) = self.unlocked.lock() {
            *guard = Some(key.clone());
        }
        key
    }

    fn describe(&self, state: KeyState, key: Option<&PrivateKey>) -> Result<KeyStatus, CoreError> {
        let public_key = key.map(public_line).transpose()?;
        Ok(KeyStatus {
            state,
            install_command: public_key.as_deref().map(install_command),
            public_key,
            can_import: !cfg!(target_os = "ios")
                && (!cfg!(target_os = "android") || self.store.opens_with_device_lock()),
            device_lock: self.store.opens_with_device_lock(),
            moves_to_device_lock: self.store.offers_device_lock(),
            move_failed: self.move_failed.load(Ordering::SeqCst),
            keeps_passwords: false,
            needs_passphrase: !self.store.protects_at_rest(),
            storage: self.store.label(),
            system: SYSTEM,
        })
    }

    pub fn status(&self) -> Result<KeyStatus, CoreError> {
        if let Some(key) = self.cached() {
            return self.describe(KeyState::Ready, Some(&key));
        }
        let stored = match self.store.load() {
            Err(CoreError::KeyLocked) => return self.describe(KeyState::Locked, None),
            Err(CoreError::KeysErased) => return self.describe(KeyState::Unreadable, None),
            loaded => loaded?,
        };
        match stored {
            None => self.describe(KeyState::Missing, None),
            Some(secret) => match decode_stored(&secret) {
                Err(_) => self.describe(KeyState::Unreadable, None),
                Ok(_) if !self.store.protects_at_rest() => self.describe(KeyState::Locked, None),
                Ok(key) => {
                    let key = self.remember(key);
                    self.describe(KeyState::Ready, Some(&key))
                }
            },
        }
    }

    fn refuse_a_stored_key(&self, replace_unreadable: bool) -> Result<(), CoreError> {
        match self.store.load() {
            Err(CoreError::KeysErased) if replace_unreadable => self.store.forget_erased(),
            Err(CoreError::KeysErased) => Err(CoreError::KeyExists),
            Err(err) => Err(err),
            Ok(None) => Ok(()),
            Ok(Some(secret)) if replace_unreadable && decode_stored(&secret).is_err() => Ok(()),
            Ok(Some(_)) => Err(CoreError::KeyExists),
        }
    }

    fn forget_an_erased_store(&self) -> Result<(), CoreError> {
        match self.store.load() {
            Err(CoreError::KeysErased) => self.store.forget_erased(),
            _ => Ok(()),
        }
    }

    pub fn note_a_failed_move(&self) {
        self.move_failed.store(true, Ordering::SeqCst);
    }

    pub fn move_to_device_lock(&self) -> Result<KeyStatus, CoreError> {
        let key = self.cached().ok_or(CoreError::KeyLocked)?;
        if self.store.offers_device_lock() {
            let moved =
                encode_unprotected(&key).and_then(|secret| self.store.move_to_device_lock(&secret));
            let refused = matches!(moved, Err(CoreError::KeyLocked));
            self.move_failed
                .store(moved.is_err() && !refused, Ordering::SeqCst);
            moved?;
        }
        self.describe(KeyState::Ready, Some(&key))
    }

    pub fn create(
        &self,
        passphrase: Option<&str>,
        replace_unreadable: bool,
    ) -> Result<KeyStatus, CoreError> {
        self.refuse_a_stored_key(replace_unreadable)?;
        let mut rng = rand::rng();
        let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519)?;
        key.set_comment(KEY_COMMENT);
        self.persist(&key, passphrase)?;
        let key = self.remember(key);
        self.describe(KeyState::Ready, Some(&key))
    }

    pub fn import(
        &self,
        key: PrivateKey,
        passphrase: Option<&str>,
        replace: bool,
    ) -> Result<KeyStatus, CoreError> {
        if replace {
            self.forget_an_erased_store()?;
        } else {
            self.refuse_a_stored_key(false)?;
        }
        self.persist(&key, passphrase)?;
        let key = self.remember(key);
        self.describe(KeyState::Ready, Some(&key))
    }

    fn encode(&self, key: &PrivateKey, passphrase: Option<&str>) -> Result<Secret, CoreError> {
        if self.store.protects_at_rest() {
            return encode_unprotected(key);
        }
        let passphrase = passphrase.unwrap_or_default();
        if passphrase.chars().count() < MIN_PASSPHRASE {
            return Err(CoreError::PassphraseTooShort(MIN_PASSPHRASE));
        }
        let encrypted = key
            .encrypt(&mut rand::rng(), passphrase)?
            .to_openssh(LineEnding::LF)?;
        Ok(Zeroizing::new(encrypted.as_bytes().to_vec()))
    }

    fn persist(&self, key: &PrivateKey, passphrase: Option<&str>) -> Result<(), CoreError> {
        let secret = self.encode(key, passphrase)?;
        let previous = self.store.load()?;
        let saved = self.store.save(&secret);
        if saved.is_ok() && self.holds_or_is_locked(key) {
            return Ok(());
        }
        let rolled_back = self.roll_back(previous);
        saved?;
        rolled_back?;
        Err(CoreError::KeyStore(
            "the key was not stored as written".to_string(),
        ))
    }

    fn holds_or_is_locked(&self, key: &PrivateKey) -> bool {
        match self.store.load() {
            Err(CoreError::KeyLocked) => true,
            loaded => loaded
                .ok()
                .flatten()
                .and_then(|stored| decode_stored(&stored).ok())
                .is_some_and(|stored| same_key(&stored, key)),
        }
    }

    fn roll_back(&self, previous: Option<Secret>) -> Result<(), CoreError> {
        match previous {
            Some(previous) => self.store.save(&previous),
            None => self.store.delete(),
        }
    }

    pub fn unlock(&self, passphrase: &str) -> Result<KeyStatus, CoreError> {
        let secret = self.store.load()?.ok_or(CoreError::KeyMissing)?;
        let stored = decode_stored(&secret)?;
        let key = if stored.is_encrypted() {
            stored
                .decrypt(passphrase)
                .map_err(|_| CoreError::BadPassphrase)?
        } else {
            stored
        };
        let key = self.remember(key);
        self.describe(KeyState::Ready, Some(&key))
    }

    pub fn private_key(&self) -> Result<Arc<PrivateKey>, CoreError> {
        if let Some(key) = self.cached() {
            return Ok(key);
        }
        match self.status()?.state {
            KeyState::Missing => Err(CoreError::KeyMissing),
            KeyState::Locked => Err(CoreError::KeyLocked),
            KeyState::Unreadable => Err(CoreError::KeyStore(
                "the stored key is unreadable".to_string(),
            )),
            KeyState::Ready => self.cached().ok_or(CoreError::KeyLocked),
        }
    }
}

pub fn fingerprint_of(public_key: &russh::keys::PublicKey) -> String {
    public_key.fingerprint(HashAlg::Sha256).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MemoryStore {
        value: Mutex<Option<Vec<u8>>>,
        protects: bool,
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            Ok(self.value.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = Some(secret.to_vec());
            Ok(())
        }
        fn delete(&self) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = None;
            Ok(())
        }
        fn protects_at_rest(&self) -> bool {
            self.protects
        }
        fn label(&self) -> &'static str {
            "memory"
        }
    }

    #[test]
    fn the_status_names_the_system_it_runs_on() {
        let vault = DeviceKeyVault::new(Box::new(MemoryStore {
            value: Mutex::new(None),
            protects: true,
        }));
        let status = serde_json::to_value(vault.status().unwrap()).unwrap();
        assert_eq!(status["system"], "desktop");
    }

    #[test]
    fn passphrase_file_never_holds_a_clear_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device_key");
        let vault = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(path.clone())));
        assert_eq!(vault.status().unwrap().state, KeyState::Missing);
        assert!(matches!(
            vault.create(Some("short"), false),
            Err(CoreError::PassphraseTooShort(_))
        ));
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::PassphraseTooShort(_))
        ));
        let created = vault.create(Some("correct horse"), false).unwrap();
        assert!(created.public_key.unwrap().starts_with("ssh-ed25519 "));

        let on_disk = std::fs::read_to_string(&path).unwrap();
        let stored = PrivateKey::from_openssh(on_disk.as_bytes()).unwrap();
        assert!(stored.is_encrypted());

        let reopened = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(path)));
        assert_eq!(reopened.status().unwrap().state, KeyState::Locked);
        assert!(matches!(reopened.private_key(), Err(CoreError::KeyLocked)));
        assert!(matches!(
            reopened.unlock("wrong passphrase"),
            Err(CoreError::BadPassphrase)
        ));
        assert_eq!(
            reopened.unlock("correct horse").unwrap().state,
            KeyState::Ready
        );
        assert!(reopened.private_key().is_ok());
        assert!(matches!(
            reopened.create(Some("another one"), false),
            Err(CoreError::KeyExists)
        ));
    }

    struct Keychain {
        value: Arc<Mutex<Option<Vec<u8>>>>,
        failing: Arc<std::sync::atomic::AtomicBool>,
    }

    impl SecretStore for Keychain {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::KeyStore("keychain not answering".to_string()));
            }
            Ok(self.value.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
            if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::KeyStore("keychain not answering".to_string()));
            }
            *self.value.lock().unwrap() = Some(secret.to_vec());
            Ok(())
        }
        fn delete(&self) -> Result<(), CoreError> {
            if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::KeyStore("keychain not answering".to_string()));
            }
            *self.value.lock().unwrap() = None;
            Ok(())
        }
        fn protects_at_rest(&self) -> bool {
            true
        }
        fn label(&self) -> &'static str {
            "keyring"
        }
    }

    type KeychainState = (
        Arc<Mutex<Option<Vec<u8>>>>,
        Arc<std::sync::atomic::AtomicBool>,
    );

    fn vault_with_keychain(dir: &Path, state: &KeychainState) -> DeviceKeyVault {
        DeviceKeyVault::new(Box::new(SelectedStore::new(
            dir,
            Some(Box::new(Keychain {
                value: state.0.clone(),
                failing: state.1.clone(),
            })),
        )))
    }

    #[test]
    fn a_keychain_outage_never_switches_to_another_key() {
        let dir = tempfile::tempdir().unwrap();
        let state: KeychainState = Default::default();
        let created = vault_with_keychain(dir.path(), &state)
            .create(None, false)
            .unwrap();
        assert_eq!(created.storage, "keyring");
        assert!(!dir.path().join("device_key").exists());

        state.1.store(true, std::sync::atomic::Ordering::SeqCst);
        let during_outage = vault_with_keychain(dir.path(), &state);
        assert!(matches!(
            during_outage.status(),
            Err(CoreError::KeyStore(_))
        ));
        assert!(matches!(
            during_outage.create(Some("a new passphrase"), false),
            Err(CoreError::KeyStore(_))
        ));
        assert!(matches!(
            during_outage.private_key(),
            Err(CoreError::KeyStore(_))
        ));
        assert!(!dir.path().join("device_key").exists());

        state.1.store(false, std::sync::atomic::Ordering::SeqCst);
        let recovered = vault_with_keychain(dir.path(), &state).status().unwrap();
        assert_eq!(recovered.state, KeyState::Ready);
        assert_eq!(recovered.public_key, created.public_key);
    }

    #[test]
    fn the_first_choice_is_kept_when_a_keychain_appears_later() {
        let dir = tempfile::tempdir().unwrap();
        let without = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)));
        let created = without.create(Some("correct horse"), false).unwrap();
        assert_eq!(created.storage, "passphrase");

        let state: KeychainState = Default::default();
        let later = vault_with_keychain(dir.path(), &state);
        let status = later.status().unwrap();
        assert_eq!(status.state, KeyState::Locked);
        assert_eq!(status.storage, "passphrase");
        assert!(state.0.lock().unwrap().is_none());
    }

    fn vault_under(dir: &Path, lock: &crate::fake_lock::FakeLock) -> DeviceKeyVault {
        DeviceKeyVault::new(Box::new(SelectedStore::new(dir, Some(lock.store(dir)))))
    }

    #[test]
    fn a_closed_device_lock_shows_a_locked_key_without_a_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        lock.close();
        let closed = vault_under(dir.path(), &lock);
        let empty = closed.status().unwrap();
        assert_eq!(empty.state, KeyState::Missing);
        assert!(empty.device_lock && empty.can_import && !empty.needs_passphrase);
        assert!(matches!(
            closed.create(None, false),
            Err(CoreError::KeyLocked)
        ));
        assert!(lock.is_empty());

        lock.open();
        let created = closed.create(None, false).unwrap();
        assert_eq!(created.storage, "keyring");
        assert!(!dir.path().join("device_key").exists());

        lock.close();
        let reopened = vault_under(dir.path(), &lock);
        let locked = reopened.status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.device_lock && !locked.needs_passphrase && locked.public_key.is_none());
        assert!(matches!(reopened.private_key(), Err(CoreError::KeyLocked)));
        assert!(matches!(reopened.unlock(""), Err(CoreError::KeyLocked)));

        lock.open();
        let unlocked = reopened.unlock("").unwrap();
        assert_eq!(unlocked.state, KeyState::Ready);
        assert_eq!(unlocked.public_key, created.public_key);
        lock.close();
        assert_eq!(reopened.status().unwrap().state, KeyState::Ready);
        assert!(reopened.private_key().is_ok());
    }

    #[test]
    fn a_key_under_a_passphrase_moves_under_the_device_lock_once_unlocked() {
        let dir = tempfile::tempdir().unwrap();
        let before = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)));
        let created = before.create(Some("correct horse"), false).unwrap();
        assert!(!created.moves_to_device_lock);

        let lock = crate::fake_lock::FakeLock::default();
        lock.close();
        let vault = vault_under(dir.path(), &lock);
        let locked = vault.status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.needs_passphrase && locked.moves_to_device_lock && !locked.device_lock);
        assert!(matches!(
            vault.move_to_device_lock(),
            Err(CoreError::KeyLocked)
        ));
        vault.unlock("correct horse").unwrap();
        assert!(matches!(
            vault.move_to_device_lock(),
            Err(CoreError::KeyLocked)
        ));
        assert!(dir.path().join("device_key").exists() && lock.is_empty());
        assert_eq!(vault.status().unwrap().storage, "passphrase");

        lock.open();
        let moved = vault.move_to_device_lock().unwrap();
        assert!(!moved.moves_to_device_lock && !moved.move_failed);
        assert_eq!(moved.public_key, created.public_key);
        assert!(dir.path().join("device_key").exists());
        assert!(lock.holds("device-key"));
        assert_eq!(vault.status().unwrap().state, KeyState::Ready);

        lock.restart();
        lock.close();
        let next_start = vault_under(dir.path(), &lock);
        let closed = next_start.status().unwrap();
        assert_eq!(closed.state, KeyState::Locked);
        assert!(closed.device_lock && !closed.needs_passphrase);
        assert!(dir.path().join("device_key").exists());

        lock.open();
        let opened = next_start.unlock("").unwrap();
        assert_eq!(opened.state, KeyState::Ready);
        assert_eq!(opened.storage, "keyring");
        assert!(opened.device_lock && !opened.moves_to_device_lock && !opened.needs_passphrase);
        assert_eq!(opened.public_key, created.public_key);
        assert!(!dir.path().join("device_key").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("device_key.storage")).unwrap(),
            "keyring"
        );
    }

    fn moved_under(dir: &Path, lock: &crate::fake_lock::FakeLock) -> Option<String> {
        DeviceKeyVault::new(Box::new(SelectedStore::new(dir, None)))
            .create(Some("correct horse"), false)
            .unwrap();
        let vault = vault_under(dir, lock);
        vault.unlock("correct horse").unwrap();
        let moved = vault.move_to_device_lock().unwrap();
        lock.restart();
        moved.public_key
    }

    #[test]
    fn a_move_whose_write_never_reached_the_device_goes_back_to_the_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let public_key = moved_under(dir.path(), &lock);
        lock.lose("device-key");

        let vault = vault_under(dir.path(), &lock);
        let locked = vault.status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.needs_passphrase && locked.moves_to_device_lock);
        assert!(dir.path().join("device_key").exists());
        let opened = vault.unlock("correct horse").unwrap();
        assert_eq!(opened.public_key, public_key);
        vault.move_to_device_lock().unwrap();
        assert!(lock.holds("device-key"));
    }

    #[test]
    fn a_stop_between_the_record_and_the_deletion_does_not_keep_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let public_key = moved_under(dir.path(), &lock);
        std::fs::write(dir.path().join("device_key.storage"), "keyring").unwrap();

        let ready = vault_under(dir.path(), &lock).status().unwrap();
        assert_eq!(ready.state, KeyState::Ready);
        assert_eq!(ready.public_key, public_key);
        assert_eq!(ready.storage, "keyring");
        assert!(!dir.path().join("device_key").exists());
    }

    #[test]
    fn a_moved_key_that_is_not_the_one_of_the_file_is_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let public_key = moved_under(dir.path(), &lock);
        let other = encode_unprotected(&generated()).unwrap();
        lock.store(dir.path()).save(&other).unwrap();
        lock.restart();

        let vault = vault_under(dir.path(), &lock);
        let locked = vault.status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.needs_passphrase);
        assert!(!lock.holds("device-key"));
        assert_eq!(
            vault.unlock("correct horse").unwrap().public_key,
            public_key
        );
    }

    #[test]
    fn a_key_without_a_passphrase_never_reaches_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = SelectedStore::new(dir.path(), None);
        let secret = encode_unprotected(&generated()).unwrap();

        assert!(matches!(store.save(&secret), Err(CoreError::KeyStore(_))));
        assert!(!dir.path().join("device_key").exists());
    }

    #[test]
    fn a_lock_removed_after_a_cancelled_creation_leaves_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        lock.close();
        let running = vault_under(dir.path(), &lock);
        assert!(matches!(
            running.create(None, false),
            Err(CoreError::KeyLocked)
        ));
        lock.erase();
        lock.set_without_lock(true);

        let bare = running.status().unwrap();
        assert_eq!(bare.state, KeyState::Missing);
        assert!(bare.needs_passphrase && !bare.device_lock);
        lock.restart();
        let restarted = vault_under(dir.path(), &lock);
        let bare = restarted.status().unwrap();
        assert_eq!(bare.state, KeyState::Missing);
        assert!(bare.needs_passphrase && !bare.device_lock);
        let created = restarted.create(Some("correct horse"), false).unwrap();
        assert_eq!(created.storage, "passphrase");
    }

    #[test]
    fn a_move_over_the_same_key_or_an_unreadable_entry_is_done() {
        for unreadable in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let lock = crate::fake_lock::FakeLock::default();
            let public_key = moved_under(dir.path(), &lock);
            std::fs::write(dir.path().join("device_key.storage"), "passphrase").unwrap();
            if unreadable {
                lock.store(dir.path()).save(b"damaged").unwrap();
                lock.restart();
            }

            let vault = vault_under(dir.path(), &lock);
            vault.unlock("correct horse").unwrap();
            assert_eq!(vault.move_to_device_lock().unwrap().public_key, public_key);
            lock.restart();
            let opened = vault_under(dir.path(), &lock).unlock("").unwrap();
            assert_eq!(opened.storage, "keyring");
            assert_eq!(opened.public_key, public_key);
        }
    }

    #[test]
    fn a_store_that_locks_after_a_write_does_not_undo_it() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let vault = vault_under(dir.path(), &lock);

        lock.close_after_the_next_write();
        let created = vault.create(None, false).unwrap();
        assert_eq!(created.state, KeyState::Ready);

        lock.open();
        let imported = generated();
        lock.close_after_the_next_write();
        let replaced = vault.import(imported.clone(), None, true).unwrap();
        assert_eq!(replaced.state, KeyState::Ready);
        assert_eq!(
            replaced.public_key.unwrap(),
            public_line(&imported).unwrap()
        );
        assert_ne!(vault.status().unwrap().public_key, created.public_key);

        lock.restart();
        let restarted = vault_under(dir.path(), &lock);
        assert_eq!(restarted.status().unwrap().state, KeyState::Locked);
        lock.open();
        assert_eq!(
            restarted.unlock("").unwrap().public_key.unwrap(),
            public_line(&imported).unwrap()
        );
    }

    #[test]
    fn a_key_replaced_before_its_move_ended_moves_in_turn() {
        let dir = tempfile::tempdir().unwrap();
        DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)))
            .create(Some("correct horse"), false)
            .unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let running = vault_under(dir.path(), &lock);
        running.unlock("correct horse").unwrap();
        running.move_to_device_lock().unwrap();
        let replaced = running
            .import(generated(), Some("another horse"), true)
            .unwrap();

        lock.restart();
        let vault = vault_under(dir.path(), &lock);
        vault.unlock("another horse").unwrap();
        vault.move_to_device_lock().unwrap();
        lock.restart();
        let opened = vault_under(dir.path(), &lock).unlock("").unwrap();
        assert_eq!(opened.storage, "keyring");
        assert_eq!(opened.public_key, replaced.public_key);
    }

    #[test]
    fn a_lock_removed_before_the_move_ended_leaves_the_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let public_key = moved_under(dir.path(), &lock);
        lock.erase();
        lock.set_without_lock(true);

        let vault = vault_under(dir.path(), &lock);
        let locked = vault.status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.needs_passphrase && !locked.device_lock);
        assert_eq!(
            vault.unlock("correct horse").unwrap().public_key,
            public_key
        );
    }

    #[test]
    fn a_move_that_is_not_read_back_keeps_the_passphrase_file() {
        let dir = tempfile::tempdir().unwrap();
        DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)))
            .create(Some("correct horse"), false)
            .unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        lock.damage_writes();
        let vault = vault_under(dir.path(), &lock);
        vault.unlock("correct horse").unwrap();
        assert!(matches!(
            vault.move_to_device_lock(),
            Err(CoreError::KeyStore(_))
        ));
        assert!(dir.path().join("device_key").exists() && lock.is_empty());
        assert!(vault.status().unwrap().move_failed);
        lock.restart();
        let after = vault_under(dir.path(), &lock).status().unwrap();
        assert_eq!(after.state, KeyState::Locked);
        assert_eq!(after.storage, "passphrase");
        assert!(!after.move_failed);
    }

    #[test]
    fn keys_erased_with_the_device_lock_are_replaced_only_on_request() {
        erased_keys_are_replaced_only_on_request(true);
    }

    #[test]
    fn keys_erased_while_the_application_runs_are_replaced_without_a_restart() {
        erased_keys_are_replaced_only_on_request(false);
    }

    fn erased_keys_are_replaced_only_on_request(restarted: bool) {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let vault = vault_under(dir.path(), &lock);
        let created = vault.create(None, false).unwrap();
        lock.erase();

        let vault = if restarted {
            lock.restart();
            vault_under(dir.path(), &lock)
        } else {
            assert_eq!(vault.status().unwrap().state, KeyState::Ready);
            vault
        };
        if restarted {
            erased_keys_wait_for_a_request(&vault, &lock);
        }
        let replaced = vault.create(None, true).unwrap();
        assert_eq!(replaced.state, KeyState::Ready);
        assert_ne!(replaced.public_key, created.public_key);
        assert_eq!(replaced.storage, "keyring");
        lock.restart();
        let kept = vault_under(dir.path(), &lock).status().unwrap();
        assert_eq!(kept.public_key, replaced.public_key);
    }

    #[test]
    fn a_lock_removed_while_the_application_runs_is_seen_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let created = vault_under(dir.path(), &lock).create(None, false).unwrap();
        lock.erase();

        let vault = vault_under(dir.path(), &lock);
        erased_keys_wait_for_a_request(&vault, &lock);
        let replaced = vault.create(None, true).unwrap();
        assert_ne!(replaced.public_key, created.public_key);
        assert_eq!(replaced.storage, "keyring");
        assert!(lock.holds("device-key"));
        lock.restart();
        let kept = vault_under(dir.path(), &lock).status().unwrap();
        assert_eq!(kept.state, KeyState::Ready);
        assert_eq!(kept.public_key, replaced.public_key);
    }

    #[test]
    fn a_lock_removed_before_any_key_was_kept_erases_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let vault = vault_under(dir.path(), &lock);
        assert_eq!(vault.status().unwrap().state, KeyState::Missing);
        lock.erase();
        assert_eq!(vault.status().unwrap().state, KeyState::Missing);
        assert_eq!(vault.create(None, false).unwrap().storage, "keyring");
    }

    fn erased_keys_wait_for_a_request(vault: &DeviceKeyVault, lock: &crate::fake_lock::FakeLock) {
        let erased = vault.status().unwrap();
        assert_eq!(erased.state, KeyState::Unreadable);
        assert!(erased.device_lock);
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyExists)
        ));
        assert!(lock.holds("device-key"));
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
    }

    #[test]
    fn keys_erased_on_a_device_left_without_a_lock_lead_to_a_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        vault_under(dir.path(), &lock).create(None, false).unwrap();
        lock.erase();
        lock.set_without_lock(true);

        let vault = vault_under(dir.path(), &lock);
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
        assert!(matches!(
            vault.create(None, true),
            Err(CoreError::PassphraseTooShort(_))
        ));
        let bare = vault.status().unwrap();
        assert_eq!(bare.state, KeyState::Missing);
        assert!(bare.needs_passphrase && !bare.device_lock);
        let created = vault.create(Some("correct horse"), false).unwrap();
        assert_eq!(created.storage, "passphrase");
        assert!(dir.path().join("device_key").exists());
    }

    #[test]
    fn a_lock_set_later_is_used_for_a_key_not_created_yet() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        lock.set_without_lock(true);
        let vault = vault_under(dir.path(), &lock);
        let without = vault.status().unwrap();
        assert!(without.needs_passphrase && !without.device_lock);

        lock.set_without_lock(false);
        let with = vault.status().unwrap();
        assert_eq!(with.state, KeyState::Missing);
        assert!(!with.needs_passphrase && with.device_lock);
        assert_eq!(vault.create(None, false).unwrap().storage, "keyring");
    }

    #[test]
    fn a_keychain_that_fails_before_any_key_exists_leads_to_a_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let state: KeychainState = Default::default();
        state.1.store(true, std::sync::atomic::Ordering::SeqCst);
        let vault = vault_with_keychain(dir.path(), &state);
        let status = vault.status().unwrap();
        assert_eq!(status.state, KeyState::Missing);
        assert!(status.needs_passphrase);
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::PassphraseTooShort(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn the_key_file_is_private_from_its_creation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let vault = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)));
        vault.create(Some("correct horse"), false).unwrap();
        for name in ["device_key", "device_key.storage"] {
            let mode = std::fs::metadata(dir.path().join(name))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn protected_store_needs_no_passphrase() {
        let vault = DeviceKeyVault::new(Box::new(MemoryStore {
            value: Mutex::new(None),
            protects: true,
        }));
        let created = vault.create(None, false).unwrap();
        assert!(!created.needs_passphrase);
        assert_eq!(vault.status().unwrap().state, KeyState::Ready);
        assert!(vault.private_key().is_ok());
    }

    fn generated() -> PrivateKey {
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
    }

    #[test]
    fn an_imported_key_replaces_the_current_one_only_on_request() {
        let dir = tempfile::tempdir().unwrap();
        let state: KeychainState = Default::default();
        let vault = vault_with_keychain(dir.path(), &state);
        let created = vault.create(None, false).unwrap();
        let imported = generated();
        assert!(matches!(
            vault.import(imported.clone(), None, false),
            Err(CoreError::KeyExists)
        ));
        state.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(vault.import(imported.clone(), None, true).is_err());
        state.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(vault.status().unwrap().public_key, created.public_key);

        let replaced = vault.import(imported, None, true).unwrap();
        assert_ne!(replaced.public_key, created.public_key);
        let reopened = vault_with_keychain(dir.path(), &state).status().unwrap();
        assert_eq!(reopened.public_key, replaced.public_key);
    }

    struct Unreadable {
        value: Arc<Mutex<Option<Vec<u8>>>>,
        reads_before_failure: Mutex<u32>,
    }

    impl SecretStore for Unreadable {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            let mut left = self.reads_before_failure.lock().unwrap();
            if *left == 0 {
                return Err(CoreError::KeyStore("read back failed".to_string()));
            }
            *left -= 1;
            Ok(self.value.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = Some(secret.to_vec());
            Ok(())
        }
        fn delete(&self) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = None;
            Ok(())
        }
        fn protects_at_rest(&self) -> bool {
            true
        }
        fn label(&self) -> &'static str {
            "memory"
        }
    }

    #[test]
    fn a_key_that_cannot_be_read_back_leaves_the_previous_one() {
        let previous = generated().to_bytes().unwrap().to_vec();
        let value = Arc::new(Mutex::new(Some(previous.clone())));
        let vault = DeviceKeyVault::new(Box::new(Unreadable {
            value: value.clone(),
            reads_before_failure: Mutex::new(1),
        }));
        assert!(vault.import(generated(), None, true).is_err());
        assert_eq!(value.lock().unwrap().as_deref(), Some(previous.as_slice()));
    }

    #[test]
    fn keys_stored_as_text_by_the_first_version_still_load() {
        let pem = generated().to_openssh(LineEnding::LF).unwrap();
        let utf16: Vec<u8> = pem.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for stored in [pem.as_bytes().to_vec(), utf16] {
            let vault = DeviceKeyVault::new(Box::new(MemoryStore {
                value: Mutex::new(Some(stored)),
                protects: true,
            }));
            assert_eq!(vault.status().unwrap().state, KeyState::Ready);
        }
    }

    #[test]
    fn keys_stored_in_binary_form_by_earlier_versions_still_load() {
        let key = generated();
        let vault = DeviceKeyVault::new(Box::new(MemoryStore {
            value: Mutex::new(Some(key.to_bytes().unwrap().to_vec())),
            protects: true,
        }));
        let status = vault.status().unwrap();
        assert_eq!(status.state, KeyState::Ready);
        assert_eq!(status.public_key.unwrap(), public_line(&key).unwrap());
    }

    #[derive(Default)]
    struct Faults {
        text_only: bool,
        refuses: std::sync::atomic::AtomicBool,
        damages: std::sync::atomic::AtomicBool,
    }

    struct FaultyKeychain {
        value: Arc<Mutex<Option<Vec<u8>>>>,
        faults: Arc<Faults>,
    }

    impl SecretStore for FaultyKeychain {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            Ok(self.value.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
            use std::sync::atomic::Ordering::SeqCst;
            let kept = if self.faults.damages.load(SeqCst) || self.faults.refuses.load(SeqCst) {
                b"damaged".to_vec()
            } else if self.faults.text_only {
                String::from_utf8_lossy(secret).into_owned().into_bytes()
            } else {
                secret.to_vec()
            };
            *self.value.lock().unwrap() = Some(kept);
            if self.faults.refuses.load(SeqCst) {
                return Err(CoreError::KeyStore("keychain refused".to_string()));
            }
            Ok(())
        }
        fn delete(&self) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = None;
            Ok(())
        }
        fn protects_at_rest(&self) -> bool {
            true
        }
        fn label(&self) -> &'static str {
            "keyring"
        }
    }

    fn faulty_vault(value: &Arc<Mutex<Option<Vec<u8>>>>, faults: &Arc<Faults>) -> DeviceKeyVault {
        DeviceKeyVault::new(Box::new(FaultyKeychain {
            value: value.clone(),
            faults: faults.clone(),
        }))
    }

    #[cfg(not(windows))]
    #[test]
    fn a_keychain_that_only_keeps_text_gives_the_key_back() {
        let value = Arc::new(Mutex::new(None));
        let faults = Arc::new(Faults {
            text_only: true,
            ..Default::default()
        });
        let binary = generated().to_bytes().unwrap().to_vec();
        assert_ne!(String::from_utf8_lossy(&binary).as_bytes(), binary);

        let created = faulty_vault(&value, &faults).create(None, false).unwrap();
        assert!(value
            .lock()
            .unwrap()
            .as_deref()
            .unwrap()
            .starts_with(PEM_START));
        let reopened = faulty_vault(&value, &faults).status().unwrap();
        assert_eq!(reopened.state, KeyState::Ready);
        assert_eq!(reopened.public_key, created.public_key);

        let imported = generated();
        let replaced = faulty_vault(&value, &faults)
            .import(imported.clone(), None, true)
            .unwrap();
        assert_eq!(
            replaced.public_key.unwrap(),
            public_line(&imported).unwrap()
        );
    }

    #[test]
    fn a_key_that_was_not_stored_leaves_nothing_and_the_next_try_works() {
        use std::sync::atomic::Ordering::SeqCst;
        for refused in [true, false] {
            let value = Arc::new(Mutex::new(None));
            let faults = Arc::new(Faults::default());
            let vault = faulty_vault(&value, &faults);
            let fault = if refused {
                &faults.refuses
            } else {
                &faults.damages
            };
            fault.store(true, SeqCst);
            assert!(matches!(
                vault.create(None, false),
                Err(CoreError::KeyStore(_))
            ));
            assert!(value.lock().unwrap().is_none());
            assert_eq!(vault.status().unwrap().state, KeyState::Missing);
            assert!(vault.import(generated(), None, false).is_err());
            assert!(value.lock().unwrap().is_none());

            fault.store(false, SeqCst);
            assert_eq!(vault.create(None, false).unwrap().state, KeyState::Ready);
            assert_eq!(
                faulty_vault(&value, &faults).status().unwrap().state,
                KeyState::Ready
            );
        }
    }

    #[test]
    fn an_unreadable_key_is_replaced_only_on_request() {
        let value = Arc::new(Mutex::new(Some(b"damaged".to_vec())));
        let faults = Arc::new(Faults::default());
        let vault = faulty_vault(&value, &faults);
        let status = vault.status().unwrap();
        assert_eq!(status.state, KeyState::Unreadable);
        assert!(status.public_key.is_none());
        assert!(matches!(vault.private_key(), Err(CoreError::KeyStore(_))));
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyExists)
        ));
        assert!(matches!(
            vault.import(generated(), None, false),
            Err(CoreError::KeyExists)
        ));
        assert_eq!(value.lock().unwrap().as_deref(), Some(&b"damaged"[..]));

        let created = vault.create(None, true).unwrap();
        assert_eq!(created.state, KeyState::Ready);
        let reopened = faulty_vault(&value, &faults).status().unwrap();
        assert_eq!(reopened.public_key, created.public_key);
    }

    #[test]
    fn an_unreadable_key_gives_way_to_an_imported_one_on_request() {
        let value = Arc::new(Mutex::new(Some(b"damaged".to_vec())));
        let faults = Arc::new(Faults::default());
        let imported = generated();
        let status = faulty_vault(&value, &faults)
            .import(imported.clone(), None, true)
            .unwrap();
        assert_eq!(status.public_key.unwrap(), public_line(&imported).unwrap());
    }

    #[test]
    fn a_readable_key_is_never_replaced_by_a_new_one() {
        let value = Arc::new(Mutex::new(None));
        let faults = Arc::new(Faults::default());
        let created = faulty_vault(&value, &faults).create(None, false).unwrap();
        let kept = value.lock().unwrap().clone();
        for vault in [faulty_vault(&value, &faults), {
            let used = faulty_vault(&value, &faults);
            used.status().unwrap();
            used
        }] {
            assert!(matches!(
                vault.create(None, true),
                Err(CoreError::KeyExists)
            ));
        }
        assert_eq!(*value.lock().unwrap(), kept);
        assert_eq!(
            faulty_vault(&value, &faults).status().unwrap().public_key,
            created.public_key
        );
    }

    #[test]
    fn an_unreadable_key_file_is_replaced_only_on_request_and_stays_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device_key");
        std::fs::write(&path, b"damaged").unwrap();
        let vault = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)));
        let status = vault.status().unwrap();
        assert_eq!(status.state, KeyState::Unreadable);
        assert!(status.needs_passphrase);
        assert!(matches!(
            vault.create(Some("correct horse"), false),
            Err(CoreError::KeyExists)
        ));
        assert!(matches!(
            vault.create(Some("short"), true),
            Err(CoreError::PassphraseTooShort(_))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"damaged");
        vault.create(Some("correct horse"), true).unwrap();
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(PrivateKey::from_openssh(on_disk.as_bytes())
            .unwrap()
            .is_encrypted());
    }

    #[cfg(unix)]
    #[test]
    fn the_install_command_never_glues_two_keys_together() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".ssh")).unwrap();
        let file = home.path().join(".ssh/authorized_keys");
        std::fs::write(&file, "ssh-ed25519 AAAA").unwrap();
        let status = std::process::Command::new("sh")
            .arg("-c")
            .arg(install_command("ssh-ed25519 BBBB it's mine"))
            .env("HOME", home.path())
            .status()
            .unwrap();
        assert!(status.success());
        let lines: Vec<String> = std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(lines, ["ssh-ed25519 AAAA", "ssh-ed25519 BBBB it's mine"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_install_command_adds_the_key_and_names_the_account() {
        let home = tempfile::tempdir().unwrap();
        let line = "ssh-ed25519 AAAA it's a comment $(id)";
        let output = std::process::Command::new("sh")
            .arg("-c")
            .arg(install_command(line))
            .env("HOME", home.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        let answer = String::from_utf8(output.stdout).unwrap();
        assert!(answer.starts_with("Drover: key added for "));
        assert!(answer.trim().len() > "Drover: key added for".len());
        let written = std::fs::read_to_string(home.path().join(".ssh/authorized_keys")).unwrap();
        assert!(written.lines().any(|written| written == line));
    }
}
