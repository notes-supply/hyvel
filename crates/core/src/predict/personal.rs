//! Personal vocabulary. Stored separately from configuration (its own file
//! and export), never learned from private or sensitive fields.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub const PERSONAL_VERSION: u32 = 2;
const MAX_WORDS: usize = 20_000;
const MAX_WORD_CHARS: usize = 48;
const MAX_KEY_CHARS: usize = MAX_WORD_CHARS * 3;
/// Finite file ceiling covering every permitted canonical full export, not a
/// word-data restriction. Serde emits at most four UTF-8 bytes per scalar here
/// (quotes/backslashes take two; controls/whitespace are forbidden in words).
/// Allow generous pretty-JSON punctuation/indentation, u32 counts and origin.
/// Five independently bounded collections: accepted, preferred, two sets, pending.
// Per-entry overhead: accepted 128, preferred 32, each rule set 16,
// pending 32; root names/braces/empty-collection formatting fit in 1024.
pub const MAX_JSON_BYTES: usize =
    1024 + MAX_WORDS * (4 * (5 * MAX_KEY_CHARS + 2 * MAX_WORD_CHARS) + 128 + 32 + 2 * 16 + 32);
/// Unknown words gain familiarity after this many independent commits.
pub const LEARN_AFTER: u32 = 2;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Personal {
    pub version: u32,
    /// Changes with edits/reloads, including pending observations, for
    /// persistence. Not stored, not part of equality.
    #[serde(skip)]
    pub revision: u64,
    /// Only accepted/preferred display changes invalidate native dictionaries.
    #[serde(skip)]
    native_revision: u64,
    /// Saved/legacy words and learned familiarity. Only deliberate/legacy
    /// entries carry dictionary authority; learned entries never protect spelling.
    #[serde(default)]
    pub accepted: BTreeMap<String, Accepted>,
    /// Preferred written form for a word (lowercase key → form), e.g. `GitHub`.
    #[serde(default)]
    pub preferred: BTreeMap<String, String>,
    /// Tokens never auto-corrected (exact lowercase match).
    #[serde(default)]
    pub never_correct: BTreeSet<String>,
    /// Words never offered as suggestions or corrections.
    #[serde(default)]
    pub suppressed: BTreeSet<String>,
    /// Unknown words seen but not yet accepted (count), bounded.
    #[serde(default)]
    pub pending: BTreeMap<String, u32>,
}

impl PartialEq for Personal {
    fn eq(&self, o: &Personal) -> bool {
        self.version == o.version
            && self.accepted == o.accepted
            && self.preferred == o.preferred
            && self.never_correct == o.never_correct
            && self.suppressed == o.suppressed
            && self.pending == o.pending
    }
}

fn next_revision() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accepted {
    pub display: String,
    pub count: u32,
    /// Missing in old exports: preserve their authority, without inventing origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<WordOrigin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordOrigin {
    Saved,
    Learned,
}

impl Accepted {
    pub fn has_dictionary_authority(&self) -> bool {
        self.origin != Some(WordOrigin::Learned)
    }
}

/// The single personal-state representation shared by list/detail and strip menus.
#[derive(Debug, Serialize)]
pub struct WordState {
    pub word: String,
    pub key: String,
    pub saved: bool,
    pub learned: bool,
    pub legacy: bool,
    pub display_known: bool,
    pub observations: u32,
    pub preferred: Option<String>,
    pub never: bool,
    pub suppressed: bool,
}

/// Exact file-import change, including counts/origin rather than only UI tags.
#[derive(Debug, Serialize)]
pub struct ImportChange {
    pub key: String,
    pub kind: &'static str,
    pub before: Option<ImportWord>,
    pub after: Option<ImportWord>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ImportWord {
    pub accepted: Option<Accepted>,
    pub preferred: Option<String>,
    pub never_correct: bool,
    pub suppressed: bool,
    pub pending: Option<u32>,
}

impl Personal {
    fn import_word(&self, key: &str) -> Option<ImportWord> {
        let word = ImportWord {
            accepted: self.accepted.get(key).cloned(),
            preferred: self.preferred.get(key).cloned(),
            never_correct: self.never_correct.contains(key),
            suppressed: self.suppressed.contains(key),
            pending: self.pending.get(key).copied(),
        };
        (word.accepted.is_some()
            || word.preferred.is_some()
            || word.never_correct
            || word.suppressed
            || word.pending.is_some())
        .then_some(word)
    }

