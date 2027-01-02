use crate::error::CoreError;
use crate::keys::write_private;
use crate::machines::{Entry, Machine, MachineChange, SignInMethod};
use crate::settings::{Language, Settings};
use crate::shelf::is_key_name;
use crate::theme::{CustomTheme, ThemeName};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    settings: Option<Settings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    keys: Vec<String>,
    #[serde(default)]
    machines: Vec<Entry>,
}

impl ConfigFile {
    fn take_over(&mut self, old: Vec<Entry>) -> bool {
        let before = self.machines.len();
        for entry in old {
            if !self.machines.iter().any(|known| known.id == entry.id) {
                self.machines.push(entry);
            }
        }
        self.machines.len() != before
    }
}

pub struct ConfigStore {
    path: PathBuf,
    legacy: Option<PathBuf>,
    guard: Mutex<()>,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            legacy: None,
            guard: Mutex::new(()),
        }
    }

    pub fn with_legacy(mut self, legacy: PathBuf) -> Self {
        self.legacy = Some(legacy);
        self
    }

    pub fn sibling(&self, name: &str) -> PathBuf {
        self.path.with_file_name(name)
    }

    pub fn settings(&self) -> Result<Settings, CoreError> {
        let _guard = self.lock()?;
        Ok(self.read()?.settings.unwrap_or_default())
    }

    pub fn set_language(&self, language: Language) -> Result<Settings, CoreError> {
        self.change_settings(|settings| {
            settings.language = language;
            Ok(())
        })
    }

    pub fn set_theme(&self, name: ThemeName) -> Result<Settings, CoreError> {
        self.change_settings(|settings| {
            settings.choose_theme(name);
            Ok(())
        })
    }

    pub fn set_custom_theme(&self, custom: CustomTheme) -> Result<Settings, CoreError> {
        self.change_settings(|settings| settings.customize(custom))
    }

    fn change_settings(
        &self,
        change: impl FnOnce(&mut Settings) -> Result<(), CoreError>,
    ) -> Result<Settings, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let settings = config.settings.get_or_insert_with(Settings::default);
        change(settings)?;
        let updated = settings.clone();
        self.write(&config)?;
        Ok(updated)
    }

    pub fn keys(&self) -> Result<Vec<String>, CoreError> {
        let _guard = self.lock()?;
        Ok(self.read()?.keys)
    }

    pub fn add_key(&self, name: &str) -> Result<(), CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        config.keys.push(name.to_string());
        self.write(&config)
    }

    pub fn release_key(&self, name: &str) -> Result<bool, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        if config.machines.iter().any(|machine| machine.key == name) {
            return Ok(false);
        }
        config.keys.retain(|known| known != name);
        self.write(&config)?;
        Ok(true)
    }

    pub fn rename_machine(&self, id: &str, label: &str) -> Result<Machine, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let entry = config
            .machines
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)?;
        entry.label = label.to_string();
        let updated = entry.to_machine()?;
        self.write(&config)?;
        Ok(updated)
    }

    pub fn order_machines(&self, ids: &[String]) -> Result<Vec<Machine>, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        config.machines.sort_by_key(|entry| {
            ids.iter()
                .position(|id| *id == entry.id)
                .unwrap_or(ids.len())
        });
        let ordered = self.machines_of(&config)?;
        self.write(&config)?;
        Ok(ordered)
    }

    pub fn update_machine(&self, id: &str, change: &MachineChange) -> Result<Machine, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let entry = config
            .machines
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)?;
        if entry.local {
            return Err(CoreError::InvalidInput("machine".to_string()));
        }
        entry.label.clone_from(&change.label);
        entry.host.clone_from(&change.host);
        entry.port = change.port;
        entry.user.clone_from(&change.user);
        entry.key.clone_from(&change.key);
        entry.sign_in = change.sign_in.unwrap_or(entry.sign_in);
        if let Some(host_key) = &change.host_key {
            entry.host_key.clone_from(host_key);
        }
        let updated = entry.to_machine()?;
        self.write(&config)?;
        Ok(updated)
    }

    pub fn list(&self) -> Result<Vec<Machine>, CoreError> {
        let _guard = self.lock()?;
        let config = self.read()?;
        self.machines_of(&config)
    }

    pub fn get(&self, id: &str) -> Result<Machine, CoreError> {
        self.list()?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)
    }

    pub fn password_refused(&self, id: &str) -> Result<bool, CoreError> {
        let _guard = self.lock()?;
        let machines = self.read()?.machines;
        Ok(machines.iter().any(|m| m.id == id && m.password_refused))
    }

    pub fn set_password_refused(&self, id: &str, refused: bool) -> Result<(), CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let changed = config
            .machines
            .iter_mut()
            .find(|m| m.id == id && m.password_refused != refused);
        let Some(entry) = changed else {
            return Ok(());
        };
        entry.password_refused = refused;
        self.write(&config)
    }

    pub fn add(&self, machine: Machine) -> Result<(), CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        if machine.local && config.machines.iter().any(|entry| entry.local) {
            return Err(CoreError::InvalidInput("local".to_string()));
        }
        config.machines.push(Entry {
            id: machine.id,
            label: machine.label,
            host: machine.host,
            port: machine.port,
            user: machine.user,
            host_key: machine.host_key,
            key: machine.key,
            sign_in: machine.sign_in,
            password_refused: false,
            local: machine.local,
        });
        self.write(&config)
    }

    pub fn remove(&self, id: &str) -> Result<(), CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let before = config.machines.len();
        config.machines.retain(|m| m.id != id);
        if config.machines.len() == before {
            return Err(CoreError::MachineNotFound);
        }
        self.write(&config)
    }

    pub fn replace_host_key(&self, id: &str, host_key: &str) -> Result<Machine, CoreError> {
        let _guard = self.lock()?;
        let mut config = self.read()?;
        let entry = config
            .machines
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or(CoreError::MachineNotFound)?;
        if entry.local {
            return Err(CoreError::InvalidInput("machine".to_string()));
        }
        entry.host_key = host_key.to_string();
        let updated = entry.to_machine()?;
        self.write(&config)?;
        Ok(updated)
    }

    fn lock(&self) -> Result<MutexGuard<'_, ()>, CoreError> {
        self.guard
            .lock()
            .map_err(|_| CoreError::Io("the configuration is unavailable".to_string()))
    }

    fn invalid(&self, reason: impl std::fmt::Display) -> CoreError {
        CoreError::ConfigInvalid(format!("{}: {reason}", self.path.display()))
    }

    fn read(&self) -> Result<ConfigFile, CoreError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return self.create(),
            Err(err) => return Err(err.into()),
        };
        let content = bytes.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&bytes);
        let mut config: ConfigFile =
            serde_json::from_slice(content).map_err(|err| self.invalid(err))?;
        let mut completed = config.settings.is_none();
        let settings = config.settings.get_or_insert_with(Settings::default);
        settings
            .validate()
            .map_err(|err| self.invalid(format!("settings: {err}")))?;
        for entry in &mut config.machines {
            completed |= entry.complete();
        }
        let legacy = self.pending_legacy();
        if let Some(path) = legacy {
            completed |= config.take_over(read_legacy(path)?);
        }
        if let Some(name) = config.keys.iter().find(|name| !is_key_name(name)) {
            return Err(self.invalid(format!("keys: invalid name {name}")));
        }
        self.machines_of(&config)?;
        if config.machines.iter().filter(|entry| entry.local).count() > 1 {
            return Err(self.invalid("machines: this computer is listed more than once"));
        }
        if completed {
            self.write(&config)?;
        }
        if let Some(path) = legacy {
            std::fs::rename(path, backup_of(path))?;
        }
        Ok(config)
    }

    fn pending_legacy(&self) -> Option<&Path> {
        self.legacy.as_deref().filter(|path| path.exists())
    }

    fn create(&self) -> Result<ConfigFile, CoreError> {
        let legacy = self.pending_legacy();
        let machines = match legacy {
            Some(path) => read_legacy(path)?,
            None => Vec::new(),
        };
        let config = ConfigFile {
            settings: Some(Settings::default()),
            keys: Vec::new(),
            machines,
        };
        self.write(&config)?;
        if let Some(path) = legacy {
            std::fs::rename(path, backup_of(path))?;
        }
        Ok(config)
    }

    fn machines_of(&self, config: &ConfigFile) -> Result<Vec<Machine>, CoreError> {
        let mut ids = HashSet::new();
        config
            .machines
            .iter()
            .enumerate()
            .map(|(position, entry)| {
                let number = position + 1;
                if !ids.insert(entry.id.as_str()) {
                    return Err(self.invalid(format!("machine {number}: duplicate id")));
                }
                entry
                    .to_machine()
                    .map_err(|err| self.invalid(format!("machine {number}: {err}")))
            })
            .collect()
    }

    fn write(&self, config: &ConfigFile) -> Result<(), CoreError> {
        let mut bytes =
            serde_json::to_vec_pretty(config).map_err(|e| CoreError::Io(e.to_string()))?;
        bytes.push(b'\n');
        write_private(&self.path, &bytes)
    }
}

