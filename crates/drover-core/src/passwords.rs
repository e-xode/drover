use crate::error::CoreError;
use crate::keys::Secret;
use crate::machines::Machine;
use crate::shelf::KeyShelf;
use serde::de::Error;
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};
use zeroize::Zeroizing;

const LONGEST: usize = 1024;

#[derive(Clone)]
pub struct Password(Zeroizing<String>);

impl Password {
    pub fn new(typed: String) -> Result<Self, CoreError> {
        let typed = Zeroizing::new(typed);
        if typed.is_empty() || typed.len() > LONGEST || typed.contains(['\r', '\n', '\0']) {
            return Err(CoreError::InvalidInput("password".to_string()));
        }
        Ok(Self(typed))
    }

    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password(redacted)")
    }
}

impl<'de> Deserialize<'de> for Password {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let refused = || D::Error::custom("invalid input: password");
        let typed = String::deserialize(deserializer).map_err(|_| refused())?;
        Self::new(typed).map_err(|_| refused())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Destination {
    host: String,
    port: u16,
    user: String,
    fingerprint: String,
}

impl Destination {
    pub(crate) fn of(machine: &Machine) -> Self {
        Self {
            host: machine.host.clone(),
            port: machine.port,
            user: machine.user.clone(),
            fingerprint: machine.host_key_fingerprint.clone(),
        }
    }

    fn is_verified(&self) -> bool {
        !self.fingerprint.is_empty()
    }

    fn heading(&self) -> Vec<u8> {
        let port = self.port.to_string();
        [self.host.as_str(), &port, &self.user, &self.fingerprint, ""]
            .join("\0")
            .into_bytes()
    }

    fn stored(&self, password: &Password) -> Secret {
        let heading = self.heading();
        let typed = password.reveal().as_bytes();
        let mut stored = Zeroizing::new(Vec::with_capacity(heading.len() + typed.len()));
        stored.extend_from_slice(&heading);
        stored.extend_from_slice(typed);
        stored
    }

    fn password_in(&self, stored: &[u8]) -> Result<Option<Password>, CoreError> {
        let Some(typed) = stored.strip_prefix(self.heading().as_slice()) else {
            return Ok(None);
        };
        let typed = std::str::from_utf8(typed).map_err(|_| CoreError::PasswordStore)?;
        Password::new(typed.to_string())
            .map(Some)
            .map_err(|_| CoreError::PasswordStore)
    }
}

struct Bound {
    destination: Destination,
    password: Password,
}

#[derive(Default)]
pub(crate) struct PasswordBook {
    shelf: Option<Box<dyn KeyShelf>>,
    held: Mutex<HashMap<String, Bound>>,
}

fn written(shelf: &dyn KeyShelf, id: &str, stored: &[u8]) -> Result<(), CoreError> {
    let saved = shelf.save(id, stored);
    if matches!(saved, Err(CoreError::KeyLocked)) {
        return saved;
    }
    match saved.and_then(|()| shelf.load(id)) {
        Ok(Some(kept)) if kept.as_slice() == stored => Ok(()),
        Err(CoreError::KeyLocked) => {
            shelf.delete(id).map_err(|_| CoreError::PasswordStore)?;
            Err(CoreError::KeyLocked)
        }
        _ => {
            shelf.delete(id).map_err(|_| CoreError::PasswordStore)?;
            Err(CoreError::PasswordStore)
        }
    }
}

impl PasswordBook {
    pub(crate) fn on(shelf: Box<dyn KeyShelf>) -> Self {
        Self {
            shelf: Some(shelf),
            held: Mutex::default(),
        }
    }

    pub(crate) fn shelf(&self) -> Option<&dyn KeyShelf> {
        self.shelf.as_deref()
    }

    fn held(&self) -> Result<MutexGuard<'_, HashMap<String, Bound>>, CoreError> {
        self.held.lock().map_err(|_| CoreError::PasswordStore)
    }

    pub(crate) fn keep(
        &self,
        id: &str,
        destination: Destination,
        password: Password,
        stores: bool,
    ) -> Result<bool, CoreError> {
        let mut held = self.held()?;
        let shelf = self.shelf().filter(|_| stores && destination.is_verified());
        if let Some(shelf) = shelf {
            written(shelf, id, &destination.stored(&password))?;
        }
        let stored = shelf.is_some();
        let bound = Bound {
            destination,
            password,
        };
        held.insert(id.to_string(), bound);
        Ok(stored)
    }

    pub(crate) fn typed(
        &self,
        id: &str,
        destination: &Destination,
    ) -> Result<Option<Password>, CoreError> {
        let held = self.held()?;
        let bound = held
            .get(id)
            .filter(|bound| bound.destination == *destination);
        Ok(bound.map(|bound| bound.password.clone()))
    }

