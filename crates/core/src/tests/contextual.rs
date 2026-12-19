//! Contextual prediction end to end on the host: the session (touches,
//! editor text, commits, picks, vocabulary edits) → the worker path the
//! Android glue runs (`Predictor::suggest`) → the typing core with the
//! shipped models (android/app/src/main/assets/typing), which also give the
//! session's language evidence → results applied by the session.
//! Expectations are observed behaviour on real data, asserted as
//! properties (a word is offered, ranks above another, …), not a phrase
//! list built into a test dictionary.

use super::agent_log::Doc;
use crate::predict::language::LanguageEvidence;
use crate::typing::Languages;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use crate::config::Config;
use crate::effect::{CandidateItem, Effect};
use crate::predict::{LangMode, Predictor};
use crate::session::{EditorProfile, Session};
use crate::snapshot::snapshot;
use crate::text::Utf16;
use crate::typing::swipe::{Read, SwipeQuery, read_scored};

use super::TEXT;
use super::typing_features::{commit, edits, rb};

/// The typing core's shipped models (assets/typing), loaded once, as the
/// Android load worker publishes them.
pub(super) fn typing() -> Arc<Languages> {
    static MODELS: LazyLock<Arc<Languages>> = LazyLock::new(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../android/app/src/main/assets/typing");
        Arc::new(crate::typing::load_dir(&dir).unwrap())
    });
    MODELS.clone()
}

static EVIDENCE: LazyLock<Arc<LanguageEvidence>> =
    LazyLock::new(|| Arc::new(LanguageEvidence::new(&typing())));

