//! Event-sequence tests for the session reducer. They drive the public API
//! the way the Java adapter does and assert on emitted effects.

use crate::action::Modifier;
use crate::config::Config;
use crate::effect::Effect;
use crate::layout::Bounds;
use crate::session::{EditorKind, EditorProfile, EnterAction, Session};
use crate::snapshot::snapshot;
use crate::text::Utf16;

use super::TEXT;
use super::typing_features::{commit, edits};

struct H {
    s: Session,
    t: u64,
    next_pid: i32,
    at: std::collections::HashMap<i32, (f32, f32)>,
}

impl H {
    fn new() -> H {
        H::with(Config::default_config(), TEXT)
    }

    fn with(cfg: Config, profile: EditorProfile) -> H {
        let mut s = super::sized(cfg, 1028, 2.5);
        super::open(&mut s, profile, "");
        H {
            s,
            t: 1000,
            next_pid: 0,
            at: Default::default(),
        }
    }

    /// Selection observation followed by the context read it may request.
    fn observe(
        &mut self,
        a: Utf16,
        b: Utf16,
        comp: Option<(Utf16, Utf16)>,
        before: Option<String>,
        after: Option<String>,
    ) -> Vec<Effect> {
        let mut fx = self.s.update_selection(a, b, comp);
        if fx.contains(&Effect::ReadContext) {
            fx.extend(self.s.provide_context(a, b, before, after));
        }
        fx
    }

    fn centre(&self, label: &str) -> (f32, f32) {
        super::centre(&self.s, label)
    }

    fn down(&mut self, label: &str) -> (i32, Vec<Effect>) {
        let (x, y) = self.centre(label);
        let pid = self.next_pid;
        self.next_pid += 1;
        self.t += 30;
        let g = self.s.bounds_generation();
        self.at.insert(pid, (x, y));
        (pid, self.s.pointer_down(pid, x, y, g, self.t))
    }

    /// Lifts where the finger went down (or last moved).
    fn up(&mut self, pid: i32) -> Vec<Effect> {
        self.t += 30;
        let (x, y) = self.at.get(&pid).copied().unwrap_or((0.0, 0.0));
        self.s.pointer_up(pid, x, y, self.t)
    }

    fn tap(&mut self, label: &str) -> Vec<Effect> {
        let (pid, mut fx) = self.down(label);
        fx.extend(self.up(pid));
        fx
    }

    fn fire_timers(&mut self, fx: &[Effect]) -> Vec<Effect> {
        let mut out = Vec::new();
        for e in fx {
            if let Effect::ScheduleTimer { token, delay_ms } = e {
                self.t += *delay_ms as u64;
                out.extend(self.s.timer(*token, self.t));
            }
        }
        out
    }
}

fn composing(t: &str) -> Effect {
    Effect::SetComposing { text: t.into() }
}

fn key(k: &str, meta: u32) -> Effect {
    Effect::Key {
        key: k.into(),
        meta,
    }
}

#[test]
fn letters_compose_and_space_commits() {
    let mut h = H::new();
    assert_eq!(edits(&h.tap("h")), vec![composing("h")]);
    assert_eq!(edits(&h.tap("e")), vec![composing("he")]);
    assert_eq!(edits(&h.tap("j")), vec![composing("hej")]);
    // Word and separator commit together, replacing the composing region.
    assert_eq!(edits(&h.tap("space")), vec![commit("hej ")]);
}

#[test]
fn backspace_edits_composition_then_deletes_graphemes() {
    let mut h = H::new();
    h.tap("a");
    h.tap("b");
    assert_eq!(edits(&h.tap("Backspace")), vec![composing("a")]);
    assert_eq!(edits(&h.tap("Backspace")), vec![commit("")]);
    // Now outside composition with editor-provided context ending in a flag.
    h.observe(
        Utf16(6),
        Utf16(6),
        None,
        Some("hej🇸🇪".into()),
        Some(String::new()),
    );
    assert_eq!(
        edits(&h.tap("Backspace")),
        vec![Effect::DeleteBefore { utf16: Utf16(4) }]
    );
    // No context from the editor: the key event.
    h.observe(Utf16(3), Utf16(3), None, None, None);
    assert_eq!(edits(&h.tap("Backspace")), vec![key("del", 0)]);
}