    /// Same validated store and normalized keys as export; no inferred provenance.
    pub fn import_changes(&self, replacement: &Self) -> Vec<ImportChange> {
        let keys: BTreeSet<_> = self
            .word_keys()
            .into_iter()
            .chain(replacement.word_keys())
            .collect();
        keys.into_iter()
            .filter_map(|key| {
                let before = self.import_word(key);
                let after = replacement.import_word(key);
                if before == after {
                    return None;
                }
                let kind = if before.is_none() {
                    "added"
                } else if after.is_none() {
                    "removed"
                } else {
                    "modified"
                };
                Some(ImportChange {
                    key: key.clone(),
                    kind,
                    before,
                    after,
                })
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VocabOp {
    Accept {
        word: String,
    },
    /// Learning from typing: familiarity after `LEARN_AFTER` observations.
    Observe {
        word: String,
    },
    Prefer {
        word: String,
        form: String,
    },
    ClearPreferred {
        word: String,
    },
    /// Cancel a reverted commit's familiarity without altering deliberate rules.
    Unobserve {
        word: String,
    },
    /// A correction rejects passive evidence for its predecessor.
    ForgetLearning {
        word: String,
    },
    NeverCorrect {
        word: String,
    },
    Suppress {
        word: String,
    },
    /// Remove saved/familiarity/pending state. All explicit rules, including
    /// preferred spelling, remain independent.
    Forget {
        word: String,
    },
    AllowCorrection {
        word: String,
    },
    Unsuppress {
        word: String,
    },
    Clear,
}

impl VocabOp {
    pub fn feedback(&self) -> &'static str {
        match self {
            Self::Accept { .. } => "Saved in Hyvel",
            Self::Forget { .. } => "Saved word and familiarity removed; other rules kept",
            Self::Prefer { .. } => "Preferred spelling saved",
            Self::ClearPreferred { .. } => "Preferred spelling cleared",
            Self::NeverCorrect { .. } => "Never-autocorrect rule saved",
            Self::AllowCorrection { .. } => "Never-autocorrect rule removed",
            Self::Suppress { .. } => "Suggestion suppressed",
            Self::Unsuppress { .. } => "Suggestions allowed again",
            Self::Clear => "Personal vocabulary cleared",
            Self::ForgetLearning { .. } => "Learned usage removed",
            Self::Observe { .. } | Self::Unobserve { .. } => "Familiarity updated",
        }
    }
    pub fn for_word_action(word: &str, action: &str) -> Option<Self> {
        let word = word.to_string();
        Some(match action {
            "accept" => Self::Accept { word },
            "forget" => Self::Forget { word },
            "forget_learning" => Self::ForgetLearning { word },
            "never_correct" => Self::NeverCorrect { word },
            "allow_correction" => Self::AllowCorrection { word },
            "suppress" => Self::Suppress { word },
            "unsuppress" => Self::Unsuppress { word },
            "clear_preferred" => Self::ClearPreferred { word },
            _ => return None,
        })
    }
}

fn key(word: &str) -> String {
    word.trim().to_lowercase()
}

fn normalized_key(k: &str) -> bool {
    // Lowercasing a valid 48-character display can expand Unicode scalars.
    // Keep existing exports compatible while bounding keys without a display.
    !k.is_empty()
        && k.chars().count() <= MAX_KEY_CHARS
        && !k.chars().any(|c| c.is_whitespace() || c.is_control())
        && key(k) == k
}

fn room_for_new_key(len: usize, exists: bool) -> Result<(), String> {
    if !exists && len >= MAX_WORDS {
        Err(format!("personal collection exceeds {MAX_WORDS} words"))
    } else {
        Ok(())
    }
}

fn valid(word: &str) -> bool {
    let n = word.chars().count();
    n > 0 && n <= MAX_WORD_CHARS && !word.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Personal {
    pub fn valid_word(word: &str) -> bool {
        valid(word)
    }

    pub fn word_state(&self, word: &str) -> WordState {
        let k = key(word);
        let a = self.accepted.get(&k);
        let preferred = self.preferred.get(&k).cloned();
        WordState {
            word: a
                .map(|a| a.display.clone())
                .or_else(|| preferred.clone())
                .unwrap_or_else(|| word.to_string()),
            key: k.clone(),
            saved: a.is_some_and(Accepted::has_dictionary_authority),
            learned: a.is_some_and(|a| !a.has_dictionary_authority()),
            legacy: a.is_some_and(|a| a.origin.is_none()),
            display_known: a.is_some() || preferred.is_some(),
            observations: a
                .filter(|a| !a.has_dictionary_authority())
                .map_or_else(|| self.pending.get(&k).copied().unwrap_or(0), |a| a.count),
            preferred,
            never: self.never_correct.contains(&k),
            suppressed: self.suppressed.contains(&k),
        }
    }

    fn word_keys(&self) -> BTreeSet<&String> {
        self.accepted
            .keys()
            .chain(self.preferred.keys())
            .chain(self.pending.keys())
            .chain(&self.never_correct)
            .chain(&self.suppressed)
            .collect()
    }

    pub fn word_states(&self) -> Vec<WordState> {
        self.word_keys()
            .into_iter()
            .map(|k| self.word_state(k))
            .collect()
    }

    pub fn new() -> Personal {
        let revision = next_revision();
        Personal {
            version: PERSONAL_VERSION,
            revision,
            native_revision: revision,
            ..Default::default()
        }
    }

    /// Revision of the accepted/preferred native dictionary content.
    pub fn native_revision(&self) -> u64 {
        self.native_revision
    }

    pub fn from_json(s: &str) -> Result<Personal, String> {
        if s.len() > MAX_JSON_BYTES {
            return Err(format!(
                "personal vocabulary exceeds the {MAX_JSON_BYTES}-byte schema file limit"
            ));
        }
        let mut p: Personal = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if !matches!(p.version, 1 | PERSONAL_VERSION) {
            return Err(format!(
                "unsupported personal vocabulary version {}",
                p.version
            ));
        }
        p.validate()?;
        p.version = PERSONAL_VERSION; // v1 entries keep their missing/unknown origin
        p.revision = next_revision();
        p.native_revision = p.revision;
        Ok(p)
    }

    fn validate(&self) -> Result<(), String> {
        for (name, len) in [
            ("accepted", self.accepted.len()),
            ("preferred", self.preferred.len()),
            ("never_correct", self.never_correct.len()),
            ("suppressed", self.suppressed.len()),
            ("pending", self.pending.len()),
        ] {
            if len > MAX_WORDS {
                return Err(format!("{name} exceeds {MAX_WORDS} words"));
            }
        }
        for (k, a) in &self.accepted {
            if !normalized_key(k)
                || !valid(&a.display)
                || key(&a.display) != *k
                || a.count == 0
                || (a.origin == Some(WordOrigin::Learned) && a.count < LEARN_AFTER)
                || (self.version == 1 && self.suppressed.contains(k))
            {
                return Err("invalid accepted word, display or count".into());
            }
        }
        for (k, form) in &self.preferred {
            if !normalized_key(k) || !valid(form) || key(form) != *k {
                return Err("preferred form must match its normalized word key".into());
            }
        }
        if self
            .never_correct
            .iter()
            .chain(&self.suppressed)
            .any(|k| !normalized_key(k))
        {
            return Err(
                "personal word keys must be normalized and contain no spaces or controls".into(),
            );
        }
        for (k, n) in &self.pending {
            if !normalized_key(k)
                || !(1..LEARN_AFTER).contains(n)
                || self.accepted.contains_key(k)
                || self.suppressed.contains(k)
            {
                return Err("invalid pending word or observation count".into());
            }
        }
        Ok(())
    }

    #[expect(
        clippy::expect_used,
        reason = "Only derived JSON types, finite integers and string-keyed maps are serialized"
    )]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("serializes")
    }

    pub fn apply(&mut self, op: &VocabOp) -> Result<(), String> {
        self.revision = next_revision();
        let word = match op {
            VocabOp::Clear => {
                *self = Personal::new();
                return Ok(());
            }
            VocabOp::Observe { word } => {
                self.observe_unknown(word);
                return Ok(());
            }
            VocabOp::Accept { word }
            | VocabOp::Prefer { word, .. }
            | VocabOp::ClearPreferred { word }
            | VocabOp::Unobserve { word }
            | VocabOp::ForgetLearning { word }
            | VocabOp::NeverCorrect { word }
            | VocabOp::Suppress { word }
            | VocabOp::Forget { word }
            | VocabOp::AllowCorrection { word }
            | VocabOp::Unsuppress { word } => word.trim(),
        };
        let removal = matches!(
            op,
            VocabOp::Forget { .. }
                | VocabOp::ForgetLearning { .. }
                | VocabOp::ClearPreferred { .. }
                | VocabOp::AllowCorrection { .. }
                | VocabOp::Unsuppress { .. }
        );
        // Old rule-only entries retain just a normalized key, which may have
        // expanded during Unicode lowercasing. Cleanup must remain possible;
        // this does not admit longer displays through any insertion operation.
        if !valid(word) && !(removal && normalized_key(word)) {
            return Err("words must be 1–48 characters without spaces".into());
        }
        let k = key(word);
        let mut content_changed = false;
        match op {
            VocabOp::Accept { .. } => {
                room_for_new_key(self.accepted.len(), self.accepted.contains_key(&k))?;
                self.pending.remove(&k);
                let e = self.accepted.entry(k).or_insert(Accepted {
                    display: word.to_string(),
                    count: 0,
                    origin: Some(WordOrigin::Saved),
                });
                content_changed = e.count == 0 || !e.has_dictionary_authority();
                // First-person casing is an explicit choice, not just a
                // case-folded key. A later explicit Add must replace an
                // earlier canonical spelling (and vice versa).
                if e.display != word {
                    e.display = word.to_string();
                    content_changed = true;
                }
                e.origin = Some(WordOrigin::Saved);
                e.count = e.count.saturating_add(1);
            }
            VocabOp::Prefer { form, .. } => {
                if !valid(form) || key(form) != k {
                    return Err(
                        "preferred form must be the same word with different spelling/casing"
                            .into(),
                    );
                }
                room_for_new_key(self.preferred.len(), self.preferred.contains_key(&k))?;
                let form = form.trim().to_string();
                content_changed = self.preferred.get(&k) != Some(&form);
                self.preferred.insert(k, form);
            }
            VocabOp::NeverCorrect { .. } => {
                room_for_new_key(self.never_correct.len(), self.never_correct.contains(&k))?;
                self.never_correct.insert(k);
            }
            VocabOp::Suppress { .. } => {
                room_for_new_key(self.suppressed.len(), self.suppressed.contains(&k))?;
                self.pending.remove(&k);
                self.suppressed.insert(k);
            }
            VocabOp::Forget { .. } => {
                content_changed = self
                    .accepted
                    .remove(&k)
                    .is_some_and(|a| a.has_dictionary_authority());
                self.pending.remove(&k);
            }
            VocabOp::ClearPreferred { .. } => {
                content_changed = self.preferred.remove(&k).is_some();
            }
            VocabOp::ForgetLearning { .. } => {
                self.pending.remove(&k);
                if self
                    .accepted
                    .get(&k)
                    .is_some_and(|a| !a.has_dictionary_authority())
                {
                    self.accepted.remove(&k);
                }
            }
            VocabOp::Unobserve { .. } => {
                if let Some(a) = self
                    .accepted
                    .get_mut(&k)
                    .filter(|a| !a.has_dictionary_authority())
                {
                    a.count = a.count.saturating_sub(1);
                    if a.count < LEARN_AFTER {
                        let count = a.count;
                        self.accepted.remove(&k);
                        if count > 0 {
                            self.pending.insert(k, count);
                        }
                    }
                } else if let Some(n) = self.pending.get_mut(&k) {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        self.pending.remove(&k);
                    }
                }
            }
            VocabOp::AllowCorrection { .. } => {
                self.never_correct.remove(&k);
            }
            VocabOp::Unsuppress { .. } => {
                self.suppressed.remove(&k);
            }
            VocabOp::Clear | VocabOp::Observe { .. } => unreachable!(),
        }
        self.bound();
        if content_changed {
            self.native_revision = next_revision();
        }
        Ok(())
    }

