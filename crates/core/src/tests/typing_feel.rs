//! The typing experience ported from hex (docs/design.md, "The typing
//! experience"): haptics, where spaces go, the delete slide and held delete,
//! the space-bar cursor, slides from ?123 and Shift, and the field's mark on
//! the comma key. Fingers go through the host's motion path at explicit
//! times, on the default layout at density 2.5 (1 dp = 2.5 px).

use super::TEXT;
use super::typing_features::{H, commit, edits, rb};
use crate::config::{Config, Vibration};
use crate::dataset::{MotionAction, RawSample};
use crate::effect::{Effect, HapticKind};
use crate::snapshot::snapshot;
use crate::text::Utf16;

const DP: f32 = 2.5;

/// One motion event for finger `id` at (`x`, `y`) at `t` ms; the effects as
/// the host applies them (suggestion results delivered).
fn ev(h: &mut H, action: MotionAction, id: i32, (x, y): (f32, f32), t: u64) -> Vec<Effect> {
    let sample = RawSample {
        x,
        y,
        ..Default::default()
    };
    let m = super::motion(&h.s, action, id, vec![sample], t, 1);
    let fx = h.s.motion(&m);
    h.pump(fx)
}

fn haptics(fx: &[Effect]) -> Vec<HapticKind> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Haptic { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect()
}

// ---- haptics -------------------------------------------------------------

#[test]
fn a_key_clicks_as_it_goes_down_and_ticks_when_lifted_after_200_ms() {
    let mut h = H::new();
    let a = super::centre(&h.s, "a");
    assert_eq!(
        haptics(&ev(&mut h, MotionAction::Down, 0, a, 10_000)),
        [HapticKind::Press]
    );
    assert!(haptics(&ev(&mut h, MotionAction::Up, 0, a, 10_190)).is_empty());
    ev(&mut h, MotionAction::Down, 0, a, 11_000);
    assert_eq!(
        haptics(&ev(&mut h, MotionAction::Up, 0, a, 11_200)),
        [HapticKind::Release]
    );
}

#[test]
fn the_vibration_style_reaches_every_haptic_and_unknown_styles_fall_back() {
    let mut h = H::cfg(|c| c.vibration_style = Vibration::Phone);
    let a = super::centre(&h.s, "a");
    let fx = ev(&mut h, MotionAction::Down, 0, a, 10_000);
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::Haptic {
                style: Vibration::Phone,
                strength: 25,
                ..
            }
        )),
        "{fx:?}"
    );
    let c = Config::parse(r#"{"vibration_style":"buzz"}"#).unwrap();
    assert_eq!(c.vibration_style, Vibration::Hyvel);
    let mut h = H::cfg(|c| {
        c.release_tick = false;
        c.gesture_ticks = false;
        c.cursor_speed = 200;
    });
    ev(&mut h, MotionAction::Down, 0, a, 11_000);
    assert!(haptics(&ev(&mut h, MotionAction::Up, 0, a, 11_220)).is_empty());
    let (x, y) = super::centre(&h.s, "space");
    ev(&mut h, MotionAction::Down, 0, (x, y), 12_000);
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 30.0 * DP, y), 12_300);
    assert_eq!(moves(&fx), "LLL");
    assert!(haptics(&fx).is_empty());
}

// ---- where spaces go -----------------------------------------------------

fn tap(h: &mut H, label: &str, t: u64) -> Vec<Effect> {
    let at = super::centre(&h.s, label);
    let mut fx = ev(h, MotionAction::Down, 0, at, t);
    fx.extend(ev(h, MotionAction::Up, 0, at, t + 40));
    fx
}

