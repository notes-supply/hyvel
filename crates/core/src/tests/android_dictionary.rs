use super::TEXT;
use super::contextual::{E, commits};
use super::typing_features::{commit, edits, rb};
use crate::config::Config;
use crate::effect::Effect;
use crate::predict::dictionary::Dictionary;
use crate::session::{EditorKind, EditorProfile};
use crate::text::Utf16;
use std::sync::Arc;

fn dictionary() -> Option<Arc<Dictionary>> {
    let rows = [
        ["Quivora", "", "en_US"],
        ["NordGlas", "", "sv_SE"],
        ["Zefira", "", "es_ES"],
        ["Κασσιόπη", "", "el_GR"],
        ["한글학교", "", "ko_KR"],
        ["BokTest", "", "no_NO"],
        ["Zynthera", "", ""],
        ["on my way from Hyvel", "omw", "en-GB"],
        ["hej", "omw", "sv"],
        ["all languages", "omw", ""],
        ["meet at four", "ad2", ""],
        ["be right back", "br", "en"],
        ["see you soon", "s.o", "en"],
        ["no control\ncharacters", "ncc", ""],
    ];
    Dictionary::from_rows(rows.into_iter().map(|r| r.map(String::from)).collect()).map(Arc::new)
}

fn with_words(mut e: E) -> E {
    let fx = e.s.set_dictionary(dictionary());
    e.pump(fx);
    e
}

