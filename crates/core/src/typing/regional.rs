//! Two English settings share the same model. Keep valid words as typed,
//! but prefer local spellings in completions, swipe results and fixes.
//! Use explicit roots, never a global substitution on arbitrary words.
use crate::predict::LangMode;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub enum English {
    Us,
    Uk,
}

impl English {
    pub fn for_mode(mode: &LangMode) -> Option<Self> {
        let code = match mode {
            LangMode::Single(code) => *code,
            LangMode::Auto(group) => group.iter().find(|m| m.model == "en")?.code,
        };
        match code {
            "en-GB" => Some(Self::Uk),
            "en" => Some(Self::Us),
            _ => None,
        }
    }

    /// The local form for either spelling. Preserve normal title case and
    /// capitals and leave identifiers with mixed case to the user.
    pub fn form(self, text: &str) -> Option<String> {
        if text.len() < 3 || !text.is_ascii() {
            return None;
        }
        let lower = text.to_ascii_lowercase();
        let other = PAIRS.get(&lower)?;
        let local = if matches!(self, Self::Uk) == other.1 {
            &lower
        } else {
            &other.0
        };
        if text == lower {
            Some(local.clone())
        } else if text.bytes().all(|c| c.is_ascii_uppercase()) {
            Some(local.to_ascii_uppercase())
        } else if text[1..] == lower[1..] {
            let mut word = local.clone();
            word[..1].make_ascii_uppercase();
            Some(word)
        } else {
            None
        }
    }
}

static PAIRS: LazyLock<BTreeMap<String, (String, bool)>> = LazyLock::new(|| {
    let mut pairs = BTreeMap::new();
    let mut add = |us: &str, uk: &str| {
        pairs.insert(us.into(), (uk.into(), false));
        pairs.insert(uk.into(), (us.into(), true));
    };
    // Avoid context-dependent pairs such as practice/practise, licence/license,
    // check/cheque or program/programme. Both forms have uses in British English.
    for stem in "arb arm behavi cand clam col discol endeav fav flav harb hon hum lab neighb od parl rum sav splend vig vap".split_whitespace() {
        for end in ["", "s"] {
            add(&format!("{stem}or{end}"), &format!("{stem}our{end}"));
        }
    }
    for pair in "favorite:favourite neighborhood:neighbourhood theater:theatre center:centre fiber:fibre liter:litre
        kilometer:kilometre centimeter:centimetre millimeter:millimetre caliber:calibre specter:spectre
        maneuver:manoeuvre defense:defence offense:offence pretense:pretence catalog:catalogue dialog:dialogue
        monolog:monologue mold:mould mustache:moustache installment:instalment airplane:aeroplane
        counselor:counsellor traveler:traveller encyclopedia:encyclopaedia checkbook:chequebook plow:plough
        judgment:judgement acknowledgment:acknowledgement".split_whitespace() {
        if let Some((us, uk)) = pair.split_once(':') {
            add(us, uk);
            add(&format!("{us}s"), &format!("{uk}s"));
        }
    }
    for pair in "favoritism:favouritism favorable:favourable unfavorable:unfavourable
        colored:coloured coloring:colouring colorful:colourful colorless:colourless multicolor:multicolour
        behavioral:behavioural neighboring:neighbouring favored:favoured favoring:favouring
        honored:honoured honorable:honourable flavored:flavoured savory:savoury humorless:humourless
        centered:centred centering:centring gray:grey somber:sombre jewelry:jewellery
        aluminum:aluminium pajamas:pyjamas analyze:analyse analyzed:analysed analyzing:analysing
        traveled:travelled traveling:travelling canceled:cancelled canceling:cancelling
        labeled:labelled labeling:labelling modeled:modelled modeling:modelling fueled:fuelled fueling:fuelling
        marvelous:marvellous drafty:draughty cozy:cosy aging:ageing pediatric:paediatric odorless:odourless".split_whitespace() {
        if let Some((us, uk)) = pair.split_once(':') { add(us, uk); }
    }
    for root in "apolog author bapt capital categor central character civil critic custom digit emphas equal final general global harmon immun initial internal international legal local maxim memor minim mobil modern normal optim organ personal priorit privat public real recogn reorgan special stabil standard summar synchron util visual".split_whitespace() {
        for ending in ["e", "es", "ed", "ing"] {
            add(&format!("{root}iz{ending}"), &format!("{root}is{ending}"));
        }
    }
    for root in "author capital categor central character civil custom digit final general global harmon immun initial international legal local maxim minim mobil modern normal optim organ personal priorit privat real reorgan special stabil standard synchron util visual".split_whitespace() {
        for ending in ["ation", "ations"] {
            add(&format!("{root}iz{ending}"), &format!("{root}is{ending}"));
        }
    }
    pairs
});

/// Preserve literal spellings on Space. Converting an eligible prediction
/// must neither bypass a block nor overrule the personal dictionary.
pub(super) fn localize(
    result: &mut crate::predict::Prediction,
    r: &super::query::Request,
    personal: &crate::predict::personal::Personal,
    user: &super::UserWords,
) {
    use crate::predict::{Candidate, Kind};
    // Mixed tap results have already been ranked across the selected languages.
    // Avoid changing a French "organise" or protecting Swedish "humor"
    // from an accent correction. A swipe still knows its source model.
    if matches!(r.mode, LangMode::Auto(..)) {
        return;
    }
    let Some(english) = English::for_mode(r.mode) else {
        return;
    };
    let literal = english.form(r.typed);
    if literal.is_some() {
        result.typed_known = true;
        if result
            .fix
            .as_ref()
            .is_some_and(|fix| fix.replacement.split(' ').next_back() != Some(r.typed))
        {
            result.fix = None;
            result.autocorrect = None;
        }
    }

    let regional = |word: &str| {
        let local = english.form(word)?;
        if user.owns(word) || personal.is_known(word) || personal.is_suppressed(&local) {
            return None;
        }
        Some(personal.display(&local).unwrap_or(local))
    };
    if let Some(fix) = &mut result.fix
        && fix.original == r.typed
        && let Some(local) = regional(&fix.replacement)
    {
        fix.replacement = local;
    }
    for c in &mut result.candidates {
        if c.kind != Kind::Typed
            && let Some(local) = regional(&c.text)
        {
            c.text = local;
        }
    }
    if let Some(local) = literal
        && local != r.typed
        && !personal.is_suppressed(&local)
        && !personal.is_suppressed(r.typed)
        && !personal.is_known(r.typed)
        && !user.owns(r.typed)
        && !result.candidates.is_empty()
    {
        result.candidates.insert(
            1,
            Candidate {
                text: personal.display(&local).unwrap_or(local),
                kind: Kind::Completion,
                score: 0.0,
                cost: 0.0,
            },
        );
    }
    let mut i = 0;
    while i < result.candidates.len() {
        if result.candidates[..i]
            .iter()
            .any(|c| c.text == result.candidates[i].text)
        {
            result.candidates.remove(i);
        } else {
            i += 1;
        }
    }
    result.candidates.truncate(r.max_candidates);
    if result.autocorrect.is_some() {
        result.autocorrect = result.fix.as_ref().and_then(|fix| {
            result
                .candidates
                .iter()
                .position(|c| c.text == fix.replacement)
        });
    }
}