#[test]
fn two_spaces_within_950_ms_after_a_word_become_a_period() {
    let mut h = H::new();
    h.type_word("hello");
    tap(&mut h, "space", 100_000);
    assert_eq!(edits(&tap(&mut h, "space", 100_900)), [rb(" ", ". ")]);
    // A third space is a space.
    assert_eq!(edits(&tap(&mut h, "space", 101_200)), [commit(" ")]);
    // Too slow, or after a mark: two spaces.
    h.type_word("so");
    tap(&mut h, "space", 110_000);
    assert_eq!(edits(&tap(&mut h, "space", 111_000)), [commit(" ")]);
    h.key(",");
    tap(&mut h, "space", 120_000);
    assert_eq!(edits(&tap(&mut h, "space", 120_300)), [commit(" ")]);
    // Undo puts the space back.
    h.type_word("ok");
    tap(&mut h, "space", 130_000);
    tap(&mut h, "space", 130_300);
    h.key_toolbar("text-edit");
    assert_eq!(edits(&h.key("Undo")), [rb(". ", " ")]);
}

#[test]
fn a_clause_mark_after_a_picked_word_or_a_correction_takes_its_space() {
    let mut h = H::new();
    h.type_word("teh");
    assert_eq!(edits(&h.key("space")), [commit("the ")]);
    assert_eq!(edits(&h.key(",")), [rb(" ", ",")]);
    h.type_word("frie");
    let picked = edits(&h.s.pick_candidate(1));
    assert!(matches!(&picked[..], [Effect::CommitText { text }] if text.ends_with(' ')));
    assert_eq!(edits(&h.key(".")), [rb(" ", ".")]);
    // A word typed and spaced by hand keeps its space.
    h.type_word("and");
    h.key("space");
    assert_eq!(edits(&h.key(",")), [commit(",")]);
}

// ---- the space bar's cursor ----------------------------------------------

/// The cursor keys an effect list sends, in order ("L"/"R").
fn moves(fx: &[Effect]) -> String {
    fx.iter()
        .filter_map(|e| match e {
            Effect::Key { key, .. } if key == "left" => Some('L'),
            Effect::Key { key, .. } if key == "right" => Some('R'),
            _ => None,
        })
        .collect()
}

fn texts(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::CommitText { text } | Effect::SetComposing { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn drag_from_either_split_space_bar_moves_the_cursor_without_typing() {
    let mut h = H::new();
    h.s.set_bounds(crate::layout::Bounds {
        width_px: 1802,
        height_px: 640,
        density: DP,
    });
    let mut bars = 0;
    for k in snapshot(&h.s)
        .keys
        .into_iter()
        .filter(|k| k.a11y.starts_with("Space"))
    {
        let (x, y) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
        let t = 1000 + bars * 500;
        let mut fx = ev(&mut h, MotionAction::Down, 0, (x, y), t);
        let end = (x - 30.0 * DP, y);
        fx.extend(ev(&mut h, MotionAction::Move, 0, end, t + 200));
        fx.extend(ev(&mut h, MotionAction::Up, 0, end, t + 250));
        assert_eq!(moves(&fx), "LL");
        assert!(texts(&fx).is_empty());
        bars += 1;
    }
    assert_eq!(bars, 2);
}

#[test]
fn dragging_space_moves_the_cursor_a_character_per_12_6_dp_after_17_dp() {
    let mut h = H::new();
    let (x, y) = super::centre(&h.s, "space");
    let mut all = ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    // Not within the first 180 ms, however far.
    all.extend(ev(&mut h, MotionAction::Move, 0, (x - 30.0 * DP, y), 1100));
    assert_eq!(moves(&all), "");
    // Then 30 dp: one character at 17 dp, one more at 29.6 dp.
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 30.0 * DP, y), 1200);
    assert_eq!(
        (moves(&fx).as_str(), haptics(&fx).as_slice()),
        ("LL", &[HapticKind::Tick][..])
    );
    all.extend(fx);
    all.extend(ev(&mut h, MotionAction::Move, 0, (x - 31.0 * DP, y), 1250));
    assert_eq!(moves(&all), "LL", "the same step: nothing");
    // Back past the press to one right of it; vertical drift is ignored.
    all.extend(ev(
        &mut h,
        MotionAction::Move,
        0,
        (x + 20.0 * DP, y + 15.0 * DP),
        1300,
    ));
    assert_eq!(moves(&all), "LLRRR");
    let up = ev(&mut h, MotionAction::Up, 0, (x + 20.0 * DP, y), 1400);
    assert_eq!(moves(&up), "", "lifted where the finger is: no extra move");
    all.extend(up);
    assert!(texts(&all).is_empty(), "a drag never types: {all:?}");
}

