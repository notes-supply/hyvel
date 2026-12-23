//! The user's settings: the few things a person changes, with good
//! defaults. Stored as JSON by the host; unknown keys are ignored and missing
//! ones take their defaults, so there are no schema versions or migrations.
//! Everything else is a constant where it is used.

use serde::{Deserialize, Serialize};

const DEFAULT_HAPTICS: u32 = 25;

/// Maximum size of the user's cleanup instructions (Unicode characters).
pub const MAX_CLEANUP_PROMPT_CHARS: usize = 8192;
/// Version of the cloud-voice disclosure; a newer one asks again.
pub const VOICE_CONSENT_VERSION: u32 = 1;
pub const KEYBOARD_HEIGHT: (usize, usize) = (75, 125);
/// Hold delay in ms: AOSP LatinIME's range (its default, 300, is `hold_ms`'s).
pub const HOLD_MS: (u32, u32) = (100, 700);
/// Held Delete, characters a second (20: a delete every 50 ms, LatinIME's).
pub const DELETE_RATE: (u32, u32) = (5, 50);
/// Settings › Layout › Theme: the phone's light or dark, its wallpaper
/// colours, Hyvel's light and dark, hex's key palettes, Catppuccin, Tokyo
/// Night and developer themes; a family's own name follows the phone's
/// night mode (Theme.java, which `ThemeTest` checks against this list).
#[rustfmt::skip] // a table: one-per-line would hide the families
pub const THEMES: &[&str] = &[
    "auto", "dynamic", "light", "dark", "white", "black", "navy", "forest", "ember", "burgundy",
    "catppuccin", "catppuccin-latte", "catppuccin-frappe", "catppuccin-macchiato", "catppuccin-mocha",
    "tokyonight", "tokyonight-day", "tokyonight-storm", "tokyonight-moon", "tokyonight-night",
    "dracula", "nord", "onedark", "kanagawa", "gruvbox", "gruvbox-light", "gruvbox-dark", "solarized",
    "solarized-light", "solarized-dark", "rosepine", "rosepine-dawn", "rosepine-main", "rosepine-moon",
    "everforest", "everforest-light", "everforest-dark",
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Starting mode and the ordered keyboards on the globe.
    pub language: String,
    #[serde(default)]
    pub languages: Vec<String>,
    /// Read settings saved before the list replaced the two selectors.
    #[serde(skip_serializing)]
    pub(crate) primary: Option<String>,
    #[serde(skip_serializing)]
    pub(crate) secondary: Option<String>,
    pub arrangement: String,
    /// Direct Japanese kana entry in fields that support conversion.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kana_flick: bool,
    /// Optional, on-device completions. No pack entries enter the personal dictionary.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub word_packs: Vec<String>,
    /// Full suggestion priority, including disabled packs. Empty keeps the catalogue order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pack_order: Vec<String>,
    /// Sentence initials and the double-space shortcut in prose.
    #[serde(skip_serializing_if = "WritingStyle::is_standard")]
    pub writing_style: WritingStyle,
    /// First hold by letter, or tap by original symbol on each symbol page.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shortcuts: std::collections::BTreeMap<String, String>,
    /// Conservative: an unknown word with one clear correction; backspace
    /// right after restores what was typed.
    pub autocorrect: bool,
    /// Slide across the letters to type a word (text fields only).
    pub swipe: bool,
    /// Adaptive touch: learn where you tap each letter key, and read taps
    /// with your own key centres once they fit better.
    pub learn_touch: bool,
    /// Allow more drift on rapid taps and tune it from picks and undos.
    pub fast_taps: bool,
    /// A word you keep after undoing its correction becomes one of yours;
    /// a correction undone twice is no longer made.
    pub learn_words: bool,
    pub android_dictionary: bool,
    pub share_dictionary: bool,
    /// Switching off deletes recents and pins.
    pub clipboard_history: bool,
    pub clipboard: ClipboardPolicy,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gif_search: bool,
    /// Vibration strength in percent; 0 is off.
    pub haptics: u32,
    pub vibration_style: Vibration,
    pub release_tick: bool,
    pub gesture_ticks: bool,
    /// Cursor drag speed as a percentage of the original 12.6 dp per step.
    pub cursor_speed: u32,
    /// Earliest time held Backspace can delete words. Zero keeps deleting letters.
    pub word_delete_ms: u32,
    /// Extra time to lift before the first whole word, in milliseconds.
    pub word_pause_ms: u32,
    /// Whole words per second after the switch.
    pub word_delete_rate: u32,
    /// Key clicks, which follow the phone's touch-sound setting.
    pub key_sound: bool,
    /// How long a key is held before its menu opens (ms); Delete and the
    /// arrows start repeating 100 ms later.
    pub hold_ms: u32,
    /// Characters per second while holding Backspace.
    pub delete_rate: u32,
    /// Digits above the letters.
    pub number_row: bool,
    /// Reveal tools over the suggestions instead of keeping a separate row.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compact_toolbar: bool,
    /// What to use when the keyboard has room for two thumb halves.
    pub wide_layout: WideLayout,
    pub keyboard_height: usize,
    #[serde(skip_serializing)]
    pub(crate) keyboard_size: Option<usize>,
    /// One of [`THEMES`]; the host resolves it to colours.
    pub theme: String,
    /// What differs from the preset (Theme.java's keys, values as text);
    /// the host ignores what it does not know.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub theme_custom: serde_json::Map<String, serde_json::Value>,
    pub voice: Voice,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardPolicy {
    pub retention: Retention,
    pub clear_on_lock: bool,
    pub lock_screen: bool,
    pub passwords: bool,
    pub private: bool,
    pub sensitive: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    TenMinutes,
    Day,
    Week,
    Forever,
    #[default]
    #[serde(other)]
    Hour,
}

/// Older settings always wrote `unfolded_split`, even when left at its
/// old default. A new choice lets those installs get the new default too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WideLayout {
    Full,
    #[serde(other)]
    Split,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WritingStyle {
    Casual,
    Sentences,
    #[serde(other)]
    Standard,
}

impl WritingStyle {
    fn is_standard(&self) -> bool {
        *self == Self::Standard
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vibration {
    Off,
    Phone,
    Soft,
    Deep,
    #[serde(other)]
    Hyvel,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: "auto".into(),
            languages: vec!["en".into(), "sv".into()],
            primary: None,
            secondary: None,
            arrangement: "qwerty".into(),
            kana_flick: false,
            word_packs: Vec::new(),
            pack_order: Vec::new(),
            writing_style: WritingStyle::Standard,
            shortcuts: Default::default(),
            autocorrect: true,
            swipe: true,
            learn_touch: true,
            fast_taps: false,
            learn_words: true,
            android_dictionary: true,
            share_dictionary: false,
            clipboard_history: false,
            clipboard: ClipboardPolicy::default(),
            gif_search: false,
            haptics: DEFAULT_HAPTICS,
            vibration_style: Vibration::Hyvel,
            release_tick: true,
            gesture_ticks: true,
            cursor_speed: 100,
            word_delete_ms: 2000,
            word_pause_ms: 150,
            word_delete_rate: 3,
            key_sound: true,
            hold_ms: 300,
            delete_rate: 20,
            number_row: true,
            compact_toolbar: false,
            wide_layout: WideLayout::Split,
            keyboard_height: 100,
            keyboard_size: None,
            theme: "auto".into(),
            theme_custom: serde_json::Map::new(),
            voice: Voice::default(),
        }
    }
}

/// Dictation options, all on the settings screen: the provider,
/// models, language, clean-up (and its speed) and its prompt. Lengths and
/// deadlines are constants (`voice_api`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Voice {
    /// Old settings were always cloud. Fresh Android installs select Tiny.
    #[serde(default = "default_engine")]
    pub engine: String,
    #[serde(default)]
    pub enabled: bool,
    /// Version of the provider disclosure the user accepted (0 = none).
    #[serde(default)]
    pub consent_version: u32,
    #[serde(default = "default_endpoint")]
    pub endpoint: String,
    #[serde(default = "default_model")]
    pub model: String,
    /// literal | clean. Cleanup is an additional text request to the same endpoint.
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_cleanup_model")]
    pub cleanup_model: String,
    /// auto inherits the provider project tier; fast opts direct OpenAI Luna into Fast mode.
    #[serde(default = "automatic")]
    pub cleanup_service_tier: String,
    /// Empty uses the built-in prompt; a custom prompt replaces its editing guidance.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[serde(default)]
    pub cleanup_prompt: String,
    /// Whisper or provider language, independent of the typing language.
    #[serde(default = "automatic")]
    pub languages: String,
    #[serde(default = "keep_format")]
    pub sentence_capitals: bool,
    #[serde(default = "keep_format")]
    pub final_period: bool,
}

