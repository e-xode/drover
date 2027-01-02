use crate::error::CoreError;
use crate::passwords::Password;
use crate::shelf::is_key_name;
use crate::ssh::{parse_host_key, HostKeyInfo};
use rand::RngExt;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

pub const LABEL_MAX: usize = 64;
const DEFAULT_PORT: u16 = 22;

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SignInMethod {
    #[default]
    Key,
    Password,
}

impl SignInMethod {
    fn is_key(&self) -> bool {
        *self == SignInMethod::Key
    }
}

impl<'de> Deserialize<'de> for SignInMethod {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let refused = || D::Error::custom("invalid input: signIn");
        match String::deserialize(deserializer)
            .map_err(|_| refused())?
            .as_str()
        {
            "key" => Ok(SignInMethod::Key),
            "password" => Ok(SignInMethod::Password),
            _ => Err(refused()),
        }
    }
}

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
    pub sign_in: SignInMethod,
    pub local: bool,
}

impl Machine {
    pub fn on_this_computer(label: String) -> Self {
        Self {
            id: new_machine_id(),
            label,
            host: String::new(),
            port: 0,
            user: String::new(),
            host_key: String::new(),
            host_key_fingerprint: String::new(),
            key: String::new(),
            sign_in: SignInMethod::Key,
            local: true,
        }
    }
}

fn is_remote(local: &bool) -> bool {
    !local
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) host: String,
    #[serde(default = "default_port")]
    pub(crate) port: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) host_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) key: String,
    #[serde(default, skip_serializing_if = "SignInMethod::is_key")]
    pub(crate) sign_in: SignInMethod,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) password_refused: bool,
    #[serde(default, skip_serializing_if = "is_remote")]
    pub(crate) local: bool,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

pub fn new_machine_id() -> String {
    let id: u64 = rand::rng().random();
    format!("{id:016x}")
}

impl Entry {
    fn names_no_machine(&self) -> bool {
        self.host.is_empty()
            && self.user.is_empty()
            && self.host_key.is_empty()
            && self.key.is_empty()
            && self.sign_in.is_key()
    }

    fn to_local_machine(&self) -> Result<Machine, CoreError> {
        let labelled = !self.label.trim().is_empty() && self.label.chars().count() <= LABEL_MAX;
        if !labelled || !self.names_no_machine() {
            return Err(CoreError::InvalidInput("local".to_string()));
        }
        Ok(Machine {
            id: self.id.clone(),
            label: self.label.clone(),
            ..Machine::on_this_computer(String::new())
        })
    }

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
        if self.local {
            return self.to_local_machine();
        }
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
            sign_in: self.sign_in,
            local: false,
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
    #[serde(default)]
    pub sign_in: SignInMethod,
    #[serde(default)]
    pub password: Option<Password>,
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
    #[serde(default)]
    pub sign_in: Option<SignInMethod>,
    #[serde(default)]
    pub password: Option<Password>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFileChoice {
    pub path: String,
    #[serde(default)]
    pub file_passphrase: Option<String>,
}

#[derive(Clone, Deserialize)]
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
    #[serde(default)]
    pub sign_in: SignInMethod,
    #[serde(default)]
    pub password: Option<Password>,
    #[serde(default)]
    pub machine_id: Option<String>,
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

    fn entry(text: &str) -> Entry {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn signing_in_with_a_password_is_written_only_when_chosen() {
        let plain = r#"{"id":"b2","label":"Dev","host":"dev.example.test","port":22,"user":"dev"}"#;
        assert_eq!(
            entry(plain).to_machine().unwrap().sign_in,
            SignInMethod::Key
        );
        assert_eq!(serde_json::to_string(&entry(plain)).unwrap(), plain);
        let chosen = plain.replace('}', r#","signIn":"password"}"#);
        let machine = entry(&chosen).to_machine().unwrap();
        assert_eq!(machine.sign_in, SignInMethod::Password);
        assert_eq!(serde_json::to_string(&entry(&chosen)).unwrap(), chosen);
        assert!(serde_json::to_string(&machine)
            .unwrap()
            .contains(r#""signIn":"password""#));
        for written in [r#""4815162342""#, "4815162342"] {
            let mistaken = plain.replace('}', &format!(r#","signIn":{written}}}"#));
            let said = serde_json::from_str::<Entry>(&mistaken)
                .unwrap_err()
                .to_string();
            assert!(said.contains("invalid input: signIn"), "{said}");
            assert!(!said.contains("4815162342"), "{said}");
        }
        let here = r#"{"id":"a1","label":"Desk","signIn":"password","local":true}"#;
        assert!(entry(here).to_machine().is_err());
    }

    #[test]
    fn this_computer_is_kept_without_an_address_a_key_or_a_host_key() {
        let kept = Machine::on_this_computer("Desk".to_string());
        assert!(kept.local && kept.host.is_empty() && kept.host_key.is_empty());
        let local = entry(r#"{"id":"a1","label":"Desk","port":0,"local":true}"#);
        let machine = local.to_machine().unwrap();
        assert_eq!(
            (machine.id.as_str(), machine.label.as_str()),
            ("a1", "Desk")
        );
        assert!(machine.local && machine.user.is_empty() && machine.port == 0);
        assert_eq!(
            serde_json::to_string(&local).unwrap(),
            r#"{"id":"a1","label":"Desk","port":0,"local":true}"#
        );
        for mixed in [
            r#"{"id":"a1","label":"Desk","host":"dev.example.test","local":true}"#,
            r#"{"id":"a1","label":"Desk","user":"dev","local":true}"#,
            r#"{"id":"a1","label":"Desk","key":"id_work","local":true}"#,
            r#"{"id":"a1","label":" ","local":true}"#,
        ] {
            assert!(entry(mixed).to_machine().is_err(), "{mixed}");
        }
        let remote = entry(r#"{"id":"b2","label":"Dev","host":"dev.example.test","user":"dev"}"#);
        assert!(!remote.to_machine().unwrap().local);
        assert!(!serde_json::to_string(&remote).unwrap().contains("local"));
        for nameless in [
            r#"{"id":"b2","label":"Dev","user":"dev"}"#,
            r#"{"id":"b2","label":"Dev","host":"dev.example.test"}"#,
            r#"{"id":"b2","label":"Dev","host":"dev.example.test","user":"dev","local":false,"where":"x"}"#,
        ] {
            let read: Result<Entry, _> = serde_json::from_str(nameless);
            assert!(
                read.is_err() || read.unwrap().to_machine().is_err(),
                "{nameless}"
            );
        }
    }
}