#[test]
fn emoji_keys_delete_in_the_app_and_only_the_header_edits_the_query() {
    let profile = EditorProfile {
        kind: EditorKind::from_code(8),
        private: true,
        ..TEXT
    };
    let mut h = H::with(Config::default(), profile);
    super::open(&mut h.s, profile, "cat👩🏽‍💻");
    let tap = h.tap("Backspace");
    assert!(tap.contains(&Effect::AppBackspace) && edits(&tap).is_empty());
    let id = snapshot(&h.s)
        .keys
        .into_iter()
        .find(|k| k.a11y == "Backspace, delete in app")
        .expect("app Backspace")
        .id;
    assert!(h.s.activate_key(id, h.t).contains(&Effect::AppBackspace));
    assert_eq!(
        edits(&h.s.toolbar_action("backspace", h.t)),
        vec![Effect::DeleteBefore {
            utf16: Utf16::of("👩🏽‍💻")
        }]
    );
    let (pid, down) = h.down("Backspace");
    h.t += 3000;
    let repeat = h.fire_timers(&down);
    assert!(repeat.contains(&Effect::AppBackspace) && edits(&repeat).is_empty());
    assert!(!h.up(pid).contains(&Effect::AppBackspace));
    let (pid, _) = h.down("Backspace");
    assert!(edits(&h.s.pointer_move(pid, 10.0, 0.0)).is_empty());
    assert!(edits(&h.up(pid)).is_empty());
    super::open(&mut h.s, profile, "");
    assert!(
        !h.s.toolbar_action("backspace", h.t)
            .contains(&Effect::AppBackspace)
    );
    assert!(h.tap("Backspace").contains(&Effect::AppBackspace));
    // The local preview and transcript editor keep their own Backspace.
    super::open(
        &mut h.s,
        EditorProfile {
            kind: EditorKind::Uri,
            ..profile
        },
        "cat",
    );
    assert_eq!(
        edits(&h.tap("Backspace")),
        vec![Effect::DeleteBefore { utf16: Utf16(1) }]
    );
}

#[test]
fn emoji_picker_backspace_ignores_the_app_keyboards_modifiers() {
    for modifier in ["Alt", "Control"] {
        let mut h = H::new();
        super::open(&mut h.s, TEXT, "keep ");
        h.s.toolbar_action("text-edit", h.t);
        h.tap(modifier);
        h.tap("Emoji");
        h.s.insert_text("🐈", crate::session::Origin::Emoji);
        assert_eq!(
            edits(&h.s.toolbar_action("backspace", h.t)),
            [Effect::DeleteBefore { utf16: Utf16(2) }],
            "{modifier} must not turn a picker tap into a delete-line or delete-word shortcut"
        );
    }
}

#[test]
fn enter_follows_the_field_even_while_composing_or_after_moving_the_cursor() {
    for (profile, expected) in [
        (
            EditorProfile {
                search: true,
                enter_action: EnterAction::Standard,
                ..TEXT
            },
            Effect::EditorAction,
        ),
        (
            EditorProfile {
                search: true,
                enter_action: EnterAction::Custom,
                ..TEXT
            },
            Effect::EditorAction,
        ),
        (
            EditorProfile {
                multiline: false,
                ..TEXT
            },
            key("enter", 0),
        ),
        (TEXT, commit("\n")),
    ] {
        let mut h = H::with(Config::default_config(), profile);
        let label = if profile.search && profile.enter_action == EnterAction::Standard {
            "Search"
        } else {
            "Enter"
        };
        h.tap("a");
        assert_eq!(
            edits(&h.tap(label)),
            [Effect::FinishComposing, expected.clone()]
        );
        h.observe(Utf16(0), Utf16(0), None, Some("".into()), Some("a".into()));
        assert_eq!(edits(&h.tap(label)), [expected]);
        h.tap("Shift");
        assert_eq!(edits(&h.tap("Enter")), [key("enter", 1)]);
    }
}

#[test]
fn raw_and_password_editors_never_compose() {
    let raw = EditorProfile {
        kind: EditorKind::Raw,
        multiline: false,
        enter_action: EnterAction::None,
        private: false,
        search: false,
    };
    let mut h = H::with(Config::default_config(), raw);
    assert_eq!(edits(&h.tap("l")), vec![commit("l")]);
    assert_eq!(edits(&h.tap("Backspace")), vec![key("del", 0)]);
    assert_eq!(edits(&h.tap("Enter")), vec![key("enter", 0)]);
    let password = EditorProfile {
        kind: EditorKind::Password,
        multiline: false,
        enter_action: EnterAction::Standard,
        private: true,
        ..TEXT
    };
    let mut h = H::with(Config::default_config(), password);
    assert_eq!(edits(&h.tap("a")), vec![commit("a")]);
    assert_eq!(edits(&h.tap("Enter")), vec![Effect::EditorAction]);
}

