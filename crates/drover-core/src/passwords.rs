use crate::error::CoreError;
use crate::keys::Secret;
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

#[derive(Default)]
pub(crate) struct PasswordBook {
    shelf: Option<Box<dyn KeyShelf>>,
    held: Mutex<HashMap<String, Password>>,
}

fn written(shelf: &dyn KeyShelf, id: &str, password: &Password) -> Result<(), CoreError> {
    let typed = password.reveal().as_bytes();
    let kept = shelf.save(id, typed).and_then(|()| shelf.load(id));
    match kept {
        Ok(Some(kept)) if kept.as_slice() == typed => Ok(()),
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

fn read_back(secret: &Secret) -> Result<Password, CoreError> {
    let typed = std::str::from_utf8(secret).map_err(|_| CoreError::PasswordStore)?;
    Password::new(typed.to_string()).map_err(|_| CoreError::PasswordStore)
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

    fn held(&self) -> Result<MutexGuard<'_, HashMap<String, Password>>, CoreError> {
        self.held.lock().map_err(|_| CoreError::PasswordStore)
    }

    pub(crate) fn keep(&self, id: &str, password: Password, stores: bool) -> Result<(), CoreError> {
        let mut held = self.held()?;
        if let Some(shelf) = self.shelf().filter(|_| stores) {
            written(shelf, id, &password)?;
        }
        held.insert(id.to_string(), password);
        Ok(())
    }

    pub(crate) fn load(
        &self,
        id: &str,
        refused: bool,
        stores: impl FnOnce() -> bool,
    ) -> Result<Option<Password>, CoreError> {
        let mut held = self.held()?;
        if let Some(password) = held.get(id) {
            return Ok(Some(password.clone()));
        }
        if refused {
            return Ok(None);
        }
        let Some(shelf) = self.shelf() else {
            return Ok(None);
        };
        let password = match shelf.load(id) {
            Ok(Some(secret)) => read_back(&secret)?,
            Ok(None) => return Ok(None),
            Err(CoreError::KeyLocked) => return Err(CoreError::KeyLocked),
            Err(_) if !stores() => return Ok(None),
            Err(_) => return Err(CoreError::PasswordStore),
        };
        held.insert(id.to_string(), password.clone());
        Ok(Some(password))
    }

    pub(crate) fn forget(&self, id: &str, stores: impl FnOnce() -> bool) -> Result<(), CoreError> {
        let mut held = self.held()?;
        held.remove(id);
        let deleted = self.shelf().map_or(Ok(()), |shelf| shelf.delete(id));
        match deleted {
            Err(_) if stores() => Err(CoreError::PasswordStore),
            _ => Ok(()),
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
