//! Typing with the typing core, through the session: what a space, a
//! closing mark, Enter and backspace do to the field, with the shipped
//! English and Swedish models, the worker path of the Android host
//! (`Predictor::suggest`) and a synthetic editor applying the effects:
//! corrections and their undo, missing spaces, field kinds, both languages,
//! the user's word rules and Caps Lock.

use super::TEXT;
use super::agent_log::Doc;
use super::contextual::E;
use crate::action::Modifier;
use crate::config::Config;
use crate::effect::Effect;
use crate::predict::personal::VocabOp;
use crate::session::{EditorKind, EditorProfile, EnterAction};

/// A text field the session types into.
struct Field {
    e: E,
    doc: Doc,
}

impl Field {
    fn new(mode: &str, profile: EditorProfile) -> Field {
        let mut c = Config::default_config();
        c.language = mode.into();
        let mut e = E::with(c, profile);
        e.learn = false;
        Field {
            e,
            doc: Doc::default(),
        }
    }

    fn en() -> Field {
        Field::new("en", TEXT)
    }

    fn host(&mut self, fx: Vec<Effect>) -> Vec<Effect> {
        self.e.host(&mut self.doc, fx)
    }

    /// Each character on its key's centre (space and Enter by name, a
    /// straight apostrophe from its hold menu).
    fn type_keys(&mut self, keys: &str) -> Vec<Effect> {
        let mut out = Vec::new();
        for c in keys.chars() {
            let fx = match c {
                ' ' => self.e.key("space"),
                '\n' => self.e.key("enter"),
                '\'' => self.e.alt("c", "'"),
                '"' => self.e.alt("x", "\""),
                '’' => self.e.key_toolbar("’"),
                _ => self.e.key(&c.to_string()),
            };
            out.extend(self.host(fx));
        }
        out
    }

    fn backspace(&mut self) -> Vec<Effect> {
        let fx = self.e.key("Backspace");
        self.host(fx)
    }

    fn text(&self) -> String {
        self.doc.text.iter().collect()
    }
}

fn rules(f: &mut Field, ops: &[VocabOp]) {
    for op in ops {
        f.e.p.personal.apply(op).unwrap();
    }
}

fn caps_lock(f: &mut Field) {
    f.e.key("shift");
    f.e.key("shift");
    assert_eq!(f.e.s.modifier_state(Modifier::Shift), 2);
}