#[test]
fn a_space_lifted_within_180_ms_is_a_space_however_far_it_drifted() {
    let mut h = H::new();
    let (x, y) = super::centre(&h.s, "space");
    let mut fx = ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    fx.extend(ev(&mut h, MotionAction::Move, 0, (x + 50.0 * DP, y), 1100));
    fx.extend(ev(&mut h, MotionAction::Up, 0, (x + 50.0 * DP, y), 1170));
    assert_eq!(
        (moves(&fx).as_str(), texts(&fx)),
        ("", vec![" ".to_string()])
    );
    // Lifted later where no move event came: the lift's position counts.
    ev(&mut h, MotionAction::Down, 0, (x, y), 2000);
    let fx = ev(&mut h, MotionAction::Up, 0, (x + 40.0 * DP, y), 2300);
    assert_eq!(moves(&fx), "RR");
    assert!(texts(&fx).is_empty(), "no stray space");
}

#[test]
fn held_still_space_types_one_space_and_a_cancelled_drag_none() {
    let mut h = H::new();
    let (x, y) = super::centre(&h.s, "space");
    ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    assert_eq!(texts(&ev(&mut h, MotionAction::Up, 0, (x, y), 3000)), [" "]);
    // Cancelled, or the field changed, during a drag: nothing typed.
    for cancel in [true, false] {
        let mut h = H::new();
        let (x, y) = super::centre(&h.s, "space");
        ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
        ev(&mut h, MotionAction::Move, 0, (x + 20.0 * DP, y), 1200);
        if cancel {
            assert!(edits(&h.s.cancel_all()).is_empty());
        } else {
            super::open(&mut h.s, TEXT, "");
        }
        let fx = ev(&mut h, MotionAction::Up, 0, (x + 20.0 * DP, y), 1300);
        assert!(edits(&fx).is_empty(), "cancel {cancel}: {fx:?}");
    }
}

#[test]
fn a_drag_settles_the_word_being_typed_first_and_a_second_finger_types_its_key() {
    let mut h = H::new();
    h.type_word("ab");
    let (x, y) = super::centre(&h.s, "space");
    ev(&mut h, MotionAction::Down, 0, (x, y), 10_000);
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 20.0 * DP, y), 10_200);
    let finish = fx.iter().position(|e| matches!(e, Effect::FinishComposing));
    let left = fx
        .iter()
        .position(|e| matches!(e, Effect::Key { key, .. } if key == "left"));
    assert!(
        matches!((finish, left), (Some(f), Some(l)) if f < l),
        "{fx:?}"
    );
    // A second finger during the drag types its key; the drag stays silent.
    let k = super::centre(&h.s, "k");
    assert!(texts(&ev(&mut h, MotionAction::PointerDown, 1, k, 10_300)).is_empty());
    assert_eq!(
        texts(&ev(&mut h, MotionAction::PointerUp, 1, k, 10_350)),
        ["k"]
    );
    assert!(texts(&ev(&mut h, MotionAction::Up, 0, (x - 20.0 * DP, y), 10_400)).is_empty());
    // Before a drag, a second finger rolls the space over (typed first).
    ev(&mut h, MotionAction::Down, 0, (x, y), 11_000);
    let fx = ev(&mut h, MotionAction::PointerDown, 1, k, 11_050);
    assert_eq!(texts(&fx).last().map(String::as_str), Some("k "), "{fx:?}");
    ev(&mut h, MotionAction::PointerUp, 1, k, 11_100);
    let fx = ev(&mut h, MotionAction::Up, 0, (x, y), 11_150);
    assert!(texts(&fx).is_empty() && moves(&fx).is_empty(), "{fx:?}");
}

// ---- slides from ?123 and Shift; the field's mark --------------------------

#[test]
fn a_slide_from_shift_onto_a_key_types_it_shifted_and_the_case_returns() {
    let mut h = H::new();
    h.type_word("ok");
    h.key("space");
    let shift = super::centre(&h.s, "Shift");
    ev(&mut h, MotionAction::Down, 0, shift, 10_000);
    let a = super::centre(&h.s, "a");
    ev(&mut h, MotionAction::Move, 0, a, 10_100);
    assert_eq!(texts(&ev(&mut h, MotionAction::Up, 0, a, 10_150)), ["A"]);
    assert_eq!(
        texts(&tap(&mut h, "b", 11_000)),
        ["Ab"],
        "shift is off again"
    );
}

