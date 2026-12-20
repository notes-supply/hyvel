//! The session as the host drives it, on the shipped typing models: the
//! editing pipeline (auto-correct, its undo, code protection), learning and
//! privacy and voice consent. Also the shared `H`
//! harness for the other session tests.

use crate::config::Config;
use crate::effect::Effect;
use crate::session::{EditorKind, EditorProfile, EnterAction, Origin, Session, VoiceOutcome};
use crate::text::Utf16;

use super::TEXT;

pub(super) use super::contextual::E as H;

impl H {
    pub(super) fn cfg(f: impl FnOnce(&mut Config)) -> H {
        let mut c = Config::default_config();
        f(&mut c);
        H::with(c, TEXT)
    }

    pub(super) fn type_word(&mut self, w: &str) -> Vec<Effect> {
        self.type_text(w)
    }

    pub(crate) fn key_toolbar(&mut self, name: &str) -> Vec<Effect> {
        self.t += 50;
        let fx = self.s.toolbar_action(name, self.t);
        self.pump(fx)
    }
}

pub(crate) fn edits(fx: &[Effect]) -> Vec<Effect> {
    fx.iter().filter(|e| e.is_edit()).cloned().collect()
}

pub(crate) fn commit(t: &str) -> Effect {
    Effect::CommitText { text: t.into() }
}

/// Guarded removal (undo, redo, correction revert): the host verifies the
/// editor still shows `expect` before replacing it.
pub(crate) fn rb(expect: &str, text: &str) -> Effect {
    Effect::ReplaceBefore {
        expect: expect.into(),
        text: text.into(),
    }
}

fn voice_ticket(fx: &[Effect]) -> u64 {
    fx.iter()
        .find_map(|e| match e {
            Effect::VoiceRecord { ticket, .. } => Some(*ticket),
            _ => None,
        })
        .expect("voice started")
}

/// Restart the field as an editor that reports nothing of its text.
fn no_context(h: &mut H, cursor: u32) {
    h.s.finish_input();
    h.s.start_input(TEXT, Utf16(cursor), Utf16(cursor), None, None, false);
}

/// Type `c` from the symbols layer and return to letters.
fn sym(h: &mut H, c: &str) {
    h.key("?123");
    h.key(c);
    h.key("ABC");
}

fn new_field(h: &mut H) -> Vec<Effect> {
    h.s.finish_input();
    super::open(&mut h.s, TEXT, "")
}

#[test]
fn a_correction_is_undone_by_backspace_once_and_the_word_kept_becomes_yours() {
    let mut h = H::new();
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), vec![commit("the ")]);
    // Backspace right after restores exactly what was typed.
    assert_eq!(edits(&h.key("Backspace")), vec![rb("the ", "teh ")]);
    assert!(
        !h.p.personal.is_known("teh"),
        "the revert alone teaches nothing"
    );
    // Not corrected again in this field; the next word ending after it
    // keeps it, and it is yours in the next field too.
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), vec![commit("teh ")]);
    assert!(h.p.personal.is_known("teh"));
    new_field(&mut h);
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), vec![commit("teh ")]);
}

#[test]
fn autocorrect_never_waits_for_a_slow_worker() {
    let mut h = H::new();
    h.worker = false; // results not delivered yet
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), vec![commit("teh ")]);
}

