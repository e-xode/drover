use crate::error::CoreError;
use crate::keys::Secret;
use std::collections::HashMap;
use std::sync::Mutex;

const NAME_MAX: usize = 40;
const FALLBACK_NAME: &str = "key";
pub(crate) const KEY_ACCOUNT: &str = "machine-key";
pub(crate) const PASSWORD_ACCOUNT: &str = "machine-password";
#[cfg(feature = "keyring-store")]
const PROBE: &str = "probe";

pub trait KeyShelf: Send + Sync {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError>;
    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError>;
    fn delete(&self, name: &str) -> Result<(), CoreError>;
    fn opens_with_device_lock(&self) -> bool {
        false
    }
    fn takes_secrets(&self) -> Option<bool> {
        None
    }
}

pub struct RememberingShelf {
    shelf: Box<dyn KeyShelf>,
    read: Mutex<HashMap<String, Secret>>,
}

impl RememberingShelf {
    pub fn new(shelf: Box<dyn KeyShelf>) -> Self {
        Self {
            shelf,
            read: Mutex::new(HashMap::new()),
        }
    }

    fn read(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Secret>>, CoreError> {
        self.read
            .lock()
            .map_err(|_| CoreError::KeyStore("key storage state is unavailable".to_string()))
    }
}

impl KeyShelf for RememberingShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        if let Some(secret) = self.read()?.get(name) {
            return Ok(Some(secret.clone()));
        }
        let loaded = self.shelf.load(name)?;
        if let Some(secret) = &loaded {
            self.read()?.insert(name.to_string(), secret.clone());
        }
        Ok(loaded)
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        self.read()?.remove(name);
        self.shelf.save(name, secret)
    }

    fn delete(&self, name: &str) -> Result<(), CoreError> {
        self.read()?.remove(name);
        self.shelf.delete(name)
    }

    fn opens_with_device_lock(&self) -> bool {
        self.shelf.opens_with_device_lock()
    }

    fn takes_secrets(&self) -> Option<bool> {
        self.shelf.takes_secrets()
    }
}

#[cfg(feature = "keyring-store")]
pub struct KeychainShelf {
    service: String,
    kind: &'static str,
}

#[cfg(feature = "keyring-store")]
impl KeychainShelf {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
            kind: KEY_ACCOUNT,
        }
    }

    pub fn of_passwords(service: &str) -> Self {
        Self {
            service: service.to_string(),
            kind: PASSWORD_ACCOUNT,
        }
    }

    fn entry(&self, name: &str) -> crate::keys::KeyringStore {
        crate::keys::KeyringStore::new(&self.service, &format!("{}/{name}", self.kind))
    }
}

#[cfg(feature = "keyring-store")]
impl KeyShelf for KeychainShelf {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
        use crate::keys::SecretStore;
        self.entry(name).load()
    }

    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
        use crate::keys::SecretStore;
        self.entry(name).save(secret)
    }

    fn delete(&self, name: &str) -> Result<(), CoreError> {
        use crate::keys::SecretStore;
        self.entry(name).delete()
    }

    fn takes_secrets(&self) -> Option<bool> {
        self.load(PROBE).is_ok().then_some(true)
    }
}

pub fn is_key_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

pub fn key_name(file_name: &str, taken: &[String]) -> String {
    let cleaned: String = file_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(NAME_MAX - 4)
        .collect();
    let base = match cleaned.trim_matches('.') {
        "" => FALLBACK_NAME,
        trimmed => trimmed,
    };
    let mut name = base.to_string();
    let mut number = 1;
    while taken.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
        number += 1;
        name = format!("{base}-{number}");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[derive(Default)]
    struct ClosingShelf {
        kept: Mutex<HashMap<String, Vec<u8>>>,
        closed: Arc<AtomicBool>,
    }

    impl ClosingShelf {
        fn open(&self) -> Result<(), CoreError> {
            if self.closed.load(Ordering::SeqCst) {
                Err(CoreError::KeyLocked)
            } else {
                Ok(())
            }
        }
    }

    impl KeyShelf for ClosingShelf {
        fn load(&self, name: &str) -> Result<Option<Secret>, CoreError> {
            let kept = self.kept.lock().unwrap().get(name).cloned();
            match kept {
                Some(secret) => self.open().map(|()| Some(Secret::new(secret))),
                None => Ok(None),
            }
        }
        fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError> {
            self.open()?;
            self.kept
                .lock()
                .unwrap()
                .insert(name.to_string(), secret.to_vec());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), CoreError> {
            self.kept.lock().unwrap().remove(name);
            Ok(())
        }
        fn opens_with_device_lock(&self) -> bool {
            true
        }
    }

    #[test]
    fn a_key_read_once_stays_usable_when_the_store_closes() {
        let closed = Arc::new(AtomicBool::new(false));
        let shelf = RememberingShelf::new(Box::new(ClosingShelf {
            kept: Mutex::default(),
            closed: closed.clone(),
        }));
        assert!(shelf.opens_with_device_lock());
        shelf.save("read", b"first").unwrap();
        shelf.save("unread", b"second").unwrap();
        assert_eq!(shelf.load("read").unwrap().unwrap().as_slice(), b"first");

        closed.store(true, Ordering::SeqCst);
        assert_eq!(shelf.load("read").unwrap().unwrap().as_slice(), b"first");
        assert!(matches!(shelf.load("unread"), Err(CoreError::KeyLocked)));
        assert!(shelf.load("absent").unwrap().is_none());
        assert!(matches!(
            shelf.save("read", b"third"),
            Err(CoreError::KeyLocked)
        ));
        assert!(matches!(shelf.load("read"), Err(CoreError::KeyLocked)));

        closed.store(false, Ordering::SeqCst);
        shelf.save("read", b"third").unwrap();
        assert_eq!(shelf.load("read").unwrap().unwrap().as_slice(), b"third");
        shelf.delete("read").unwrap();
        assert!(shelf.load("read").unwrap().is_none());
    }

    #[test]
    fn key_names_are_safe_and_never_collide() {
        assert_eq!(key_name("id_rsa", &[]), "id_rsa");
        assert_eq!(key_name("my key (1).ppk", &[]), "mykey1.ppk");
        assert_eq!(key_name("..", &[]), "key");
        let taken = ["ID_RSA".to_string(), "id_rsa-2".to_string()];
        assert_eq!(key_name("id_rsa", &taken), "id_rsa-3");
        assert!(is_key_name(&key_name(&"a".repeat(200), &[])));
        assert!(!is_key_name("a/b"));
    }
}
