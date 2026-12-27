use crate::error::CoreError;
use serde::{Deserialize, Serialize};

const FONT_SIZES: std::ops::RangeInclusive<u16> = 6..=48;
const SCROLLBACK_MAX: u32 = 100_000;
const FONT_FAMILY_MAX: usize = 200;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Auto,
    En,
    Fr,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub language: Language,
    pub terminal: TerminalSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TerminalSettings {
    pub font_family: String,
    pub font_size: u16,
    pub scrollback: u32,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            font_family: "ui-monospace, 'Cascadia Mono', 'JetBrains Mono', 'DejaVu Sans Mono', Menlo, Consolas, monospace".to_string(),
            font_size: 13,
            scrollback: 5000,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), CoreError> {
        let terminal = &self.terminal;
        if !FONT_SIZES.contains(&terminal.font_size) {
            return Err(CoreError::InvalidInput("fontSize".to_string()));
        }
        if terminal.scrollback > SCROLLBACK_MAX {
            return Err(CoreError::InvalidInput("scrollback".to_string()));
        }
        if terminal.font_family.len() > FONT_FAMILY_MAX
            || terminal.font_family.chars().any(char::is_control)
        {
            return Err(CoreError::InvalidInput("fontFamily".to_string()));
        }
        Ok(())
    }
}
