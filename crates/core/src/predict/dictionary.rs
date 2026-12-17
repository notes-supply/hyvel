//! A live view of Android's personal dictionary. Owned by the IME session,
//! never imported into Personal. Locale and shortcut behaviour follow Hex
//! (PersonalWords.kt, MIT, see licenses/hex-MIT.txt).

use super::{LangMode, UserCache};
use std::collections::{BTreeMap, HashMap};

#[derive(Default, Debug)]
struct Entries {
    words: HashMap<String, String>,
    shortcuts: BTreeMap<String, String>,
}

#[derive(Default, Debug)]
pub struct Dictionary {
    languages: HashMap<String, Entries>,
    pub(super) cache: UserCache,
}

fn family(locale: &str) -> &str {
    match locale.split(['_', '-']).next().unwrap_or("") {
        "no" => "nb",
        code => code,
    }
}

fn key(text: &str) -> String {
    text.to_lowercase().replace('’', "'")
}

impl Dictionary {
    /// Rows in provider priority order. A shortcut maps to its entire
    /// phrase, never individual words from that phrase.
    pub fn from_rows(rows: Vec<[String; 3]>) -> Option<Self> {
        let mut d = Self::default();
        for [word, shortcut, locale] in rows {
            let (word, shortcut) = (word.trim(), shortcut.trim());
            let locale = locale.trim().to_ascii_lowercase();
            let lang = family(&locale);
            if word.is_empty()
                || word.len() > 1024
                || word.contains(char::is_control)
                || (lang.is_empty() && !locale.is_empty())
            {
                continue;
            }
            if shortcut.is_empty() || key(shortcut) == key(word) {
                if crate::typing::UserWords::valid(word) {
                    d.languages
                        .entry(lang.into())
                        .or_default()
                        .words
                        .entry(key(word))
                        .or_insert_with(|| word.into());
                }
            } else if shortcut.chars().count() <= 48
                && shortcut.starts_with(char::is_alphanumeric)
                && shortcut.ends_with(char::is_alphanumeric)
                && shortcut
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '\'' | '’'))
            {
                d.languages
                    .entry(lang.into())
                    .or_default()
                    .shortcuts
                    .entry(key(shortcut))
                    .or_insert_with(|| word.into());
            }
        }
        (!d.languages.is_empty()).then_some(d)
    }

    fn active<'a>(&'a self, mode: &'a LangMode) -> impl Iterator<Item = &'a Entries> {
        mode.codes()
            .map(family)
            .chain([""])
            .filter_map(|l| self.languages.get(l))
    }

    pub(super) fn words<'a>(&'a self, mode: &'a LangMode) -> impl Iterator<Item = &'a str> {
        self.active(mode)
            .flat_map(|e| e.words.values().map(String::as_str))
    }

    /// Also used before the prediction worker has answered.
    pub(crate) fn owns(&self, mode: &LangMode, word: &str) -> bool {
        let word = key(word);
        self.active(mode).any(|e| e.words.contains_key(&word))
    }

    pub(crate) fn applies(&self, mode: &LangMode) -> bool {
        self.active(mode).next().is_some()
    }

    /// Only keep a dot or hyphen in composition for a known shortcut.
    pub(crate) fn continues(&self, mode: &LangMode, typed: &str, mark: &str) -> bool {
        let mut prefix = key(typed);
        prefix.push_str(mark);
        self.active(mode).any(|e| {
            e.shortcuts
                .range::<str, _>((
                    std::ops::Bound::Included(prefix.as_str()),
                    std::ops::Bound::Unbounded,
                ))
                .next()
                .is_some_and(|(k, _)| k.starts_with(&prefix))
        })
    }

    pub(crate) fn shortcut(&self, mode: &LangMode, typed: &str) -> Option<String> {
        let k = key(typed);
        let phrase = self.active(mode).find_map(|e| e.shortcuts.get(&k))?;
        // A leading capital carries through. All caps preserve the saved spelling.
        if typed.starts_with(char::is_uppercase)
            && (typed.chars().filter(|c| c.is_alphabetic()).count() < 2
                || typed.contains(char::is_lowercase))
            && let Some(first) = phrase.chars().next().filter(|c| c.is_lowercase())
        {
            return Some(first.to_uppercase().chain(phrase.chars().skip(1)).collect());
        }
        Some(phrase.clone())
    }
}
