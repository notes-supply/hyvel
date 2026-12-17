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
                assert_eq!(c.primary, p.code);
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