#[test]
fn vocabulary_packs_are_optional_manual_completions() {
    let cfg = Config::parse(r#"{"word_packs":["agi","underclass","agi","gone"]}"#).unwrap();
    assert_eq!(cfg.word_packs, ["underclass", "agi"]);
    let mut e = E::with(cfg, TEXT);
    for (typed, word) in [
        ("t3c", "T3 Code"),
        ("grokb", "Grok Build"),
        ("wag", "WAGMI"),
        ("ngmi", "NGMI"),
        ("jipp", "jippity"),
        ("gptas", "GPT Astra"),
        ("myth", "Mythos"),
        ("claudeop", "Claude Opus"),
    ] {
        e.new_field();
        e.type_text(typed);
        assert_eq!(e.strip()[0], typed);
        assert_eq!(edits(&e.pick(word)), [commit(&format!("{word} "))]);
    }
    e.new_field();
    e.type_text("ngmi");
    assert_eq!(edits(&e.key("space")), [commit("ngmi ")]);
    e.new_field();
    e.type_text("claude op");
    assert!(e.strip().contains(&"Opus".into()), "{:?}", e.strip());
    e.new_field();
    e.type_text("model context pr");
    assert_eq!(edits(&e.pick("Protocol")), [commit("Protocol ")]);
    e.new_field();
    e.type_text("grokb");
    assert!(e.strip().contains(&"Grok Bot".into()));
    let fx = e.s.set_config(Config::default());
    e.pump(fx);
    assert!(!e.strip().contains(&"Grok Bot".into()));
    let state = e.p.personal.word_state("Mythos");
    assert_eq!(state.observations, 0);
    assert!(!state.saved && !state.learned && !state.display_known);
}

#[test]
fn packs_leave_room_for_everyday_words_and_completions() {
    let mut plain = E::new();
    let mut packed = E::cfg(|c| {
        c.word_packs = crate::packs::PACKS.iter().map(|p| p.id.into()).collect();
    });
    for typed in ["it", "its", "can", "we", "so", "to", "in", "do", "yo", "th"] {
        for e in [&mut plain, &mut packed] {
            e.new_field();
            e.type_text(typed);
        }
        let native = plain.strip();
        let offered = packed.strip();
        assert!(
            offered.starts_with(&native),
            "{typed}: {offered:?} vs {native:?}"
        );
        assert!(
            !offered.iter().any(|s| s.contains(' ')),
            "{typed}: {offered:?}"
        );
    }
    packed.new_field();
    packed.type_text("iter");
    assert_eq!(edits(&packed.pick("iterator")), [commit("iterator ")]);
}

#[test]
fn pack_spellings_compete_with_touches_and_context() {
    for mode in ["en", "en-GB", "auto"] {
        let languages = if mode == "auto" {
            vec!["en", "sv"]
        } else {
            vec![mode]
        };
        let cfg = Config::parse(
            &serde_json::json!({
                "languages": languages, "language": mode, "word_packs": ["underclass"]
            })
            .to_string(),
        )
        .unwrap();
        for (start, dx) in [("yo", 0.0), ("can yo", 0.45)] {
            let mut e = E::with(cfg.clone(), TEXT);
            e.type_text(start);
            e.tap("y", dx, 0.0);
            assert_eq!(&e.strip()[..2], ["yoy", "you"], "{mode} {dx}");
            assert!(e.strip().contains(&"YoY".into()));
            assert_eq!(edits(&e.key("space")), [commit("you ")]);
            assert_eq!(edits(&e.key("backspace")), [rb("you ", "yoy ")]);
            e.type_text("yoy");
            assert_eq!(edits(&e.key("space")), [commit("yoy ")]);
        }
    }
    let mut e = E::cfg(|c| c.word_packs = vec!["underclass".into(), "chat".into()]);
    for typed in ["tbf", "wth", "kpi", "agi"] {
        e.new_field();
        e.type_text(typed);
        assert_eq!(edits(&e.key("space")), [commit(&format!("{typed} "))]);
    }
    e.new_field();
    e.type_text("yoy");
    assert_eq!(edits(&e.pick("YoY")), [commit("YoY ")]);
    e.new_field();
    e.key("shift");
    e.key("shift");
    e.type_text("YOY");
    assert_eq!(edits(&e.key("space")), [commit("YOY ")]);
}

#[test]
fn packs_follow_saved_completions_while_loading_and_on_unmodeled_layouts() {
    use crate::predict::dictionary::Dictionary;
    let models = typing();
    let predictor = Predictor::new();
    for (loaded, layout, saved) in [(None, "en", "Kubia"), (Some(&*models), "el", "Kubecost")] {
        let query = crate::session::SuggestQuery {
            dictionary: Dictionary::from_rows(vec![[saved.into(), "".into(), layout.into()]])
                .map(Arc::new),
            typed: "kub".into(),
            word_packs: vec!["infra".into()],
            mode: LangMode::Single(layout),
            allow_autocorrect: true,
            rejected: Vec::new(),
            extra: Default::default(),
        };
        let result = predictor.suggest(loaded, &query);
        let choices: Vec<_> = result.candidates.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(&choices[..2], ["kub", saved], "{layout}: {choices:?}");
        assert!(choices[2..].contains(&"Kubernetes"));
        assert!(result.fix.is_none());
        let without_dictionary = crate::session::SuggestQuery {
            dictionary: None,
            ..query
        };
        let packs = predictor.suggest(loaded, &without_dictionary);
        assert_eq!(packs.candidates[1].text, "Kubernetes");
        assert!(!packs.candidates.iter().any(|c| c.text == saved));
    }
}

#[test]
fn pack_matches_respect_saved_spellings_and_correction_controls() {
    use crate::predict::personal::VocabOp;
    for (typed, form) in [("yoy", "YoY"), ("tbf", "tBf")] {
        let mut e = E::cfg(|c| c.word_packs = vec!["underclass".into(), "chat".into()]);
        e.p.personal
            .apply(&VocabOp::Prefer {
                word: typed.into(),
                form: form.into(),
            })
            .unwrap();
        e.type_text(typed);
        assert_eq!(edits(&e.key("space")), [commit(&format!("{form} "))]);
    }
    for autocorrect in [false, true] {
        let mut e = E::cfg(|c| {
            c.word_packs = vec!["underclass".into()];
            c.autocorrect = autocorrect;
        });
        if autocorrect {
            e.p.personal
                .apply(&VocabOp::NeverCorrect { word: "yoy".into() })
                .unwrap();
        }
        e.type_text("yoy");
        assert_eq!(edits(&e.key("space")), [commit("yoy ")]);
    }
}

#[test]
fn pack_acronyms_allow_accent_restoration() {
    let mut e = E::cfg(|c| c.word_packs = vec!["infra".into()]);
    e.type_text("tack sa");
    assert_eq!(edits(&e.key("space")), [commit("så ")]);
}

#[test]
fn texting_pack_keeps_shorthand_literal_and_offers_lowercase_picks() {
    let mut e = E::with(
        Config::parse(r#"{"languages":["en"],"word_packs":["chat"]}"#).unwrap(),
        TEXT,
    );
    for (prefix, term) in [("tb", "tbf"), ("tb", "tbh"), ("wt", "wth"), ("wdy", "wdym")] {
        e.new_field();
        e.type_text(prefix);
        assert_eq!(edits(&e.pick(term)), [commit(&format!("{term} "))]);
    }
    let chat = crate::packs::PACKS.iter().find(|p| p.id == "chat").unwrap();
    for language in ["en", "en-GB"] {
        let mut cfg = Config::parse(&format!(
            r#"{{"languages":["{language}"],"word_packs":["chat"]}}"#
        ))
        .unwrap();
        cfg.number_row = true;
        let mut e = E::with(cfg, TEXT);
        for &term in chat.entries {
            e.new_field();
            let typed: String = term.chars().filter(char::is_ascii_alphanumeric).collect();
            e.type_text(&typed);
            let fx = if typed == term {
                e.key("space")
            } else {
                e.pick(term)
            };
            assert_eq!(
                edits(&fx),
                [commit(&format!("{term} "))],
                "{language} {term}"
            );
        }
    }
}

#[test]
fn pack_order_survives_toggles_and_refreshes_the_current_strip() {
    // Older builds stored enabled IDs alphabetically, but ranked by catalogue.
    let old = Config::parse(r#"{"word_packs":["agi","underclass"]}"#).unwrap();
    assert_eq!(old.word_packs, ["underclass", "agi"]);
    let mut e = E::with(
        Config::parse(r#"{"word_packs":["chat","underclass"]}"#).unwrap(),
        TEXT,
    );
    e.type_text("tb");
    assert!(
        e.strip()
            .starts_with(&["tb".into(), "tbh".into(), "TBF".into()]),
        "{:?}",
        e.strip()
    );

    let first = Config::parse(
        r#"{"word_packs":["underclass","chat"],"pack_order":["gone","chat","chat","dev"]}"#,
    )
    .unwrap();
    assert_eq!(first.word_packs, ["chat", "underclass"]);
    let mut stored: serde_json::Value = serde_json::from_str(&first.to_json()).unwrap();
    assert_eq!(
        stored["pack_order"],
        serde_json::json!(["chat", "dev", "underclass", "agi", "infra", "db"])
    );
    let fx = e.s.set_config(first);
    e.pump(fx);
    assert!(
        e.strip()
            .starts_with(&["tb".into(), "tbf".into(), "tbh".into()]),
        "{:?}",
        e.strip()
    );

    stored["word_packs"] = serde_json::json!([]);
    let off = Config::parse(&stored.to_string()).unwrap();
    assert!(off.word_packs.is_empty());
    let mut stored: serde_json::Value = serde_json::from_str(&off.to_json()).unwrap();
    stored["word_packs"] = serde_json::json!(["db", "dev", "chat", "underclass", "chat"]);
    let on = Config::parse(&stored.to_string()).unwrap();
    assert_eq!(on.word_packs, ["chat", "dev", "underclass", "db"]);
    assert_eq!(edits(&e.pick("tbf")), [commit("tbf ")]);
}

#[test]
fn pack_priority_rejects_late_answers_and_leaves_personal_spelling_first() {
    use crate::predict::personal::VocabOp;
    let mut e = E::with(
        Config::parse(r#"{"word_packs":["underclass","chat"]}"#).unwrap(),
        TEXT,
    );
    e.worker = false;
    e.type_text("tb");
    let old = e.queued.pop().unwrap();
    let answer = e.compute(old).unwrap();
    let cfg =
        Config::parse(r#"{"word_packs":["chat","underclass"],"pack_order":["chat"]}"#).unwrap();
    let fx = e.s.set_config(cfg);
    e.pump(fx);
    assert_eq!(e.strip(), ["tb"]);
    assert!(e.s.suggestion_result(old, answer).is_empty());
    assert!(edits(&e.s.pick_candidate(1)).is_empty());
    e.p.personal
        .apply(&VocabOp::Prefer {
            word: "tbf".into(),
            form: "tBf".into(),
        })
        .unwrap();
    let current = e.queued.pop().unwrap();
    let fx = e.run(current);
    e.pump(fx);
    let strip = e.strip();
    assert_eq!(strip[1], "tBf");
    assert_eq!(
        strip
            .iter()
            .filter(|s| s.eq_ignore_ascii_case("tbf"))
            .count(),
        1
    );
    assert_eq!(edits(&e.pick("tBf")), [commit("tBf ")]);
}

#[test]
fn pack_order_survives_backspacing_across_an_exact_match() {
    let cfg = Config::parse(
        r#"{"languages":["nl"],"android_dictionary":false,"word_packs":["chat","agi"],"pack_order":["chat","agi"]}"#,
    ).unwrap();
    let mut e = E::with(cfg, TEXT);
    e.type_text("aid");
    assert_eq!(e.strip(), ["aid", "Aider"]);
    e.key("backspace");
    assert_eq!(e.strip(), ["ai", "AI", "aight", "Aider"]);
    assert_eq!(edits(&e.pick("AI")), [commit("AI ")]);
}

#[test]
fn pack_phrase_endings_respect_exact_matches_and_priority() {
    let cfg = Config::parse(
        r#"{"languages":["nl"],"android_dictionary":false,"word_packs":["chat","agi","dev"],"pack_order":["chat","dev","agi"]}"#,
    ).unwrap();
    let mut e = E::with(cfg, TEXT);
    e.type_text("model context pr");
    assert_eq!(&e.strip()[1..], ["PR", "probs", "Protocol"]);
    e.p.personal
        .apply(&crate::predict::personal::VocabOp::Suppress {
            word: "probs".into(),
        })
        .unwrap();
    e.new_field();
    e.type_text("model context pr");
    assert_eq!(&e.strip()[1..], ["PR", "prolly", "Protocol"]);
    // Switch the pack order while the reading is still open. Even then
    // literal PR comes first, with Protocol ahead of longer Dev terms.
    let cfg = Config::parse(
        r#"{"languages":["nl"],"android_dictionary":false,"word_packs":["chat","agi","dev"],"pack_order":["agi","dev","chat"]}"#,
    ).unwrap();
    let fx = e.s.set_config(cfg);
    e.pump(fx);
    assert_eq!(&e.strip()[1..3], ["PR", "Protocol"]);
    assert_eq!(edits(&e.pick("Protocol")), [commit("Protocol ")]);
    e.new_field();
    e.type_text("open we");
    assert_eq!(e.strip()[1], "w/e");
    assert_eq!(edits(&e.pick("w/e")), [commit("w/e ")]);
}

#[test]
fn overlapping_packs_keep_the_phrase_and_the_winning_spelling() {
    let cfg = Config::parse(
        r#"{"languages":["nl"],"android_dictionary":false,"word_packs":["db","agi"],"pack_order":["db"]}"#,
    ).unwrap();
    let mut e = E::with(cfg, TEXT);
    e.type_text("context co");
    assert_eq!(e.strip(), ["co", "CockroachDB", "CouchDB", "compaction"]);
    assert_eq!(edits(&e.pick("compaction")), [commit("compaction ")]);
    e.new_field();
    e.type_text("rate li");
    assert_eq!(e.strip(), ["li", "libpq", "libSQL", "LIMIT"]);
    e.key("m");
    assert_eq!(e.strip(), ["lim", "LIMIT"]);
    assert_eq!(edits(&e.pick("LIMIT")), [commit("LIMIT ")]);
    e.new_field();
    e.type_text("read yo");
    assert!(!e.strip().iter().any(|s| s.contains(' ')));
    e.type_text("ur w");
    assert_eq!(edits(&e.pick("writes")), [commit("writes ")]);
}

#[test]
fn texting_picks_respect_shift_and_preferred_spelling() {
    use crate::predict::personal::VocabOp;
    let mut e = E::with(
        Config::parse(r#"{"languages":["en"],"word_packs":["chat","underclass","infra"]}"#)
            .unwrap(),
        TEXT,
    );
    for (typed, pick) in [("Tb", "Tbh"), ("TB", "TBH"), ("Kubec", "kubectl")] {
        e.new_field();
        e.key("shift");
        if typed == "TB" {
            e.key("shift");
        }
        e.type_text(typed);
        assert_eq!(edits(&e.pick(pick)), [commit(&format!("{pick} "))]);
    }
    e.p.personal
        .apply(&VocabOp::Prefer {
            word: "tbh".into(),
            form: "tBh".into(),
        })
        .unwrap();
    e.new_field();
    e.key("shift");
    e.type_text("Tb");
    assert_eq!(edits(&e.pick("tBh")), [commit("tBh ")]);
}

#[test]
fn the_winning_pack_controls_casing_for_dual_use_words() {
    for (first, spelling) in [("dev", "nvm"), ("chat", "Nvm")] {
        let cfg = Config::parse(&format!(
            r#"{{"languages":["en"],"word_packs":["dev","chat"],"pack_order":["{first}"]}}"#
        ))
        .unwrap();
        let mut e = E::with(cfg, TEXT);
        e.key("shift");
        e.type_text("Nv");
        assert_eq!(edits(&e.pick(spelling)), [commit(&format!("{spelling} "))]);
    }
}

#[test]
fn caps_lock_applies_to_chat_words_with_digits() {
    for (typed, pick) in [("G2", "G2G"), ("2D", "2DAY")] {
        let mut e = E::cfg(|cfg| {
            cfg.word_packs = vec!["chat".into()];
            cfg.number_row = true;
        });
        e.key("shift");
        e.key("shift");
        e.type_text(typed);
        assert_eq!(edits(&e.pick(pick)), [commit(&format!("{pick} "))]);
    }
}

#[test]
fn equal_rank_pack_choices_stay_under_the_same_finger() {
    let cfg = Config::parse(r#"{"languages":["nl"],"word_packs":["chat"]}"#).unwrap();
    let mut e = E::with(cfg, TEXT);
    e.type_text("il");
    assert_eq!(e.strip(), ["il", "ilyk", "ily", "ilysm"]);
    e.key("y");
    assert_eq!(e.strip()[3], "ilysm");
    assert_eq!(edits(&e.pick("ilysm")), [commit("ilysm ")]);

    // An old slot never lets a lower pack jump the queue.
    let cfg = Config::parse(
        r#"{"languages":["nl"],"word_packs":["underclass","chat"],"pack_order":["chat"]}"#,
    )
    .unwrap();
    let mut e = E::with(cfg, TEXT);
    e.type_text("cop");
    assert_eq!(e.strip()[1], "copium");
    e.key("backspace");
    assert_eq!(e.strip(), ["co", "cos", "compute", "copium"]);
}

#[test]
fn pack_shorthand_is_pickable_and_space_keeps_the_typed_case() {
    let mut e = E::cfg(|c| {
        c.word_packs = crate::packs::PACKS.iter().map(|p| p.id.into()).collect();
    });
    for (typed, pick) in [
        ("k3", "k3s"),
        ("k8", "k8s"),
        ("tal", "Talos"),
        ("talosc", "talosctl"),
        ("o11", "o11y"),
        ("iyk", "IYKYK"),
        ("copi", "copium"),
        ("grp", "GRPO"),
        ("lgt", "LGTM"),
        ("pit", "PITR"),
    ] {
        e.new_field();
        e.type_text(typed);
        assert_eq!(edits(&e.pick(pick)), [commit(&format!("{pick} "))]);
    }
    for typed in ["k3s", "k8s", "talos", "lgtm", "grpo", "pitr"] {
        e.new_field();
        e.type_text(typed);
        assert_eq!(edits(&e.key("space")), [commit(&format!("{typed} "))]);
    }
}

#[test]
fn pack_completions_are_reachable_before_a_mark_ends_composition() {
    let mut c = Config::parse(r#"{"primary":"nl","secondary":"","word_packs":["infra"]}"#).unwrap();
    let mut e = E::with(c.clone(), TEXT);
    e.type_text("kubea");
    assert_eq!(
        edits(&e.pick("kube-apiserver")),
        [commit("kube-apiserver ")]
    );

    c.word_packs = crate::packs::PACKS.iter().map(|p| p.id.into()).collect();
    let mut e = E::with(c, TEXT);
    for (typed, pick) in [
        ("onca", "on-call"),
        ("kubep", "kube-proxy"),
        ("cicd", "CI/CD"),
        ("nextj", "Next.js"),
        ("cpp", "C++"),
        ("csharp", "C#"),
        ("pgstatac", "pg_stat_activity"),
    ] {
        e.new_field();
        e.type_text(typed);
        assert_eq!(edits(&e.pick(pick)), [commit(&format!("{pick} "))]);
    }
}

#[test]
fn a_pack_term_preserves_corrections_to_prior_words() {
    let mut e = E::cfg(|c| {
        c.language = "en".into();
        c.word_packs = vec!["db".into()];
    });
    assert!(e.type_text("its where ").contains(&Effect::ReplaceBefore {
        expect: "its where ".into(),
        text: "it's where ".into(),
    }));
}

#[test]
fn pack_phrases_use_personal_words_and_retire_when_blocked() {
    use crate::predict::personal::VocabOp;
    let mut e = E::cfg(|c| c.word_packs = vec!["agi".into()]);
    e.p.personal
        .apply(&VocabOp::Prefer {
            word: "grok".into(),
            form: "gRoK".into(),
        })
        .unwrap();
    e.type_text("grokb");
    assert!(e.strip().contains(&"gRoK Bot".into()), "{:?}", e.strip());
    e.worker = false;
    let fx = e.s.apply_suppression_snapshot(["grok".into()], 1);
    e.pump(fx);
    assert!(!e.strip().iter().any(|s| s.starts_with("gRoK ")));
}

#[test]
fn blocking_a_phrase_prefix_immediately_retires_its_suffix() {
    let mut e = E::cfg(|c| c.word_packs = vec!["agi".into()]);
    e.type_text("model context pr");
    let index = e.strip().iter().position(|s| s == "Protocol").unwrap();
    e.worker = false;
    let fx = e.s.apply_suppression_snapshot(["context".into()], 1);
    e.pump(fx);
    assert_eq!(e.strip(), ["pr"]);
    assert!(edits(&e.s.pick_candidate(index)).is_empty());
}

#[test]
fn packs_respect_suppression_and_preferred_spelling() {
    use crate::predict::personal::VocabOp;
    let mut e = E::cfg(|c| c.word_packs = vec!["agi".into()]);
    e.p.personal
        .apply(&VocabOp::Suppress {
            word: "Grok".into(),
        })
        .unwrap();
    e.type_text("grokb");
    assert!(!e.strip().iter().any(|s| s.starts_with("Grok ")));
    e.new_field();
    e.p.personal
        .apply(&VocabOp::Prefer {
            word: "jippity".into(),
            form: "Jippity".into(),
        })
        .unwrap();
    e.type_text("jipp");
    assert!(e.strip().contains(&"Jippity".into()));
}

pub(super) struct E {
    pub(super) s: Session,
    models: Arc<Languages>,
    pub(super) p: Predictor,
    pub(super) t: u64,
    /// Deliver results at once (a fast worker); off: requests queue.
    pub(super) worker: bool,
    pub(super) queued: Vec<u64>,
    pub(super) last: Vec<CandidateItem>,
    /// Apply what the session learns (personal words); off: each word is
    /// read against the shipped model alone (`typing_gate`).
    pub(super) learn: bool,
}

impl E {
    pub(super) fn new() -> E {
        E::with(Config::default_config(), TEXT)
    }

    pub(super) fn with(cfg: Config, profile: EditorProfile) -> E {
        let s = super::sized(cfg, 1028, 2.5);
        let mut e = E {
            s,
            models: typing(),
            p: Predictor::new(),
            t: 1000,
            worker: true,
            queued: Vec::new(),
            last: Vec::new(),
            learn: true,
        };
        // Use the same load-worker publication as the Android host.
        e.s.set_language_evidence(Some(EVIDENCE.clone()));
        let fx = super::open(&mut e.s, profile, "");
        e.pump(fx);
        e
    }

    pub(super) fn with_models(&mut self, models: Arc<Languages>) {
        self.models = models;
        let fx = self
            .s
            .set_language_evidence(Some(Arc::new(LanguageEvidence::new(&self.models))));
        self.pump(fx);
    }

    pub(super) fn with_lang(mode: &str) -> E {
        Self::cfg(|c| c.language = mode.into())
    }

    pub(super) fn decode(&self, query: &SwipeQuery) -> Read {
        read_scored(
            &self.models,
            &self
                .p
                .typing_user_words(&query.mode, query.dictionary.as_deref()),
            &self.p.personal,
            query,
            5,
        )
    }

    /// Raw motion effects through both workers and the editor, with deterministic timing.
    pub(super) fn drive(&mut self, doc: &mut Doc, mut fx: Vec<Effect>) -> Vec<Effect> {
        for i in 0..fx.len() {
            if let Effect::Swipe { request } = fx[i]
                && let Some(q) = self.s.swipe_query(request)
            {
                let read = self.decode(&q);
                fx.extend(self.s.swipe_result(request, read));
            }
        }
        let fx = self.pump(fx);
        self.host(doc, fx)
    }

    /// The editor `doc` applies the effects and answers context reads (a
    /// few rounds); every effect, in order.
    pub(super) fn host(&mut self, doc: &mut Doc, mut fx: Vec<Effect>) -> Vec<Effect> {
        let mut all = fx.clone();
        for _ in 0..4 {
            if !doc.apply(&fx) {
                break;
            }
            let at = Utf16::of(&doc.before());
            let more = self
                .s
                .provide_context(at, at, Some(doc.before()), Some(doc.after()));
            fx = self.pump(more);
            all.extend(fx.clone());
        }
        all
    }

    /// The Android worker: the prediction.
    pub(super) fn run(&mut self, request: u64) -> Vec<Effect> {
        match self.compute(request) {
            Some(pred) => self.s.suggestion_result(request, pred),
            None => Vec::new(),
        }
    }

    /// The worker's first half: read the query and compute (`None`: the
    /// request is no longer wanted).
    pub(super) fn compute(&mut self, request: u64) -> Option<crate::predict::Prediction> {
        let q = self.s.suggestion_query(request)?;
        Some(self.p.suggest(Some(&self.models), &q))
    }

    pub(super) fn pump(&mut self, fx: Vec<Effect>) -> Vec<Effect> {
        for op in self.s.take_vocab_ops() {
            if self.learn {
                let _ = self.p.personal.apply(&op);
            }
        }
        let mut out = fx.clone();
        for e in fx {
            if let Effect::Suggest { request } = e {
                if self.worker {
                    out.extend(self.run(request));
                } else {
                    self.queued.push(request);
                }
            }
        }
        for e in &out {
            if let Effect::Candidates { items, .. } = e {
                self.last = items.clone();
            }
        }
        out
    }

    pub(super) fn key(&mut self, label: &str) -> Vec<Effect> {
        self.tap(label, 0.0, 0.0)
    }

    /// Tap the key labelled `label` off its centre by `dx`, `dy` key
    /// widths/heights; the session decides which key that hits.
    pub(super) fn tap(&mut self, label: &str, dx: f32, dy: f32) -> Vec<Effect> {
        let (kx, ky, kw, kh) = super::key_rect(&self.s, label);
        self.touch(kx + kw * (0.5 + dx), ky + kh * (0.5 + dy))
    }

    /// A tap at (`x`, `y`) on the keyboard: whatever key the session hits.
    pub(super) fn touch(&mut self, x: f32, y: f32) -> Vec<Effect> {
        self.t += 50;
        let g = self.s.bounds_generation();
        let mut fx = self.s.pointer_down(0, x, y, g, self.t);
        self.t += 30;
        fx.extend(self.s.pointer_up(0, x, y, self.t));
        self.pump(fx)
    }

    /// Type text key by key (space is the space key).
    pub(super) fn type_text(&mut self, text: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        for c in text.chars() {
            fx.extend(if c == ' ' {
                self.key("space")
            } else {
                self.key(&c.to_string())
            });
        }
        fx
    }

    /// Type `alt` from the hold menu of key `label` (accessibility path).
    /// With Shift on, the key and its menu show capitals: `label` and `alt`
    /// then match their shifted forms.
    pub(super) fn alt(&mut self, label: &str, alt: &str) -> Vec<Effect> {
        let snap = snapshot(&self.s);
        let same = |a: &str, b: &str| a == b || a.to_lowercase() == b.to_lowercase();
        let id = snap
            .keys
            .iter()
            .find(|k| k.label == label)
            .or_else(|| snap.keys.iter().find(|k| same(&k.label, label)))
            .unwrap_or_else(|| panic!("no key {label}"))
            .id;
        let fx = self.s.open_alternatives(id);
        let mut out = self.pump(fx);
        let popup = snapshot(&self.s).popup.expect("menu open");
        let i = popup
            .cells
            .iter()
            .position(|c| c.label == alt)
            .or_else(|| popup.cells.iter().position(|c| same(&c.label, alt)))
            .unwrap_or_else(|| panic!("{alt} not in the {label} menu"));
        self.t += 50;
        let fx = self.s.pick_alternative(popup.id, i, self.t);
        out.extend(self.pump(fx));
        out
    }

    /// The user moves to a new, empty field.
    pub(super) fn new_field(&mut self) {
        let fx = super::open(&mut self.s, TEXT, "");
        self.pump(fx);
    }

    pub(super) fn strip(&self) -> Vec<String> {
        self.last.iter().map(|c| c.text.clone()).collect()
    }

    pub(super) fn kinds(&self) -> Vec<&'static str> {
        self.last.iter().map(|c| c.kind).collect()
    }

    pub(super) fn pick(&mut self, word: &str) -> Vec<Effect> {
        let i = self
            .last
            .iter()
            .position(|c| c.text == word)
            .unwrap_or_else(|| panic!("{word} not in {:?}", self.strip()));
        let fx = self.s.pick_candidate(i);
        self.pump(fx)
    }

    /// The editor reports a new cursor position / text (reopened field,
    /// moved cursor, paste): the session reads context and predicts.
    pub(super) fn editor_moved_to(&mut self, before: &str) -> Vec<Effect> {
        let at = Utf16::of(before);
        let fx = self.s.update_selection(at, at, None);
        assert!(fx.contains(&Effect::ReadContext), "{fx:?}");
        let mut out = self.pump(fx);
        let fx = self
            .s
            .provide_context(at, at, Some(before.to_string()), Some(String::new()));
        out.extend(self.pump(fx));
        out
    }
}

pub(super) fn commits(fx: &[Effect]) -> String {
    fx.iter()
        .filter_map(|e| match e {
            Effect::CommitText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn only_fast_taps_in_eligible_fields_tune_the_decoder() {
    for (enabled, private, delay) in [
        (true, false, 0),
        (false, false, 0),
        (true, true, 0),
        (true, false, 400),
    ] {
        let mut cfg = Config::default_config();
        cfg.fast_taps = enabled;
        cfg.language = "en".into();
        let mut e = E::with(cfg, EditorProfile { private, ..TEXT });
        let active = enabled && !private && delay == 0;
        let initial = e.s.learning().gain();
        for key in ["t", "g", "e"] {
            e.t += delay;
            e.key(key);
        }
        e.pick("the");
        let picked = e.s.learning().gain();
        let expected = if active {
            initial + 0.04 * (2.0 / 3.0)
        } else {
            initial
        };
        assert_eq!(picked, expected);
        e.new_field();
        e.type_text("tge ");
        e.key("backspace");
        assert_eq!(e.s.learning().gain() < picked, enabled);
    }
}

#[test]
fn a_typo_is_corrected_then_next_words_follow_and_a_pick_inserts_one() {
    let mut e = E::new();
    // Empty field: sentence-start predictions, capitalised.
    assert!(e.kinds().iter().all(|k| *k == "prediction"), "{:?}", e.last);
    assert!(!e.strip().is_empty());
    assert!(
        e.strip()
            .iter()
            .all(|w| w.chars().next().unwrap().is_uppercase()),
        "{:?}",
        e.strip()
    );
    // "thank" then space: predictions after it, "you" first.
    e.type_text("thank");
    assert!(!e.strip().is_empty());
    let fx = e.key("space");
    assert_eq!(commits(&fx), "thank ");
    assert_eq!(
        e.strip().first().map(String::as_str),
        Some("you"),
        "{:?}",
        e.strip()
    );
    assert!(e.kinds().iter().all(|k| *k == "prediction"));
    // Picking inserts the word and a space; nothing was inserted before.
    let fx = e.pick("you");
    assert_eq!(commits(&fx), "you ");
    // A typo after context: corrected on space.
    let fx = e.type_text("teh ");
    assert_eq!(commits(&fx), "the ", "{fx:?}");
    // Next words follow the correction.
    assert!(!e.strip().is_empty() && e.kinds().iter().all(|k| *k == "prediction"));
}

#[test]
fn an_existing_word_resumes_guardedly_and_undo_keeps_the_editors_text() {
    {
        let prefix = "send me the ";
        let mut e = E::with_lang("en");
        let before = format!("{prefix}fi");
        let end = Utf16::of(&before);
        let expected = Effect::ResumeComposing {
            start: Utf16::of(prefix),
            end,
            expect: "fi".into(),
        };
        let fx = super::open(&mut e.s, TEXT, &before);
        assert!(fx.contains(&expected), "{fx:?}");
        assert!(
            commits(&fx).is_empty(),
            "entry must not replace editor text"
        );
        e.pump(fx);
        assert_eq!(e.strip().first().map(String::as_str), Some("fi"));
        let fx = e.type_text("l");
        assert!(fx.contains(&Effect::SetComposing { text: "fil".into() }));
        let fx = e.s.toolbar_action("undo", e.t + 1);
        assert_eq!(commits(&fx), "fi", "Undo keeps the adopted editor text");
        assert!(fx.contains(&Effect::ReadContext));
        assert!(
            !fx.iter()
                .any(|f| matches!(f, Effect::ResumeComposing { .. })),
            "adoption waits until the earlier editor edit has settled"
        );
        e.pump(fx);
        let fx =
            e.s.provide_context(end, end, Some(before.clone()), Some(String::new()));
        assert!(fx.contains(&expected));
        e.pump(fx);
        let fx = e.s.guarded_edit_rejected();
        assert!(fx.contains(&Effect::ReadContext));
        e.pump(fx);
        assert!(e.strip().is_empty(), "failed adoption retires its choices");
        let fx =
            e.s.provide_context(end, end, Some(before), Some(String::new()));
        assert!(
            !fx.iter()
                .any(|f| matches!(f, Effect::ResumeComposing { .. } | Effect::Suggest { .. })),
            "failed adoption must not retry for this editor: {fx:?}"
        );
        e.pump(fx);
        assert!(e.strip().is_empty());
    }
}

#[test]
fn a_language_change_refreshes_and_automatic_evidence_follows_the_cursor() {
    let mut e = E::with_lang("en");
    assert!(!e.strip().is_empty());
    e.worker = false;
    let fx = e.s.toolbar_action("language", e.t + 1);
    e.pump(fx);
    assert!(
        e.strip().is_empty(),
        "English choices retire while Swedish is pending"
    );
    let request = *e
        .queued
        .last()
        .expect("language change requests new suggestions");
    assert_eq!(
        e.s.suggestion_query(request).unwrap().mode,
        LangMode::Single("sv")
    );
    let fx = e.run(request);
    e.pump(fx);

    let weights = |e: &E, id| crate::typing::weights_for(&e.s.suggestion_query(id).unwrap().mode);
    let mut a = E::with_lang("auto");
    a.type_text("thank you so much and ");
    a.worker = false;
    a.type_text("i");
    let request = *a.queued.last().unwrap();
    assert!(weights(&a, request)[1].1 < 1.0);
    let fx = super::open(&mut a.s, TEXT, "");
    a.pump(fx);
    let request = *a.queued.last().unwrap();
    assert_eq!(
        weights(&a, request),
        [("en", 1.0), ("sv", 1.0)],
        "a new field does not inherit the previous field's language evidence"
    );
    a.worker = true;
    a.type_text("thank you so much and ");
    a.worker = false;
    a.type_text("i");
    let request = *a.queued.last().unwrap();
    assert!(weights(&a, request)[1].1 < 1.0);
    a.editor_moved_to("jag ");
    let request = *a.queued.last().unwrap();
    let query = a.s.suggestion_query(request).unwrap();
    assert_eq!(query.mode.name(), "auto");
    assert!(
        weights(&a, request)[0].1 < 1.0,
        "moving to Swedish text replaces the earlier English evidence with current context"
    );
}

#[test]
fn a_result_for_an_old_position_is_never_applied() {
    let mut e = E::new();
    e.worker = false;
    e.type_text("how are ");
    let stale = e.queued.pop().expect("a prediction request");
    // The worker reads the query and computes…
    let pred = e.compute(stale).expect("current when read");
    // …while the user moves the cursor.
    e.worker = true;
    e.editor_moved_to("Once upon a ");
    let shown = e.strip();
    let before = e.s.stats.stale_suggestions;
    let fx = e.s.suggestion_result(stale, pred);
    assert!(fx.is_empty(), "{fx:?}");
    assert_eq!(e.s.stats.stale_suggestions, before + 1);
    assert_eq!(e.strip(), shown);
    // Typing starts a word: a pending prediction no longer applies either.
    e.worker = false;
    e.editor_moved_to("See you ");
    let pending = e.queued.pop().unwrap();
    let pred = e.compute(pending).unwrap();
    e.worker = true;
    e.type_text("t");
    assert!(e.s.suggestion_result(pending, pred).is_empty());
}

#[test]
fn a_backspace_retires_displayed_and_in_flight_next_words() {
    let mut e = E::with_lang("en");
    e.type_text("thank ");
    let i = e
        .strip()
        .iter()
        .position(|w| w == "you")
        .expect("you predicted");
    let strip = e.s.pick_shown(usize::MAX, u64::MAX); // current strip id, no pick
    let old_strip = strip.iter().find_map(|f| match f {
        Effect::Candidates { strip, .. } => Some(*strip),
        _ => None,
    });
    // The separator is deleted: "thank|".
    e.key("backspace");
    assert!(
        e.kinds().iter().all(|k| *k != "prediction"),
        "predictions for the old position still shown: {:?}",
        e.last
    );
    // Tapping where "you" was shown inserts nothing ("thankyou" must never happen).
    let fx = e.s.pick_candidate(i);
    assert!(!commits(&fx).contains("you"), "{fx:?}");
    if let Some(old) = old_strip {
        let fx = e.s.pick_shown(i, old);
        assert!(!commits(&fx).contains("you"), "{fx:?}");
    }
    // In flight: requested after "thank ", answered after the backspace.
    let mut f = E::with_lang("en");
    f.worker = false;
    f.type_text("thank ");
    let req = f.queued.pop().expect("prediction requested");
    let pred = f.compute(req).expect("current when read");
    assert!(pred.candidates.iter().any(|c| c.text == "you"));
    f.key("backspace");
    let fx = f.s.suggestion_result(req, pred);
    assert!(fx.is_empty(), "stale predictions applied: {fx:?}");
}

#[test]
fn a_curly_suppression_or_preference_holds_for_the_strip() {
    use crate::predict::personal::VocabOp;
    let mut e = E::with_lang("en");
    e.type_text("don");
    assert!(e.strip().contains(&"don't".to_string()), "{:?}", e.strip());
    // Suppressed with the curly apostrophe (as the strip shows it after `’`).
    let fx = e.s.vocab_edit(VocabOp::Suppress {
        word: "don’t".into(),
    });
    e.pump(fx);
    e.key("space");
    e.type_text("don");
    assert!(
        !e.strip()
            .iter()
            .any(|w| w.replace('’', "'").eq_ignore_ascii_case("don't")),
        "suppressed word predicted: {:?}",
        e.strip()
    );
    // A preferred form saved with the curly apostrophe is shown for it.
    let mut g = E::with_lang("en");
    let _ = g.p.personal.apply(&VocabOp::Prefer {
        word: "don’t".into(),
        form: "Don’t".into(),
    });
    g.type_text("don");
    assert!(g.strip().contains(&"Don’t".to_string()), "{:?}", g.strip());
}

#[test]
fn redo_survives_adoption_after_a_pick_or_deletion_undo() {
    for picked in [false, true] {
        let mut e = E::with_lang("en");
        let before = "send me the fi";
        let end = Utf16::of(before);
        let fx = super::open(&mut e.s, TEXT, before);
        e.pump(fx);
        if picked {
            assert_eq!(commits(&e.pick("first")), "first ");
        } else {
            e.key("backspace");
            e.key("backspace");
        }
        let fx = e.s.toolbar_action("undo", e.t + 1);
        if !picked {
            assert_eq!(commits(&fx), "fi");
        }
        assert!(fx.contains(&Effect::ReadContext));
        e.pump(fx);
        let fx =
            e.s.provide_context(end, end, Some(before.into()), Some(String::new()));
        assert!(
            fx.iter()
                .any(|f| matches!(f, Effect::ResumeComposing { .. }))
        );
        e.pump(fx);
        let fx = e.s.toolbar_action("redo", e.t + 2);
        assert!(fx.contains(&Effect::FinishComposing));
        assert!(
            fx.contains(&Effect::ReplaceBefore {
                expect: "fi".into(),
                text: if picked {
                    "first ".into()
                } else {
                    String::new()
                }
            }),
            "{fx:?}"
        );
        assert!(!fx.iter().any(|f| matches!(f, Effect::Notice { .. })));
    }
}

#[test]
fn vocabulary_literal_pick_does_not_own_a_typo_and_corrected_pick_forgets_it() {
    for apostrophe in ['\'', '’'] {
        let mut h = E::with_lang("en");
        h.type_text("youve");
        let picked = h.pick("youve");
        assert_eq!(edits(&picked), [commit("youve ")]);
        h.new_field();
        h.type_text("youve");
        let space = edits(&h.key("space"));
        assert_eq!(
            space,
            [commit("you've ")],
            "a literal pick must not confer durable correction protection"
        );
        h.new_field();
        h.type_text("youve");
        let picked = h.pick("you've");
        assert_eq!(edits(&picked), [commit("you've ")]);
        assert!(!h.p.personal.pending.contains_key("youve"));
        assert!(!h.p.personal.accepted.contains_key("youve"));
        // An explicitly typed canonical spelling keeps its actual apostrophe;
        // accepting it cannot reintroduce its rejected predecessor.
        h.new_field();
        h.type_text("you");
        let fx = h.s.toolbar_action(&apostrophe.to_string(), 10_000);
        h.pump(fx);
        h.type_text("ve");
        let spelling = format!("you{apostrophe}ve");
        let picked = h.pick(&spelling);
        assert_eq!(edits(&picked), [commit(&format!("{spelling} "))]);
        assert!(!h.p.personal.is_known("youve"));
        h.new_field();
        h.type_text("youve");
        assert_eq!(edits(&h.key("space")), [commit("you've ")]);
    }
}

/// A word put back by undoing its correction becomes yours
/// (`typing_features::a_correction_is_undone_by_backspace_once_and_the_word_kept_becomes_yours`);
/// deleting into it instead teaches nothing, and a private field never
/// learns. A correction undone twice is no longer made, in any field.
#[test]
fn an_undone_correction_kept_teaches_the_word_and_twice_undone_stops() {
    let typo = |e: &mut E| commits(&e.type_text("tge "));
    let mut e = E::with_lang("en");
    typo(&mut e);
    e.key("backspace");
    e.key("backspace");
    e.type_text(" cat ");
    assert!(!e.p.personal.is_known("tge") && !e.p.personal.is_known("tg"));
    let mut cfg = Config::default_config();
    cfg.language = "en".into();
    let private = EditorProfile {
        private: true,
        ..TEXT
    };
    let mut e = E::with(cfg, private);
    typo(&mut e);
    e.key("backspace");
    e.type_text("cat ");
    assert!(!e.p.personal.is_known("tge"), "never in a private field");
    // Undone twice (no word kept): space keeps it; the strip still offers it.
    let mut e = E::with_lang("en");
    for _ in 0..2 {
        e.new_field();
        assert_eq!(typo(&mut e), "the ");
        e.key("backspace");
    }
    e.new_field();
    e.type_text("tge");
    assert!(e.strip().contains(&"the".to_string()), "{:?}", e.strip());
    assert_eq!(commits(&e.key("space")), "tge ");
}
