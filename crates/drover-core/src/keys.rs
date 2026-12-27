use crate::error::CoreError;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const MIN_PASSPHRASE: usize = 8;
const KEY_COMMENT: &str = "drover";

pub trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, CoreError>;
    fn save(&self, secret: &str) -> Result<(), CoreError>;
    fn protects_at_rest(&self) -> bool;
    fn label(&self) -> &'static str;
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
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, secret)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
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

    pub fn is_available(&self) -> bool {
        self.load().is_ok()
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