/// Code is not prose: a word right after `/`, `@` or a URL is neither
/// corrected nor learned, also when the app hides the text before it.
#[test]
fn code_fragments_are_neither_corrected_nor_learned() {
    let mut h = H::new();
    h.type_word("npm");
    assert_eq!(edits(&h.key("space")), vec![commit("npm ")]);
    h.s.insert_text("(", Origin::Typing);
    h.type_word("teh");
    assert_eq!(
        edits(&h.key("space")),
        vec![commit("the ")],
        "prose still corrects"
    );
    for _ in 0..3 {
        h.s.insert_text("https://example.se/", Origin::Typing);
        h.type_word("hyvel");
        assert_eq!(edits(&h.key("space")), vec![commit("hyvel ")]);
        h.type_word("hyvel");
        sym(&mut h, "@");
        h.key("space");
    }
    assert!(
        !h.p.personal.is_known("hyvel"),
        "a URL or address part was learned"
    );
    // Unknown text before the cursor: a "/" typed there still protects.
    let mut h = H::new();
    no_context(&mut h, 12);
    sym(&mut h, "/");
    h.type_word("cta");
    assert_eq!(edits(&h.key("space")), vec![commit("cta ")]);
    // At the field's start nothing can precede the word.
    no_context(&mut h, 0);
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), vec![commit("the ")]);
}

#[test]
fn undo_and_redo_touch_only_text_the_editor_still_shows() {
    let mut h = H::new();
    h.type_word("hej");
    h.key("space");
    h.key_toolbar("text-edit");
    assert_eq!(edits(&h.key("Undo")), vec![rb("hej ", "")]);
    assert_eq!(edits(&h.key("Redo")), vec![commit("hej ")]);
    // The app replaced "hej " with "abc ", cursor unchanged: undo is
    // guarded, and the host's rejection drops the history.
    assert!(h.s.update_selection(Utf16(4), Utf16(4), None).is_empty());
    assert_eq!(edits(&h.key("Undo")), vec![rb("hej ", "")]);
    assert!(h.s.guarded_edit_rejected().contains(&Effect::ReadContext));
    assert!(matches!(edits(&h.key("Redo"))[0], Effect::Key { .. }));

    // The app moved the text: no keyboard history, the app's own undo.
    let mut h = H::new();
    h.type_word("hej");
    h.key("space");
    assert!(
        h.s.update_selection(Utf16(1), Utf16(1), None)
            .contains(&Effect::ReadContext)
    );
    h.s.provide_context(Utf16(1), Utf16(1), Some("h".into()), Some("ej ".into()));
    h.key_toolbar("text-edit");
    assert!(matches!(edits(&h.key("Undo"))[0], Effect::Key { .. }));
}

#[test]
fn backspaces_group_into_one_undo_step() {
    let mut h = H::new();
    h.s.update_selection(Utf16(3), Utf16(3), None);
    h.s.provide_context(Utf16(3), Utf16(3), Some("abc".into()), Some(String::new()));
    h.key("Backspace");
    h.key("Backspace");
    h.key_toolbar("text-edit");
    assert_eq!(edits(&h.key("Undo")), vec![commit("abc")]);
}

#[test]
fn a_pick_commits_with_a_space_and_undo_restores_the_typed_text() {
    let mut h = H::new();
    h.type_word("frie");
    let items = &h.last;
    assert_eq!((items[0].text.as_str(), items[0].kind), ("frie", "typed"));
    let picked = items[1].text.clone();
    assert_eq!(
        edits(&h.s.pick_candidate(1)),
        vec![commit(&format!("{picked} "))]
    );
    h.key_toolbar("text-edit");
    assert_eq!(
        edits(&h.key("Undo")),
        vec![rb(&format!("{picked} "), "frie")]
    );
    // A new field never shows the previous field's words.
    let fx = new_field(&mut h);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Candidates { items, .. } if items.is_empty()))
    );
}

#[test]
fn pasted_and_panel_text_keeps_every_character_and_undoes_in_one_step() {
    let mut h = H::new();
    let literal = "å 🧑🏽‍💻 e\u{301}\n";
    assert_eq!(
        edits(&h.s.insert_text(literal, Origin::Clipboard)),
        [commit(literal)]
    );
    assert!(
        h.s.take_vocab_ops().is_empty(),
        "pasted text teaches nothing"
    );
    assert_eq!(edits(&h.key_toolbar("undo")), [rb(literal, "")]);
    // An emoji finishes the word being typed first.
    h.type_word("hej");
    let fx = h.s.insert_text("🇸🇪", Origin::Emoji);
    assert_eq!(edits(&fx), vec![Effect::FinishComposing, commit("🇸🇪")]);
}

