//! Offline emoji metadata: the validated immutable catalogue parsed from the
//! packaged `emoji.tsv`, its category projection, English/Swedish search and
//! ranking, FE0F-insensitive lookup, base/variant identities, glyph-support
//! filtering and the portable recent-list ordering.
//!
//! Android keeps asset reading, the platform font check (`Paint.hasGlyph`,
//! supplied once as a mask over [`EmojiCatalog::sequences`]), preference I/O
//! and the picker. Nothing here synthesizes a sequence: skin-tone, ZWJ and
//! mixed-tone clusters are exactly the asset's rows.
//!
//! Search reproduces the former Java owner exactly: Java
//! `toLowerCase(Locale.ROOT)`, NFD, drop non-spacing marks (Mn), keep
//! `Character.isLetterOrDigit` code points (General_Category Lu/Ll/Lt/Lm/Lo/Nd,
//! not Rust's broader `is_alphanumeric`) plus `+`/`#`, and collapse every other
//! run into one space. Queries match by AND word prefix; exact names rank
//! before name prefixes, then keyword matches, each in catalogue order.

use std::collections::{HashMap, HashSet};
use std::fmt;

use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

/// Bound of the persisted recent list (`hyvel-ui/recent_emoji`).
pub const RECENT_LIMIT: usize = 32;

/// Why packaged metadata or a glyph mask was rejected. Rejection is whole:
/// no partially parsed catalogue is ever returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    /// The bytes are not UTF-8; `line` holds the first invalid byte.
    InvalidUtf8 { line: usize },
    /// Not exactly seven tab-separated fields, or an empty category,
    /// sequence or Unicode name.
    InvalidRow { line: usize },
    /// The FE0F-insensitive sequence identity was already defined.
    DuplicateSequence { line: usize },
    /// A variant names a base sequence that is not a base row.
    OrphanVariant { line: usize },
    /// A glyph-support mask that does not cover exactly every entry.
    MaskLength { expected: usize, actual: usize },
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogError::InvalidUtf8 { line } => {
                write!(f, "Invalid emoji metadata at line {line}: not UTF-8")
            }
            CatalogError::InvalidRow { line } => write!(f, "Invalid emoji metadata at line {line}"),
            CatalogError::DuplicateSequence { line } => {
                write!(
                    f,
                    "Invalid emoji metadata at line {line}: duplicate sequence"
                )
            }
            CatalogError::OrphanVariant { line } => {
                write!(f, "Emoji variant without a base at line {line}")
            }
            CatalogError::MaskLength { expected, actual } => {
                write!(f, "Glyph mask has {actual} entries; expected {expected}")
            }
        }
    }
}

impl std::error::Error for CatalogError {}

/// One base or variant. Indices refer to [`EmojiCatalog::entries`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    /// The complete Unicode sequence as packaged (fully qualified).
    pub emoji: String,
    /// English CLDR name, or the Unicode name when CLDR has none.
    pub name: String,
    /// Swedish CLDR name; may be empty.
    pub swedish_name: String,
    pub category: String,
    /// `None` for a base; a variant's base entry otherwise.
    pub base: Option<usize>,
    /// A base's variants in source order; empty for a variant.
    pub variants: Vec<usize>,
    english_key: String,
    swedish_key: String,
    /// `" " + normalize(unicode name, name, Swedish name, keywords)`.
    search_text: String,
}

impl EmojiEntry {
    fn from_fields(fields: &[&str; 7], base: bool) -> Self {
        let [category, emoji, unicode_name, en_name, sv_name, keywords, _] = *fields;
        let name = if en_name.is_empty() {
            unicode_name
        } else {
            en_name
        };
        EmojiEntry {
            emoji: emoji.to_owned(),
            name: name.to_owned(),
            swedish_name: sv_name.to_owned(),
            category: category.to_owned(),
            base: None,
            variants: Vec::new(),
            // Variants can only be found by sequence. They never enter
            // search results, even if a glyph mask removes their base.
            english_key: if base { normalize(name) } else { String::new() },
            swedish_key: if base {
                normalize(sv_name)
            } else {
                String::new()
            },
            search_text: if base {
                let mut text = normalize(&format!("{unicode_name} {name} {sv_name} {keywords}"));
                text.insert(0, ' ');
                text
            } else {
                String::new()
            },
        }
    }
}

/// An immutable, validated catalogue. Every base and variant is an entry
/// with a stable index; bases precede their variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiCatalog {
    entries: Vec<EmojiEntry>,
    bases: Vec<usize>,
    categories: Vec<(String, Vec<usize>)>,
    lookup: HashMap<String, usize>,
    /// A short prefix narrows the search. Full matching still checks every token.
    prefixes: HashMap<[u8; 2], Vec<usize>>,
}