#[test]
fn shift_one_shot_and_double_tap_lock() {
    let mut h = H::new();
    h.tap("Shift");
    assert_eq!(h.s.modifier_state(Modifier::Shift), 1);
    assert_eq!(edits(&h.tap("A")), vec![composing("A")]);
    assert_eq!(h.s.modifier_state(Modifier::Shift), 0, "one-shot consumed");
    h.tap("Shift");
    h.tap("Shift");
    assert_eq!(h.s.modifier_state(Modifier::Shift), 2, "double tap locks");
    h.tap("B");
    h.tap("C");
    assert_eq!(h.s.modifier_state(Modifier::Shift), 2);
    h.tap("Shift");
    assert_eq!(h.s.modifier_state(Modifier::Shift), 0);
}

#[test]
fn held_shift_applies_while_held_only() {
    let mut h = H::new();
    let (shift, fx) = h.down("Shift");
    assert!(
        fx.contains(&Effect::Redraw { layout: true }),
        "labels refresh while held"
    );
    assert!(snapshot(&h.s).keys.iter().any(|k| k.label == "A"));
    assert_eq!(edits(&h.tap("A")), vec![composing("A")]);
    assert_eq!(edits(&h.tap("B")), vec![composing("AB")]);
    h.up(shift);
    assert_eq!(
        h.s.modifier_state(Modifier::Shift),
        0,
        "used while held: no one-shot"
    );
    assert_eq!(edits(&h.tap("c")), vec![composing("ABc")]);
}

#[test]
fn ctrl_letter_sends_chord_for_terminals() {
    let mut h = H::new();
    h.s.toolbar_action("text-edit", h.t);
    h.tap("Control");
    h.tap("abc");
    assert_eq!(
        edits(&h.tap("c")),
        vec![key("char:c", Modifier::Ctrl.bit())]
    );
    assert_eq!(h.s.modifier_state(Modifier::Ctrl), 0);
}

#[test]
fn cancel_releases_everything_without_typing() {
    let mut h = H::new();
    let (_space, fx) = h.down("space");
    h.fire_timers(&fx);
    let (_shift, _) = h.down("Shift");
    let fx = h.s.cancel_all();
    assert!(edits(&fx).is_empty());
    assert_eq!(snapshot(&h.s).layer, "base");
    assert_eq!(h.s.modifier_state(Modifier::Shift), 0);
    assert_eq!(h.s.pending_timers(), 0);
    assert_eq!(h.s.pressed_keys().count(), 0);
}

#[test]
fn resize_mid_gesture_cancels_and_drops_stale_touches() {
    let mut h = H::new();
    let (pid, _) = h.down("a");
    let old_gen = h.s.bounds_generation();
    let fx = h.s.set_bounds(Bounds {
        width_px: 2000,
        height_px: 600,
        density: 2.5,
    });
    assert!(fx.contains(&Effect::Redraw { layout: true }));
    assert!(
        edits(&h.up(pid)).is_empty(),
        "cancelled key must not commit after resize"
    );
    assert!(h.s.pointer_down(1, 10.0, 10.0, old_gen, 5000).is_empty());
    assert_eq!(h.s.stats.dropped_touches, 1);
    assert!(snapshot(&h.s).split);
}

#[test]
fn external_cursor_move_finishes_composition() {
    let mut h = H::new();
    h.tap("a");
    h.tap("b");
    // Acknowledgement of our own edits: stays composing.
    assert!(
        h.observe(
            Utf16(1),
            Utf16(1),
            Some((Utf16(0), Utf16(1))),
            Some("a".into()),
            None
        )
        .is_empty()
    );
    assert!(
        h.observe(
            Utf16(2),
            Utf16(2),
            Some((Utf16(0), Utf16(2))),
            Some("ab".into()),
            None
        )
        .is_empty()
    );
    // User taps elsewhere in the field.
    let fx = h.observe(
        Utf16(0),
        Utf16(0),
        Some((Utf16(0), Utf16(2))),
        Some(String::new()),
        None,
    );
    assert_eq!(edits(&fx), vec![Effect::FinishComposing]);
    assert_eq!(h.s.stats.external_selection_changes, 1);
    // Next letter starts a fresh composition.
    assert_eq!(edits(&h.tap("c")), vec![composing("c")]);
}

