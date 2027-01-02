use crate::error::CoreError;
use crate::keys::{write_private, Secret, SecretStore};
use crate::shelf::{KeyShelf, KEY_ACCOUNT, PASSWORD_ACCOUNT};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FIRST_STORE: &str = "drover";
const TURN_FILE: &str = "device_lock.turn";
const DEVICE_KEY: &str = "device-key";

pub trait Safe: Send + Sync {
    fn open(&self, store: &str) -> Result<(), CoreError>;
    fn keeps_its_key(&self, store: &str) -> bool;
    fn accounts(&self, store: &str) -> Result<Vec<String>, CoreError>;
    fn read(&self, store: &str, account: &str) -> Result<Option<Secret>, CoreError>;
    fn write(&self, store: &str, account: &str, secret: &[u8]) -> Result<(), CoreError>;
    fn remove(&self, store: &str, account: &str) -> Result<(), CoreError>;
    fn discard(&self, store: &str) -> Result<(), CoreError>;
}

pub struct DeviceLock {
    safe: Box<dyn Safe>,
    turn: PathBuf,
}

fn unreadable_turn() -> CoreError {
    CoreError::KeyStore("the record of the storage under the device lock is unreadable".to_string())
}

fn store_of(turn: u32) -> String {
    match turn {
        0 | 1 => FIRST_STORE.to_string(),
        later => format!("{FIRST_STORE}-{later}"),
    }
}

impl DeviceLock {
    pub fn new(safe: Box<dyn Safe>, data_dir: &Path) -> Arc<Self> {
        Arc::new(Self {
            safe,
            turn: data_dir.join(TURN_FILE),
        })
    }

    fn turn(&self) -> Result<u32, CoreError> {
        match std::fs::read_to_string(&self.turn) {
            Ok(text) => text.trim().parse().map_err(|_| unreadable_turn()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(1),
            Err(err) => Err(err.into()),
        }
    }

    fn take_the_next_store(&self) -> Result<(), CoreError> {
        let next = self
            .turn()?
            .max(1)
            .checked_add(1)
            .ok_or_else(unreadable_turn)?;
        write_private(&self.turn, next.to_string().as_bytes())
    }

    fn lost_its_key(&self, store: &str) -> Result<bool, CoreError> {
        self.safe.open(store)?;
        Ok(!self.safe.keeps_its_key(store))
    }

    fn opened(&self) -> Result<String, CoreError> {
        let store = store_of(self.turn()?);
        if !self.lost_its_key(&store)? {
            return Ok(store);
        }
        if !self.safe.accounts(&store)?.is_empty() {
            return Err(CoreError::KeysErased);
        }
        self.take_the_next_store()?;
        let store = store_of(self.turn()?);
        self.safe.open(&store)?;
        Ok(store)
    }

    fn empty(&self, store: &str) -> Result<(), CoreError> {
        for account in self.safe.accounts(store)? {
            self.safe.remove(store, &account)?;
        }
        Ok(())
    }

    fn forget_erased(&self) -> Result<(), CoreError> {
        let store = store_of(self.turn()?);
        match self.lost_its_key(&store) {
            Err(CoreError::KeysErased) => self.safe.discard(&store),
            Ok(true) => {
                self.empty(&store)?;
                self.take_the_next_store()
            }
            Ok(false) | Err(_) => Ok(()),
        }
    }

    fn give_up(&self, store: &str) -> Result<(), CoreError> {
        match self.lost_its_key(store) {
            Err(CoreError::KeysErased) => self.safe.discard(store),
            Ok(true) => self.empty(store),
            Ok(false) | Err(_) => Ok(()),
        }
    }

    fn erased(&self, store: &str) -> bool {
        matches!(
            self.lost_its_key(store),
            Ok(true) | Err(CoreError::KeysErased)
        )
    }

    fn leave_erased_for_a_store_that_opens(&self) -> Result<(), CoreError> {
        let turn = self.turn()?.max(1);
        let store = store_of(turn);
        if !self.erased(&store) {
            return Ok(());
        }
        let next = turn.checked_add(1).ok_or_else(unreadable_turn)?;
        self.safe.open(&store_of(next))?;
        self.give_up(&store)?;
        write_private(&self.turn, next.to_string().as_bytes())
    }

    fn takes_secrets(&self) -> bool {
        match self.opened() {
            Ok(_) => true,
            Err(CoreError::KeysErased) => self
                .turn()
                .ok()
                .and_then(|turn| turn.max(1).checked_add(1))
                .is_some_and(|next| self.safe.open(&store_of(next)).is_ok()),
            Err(_) => false,
        }
    }

    fn read(&self, account: &str) -> Result<Option<Secret>, CoreError> {
        self.safe.read(&self.opened()?, account)
    }

    fn write(&self, account: &str, secret: &[u8]) -> Result<(), CoreError> {
        self.safe.write(&self.opened()?, account, secret)
    }

    fn remove(&self, account: &str) -> Result<(), CoreError> {
        match self.opened() {
            Ok(store) => self.safe.remove(&store, account),
            Err(CoreError::KeysErased) => Ok(()),
            Err(err) => Err(err),
        }
    }
}

pub struct LockStore(Arc<DeviceLock>);

impl LockStore {
    pub fn new(lock: Arc<DeviceLock>) -> Self {
        Self(lock)
    }
}

impl SecretStore for LockStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        self.0.read(DEVICE_KEY)
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        self.0.write(DEVICE_KEY, secret)
    }

    fn delete(&self) -> Result<(), CoreError> {
        self.0.remove(DEVICE_KEY)
    }

    fn protects_at_rest(&self) -> bool {
        true
    }

    fn label(&self) -> &'static str {
        "keyring"
    }

    fn opens_with_device_lock(&self) -> bool {
        true
    }

    fn offers_device_lock(&self) -> bool {
        self.0.opened().is_ok()
    }

    fn forget_erased(&self) -> Result<(), CoreError> {
        self.0.forget_erased()
    }
}