impl EmojiCatalog {
    /// Parse the packaged seven-column TSV (`category emoji unicode_name
    /// en_name sv_name keywords base_emoji`). Empty lines and `#` comments
    /// are skipped; lines end like Java's `BufferedReader.readLine`.
    pub fn parse(bytes: &[u8]) -> Result<Self, CatalogError> {
        let text = std::str::from_utf8(bytes).map_err(|e| CatalogError::InvalidUtf8 {
            line: line_of(bytes, e.valid_up_to()),
        })?;
        let mut bases: Vec<EmojiEntry> = Vec::new();
        let mut base_index: HashMap<&str, usize> = HashMap::new();
        let mut variants: Vec<(usize, &str, EmojiEntry)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for (number, line) in java_lines(text) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let Ok(fields) = <[&str; 7]>::try_from(fields) else {
                return Err(CatalogError::InvalidRow { line: number });
            };
            if fields[0].is_empty() || fields[1].is_empty() || fields[2].is_empty() {
                return Err(CatalogError::InvalidRow { line: number });
            }
            if !seen.insert(identity(fields[1])) {
                return Err(CatalogError::DuplicateSequence { line: number });
            }
            let base = if fields[6] == "-" { "" } else { fields[6] };
            let entry = EmojiEntry::from_fields(&fields, base.is_empty());
            if base.is_empty() {
                base_index.insert(fields[1], bases.len());
                bases.push(entry);
            } else {
                variants.push((number, base, entry));
            }
        }
        let mut groups: Vec<(EmojiEntry, Vec<EmojiEntry>)> =
            bases.into_iter().map(|b| (b, Vec::new())).collect();
        for (line, base, entry) in variants {
            // The base column must name a base row exactly, as before.
            let Some(group) = base_index.get(base).and_then(|&i| groups.get_mut(i)) else {
                return Err(CatalogError::OrphanVariant { line });
            };
            group.1.push(entry);
        }
        Ok(Self::from_groups(groups))
    }

    fn from_groups(groups: Vec<(EmojiEntry, Vec<EmojiEntry>)>) -> Self {
        let mut entries = Vec::new();
        let mut bases = Vec::with_capacity(groups.len());
        let mut categories: Vec<(String, Vec<usize>)> = Vec::new();
        let mut lookup = HashMap::new();
        let mut prefixes: HashMap<[u8; 2], Vec<usize>> = HashMap::new();
        for (mut base, group_variants) in groups {
            let index = entries.len();
            bases.push(index);
            for word in base.search_text.split_ascii_whitespace() {
                // Raw bytes work for all scripts. Collisions in a multi-byte
                // character only enlarge the list checked by the matcher.
                let bytes = word.as_bytes();
                for n in 1..=bytes.len().min(2) {
                    let mut key = [0; 2];
                    key[..n].copy_from_slice(&bytes[..n]);
                    let indices = prefixes.entry(key).or_default();
                    if indices.last() != Some(&index) {
                        indices.push(index);
                    }
                }
            }
            match categories
                .iter_mut()
                .find(|(name, _)| *name == base.category)
            {
                Some((_, members)) => members.push(index),
                None => categories.push((base.category.clone(), vec![index])),
            }
            base.base = None;
            base.variants = (index + 1..=index + group_variants.len()).collect();
            lookup.insert(identity(&base.emoji), index);
            entries.push(base);
            for mut variant in group_variants {
                variant.base = Some(index);
                variant.variants = Vec::new();
                lookup.insert(identity(&variant.emoji), entries.len());
                entries.push(variant);
            }
        }
        EmojiCatalog {
            entries,
            bases,
            categories,
            lookup,
            prefixes,
        }
    }

    pub fn entries(&self) -> &[EmojiEntry] {
        &self.entries
    }

    /// Base indices in source order.
    pub fn bases(&self) -> &[usize] {
        &self.bases
    }

    /// The sequence of every entry, in index order: the glyph-mask domain.
    pub fn sequences(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.emoji.as_str()).collect()
    }

    /// Keep entries whose glyph the platform font supports. An unsupported
    /// base hides all of its variants. Indices are reassigned; categories
    /// left without a supported base disappear.
    pub fn filtered(&self, supported: &[bool]) -> Result<Self, CatalogError> {
        if supported.len() != self.entries.len() {
            return Err(CatalogError::MaskLength {
                expected: self.entries.len(),
                actual: supported.len(),
            });
        }
        let ok = |i: usize| supported.get(i).copied().unwrap_or(false);
        let mut groups = Vec::new();
        for &b in &self.bases {
            let Some(base) = self.entries.get(b) else {
                continue;
            };
            if !ok(b) {
                continue;
            }
            let variants = base
                .variants
                .iter()
                .filter(|&&v| ok(v))
                .filter_map(|&v| self.entries.get(v).cloned())
                .collect();
            groups.push((base.clone(), variants));
        }
        Ok(Self::from_groups(groups))
    }

    /// Category names in source order (first appearance among bases).
    pub fn categories(&self) -> impl Iterator<Item = &str> {
        self.categories.iter().map(|(name, _)| name.as_str())
    }

    /// The category's bases in source order; empty for an unknown name.
    pub fn category(&self, name: &str) -> &[usize] {
        self.categories
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, members)| members.as_slice())
            .unwrap_or(&[])
    }

    /// The entry (base or variant) with this sequence, ignoring U+FE0F.
    pub fn find(&self, emoji: &str) -> Option<usize> {
        self.lookup.get(&identity(emoji)).copied()
    }

    /// AND word-prefix search over Unicode names and CLDR English/Swedish
    /// names and keywords; results are bases. A literal sequence (a base or
    /// any of its variants) returns only its base.
    pub fn search(&self, query: &str, limit: usize) -> Vec<usize> {
        if limit == 0 {
            return Vec::new();
        }
        if let Some(found) = self.find(java_trim(query)) {
            let base = self
                .entries
                .get(found)
                .and_then(|e| e.base)
                .unwrap_or(found);
            return vec![base];
        }
        let normalized = normalize(query);
        if normalized.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<String> = normalized.split(' ').map(|t| format!(" {t}")).collect();
        let mut candidates = self.bases.as_slice();
        for token in &tokens {
            let bytes = &token.as_bytes()[1..]; // skip the space used for word matching
            let key = [bytes[0], bytes.get(1).copied().unwrap_or(0)];
            let Some(indices) = self.prefixes.get(&key) else {
                return Vec::new();
            };
            if indices.len() < candidates.len() {
                candidates = indices;
            }
        }
        let mut exact = Vec::new();
        let mut prefix = Vec::new();
        let mut keywords = Vec::new();
        for &index in candidates {
            let Some(entry) = self.entries.get(index) else {
                continue;
            };
            if !tokens
                .iter()
                .all(|t| entry.search_text.contains(t.as_str()))
            {
                continue;
            }
            let bucket = if entry.english_key == normalized || entry.swedish_key == normalized {
                &mut exact
            } else if entry.english_key.starts_with(&normalized)
                || entry.swedish_key.starts_with(&normalized)
            {
                &mut prefix
            } else {
                &mut keywords
            };
            if bucket.len() < limit {
                bucket.push(index);
            }
        }
        exact
            .into_iter()
            .chain(prefix)
            .chain(keywords)
            .take(limit)
            .collect()
    }

    /// Each stored recent value that is in this catalogue, in order. A
    /// toned variant stays that variant; values absent from the (glyph
    /// filtered) catalogue are skipped but never removed from storage.
    pub fn recent<S: AsRef<str>>(&self, history: &[S]) -> Vec<usize> {
        history
            .iter()
            .filter_map(|v| self.find(v.as_ref()))
            .collect()
    }
}