#[test]
fn words_are_learned_by_repetition_but_never_from_undo_revision_or_private_typing() {
    let mut h = H::cfg(|c| c.language = "en".into());
    for _ in 0..3 {
        h.type_word("quxzword");
        h.key("space");
        h.key_toolbar("undo");
    }
    assert!(
        !h.p.personal.pending.contains_key("quxzword"),
        "undone words count for nothing"
    );
    for _ in 0..2 {
        h.type_word("quxzword");
        h.key("space");
    }
    let state = h.p.personal.word_state("quxzword");
    assert!(state.learned && !state.saved && state.observations == 2);
    assert!(
        !h.p.personal.is_known("quxzword"),
        "familiarity does not protect spelling"
    );
    // Reopening and changing the same word is a revision, not another use.
    let fx = h.s.start_input(
        TEXT,
        Utf16(8),
        Utf16(8),
        Some("quxzword".into()),
        Some(String::new()),
        false,
    );
    h.pump(fx);
    h.key("Backspace");
    h.key("d");
    h.key("space");
    assert_eq!(h.p.personal.word_state("quxzword").observations, 2);

    let incognito = EditorProfile {
        private: true,
        ..TEXT
    };
    let mut h = H::with(Config::default_config(), incognito);
    for _ in 0..3 {
        h.type_word("sekret");
        h.key("space");
    }
    h.type_word("sekret");
    let fx = h.s.pick_candidate(0);
    h.pump(fx);
    let mut g = H::new();
    g.key_toolbar("private");
    for _ in 0..3 {
        g.type_word("sekret");
        g.key("space");
    }
    for p in [&h.p, &g.p] {
        assert!(p.personal.accepted.is_empty() && p.personal.pending.is_empty());
    }
}

#[test]
fn passwords_are_never_read_and_private_mode_survives_a_session_reset() {
    let pw = EditorProfile {
        kind: EditorKind::Password,
        multiline: false,
        enter_action: EnterAction::Standard,
        private: true,
        search: false,
    };
    let mut h = H::with(Config::default_config(), pw);
    assert!(
        !h.s.update_selection(Utf16(3), Utf16(3), None)
            .contains(&Effect::ReadContext)
    );

    let mut h = H::new();
    h.key_toolbar("private");
    let mut s = h.s.reset_from();
    let start = |s: &mut Session| super::open(s, TEXT, "");
    // The host re-reports its editor after the reset: still private.
    start(&mut s);
    assert!(s.is_private(), "a reset must not end private mode");
    start(&mut s);
    assert!(!s.is_private(), "the next real field change ends it");
}

#[test]
fn voice_needs_consent_and_never_records_in_private_or_after_hiding() {
    let mut h = H::new();
    let fx = h.key_toolbar("voice");
    assert!(fx.contains(&Effect::OpenSettings {
        page: "voice".into()
    }));

    let mut h = H::cfg(|c| *c = c.with_voice_consent(true));
    let ticket = voice_ticket(&h.key_toolbar("voice"));
    assert!(h.s.window_hidden().contains(&Effect::VoicePause { ticket }));
    assert!(
        h.key_toolbar("private")
            .contains(&Effect::VoiceCancel { ticket })
    );
    assert!(h.s.voice_snapshot().is_none());
    assert!(
        !h.key_toolbar("voice")
            .iter()
            .any(|e| matches!(e, Effect::VoiceRecord { .. }))
    );

    // Turning voice off mid-recording releases the mic and drops the result.
    let mut h = H::cfg(|c| *c = c.with_voice_consent(true));
    let ticket = voice_ticket(&h.key_toolbar("voice"));
    assert!(
        h.s.set_config(Config::default_config())
            .contains(&Effect::VoiceCancel { ticket })
    );
    assert!(h.s.voice_result(ticket, VoiceOutcome::Limit).is_empty());
}