fn styled(style: &str, profile: EditorProfile) -> Field {
    let cfg = Config::parse(&format!(r#"{{"language":"en","writing_style":"{style}"}}"#)).unwrap();
    Field {
        e: E::with(cfg, profile),
        doc: Doc::default(),
    }
}

#[test]
fn writing_style_keeps_english_contractions_and_manual_case() {
    for (style, starter, expected) in [
        ("standard", "The", "hello. I don't think I'm late. yes "),
        ("casual", "the", "hello  I don't think I'm late. yes "),
        ("sentences", "The", "Hello. I don't think I'm late. Yes "),
    ] {
        let mut f = styled(style, TEXT);
        assert_eq!(f.e.strip(), ["I", starter, "I'm"], "{style}");
        f.type_keys("hello  i dont think im late. yes ");
        assert_eq!(f.text(), expected, "{style}");
        f.e.key("Shift");
        f.type_keys("tom");
        assert_eq!(f.text(), format!("{expected}Tom"));
    }
}

#[test]
fn writing_style_casual_preserves_english_and_swedish_in_auto() {
    let mut f = styled("casual", TEXT);
    let cfg = Config::parse(r#"{"writing_style":"casual","word_packs":["infra"]}"#).unwrap();
    let fx = f.e.s.set_config(cfg);
    f.e.pump(fx);
    f.type_keys("i dont know. i'm here. ");
    assert_eq!(f.text(), "I don't know. I'm here. ");
    for (keys, spelling) in [("k3", "k3s"), ("talo", "Talos")] {
        f.type_keys(keys);
        let fx = f.e.pick(spelling);
        f.host(fx);
    }
    f.type_keys("jag bor i en liten stad ");
    assert!(
        f.text().ends_with("k3s Talos jag bor i en liten stad "),
        "{}",
        f.text()
    );
}

#[test]
fn writing_style_keeps_the_chosen_apostrophe_and_respects_undo_and_auto_correct() {
    let mut f = styled("casual", TEXT);
    f.type_keys("i’m i’ve i’ll i’d ");
    assert_eq!(f.text(), "I’m I’ve I’ll I’d ");
    f.backspace();
    assert!(f.text().ends_with("i’d "));
    let cfg =
        Config::parse(r#"{"language":"en","writing_style":"casual","autocorrect":false}"#).unwrap();
    let fx = f.e.s.set_config(cfg);
    f.e.pump(fx);
    f.type_keys("i'm here ");
    assert!(f.text().ends_with("i'm here "));
}

#[test]
fn writing_style_retires_an_old_strip_and_uses_shift_once_on_a_pick() {
    let mut f = styled("sentences", TEXT);
    f.e.worker = false;
    f.e.new_field();
    let old = f.e.queued.pop().unwrap();
    let reply = f.e.compute(old).unwrap();
    let cfg = Config::parse(r#"{"language":"en","writing_style":"casual"}"#).unwrap();
    f.e.worker = true;
    let fx = f.e.s.set_config(cfg);
    f.e.pump(fx);
    let fx = f.e.s.suggestion_result(old, reply);
    f.e.pump(fx);
    assert!(f.e.strip().contains(&"the".into()));
    f.e.key("Shift");
    let fx = f.e.pick("The");
    f.host(fx);
    f.type_keys("end");
    assert_eq!(f.text(), "The end");
}

#[test]
fn writing_style_sentence_shift_follows_the_cursor_and_yields_to_the_typist() {
    let mut f = styled("sentences", TEXT);
    f.e.key("Shift");
    assert!(f.e.strip().contains(&"the".into()));
    f.type_keys("name. ");
    assert!(f.e.strip().contains(&"The".into()));
    f.type_keys("t");
    f.backspace();
    f.type_keys("there\nnext, test. 1");
    assert_eq!(f.text(), "name. There\nNext, test. 1");

    let mut f = styled("sentences", TEXT);
    caps_lock(&mut f);
    f.type_keys("abc1");
    assert_eq!(f.text(), "ABC1");
}

#[test]
fn writing_style_follows_known_context_and_the_shown_accent_keys() {
    use crate::text::Utf16;
    let mut f = styled("sentences", TEXT);
    let fx = f.e.alt("e", "É");
    f.host(fx);
    assert_eq!(f.text(), "É");
    let at = Utf16(8);
    for (before, after, key) in [
        (None, "", "a"),
        (Some("really? "), "text", "a"),
        (Some("really? "), "", "A"),
        (Some("I said.\u{201d} "), "", "A"),
        (Some("« Bonjour. » "), "", "A"),
        (Some("« Bonjour\u{a0}!\u{a0}» "), "", "A"),
        (Some("« Bonjour » "), "", "a"),
        (Some("hello, "), "", "a"),
        (Some("hello. ¿"), "", "A"),
    ] {
        f.e.s.update_selection(at, at, None);
        f.e.s
            .provide_context(at, at, before.map(str::to_owned), Some(after.into()));
        assert!(
            super::snapshot(&f.e.s).keys.iter().any(|k| k.label == key),
            "{before:?} {after}"
        );
    }
}

#[test]
fn language_changes_cannot_revise_a_word_from_the_previous_keyboard() {
    for action in ["language:en", "config"] {
        let mut f = Field::new("sv", TEXT);
        f.type_keys("i ");
        let fx = if action == "config" {
            let mut cfg = Config::default_config();
            cfg.language = "en".into();
            f.e.s.set_config(cfg)
        } else {
            f.e.s.toolbar_action(action, f.e.t + 1)
        };
        f.host(fx);
        f.e.key("Shift");
        f.type_keys("london ");
        assert_eq!(f.text(), "i London ", "{action}");
    }
}

#[test]
fn writing_style_keeps_a_lowercase_choice_when_only_the_language_changes() {
    for globe in [true, false] {
        let mut f = styled("sentences", TEXT);
        let mut cfg = f.e.s.config().clone();
        cfg.language = "auto".into();
        let fx = f.e.s.set_config(cfg.clone());
        f.host(fx);
        f.e.key("Shift");
        let fx = if globe {
            f.e.s.toolbar_action("language", f.e.t + 1)
        } else {
            cfg.language = "en".into();
            f.e.s.set_config(cfg)
        };
        f.host(fx);
        assert!(f.e.strip().contains(&"the".into()));
        f.type_keys("a. next");
        assert_eq!(f.text(), "a. Next");
    }
}

#[test]
fn writing_style_respects_an_overridden_initial_across_opening_quotes() {
    let mut f = styled("sentences", TEXT);
    f.type_keys("hello. ");
    f.e.key("Shift");
    f.type_keys("\"world. next. ");
    f.e.key("Shift");
    f.type_keys(" world\nagain");
    assert_eq!(f.text(), "Hello. \"world. Next.  world\nAgain");
    f.type_keys(". \n");
    f.e.key("Shift");
    f.backspace();
    f.type_keys("world");
    assert_eq!(f.text(), "Hello. \"world. Next.  world\nAgain. World");
}

#[test]
fn writing_style_keeps_abbreviations_and_suggestions_in_sync() {
    let mut f = styled("sentences", TEXT);
    f.type_keys("cats vs. ");
    assert!(f.e.strip().contains(&"the".into()));
    f.type_keys("dogs. no. thanks. bring pens, paper, etc. ");
    assert!(f.e.strip().contains(&"The".into()));
    f.type_keys("please");
    assert_eq!(
        f.text(),
        "Cats vs. dogs. No. Thanks. Bring pens, paper, etc. Please"
    );
    f.type_keys(". mr. and ");
    f.e.key("Shift");
    f.type_keys("mrs. ");
    f.e.key("Shift");
    f.type_keys("smith");
    assert!(f.text().ends_with("Mr. and Mrs. Smith"), "{}", f.text());
}

#[test]
fn writing_style_distinguishes_a_title_from_milliseconds() {
    let mut f = styled("sentences", TEXT);
    f.type_keys("interview 2\nms. ");
    assert!(f.e.strip().contains(&"the".into()));
    f.e.key("Shift");
    f.type_keys("smith. the request took 250 ms. ");
    assert!(f.e.strip().contains(&"The".into()));
    f.type_keys("try again");
    assert_eq!(
        f.text(),
        "Interview 2\nMs. Smith. The request took 250 ms. Try again"
    );
}

#[test]
fn writing_style_capitalizes_predictions_from_the_symbol_layer() {
    let mut f = styled("sentences", TEXT);
    f.type_keys("hello");
    for key in ["?123", "!", "space", "ABC"] {
        let fx = f.e.key(key);
        f.host(fx);
    }
    let fx = f.e.pick("The");
    f.host(fx);
    assert_eq!(f.text(), "Hello! The ");
}

#[test]
fn writing_style_sentence_shift_leaves_literal_fields_alone() {
    use EditorKind::{Address, Email, EmojiSearch, Password, Raw, Text, Uri, Url};
    for kind in [Text, Address, Email, Url, Password, Raw, EmojiSearch, Uri] {
        let search = kind == Text;
        let mut f = styled(
            "sentences",
            EditorProfile {
                kind,
                search,
                ..TEXT
            },
        );
        f.type_keys("abc  ");
        let expected = if search { "abc. " } else { "abc  " };
        assert_eq!(f.text(), expected, "{kind:?}");
    }
}

#[test]
fn a_space_corrects_the_word_typed_and_keeps_a_possessive() {
    let mut f = Field::en();
    f.type_keys("teh dont ");
    assert_eq!(f.text(), "the don't ");
    let mut f = Field::en();
    f.type_keys("the dog wagged its tail ");
    assert_eq!(f.text(), "the dog wagged its tail ");
}

#[test]
fn the_next_word_revises_the_one_before_and_one_backspace_restores_both() {
    let mut f = Field::en();
    f.type_keys("its ");
    assert_eq!(f.text(), "its ", "alone, \"its\" may be a possessive");
    let fx = f.type_keys("fine ");
    assert_eq!(f.text(), "it's fine ");
    assert!(
        fx.contains(&Effect::ReplaceBefore {
            expect: "its fine ".into(),
            text: "it's fine ".into(),
        }),
        "one guarded replacement of both words: {fx:?}"
    );
    f.backspace();
    assert_eq!(f.text(), "its fine ", "one backspace restores both words");
    // Reverted: the same words are not revised again in this field.
    f.type_keys("its fine ");
    assert_eq!(f.text(), "its fine its fine ");
}

#[test]
fn were_waits_for_a_predicate_and_undo_restores_the_original_pair() {
    for mode in ["en", "auto"] {
        for (lead, tail) in [
            ("", "going "),
            ("", "not "),
            ("", "ready."),
            ("", "back "),
            ("", "cooked "),
            ("", "so "),
            ("", "meeting "),
            ("", "here "),
            ("", "still "),
            ("", "really "),
            ("we think ", "late "),
            ("we know ", "safe "),
            ("let us know if ", "needed "),
            ("maybe ", "good "),
        ] {
            let mut f = Field::new(mode, TEXT);
            f.type_keys(&format!("{lead}were "));
            assert_eq!(f.text(), format!("{lead}were "), "{mode}");
            f.type_keys(tail);
            assert_eq!(f.text(), format!("{lead}we're {tail}"), "{mode}");
            f.backspace();
            assert_eq!(f.text(), format!("{lead}were {tail}"), "{mode}");
        }
    }
}

#[test]
fn were_keeps_past_tense_and_inverted_questions() {
    for mode in ["en", "auto"] {
        for line in [
            "we were ready ",
            "they were going ",
            "the lights were on ",
            "things were good ",
            "the people who were here ",
            "my friends were late ",
            "the kids were still up ",
            "if i were going ",
            "were you ready ",
            "were we going ",
            "were they late ",
            "were there any ",
            "were the kids ",
            "were your shoes ",
            "were these all ",
            "were i to leave ",
            "were any of them ",
            "were most people ready ",
            "were most of them ",
            "were many of them ",
            "were my shoes ",
            "were our friends ",
            "were you going ",
            "were they going ",
            "where were you ",
            "what were they ",
            "were both ",
            "we are ready ",
            "we're going ",
            "we’re ready ",
        ] {
            let mut f = Field::new(mode, TEXT);
            f.type_keys(line);
            assert_eq!(f.text(), line.replace(" i ", " I "), "{mode}");
        }
    }
}

#[test]
fn apostrophe_spellings_outrank_completions_after_backspace() {
    for mode in ["en", "auto"] {
        for packs in [false, true] {
            let mut cfg = Config::default_config();
            cfg.language = mode.into();
            if packs {
                cfg.word_packs = crate::packs::PACKS.iter().map(|p| p.id.into()).collect();
            }
            let mut f = Field {
                e: E::with(cfg, TEXT),
                doc: Doc::default(),
            };
            f.type_keys("were");
            assert_eq!(&f.e.strip()[..2], ["were", "we're"]);
            f.type_keys("n");
            f.backspace();
            assert_eq!(&f.e.strip()[..2], ["were", "we're"]);
            let fx = f.e.pick("we're");
            f.host(fx);
            assert_eq!(f.text(), "we're ");
            f.type_keys("its");
            assert_eq!(&f.e.strip()[..2], ["its", "it's"]);
        }
    }
}

#[test]
fn ordinary_completions_keep_their_slot_when_a_different_fix_appears() {
    let mut f = Field::en();
    f.type_keys("f");
    assert_eq!(f.e.strip()[1], "for");
    f.type_keys("o");
    assert_eq!(&f.e.strip()[..3], ["fo", "for", "of"]);
    f.type_keys(" ");
    assert_eq!(f.text(), "of ");
}

#[test]
fn were_honours_personal_rules_capitals_and_explicit_apostrophes() {
    for op in [
        VocabOp::NeverCorrect {
            word: "were".into(),
        },
        VocabOp::Suppress {
            word: "we're".into(),
        },
    ] {
        let mut f = Field::en();
        rules(&mut f, &[op]);
        f.type_keys("were ready ");
        assert_eq!(f.text(), "were ready ");
    }
    let mut f = Field::en();
    f.e.key("shift");
    f.type_keys("were ready ");
    assert_eq!(f.text(), "We're ready ");
    let mut f = Field::en();
    f.type_keys("we’r");
    assert_eq!(f.e.strip()[1], "we’re");
    f.type_keys("e");
    assert_eq!(f.e.strip(), ["we’re"]);
    f.type_keys(" ready ");
    assert_eq!(f.text(), "we’re ready ");
    let mut f = Field::en();
    let mut cfg = Config::default_config();
    cfg.autocorrect = false;
    let fx = f.e.s.set_config(cfg);
    f.e.pump(fx);
    f.type_keys("were ready ");
    assert_eq!(f.text(), "were ready ");
}

#[test]
fn its_after_a_conversational_lead_in_waits_for_the_next_word() {
    for mode in ["en", "auto"] {
        for (lead, tail) in [
            ("wow", "fantastic "),
            ("hey", "chaotic."),
            ("honestly", "annoying "),
            ("tbh", "fine "),
            ("hey", "late "),
            ("we heard", "great "),
            ("we hear", "true "),
            ("we feel", "fine "),
            ("we see", "fine "),
            ("yes,", "like "),
            ("and", "raining "),
            ("and", "not "),
        ] {
            let mut f = Field::new(mode, TEXT);
            f.type_keys(&format!("{lead} its "));
            assert_eq!(f.text(), format!("{lead} its "), "{mode}");
            f.type_keys(tail);
            assert_eq!(f.text(), format!("{lead} it's {tail}"), "{mode}");
            f.backspace();
            assert_eq!(f.text(), format!("{lead} its {tail}"), "{mode}");
        }
    }
}

#[test]
fn its_stays_possessive_before_nouns_and_modifiers() {
    for line in [
        "wow its name ",
        "hey its own ",
        "tbh its first ",
        "wow its music ",
        "wow its fabric ",
        "we love its fantastic view ",
        "the team lost its best player ",
        "they changed its chaotic ending ",
        "look at its fine print ",
        "the dog wagged its tiny tail ",
        "the bird broke its wing ",
        "the hen laid its eggs ",
        "a fox will rear its young ",
    ] {
        let mut f = Field::en();
        f.type_keys(line);
        assert_eq!(f.text(), line);
    }
}

#[test]
fn missing_spaces_are_put_in_and_one_backspace_takes_them_out() {
    for word in ["helloworld", "hellowrld"] {
        let mut f = Field::en();
        f.type_keys(word);
        assert!(f.e.strip().iter().any(|v| v == "hello world"));
        f.type_keys(" ");
        assert_eq!(f.text(), "hello world ");
        f.backspace();
        assert_eq!(f.text(), format!("{word} "));
    }
}

#[test]
fn automatic_mode_splits_english_words_run_together_as_english_mode_does() {
    // No language knows the run; Swedish's cheaper price for an unknown
    // spelling must not hold an English split back.
    for mode in ["en", "auto"] {
        for (keys, want) in [
            ("unfortunatelyfor ", "unfortunately for "),
            ("lendyou ", "lend you "),
            ("theelephant ", "the elephant "),
        ] {
            let mut f = Field::new(mode, TEXT);
            f.type_keys(keys);
            assert_eq!(f.text(), want, "{mode}");
        }
    }
}

/// Types `keys` on the key centres, each `_` a b tapped `low` key heights
/// below its centre (over the space bar; its lower edge is 0.5) and, with
/// `row_low`, every other bottom-row letter that low too; then a space.
fn type_low(f: &mut Field, keys: &str, low: f32, row_low: bool) -> String {
    for c in keys.chars() {
        let (key, dy) = match c {
            '_' => ('b', low),
            c if row_low && "zxcvbnm".contains(c) => (c, low),
            c => (c, 0.0),
        };
        let fx = f.e.tap(&key.to_string(), 0.0, dy);
        f.host(fx);
    }
    f.type_keys(" ");
    f.text()
}

#[test]
fn bottom_row_taps_low_over_the_space_bar_are_missed_spaces() {
    // Several in one word and one ending it (hex 05f2229f), in English and
    // automatic mode alike.
    for mode in ["en", "auto"] {
        for (keys, want) in [
            ("count_the", "count the "),
            ("the_cat_sat", "the cat sat "),
            ("talk_to_you_later", "talk to you later "),
            ("hello_", "hello "),
            ("dont_panic", "don't panic "),
            ("lovely_garden", "lovely garden "),
            ("please_cmoe", "please come "),
        ] {
            let mut f = Field::new(mode, TEXT);
            assert_eq!(type_low(&mut f, keys, 0.45, false), want, "{mode} {keys}");
        }
    }
    // On the key's centre, b is a letter.
    let mut f = Field::en();
    assert_eq!(type_low(&mut f, "the_cat_sat", 0.0, false), "thebcatbsat ");
}

#[test]
fn words_with_bottom_row_letters_typed_low_stay_one_word() {
    for mode in ["en", "auto"] {
        for w in [
            "subnet",
            "nonbinary",
            "webhook",
            "cabin",
            "become",
            "number",
        ] {
            let mut f = Field::new(mode, TEXT);
            assert_eq!(type_low(&mut f, w, 0.2, true), format!("{w} "), "{mode}");
        }
    }
}

#[test]
fn a_closing_mark_corrects_and_enter_never_does() {
    let mut f = Field::en();
    f.type_keys("teh,");
    assert_eq!(f.text(), "the,");
    let mut f = Field::en();
    f.type_keys("teh\n");
    assert_eq!(f.text(), "teh\n");
    // An abbreviation's period is not a fix.
    let mut f = Field::en();
    f.type_keys("etc.");
    assert_eq!(f.text(), "etc.");
}

#[test]
fn submitting_a_word_retires_undo_even_if_the_field_stays_open() {
    let mut f = Field::new(
        "en",
        EditorProfile {
            enter_action: EnterAction::Standard,
            ..TEXT
        },
    );
    f.type_keys("teh");
    let fx = f.e.key("Enter");
    assert!(fx.contains(&Effect::EditorAction));
    let undo = fx.iter().rev().find_map(|e| match e {
        Effect::Status { status } => Some(status.toolbar.can_undo),
        _ => None,
    });
    assert_eq!(undo, Some(false));
}

#[test]
fn search_address_url_and_password_fields_never_correct() {
    let search = EditorProfile {
        search: true,
        multiline: false,
        ..TEXT
    };
    let address = EditorProfile {
        kind: EditorKind::Address,
        multiline: false,
        ..TEXT
    };
    let url = EditorProfile {
        kind: EditorKind::Uri,
        ..TEXT
    };
    let password = EditorProfile {
        kind: EditorKind::Password,
        private: true,
        ..TEXT
    };
    for profile in [search, address] {
        let mut f = Field::new("en", profile);
        f.type_keys("teh");
        assert!(f.e.strip().len() > 1, "{:?} still suggests", profile.kind);
    }
    let custom_search = EditorProfile {
        enter_action: EnterAction::Custom,
        ..search
    };
    for profile in [search, custom_search, address, url, password] {
        let mut f = Field::new("en", profile);
        f.type_keys("teh its fine helloworld ");
        assert_eq!(f.text(), "teh its fine helloworld ", "{:?}", profile.kind);
    }
}

#[test]
fn mixed_swedish_and_english_stay_as_typed() {
    for line in [
        "jag har ett meeting idag ",
        "kan du skicka the link ",
        "jag bor i en liten stad ",
    ] {
        let mut f = Field::new("auto", TEXT);
        f.type_keys(line);
        assert_eq!(f.text(), line);
    }
    // Swedish mode reads no English; automatic mode waits for evidence.
    let mut f = Field::new("sv", TEXT);
    f.type_keys("its sjukhus ");
    assert!(!f.text().contains("it's") && f.text().ends_with("sjukhus "));
    let mut f = Field::new("auto", TEXT);
    f.type_keys("its ");
    assert_eq!(f.text(), "its ", "uncertain language stays literal");
    let mut f = Field::new("auto", TEXT);
    f.type_keys("please think its ");
    assert_eq!(f.text(), "please think it's ", "English context decides");
}

#[test]
fn your_word_rules_and_the_autocorrect_switch_rule() {
    let mut f = Field::en();
    rules(
        &mut f,
        &[VocabOp::Accept {
            word: "hyvel".into(),
        }],
    );
    // Typed on its keys: kept (the model alone would read another word);
    // a neighbouring key for one letter (b for v) is read as the word.
    f.type_keys("hyvel hybel ");
    assert_eq!(f.text(), "hyvel hyvel ");

    let mut f = Field::en();
    rules(
        &mut f,
        &[
            VocabOp::NeverCorrect { word: "its".into() },
            VocabOp::Suppress {
                word: "world".into(),
            },
            VocabOp::Suppress { word: "the".into() },
        ],
    );
    let fx = f.type_keys("teh");
    assert!(!f.e.strip().iter().any(|w| w.eq_ignore_ascii_case("the")));
    assert!(!format!("{fx:?}").contains("\"the\""), "{fx:?}");
    f.type_keys(" wow its fantastic helloworld ");
    assert!(!f.text().starts_with("the "));
    assert!(
        f.text().ends_with("wow its fantastic helloworld "),
        "{}",
        f.text()
    );
    assert!(
        !f.e.strip().iter().any(|w| w.eq_ignore_ascii_case("the")),
        "nor next"
    );

    let mut c = Config::default_config();
    c.language = "en".into();
    c.autocorrect = false;
    let mut f = Field::new("en", TEXT);
    let fx = f.e.s.set_config(c);
    f.e.pump(fx);
    f.type_keys("teh its fine ");
    assert_eq!(f.text(), "teh its fine ");
}

#[test]
fn caps_lock_corrects_in_capitals_and_backspace_restores_the_typo() {
    let mut f = Field::en();
    caps_lock(&mut f);
    f.type_keys("teh ");
    assert_eq!(f.text(), "THE ");
    f.backspace();
    assert_eq!(f.text(), "TEH ");
    f.type_keys("dont frien");
    assert!(f.e.strip().contains(&"FRIEND".into()), "{:?}", f.e.strip());
    let fx = f.e.pick("FRIEND");
    f.host(fx);
    assert_eq!(f.text(), "TEH DON'T FRIEND ");
}

#[test]
fn the_next_word_can_rescue_a_contraction_when_space_beat_the_worker() {
    for (first, next, expected) in [
        ("im ", "here ", "I'm here "),
        ("Im ", "back ", "I'm back "),
        ("im ", "busy ", "I'm busy "),
        ("youre ", "back ", "you're back "),
        ("theyll ", "see ", "they'll see "),
        ("Youve ", "been ", "You've been "),
        ("im ", "not,", "I'm not,"),
        ("im ", "goign ", "I'm going "),
        ("ive ", "been ", "I've been "),
        ("im ", "client ", "im client "),
        ("youre ", "client ", "youre client "),
        ("im ", "och ", "im och "),
        ("im ", "here\n", "im here\n"),
        ("hey its ", "chaotic ", "hey it's chaotic "),
        ("hey its ", "chaotic\n", "hey its chaotic\n"),
    ] {
        let mut f = Field::new("auto", TEXT);
        f.e.worker = false;
        if first.starts_with(char::is_uppercase) {
            f.e.key("shift");
        }
        f.type_keys(&first.to_lowercase());
        assert_eq!(f.text(), first);
        f.e.worker = true;
        f.type_keys(next);
        assert_eq!(f.text(), expected, "{first}{next}");
        if expected.contains('\'') {
            f.backspace();
            assert_eq!(f.text(), format!("{first}{next}"));
        }
    }
}

#[test]
fn a_contraction_left_literal_by_choice_stays_literal() {
    for op in [
        VocabOp::Accept { word: "im".into() },
        VocabOp::NeverCorrect { word: "im".into() },
        VocabOp::Suppress { word: "I'm".into() },
    ] {
        let mut f = Field::en();
        rules(&mut f, &[op]);
        f.type_keys("im here ");
        assert_eq!(f.text(), "im here ");
    }
    let mut f = Field::en();
    f.type_keys("im ");
    f.backspace();
    f.type_keys("im here ");
    assert_eq!(f.text(), "im im here ");
}

#[test]
fn rejecting_the_word_twice_still_allows_a_clear_phrase() {
    let mut f = Field::en();
    for _ in 0..2 {
        f.type_keys("im ");
        assert_eq!(f.text(), "I'm ");
        f.backspace();
        f.e.new_field();
        f.doc = Doc::default();
    }
    f.type_keys("im ");
    assert_eq!(f.text(), "im ");
    f.type_keys("going ");
    assert_eq!(f.text(), "I'm going ");
    f.backspace();
    f.type_keys("im going ");
    assert_eq!(f.text(), "im going im going ");
}
