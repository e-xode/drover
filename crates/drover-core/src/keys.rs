use crate::error::CoreError;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey};
use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const MIN_PASSPHRASE: usize = 8;
const KEY_COMMENT: &str = "drover";

pub trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, CoreError>;
    fn save(&self, secret: &str) -> Result<(), CoreError>;
    fn protects_at_rest(&self) -> bool;
    fn label(&self) -> &'static str;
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
    fn load(&self) -> Result<Option<String>, CoreError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn save(&self, secret: &str) -> Result<(), CoreError> {
        write_private(&self.path, secret.as_bytes())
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
            .map_err(|err| CoreError::KeyStore(err.to_string()))
    }
}

#[cfg(feature = "keyring-store")]
impl SecretStore for KeyringStore {
    fn load(&self) -> Result<Option<String>, CoreError> {
        self.on_plain_thread(|entry| match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(err),
        })
    }

    fn save(&self, secret: &str) -> Result<(), CoreError> {
        let secret = secret.to_string();
        self.on_plain_thread(move |entry| entry.set_password(&secret))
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
}

impl Storage {
    fn name(self) -> &'static str {
        match self {
            Storage::Keyring => "keyring",
            Storage::Passphrase => "passphrase",
        }
    }
}

pub struct SelectedStore {
    marker: PathBuf,
    file: PassphraseFileStore,
    keyring: Option<Box<dyn SecretStore>>,
    chosen: Mutex<Option<Storage>>,
}

impl SelectedStore {
    pub fn new(data_dir: &Path, keyring: Option<Box<dyn SecretStore>>) -> Self {
        Self {
            marker: data_dir.join("device_key.storage"),
            file: PassphraseFileStore::new(data_dir.join("device_key")),
            keyring,
            chosen: Mutex::new(None),
        }
    }

    fn recorded(&self) -> Result<Option<Storage>, CoreError> {
        match std::fs::read_to_string(&self.marker) {
            Ok(text) if text.trim() == Storage::Keyring.name() => Ok(Some(Storage::Keyring)),
            Ok(text) if text.trim() == Storage::Passphrase.name() => Ok(Some(Storage::Passphrase)),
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
            Some(Ok(None)) => Ok(Storage::Keyring),
            Some(Err(_)) | None => Ok(Storage::Passphrase),
        }
    }

    fn storage(&self) -> Result<Storage, CoreError> {
        let mut chosen = self
            .chosen
            .lock()
            .map_err(|_| CoreError::KeyStore("key storage state is unavailable".to_string()))?;
        if let Some(storage) = *chosen {
            return Ok(storage);
        }
        let storage = match self.recorded()? {
            Some(Storage::Keyring) if self.keyring.is_none() => {
                return Err(CoreError::KeyStore(
                    "the device key is kept in a system keychain that is not available here"
                        .to_string(),
                ))
            }
            Some(storage) => storage,
            None => self.first_choice()?,
        };
        *chosen = Some(storage);
        Ok(storage)
    }

    fn keychain(&self) -> Result<&dyn SecretStore, CoreError> {
        self.keyring
            .as_deref()
            .ok_or_else(|| CoreError::KeyStore("no system keychain".to_string()))
    }
}

impl SecretStore for SelectedStore {
    fn load(&self) -> Result<Option<String>, CoreError> {
        match self.storage()? {
            Storage::Keyring => self.keychain()?.load(),
            Storage::Passphrase => self.file.load(),
        }
    }

    fn save(&self, secret: &str) -> Result<(), CoreError> {
        let storage = self.storage()?;
        self.record(storage)?;
        match storage {
            Storage::Keyring => self.keychain()?.save(secret),
            Storage::Passphrase => self.file.save(secret),
        }
    }

    fn protects_at_rest(&self) -> bool {
        matches!(self.storage(), Ok(Storage::Keyring))
    }

    fn label(&self) -> &'static str {
        self.storage().unwrap_or(Storage::Passphrase).name()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyState {
    Missing,
    Locked,
    Ready,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub state: KeyState,
    pub public_key: Option<String>,
    pub needs_passphrase: bool,
    pub storage: &'static str,
}

pub struct DeviceKeyVault {
    store: Box<dyn SecretStore>,
    unlocked: Mutex<Option<Arc<PrivateKey>>>,
}

fn public_line(key: &PrivateKey) -> Result<String, CoreError> {
    Ok(key.public_key().to_openssh()?)
}

impl DeviceKeyVault {
    pub fn new(store: Box<dyn SecretStore>) -> Self {
        Self {
            store,
            unlocked: Mutex::new(None),
        }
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
        Ok(KeyStatus {
            state,
            public_key: key.map(public_line).transpose()?,
            needs_passphrase: !self.store.protects_at_rest(),
            storage: self.store.label(),
        })
    }