pub struct LockShelf {
    lock: Arc<DeviceLock>,
    kind: &'static str,
}

impl LockShelf {
    pub fn new(lock: Arc<DeviceLock>) -> Self {
        Self {
            lock,
            kind: KEY_ACCOUNT,
        }
    }

    pub fn of_passwords(lock: Arc<DeviceLock>) -> Self {
        Self {
            lock,
            kind: PASSWORD_ACCOUNT,
        }
    }

    fn account(&self, name: &str) -> String {
        format!("{}/{name}", self.kind)
    }
}

impl KeyShelf for LockShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        match self.lock.read(&self.account(name)) {
            Err(CoreError::KeysErased) => Ok(None),
            read => read,
        }
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        self.lock.leave_erased_for_a_store_that_opens()?;
        self.lock.write(&self.account(name), secret)
    }

    fn delete(&self, name: &str) -> Result<(), CoreError> {
        self.lock.remove(&self.account(name))
    }

    fn opens_with_device_lock(&self) -> bool {
        true
    }

    fn takes_secrets(&self) -> Option<bool> {
        Some(self.lock.takes_secrets())
    }
}

#[cfg(target_os = "android")]
pub use android::Keystore;

#[cfg(target_os = "android")]
mod android {
    use super::Safe;
    use crate::error::CoreError;
    use crate::keys::Secret;
    use android_native_keyring_store::Store;
    use keyring_core::api::CredentialStoreApi;
    use keyring_core::{Entry, Error};
    use std::collections::HashMap;
    use std::sync::Arc;
    use zeroize::Zeroizing;

    const SERVICE: &str = "drover";
    const PROBE: &str = "probe";
    const OPEN_SECONDS: &str = "30";

    pub struct Keystore;

    fn configuration(store: &str) -> HashMap<&str, &str> {
        HashMap::from([
            ("name", store),
            ("user-auth-required", "true"),
            ("user-auth-timeout", OPEN_SECONDS),
        ])
    }

    fn failure(err: Error) -> CoreError {
        match err {
            Error::NoStorageAccess(_) => CoreError::KeyLocked,
            Error::BadStoreFormat(_) => CoreError::KeysErased,
            Error::TooLong(..) => CoreError::KeyTooLarge,
            Error::BadDataFormat(..) => {
                CoreError::KeyStore("a stored key cannot be decrypted".to_string())
            }
            _ => {
                CoreError::KeyStore("the storage under the lock of this device failed".to_string())
            }
        }
    }

    fn opened(store: &str) -> Result<Arc<Store>, CoreError> {
        Store::new_with_configuration(&configuration(store)).map_err(|err| match err {
            Error::BadStoreFormat(_) => CoreError::KeysErased,
            _ => CoreError::KeyStore("no storage under the lock of this device".to_string()),
        })
    }

    fn entry(store: &str, account: &str) -> Result<Entry, CoreError> {
        opened(store)?
            .build(SERVICE, account, None)
            .map_err(failure)
    }

    impl Safe for Keystore {
        fn open(&self, store: &str) -> Result<(), CoreError> {
            opened(store).map(drop)
        }

        fn keeps_its_key(&self, store: &str) -> bool {
            let probed = entry(store, PROBE).map(|entry| entry.get_secret());
            !matches!(probed, Ok(Err(Error::BadStoreFormat(_))))
        }

        fn accounts(&self, store: &str) -> Result<Vec<String>, CoreError> {
            let entries = opened(store)?.search(&HashMap::new()).map_err(failure)?;
            Ok(entries
                .iter()
                .filter_map(|entry| entry.get_specifiers())
                .map(|(_, account)| account)
                .collect())
        }

        fn read(&self, store: &str, account: &str) -> Result<Option<Secret>, CoreError> {
            match entry(store, account)?.get_secret() {
                Ok(secret) => Ok(Some(Zeroizing::new(secret))),
                Err(Error::NoEntry) => Ok(None),
                Err(err) => Err(failure(err)),
            }
        }

        fn write(&self, store: &str, account: &str, secret: &[u8]) -> Result<(), CoreError> {
            entry(store, account)?.set_secret(secret).map_err(failure)
        }

        fn remove(&self, store: &str, account: &str) -> Result<(), CoreError> {
            match entry(store, account)?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(err) => Err(failure(err)),
            }
        }

        fn discard(&self, store: &str) -> Result<(), CoreError> {
            Store::delete(&configuration(store))
                .map(drop)
                .map_err(failure)
        }
    }
}
