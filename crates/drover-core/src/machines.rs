use crate::error::CoreError;
use crate::shelf::is_key_name;
use crate::ssh::{parse_host_key, HostKeyInfo};
use rand::RngExt;
use serde::{Deserialize, Serialize};

pub const LABEL_MAX: usize = 64;
const DEFAULT_PORT: u16 = 22;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub host_key: String,
    pub host_key_fingerprint: String,
    pub key: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) label: String,
    pub(crate) host: String,
    #[serde(default = "default_port")]
    pub(crate) port: u16,
    pub(crate) user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) host_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) key: String,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

pub fn new_machine_id() -> String {
    let id: u64 = rand::rng().random();
    format!("{id:016x}")
}

impl Entry {
    pub(crate) fn complete(&mut self) -> bool {
        if self.label.trim().is_empty() {
            self.label = self.host.chars().take(LABEL_MAX).collect();
        }
        if !self.id.is_empty() {
            return false;
        }
        self.id = new_machine_id();
        true
    }

    pub(crate) fn to_machine(&self) -> Result<Machine, CoreError> {
        validate_host(&self.host)?;
        validate_user(&self.user)?;
        if self.port == 0 {
            return Err(CoreError::InvalidInput("port".to_string()));
        }
        if self.label.chars().count() > LABEL_MAX {
            return Err(CoreError::InvalidInput("label".to_string()));
        }
        if !self.key.is_empty() && !is_key_name(&self.key) {
            return Err(CoreError::InvalidInput("key".to_string()));
        }
        let fingerprint = match self.host_key.as_str() {
            "" => String::new(),
            line => HostKeyInfo::from_public_key(&parse_host_key(line)?)?.fingerprint,
        };
        Ok(Machine {
            id: self.id.clone(),
            label: self.label.clone(),
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            host_key: self.host_key.clone(),
            host_key_fingerprint: fingerprint,
            key: self.key.clone(),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMachine {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub host_key: String,
    #[serde(default)]
    pub key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineChange {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub host_key: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFileChoice {
    pub path: String,
    #[serde(default)]
    pub file_passphrase: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineTest {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub host_key: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub file: Option<KeyFileChoice>,
}

pub fn validate_port(port: u16) -> Result<(), CoreError> {
    if port == 0 {
        Err(CoreError::InvalidInput("port".to_string()))
    } else {
        Ok(())
    }
}

pub fn validate_host(host: &str) -> Result<(), CoreError> {
    let ok = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'));
    if ok {
        Ok(())
    } else {
        Err(CoreError::InvalidInput("host".to_string()))
    }
}

pub fn validate_user(user: &str) -> Result<(), CoreError> {
    let ok = !user.is_empty()
        && user.len() <= 64
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if ok {
        Ok(())
    } else {
        Err(CoreError::InvalidInput("user".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_user_reject_option_like_or_shell_input() {
        assert!(validate_host("dev.example.test").is_ok());
        assert!(validate_host("2001:db8::1").is_ok());
        assert!(validate_host("a b").is_err());
        assert!(validate_host("").is_err());
        assert!(validate_user("dev_user").is_ok());
        assert!(validate_user("root;id").is_err());
    }
}
