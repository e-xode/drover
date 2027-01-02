use crate::device_lock::{DeviceLock, LockShelf, LockStore, Safe};
use crate::error::CoreError;
use crate::keys::{Secret, SecretStore};
use crate::shelf::KeyShelf;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Kept {
    has_its_key: bool,
    in_use: bool,
    entries: HashMap<String, Vec<u8>>,
}

#[derive(Default)]
struct State {
    closed: bool,
    without_lock: bool,
    damaging: bool,
    closing_after_a_write: bool,
    stores: HashMap<String, Kept>,
}

fn no_lock() -> CoreError {
    CoreError::KeyStore("no secure lock".to_string())
}

impl State {
    fn open(&mut self, store: &str) -> Result<(), CoreError> {
        let without_lock = self.without_lock;
        let kept = self.stores.entry(store.to_string()).or_default();
        if kept.in_use {
            return Ok(());
        }
        if !kept.has_its_key && !kept.entries.is_empty() {
            return Err(CoreError::KeysErased);
        }
        if !kept.has_its_key && without_lock {
            return Err(no_lock());
        }
        kept.has_its_key = true;
        kept.in_use = true;
        Ok(())
    }

    fn in_use(&mut self, store: &str) -> Result<&mut Kept, CoreError> {
        self.stores
            .get_mut(store)
            .filter(|kept| kept.in_use)
            .ok_or_else(no_lock)
    }

    fn with_its_key(&mut self, store: &str) -> Result<&mut Kept, CoreError> {
        let kept = self.in_use(store)?;
        if !kept.has_its_key {
            return Err(CoreError::KeysErased);
        }
        Ok(kept)
    }
}

#[derive(Clone, Default)]
pub struct FakeLock(Arc<Mutex<State>>);

impl FakeLock {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    pub fn close(&self) {
        self.state().closed = true;
    }

    pub fn open(&self) {
        self.state().closed = false;
    }

    pub fn erase(&self) {
        for kept in self.state().stores.values_mut() {
            kept.has_its_key = false;
        }
    }

    pub fn restart(&self) {
        for kept in self.state().stores.values_mut() {
            kept.in_use = false;
        }
    }

    pub fn lose(&self, account: &str) {
        for kept in self.state().stores.values_mut() {
            kept.entries.remove(account);
        }
    }

    pub fn damage_writes(&self) {
        self.state().damaging = true;
    }

    pub fn close_after_the_next_write(&self) {
        self.state().closing_after_a_write = true;
    }

    pub fn set_without_lock(&self, without: bool) {
        self.state().without_lock = without;
    }

    pub fn holds(&self, account: &str) -> bool {
        self.state()
            .stores
            .values()
            .any(|kept| kept.entries.contains_key(account))
    }

    pub fn is_empty(&self) -> bool {
        self.state()
            .stores
            .values()
            .all(|kept| kept.entries.is_empty())
    }

    fn lock(&self, dir: &Path) -> Arc<DeviceLock> {
        DeviceLock::new(Box::new(self.clone()), dir)
    }

    pub fn store(&self, dir: &Path) -> Box<dyn SecretStore> {
        Box::new(LockStore::new(self.lock(dir)))
    }

    pub fn shelf(&self, dir: &Path) -> Box<dyn KeyShelf> {
        Box::new(LockShelf::new(self.lock(dir)))
    }

    pub fn password_shelf(&self, dir: &Path) -> Box<dyn KeyShelf> {
        Box::new(LockShelf::of_passwords(self.lock(dir)))
    }
}

impl Safe for FakeLock {
    fn open(&self, store: &str) -> Result<(), CoreError> {
        self.state().open(store)
    }

    fn keeps_its_key(&self, store: &str) -> bool {
        self.state()
            .stores
            .get(store)
            .is_some_and(|kept| kept.has_its_key)
    }

    fn accounts(&self, store: &str) -> Result<Vec<String>, CoreError> {
        Ok(self
            .state()
            .in_use(store)?
            .entries
            .keys()
            .cloned()
            .collect())
    }

    fn read(&self, store: &str, account: &str) -> Result<Option<Secret>, CoreError> {
        let mut state = self.state();
        let closed = state.closed;
        match state.with_its_key(store)?.entries.get(account) {
            None => Ok(None),
            Some(_) if closed => Err(CoreError::KeyLocked),
            Some(secret) => Ok(Some(Secret::new(secret.clone()))),
        }
    }

    fn write(&self, store: &str, account: &str, secret: &[u8]) -> Result<(), CoreError> {
        let mut state = self.state();
        let (closed, damaging) = (state.closed, state.damaging);
        let kept = state.with_its_key(store)?;
        if closed {
            return Err(CoreError::KeyLocked);
        }
        let written = if damaging {
            b"damaged".as_slice()
        } else {
            secret
        };
        kept.entries.insert(account.to_string(), written.to_vec());
        if std::mem::take(&mut state.closing_after_a_write) {
            state.closed = true;
        }
        Ok(())
    }

    fn remove(&self, store: &str, account: &str) -> Result<(), CoreError> {
        self.state().in_use(store)?.entries.remove(account);
        Ok(())
    }

    fn discard(&self, store: &str) -> Result<(), CoreError> {
        let mut state = self.state();
        if state.stores.get(store).is_some_and(|kept| kept.in_use) {
            return Err(CoreError::KeyStore("the store is in use".to_string()));
        }
        state.stores.remove(store);
        Ok(())
    }
}