#[test]
fn tapping_a_layer_switch_stays_and_sliding_types_one_key() {
    let mut h = H::new();
    let switch = super::centre(&h.s, "?123");
    ev(&mut h, MotionAction::Down, 0, switch, 10_000);
    assert_eq!(snapshot(&h.s).layer, "sym", "?123 switches as it goes down");
    let hash = super::centre(&h.s, "#");
    ev(&mut h, MotionAction::Move, 0, hash, 10_100);
    assert_eq!(texts(&ev(&mut h, MotionAction::Up, 0, hash, 10_150)), ["#"]);
    assert_eq!(snapshot(&h.s).layer, "base");
    // A tap stays on the symbols.
    let fx = tap(&mut h, "?123", 11_000);
    assert!(texts(&fx).is_empty());
    assert_eq!(snapshot(&h.s).layer, "sym");

    // The keypad puts * directly under 123. A tap opens the keypad.
    // A slide to 7 types it and returns to symbols.
    let pad = super::centre(&h.s, "123");
    ev(&mut h, MotionAction::Down, 0, pad, 12_000);
    let seven = super::centre(&h.s, "7");
    assert_eq!(
        texts(&ev(&mut h, MotionAction::Up, 0, seven, 12_100)),
        ["7"]
    );
    assert_eq!(snapshot(&h.s).layer, "sym");
    let fx = tap(&mut h, "123", 13_000);
    assert!(texts(&fx).is_empty(), "{fx:?}");
    assert_eq!(snapshot(&h.s).layer, "num");
}

#[test]
fn the_comma_key_types_at_in_email_fields_and_slash_in_url_fields() {
    use crate::session::{EditorKind, EditorProfile};
    for (kind, mark) in [
        (EditorKind::Email, "@"),
        (EditorKind::Url, "/"),
        (EditorKind::Text, ","),
    ] {
        let mut h = H::with(Config::default_config(), EditorProfile { kind, ..TEXT });
        assert!(
            snapshot(&h.s).keys.iter().any(|k| k.label == mark),
            "{kind:?}"
        );
        h.type_word("me");
        let fx = h.key(mark);
        assert!(
            texts(&fx).iter().any(|t| t.ends_with(mark)),
            "{kind:?}: {fx:?}"
        );
    }
}

// ---- delete: slide and hold ----------------------------------------------

/// A field whose text before the cursor is `before`.
fn field(before: &str) -> H {
    let mut h = H::new();
    super::open(&mut h.s, TEXT, before);
    h
}

fn selections(fx: &[Effect]) -> Vec<(u32, u32)> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::SetSelection { start, end } => Some((start.0, end.0)),
            _ => None,
        })
        .collect()
}

/// Fire the last timer at its due time, measured from `t`.
fn fire(h: &mut H, fx: &[Effect], t: u64) -> (u32, Vec<Effect>) {
    let (token, delay) = super::timers(fx).next_back().expect("a timer");
    let fx = h.s.timer(token, t + u64::from(delay));
    (delay, h.pump(fx))
}