#[test]
fn keyboard_order_local_spelling_and_layouts_without_models() {
    let cfg = Config::parse(r#"{"languages":["en-GB","sv","es","el","ko","nb"]}"#).unwrap();
    let mut e = with_words(E::with(cfg, TEXT));
    e.type_text("zefi");
    assert!(e.strip().contains(&"Zefira".into()), "{:?}", e.strip());
    e.new_field();
    e.p.personal
        .apply(&crate::predict::personal::VocabOp::Prefer {
            word: "quivora".into(),
            form: "QuiVora".into(),
        })
        .unwrap();
    e.type_text("quiv");
    assert!(e.strip().contains(&"QuiVora".into()), "{:?}", e.strip());
    for (mode, prefix, word) in [
        ("el", "κα", "Κασσιόπη"),
        ("ko", "ㅎㅏㄴㄱㅡㄹ", "한글학교"),
        ("nb", "bokt", "BokTest"),
    ] {
        e.new_field();
        e.key_toolbar(&format!("language:{mode}"));
        e.type_text(prefix);
        assert!(
            e.strip().contains(&word.to_string()),
            "{mode}: {:?}",
            e.strip()
        );
    }
}

#[test]
fn choosing_an_exact_word_before_the_worker_returns_does_not_import_it() {
    let mut e = with_words(E::new());
    e.worker = false;
    e.type_text("quivora");
    e.pick("quivora");
    assert_eq!(e.p.personal.word_state("quivora").observations, 0);
}

fn sharing() -> Config {
    let mut cfg = Config::default_config();
    cfg.share_dictionary = true;
    cfg.language = "en".into();
    cfg
}

fn shared(fx: &[Effect]) -> Vec<(&str, &str)> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::ShareWord { word, language } => Some((word.as_str(), language.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn share_only_a_deliberate_new_spelling_after_opt_in() {
    for (enabled, private) in [(true, false), (true, true), (false, false)] {
        let mut cfg = sharing();
        cfg.share_dictionary = enabled;
        let make = || with_words(E::with(cfg.clone(), EditorProfile { private, ..TEXT }));
        let expected = if enabled && !private {
            vec![("tge", "en")]
        } else {
            vec![]
        };
        let mut e = make();
        assert!(shared(&e.type_text("tge")).is_empty());
        assert_eq!(shared(&e.pick("tge")), expected);
        let mut e = make();
        assert!(shared(&e.type_text("tge ")).is_empty());
        assert!(shared(&e.key("backspace")).is_empty());
        assert_eq!(shared(&e.type_text("cat ")), expected);
        let mut e = make();
        assert!(shared(&e.type_text("quxyph quxyph quxyph omw quivora ")).is_empty());
    }
}

#[test]
fn android_sharing_never_reaches_back_across_consent_changes() {
    let mut off = sharing();
    off.share_dictionary = false;
    let mut e = E::with(off.clone(), TEXT);
    e.type_text("tge");
    let fx = e.s.set_config(sharing());
    e.pump(fx);
    assert!(shared(&e.pick("tge")).is_empty());
    for revoke in ["settings", "private", "language"] {
        let mut e = E::with(sharing(), TEXT);
        e.type_text("tge ");
        e.key("backspace");
        match revoke {
            "settings" => {
                for cfg in [off.clone(), sharing()] {
                    let fx = e.s.set_config(cfg);
                    e.pump(fx);
                }
            }
            "private" => {
                e.key_toolbar("private");
                e.key_toolbar("private");
            }
            _ => {
                e.key_toolbar("language:sv");
                e.key_toolbar("language:en");
            }
        }
        assert!(shared(&e.type_text("cat ")).is_empty(), "{revoke}");
    }
    for setting in ["android_dictionary", "learn_words"] {
        let s = format!(r#"{{"{setting}":false,"share_dictionary":true}}"#);
        assert!(!Config::parse(&s).unwrap().share_dictionary);
    }
}

#[test]
fn shortcut_phrases_do_not_leak_into_the_opt_in_typing_log() {
    for (pick, reload) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut e = with_words(E::new());
        e.s.dataset_configure(Some("android".into()));
        e.type_text("omw");
        if reload {
            let mut cfg = Config::default_config();
            cfg.number_row = !cfg.number_row;
            let fx = e.s.set_config(cfg);
            e.pump(fx);
        }
        if pick {
            e.pick("on my way from Hyvel");
        } else {
            e.key("space");
        }
        e.key_toolbar("undo");
        e.key_toolbar("redo");
        e.key("enter");
        let records = e.s.take_dataset_records();
        assert!(!records.is_empty());
        let json = serde_json::to_string(&records).unwrap();
        assert!(!json.contains("my way from"), "{json}");
    }
}

#[test]
fn a_reopened_expansion_stays_redacted_through_settings_reload() {
    let phrase = "lavenderstone";
    let mut e = E::new();
    let d = Dictionary::from_rows(vec![[phrase.into(), "lav".into(), "en".into()]]);
    let fx = e.s.set_dictionary(d.map(Arc::new));
    e.pump(fx);
    e.s.dataset_configure(Some("android".into()));
    assert_eq!(commits(&e.type_text("lav ")), format!("{phrase} "));
    let at = Utf16::of(phrase);
    // Select and remove only the trailing space, then let the keyboard
    // reopen the word before the cursor for editing.
    let fx = e.s.update_selection(at, at + Utf16(1), None);
    e.pump(fx);
    let fx =
        e.s.provide_context(at, at + Utf16(1), Some(phrase.into()), Some(String::new()));
    e.pump(fx);
    let mut fx = e.key("backspace");
    if fx.contains(&Effect::ReadContext) {
        let more =
            e.s.provide_context(at, at, Some(phrase.into()), Some(String::new()));
        fx.extend(e.pump(more));
    }
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::ResumeComposing { expect, .. } if expect == phrase)),
        "{fx:?}"
    );
    let fx = e.s.set_config(Config::default_config());
    e.pump(fx);
    e.key("enter");
    let json = serde_json::to_string(&e.s.take_dataset_records()).unwrap();
    assert!(json.contains("adopt"), "{json}");
    assert!(!json.contains(phrase), "{json}");
}

