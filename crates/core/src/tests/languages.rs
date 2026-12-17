//! Exercise the real key maps, selection tracking and offline dictionaries.
use super::typing_features::{commit, edits};
use super::{TEXT, contextual::E, sized, snapshot};
use crate::{config::Config, effect::Effect, predict::LangMode, typing::profiles};

fn config(code: &str, second: &str) -> Config {
    Config::parse(&format!(
        r#"{{"primary":"{code}","secondary":"{second}","arrangement":"auto"}}"#
    ))
    .unwrap()
}

fn keys(code: &str) -> E {
    E::with(config(code, ""), TEXT)
}

#[test]
fn emoji_search_can_type_catalogue_names_from_every_keyboard() {
    let query = crate::session::EditorProfile {
        kind: crate::session::EditorKind::EmojiSearch,
        private: true,
        ..TEXT
    };
    let cfg = Config::parse(r#"{"languages":["ko","ar","sv","de"],"language":"ko"}"#).unwrap();
    assert_eq!(cfg.clone().for_emoji_search().language, "sv");
    assert_eq!(cfg.language, "ko");
    assert_eq!(config("el", "").for_emoji_search().language, "en");
    assert_eq!(config("en", "sv").for_emoji_search().language, "auto");
    for profile in profiles::PROFILES {
        let mut cfg = config(profile.code, "");
        cfg.kana_flick = true;
        let mut s = sized(cfg.for_emoji_search(), 1028, 2.5);
        super::open(&mut s, query, "");
        let keys = snapshot(&s).keys;
        for c in 'a'..='z' {
            assert!(
                keys.iter().any(|k| k.label == c.to_string()),
                "{} lacks {c}",
                profile.code
            );
        }
    }
}

#[test]
fn legacy_language_preferences_keep_their_order_start_and_privacy_options() {
    let c = Config::parse(r#"{"primary":"en-GB","secondary":"de","language":"de","learn_words":false,"word_packs":["infra"]}"#).unwrap();
    assert_eq!(c.languages, ["en-GB", "de"]);
    assert_eq!(c.language, "de");
    assert!(!c.learn_words);
    assert_eq!(c.word_packs, ["infra"]);
    assert!(!c.to_json().contains("\"primary\""));
    assert!(!c.to_json().contains("\"secondary\""));
    assert_eq!(config("ko", "").languages, ["ko"]);
    assert_eq!(config("en", "en").languages, ["en"]);
    assert_eq!(config("en", "sv").language, "auto");
    let c = Config::parse(
        r#"{"languages":["en-GB","es","fr-CA","en","fr","zh","de"],"language":"sv"}"#,
    )
    .unwrap();
    assert_eq!(c.language, "auto");
    assert_eq!(
        c.automatic_languages().collect::<Vec<_>>(),
        [("en-GB", "en"), ("es", "es"), ("fr-CA", "fr"), ("de", "de")]
    );
}

#[test]
fn a_round_trip_through_another_script_keeps_the_chosen_initial() {
    let c =
        Config::parse(r#"{"languages":["en","ja","zh","ko","ar"],"writing_style":"sentences"}"#)
            .unwrap();
    let mut e = E::with(c, TEXT);
    e.key("Shift");
    for next in ["ja", "zh", "ko", "ar", "en"] {
        e.key_toolbar("language");
        assert_eq!(e.s.lang_mode().name(), next);
    }
    assert!(
        e.key("a")
            .contains(&Effect::SetComposing { text: "a".into() })
    );
}

#[test]
fn active_languages_preserve_order_and_selected_start_and_have_no_pair_limit() {
    let source = r#"{"languages":["ja","en-GB","es","ko","fr-CA","zh","en","es","unknown","fr","el"],"language":"zh"}"#;
    let c = Config::parse(source).unwrap();
    let mut e = E::with(c.clone(), TEXT);
    assert_eq!(e.s.lang_mode().name(), "zh");
    let clean: serde_json::Value = serde_json::from_str(&c.to_json()).unwrap();
    assert_eq!(
        clean["languages"],
        serde_json::json!(["ja", "en-GB", "es", "ko", "fr-CA", "zh", "en", "fr", "el"])
    );
    assert_eq!(Config::parse(&c.to_json()).unwrap(), c);
    for code in [
        "en", "fr", "el", "auto", "ja", "en-GB", "es", "ko", "fr-CA", "zh",
    ] {
        let fx = e.s.toolbar_action("language", e.t + 1);
        e.pump(fx);
        assert_eq!(e.s.lang_mode().name(), code);
        if code == "auto" {
            assert_eq!(e.s.lang_mode().layout(), "en-GB");
        }
    }
}

#[test]
fn switching_from_symbols_shows_the_chosen_keyboard() {
    let c = Config::parse(r#"{"languages":["en","es","ko"]}"#).unwrap();
    let mut e = E::with(c, TEXT);
    for (action, mode) in [("language", "en"), ("language:ko", "ko")] {
        e.key("?123");
        assert_ne!(e.s.active_layer(), 0);
        e.key_toolbar(action);
        assert_eq!(e.s.lang_mode().name(), mode);
        assert_eq!(e.s.active_layer(), 0);
    }
    assert!(
        e.type_text("ㅎㅏㄴ")
            .contains(&Effect::SetComposing { text: "한".into() })
    );
}

#[test]
fn direct_language_selection_finishes_script_input_and_rejects_stale_choices() {
    let c = Config::parse(r#"{"languages":["en","ja","ko","zh"],"language":"ko"}"#).unwrap();
    let mut e = E::with(c, TEXT);
    assert_eq!(e.s.lang_mode().name(), "ko");
    e.type_text("ㅎㅏㄴ");
    let fx = e.s.toolbar_action("language:ja", e.t + 1);
    assert!(fx.contains(&Effect::FinishComposing), "{fx:?}");
    e.pump(fx);
    assert!(
        e.type_text("ka")
            .contains(&Effect::SetComposing { text: "か".into() })
    );
    for action in ["language:es", "language:auto", "language:", "language:ja"] {
        let fx = e.s.toolbar_action(action, e.t + 1);
        assert!(edits(&fx).is_empty(), "{fx:?}");
        assert_eq!(e.s.lang_mode().name(), "ja");
    }
    assert!(
        e.key("backspace")
            .contains(&Effect::SetComposing { text: "k".into() })
    );
}

#[test]
fn every_catalogue_language_can_be_enabled_at_once() {
    let codes: Vec<_> = profiles::PROFILES.iter().map(|p| p.code).collect();
    let config =
        Config::parse(&serde_json::json!({"languages":codes,"language":"auto"}).to_string())
            .unwrap();
    let mut e = E::with(config, TEXT);
    assert_eq!(e.s.lang_mode().name(), "auto");
    for &code in &codes {
        let fx = e.s.toolbar_action("language", e.t + 1);
        e.pump(fx);
        assert_eq!(e.s.lang_mode().name(), code);
        assert!(
            e.s.geometry()
                .iter()
                .all(|k| k.rect.w > 0.0 && k.rect.h > 0.0)
        );
    }
    e.s.toolbar_action("language", e.t + 1);
    assert_eq!(e.s.lang_mode().name(), "auto");
}

#[test]
fn language_pairs_only_mix_different_prediction_models() {
    for (first, second, expected) in [
        ("en-GB", "en", "en-GB"),
        ("en-GB", "de", "auto"),
        ("el", "en", "el"),
        ("fr-CH", "fr-CA", "fr-CH"),
        ("fr-CH", "es", "auto"),
        ("ko", "ko", "ko"),
    ] {
        let c = config(first, second);
        assert_eq!(c.language, expected);
        let mut e = E::with(c, TEXT);
        assert_eq!(e.s.lang_mode().layout(), first);
        if first != second && expected != "auto" {
            e.s.toolbar_action("language", 999);
            assert_eq!(
                e.s.lang_mode(),
                LangMode::Single(profiles::language(second).unwrap())
            );
            e.s.toolbar_action("language", 1001);
            assert_eq!(e.s.lang_mode().layout(), first);
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../android/app/src/main/assets/typing");
    assert_eq!(
        crate::typing::load_selected(&dir, ["en-GB", "en"])
            .unwrap()
            .names(),
        ["en"]
    );
    assert_eq!(
        crate::typing::load_selected(&dir, ["fr-CA", "el"])
            .unwrap()
            .names(),
        ["fr"]
    );
    assert!(
        crate::typing::load_selected(&dir, ["ru", "ko"])
            .unwrap()
            .names()
            .is_empty()
    );
}

#[test]
fn every_language_has_reachable_keys_on_cover_and_unfolded_screens() {
    use crate::config::WideLayout;
    for p in profiles::PROFILES {
        for number_row in [true, false] {
            for width in [810, 2076] {
                let mut c = config(p.code, "");
                assert_eq!(c.languages, [p.code]);
                assert_eq!(c.arrangement, "auto");
                c.wide_layout = WideLayout::Split;
                c.number_row = number_row;
                let s = sized(c, width, 2.4);
                let keys = snapshot(&s).keys;
                assert!(keys.iter().any(|k| k.label == p.native), "{}", p.code);
                for k in s.geometry() {
                    let r = k.rect;
                    assert!(
                        r.x >= -0.02 && r.x + r.w < width as f32 + 0.02 && r.w > 32.0,
                        "{} {r:?}",
                        p.code
                    );
                    let hit = s.key_at(r.x + r.w * 0.5, r.y + r.h * 0.5).unwrap();
                    assert_eq!((hit.row, hit.col), (k.row, k.col), "{}", p.code);
                }
                if !number_row {
                    let labels: Vec<_> = s
                        .geometry()
                        .iter()
                        .filter(|g| g.row == 0)
                        .map(|g| s.resolved_key(g).alts.first().map(|a| a.label()))
                        .collect();
                    for d in '0'..='9' {
                        assert!(
                            labels.contains(&Some(d.to_string())),
                            "{} {labels:?}",
                            p.code
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn writing_style_uses_local_case_and_never_tenses_korean_or_changes_conversion_keys() {
    for (code, key) in [
        ("tr", "İ"),
        ("el", "Α"),
        ("ko", "ㄱ"),
        ("ja", "k"),
        ("zh", "n"),
    ] {
        let mut cfg = config(code, "en");
        cfg.writing_style = crate::config::WritingStyle::Sentences;
        let mut e = E::with(cfg, TEXT);
        let first = Effect::SetComposing { text: key.into() };
        assert!(e.key(key).contains(&first), "{code}");
        e.key("backspace");
        e.s.toolbar_action("language", e.t + 1);
        assert!(
            e.key("a")
                .contains(&Effect::SetComposing { text: "A".into() }),
            "{code}"
        );
    }
}

#[test]
fn hangul_resyllabifies_and_undoes_one_physical_key() {
    let mut e = E::with(config("ko", "en"), TEXT);
    for (raw, expected) in [
        ("ㅎ", "ㅎ"),
        ("ㅏ", "하"),
        ("ㄴ", "한"),
        ("ㄱ", "한ㄱ"),
        ("ㅡ", "한그"),
        ("ㄹ", "한글"),
        ("ㅣ", "한그리"),
    ] {
        assert!(
            e.key(raw).contains(&Effect::SetComposing {
                text: expected.into()
            }),
            "{raw} → {expected}"
        );
    }
    for text in ["한글", "한그", "한ㄱ", "한", "하", "ㅎ"] {
        assert!(
            e.key("backspace")
                .contains(&Effect::SetComposing { text: text.into() }),
            "{text}"
        );
    }
    assert_eq!(edits(&e.key("backspace")), [commit("")]);
    e.key("shift");
    e.key("ㄲ");
    assert!(
        e.key("ㅏ")
            .contains(&Effect::SetComposing { text: "까".into() })
    );
    let fx = e.s.toolbar_action("language", e.t + 1);
    assert!(fx.contains(&Effect::FinishComposing));
    assert!(
        e.key("a")
            .contains(&Effect::SetComposing { text: "a".into() })
    );
}

#[test]
fn accents_are_reversible_and_keys_follow_the_selected_script() {
    let mut el = keys("el");
    el.type_text("κοσ");
    assert_eq!(el.strip(), ["κος"]);
    el.type_text("μο´σ");
    assert_eq!(el.strip(), ["κοσμός"]);
    el.key("backspace");
    el.key("backspace");
    assert_eq!(el.strip(), ["κοσμο"]);
    let mut tr = keys("tr");
    tr.key("shift");
    tr.key("İ");
    assert_eq!(tr.strip(), ["İ"]);
    let mut cs = keys("cs");
    cs.type_text("cˇ");
    assert_eq!(cs.strip(), ["č"]);
    cs.key("backspace");
    assert_eq!(cs.strip(), ["c"]);
    for (lang, letters) in [
        ("ru", "привет"),
        ("uk", "привіт"),
        ("es", "niño"),
        ("de", "tür"),
        ("ar", "سلام"),
        ("sv", "sjö"),
        ("nb", "blå"),
    ] {
        let mut e = keys(lang);
        assert!(e.type_text(letters).contains(&Effect::SetComposing {
            text: letters.into()
        }));
    }
}

#[test]
fn english_variants_offer_local_spelling_and_keep_the_literal() {
    for (code, typed, local) in [
        ("en-GB", "color", "colour"),
        ("en", "colour", "color"),
        ("en-GB", "organize", "organise"),
        ("en", "favourite", "favorite"),
        ("en-GB", "center", "centre"),
    ] {
        let mut e = keys(code);
        e.type_text(typed);
        assert_eq!(e.strip()[0], typed);
        assert!(
            e.strip().contains(&local.to_owned()),
            "{code} {typed} {:?}",
            e.strip()
        );
        assert_eq!(edits(&e.key("space")), [commit(&format!("{typed} "))]);
    }
}

#[test]
fn a_new_script_replaces_only_the_selection_and_composes_from_the_first_key() {
    use crate::text::Utf16;
    for (a, b) in [(3, 6), (6, 3)] {
        let mut e = keys("ko");
        let fx = e.s.start_input(
            TEXT,
            Utf16(a),
            Utf16(b),
            Some("Hi ".into()),
            Some("!".into()),
            false,
        );
        e.pump(fx);
        assert!(
            e.type_text("ㅎㅏㄴ")
                .contains(&Effect::SetComposing { text: "한".into() })
        );
        assert!(
            e.key("backspace")
                .contains(&Effect::SetComposing { text: "하".into() })
        );
    }
}

#[test]
fn changing_script_does_not_readopt_the_just_finalized_word() {
    use crate::text::Utf16;
    let mut e = E::with(config("ko", "en"), TEXT);
    e.type_text("ㅎㅏㄴ");
    let fx = e.s.toolbar_action("language", e.t + 1);
    e.pump(fx);
    let at = Utf16(1);
    let fx =
        e.s.provide_context(at, at, Some("한".into()), Some("".into()));
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::ResumeComposing { .. }))
    );
    e.pump(fx);
    assert!(
        e.key("a")
            .contains(&Effect::SetComposing { text: "a".into() })
    );
}

#[test]
fn automatic_french_keeps_its_own_model_spelling() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../android/app/src/main/assets/typing");
    let models = crate::typing::load_selected(&dir, ["fr", "en"]).unwrap();
    let mut e = E::with(config("fr", "en"), TEXT);
    e.worker = false;
    e.type_text("elle organis");
    let q = e.s.suggestion_query(*e.queued.last().unwrap()).unwrap();
    let result = e.p.suggest(Some(&models), &q);
    assert!(
        result.candidates.iter().any(|c| c.text == "organise"),
        "{:?}",
        result.candidates
    );
}

pub(super) fn converting(code: &str) -> E {
    use std::sync::{Arc, LazyLock};
    static BOTH: LazyLock<Arc<crate::typing::Languages>> = LazyLock::new(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../android/app/src/main/assets/typing");
        Arc::new(crate::typing::load_selected(&dir, ["zh", "ja"]).unwrap())
    });
    let second = if code == "ja" { "zh" } else { "ja" };
    let mut e = E::with(config(code, second), TEXT);
    e.with_models(BOTH.clone());
    e
}

#[test]
fn japanese_keeps_the_reading_editable_and_commits_without_spaces() {
    let mut e = converting("ja");
    e.type_text("nihongo");
    assert_eq!(e.strip()[0], "日本語");
    for choice in ["にほんご", "ニホンゴ", "nihongo"] {
        assert!(e.strip().contains(&choice.into()), "{:?}", e.strip());
    }
    assert!(e.key("backspace").contains(&Effect::SetComposing {
        text: "にほんg".into()
    }));
    e.key("o");
    assert_eq!(edits(&e.key("space")), [commit("日本語")]);
    assert!(e.strip().is_empty());
    assert_eq!(edits(&e.key("。")), [commit("。")]);
    e.type_text("kanji");
    assert_eq!(&e.strip()[..2], ["感じ", "漢字"]);
    assert_eq!(edits(&e.pick("漢字")), [commit("漢字")]);
    e.type_text("ko-hi-");
    assert_eq!(edits(&e.pick("コーヒー")), [commit("コーヒー")]);
    e.type_text("konnichiha");
    assert_eq!(e.strip()[0], "こんにちは");
    assert_eq!(edits(&e.key("enter")), [Effect::FinishComposing]);
    assert_eq!(edits(&e.key("enter")), [commit("\n")]);
}

#[test]
fn japanese_prefix_keeps_the_raw_keys_of_the_remaining_syllables() {
    for (tail, kana, after_delete) in [
        ("kyo", "きょ", "ky"),
        ("'kyo", "'きょ", "'ky"),
        ("ko-hi-", "こーひー", "こーひ"),
        ("-", "ー", ""),
        ("kan'i", "かんい", "かん"),
        ("nyu", "にゅ", "ny"),
    ] {
        let mut e = converting("ja");
        e.type_text("kanji");
        for key in tail.chars() {
            if key == '\'' {
                e.alt("-", "'");
            } else {
                e.key(&key.to_string());
            }
        }
        assert!(e.strip().contains(&"漢字".into()), "{:?}", e.strip());
        assert_eq!(
            edits(&e.pick("漢字")),
            [commit("漢字"), Effect::SetComposing { text: kana.into() }]
        );
        let after = if after_delete.is_empty() {
            commit("")
        } else {
            Effect::SetComposing {
                text: after_delete.into(),
            }
        };
        assert!(e.key("backspace").contains(&after));
    }
}

#[test]
fn undo_and_redo_reopen_the_exact_reading_across_a_partial_pick() {
    for (lang, keys, reading, choice, suffix, shortened) in [
        ("ja", "kanjikyo", "かんじきょ", "漢字", "きょ", "ky"),
        ("zh", "nihao'xi'an", "nihao'xi'an", "你好", "xi'an", "xi'a"),
    ] {
        let mut e = converting(lang);
        e.type_text(keys);
        e.pick(choice);
        for _ in 0..2 {
            let undo = edits(&e.key_toolbar("undo"));
            assert!(
                undo.contains(&Effect::SetComposing {
                    text: reading.into()
                }),
                "{undo:?}"
            );
            assert!(e.strip().contains(&choice.into()));
            let redo = edits(&e.key_toolbar("redo"));
            assert!(redo.contains(&commit(choice)), "{redo:?}");
            assert!(redo.contains(&Effect::SetComposing {
                text: suffix.into()
            }));
        }
        assert!(e.key("backspace").contains(&Effect::SetComposing {
            text: shortened.into()
        }));
    }
}

#[test]
fn rejected_partial_undo_drops_the_reading_and_its_late_suggestions() {
    let mut e = converting("ja");
    e.type_text("kanjikyo");
    e.pick("漢字");
    e.worker = false;
    let undo = edits(&e.key_toolbar("undo"));
    assert!(matches!(&undo[..], [Effect::FinishComposing,
        Effect::ResumeComposing {expect, ..}, Effect::SetComposing {..}] if expect == "漢字きょ"));
    let request = *e.queued.last().unwrap();
    let late = e.compute(request).unwrap();
    let rejected = e.s.guarded_edit_rejected();
    assert!(rejected.contains(&Effect::ReadContext));
    assert!(rejected.contains(&Effect::Redraw { layout: true }));
    assert!(e.s.suggestion_result(request, late).is_empty());
    assert!(e.s.candidates().is_empty());
    assert!(matches!(
        edits(&e.key_toolbar("redo"))[0],
        Effect::Key { .. }
    ));
}

#[test]
fn conversion_keeps_numbers_and_underscores_literal() {
    for lang in ["zh", "ja"] {
        let mut e = converting(lang);
        assert_eq!(
            edits(&e.type_text("123")),
            [commit("1"), commit("2"), commit("3")]
        );
        assert_eq!(edits(&e.key("space")), [commit(" ")]);
        e.key("1");
        assert_eq!(edits(&e.key("enter")), [commit("\n")]);
        e.key("?123");
        assert_eq!(edits(&e.key("_")), [commit("_")]);
        e.key("ABC");
        assert_eq!(edits(&e.key("space")), [commit(" ")]);
        e.type_text("nihao1");
        assert!(e.strip().is_empty());
        e.type_text("shi");
        assert!(
            e.strip()
                .contains(&if lang == "ja" { "し" } else { "是" }.into())
        );
    }
}

#[test]
fn pinyin_lets_a_pick_leave_the_rest_composing() {
    let mut e = converting("zh");
    e.type_text("nihaozh");
    let effects = e.pick("你好");
    assert_eq!(
        edits(&effects),
        [commit("你好"), Effect::SetComposing { text: "zh".into() }]
    );
    e.type_text("ongguo");
    assert_eq!(e.strip()[0], "中国");
    assert_eq!(edits(&e.key("space")), [commit("中国")]);
    assert_eq!(edits(&e.key("，")), [commit("，")]);
    e.type_text("wo'xi'an");
    assert!(e.pick("我").contains(&Effect::SetComposing {
        text: "xi'an".into()
    }));
    assert_eq!(edits(&e.key("space")), [commit("西安")]);
    e.type_text("shi");
    assert_eq!(edits(&e.pick("世")), [commit("世")]);
    e.type_text("jie");
    assert_eq!(e.strip()[0], "界");
    assert_eq!(edits(&e.key("space")), [commit("界")]);
    e.type_text("ji");
    assert!(e.strip().len() >= 108);
    assert_eq!(edits(&e.pick("机")), [commit("机")]);
    e.type_text("wsm");
    assert_eq!(edits(&e.key("space")), [commit("为什么")]);
    e.type_text("nihao");
    assert_eq!(edits(&e.pick("nihao")), [commit("nihao")]);
    assert_eq!(e.p.personal.word_state("nihao").observations, 0);
}

#[test]
fn space_can_beat_the_worker_without_reusing_an_old_reading() {
    for (lang, keys, expected) in [
        ("zh", "nihaoshijie", "你好世界"),
        ("ja", "watashihagakuseidesu", "私は学生です"),
    ] {
        let mut e = converting(lang);
        e.worker = false;
        e.type_text(keys);
        let request = *e.queued.last().unwrap();
        let stale = e.compute(request).unwrap();
        assert_eq!(edits(&e.key("space")), [commit(expected)]);
        assert!(e.s.suggestion_result(request, stale).is_empty());
        assert!(e.s.candidates().is_empty());
        e.type_text(keys);
        let request = *e.queued.last().unwrap();
        let stale = e.compute(request).unwrap();
        assert!(e.key_toolbar("language").contains(&Effect::FinishComposing));
        assert!(e.s.suggestion_result(request, stale).is_empty());
        assert!(e.s.candidates().is_empty());
    }
}

#[test]
fn conversion_respects_field_kind_and_private_mode() {
    use crate::session::{EditorKind, EnterAction};
    for kind in [
        EditorKind::Email,
        EditorKind::Url,
        EditorKind::Password,
        EditorKind::Raw,
    ] {
        let mut e = E::with(
            config("ja", ""),
            crate::session::EditorProfile { kind, ..TEXT },
        );
        let fx = e.type_text("ka");
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::SetComposing {text} if text.contains('か')))
        );
        assert!(snapshot(&e.s).keys.iter().any(|k| k.label == "."));
    }
    let mut e = converting("zh");
    let search = crate::session::EditorProfile {
        kind: EditorKind::Address,
        private: true,
        search: true,
        enter_action: EnterAction::Standard,
        ..TEXT
    };
    let fx = super::open(&mut e.s, search, "");
    e.pump(fx);
    e.type_text("xian");
    assert_eq!(e.strip()[0], "先");
    assert!(
        snapshot(&e.s)
            .keys
            .iter()
            .any(|k| k.label == "原文" && k.icon.is_none())
    );
    let fx = e.key("enter");
    assert!(!fx.contains(&Effect::EditorAction));
    assert!(fx.contains(&Effect::FinishComposing));
    assert!(e.key("Search").contains(&Effect::EditorAction));
    e.type_text("xi'an");
    assert_eq!(edits(&e.key("space")), [commit("西安")]);
    assert!(e.s.take_vocab_ops().is_empty());
}
