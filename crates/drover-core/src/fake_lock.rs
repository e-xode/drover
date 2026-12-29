use crate::error::CoreError;
use crate::keys::{Secret, SecretStore};
use crate::shelf::KeyShelf;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const DEVICE_KEY: &str = "device-key";

#[derive(Default)]
struct State {
    closed: bool,
    erased: bool,
    without_lock: bool,
    damaging: bool,
    entries: HashMap<String, Vec<u8>>,
}

impl State {
    fn usable(&self) -> Result<(), CoreError> {
        if self.without_lock {
            return Err(CoreError::KeyStore("no secure lock".to_string()));
        }
        Ok(())
    }

    fn read(&self, account: &str) -> Result<Option<Secret>, CoreError> {
        match self.entries.get(account) {
            None => Ok(None),
            Some(_) if self.closed => Err(CoreError::KeyLocked),
            Some(secret) => Ok(Some(Secret::new(secret.clone()))),
        }
    }

    fn write(&mut self, account: &str, secret: &[u8]) -> Result<(), CoreError> {
        if self.closed {
            return Err(CoreError::KeyLocked);
        }
        let written = if self.damaging {
            b"damaged".as_slice()
        } else {
            secret
        };
        self.entries.insert(account.to_string(), written.to_vec());
        Ok(())
    }

    fn forget_erased(&mut self) {
        if self.erased {
            self.entries.clear();
            self.erased = false;
        }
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
        self.state().erased = true;
    }

    pub fn damage_writes(&self) {
        self.state().damaging = true;
    }

    pub fn set_without_lock(&self, without: bool) {
        self.state().without_lock = without;
    }

    pub fn holds(&self, account: &str) -> bool {
        self.state().entries.contains_key(account)
    }

    pub fn is_empty(&self) -> bool {
        self.state().entries.is_empty()
    }

    pub fn store(&self) -> Box<dyn SecretStore> {
        Box::new(FakeLockStore(self.clone()))
    }

    pub fn shelf(&self) -> Box<dyn KeyShelf> {
        Box::new(FakeLockShelf(self.clone()))
    }
}

struct FakeLockStore(FakeLock);

impl SecretStore for FakeLockStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        let state = self.0.state();
        if state.erased {
            return Err(CoreError::KeysErased);
        }
        state.usable()?;
        state.read(DEVICE_KEY)
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        let mut state = self.0.state();
        if state.erased {
            return Err(CoreError::KeysErased);
        }
        state.usable()?;
        state.write(DEVICE_KEY, secret)
    }

    fn delete(&self) -> Result<(), CoreError> {
        self.0.state().entries.remove(DEVICE_KEY);
        Ok(())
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
        let state = self.0.state();
        !state.erased && !state.without_lock
    }

    fn forget_erased(&self) -> Result<(), CoreError> {
        self.0.state().forget_erased();
        Ok(())
    }
}

struct FakeLockShelf(FakeLock);

fn machine_key(name: &str) -> String {
    format!("machine-key/{name}")
}

impl KeyShelf for FakeLockShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        let state = self.0.state();
        if state.erased {
            return Ok(None);
        }
        state.usable()?;
        state.read(&machine_key(name))
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        let mut state = self.0.state();
        state.forget_erased();
        state.usable()?;
        state.write(&machine_key(name), secret)
    }

    fn delete(&self, name: &str) -> Result<(), CoreError> {
        self.0.state().entries.remove(&machine_key(name));
        Ok(())
    }

    fn opens_with_device_lock(&self) -> bool {
        true
    }
}
