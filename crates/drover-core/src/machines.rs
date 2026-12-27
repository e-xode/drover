use crate::error::CoreError;
use crate::keys::write_private;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub host_key: String,
    pub host_key_fingerprint: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMachine {
    pub label: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub host_key: String,
}

pub struct MachineStore {
    path: PathBuf,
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

impl MachineStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn list(&self) -> Result<Vec<Machine>, CoreError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| CoreError::Io(e.to_string())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn get(&self, id: &str) -> Result<Machine, CoreError> {
        self.list()?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)
    }

    pub fn add(&self, machine: Machine) -> Result<(), CoreError> {
        let mut machines = self.list()?;
        machines.push(machine);
        self.write(&machines)
    }

    pub fn remove(&self, id: &str) -> Result<(), CoreError> {
        let mut machines = self.list()?;
        let before = machines.len();
        machines.retain(|m| m.id != id);
        if machines.len() == before {
            return Err(CoreError::MachineNotFound);
        }
        self.write(&machines)
    }

    pub fn replace_host_key(
        &self,
        id: &str,
        host_key: &str,
        fingerprint: &str,
    ) -> Result<Machine, CoreError> {
        let mut machines = self.list()?;
        let machine = machines
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)?;
        machine.host_key = host_key.to_string();
        machine.host_key_fingerprint = fingerprint.to_string();
        let updated = machine.clone();
        self.write(&machines)?;
        Ok(updated)
    }

    fn write(&self, machines: &[Machine]) -> Result<(), CoreError> {
        let bytes =
            serde_json::to_vec_pretty(machines).map_err(|e| CoreError::Io(e.to_string()))?;
        write_private(&self.path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str) -> Machine {
        Machine {
            id: id.to_string(),
            label: "Dev".to_string(),
            host: "dev.example.test".to_string(),
            port: 22,
            user: "dev".to_string(),
            host_key: "ssh-ed25519 AAAA".to_string(),
            host_key_fingerprint: "SHA256:abc".to_string(),
        }
    }

    #[test]
    fn machines_persist_and_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = MachineStore::new(dir.path().join("nested/machines.json"));
        assert!(store.list().unwrap().is_empty());
        store.add(sample("a")).unwrap();
        store.add(sample("b")).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        assert_eq!(store.get("b").unwrap().id, "b");
        store.remove("a").unwrap();
        assert!(matches!(store.get("a"), Err(CoreError::MachineNotFound)));
        assert!(matches!(store.remove("a"), Err(CoreError::MachineNotFound)));
    }

    #[cfg(unix)]
    #[test]
    fn trusted_host_keys_are_not_writable_by_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machines.json");
        let store = MachineStore::new(path.clone());
        store.add(sample("a")).unwrap();
        store.add(sample("b")).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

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