fn keep_format() -> bool {
    true
}

// Field defaults avoid allocating every provider string when it is already present.
fn default_engine() -> String {
    "cloud".into()
}
fn default_endpoint() -> String {
    "https://api.openai.com/v1".into()
}
fn default_model() -> String {
    "gpt-transcribe".into()
}
fn default_mode() -> String {
    "literal".into()
}
fn default_cleanup_model() -> String {
    "gpt-6-luna".into()
}
fn automatic() -> String {
    "auto".into()
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            engine: default_engine(),
            enabled: false,
            consent_version: 0,
            endpoint: default_endpoint(),
            model: default_model(),
            mode: default_mode(),
            cleanup_model: default_cleanup_model(),
            cleanup_service_tier: automatic(),
            cleanup_prompt: String::new(),
            languages: automatic(),
            sentence_capitals: true,
            final_period: true,
        }
    }
}

impl Voice {
    /// Explicit language hints supported by the selected weights. Whisper
    /// Tiny and Small have the first 99 language tokens in whisper.cpp.
    pub fn languages_for(engine: &str) -> &'static [&'static str] {
        if engine == "cloud" {
            // Keep the provider choices independent of local whisper.cpp tokens.
            &[
                "auto", "en", "sv", "en_sv", "de", "fr", "it", "es", "pt", "no", "da", "fi", "nl",
                "pl", "ja", "zh", "ko", "hi", "ar", "ru", "uk", "tr",
            ]
        } else if engine == "whistle" {
            &["auto", "en", "de", "fr", "es", "it", "nl", "pl"]
        } else if crate::offline::whisper::Model::from_id(engine).is_some_and(|m| m.english_only) {
            &["auto", "en"]
        } else {
            &[
                "auto", "en_sv", "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl",
                "ca", "nl", "ar", "sv", "it", "id", "hi", "fi", "vi", "he", "uk", "el", "ms", "cs",
                "ro", "da", "hu", "ta", "no", "th", "ur", "hr", "bg", "lt", "la", "mi", "ml", "cy",
                "sk", "te", "fa", "lv", "bn", "sr", "az", "sl", "kn", "et", "mk", "br", "eu", "is",
                "hy", "ne", "mn", "bs", "kk", "sq", "sw", "gl", "mr", "pa", "si", "km", "sn", "yo",
                "so", "af", "oc", "ka", "be", "tg", "sd", "gu", "am", "yi", "lo", "uz", "fo", "ht",
                "ps", "tk", "nn", "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "haw",
                "ln", "ha", "ba", "jw", "su",
            ]
        }
    }

    /// Why these options cannot be used, or `None`.
    pub fn problem(&self) -> Option<String> {
        let choice = |field: &str, value: &str, options: &[&str]| {
            (!options.contains(&value))
                .then(|| format!("voice.{field}: one of {}", options.join(", ")))
        };
        let model = |field: &str, value: &str| {
            let ok = !value.is_empty()
                && value.len() <= 64
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.:/".contains(c));
            (!ok).then(|| format!("voice.{field}: 1–64 characters: letters, digits, - _ . : /"))
        };
        normalize_endpoint(&self.endpoint)
            .err()
            .map(|e| format!("voice.endpoint: {e}"))
            .or_else(|| model("model", &self.model))
            .or_else(|| model("cleanup_model", &self.cleanup_model))
            .or_else(|| choice("mode", &self.mode, &["literal", "clean"]))
            .or_else(|| choice("cleanup_service_tier", &self.cleanup_service_tier, &["auto", "fast"]))
            .or_else(|| choice("engine", &self.engine, &["cloud", "tiny", "whisper", "parakeet", "whistle"])
                .filter(|_| crate::offline::whisper::Model::from_id(&self.engine).is_none()))
            .or_else(|| choice("languages", &self.languages, Self::languages_for(&self.engine)))
            .or_else(|| {
                (!valid_multiline(&self.cleanup_prompt, MAX_CLEANUP_PROMPT_CHARS)).then(|| {
                    format!("voice.cleanup_prompt: at most {MAX_CLEANUP_PROMPT_CHARS} characters; no control characters except line breaks and tabs")
                })
            })
            .or_else(|| {
                (self.enabled && self.engine == "cloud" && self.consent_version < VOICE_CONSENT_VERSION)
                    .then(|| "voice.enabled: turn voice input on in settings to accept the disclosure".into())
            })
    }
}

