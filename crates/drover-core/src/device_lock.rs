use crate::error::CoreError;
use crate::keys::{write_private, Secret, SecretStore};
use crate::shelf::{KeyShelf, KEY_ACCOUNT, PASSWORD_ACCOUNT};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FIRST_STORE: &str = "drover";
const TURN_FILE: &str = "device_lock.turn";
const DEVICE_KEY: &str = "device-key";
const WITNESS: &str = "witness";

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

pub trait Items: Send + Sync {
    fn has_lock(&self) -> Result<bool, CoreError>;
    fn read(&self, account: &str) -> Result<Option<Secret>, CoreError>;
    fn write(&self, account: &str, secret: &[u8]) -> Result<(), CoreError>;
    fn remove(&self, account: &str) -> Result<(), CoreError>;
}

pub struct ItemSafe<I> {
    items: I,
    data_dir: PathBuf,
}

impl<I: Items> ItemSafe<I> {
    pub fn new(items: I, data_dir: &Path) -> Self {
        Self {
            items,
            data_dir: data_dir.to_path_buf(),
        }
    }

    fn record(&self, store: &str) -> PathBuf {
        self.data_dir.join(format!("device_lock.{store}"))
    }

    fn keep_record(&self, store: &str) -> Result<(), CoreError> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::write(self.record(store), [])?;
        Ok(())
    }

    fn witnessed(&self) -> Result<bool, CoreError> {
        match self.items.read(WITNESS) {
            Ok(found) => Ok(found.is_some()),
            Err(CoreError::KeyLocked) => Ok(true),
            Err(err) => Err(err),
        }
    }
}

impl<I: Items> Safe for ItemSafe<I> {
    fn open(&self, store: &str) -> Result<(), CoreError> {
        let recorded = self.record(store).try_exists()?;
        if !self.items.has_lock()? {
            return Err(if recorded {
                CoreError::KeysErased
            } else {
                CoreError::KeyStore("no storage under the lock of this device".to_string())
            });
        }
        match (self.witnessed()?, recorded) {
            (false, true) => Err(CoreError::KeysErased),
            (true, false) => self.keep_record(store),
            _ => Ok(()),
        }
    }

    fn keeps_its_key(&self, _store: &str) -> bool {
        true
    }

    fn accounts(&self, _store: &str) -> Result<Vec<String>, CoreError> {
        Ok(Vec::new())
    }

    fn read(&self, _store: &str, account: &str) -> Result<Option<Secret>, CoreError> {
        self.items.read(account)
    }

    fn write(&self, store: &str, account: &str, secret: &[u8]) -> Result<(), CoreError> {
        if !self.witnessed()? {
            self.items.write(WITNESS, WITNESS.as_bytes())?;
            self.keep_record(store)?;
        }
        self.items.write(account, secret)
    }

    fn remove(&self, _store: &str, account: &str) -> Result<(), CoreError> {
        self.items.remove(account)
    }