    /// Ordinary typing promotes familiarity, never dictionary/preferred authority.
    pub fn observe_unknown(&mut self, word: &str) -> bool {
        self.revision = next_revision();
        if !valid(word) {
            return false;
        }
        let k = key(word);
        if self.suppressed.contains(&k) {
            return false;
        }
        if let Some(a) = self.accepted.get_mut(&k) {
            if !a.has_dictionary_authority() {
                a.count = a.count.saturating_add(1);
            }
            return false;
        }
        let n = self.pending.entry(k.clone()).or_insert(0);
        *n = n.saturating_add(1);
        if *n >= LEARN_AFTER {
            let count = *n;
            self.pending.remove(&k);
            self.accepted.insert(
                k,
                Accepted {
                    display: word.to_string(),
                    count,
                    origin: Some(WordOrigin::Learned),
                },
            );
            self.bound();
            self.accepted.contains_key(&key(word))
        } else {
            self.bound();
            false
        }
    }

    pub fn is_known(&self, word: &str) -> bool {
        let k = key(word);
        self.accepted
            .get(&k)
            .is_some_and(Accepted::has_dictionary_authority)
            || self.never_correct.contains(&k)
            || self.preferred.contains_key(&k)
    }

    pub fn is_suppressed(&self, word: &str) -> bool {
        self.suppressed.contains(&key(word))
    }