/// Shift then Space right after moving the cursor into a word selects the
/// word (UTF-16 offsets past an emoji); anything else is an ordinary space.
#[test]
fn shift_space_selects_the_word_only_right_after_a_cursor_move() {
    let moved = || {
        let mut h = H::new();
        h.observe(
            Utf16(10),
            Utf16(10),
            None,
            Some("🙂 snake_c".into()),
            Some("ase next".into()),
        );
        h
    };
    let word = Effect::SetSelection {
        start: Utf16(3),
        end: Utf16(13),
    };
    let mut h = moved();
    h.tap("Shift");
    assert_eq!(edits(&h.tap("space")), vec![word.clone()]);
    assert_eq!(h.s.modifier_state(Modifier::Shift), 0, "one-shot consumed");
    assert!(h.s.update_selection(Utf16(3), Utf16(13), None).is_empty());
    assert_eq!(edits(&h.tap("space")), vec![commit(" ")]);

    // Typing first, a held or locked Shift: an ordinary space.
    let mut h = moved();
    h.tap("a");
    h.tap("Shift");
    assert_eq!(edits(&h.tap("space")), vec![commit("a ")]);
    let mut h = moved();
    let (shift, _) = h.down("Shift");
    assert_eq!(edits(&h.tap("space")), vec![commit(" ")]);
    h.up(shift);
    let mut h = moved();
    h.tap("Shift");
    h.tap("Shift");
    assert_eq!(edits(&h.tap("space")), vec![commit(" ")]);

    // No word at the cursor: a notice, nothing typed.
    let mut h = H::new();
    h.observe(
        Utf16(4),
        Utf16(4),
        None,
        Some("... ".into()),
        Some("!".into()),
    );
    h.tap("Shift");
    let fx = h.tap("space");
    assert!(edits(&fx).is_empty());
    assert!(fx.iter().any(|e| matches!(e, Effect::Notice { .. })));
}

#[test]
fn accessibility_activation_uses_the_same_action_path() {
    let mut h = H::new();
    let snap = snapshot(&h.s);
    let shift = snap
        .keys
        .iter()
        .find(|k| k.a11y.starts_with("Shift"))
        .unwrap()
        .id;
    let a = snap.keys.iter().find(|k| k.label == "a").unwrap().id;
    h.s.activate_key(shift, 10);
    assert!(snapshot(&h.s).keys.iter().any(|k| k.a11y == "Shift, on"));
    assert_eq!(edits(&h.s.activate_key(a, 20)), vec![composing("A")]);
}

#[test]
fn config_reload_resets_layers_and_keeps_typing_working() {
    let mut h = H::new();
    h.tap("?123");
    assert_eq!(snapshot(&h.s).layer, "sym");
    let mut cfg = Config::default_config();
    cfg.number_row = false;
    h.s.set_config(cfg);
    assert_eq!(snapshot(&h.s).layer, "base");
    assert_eq!(edits(&h.tap("q")), vec![composing("q")]);
}

#[test]
fn gif_tool_requires_consent_and_an_ordinary_non_private_field() {
    let opens = |fx: &[Effect]| {
        fx.iter()
            .any(|e| matches!(e, Effect::ShowPanel {panel, ..} if panel == "gif"))
    };
    let visible = |fx: &[Effect]| {
        fx.iter()
            .any(|e| matches!(e, Effect::Status {status} if status.toolbar.gifs))
    };
    let mut h = H::new();
    assert!(!opens(&h.s.toolbar_action("gif", h.t)));
    let mut cfg = Config::default_config();
    cfg.gif_search = true;
    assert!(visible(&h.s.set_config(cfg)));
    h.tap("h");
    let fx = h.s.toolbar_action("gif", h.t);
    assert!(opens(&fx));
    assert_eq!(edits(&fx), vec![Effect::FinishComposing]);
    assert!(!visible(&h.s.toolbar_action("private", h.t)));
    assert!(!opens(&h.s.toolbar_action("gif", h.t)));
    assert!(
        h.s.insert_text("link", crate::session::Origin::Gif)
            .is_empty()
    );
    h.s.toolbar_action("private", h.t);
    for field in [
        EditorProfile {
            private: true,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Password,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Raw,
            ..TEXT
        },
        EditorProfile {
            kind: EditorKind::Number,
            ..TEXT
        },
    ] {
        assert!(!visible(&super::open(&mut h.s, field, "")));
        assert!(!opens(&h.s.toolbar_action("gif", h.t)));
    }
}