    fn discard(&self, store: &str) -> Result<(), CoreError> {
        match std::fs::remove_file(self.record(store)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

#[cfg(target_os = "ios")]
pub use apple::{approve, exclude_from_backups, forget_approval, start_in, AppleItems};

#[cfg(target_os = "ios")]
mod apple {
    use super::Items;
    use crate::error::CoreError;
    use crate::keys::Secret;
    use drover_apple::{AppleError, Protection, DEVICE_SERVICE};

    pub struct AppleItems;

    fn failure(err: AppleError) -> CoreError {
        match err {
            AppleError::Locked => CoreError::KeyLocked,
            other => CoreError::KeyStore(other.to_string()),
        }
    }

    pub fn approve(reason: &str) -> Result<(), CoreError> {
        drover_apple::approve(reason).map_err(failure)
    }

    pub fn forget_approval() {
        drover_apple::forget();
    }

    pub fn exclude_from_backups(data_dir: &std::path::Path) -> Result<(), CoreError> {
        drover_apple::exclude_from_backups(data_dir).map_err(failure)
    }

    pub fn start_in(data_dir: &std::path::Path) -> Result<(), CoreError> {
        drover_apple::start_in(data_dir).map_err(failure)
    }

    impl Items for AppleItems {
        fn has_lock(&self) -> Result<bool, CoreError> {
            match drover_apple::available() {
                Ok(()) => Ok(true),
                Err(AppleError::NoPasscode) => Ok(false),
                Err(err) => Err(failure(err)),
            }
        }

        fn read(&self, account: &str) -> Result<Option<Secret>, CoreError> {
            drover_apple::read(DEVICE_SERVICE, account).map_err(failure)
        }

        fn write(&self, account: &str, secret: &[u8]) -> Result<(), CoreError> {
            drover_apple::write(DEVICE_SERVICE, account, secret, Protection::UserPresence)
                .map_err(failure)
        }

        fn remove(&self, account: &str) -> Result<(), CoreError> {
            drover_apple::remove(DEVICE_SERVICE, account).map_err(failure)
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{DeviceKeyVault, KeyState, SelectedStore};
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard};

    const PASSPHRASE: &str = "correct horse";
    const PASSWORD: &str = "machine-one";

    #[derive(Default)]
    struct State {
        items: HashMap<String, Vec<u8>>,
        closed: bool,
        without_lock: bool,
        refusing: bool,
        writes: usize,
    }

    #[derive(Clone, Default)]
    struct FakeItems(Arc<Mutex<State>>);

    impl FakeItems {
        fn state(&self) -> MutexGuard<'_, State> {
            self.0.lock().unwrap()
        }

        fn answering(&self) -> Result<MutexGuard<'_, State>, CoreError> {
            let state = self.state();
            if state.refusing {
                return Err(CoreError::KeyStore(
                    "the keychain failed with status -34018".to_string(),
                ));
            }
            Ok(state)
        }

        fn remove_passcode(&self) {
            let mut state = self.state();
            state.without_lock = true;
            state.items.clear();
        }

        fn set_passcode(&self) {
            self.state().without_lock = false;
        }

        fn writes(&self) -> usize {
            self.state().writes
        }

        fn holds(&self, account: &str) -> bool {
            self.state().items.contains_key(account)
        }

        fn is_empty(&self) -> bool {
            self.state().items.is_empty()
        }

        fn lock(&self, dir: &Path) -> Arc<DeviceLock> {
            DeviceLock::new(Box::new(ItemSafe::new(self.clone(), dir)), dir)
        }

        fn vault(&self, dir: &Path) -> DeviceKeyVault {
            let store = Box::new(LockStore::new(self.lock(dir)));
            DeviceKeyVault::new(Box::new(SelectedStore::new(dir, Some(store))))
        }

        fn passwords(&self, dir: &Path) -> LockShelf {
            LockShelf::of_passwords(self.lock(dir))
        }
    }

    impl Items for FakeItems {
        fn has_lock(&self) -> Result<bool, CoreError> {
            Ok(!self.state().without_lock)
        }

        fn read(&self, account: &str) -> Result<Option<Secret>, CoreError> {
            let state = self.answering()?;
            match state.items.get(account) {
                None => Ok(None),
                Some(_) if state.closed => Err(CoreError::KeyLocked),
                Some(secret) => Ok(Some(Secret::new(secret.clone()))),
            }
        }

        fn write(&self, account: &str, secret: &[u8]) -> Result<(), CoreError> {
            self.state().writes += 1;
            let mut state = self.answering()?;
            if state.closed {
                return Err(CoreError::KeyLocked);
            }
            if state.without_lock {
                return Err(CoreError::KeyStore("no passcode".to_string()));
            }
            state.items.insert(account.to_string(), secret.to_vec());
            Ok(())
        }

        fn remove(&self, account: &str) -> Result<(), CoreError> {
            self.answering()?.items.remove(account);
            Ok(())
        }
    }

    fn record(dir: &Path) -> PathBuf {
        dir.join("device_lock.drover")
    }

    #[test]
    fn a_removed_passcode_makes_the_key_unreadable_and_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.vault(dir.path()).create(None, false).unwrap();
        items.remove_passcode();
        let writes = items.writes();

        let vault = items.vault(dir.path());
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyExists)
        ));
        assert_eq!(items.writes(), writes);
        assert!(items.is_empty() && record(dir.path()).exists());
        assert!(!dir.path().join("device_key").exists());
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
    }

    #[test]
    fn a_passcode_set_again_does_not_bring_the_erased_key_back() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        let created = items.vault(dir.path()).create(None, false).unwrap();
        items.remove_passcode();
        items.set_passcode();

        let vault = items.vault(dir.path());
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyExists)
        ));
        assert!(items.is_empty());
        let replaced = vault.create(None, true).unwrap();
        assert_eq!(replaced.state, KeyState::Ready);
        assert_eq!(replaced.storage, "keyring");
        assert_ne!(replaced.public_key, created.public_key);
        let kept = items.vault(dir.path()).status().unwrap();
        assert_eq!(kept.state, KeyState::Ready);
        assert_eq!(kept.public_key, replaced.public_key);
    }

    #[test]
    fn a_keychain_that_refuses_leads_to_a_passphrase_file() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.state().refusing = true;

        let vault = items.vault(dir.path());
        let status = vault.status().unwrap();
        assert_eq!(status.state, KeyState::Missing);
        assert!(status.needs_passphrase && !status.device_lock);
        let created = vault.create(Some(PASSPHRASE), false).unwrap();
        assert_eq!(created.storage, "passphrase");
        assert!(dir.path().join("device_key").exists());
        assert_eq!(items.writes(), 0);
        assert!(!record(dir.path()).exists());
    }

    #[test]
    fn a_keychain_that_refuses_a_kept_key_is_an_error_not_an_erasure() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.vault(dir.path()).create(None, false).unwrap();
        items.state().refusing = true;

        let vault = items.vault(dir.path());
        assert!(matches!(vault.status(), Err(CoreError::KeyStore(_))));
        assert!(matches!(
            vault.create(None, true),
            Err(CoreError::KeyStore(_))
        ));
        assert!(items.holds(DEVICE_KEY) && record(dir.path()).exists());
        assert!(!dir.path().join("device_key").exists());
    }

    #[test]
    fn a_passcode_set_before_any_key_exists_puts_the_key_in_the_keychain() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.remove_passcode();

        let vault = items.vault(dir.path());
        let without = vault.status().unwrap();
        assert_eq!(without.state, KeyState::Missing);
        assert!(without.needs_passphrase && !without.device_lock);

        items.set_passcode();
        let with = vault.status().unwrap();
        assert_eq!(with.state, KeyState::Missing);
        assert!(!with.needs_passphrase && with.device_lock);
        assert_eq!(vault.create(None, false).unwrap().storage, "keyring");
        assert!(items.holds(DEVICE_KEY) && items.holds(WITNESS));
    }

    #[test]
    fn a_cancelled_approval_leaves_nothing_and_a_kept_key_only_locked() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.state().closed = true;

        let vault = items.vault(dir.path());
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyLocked)
        ));
        assert!(items.is_empty() && !record(dir.path()).exists());

        items.state().closed = false;
        vault.create(None, false).unwrap();
        items.state().closed = true;
        let locked = items.vault(dir.path()).status().unwrap();
        assert_eq!(locked.state, KeyState::Locked);
        assert!(locked.device_lock && !locked.needs_passphrase);
    }

    #[test]
    fn a_key_without_its_record_is_found_and_then_seen_erased() {
        let before = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        let created = items.vault(before.path()).create(None, false).unwrap();

        let reinstalled = tempfile::tempdir().unwrap();
        let data = reinstalled.path().join("data");
        let found = items.vault(&data).status().unwrap();
        assert_eq!(found.state, KeyState::Ready);
        assert_eq!(found.public_key, created.public_key);
        assert!(record(&data).exists());

        items.remove_passcode();
        items.set_passcode();
        let erased = items.vault(&data).status().unwrap();
        assert_eq!(erased.state, KeyState::Unreadable);
    }

    #[test]
    fn a_password_is_kept_again_after_an_erasure_only_with_a_passcode() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        let passwords = items.passwords(dir.path());
        passwords.save("machine", b"first").unwrap();
        items.remove_passcode();

        assert_eq!(passwords.takes_secrets(), Some(false));
        assert!(matches!(
            passwords.save("machine", b"second"),
            Err(CoreError::KeyStore(_))
        ));
        assert!(items.is_empty() && record(dir.path()).exists());
        assert!(passwords.load("machine").unwrap().is_none());

        items.set_passcode();
        assert_eq!(passwords.takes_secrets(), Some(true));
        passwords.save("machine", PASSWORD.as_bytes()).unwrap();
        let read = passwords.load("machine").unwrap().unwrap();
        assert_eq!(read.as_slice(), PASSWORD.as_bytes());

        let reinstalled = tempfile::tempdir().unwrap();
        let found = items.passwords(reinstalled.path()).load("machine").unwrap();
        assert_eq!(found.unwrap().as_slice(), PASSWORD.as_bytes());
    }

    #[test]
    fn a_key_under_a_passphrase_moves_to_the_keychain_and_loses_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("device_key");
        let created = DeviceKeyVault::new(Box::new(SelectedStore::new(dir.path(), None)))
            .create(Some(PASSPHRASE), false)
            .unwrap();

        let items = FakeItems::default();
        let vault = items.vault(dir.path());
        vault.unlock(PASSPHRASE).unwrap();
        vault.move_to_device_lock().unwrap();
        assert!(items.holds(DEVICE_KEY) && file.exists());

        let next_start = items.vault(dir.path());
        let opened = next_start.unlock("").unwrap();
        assert_eq!(opened.storage, "keyring");
        assert_eq!(opened.public_key, created.public_key);
        assert!(!file.exists());
    }

    #[test]
    fn a_passcode_removed_after_a_cancelled_creation_leaves_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.state().closed = true;
        let running = items.vault(dir.path());
        assert!(matches!(
            running.create(None, false),
            Err(CoreError::KeyLocked)
        ));
        items.remove_passcode();

        for vault in [&running, &items.vault(dir.path())] {
            let status = vault.status().unwrap();
            assert_eq!(status.state, KeyState::Missing);
            assert!(status.needs_passphrase && !status.device_lock);
        }
        let created = running.create(Some(PASSPHRASE), false).unwrap();
        assert_eq!(created.storage, "passphrase");
    }

    #[test]
    fn a_key_kept_without_its_record_is_still_seen_erased() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.vault(dir.path()).create(None, false).unwrap();
        std::fs::remove_file(dir.path().join("device_key.storage")).unwrap();
        items.remove_passcode();

        let vault = items.vault(dir.path());
        assert_eq!(vault.status().unwrap().state, KeyState::Unreadable);
        assert!(matches!(
            vault.create(None, false),
            Err(CoreError::KeyExists)
        ));
    }

    #[test]
    fn a_move_never_writes_over_another_key_in_the_keychain() {
        let before = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        let first = items.vault(before.path()).create(None, false).unwrap();

        let reinstalled = tempfile::tempdir().unwrap();
        items.state().refusing = true;
        let second = items
            .vault(reinstalled.path())
            .create(Some(PASSPHRASE), false)
            .unwrap();
        items.state().refusing = false;
        let writes = items.writes();

        let vault = items.vault(reinstalled.path());
        vault.unlock(PASSPHRASE).unwrap();
        items.state().closed = true;
        assert!(matches!(
            vault.move_to_device_lock(),
            Err(CoreError::KeyLocked)
        ));
        items.state().closed = false;
        assert!(matches!(
            vault.move_to_device_lock(),
            Err(CoreError::KeyStore(_))
        ));
        assert_eq!(items.writes(), writes);

        let next_start = items.vault(reinstalled.path());
        let opened = next_start.unlock(PASSPHRASE).unwrap();
        assert_eq!(opened.storage, "passphrase");
        assert_eq!(opened.public_key, second.public_key);
        let elsewhere = tempfile::tempdir().unwrap();
        let untouched = items.vault(elsewhere.path()).status().unwrap();
        assert_eq!(untouched.public_key, first.public_key);
    }

    #[test]
    fn the_record_of_the_keychain_storage_holds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let items = FakeItems::default();
        items.vault(dir.path()).create(None, false).unwrap();
        assert_eq!(std::fs::metadata(record(dir.path())).unwrap().len(), 0);
    }
}
