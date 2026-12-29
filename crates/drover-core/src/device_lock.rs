use crate::error::CoreError;
use crate::keys::{Secret, SecretStore};
use crate::shelf::KeyShelf;
use android_native_keyring_store::Store;
use keyring_core::api::CredentialStoreApi;
use keyring_core::{Entry, Error};
use std::collections::HashMap;
use std::sync::Arc;
use zeroize::Zeroizing;

const STORE_NAME: &str = "drover";
const SERVICE: &str = "dev.exode.drover";
const DEVICE_KEY: &str = "device-key";
const OPEN_SECONDS: &str = "30";

enum Opening {
    Open(Arc<Store>),
    Erased,
    Unavailable,
}

fn configuration() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("name", STORE_NAME),
        ("user-auth-required", "true"),
        ("user-auth-timeout", OPEN_SECONDS),
    ])
}

fn open() -> Opening {
    match Store::new_with_configuration(&configuration()) {
        Ok(store) => Opening::Open(store),
        Err(Error::BadStoreFormat(_)) => Opening::Erased,
        Err(_) => Opening::Unavailable,
    }
}

fn unavailable() -> CoreError {
    CoreError::KeyStore("no storage under the lock of this device".to_string())
}

fn failure(err: Error) -> CoreError {
    match err {
        Error::NoStorageAccess(_) => CoreError::KeyLocked,
        Error::BadStoreFormat(_) => CoreError::KeysErased,
        Error::TooLong(..) => CoreError::KeyTooLarge,
        Error::BadDataFormat(..) => {
            CoreError::KeyStore("a stored key cannot be decrypted".to_string())
        }
        _ => CoreError::KeyStore("the storage under the lock of this device failed".to_string()),
    }
}

fn entry(store: &Store, account: &str) -> Result<Entry, CoreError> {
    store.build(SERVICE, account, None).map_err(failure)
}

fn read(store: &Store, account: &str) -> Result<Option<Secret>, CoreError> {
    match entry(store, account)?.get_secret() {
        Ok(secret) => Ok(Some(Zeroizing::new(secret))),
        Err(Error::NoEntry) => Ok(None),
        Err(err) => Err(failure(err)),
    }
}

fn write(store: &Store, account: &str, secret: &[u8]) -> Result<(), CoreError> {
    entry(store, account)?.set_secret(secret).map_err(failure)
}

fn remove(store: &Store, account: &str) -> Result<(), CoreError> {
    match entry(store, account)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(err) => Err(failure(err)),
    }
}

fn forget_erased() -> Result<(), CoreError> {
    match open() {
        Opening::Erased => Store::delete(&configuration()).map(drop).map_err(failure),
        Opening::Open(_) | Opening::Unavailable => Ok(()),
    }
}

pub struct LockStore;

impl SecretStore for LockStore {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        match open() {
            Opening::Open(store) => read(&store, DEVICE_KEY),
            Opening::Erased => Err(CoreError::KeysErased),
            Opening::Unavailable => Err(unavailable()),
        }
    }

    fn save(&self, secret: &[u8]) -> Result<(), CoreError> {
        match open() {
            Opening::Open(store) => write(&store, DEVICE_KEY, secret),
            Opening::Erased => Err(CoreError::KeysErased),
            Opening::Unavailable => Err(unavailable()),
        }
    }

    fn delete(&self) -> Result<(), CoreError> {
        match open() {
            Opening::Open(store) => remove(&store, DEVICE_KEY),
            Opening::Erased => Ok(()),
            Opening::Unavailable => Err(unavailable()),
        }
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
        matches!(open(), Opening::Open(_))
    }

    fn forget_erased(&self) -> Result<(), CoreError> {
        forget_erased()
    }
}

pub struct LockShelf;

fn machine_key(name: &str) -> String {
    format!("machine-key/{name}")
}

impl KeyShelf for LockShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        match open() {
            Opening::Open(store) => read(&store, &machine_key(name)),
            Opening::Erased => Ok(None),
            Opening::Unavailable => Err(unavailable()),
        }
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        forget_erased()?;
        match open() {
            Opening::Open(store) => write(&store, &machine_key(name), secret),
            Opening::Erased => Err(CoreError::KeysErased),
            Opening::Unavailable => Err(unavailable()),
        }
    }

    fn delete(&self, name: &str) -> Result<(), CoreError> {
        match open() {
            Opening::Open(store) => remove(&store, &machine_key(name)),
            Opening::Erased | Opening::Unavailable => Ok(()),
        }
    }

    fn opens_with_device_lock(&self) -> bool {
        true
    }
}