#[test]
fn typing_past_a_shortcut_still_records_the_ordinary_word() {
    let mut e = with_words(E::new());
    e.s.dataset_configure(Some("android".into()));
    e.type_text("br");
    assert!(e.strip().contains(&"be right back".into()));
    e.type_text("own ");
    e.key("enter");
    let json = serde_json::to_string(&e.s.take_dataset_records()).unwrap();
    assert!(!json.contains("be right back"), "{json}");
    assert!(json.contains(r#""committed":"brown""#), "{json}");
}

#[test]
fn shortcuts_replace_a_selection_from_the_first_key() {
    for (a, b) in [(3, 6), (6, 3)] {
        let mut e = with_words(E::new());
        let fx = e.s.start_input(
            TEXT,
            Utf16(a),
            Utf16(b),
            Some("Hi ".into()),
            Some("!".into()),
            false,
        );
        e.pump(fx);
        assert_eq!(commits(&e.type_text("omw ")), "on my way from Hyvel ");
        assert_eq!(
            edits(&e.key("backspace")),
            [rb("on my way from Hyvel ", "omw ")]
        );
    }
}

#[test]
fn after_deleting_a_selection_shortcut_expansion_can_be_reversed() {
    let mut e = with_words(E::new());
    let fx = e.s.start_input(
        TEXT,
        Utf16(0),
        Utf16(4),
        Some(String::new()),
        Some(String::new()),
        false,
    );
    e.pump(fx);
    e.key("backspace");
    assert_eq!(commits(&e.type_text("omw ")), "on my way from Hyvel ");
    assert_eq!(
        edits(&e.key("backspace")),
        [rb("on my way from Hyvel ", "omw ")]
    );
}

#[test]
fn unsupported_editor_context_cannot_trigger_an_irreversible_expansion() {
    let mut e = with_words(E::new());
    let fx =
        e.s.start_input(TEXT, Utf16(19), Utf16(19), None, None, false);
    e.pump(fx);
    assert_eq!(commits(&e.type_text(" omw ")), " omw ");
}

#[test]
fn quoted_shortcuts_distinguish_closing_quotes_from_apostrophes() {
    for (open, close) in [("‘", "’"), ("'", "'")] {
        let mut e = with_words(E::new());
        let fx = super::open(&mut e.s, TEXT, open);
        e.pump(fx);
        e.type_text("omw");
        assert_eq!(
            commits(&e.key_toolbar(close)),
            format!("on my way from Hyvel{close}")
        );
        e.new_field();
        e.type_text("omw");
        assert!(commits(&e.key_toolbar(close)).is_empty());
        e.type_text("s");
        assert_eq!(commits(&e.key("space")), format!("omw{close}s "));
    }
}

#[test]
fn android_dictionary_refresh_keeps_context_for_the_previous_word() {
    let mut e = with_words(E::with_lang("en"));
    e.type_text("its ");
    let fx = e.s.set_dictionary(None);
    e.pump(fx);
    let fx = e.s.set_dictionary(dictionary());
    e.pump(fx);
    assert!(
        e.type_text("fine ")
            .contains(&rb("its fine ", "it's fine "))
    );
}

#[test]
fn a_saved_shortcut_wins_over_the_same_texting_abbreviation() {
    let cfg = Config::parse(r#"{"languages":["en"],"word_packs":["chat"]}"#).unwrap();
    let mut e = with_words(E::with(cfg, TEXT));
    e.type_text("omw");
    assert_eq!(e.strip(), ["omw", "on my way from Hyvel"]);
    assert_eq!(commits(&e.key("space")), "on my way from Hyvel ");
    assert_eq!(
        edits(&e.key("Backspace")),
        [rb("on my way from Hyvel ", "omw ")]
    );
}

#[test]
fn shortcut_respects_local_blocks_enter_and_token_boundaries() {
    let mut e = with_words(E::new());
    for left in ["user@", "https://", "foo/", "prefix_"] {
        let fx = super::open(&mut e.s, TEXT, left);
        e.pump(fx);
        assert!(!commits(&e.type_text("omw ")).contains("Hyvel"), "{left}");
    }
    e.new_field();
    e.type_text("omw");
    assert!(!commits(&e.key("enter")).contains("Hyvel"));
    e.new_field();
    e.type_text("omw");
    let fx = e.s.set_never_correct(Arc::new(["omw".to_string()].into()));
    e.pump(fx);
    assert!(!commits(&e.key("space")).contains("Hyvel"));
    let mut e = with_words(E::new());
    e.type_text("omw");
    e.worker = false;
    let fx =
        e.s.vocab_edit(crate::predict::personal::VocabOp::Suppress { word: "way".into() });
    e.pump(fx);
    assert_eq!(e.strip(), ["omw"]);
    assert!(!commits(&e.key("space")).contains("Hyvel"));
}

#[test]
fn completions_follow_the_keyboard_and_never_fill_the_local_dictionary() {
    let mut e = with_words(E::new());
    for (mode, prefix, expected, offered) in [
        ("auto", "nordg", "NordGlas", true),
        ("en", "nordg", "NordGlas", false),
        ("en", "quiv", "Quivora", true),
        ("sv", "quiv", "Quivora", false),
        ("sv", "zynt", "Zynthera", true),
        ("auto", "quiv", "Quivora", true),
    ] {
        e.new_field();
        let fx = e.s.toolbar_action(&format!("language:{mode}"), 100);
        e.pump(fx);
        e.type_text(prefix);
        assert_eq!(
            e.strip().iter().any(|w| w == expected),
            offered,
            "{mode}: {:?}",
            e.strip()
        );
    }
    assert_eq!(edits(&e.pick("Quivora")), [commit("Quivora ")]);
    e.type_text("quivora ");
    e.type_text("quivora");
    e.pick("quivora");
    assert_eq!(e.p.personal.word_state("Quivora").observations, 0);
    assert!(!e.p.personal.is_known("Quivora"));
}

#[test]
fn shortcuts_use_saved_case_and_locale_even_with_the_worker_paused() {
    let d = dictionary().unwrap();
    let en = crate::predict::LangMode::Single("en-GB");
    for (typed, phrase) in [
        ("Omw", "On my way from Hyvel"),
        ("OMW", "on my way from Hyvel"),
    ] {
        assert_eq!(d.shortcut(&en, typed).as_deref(), Some(phrase));
    }
    assert!(d.shortcut(&en, "ncc").is_none());
    let mut e = with_words(E::cfg(|c| c.autocorrect = false));
    e.worker = false;
    for (input, expansion) in [
        ("omw ", "on my way from Hyvel "),
        ("ad2.", "meet at four."),
        ("s.o ", "see you soon "),
        ("xomw ", "xomw "),
    ] {
        e.new_field();
        assert_eq!(commits(&e.type_text(input)), expansion, "{input}");
    }
    e.new_field();
    let fx = e.s.toolbar_action("language:sv", 100);
    e.pump(fx);
    assert_eq!(commits(&e.type_text("omw ")), "hej ");
}

#[test]
fn a_shortcut_can_be_picked_or_undone_without_learning_a_phrase_or_trigger() {
    let mut e = with_words(E::with_lang("en"));
    e.type_text("omw");
    assert_eq!(e.strip(), ["omw", "on my way from Hyvel"]);
    assert_eq!(
        edits(&e.pick("on my way from Hyvel")),
        [commit("on my way from Hyvel ")]
    );
    e.new_field();
    e.type_text("omw ");
    assert_eq!(
        edits(&e.key("backspace")),
        [rb("on my way from Hyvel ", "omw ")]
    );
    e.type_text("cat ");
    assert!(!e.p.personal.is_known("omw"));
    assert_eq!(commits(&e.type_text("omw ")), "on my way from Hyvel ");
    e.new_field();
    e.type_text("omw");
    e.pick("omw");
    assert_eq!(e.p.personal.word_state("omw").observations, 0);
}

#[test]
fn no_android_words_or_shortcuts_in_sensitive_fields_or_after_disabling() {
    for profile in [
        EditorProfile {
            private: true,
            ..TEXT
        },
        EditorProfile {
            search: true,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Address,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Email,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Url,
            ..TEXT
        },
    ] {
        let mut e = with_words(E::with(Config::default_config(), profile));
        e.type_text("quiv");
        assert!(!e.strip().iter().any(|w| w == "Quivora"));
        let fx = super::open(&mut e.s, profile, "");
        e.pump(fx);
        assert!(!commits(&e.type_text("omw ")).contains("Hyvel"));
    }
    let mut e = with_words(E::new());
    e.type_text("omw");
    assert_eq!(e.strip().len(), 2);
    let fx = e.s.toolbar_action("private", 50);
    e.pump(fx);
    assert!(!e.strip().iter().any(|w| w.contains("Hyvel")));
    assert!(!commits(&e.key("space")).contains("Hyvel"));
    let mut e = with_words(E::new());
    e.type_text("omw");
    let mut cfg = Config::default_config();
    cfg.android_dictionary = false;
    let fx = e.s.set_config(cfg);
    e.pump(fx);
    assert!(!commits(&e.key("space")).contains("Hyvel"));
}