/// Endpoint policy: HTTPS, or plain HTTP only to loopback (local testing).
/// No credentials, query or fragment in the URL. Returns the normalised
/// base without a trailing slash.
pub fn normalize_endpoint(s: &str) -> Result<&str, String> {
    let s = s.trim().trim_end_matches('/');
    let (scheme, rest) = s
        .split_once("://")
        .ok_or("endpoint must start with https://")?;
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.rsplit_once(':').map_or(host_port, |(h, _)| h);
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    match scheme {
        "https" => {}
        "http" if loopback => {}
        _ => {
            return Err(
                "endpoint must use https:// (plain http only for localhost testing)".into(),
            );
        }
    }
    if host.is_empty()
        || rest.contains(['@', '?', '#', ' ', '\\'])
        || s.chars().any(char::is_control)
    {
        return Err("endpoint must be a plain URL without credentials, query or fragment".into());
    }
    if rest.split('/').skip(1).any(|seg| seg == ".." || seg == ".") {
        return Err("endpoint path must not contain dot segments".into());
    }
    Ok(s)
}

pub(crate) fn valid_multiline(s: &str, max_chars: usize) -> bool {
    s.chars().count() <= max_chars
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

impl Config {
    pub fn default_config() -> Config {
        Config::default()
    }

    /// Stored settings: a value out of range takes its default; dictation
    /// options that cannot be used are the reason they are not accepted.
    pub fn parse(src: &str) -> Result<Config, String> {
        let mut c: Config = serde_json::from_str(src).map_err(|e| e.to_string())?;
        c.sanitize();
        match c.voice.problem() {
            Some(p) => Err(p),
            None => Ok(c),
        }
    }

    /// First selected region of each distinct prediction model, in globe order.
    pub fn automatic_languages(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        use crate::typing::profiles;
        self.languages.iter().enumerate().filter_map(|(i, code)| {
            let profile = profiles::lookup(code)?;
            let model = profile.model?;
            (!self.languages[..i]
                .iter()
                .any(|c| profiles::model(c) == Some(model)))
            .then_some((profile.code, model))
        })
    }

    /// The local emoji catalogue is indexed in English and Swedish. An
    /// alphabetic query must also work when the app is using another script.
    /// This configuration belongs only to the picker's private session.
    pub fn for_emoji_search(mut self) -> Self {
        let latin_keys = |code: &str| !matches!(code, "ar" | "el" | "ko" | "ru" | "uk");
        if !latin_keys(&self.language) {
            self.language = self
                .languages
                .iter()
                .find(|code| latin_keys(code))
                .cloned()
                .unwrap_or_else(|| "en".into());
            self.languages = vec![self.language.clone()];
        }
        self
    }

    fn sanitize(&mut self) {
        if !self.clipboard_history {
            self.clipboard = ClipboardPolicy::default();
        }
        self.share_dictionary &= self.android_dictionary && self.learn_words;
        let keep = |v: &mut String, options: &[&str], default: &str| {
            if !options.contains(&v.as_str()) {
                *v = default.into();
            }
        };
        if self.arrangement != "auto" {
            keep(
                &mut self.arrangement,
                &crate::layouts::ARRANGEMENTS,
                "qwerty",
            );
        }
        self.shortcuts
            .retain(|key, text| crate::layouts::valid_shortcut(key, text));
        if !self.pack_order.is_empty() || !self.word_packs.is_empty() {
            // Older versions saved an alphabetized set. Derive the worker's
            // enabled list from the display order, never from that set's order.
            let packs = crate::packs::ordered(&self.pack_order);
            self.word_packs = packs
                .iter()
                .filter(|p| self.word_packs.iter().any(|id| id == p.id))
                .map(|p| p.id.into())
                .collect();
            if !self.pack_order.is_empty() {
                self.pack_order = packs.iter().map(|p| p.id.into()).collect();
            }
        }
        use crate::typing::profiles;
        let (first, second) = (self.primary.take(), self.secondary.take());
        if self.languages.is_empty() {
            self.languages = vec![
                first
                    .filter(|s| profiles::lookup(s).is_some())
                    .unwrap_or_else(|| "en".into()),
                second.unwrap_or_else(|| "sv".into()),
            ];
        }
        let mut seen = Vec::new();
        self.languages.retain(|code| {
            let Some(code) = profiles::language(code) else {
                return false;
            };
            if seen.contains(&code) {
                return false;
            }
            seen.push(code);
            true
        });
        if self.languages.is_empty() {
            self.languages.push("en".into());
        }
        if !self.languages.contains(&self.language) {
            self.language = if self.automatic_languages().nth(1).is_some() {
                "auto".into()
            } else {
                self.languages[0].clone()
            };
        }
        keep(&mut self.theme, THEMES, "auto");
        self.theme_custom
            .retain(|k, v| k.len() <= 16 && v.as_str().is_some_and(|v| v.len() <= 8));
        if self.theme_custom.len() > 16 {
            self.theme_custom.clear();
        }
        if self.voice.engine != "cloud" {
            self.voice.consent_version = 0;
        }
        self.cursor_speed = self.cursor_speed.clamp(50, 200);
        if self.word_delete_ms != 0 {
            self.word_delete_ms = self.word_delete_ms.clamp(1000, 4000);
        }
        self.word_pause_ms = self.word_pause_ms.min(500);
        self.word_delete_rate = self.word_delete_rate.clamp(1, 6);
        // Old settings expressed Off with zero strength.
        if self.haptics == 0 {
            self.vibration_style = Vibration::Off;
            self.haptics = DEFAULT_HAPTICS;
        }
        self.haptics = self.haptics.min(100);
        self.hold_ms = self.hold_ms.clamp(HOLD_MS.0, HOLD_MS.1);
        self.delete_rate = self.delete_rate.clamp(DELETE_RATE.0, DELETE_RATE.1);
        self.keyboard_height = match self.keyboard_size.take() {
            Some(size) => [75, 83, 92, 100, 108, 117, 125][size.min(6)],
            None => self
                .keyboard_height
                .clamp(KEYBOARD_HEIGHT.0, KEYBOARD_HEIGHT.1),
        };
    }

    #[expect(clippy::expect_used, reason = "plain data always serializes")]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("settings serialize")
    }

    /// Accept (or withdraw) the cloud voice disclosure: voice input on or off.
    pub fn with_voice_consent(&self, accepted: bool) -> Config {
        let mut c = self.clone();
        c.voice.consent_version = if accepted && c.voice.engine == "cloud" {
            VOICE_CONSENT_VERSION
        } else {
            0
        };
        c.voice.enabled = accepted;
        c
    }

    /// The settings a person chose in the old configuration file (any
    /// schema version; read once on the first start after the upgrade).
    /// Everything else, the layouts included, starts from the defaults.
    pub fn carry_over(old: &str) -> Config {
        let mut c = Config::default();
        let Ok(old) = old.parse::<toml::Table>() else {
            return c;
        };
        let get = |path: &str| {
            let (section, key) = path.split_once('.')?;
            old.get(section)?.get(key)
        };
        let text = |path: &str, into: &mut String| {
            if let Some(v) = get(path).and_then(toml::Value::as_str) {
                *into = v.into();
            }
        };
        let flag = |path: &str, into: &mut bool| {
            if let Some(v) = get(path).and_then(toml::Value::as_bool) {
                *into = v;
            }
        };
        text("language.mode", &mut c.language);
        flag("typing.autocorrect", &mut c.autocorrect);
        flag("typing.swipe", &mut c.swipe);
        flag("clipboard.history", &mut c.clipboard_history);
        flag("appearance.number_row", &mut c.number_row);
        text("appearance.theme", &mut c.theme);
        if get("appearance.mode").and_then(toml::Value::as_str) == Some("compact") {
            c.wide_layout = WideLayout::Full;
        }
        c.haptics = match get("feedback.haptics") {
            Some(toml::Value::Integer(p)) => (*p).clamp(0, 100) as u32,
            Some(toml::Value::String(s)) if s == "off" => 0,
            Some(toml::Value::String(s)) if s == "medium" => 55,
            Some(toml::Value::String(s)) if s == "strong" => 100,
            _ => c.haptics,
        };
        let v = &mut c.voice;
        flag("voice.enabled", &mut v.enabled);
        if let Some(n) = get("voice.consent_version").and_then(toml::Value::as_integer) {
            v.consent_version = n.clamp(0, u32::MAX as i64) as u32;
        }
        text("voice.endpoint", &mut v.endpoint);
        text("voice.model", &mut v.model);
        text("voice.languages", &mut v.languages);
        text("voice.mode", &mut v.mode);
        text("voice.cleanup_model", &mut v.cleanup_model);
        text("voice.cleanup_service_tier", &mut v.cleanup_service_tier);
        text("voice.cleanup_prompt", &mut v.cleanup_prompt);
        c.sanitize();
        if c.voice.problem().is_some() {
            c.voice = Voice::default();
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_ignore_what_they_do_not_know() {
        let c = Config::default_config();
        assert_eq!(Config::parse(&c.to_json()).unwrap(), c);
        assert!(!c.compact_toolbar);
        let compact = Config::parse(r#"{"compact_toolbar":true}"#).unwrap();
        assert!(Config::parse(&compact.to_json()).unwrap().compact_toolbar);
        assert_eq!(c.writing_style, WritingStyle::Standard);
        for style in [WritingStyle::Casual, WritingStyle::Sentences] {
            let changed = Config {
                writing_style: style,
                ..c.clone()
            };
            assert_eq!(Config::parse(&changed.to_json()).unwrap(), changed);
        }
        let c = Config::parse(
            r#"{"swipe": false, "theme": "purple", "keyboard_size": 99, "hold_ms": 5, "delete_rate": 30, "profiles": {}}"#,
        )
        .unwrap();
        assert!(!c.swipe);
        assert!(!c.compact_toolbar);
        assert_eq!((c.theme.as_str(), c.keyboard_height), ("auto", 125));
        assert_eq!((c.hold_ms, c.delete_rate), (100, 30));
        let c = Config::parse(
            r#"{"theme": "catppuccin-mocha", "theme_custom": {"accent": "89b4fa", "radius": 4, "x": "y"}}"#,
        )
        .unwrap();
        assert_eq!(c.theme, "catppuccin-mocha", "a preset is kept");
        assert_eq!(
            serde_json::Value::Object(c.theme_custom.clone()).to_string(),
            r#"{"accent":"89b4fa","x":"y"}"#,
            "changes are kept as text; the host skips keys it does not know"
        );
        assert!(Config::parse(r#"{"voice": {"endpoint": "http://example.com"}}"#).is_err());
        assert!(
            Config::parse(r#"{"voice": {"enabled": true}}"#).is_err(),
            "no consent"
        );
        assert!(
            Config::parse(&c.with_voice_consent(true).to_json())
                .unwrap()
                .voice
                .enabled
        );
        assert_eq!(
            normalize_endpoint("https://example.com/v1/"),
            Ok("https://example.com/v1")
        );
        assert!(normalize_endpoint("http://localhost:8080/v1").is_ok());
        for bad in [
            "http://example.com",
            "https://user@example.com",
            "https://x.com/v1?k=1",
            "https://x.com/../v1",
        ] {
            assert!(normalize_endpoint(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_old_file_carries_over_only_what_a_person_chose() {
        let old = r#"
            version = 26
            [appearance]
            mode = "compact"
            number_row = false
            theme = "dark"
            key_height_dp = 60
            [feedback]
            haptics = 70
            [typing]
            autocorrect = false
            word_suffix = "x"
            [language]
            mode = "sv"
            [clipboard]
            history = true
            [voice]
            enabled = true
            consent_version = 1
            endpoint = "https://example.com/v1"
            mode = "clean"
            cleanup_prompt = "Keep my style."
            review_before_insert = true
            [layout]
            name = "mine"
        "#;
        let c = Config::carry_over(old);
        assert_eq!(c.language, "sv");
        assert!(!c.autocorrect && c.swipe && c.clipboard_history && !c.number_row);
        assert_eq!(c.wide_layout, WideLayout::Full);
        assert_eq!(
            (c.theme.as_str(), c.haptics, c.keyboard_height),
            ("dark", 70, 100)
        );
        assert!(c.voice.enabled);
        assert_eq!(c.voice.endpoint, "https://example.com/v1");
        assert_eq!(
            (c.voice.mode.as_str(), c.voice.cleanup_prompt.as_str()),
            ("clean", "Keep my style.")
        );
        assert_eq!(Config::carry_over("not toml ["), Config::default());
        assert_eq!(
            Config::carry_over("[feedback]\nhaptics = \"strong\"\n[voice]\nendpoint = \"ftp://x\"")
                .haptics,
            100
        );
    }
}
