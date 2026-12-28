use crate::error::CoreError;
use crate::theme::{known_or_night, readable_custom, Appearance, CustomTheme, ThemeName};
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Auto,
    Dom,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub language: Language,
    #[serde(
        skip_serializing_if = "is_default",
        deserialize_with = "known_or_night"
    )]
    pub theme: ThemeName,
    #[serde(
        rename = "customTheme",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "readable_custom"
    )]
    pub custom_theme: Option<CustomTheme>,
    pub terminal: TerminalSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TerminalSettings {
    pub font_family: String,
    pub font_size: u16,
    pub scrollback: u32,
    #[serde(skip_serializing_if = "is_default")]
    pub cursor_blink: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub renderer: Renderer,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            font_family: "ui-monospace, 'Cascadia Mono', 'JetBrains Mono', 'DejaVu Sans Mono', Menlo, Consolas, monospace".to_string(),
            font_size: 13,
            scrollback: 5000,
            cursor_blink: false,
            renderer: Renderer::Auto,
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

    pub fn appearance(&self) -> Appearance {
        Appearance::of(self.theme, self.custom_theme.as_ref())
    }

    pub fn choose_theme(&mut self, name: ThemeName) {
        if name == ThemeName::Custom && self.custom_theme.is_none() {
            self.custom_theme = Some(CustomTheme::from(&self.appearance()));
        }
        self.theme = name;
    }

    pub fn customize(&mut self, custom: CustomTheme) -> Result<(), CoreError> {
        custom.check()?;
        self.custom_theme = Some(custom);
        self.theme = ThemeName::Custom;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_is_steady_and_the_renderer_automatic_unless_the_file_says_otherwise() {
        let unset: Settings = serde_json::from_str("{\"terminal\": {\"fontSize\": 14}}").unwrap();
        assert!(!unset.terminal.cursor_blink);
        assert_eq!(unset.terminal.renderer, Renderer::Auto);

        let chosen: Settings =
            serde_json::from_str("{\"terminal\": {\"cursorBlink\": true, \"renderer\": \"dom\"}}")
                .unwrap();
        assert!(chosen.terminal.cursor_blink);
        assert_eq!(chosen.terminal.renderer, Renderer::Dom);
        assert!(chosen.validate().is_ok());

        let written = serde_json::to_string(&chosen).unwrap();
        assert!(written.contains("\"cursorBlink\":true"));
        assert!(written.contains("\"renderer\":\"dom\""));
        assert_eq!(serde_json::from_str::<Settings>(&written).unwrap(), chosen);

        let unknown =
            serde_json::from_str::<Settings>("{\"terminal\": {\"renderer\": \"canvas\"}}");
        assert!(unknown.is_err());
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    #[allow(dead_code)]
    struct TerminalSettingsOfTheVersionBefore {
        font_family: String,
        font_size: u16,
        scrollback: u32,
    }

    #[test]
    fn the_version_before_still_reads_settings_left_at_their_defaults() {
        let written = serde_json::to_string(&TerminalSettings::default()).unwrap();
        assert!(!written.contains("cursorBlink") && !written.contains("renderer"));
        assert!(serde_json::from_str::<TerminalSettingsOfTheVersionBefore>(&written).is_ok());

        let blinking = TerminalSettings {
            cursor_blink: true,
            ..TerminalSettings::default()
        };
        let written = serde_json::to_string(&blinking).unwrap();
        assert!(serde_json::from_str::<TerminalSettingsOfTheVersionBefore>(&written).is_err());
    }
}