    pub fn status(&self) -> Result<KeyStatus, CoreError> {
        if let Some(key) = self.cached() {
            return self.describe(KeyState::Ready, Some(&key));
        }
        match self.store.load()? {
            None => self.describe(KeyState::Missing, None),
            Some(_) if !self.store.protects_at_rest() => self.describe(KeyState::Locked, None),
            Some(pem) => {
                let key = self.remember(PrivateKey::from_openssh(pem.as_bytes())?);
                self.describe(KeyState::Ready, Some(&key))
            }
        }
    }

    pub fn create(&self, passphrase: Option<&str>) -> Result<KeyStatus, CoreError> {
        if self.store.load()?.is_some() {
            return Err(CoreError::KeyExists);
        }
        let mut rng = rand::rng();
        let mut key = PrivateKey::random(&mut rng, Algorithm::Ed25519)?;
        key.set_comment(KEY_COMMENT);
        let stored = if self.store.protects_at_rest() {
            key.to_openssh(LineEnding::LF)?
        } else {
            let passphrase = passphrase.unwrap_or_default();
            if passphrase.chars().count() < MIN_PASSPHRASE {
                return Err(CoreError::PassphraseTooShort(MIN_PASSPHRASE));
            }
            key.encrypt(&mut rng, passphrase)?
                .to_openssh(LineEnding::LF)?
        };
        self.store.save(&stored)?;
        let key = self.remember(key);
        self.describe(KeyState::Ready, Some(&key))
    }

    pub fn unlock(&self, passphrase: &str) -> Result<KeyStatus, CoreError> {
        let pem = self.store.load()?.ok_or(CoreError::KeyMissing)?;
        let stored = PrivateKey::from_openssh(pem.as_bytes())?;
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
        value: Mutex<Option<String>>,
        protects: bool,
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, CoreError> {
            Ok(self.value.lock().unwrap().clone())
        }
        fn save(&self, secret: &str) -> Result<(), CoreError> {
            *self.value.lock().unwrap() = Some(secret.to_string());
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
    fn passphrase_file_never_holds_a_clear_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device_key");
        let vault = DeviceKeyVault::new(Box::new(PassphraseFileStore::new(path.clone())));
        assert_eq!(vault.status().unwrap().state, KeyState::Missing);
        assert!(matches!(
            vault.create(Some("short")),
            Err(CoreError::PassphraseTooShort(_))
        ));
        assert!(matches!(
            vault.create(None),
            Err(CoreError::PassphraseTooShort(_))
        ));
        let created = vault.create(Some("correct horse")).unwrap();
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
            reopened.create(Some("another one")),
            Err(CoreError::KeyExists)
        ));
    }

    struct Keychain {
        value: Arc<Mutex<Option<String>>>,
        failing: Arc<std::sync::atomic::AtomicBool>,
    }

    impl SecretStore for Keychain {
        fn load(&self) -> Result<Option<String>, CoreError> {
            if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::KeyStore("keychain not answering".to_string()));
            }
            Ok(self.value.lock().unwrap().clone())
        }
        fn save(&self, secret: &str) -> Result<(), CoreError> {
            if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(CoreError::KeyStore("keychain not answering".to_string()));
            }
            *self.value.lock().unwrap() = Some(secret.to_string());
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
        Arc<Mutex<Option<String>>>,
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
            .create(None)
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
            during_outage.create(Some("a new passphrase")),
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
        let created = without.create(Some("correct horse")).unwrap();
        assert_eq!(created.storage, "passphrase");

        let state: KeychainState = Default::default();
        let later = vault_with_keychain(dir.path(), &state);
        let status = later.status().unwrap();
        assert_eq!(status.state, KeyState::Locked);
        assert_eq!(status.storage, "passphrase");
        assert!(state.0.lock().unwrap().is_none());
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
            vault.create(None),
            Err(CoreError::PassphraseTooShort(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn the_key_file_is_private_from_its_creation() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let vault = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)));
        vault.create(Some("correct horse")).unwrap();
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
        let created = vault.create(None).unwrap();
        assert!(!created.needs_passphrase);
        assert_eq!(vault.status().unwrap().state, KeyState::Ready);
        assert!(vault.private_key().is_ok());
    }
}
