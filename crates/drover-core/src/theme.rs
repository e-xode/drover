use crate::error::CoreError;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

pub const UI_TOKENS: [&str; 15] = [
    "bg",
    "surface",
    "surfaceRaised",
    "border",
    "borderStrong",
    "text",
    "textMuted",
    "accent",
    "accentContrast",
    "success",
    "warning",
    "danger",
    "scroll",
    "scrollHover",
    "overlay",
];

pub const TERMINAL_TOKENS: [&str; 21] = [
    "background",
    "foreground",
    "cursor",
    "cursorAccent",
    "selectionBackground",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightMagenta",
    "brightCyan",
    "brightWhite",
];

const TRANSLUCENT_TOKEN: &str = "overlay";
const SCHEME_TOKEN: &str = "surface";
const LIGHT_FROM_LUMINANCE: f64 = 0.4;
const OPAQUE_DIGITS: usize = 6;
const TRANSLUCENT_DIGITS: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeName {
    #[default]
    Night,
    Day,
    #[serde(alias = "modernDark")]
    Ember,
    #[serde(alias = "modernLight")]
    Sage,
    #[serde(alias = "solarizedLight")]
    Paper,
    Custom,
}

impl ThemeName {
    pub const SHIPPED: [ThemeName; 5] = [
        ThemeName::Night,
        ThemeName::Day,
        ThemeName::Ember,
        ThemeName::Sage,
        ThemeName::Paper,
    ];

    pub fn word(self) -> &'static str {
        match self {
            ThemeName::Night => "night",
            ThemeName::Day => "day",
            ThemeName::Ember => "ember",
            ThemeName::Sage => "sage",
            ThemeName::Paper => "paper",
            ThemeName::Custom => "custom",
        }
    }

    fn shipped_as(word: &str) -> Option<ThemeName> {
        Self::SHIPPED.into_iter().find(|name| name.word() == word)
    }

    fn source(self) -> &'static str {
        match self {
            ThemeName::Night | ThemeName::Custom => include_str!("../../../themes/night.json"),
            ThemeName::Day => include_str!("../../../themes/day.json"),
            ThemeName::Ember => include_str!("../../../themes/ember.json"),
            ThemeName::Sage => include_str!("../../../themes/sage.json"),
            ThemeName::Paper => include_str!("../../../themes/paper.json"),
        }
    }

    fn shipped(self) -> Shipped {
        serde_json::from_str(self.source()).expect("a theme shipped with Drover is complete")
    }
}

pub fn known_or_night<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ThemeName, D::Error> {
    let written = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(written).unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Dark,
    Light,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Tokens(BTreeMap<String, String>);

impl Tokens {
    fn readable(written: Option<&Value>) -> Self {
        let texts = written.and_then(Value::as_object).map(|values| {
            values
                .iter()
                .filter_map(|(token, value)| Some((token.clone(), value.as_str()?.to_string())))
                .collect()
        });
        Self(texts.unwrap_or_default())
    }

    pub fn get(&self, token: &str) -> Option<&str> {
        self.0.get(token).map(String::as_str)
    }

    fn holds_exactly(&self, tokens: &[&str]) -> Result<(), String> {
        if let Some(unknown) = self
            .0
            .keys()
            .find(|token| !tokens.contains(&token.as_str()))
        {
            return Err(unknown.clone());
        }
        match tokens
            .iter()
            .find(|token| !self.get(token).is_some_and(|value| is_colour(token, value)))
        {
            Some(token) => Err(token.to_string()),
            None => Ok(()),
        }
    }
}

impl Serialize for Tokens {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for token in UI_TOKENS.iter().chain(TERMINAL_TOKENS.iter()) {
            if let Some(value) = self.0.get(*token) {
                map.serialize_entry(token, value)?;
            }
        }
        for (token, value) in self.0.iter().filter(|(token, _)| !is_token(token)) {
            map.serialize_entry(token, value)?;
        }
        map.end()
    }
}

fn is_token(token: &str) -> bool {
    UI_TOKENS.contains(&token) || TERMINAL_TOKENS.contains(&token)
}

pub fn is_colour(token: &str, value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|digits| {
        let translucent = token == TRANSLUCENT_TOKEN && digits.len() == TRANSLUCENT_DIGITS;
        (digits.len() == OPAQUE_DIGITS || translucent)
            && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
    })
}