fn read_legacy(path: &Path) -> Result<Vec<Entry>, CoreError> {
    let old: Vec<LegacyEntry> = serde_json::from_slice(&std::fs::read(path)?)
        .map_err(|err| CoreError::ConfigInvalid(format!("{}: {err}", path.display())))?;
    Ok(old.into_iter().map(Entry::from).collect())
}

fn backup_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyEntry {
    id: String,
    label: String,
    host: String,
    port: u16,
    user: String,
    host_key: String,
}

impl From<LegacyEntry> for Entry {
    fn from(old: LegacyEntry) -> Self {
        Self {
            id: old.id,
            label: old.label,
            host: old.host,
            port: old.port,
            user: old.user,
            host_key: old.host_key,
            key: String::new(),
            sign_in: SignInMethod::Key,
            password_refused: false,
            local: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Language;
    fn sample(id: &str) -> Machine {
        Machine {
            id: id.to_string(),
            label: "Dev".to_string(),
            host: "dev.example.test".to_string(),
            port: 22,
            user: "dev".to_string(),
            host_key: String::new(),
            host_key_fingerprint: String::new(),
            key: String::new(),
            sign_in: SignInMethod::Key,
            local: false,
        }
    }

    #[test]
    fn this_computer_is_listed_once_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new(path.clone());
        store
            .add(Machine::on_this_computer("Desk".to_string()))
            .unwrap();
        let again = store.add(Machine::on_this_computer("Again".to_string()));
        assert!(matches!(again, Err(CoreError::InvalidInput(_))));
        store.add(sample("a")).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        let twice =
            r#"{"machines":[{"label":"Desk","local":true},{"label":"Again","local":true}]}"#;
        std::fs::write(&path, twice).unwrap();
        assert!(matches!(store.list(), Err(CoreError::ConfigInvalid(_))));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), twice);
    }

    #[test]
    fn machines_persist_and_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("nested/config.json"));
        assert!(store.list().unwrap().is_empty());
        store.add(sample("a")).unwrap();
        store.add(sample("b")).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        assert_eq!(store.get("b").unwrap().id, "b");
        store.remove("a").unwrap();
        assert!(matches!(store.get("a"), Err(CoreError::MachineNotFound)));
        assert!(matches!(store.remove("a"), Err(CoreError::MachineNotFound)));
    }

    #[test]
    fn machines_keep_the_order_they_were_given() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new(path.clone());
        for id in ["a", "b", "c", "d"] {
            store.add(sample(id)).unwrap();
        }
        store.add_key("id_own").unwrap();
        let c = store.get("c").unwrap();
        store
            .update_machine(
                "c",
                &MachineChange {
                    label: c.label,
                    host: c.host,
                    port: c.port,
                    user: c.user,
                    key: "id_own".to_string(),
                    host_key: None,
                    sign_in: None,
                    password: None,
                },
            )
            .unwrap();
        store.replace_host_key("c", HOST_KEY).unwrap();
        let wanted = ["c", "gone", "a"].map(String::from);
        let ids = |machines: Vec<Machine>| -> Vec<String> {
            machines.into_iter().map(|machine| machine.id).collect()
        };
        assert_eq!(
            ids(store.order_machines(&wanted).unwrap()),
            ["c", "a", "b", "d"]
        );
        let reopened = ConfigStore::new(path);
        assert_eq!(ids(reopened.list().unwrap()), ["c", "a", "b", "d"]);
        assert_eq!(reopened.keys().unwrap(), ["id_own"]);
        let kept = reopened.get("c").unwrap();
        assert_eq!(
            (kept.key.as_str(), kept.host_key.as_str()),
            ("id_own", HOST_KEY)
        );
    }

    #[cfg(unix)]
    #[test]
    fn trusted_host_keys_are_not_writable_by_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("machines.json");
        let store = ConfigStore::new(path.clone());
        store.add(sample("a")).unwrap();
        store.add(sample("b")).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    const HOST_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    fn written(content: &str) -> (tempfile::TempDir, ConfigStore) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, content).unwrap();
        (dir, ConfigStore::new(path))
    }

    #[test]
    fn a_machine_written_by_hand_gets_an_id_and_no_trust() {
        let (dir, store) = written(
            "\u{feff}{\"machines\": [{\"host\": \"dev.example.test\", \"user\": \"dev\"}]}",
        );
        let first = store.list().unwrap().remove(0);
        assert_eq!(first.label, "dev.example.test");
        assert_eq!(first.port, 22);
        assert!(first.host_key.is_empty() && first.host_key_fingerprint.is_empty());
        assert_eq!(store.list().unwrap()[0].id, first.id);
        let text = std::fs::read_to_string(dir.path().join("config.json")).unwrap();
        assert!(text.contains(&first.id));
        let trusted = store.replace_host_key(&first.id, HOST_KEY).unwrap();
        assert!(trusted.host_key_fingerprint.starts_with("SHA256:"));
    }

    #[test]
    fn a_broken_file_is_reported_and_left_alone() {
        for broken in [
            "{\"machines\": [\n  {\"host\": \"a.example.test\",}\n]}",
            "{\"machines\": [{\"host\": \"a b\", \"user\": \"dev\"}]}",
            "{\"machines\": [{\"host\": \"a.example.test\", \"user\": \"dev\", \"prot\": 2}]}",
        ] {
            let (dir, store) = written(broken);
            assert!(matches!(store.list(), Err(CoreError::ConfigInvalid(_))));
            assert!(store.add(sample("z")).is_err());
            let kept = std::fs::read_to_string(dir.path().join("config.json")).unwrap();
            assert_eq!(kept, broken);
        }
    }

    #[test]
    fn the_previous_machine_list_is_taken_over_once() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("machines.json");
        std::fs::write(
            &legacy,
            format!("[{{\"id\":\"a\",\"label\":\"Dev\",\"host\":\"dev.example.test\",\"port\":22,\"user\":\"dev\",\"hostKey\":\"{HOST_KEY}\",\"hostKeyFingerprint\":\"x\"}}]"),
        )
        .unwrap();
        let store =
            ConfigStore::new(dir.path().join("home/config.json")).with_legacy(legacy.clone());
        assert_eq!(store.get("a").unwrap().host_key, HOST_KEY);
        assert!(!legacy.exists());
        assert!(dir.path().join("machines.json.bak").exists());
        std::fs::remove_file(dir.path().join("home/config.json")).unwrap();
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn the_previous_machines_join_a_file_written_beforehand() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("machines.json");
        std::fs::write(
            &legacy,
            format!("[{{\"id\":\"old\",\"label\":\"Old\",\"host\":\"old.example.test\",\"port\":22,\"user\":\"dev\",\"hostKey\":\"{HOST_KEY}\"}}]"),
        )
        .unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(
            &path,
            "{\"machines\": [{\"id\": \"new\", \"host\": \"new.example.test\", \"user\": \"dev\"}]}",
        )
        .unwrap();
        let store = ConfigStore::new(path).with_legacy(legacy.clone());
        let ids: Vec<String> = store.list().unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["new", "old"]);
        assert!(!legacy.exists());
    }

    #[test]
    fn the_language_is_changed_alone_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new(path.clone());
        std::fs::write(
            &path,
            "{\"settings\": {\"language\": \"en\", \"terminal\": {\"fontSize\": 16}}}",
        )
        .unwrap();
        store.add(sample("a")).unwrap();

        let changed = store.set_language(Language::Fr).unwrap();
        assert_eq!(changed.language, Language::Fr);
        assert_eq!(changed.terminal.font_size, 16);
        assert_eq!(store.settings().unwrap(), changed);
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"language\": \"fr\""));

        let automatic = ConfigStore::new(path).set_language(Language::Auto).unwrap();
        assert_eq!(automatic.language, Language::Auto);
    }

    #[test]
    fn settings_are_written_out_and_can_be_edited() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new(path.clone());
        assert_eq!(store.settings().unwrap(), Settings::default());
        let text = std::fs::read_to_string(&path).unwrap();
        for key in ["language", "fontSize", "fontFamily", "scrollback"] {
            assert!(text.contains(key), "{key}");
        }

        std::fs::write(
            &path,
            "{\"settings\": {\"language\": \"fr\", \"terminal\": {\"fontSize\": 16}}}",
        )
        .unwrap();
        let edited = store.settings().unwrap();
        assert_eq!(edited.language, Language::Fr);
        assert_eq!(edited.terminal.font_size, 16);
        assert_eq!(
            edited.terminal.scrollback,
            Settings::default().terminal.scrollback
        );
        store.add(sample("a")).unwrap();
        assert_eq!(store.settings().unwrap(), edited);

        std::fs::write(&path, "{\"settings\": {\"terminal\": {\"fontSize\": 200}}}").unwrap();
        assert!(matches!(store.settings(), Err(CoreError::ConfigInvalid(_))));
    }

    #[test]
    fn the_theme_is_changed_alone_and_a_refused_custom_theme_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new(path.clone());
        std::fs::write(
            &path,
            "{\"settings\": {\"language\": \"fr\", \"theme\": \"sepia\", \"terminal\": {\"fontSize\": 16}}}",
        )
        .unwrap();
        store.add(sample("a")).unwrap();
        assert_eq!(store.settings().unwrap().theme, ThemeName::Night);

        let chosen = store.set_theme(ThemeName::Day).unwrap();
        assert_eq!(chosen.theme, ThemeName::Day);
        assert_eq!(chosen.language, Language::Fr);
        assert_eq!(chosen.terminal.font_size, 16);
        assert_eq!(store.list().unwrap().len(), 1);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"theme\": \"day\"") && !text.contains("customTheme"));

        let custom = store.set_theme(ThemeName::Custom).unwrap();
        let written = custom.custom_theme.clone().unwrap();
        assert_eq!(written.base, "day");
        assert_eq!(store.settings().unwrap(), custom);

        let mut broken = written.clone();
        broken.base = "custom".to_string();
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(matches!(
            store.set_custom_theme(broken),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        let night = store.set_theme(ThemeName::Night).unwrap();
        assert_eq!(night.custom_theme, Some(written.clone()));
        let saved = store.set_custom_theme(written).unwrap();
        assert_eq!(saved.theme, ThemeName::Custom);
        assert_eq!(ConfigStore::new(path).settings().unwrap(), saved);
    }
}
