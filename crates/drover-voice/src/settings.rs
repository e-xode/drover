use drover_core::keys::write_private;
use drover_core::CoreError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const VOICE_FILE: &str = "voice.json";
pub(crate) const MAX_WORD: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transcriber {
    Off,
    Device,
    Server,
}

impl Transcriber {
    #[cfg(target_os = "android")]
    pub const CHOICES: &'static [Self] = &[Self::Off, Self::Device, Self::Server];
    #[cfg(not(target_os = "android"))]
    pub const CHOICES: &'static [Self] = &[Self::Off, Self::Server];
}

impl Default for Transcriber {
    fn default() -> Self {
        if cfg!(target_os = "android") {
            Self::Device
        } else {
            Self::Off
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub transcriber: Transcriber,
    pub address: String,
    pub model: String,
    pub refused: bool,
    pub refusals: Vec<u64>,
}

pub(crate) fn word(value: &str, field: &str) -> Result<String, CoreError> {
    let value = value.trim();
    if value.chars().count() > MAX_WORD || value.chars().any(char::is_control) {
        return Err(CoreError::InvalidInput(field.to_string()));
    }
    Ok(value.to_string())
}

pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(VOICE_FILE),
        }
    }

    pub fn load(&self) -> Result<VoiceSettings, CoreError> {
        let mut settings: VoiceSettings = read_settings(&self.path, VOICE_FILE)?;
        if !Transcriber::CHOICES.contains(&settings.transcriber) {
            settings.transcriber = Transcriber::default();
        }
        Ok(settings)
    }

    pub fn save(&self, settings: &VoiceSettings) -> Result<(), CoreError> {
        write_settings(&self.path, settings)
    }
}

pub(crate) fn read_settings<T: Default + DeserializeOwned>(
    path: &Path,
    name: &str,
) -> Result<T, CoreError> {
    match std::fs::read(path) {
        Ok(content) => {
            serde_json::from_slice(&content).map_err(|_| CoreError::ConfigInvalid(name.to_string()))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err.into()),
    }
}

pub(crate) fn write_settings(path: &Path, settings: &impl Serialize) -> Result<(), CoreError> {
    let content =
        serde_json::to_vec_pretty(settings).map_err(|err| CoreError::Io(err.to_string()))?;
    write_private(path, &content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(content: &str) -> Result<VoiceSettings, CoreError> {
        let folder = tempfile::tempdir()?;
        std::fs::write(folder.path().join(VOICE_FILE), content)?;
        SettingsFile::new(folder.path()).load()
    }

    #[test]
    fn starts_from_the_default_and_ignores_unknown_fields() -> Result<(), CoreError> {
        let folder = tempfile::tempdir()?;
        assert!(SettingsFile::new(folder.path()).load()? == VoiceSettings::default());
        let read = written(r#"{"transcriber":"server","later":1}"#)?;
        assert!(read.transcriber == Transcriber::Server);
        assert!(read.address.is_empty() && read.model.is_empty() && !read.refused);
        Ok(())
    }

    #[test]
    fn a_computer_has_no_speech_service_of_its_own() -> Result<(), CoreError> {
        assert!(written(r#"{"transcriber":"device"}"#)?.transcriber == Transcriber::Off);
        Ok(())
    }

    #[test]
    fn says_when_the_file_cannot_be_read() {
        assert!(matches!(
            written("not json"),
            Err(CoreError::ConfigInvalid(name)) if name == VOICE_FILE
        ));
    }
}