fn luminance(colour: &str) -> f64 {
    let channel = |at: usize| {
        let part = colour
            .get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .map_or(0.0, |value| f64::from(value) / 255.0);
        if part <= 0.03928 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shipped {
    scheme: Scheme,
    minimum_contrast: f64,
    ui: Tokens,
    terminal: Tokens,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomTheme {
    pub base: String,
    pub ui: Tokens,
    pub terminal: Tokens,
}

impl CustomTheme {
    pub fn check(&self) -> Result<(), CoreError> {
        if ThemeName::shipped_as(&self.base).is_none() {
            return Err(CoreError::InvalidInput("base".to_string()));
        }
        self.ui
            .holds_exactly(&UI_TOKENS)
            .map_err(|token| CoreError::InvalidInput(format!("ui.{token}")))?;
        self.terminal
            .holds_exactly(&TERMINAL_TOKENS)
            .map_err(|token| CoreError::InvalidInput(format!("terminal.{token}")))
    }
}

impl From<&Appearance> for CustomTheme {
    fn from(shown: &Appearance) -> Self {
        Self {
            base: shown.base.word().to_string(),
            ui: shown.ui.clone(),
            terminal: shown.terminal.clone(),
        }
    }
}

fn current_base(written: &str) -> String {
    match serde_json::from_value::<ThemeName>(Value::from(written)) {
        Ok(name) => name.word().to_string(),
        Err(_) => written.to_string(),
    }
}

pub fn readable_custom<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<CustomTheme>, D::Error> {
    let written = Value::deserialize(deserializer)?;
    Ok(written.as_object().map(|custom| CustomTheme {
        base: current_base(
            custom
                .get("base")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        ),
        ui: Tokens::readable(custom.get("ui")),
        terminal: Tokens::readable(custom.get("terminal")),
    }))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub name: ThemeName,
    pub base: ThemeName,
    pub scheme: Scheme,
    pub minimum_contrast: f64,
    pub ui: Tokens,
    pub terminal: Tokens,
    pub ignored: Vec<String>,
}

impl Appearance {
    pub fn of(name: ThemeName, custom: Option<&CustomTheme>) -> Self {
        if name == ThemeName::Custom {
            Self::customized(custom.unwrap_or(&CustomTheme::default()))
        } else {
            Self::shipped(name)
        }
    }

    fn shipped(name: ThemeName) -> Self {
        let theme = name.shipped();
        Self {
            name,
            base: name,
            scheme: theme.scheme,
            minimum_contrast: theme.minimum_contrast,
            ui: theme.ui,
            terminal: theme.terminal,
            ignored: Vec::new(),
        }
    }

    fn customized(custom: &CustomTheme) -> Self {
        let mut ignored = Vec::new();
        let base = ThemeName::shipped_as(&custom.base).unwrap_or_else(|| {
            ignored.push("base".to_string());
            ThemeName::Night
        });
        let from = base.shipped();
        let ui = picked("ui", &UI_TOKENS, &custom.ui, &from.ui, &mut ignored);
        let terminal = picked(
            "terminal",
            &TERMINAL_TOKENS,
            &custom.terminal,
            &from.terminal,
            &mut ignored,
        );
        let light = ui.get(SCHEME_TOKEN).map_or(0.0, luminance) > LIGHT_FROM_LUMINANCE;
        Self {
            name: ThemeName::Custom,
            base,
            scheme: if light { Scheme::Light } else { Scheme::Dark },
            minimum_contrast: from.minimum_contrast,
            ui,
            terminal,
            ignored,
        }
    }
}

fn picked(
    group: &str,
    tokens: &[&str],
    written: &Tokens,
    base: &Tokens,
    ignored: &mut Vec<String>,
) -> Tokens {
    let values = tokens.iter().map(|token| {
        let value = match written.get(token).filter(|value| is_colour(token, value)) {
            Some(value) => value.to_ascii_lowercase(),
            None => {
                ignored.push(format!("{group}.{token}"));
                base.get(token).unwrap_or_default().to_string()
            }
        };
        (token.to_string(), value)
    });
    Tokens(values.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn contrast(one: &str, other: &str) -> f64 {
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    fn settings(text: &str) -> Settings {
        serde_json::from_str(text).unwrap()
    }

    fn day() -> CustomTheme {
        CustomTheme::from(&Appearance::of(ThemeName::Day, None))
    }

    fn with(mut custom: CustomTheme, group: &str, token: &str, value: &str) -> CustomTheme {
        let tokens = if group == "ui" {
            &mut custom.ui
        } else {
            &mut custom.terminal
        };
        tokens.0.insert(token.to_string(), value.to_string());
        custom
    }

    #[test]
    fn every_shipped_theme_holds_every_colour_and_nothing_else() {
        for name in ThemeName::SHIPPED {
            let theme = name.shipped();
            assert_eq!(theme.ui.holds_exactly(&UI_TOKENS), Ok(()), "{name:?}");
            assert_eq!(
                theme.terminal.holds_exactly(&TERMINAL_TOKENS),
                Ok(()),
                "{name:?}"
            );
            assert!((1.0..=7.0).contains(&theme.minimum_contrast), "{name:?}");
            assert_eq!(
                serde_json::to_value(name).unwrap(),
                Value::String(name.word().to_string())
            );
        }
        assert_eq!(
            serde_json::to_value(ThemeName::Custom).unwrap(),
            Value::String(ThemeName::Custom.word().to_string())
        );
    }

    #[test]
    fn night_keeps_its_look_and_lifts_the_colours_hard_to_read() {
        let night = Appearance::of(ThemeName::Night, None);
        assert_eq!(night.scheme, Scheme::Dark);
        assert_eq!(night.minimum_contrast, 1.0);
        assert_eq!(night.ui.get("bg"), Some("#0e1014"));
        assert_eq!(night.ui.get("overlay"), Some("#04060aa8"));
        assert_eq!(night.terminal.get("background"), Some("#0b0d11"));
        assert_eq!(night.terminal.get("selectionBackground"), Some("#2b3b57"));
        assert_eq!(night.terminal.get("cursorAccent"), Some("#000000"));
        for (token, value) in [
            ("red", "#e26159"),
            ("green", "#4e9a06"),
            ("blue", "#5a8fe8"),
            ("magenta", "#a878c8"),
            ("brightBlack", "#747c8d"),
            ("brightRed", "#f0776e"),
        ] {
            assert_eq!(night.terminal.get(token), Some(value), "{token}");
        }
        assert!(night.ignored.is_empty());
    }

    #[test]
    fn the_text_of_every_shipped_theme_can_be_read() {
        for name in ThemeName::SHIPPED {
            let theme = name.shipped();
            let ui = |token: &'static str| theme.ui.get(token).unwrap();
            for surface in ["surface", "surfaceRaised"] {
                assert!(contrast(ui("text"), ui(surface)) >= 4.5, "{name:?}");
                assert!(contrast(ui("textMuted"), ui(surface)) >= 4.5, "{name:?}");
                assert!(contrast(ui("warning"), ui(surface)) >= 3.0, "{name:?}");
                assert!(contrast(ui("danger"), ui(surface)) >= 3.0, "{name:?}");
            }
            assert!(
                contrast(ui("accentContrast"), ui("accent")) >= 4.5,
                "{name:?}"
            );
            let light = luminance(ui(SCHEME_TOKEN)) > LIGHT_FROM_LUMINANCE;
            assert_eq!(light, theme.scheme == Scheme::Light, "{name:?}");
        }
    }

    #[test]
    fn nothing_about_the_theme_is_written_while_it_is_night() {
        let written = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!written.contains("theme") && !written.contains("customTheme"));
        assert_eq!(settings(&written), Settings::default());
    }

    #[test]
    fn an_unknown_theme_name_means_night_and_the_file_still_reads() {
        for written in ["\"sepia\"", "\"\"", "12", "null", "[\"day\"]", "\"Day\""] {
            let read = settings(&format!("{{\"theme\": {written}, \"language\": \"fr\"}}"));
            assert_eq!(read.theme, ThemeName::Night, "{written}");
            assert_eq!(read.appearance(), Appearance::of(ThemeName::Night, None));
        }
        assert_eq!(settings("{\"theme\": \"paper\"}").theme, ThemeName::Paper);
    }

    #[test]
    fn a_theme_that_was_renamed_is_read_under_its_new_name() {
        for (before, now) in [
            ("modernDark", ThemeName::Ember),
            ("modernLight", ThemeName::Sage),
            ("solarizedLight", ThemeName::Paper),
        ] {
            let read = settings(&format!("{{\"theme\": \"{before}\"}}"));
            assert_eq!(read.theme, now, "{before}");
            assert_eq!(read.appearance(), Appearance::of(now, None), "{before}");
            let written = serde_json::to_string(&read).unwrap();
            assert!(
                written.contains(&format!("\"theme\":\"{}\"", now.word())),
                "{written}"
            );
        }
    }

    #[test]
    fn a_custom_theme_started_from_a_renamed_one_keeps_its_colours() {
        let read = settings(
            "{\"theme\": \"custom\", \"customTheme\": {\"base\": \"solarizedLight\",
              \"ui\": {\"bg\": \"#fdf6e3\"}, \"terminal\": {\"red\": \"#dc322f\"}}}",
        );
        let shown = read.appearance();
        assert_eq!(shown.base, ThemeName::Paper);
        assert_eq!(shown.ui.get("bg"), Some("#fdf6e3"));
        assert_eq!(shown.terminal.get("red"), Some("#dc322f"));
        assert!(!shown.ignored.contains(&"base".to_string()));
        let written = serde_json::to_string(&read).unwrap();
        assert!(written.contains("\"base\":\"paper\""), "{written}");
    }

    #[test]
    fn a_custom_value_missing_or_badly_written_takes_the_one_of_its_base() {
        let read = settings(
            "{\"theme\": \"custom\", \"customTheme\": {\"base\": \"day\", \"later\": 1,
              \"ui\": {\"bg\": \"#ABCDEF\", \"surface\": \"red\", \"text\": \"#12345\",
                       \"accent\": 7, \"border\": \"#11223344\", \"overlay\": \"#11223344\",
                       \"warning\": \"rgb(1, 2, 3)\", \"danger\": \"#12345g\", \"unknown\": \"#000000\"},
              \"terminal\": {\"red\": \"#010203\", \"green\": \" #010203\"}}}",
        );
        let shown = read.appearance();
        let base = Appearance::of(ThemeName::Day, None);
        assert_eq!(shown.name, ThemeName::Custom);
        assert_eq!(shown.base, ThemeName::Day);
        assert_eq!(shown.minimum_contrast, base.minimum_contrast);
        assert_eq!(shown.ui.get("bg"), Some("#abcdef"));
        assert_eq!(shown.ui.get("overlay"), Some("#11223344"));
        assert_eq!(shown.terminal.get("red"), Some("#010203"));
        for token in ["surface", "text", "accent", "border", "warning", "danger"] {
            assert_eq!(shown.ui.get(token), base.ui.get(token), "{token}");
            assert!(shown.ignored.contains(&format!("ui.{token}")), "{token}");
        }
        assert_eq!(shown.terminal.get("green"), base.terminal.get("green"));
        assert!(shown.ignored.contains(&"terminal.green".to_string()));
        assert!(!shown.ignored.iter().any(|token| token == "ui.bg"
            || token == "ui.overlay"
            || token == "terminal.red"
            || token.contains("unknown")
            || token.contains("later")));
        assert_eq!(shown.ui.get("unknown"), None);
        assert_eq!(shown.ui.holds_exactly(&UI_TOKENS), Ok(()));
        assert_eq!(shown.terminal.holds_exactly(&TERMINAL_TOKENS), Ok(()));
    }

    #[test]
    fn a_custom_theme_that_cannot_be_read_at_all_shows_night() {
        let night = Appearance::of(ThemeName::Night, None);
        for custom in [
            "",
            ", \"customTheme\": 4",
            ", \"customTheme\": {}",
            ", \"customTheme\": {\"base\": \"custom\", \"ui\": [], \"terminal\": \"x\"}",
            ", \"customTheme\": {\"base\": \"sepia\"}",
        ] {
            let shown = settings(&format!("{{\"theme\": \"custom\"{custom}}}")).appearance();
            assert_eq!(shown.name, ThemeName::Custom, "{custom}");
            assert_eq!(shown.base, ThemeName::Night, "{custom}");
            assert_eq!(shown.ui, night.ui, "{custom}");
            assert_eq!(shown.terminal, night.terminal, "{custom}");
            assert_eq!(shown.ignored.len(), 37, "{custom}");
            assert_eq!(shown.ignored[0], "base");
        }
    }

    #[test]
    fn what_the_user_wrote_in_the_custom_theme_is_written_back_as_it_was() {
        let read = settings(
            "{\"theme\": \"day\", \"customTheme\": {\"base\": \"sepia\",
              \"ui\": {\"text\": \"#12345\", \"zebra\": \"x\", \"bg\": \"#ABCDEF\"},
              \"terminal\": {}}}",
        );
        let written = serde_json::to_string(&read).unwrap();
        assert!(written.contains("\"theme\":\"day\""));
        assert!(written.contains(
            "\"customTheme\":{\"base\":\"sepia\",\"ui\":{\"bg\":\"#ABCDEF\",\"text\":\"#12345\",\"zebra\":\"x\"}"
        ));
        assert_eq!(settings(&written), read);
    }

    #[test]
    fn the_first_choice_of_custom_writes_every_value_of_the_theme_shown() {
        let mut chosen = Settings::default();
        chosen.choose_theme(ThemeName::Sage);
        assert_eq!(chosen.custom_theme, None);
        chosen.choose_theme(ThemeName::Custom);
        let shown = chosen.appearance();
        let source = Appearance::of(ThemeName::Sage, None);
        assert_eq!(shown.name, ThemeName::Custom);
        assert_eq!(shown.base, ThemeName::Sage);
        assert_eq!(shown.scheme, Scheme::Light);
        assert_eq!((&shown.ui, &shown.terminal), (&source.ui, &source.terminal));
        assert!(shown.ignored.is_empty());

        let written = serde_json::to_string(&chosen).unwrap();
        let places: Vec<usize> = ["\"language\"", "\"theme\"", "\"customTheme\"", "\"base\""]
            .into_iter()
            .map(|key| written.find(key).unwrap())
            .collect();
        assert!(places.windows(2).all(|pair| pair[0] < pair[1]));
        let tokens: Vec<usize> = UI_TOKENS
            .iter()
            .chain(TERMINAL_TOKENS.iter())
            .map(|token| written.find(&format!("\"{token}\":\"#")).unwrap())
            .collect();
        assert!(tokens.windows(2).all(|pair| pair[0] < pair[1]));

        let kept = chosen.custom_theme.clone();
        chosen.choose_theme(ThemeName::Night);
        chosen.choose_theme(ThemeName::Custom);
        assert_eq!(chosen.custom_theme, kept);
        assert_eq!(chosen.appearance(), shown);
    }

    #[test]
    fn the_interface_can_only_save_a_complete_custom_theme() {
        let mut chosen = Settings::default();
        let edited = with(day(), "ui", "accent", "#FF00AA");
        chosen.customize(edited.clone()).unwrap();
        assert_eq!(chosen.theme, ThemeName::Custom);
        assert_eq!(chosen.appearance().ui.get("accent"), Some("#ff00aa"));
        assert!(chosen.appearance().ignored.is_empty());

        let mut missing = day();
        missing.terminal.0.remove("cyan");
        let refused = [
            (with(day(), "ui", "accent", "blue"), "ui.accent"),
            (with(day(), "ui", "accent", "#ff00aa80"), "ui.accent"),
            (
                with(day(), "ui", "accent", "#fff; background: url(x)"),
                "ui.accent",
            ),
            (with(day(), "ui", "glow", "#ffffff"), "ui.glow"),
            (with(day(), "terminal", "bg", "#ffffff"), "terminal.bg"),
            (missing, "terminal.cyan"),
            (
                CustomTheme {
                    base: "custom".to_string(),
                    ..day()
                },
                "base",
            ),
            (
                CustomTheme {
                    base: "sepia".to_string(),
                    ..day()
                },
                "base",
            ),
        ];
        for (custom, field) in refused {
            let answer = chosen.customize(custom);
            assert!(
                matches!(&answer, Err(CoreError::InvalidInput(named)) if named == field),
                "{field}: {answer:?}"
            );
            assert_eq!(chosen.custom_theme, Some(edited.clone()));
        }
        assert!(serde_json::from_str::<CustomTheme>(
            "{\"base\": \"day\", \"ui\": {\"bg\": 1}, \"terminal\": {}}"
        )
        .is_err());
    }

    #[test]
    fn a_custom_theme_is_light_or_dark_by_its_own_surface() {
        let mut chosen = Settings::default();
        chosen
            .customize(with(day(), "ui", "surface", "#101216"))
            .unwrap();
        assert_eq!(chosen.appearance().scheme, Scheme::Dark);
        chosen
            .customize(with(day(), "ui", "surface", "#f0f0f0"))
            .unwrap();
        assert_eq!(chosen.appearance().scheme, Scheme::Light);
    }

    #[test]
    fn only_six_hexadecimal_digits_are_a_colour_and_eight_for_the_veil() {
        assert!(is_colour("bg", "#a1B2c3"));
        assert!(is_colour("overlay", "#a1b2c3"));
        assert!(is_colour("overlay", "#a1b2c3d4"));
        for value in [
            "",
            "#",
            "a1b2c3",
            "#a1b2c",
            "#a1b2c3d",
            "#a1b2c3d4",
            "#a1b2cg",
            "#a1b2c3 ",
            "red",
            "#é1b2c",
            "var(--x)",
        ] {
            assert!(!is_colour("bg", value), "{value}");
        }
    }
}