    pub(crate) fn load(
        &self,
        id: &str,
        destination: &Destination,
        refused: bool,
        stores: impl FnOnce() -> bool,
    ) -> Result<Option<Password>, CoreError> {
        if let Some(password) = self.typed(id, destination)? {
            return Ok(Some(password));
        }
        if refused || !destination.is_verified() {
            return Ok(None);
        }
        let mut held = self.held()?;
        let Some(shelf) = self.shelf() else {
            return Ok(None);
        };
        let stored = match shelf.load(id) {
            Ok(Some(stored)) => stored,
            Ok(None) => return Ok(None),
            Err(CoreError::KeyLocked) => return Err(CoreError::KeyLocked),
            Err(_) if !stores() => return Ok(None),
            Err(_) => return Err(CoreError::PasswordStore),
        };
        let Some(password) = destination.password_in(&stored)? else {
            let _ = shelf.delete(id);
            return Ok(None);
        };
        let bound = Bound {
            destination: destination.clone(),
            password: password.clone(),
        };
        held.insert(id.to_string(), bound);
        Ok(Some(password))
    }

    pub(crate) fn forget(
        &self,
        id: &str,
        stores: impl FnOnce() -> bool,
    ) -> Result<bool, CoreError> {
        let mut held = self.held()?;
        held.remove(id);
        let deleted = self.shelf().map_or(Ok(()), |shelf| shelf.delete(id));
        match deleted {
            Ok(()) => Ok(true),
            Err(_) if stores() => Err(CoreError::PasswordStore),
            Err(_) => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPED: &str = "made-up password";

    fn read(json: &str) -> Result<Password, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn a_password_has_one_to_1024_bytes_and_neither_line_break_nor_nul() {
        for typed in ["a", TYPED, " spaced ", &"a".repeat(1024), &"é".repeat(512)] {
            assert_eq!(Password::new(typed.to_string()).unwrap().reveal(), typed);
        }
        for typed in [
            "",
            "a\nb",
            "a\rb",
            "a\0b",
            &"a".repeat(1025),
            &"é".repeat(513),
        ] {
            let refused = Password::new(typed.to_string()).unwrap_err();
            assert_eq!(refused.to_string(), "invalid input: password");
        }
    }

    fn destination(change: impl FnOnce(&mut Destination)) -> Destination {
        let mut destination = Destination {
            host: "dev.example.test".to_string(),
            port: 22,
            user: "demo".to_string(),
            fingerprint: "SHA256:made-up".to_string(),
        };
        change(&mut destination);
        destination
    }

    #[test]
    fn a_stored_password_is_read_back_only_for_the_destination_it_was_typed_for() {
        let typed_for = destination(|_| {});
        let stored = typed_for.stored(&Password::new(TYPED.to_string()).unwrap());
        let read = typed_for.password_in(&stored).unwrap().unwrap();
        assert_eq!(read.reveal(), TYPED);

        let others: [fn(&mut Destination); 6] = [
            |other| other.host = "moved.example.test".to_string(),
            |other| other.port = 2,
            |other| other.port = 222,
            |other| other.user = "other".to_string(),
            |other| other.fingerprint = "SHA256:other".to_string(),
            |other| other.fingerprint.clear(),
        ];
        for other in others {
            assert!(destination(other).password_in(&stored).unwrap().is_none());
        }
    }

    #[test]
    fn a_write_refused_by_a_locked_store_erases_no_password() {
        let dir = tempfile::tempdir().unwrap();
        let lock = crate::fake_lock::FakeLock::default();
        let shelf = lock.password_shelf(dir.path());
        written(shelf.as_ref(), "machine", b"old").unwrap();

        lock.close();
        let refused = written(shelf.as_ref(), "machine", b"new");
        assert!(matches!(refused, Err(CoreError::KeyLocked)));
        lock.open();
        assert_eq!(shelf.load("machine").unwrap().unwrap().as_slice(), b"old");
    }

    #[test]
    fn debug_output_never_shows_a_password() {
        let password = Password::new(TYPED.to_string()).unwrap();
        assert_eq!(format!("{password:?}"), "Password(redacted)");
        assert_eq!(format!("{:?}", Some(password)), "Some(Password(redacted))");
    }

    #[test]
    fn a_password_read_from_the_interface_is_checked_and_never_quoted_back() {
        assert_eq!(read(r#""made-up password""#).unwrap().reveal(), TYPED);
        for json in ["4815162342", r#""4815162342\n""#, r#"["4815162342"]"#] {
            let said = read(json).unwrap_err().to_string();
            assert!(said.contains("invalid input: password"), "{said}");
            assert!(!said.contains("4815162342"), "{said}");
        }
    }
}
