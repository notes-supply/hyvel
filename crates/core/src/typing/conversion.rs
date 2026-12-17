//! Offline script conversion. The worker ranks full readings and prefixes.
//! A pick consumes exactly the bytes it matched, even across a separator.

use super::{kana::Kana, pinyin::Pinyin, romaji};
use crate::predict::{Candidate, Kind, Prediction};
use std::{path::Path, sync::Arc};

pub const LIMIT: usize = 128;

#[derive(Clone, Debug)]
pub(crate) struct Input {
    pub raw: String,
    /// Just the preceding Hanzi for two-character phrase ranking.
    pub preceding: Option<char>,
}

#[derive(Clone, Default)]
pub(crate) struct Dictionaries {
    kana: Option<Arc<Kana>>,
    pinyin: Option<Arc<Pinyin>>,
}

impl Dictionaries {
    pub fn load(&mut self, dir: &Path, code: &str) -> Result<(), String> {
        let read = |file: &str| std::fs::read(dir.join(file)).map_err(|e| format!("{file}: {e}"));
        match code {
            "zh" if self.pinyin.is_none() => {
                let data = Pinyin::new(read("zh.pinyin")?).ok_or("Invalid Pinyin dictionary")?;
                self.pinyin = Some(Arc::new(data));
            }
            "ja" if self.kana.is_none() => {
                let data = Kana::new(read("ja.kana")?).ok_or("Invalid kana dictionary")?;
                self.kana = Some(Arc::new(data));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn predict(&self, code: &str, typed: &str, input: &Input) -> Prediction {
        let mut p = Prediction::typed_only(typed);
        p.typed_known = true;
        if typed.is_empty() {
            return p;
        }
        let ranked = match code {
            "zh" => self
                .pinyin
                .as_ref()
                .map(|d| d.choices(typed, input.preceding, LIMIT)),
            "ja" => self.kana.as_ref().map(|d| {
                d.candidates(typed, 16)
                    .into_iter()
                    .map(|w| (w, typed.len()))
                    .collect()
            }),
            _ => None,
        };
        let mut choices = Vec::new();
        let mut literal_first = false;
        for (text, n) in ranked.unwrap_or_default() {
            if text == typed {
                literal_first = choices.is_empty();
            } else {
                choices.push(candidate(text, Kind::Conversion(n)));
            }
        }
        let position = if literal_first {
            0
        } else {
            choices.len().min(if code == "ja" { 2 } else { 5 })
        };
        choices.splice(position..position, p.candidates);
        if code == "ja" {
            let katakana = romaji::katakana(typed);
            if !choices.iter().any(|c| c.text == katakana) {
                choices.insert(position + 1, candidate(katakana, Kind::Script));
            }
            if !input.raw.is_empty() && !choices.iter().any(|c| c.text == input.raw) {
                choices.push(candidate(input.raw.clone(), Kind::Script));
            }
        }
        p.candidates = choices;
        p
    }
}

fn candidate(text: String, kind: Kind) -> Candidate {
    Candidate {
        text,
        kind,
        score: 0.0,
        cost: 0.0,
    }
}