#[test]
fn a_slide_left_from_delete_selects_whole_words_and_the_lift_deletes_them() {
    let mut h = field("hello big world");
    let (x, y) = super::centre(&h.s, "Backspace");
    ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    // Under 53 dp nothing; then the word before the cursor, and another
    // each 36 dp (a word takes the space after it).
    assert!(selections(&ev(&mut h, MotionAction::Move, 0, (x - 50.0 * DP, y), 1050)).is_empty());
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 60.0 * DP, y), 1100);
    assert_eq!(selections(&fx), [(10, 15)]);
    assert_eq!(haptics(&fx), [HapticKind::Tick]);
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 95.0 * DP, y), 1150);
    assert_eq!(selections(&fx), [(6, 15)]);
    let fx = ev(&mut h, MotionAction::Up, 0, (x - 95.0 * DP, y), 1200);
    assert_eq!(
        edits(&fx),
        [
            Effect::SetSelection {
                start: Utf16(15),
                end: Utf16(15)
            },
            Effect::DeleteBefore { utf16: Utf16(9) }
        ],
        "the selected words go, nothing more"
    );
    // Slid out and back: nothing deleted, the cursor where it was.
    let mut h = field("hello big world");
    ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    ev(&mut h, MotionAction::Move, 0, (x - 60.0 * DP, y), 1100);
    let fx = ev(&mut h, MotionAction::Move, 0, (x - 10.0 * DP, y), 1150);
    assert_eq!(selections(&fx), [(15, 15)]);
    assert!(edits(&ev(&mut h, MotionAction::Up, 0, (x - 10.0 * DP, y), 1200)).is_empty());
}

#[test]
fn delete_types_as_it_lifts_unless_it_moved_32_dp_left() {
    let mut h = field("ab.");
    let (x, y) = super::centre(&h.s, "Backspace");
    assert!(edits(&ev(&mut h, MotionAction::Down, 0, (x, y), 1000)).is_empty());
    ev(&mut h, MotionAction::Move, 0, (x - 20.0 * DP, y), 1050);
    let fx = ev(&mut h, MotionAction::Up, 0, (x - 20.0 * DP, y), 1100);
    assert_eq!(edits(&fx), [Effect::DeleteBefore { utf16: Utf16(1) }]);
    ev(&mut h, MotionAction::Down, 0, (x, y), 2000);
    ev(&mut h, MotionAction::Move, 0, (x - 40.0 * DP, y), 2050);
    assert!(edits(&ev(&mut h, MotionAction::Up, 0, (x - 40.0 * DP, y), 2100)).is_empty());
}

#[test]
fn held_delete_keeps_typing_speed_through_short_words_until_the_first_eligible_boundary() {
    let tail = "three four five six seven eight nine";
    let mut h = field(&format!("one two {tail}"));
    let at = super::centre(&h.s, "Backspace");
    let mut t = 1000;
    let mut fx = ev(&mut h, MotionAction::Down, 0, at, t);
    // The two-second threshold falls inside "three". Finish it letter by letter.
    for i in 0..tail.len() {
        let (delay, next) = fire(&mut h, &fx, t);
        assert_eq!(delay, if i == 0 { 400 } else { 50 }, "letter {i}");
        assert!(!edits(&next).is_empty());
        assert!(!haptics(&next).contains(&HapticKind::Tick));
        (t, fx) = (t + u64::from(delay), next);
    }
    // One extra 150 ms to lift, then three words per second.
    for expected in [200, 333] {
        let (delay, next) = fire(&mut h, &fx, t);
        assert_eq!(delay, expected);
        assert_eq!(edits(&next), [Effect::DeleteBefore { utf16: Utf16(4) }]);
        assert_eq!(haptics(&next), [HapticKind::Tick]);
        (t, fx) = (t + u64::from(delay), next);
    }
    let fx = ev(&mut h, MotionAction::Up, 0, at, t);
    assert!(edits(&fx).is_empty(), "the lift adds no delete");
    assert_eq!(h.s.pending_timers(), 0, "the repeat stops at the lift");
}

#[test]
fn hold_delay_letter_speed_word_pause_and_word_speed_are_independent() {
    let tail = "three four five six seven eight";
    let mut h = field(&format!("one two {tail}"));
    let mut cfg = Config::default_config();
    (cfg.hold_ms, cfg.delete_rate, cfg.word_delete_ms) = (200, 40, 1000);
    (cfg.word_pause_ms, cfg.word_delete_rate) = (0, 4);
    h.s.set_config(cfg);
    let (e, delete) = (super::centre(&h.s, "e"), super::centre(&h.s, "Backspace"));
    let fx = ev(&mut h, MotionAction::Down, 0, e, 1000);
    assert_eq!(fire(&mut h, &fx, 1000).0, 200);
    ev(&mut h, MotionAction::Up, 0, e, 1300);
    let mut t = 2000;
    let mut fx = ev(&mut h, MotionAction::Down, 0, delete, t);
    // The hold menu added "|" after the tail. The first word needs no extra pause.
    for i in 0..tail.len() + 3 {
        let (delay, next) = fire(&mut h, &fx, t);
        let expected = if i == 0 {
            300
        } else if i == tail.len() + 2 {
            250
        } else {
            25
        };
        assert_eq!(delay, expected, "repeat {i}");
        assert_eq!(haptics(&next).contains(&HapticKind::Tick), i > tail.len());
        (t, fx) = (t + u64::from(delay), next);
    }
}

