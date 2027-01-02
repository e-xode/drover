use drover_core::keys::Secret;
use drover_core::CoreError;

pub const MAX_KEY: usize = 512;
const VOICE_ACCOUNT: &str = "voice-key";
const SPEECH_ACCOUNT: &str = "speech-key";

pub trait KeyCell: Send + Sync {
    fn load(&self) -> Result<Option<Secret>, CoreError>;
    fn save(&self, key: &[u8]) -> Result<(), CoreError>;
    fn clear(&self) -> Result<(), CoreError>;
}

pub fn check_key(key: &[u8]) -> Result<(), CoreError> {
    let sized = (1..=MAX_KEY).contains(&key.len());
    if sized && key.iter().all(u8::is_ascii_graphic) {
        Ok(())
    } else {
        Err(CoreError::InvalidInput("key".to_string()))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct KeychainCell(drover_core::keys::KeyringStore);

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl KeychainCell {
    pub fn new(identifier: &str) -> Self {
        Self::at(identifier, VOICE_ACCOUNT)
    }

    pub fn speech(identifier: &str) -> Self {
        Self::at(identifier, SPEECH_ACCOUNT)
    }

    fn at(identifier: &str, account: &str) -> Self {
        Self(drover_core::keys::KeyringStore::new(identifier, account))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl KeyCell for KeychainCell {
    fn load(&self) -> Result<Option<Secret>, CoreError> {
        drover_core::keys::SecretStore::load(&self.0)
    }

    fn save(&self, key: &[u8]) -> Result<(), CoreError> {
        drover_core::keys::SecretStore::save(&self.0, key)
    }

    fn clear(&self) -> Result<(), CoreError> {
        drover_core::keys::SecretStore::delete(&self.0)
    }
}

#[cfg(target_os = "ios")]
pub use apple::AppleCell;

#[cfg(target_os = "ios")]
mod apple {
    use super::KeyCell;
    use drover_apple::{AppleError, Protection};
    use drover_core::keys::Secret;
    use drover_core::CoreError;

    const SERVICE: &str = "drover-voice";

    pub struct AppleCell(&'static str);

    impl AppleCell {
        pub const VOICE: Self = Self(super::VOICE_ACCOUNT);
        pub const SPEECH: Self = Self(super::SPEECH_ACCOUNT);
    }

    fn failure(err: AppleError) -> CoreError {
        CoreError::KeyStore(format!(
            "the storage of the voice service key failed: {err}"
        ))
    }

    impl KeyCell for AppleCell {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            drover_apple::read(SERVICE, self.0).map_err(failure)
        }

        fn save(&self, key: &[u8]) -> Result<(), CoreError> {
            drover_apple::write(SERVICE, self.0, key, Protection::Unlocked).map_err(failure)
        }

        fn clear(&self) -> Result<(), CoreError> {
            drover_apple::remove(SERVICE, self.0).map_err(failure)
        }
    }
}

#[cfg(target_os = "android")]
pub use android::AndroidCell;

#[cfg(target_os = "android")]
mod android {
    use super::KeyCell;
    use android_native_keyring_store::Store;
    use drover_core::keys::Secret;
    use drover_core::CoreError;
    use keyring_core::api::CredentialStoreApi;
    use keyring_core::{Entry, Error};
    use std::collections::HashMap;
    use zeroize::Zeroizing;

    const STORE: &str = "drover-voice";

    pub struct AndroidCell(&'static str);

    impl AndroidCell {
        pub const VOICE: Self = Self(super::VOICE_ACCOUNT);
        pub const SPEECH: Self = Self(super::SPEECH_ACCOUNT);

        fn entry(&self) -> Result<Entry, CoreError> {
            Store::new_with_configuration(&HashMap::from([("name", STORE)]))
                .map_err(failure)?
                .build(STORE, self.0, None)
                .map_err(failure)
        }
    }

    fn failure(_err: Error) -> CoreError {
        CoreError::KeyStore("the storage of the voice service key failed".to_string())
    }

    impl KeyCell for AndroidCell {
        fn load(&self) -> Result<Option<Secret>, CoreError> {
            match self.entry()?.get_secret() {
                Ok(key) => Ok(Some(Zeroizing::new(key))),
                Err(Error::NoEntry) => Ok(None),
                Err(err) => Err(failure(err)),
            }
        }

        fn save(&self, key: &[u8]) -> Result<(), CoreError> {
            self.entry()?.set_secret(key).map_err(failure)
        }

        fn clear(&self) -> Result<(), CoreError> {
            match self.entry()?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(err) => Err(failure(err)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_visible_ascii_of_a_bounded_length() {
        assert!(check_key(b"k").is_ok());
        assert!(check_key(&[b'k'; MAX_KEY]).is_ok());
        for key in [
            &b""[..],
            &[b'k'; MAX_KEY + 1],
            b"a key",
            b"key\n",
            "cl\u{e9}".as_bytes(),
        ] {
            assert!(check_key(key).is_err());
        }
    }
}