    pub fn never_corrects(&self, word: &str) -> bool {
        self.never_correct.contains(&key(word))
    }

    pub fn display(&self, word: &str) -> Option<String> {
        let k = key(word);
        self.preferred.get(&k).cloned().or_else(|| {
            self.accepted
                .get(&k)
                .filter(|a| a.has_dictionary_authority())
                .map(|a| a.display.clone())
        })
    }

    fn bound(&mut self) {
        while self.pending.len() > MAX_WORDS {
            let _ = self.pending.pop_first();
        }
        while self.accepted.len() > MAX_WORDS {
            let Some(k) = self
                .accepted
                .iter()
                .filter(|(_, a)| !a.has_dictionary_authority())
                .min_by_key(|(_, a)| a.count)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.accepted.remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgetting_from_a_row_only_retires_passive_evidence() {
        for observations in [1, LEARN_AFTER] {
            let mut p = Personal::new();
            for _ in 0..observations {
                p.observe_unknown("shorline");
            }
            p.apply(&VocabOp::Prefer {
                word: "shorline".into(),
                form: "ShorLine".into(),
            })
            .unwrap();
            p.apply(&VocabOp::NeverCorrect {
                word: "shorline".into(),
            })
            .unwrap();
            let forget = VocabOp::for_word_action("ShorLine", "forget_learning").unwrap();
            p.apply(&forget).unwrap();
            let mut p = Personal::from_json(&p.to_json()).unwrap();
            let state = p.word_state("shorline");
            assert!(!state.learned && state.never);
            assert_eq!(state.observations, 0);
            assert_eq!(state.preferred.as_deref(), Some("ShorLine"));
            p.apply(&VocabOp::Accept {
                word: "ShorLine".into(),
            })
            .unwrap();
            p.apply(&forget).unwrap();
            assert!(p.word_state("shorline").saved);
        }
    }

    #[test]
    fn a_pending_word_can_be_forgotten_by_its_expanded_key() {
        let mut p = Personal::new();
        let word = "İ".repeat(48);
        p.observe_unknown(&word);
        let row = p.word_states().pop().unwrap();
        assert_eq!(row.word.chars().count(), 96);
        p.apply(&VocabOp::ForgetLearning { word: row.word })
            .unwrap();
        assert!(p.word_states().is_empty());
    }

    /// Each rule the user sets is kept on its own and survives a restart;
    /// a suppressed word is never relearned.
    #[test]
    fn each_word_rule_is_removed_on_its_own_and_survives_a_restart() {
        let mut p = Personal::new();
        for op in [
            VocabOp::Accept {
                word: "GitHub".into(),
            },
            VocabOp::Prefer {
                word: "github".into(),
                form: "GitHub".into(),
            },
            VocabOp::NeverCorrect {
                word: "github".into(),
            },
            VocabOp::Suppress {
                word: "github".into(),
            },
            VocabOp::Forget {
                word: "github".into(),
            },
        ] {
            p.apply(&op).unwrap();
        }
        let state = p.word_state("github");
        assert!(!state.saved && state.never && state.suppressed);
        assert_eq!(state.preferred.as_deref(), Some("GitHub"));
        p.apply(&VocabOp::ClearPreferred {
            word: "github".into(),
        })
        .unwrap();
        p.apply(&VocabOp::Accept {
            word: "GitHub".into(),
        })
        .unwrap();
        assert!(
            p.is_suppressed("github"),
            "Add does not clear a suppression"
        );
        assert!(!p.observe_unknown("github") && !p.observe_unknown("github"));
        assert_eq!(Personal::from_json(&p.to_json()).unwrap(), p);
    }
}