#[test]
fn letters_only_never_switches_to_word_deletion() {
    let mut h = field("one two");
    let mut cfg = Config::default_config();
    cfg.word_delete_ms = 0;
    h.s.set_config(cfg);
    let at = super::centre(&h.s, "Backspace");
    let mut fx = ev(&mut h, MotionAction::Down, 0, at, 1000);
    for t in (1000..8000).step_by(1000) {
        let (delay, next) = fire(&mut h, &fx, t);
        assert_eq!(delay, if t == 1000 { 400 } else { 50 });
        assert!(!haptics(&next).contains(&HapticKind::Tick));
        fx = next;
    }
}

#[test]
fn a_held_delete_deletes_an_emoji_whole() {
    let mut h = field("ok 👍🏽");
    let (x, y) = super::centre(&h.s, "Backspace");
    let fx = ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    let (_, fx) = fire(&mut h, &fx, 1000);
    assert_eq!(edits(&fx), [Effect::DeleteBefore { utf16: Utf16(4) }]);
}

#[test]
fn the_dataset_records_a_delete_slide_and_held_word_deletes_as_such() {
    use crate::dataset::{Body, EditOp, Outcome, Via};
    let mut h = field("hello big world");
    let mut cfg = Config::default_config();
    (cfg.delete_rate, cfg.word_delete_ms) = (5, 1000);
    h.s.set_config(cfg);
    h.s.dataset_configure(Some("run".into()));
    let (x, y) = super::centre(&h.s, "Backspace");
    ev(&mut h, MotionAction::Down, 0, (x, y), 1000);
    ev(&mut h, MotionAction::Move, 0, (x - 60.0 * DP, y), 1100);
    ev(&mut h, MotionAction::Up, 0, (x - 60.0 * DP, y), 1200);
    // The fourth character reaches the one-second threshold exactly.
    let mut fx = ev(&mut h, MotionAction::Down, 1, (x, y), 3000);
    let mut t = 3000;
    for _ in 0..6 {
        let (delay, next) = fire(&mut h, &fx, t);
        t += u64::from(delay);
        fx = next;
    }
    ev(&mut h, MotionAction::Up, 1, (x, y), t);
    let rs = h.s.take_dataset_records();
    let gestures: Vec<_> = rs
        .iter()
        .filter_map(|r| match &r.body {
            Body::Gesture(g) => Some(g.as_ref()),
            _ => None,
        })
        .collect();
    let slide = gestures.iter().find(|g| g.pointer == Some(0)).unwrap();
    assert_eq!(slide.outcome, Outcome::DeleteSlide);
    assert_eq!(
        slide.actions.iter().map(|a| a.via).collect::<Vec<_>>(),
        [Via::Slide]
    );
    let held = gestures.iter().find(|g| g.pointer == Some(1)).unwrap();
    assert_eq!(held.outcome, Outcome::Repeat);
    assert!(held.actions.iter().any(|a| a.via == Via::WordRepeat));
    let deletes: Vec<_> = rs
        .iter()
        .filter_map(|r| match &r.body {
            Body::Edit(e) => match &e.op {
                EditOp::Delete { utf16, removed } => Some((e.cause, *utf16, removed.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(
        deletes[0],
        (Some(slide.gesture), 5, None),
        "the app's text is never recorded"
    );
    // " big" a character at a time, then "hello " whole.
    let held_deletes: Vec<u32> = deletes[1..].iter().map(|d| d.1).collect();
    assert_eq!(held_deletes, [1, 1, 1, 1, 6]);
    assert!(deletes[1..].iter().all(|d| d.0 == Some(held.gesture)));
}
