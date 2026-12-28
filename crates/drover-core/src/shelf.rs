use crate::error::CoreError;
use crate::keys::Secret;

const NAME_MAX: usize = 40;
const FALLBACK_NAME: &str = "key";

pub trait KeyShelf: Send + Sync {
    fn load(&self, name: &str) -> Result<Option<Secret>, CoreError>;
    fn save(&self, name: &str, secret: &[u8]) -> Result<(), CoreError>;
    fn delete(&self, name: &str) -> Result<(), CoreError>;
}

#[cfg(feature = "keyring-store")]
pub struct KeychainShelf {
    service: String,
}

#[cfg(feature = "keyring-store")]
impl KeychainShelf {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_string(),
        }
    }

    fn entry(&self, name: &str) -> crate::keys::KeyringStore {
        crate::keys::KeyringStore::new(&self.service, &format!("machine-key/{name}"))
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