/// The new recent ordering: `newest` before `older`, first occurrence wins,
/// empty values dropped, at most [`RECENT_LIMIT`] values.
pub fn merge_recent<S: AsRef<str>>(newest: &[S], older: &[S]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    for value in newest.iter().chain(older) {
        if merged.len() == RECENT_LIMIT {
            break;
        }
        let value = value.as_ref();
        if !value.is_empty() && !merged.iter().any(|m| m == value) {
            merged.push(value.to_owned());
        }
    }
    merged
}

/// The FE0F-insensitive sequence identity.
fn identity(emoji: &str) -> String {
    emoji.replace('\u{FE0F}', "")
}

/// Java `String.trim()`: strips code points at or below U+0020 only.
fn java_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c <= ' ')
}

/// Java `Character.isLetterOrDigit`: General_Category L* (no `LC` subset
/// distinction) or Nd. Excludes Nl/No and marks, unlike `char::is_alphanumeric`.
fn letter_or_digit(category: GeneralCategory) -> bool {
    matches!(
        category,
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
    )
}

/// Search key normalization; see the module documentation.
pub fn normalize(text: &str) -> String {
    // Rust's full lowercase mapping matches Java's root-locale String
    // lowercasing: U+0130 becomes `i` + U+0307 and final sigma is contextual.
    let lower = text.to_lowercase();
    let mut result = String::with_capacity(lower.len());
    let mut separator = true;
    for c in lower.nfd() {
        let category = get_general_category(c);
        if category == GeneralCategory::NonspacingMark {
            continue;
        }
        if letter_or_digit(category) || c == '+' || c == '#' {
            result.push(c);
            separator = false;
        } else if !separator {
            result.push(' ');
            separator = true;
        }
    }
    if separator && !result.is_empty() {
        result.pop();
    }
    result
}

/// Lines as Java's `BufferedReader.readLine` yields them: terminated by
/// `\n`, `\r` or `\r\n`, numbered from 1, with no empty final line after a
/// trailing terminator.
fn java_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut rest = text;
    let mut number = 0;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        number += 1;
        let (line, next) = match rest.find(['\n', '\r']) {
            Some(end) => {
                let skip = if rest[end..].starts_with("\r\n") {
                    2
                } else {
                    1
                };
                (&rest[..end], &rest[end + skip..])
            }
            None => (rest, ""),
        };
        rest = next;
        Some((number, line))
    })
}

/// The `java_lines` number of the line containing byte `offset`.
fn line_of(bytes: &[u8], offset: usize) -> usize {
    let before = bytes.get(..offset).unwrap_or(bytes);
    let mut line = 1;
    let mut i = 0;
    while let Some(&b) = before.get(i) {
        if b == b'\n' || (b == b'\r' && before.get(i + 1) != Some(&b'\n')) {
            line += 1;
        }
        i += 1;
    }
    line
}