#[test]
fn shortcuts_type_the_operator_as_one_literal_key() {
    let mut h = H::cfg(|c| {
        c.arrangement = "workman".into();
        c.shortcuts.insert("sym:@".into(), "=>".into());
    });
    h.key("?123");
    assert!(h.key("=>").contains(&commit("=>")));
}

#[test]
fn language_hints_are_valid_for_the_selected_speech_model() {
    let mut c = Config::default();
    c.voice.engine = "cloud".into();
    c.voice.languages = "jw".into();
    assert!(
        c.voice.problem().is_some(),
        "Whisper's Javanese token is local"
    );
    let cloud = crate::config::Voice::languages_for("cloud");
    assert_eq!(cloud.len(), 22);
    for hint in cloud {
        c.voice.languages = (*hint).into();
        assert!(Config::parse(&c.to_json()).is_ok(), "{hint}");
    }
    for engine in ["tiny", "whisper", "whistle"] {
        c.voice.engine = engine.into();
        let hints = crate::config::Voice::languages_for(engine);
        assert_eq!(hints.len(), if engine == "whistle" { 8 } else { 101 });
        for hint in hints {
            c.voice.languages = (*hint).into();
            assert!(Config::parse(&c.to_json()).is_ok(), "{engine} {hint}");
        }
        let accepted = c.clone().with_voice_consent(true);
        assert!(crate::voice_api::url(&accepted.voice, false).is_err());
    }
    for hint in ["ja", "zh", "ko", "el", "en_sv", "sv", "hu"] {
        c.voice.engine = "whistle".into();
        c.voice.languages = hint.into();
        assert!(c.voice.problem().is_some(), "{hint}");
        c.voice.engine = "tiny".into();
        assert!(c.voice.problem().is_none(), "{hint}");
    }
}

#[test]
fn imported_whisper_weights_keep_their_own_language_and_consent() {
    let digest = "ae".repeat(32);
    let mut c = Config::default();
    c.voice.engine = format!("local-base.en-59721011-{digest}");
    c = c.with_voice_consent(true);
    let saved = Config::parse(&c.to_json()).unwrap();
    assert_eq!(saved.voice.engine, c.voice.engine);
    assert!(saved.voice.enabled);
    assert_eq!(saved.voice.consent_version, 0);
    assert!(crate::voice_api::url(&saved.voice, false).is_err());
    c.voice.languages = "zh".into();
    assert!(c.voice.problem().is_some());
    c.voice.engine = format!("local-base-59707625-{digest}");
    assert!(c.voice.problem().is_none());
    assert!(crate::voice_api::url(&c.voice, false).is_err());
    for bad in [
        "../tiny-1",
        "tiny-0",
        "small-001",
        "medium-12",
        "base-536870913",
        "tiny.en-2-extra",
    ] {
        c.voice.engine = format!("local-{bad}-{digest}");
        assert!(c.voice.problem().is_some(), "{bad}");
    }
}

#[test]
fn choosing_offline_is_not_cloud_consent_and_drafts_never_change_engine() {
    let mut local = Config::default();
    local.voice.engine = "tiny".into();
    local = local.with_voice_consent(true);
    assert!(crate::voice_api::url(&local.voice, false).is_err());
    let mut cloud = local.clone();
    cloud.voice.engine = "cloud".into();
    assert!(Config::parse(&cloud.to_json()).is_err());
    let mut h = H::cfg(|c| *c = local);
    let ticket = voice_ticket(&h.key_toolbar("voice"));
    assert!(
        h.s.set_config(cloud.with_voice_consent(true))
            .contains(&Effect::VoiceCancel { ticket })
    );
    assert!(h.s.voice_result(ticket, VoiceOutcome::Limit).is_empty());
}
