//! Settings, the keyboard and the prediction worker share these choices.
//! A region may share a model. A script may have keys without a model.
#[derive(serde::Serialize)]
pub struct Profile {
    pub code: &'static str,
    pub name: &'static str,
    pub native: &'static str,
    pub badge: &'static str,
    pub model: Option<&'static str>,
}

const fn profile(
    code: &'static str,
    name: &'static str,
    native: &'static str,
    badge: &'static str,
    model: Option<&'static str>,
) -> Profile {
    Profile {
        code,
        name,
        native,
        badge,
        model,
    }
}

// The original "en" settings key keeps US English on upgrades.
#[rustfmt::skip]
pub const PROFILES: &[Profile] = &[
    profile("en", "English (US)", "English (US)", "EN", Some("en")),
    profile("sv", "Swedish", "Svenska", "SV", Some("sv")),
    profile("en-GB", "English (UK)", "English (UK)", "UK", Some("en")),
    profile("es", "Spanish", "Español", "ES", Some("es")),
    profile("de", "German", "Deutsch", "DE", Some("de")),
    profile("fr", "French (France)", "Français", "FR", Some("fr")),
    profile("fr-CA", "French (Canada)", "Français (CA)", "CA", Some("fr")),
    profile("fr-CH", "French (Switzerland)", "Français (CH)", "CH", Some("fr")),
    profile("it", "Italian", "Italiano", "IT", Some("it")),
    profile("nb", "Norwegian Bokmål", "Norsk", "NB", Some("nb")),
    profile("pt", "Portuguese", "Português", "PT", Some("pt")),
    profile("ar", "Arabic", "العربية", "AR", None),
    profile("zh", "Chinese (Simplified)", "简体中文", "ZH", None),
    profile("cs", "Czech", "Čeština", "CS", None),
    profile("nl", "Dutch", "Nederlands", "NL", None),
    profile("el", "Greek", "Ελληνικά", "EL", None),
    profile("hu", "Hungarian", "Magyar", "HU", None),
    profile("ja", "Japanese", "日本語", "JA", None),
    profile("ko", "Korean", "한국어", "KO", None),
    profile("pl", "Polish", "Polski", "PL", None),
    profile("ro", "Romanian", "Română", "RO", None),
    profile("ru", "Russian", "Русский", "RU", None),
    profile("sr-Latn", "Serbian (Latin)", "Srpski", "SR", None),
    profile("sk", "Slovak", "Slovenčina", "SK", None),
    profile("tr", "Turkish", "Türkçe", "TR", None),
    profile("uk", "Ukrainian", "Українська", "UA", None),
];

pub fn lookup(code: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.code == code)
}

pub fn language(code: &str) -> Option<&'static str> {
    lookup(code).map(|p| p.code)
}

pub fn model(code: &str) -> Option<&'static str> {
    lookup(code)?.model
}

pub fn can_mix(a: &str, b: &str) -> bool {
    matches!((model(a), model(b)), (Some(x), Some(y)) if x != y)
}
