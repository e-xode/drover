use crate::error::CoreError;
use serde::de::Error;
use serde::{Deserialize, Deserializer};
use std::fmt;
use zeroize::Zeroizing;

const LONGEST: usize = 1024;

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
