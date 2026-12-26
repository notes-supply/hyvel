//! The personal dataset's rules the demo session (`agent_log`) cannot show:
//! fields that never record, private mode and leaving it fail-closed, a
//! pause the user holds, redaction of text the user did not type here, undo
//! restating text only within its recording span, bounds and counted losses,
//! and stop.

use super::TEXT;
use super::typing_features::H;
use crate::dataset::*;
use crate::session::{EditorKind, EditorProfile, Origin};
use crate::text::Utf16;

fn on(h: &mut H) {
    h.s.dataset_configure(Some("run-a".into()));
    h.s.take_dataset_records();
}

fn take(h: &mut H) -> Vec<Envelope> {
    h.s.take_dataset_records()
}

fn json(rs: &[Envelope]) -> String {
    String::from_utf8(to_jsonl(rs)).unwrap()
}

fn types(rs: &[Envelope]) -> Vec<String> {
    json(rs)
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["type"].to_string())
        .map(|t| t.trim_matches('"').to_string())
        .collect()
}

fn edits(rs: &[Envelope]) -> Vec<&Edit> {
    rs.iter()
        .filter_map(|r| match &r.body {
            Body::Edit(e) => Some(e),
            _ => None,
        })
        .collect()
}

fn gestures(rs: &[Envelope]) -> Vec<&Gesture> {
    rs.iter()
        .filter_map(|r| match &r.body {
            Body::Gesture(g) => Some(g.as_ref()),
            _ => None,
        })
        .collect()
}

/// The backspace revert of a correction: (word it names, text it restates).
fn revert(rs: &[Envelope]) -> (Option<u64>, Option<String>) {
    edits(rs)
        .into_iter()
        .find_map(|e| match &e.op {
            EditOp::RevertAutocorrect {
                target_word,
                restored,
                ..
            } => Some((*target_word, restored.clone())),
            _ => None,
        })
        .expect("revert")
}

/// The app's own `text` before the cursor, as the host answers a read.
fn app_text(h: &mut H, text: &str) {
    let at = Utf16::of(text);
    let fx = h.s.update_selection(at, at, None);
    h.pump(fx);
    let fx =
        h.s.provide_context(at, at, Some(text.into()), Some(String::new()));
    h.pump(fx);
}

fn field(h: &mut H, kind: EditorKind, private: bool) {
    let profile = EditorProfile {
        kind,
        private,
        ..TEXT
    };
    let empty = || Some(String::new());
    h.s.start_input(profile, Utf16(0), Utf16(0), empty(), empty(), false);
}

#[test]
fn nothing_is_recorded_until_asked_nor_in_password_incognito_or_unsupported_fields() {
    let mut h = H::new();
    h.type_word("ab");
    h.key("space");
    assert!(take(&mut h).is_empty(), "off by default");
    for (kind, private) in [
        (EditorKind::Password, false),
        (EditorKind::Text, true),
        (EditorKind::Uri, false),
        (EditorKind::Raw, false),
        (EditorKind::Number, false),
    ] {
        let mut h = H::new();
        on(&mut h);
        // A word being typed and a finger still down when focus moves.
        h.type_word("hun");
        let (x, y) = super::centre(&h.s, "a");
        h.s.pointer_down(9, x, y, h.s.bounds_generation(), 900);
        field(&mut h, kind, private);
        // Only the key geometry (no content) had left; nothing typed does.
        assert_eq!(types(&take(&mut h)), ["geometry", "pause"], "{kind:?}");
        assert_eq!(h.s.dataset_state(), "paused");
        h.type_word("hunter2");
        h.key("space");
        assert!(take(&mut h).is_empty(), "{kind:?} {private}");
    }
}

#[test]
fn private_mode_records_nothing_and_leaving_it_fails_closed() {
    let mut h = H::new();
    on(&mut h);
    h.type_word("ab");
    h.key("space");
    // The open word is discarded when private mode starts.
    h.type_word("velvet");
    h.key_toolbar("private");
    h.type_word("pin");
    h.key("space");
    h.key_toolbar("private");
    h.type_word("ok");
    h.key("space");
    let all = take(&mut h);
    let text = json(&all);
    assert!(text.contains("\"composing\":\"ok\""));
    for secret in ["\"vel", "vet\"", "\"pin"] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }
    // What was discarded leaves no gap in the numbering either.
    let seqs: Vec<u64> = all.iter().filter_map(|r| r.seq).collect();
    assert_eq!(
        seqs,
        (seqs[0]..seqs[0] + seqs.len() as u64).collect::<Vec<_>>()
    );

    // A word begun while private, or the app's word taken up then, is
    // recorded redacted; its correction's revert restates nothing.
    let mut begun = H::new();
    on(&mut begun);
    begun.key_toolbar("private");
    begun.type_word("te");
    begun.key_toolbar("private");
    let mut adopted = H::new();
    on(&mut adopted);
    adopted.key_toolbar("private");
    app_text(&mut adopted, "Hello te");
    adopted.key_toolbar("private");
    for mut h in [begun, adopted] {
        h.key("h");
        h.key("space");
        h.key("Backspace");
        let rs = take(&mut h);
        for leak in ["teh", "\"te\"", "Hello"] {
            assert!(!json(&rs).contains(leak), "{leak}: {}", json(&rs));
        }
        assert_eq!(revert(&rs).1, None);
    }
}

/// Holding the record mark pauses recording for 15 minutes the way a
/// private field does; it resumes by itself after that, or at once when the
/// held mark is tapped. Nothing typed in between is recorded.
#[test]
fn holding_the_mark_pauses_recording_for_a_while() {
    use crate::effect::Effect;
    use crate::session::HOLD_MS;
    let mut h = H::new();
    on(&mut h);
    h.type_word("ab");
    h.key("space");
    h.type_word("vel");
    let fx = h.s.dataset_hold(true, h.t);
    let until = h.t + HOLD_MS;
    let token = super::deadline(&fx, HOLD_MS as u32);
    assert!(fx.iter().any(|e| matches!(e, Effect::Status { status }
        if status.dataset == "held" && status.dataset_until == Some(until))));
    h.type_word("vet");
    h.key("space");
    // A session replaced after an error stays paused.
    assert_eq!(h.s.reset_from().dataset_state(), "held");
    h.t = until;
    h.s.timer(token, until);
    assert_eq!(h.s.dataset_state(), "recording");
    h.type_word("ok");
    h.key("space");
    let all = take(&mut h);
    let t = types(&all);
    let pause = t.iter().position(|t| t == "pause").expect("pause");
    assert_eq!(t[pause + 1], "context", "{t:?}");
    let text = json(&all);
    assert!(text.contains("\"composing\":\"ok\""), "{text}");
    for secret in ["\"vel", "vet\""] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }

    // A tap on the held mark resumes early; the stale timer changes nothing.
    let mut h = H::new();
    on(&mut h);
    let fx = h.s.dataset_hold(true, h.t);
    h.type_word("pin");
    h.key("space");
    h.s.dataset_hold(false, h.t);
    assert_eq!(h.s.dataset_state(), "recording");
    h.type_word("ok");
    h.key("space");
    let token = super::deadline(&fx, HOLD_MS as u32);
    assert!(h.s.timer(token, h.t + HOLD_MS).is_empty());
    let text = json(&take(&mut h));
    assert!(
        text.contains("\"composing\":\"ok\"") && !text.contains("\"pin"),
        "{text}"
    );
}

#[test]
fn external_content_and_the_apps_text_are_never_recorded() {
    let mut h = H::cfg(|c| c.gif_search = true);
    on(&mut h);
    assert!(
        h.s.insert_text("gif-secret", Origin::Gif)
            .iter()
            .any(|e| matches!(e, crate::effect::Effect::CommitText { .. }))
    );
    h.s.insert_text("clip-secret", Origin::Clipboard);
    h.s.insert_text("voice-secret", Origin::Voice);
    h.s.insert_text("🙂", Origin::Emoji);
    let text = json(&take(&mut h));
    assert!(!text.contains("secret"), "{text}");
    assert!(
        text.contains("🙂"),
        "the keyboard's own insertions are kept"
    );
    // The app's word, taken up and finished by typing.
    app_text(&mut h, "Hello wor");
    h.key("l");
    h.key("space");
    // The app's text deleted, and brought back by undo.
    app_text(&mut h, "secret ");
    take(&mut h);
    h.key("Backspace");
    h.key("Backspace");
    h.key_toolbar("undo");
    let text = json(&take(&mut h));
    for leak in ["Hello", "\"wor\"", "worl", "\"removed\":\"t\"", "secret"] {
        assert!(!text.contains(leak), "{leak}: {text}");
    }
    assert!(text.contains("\"op\":\"delete\"") && text.contains("\"op\":\"undo\""));
}

/// An undo, redo or revert restates own text only within the recording
/// span it was recorded in: never across a clear, a stop and restart, or a
/// private stretch, while the editor undo itself still works.
#[test]
fn undo_restates_own_text_only_within_the_span_it_was_recorded_in() {
    let mut h = H::cfg(|c| c.autocorrect = false);
    on(&mut h);
    h.type_word("cat");
    h.key("space");
    take(&mut h);
    h.key_toolbar("undo");
    assert!(json(&take(&mut h)).contains("\"removed\":\"cat \""));

    type Boundary = fn(&mut H);
    let boundaries: [Boundary; 3] = [
        |h| {
            h.s.dataset_configure(Some("run-b".into()));
        },
        |h| {
            h.s.dataset_configure(None);
            h.s.dataset_configure(Some("run-c".into()));
        },
        |h| {
            h.key_toolbar("private");
            h.key_toolbar("private");
        },
    ];
    for (i, boundary) in boundaries.into_iter().enumerate() {
        let mut h = H::new();
        on(&mut h);
        h.type_word("teh");
        h.key("space");
        boundary(&mut h);
        take(&mut h);
        h.key("Backspace");
        let rs = take(&mut h);
        assert!(!json(&rs).contains("teh"), "{i}: {}", json(&rs));
        assert_eq!(revert(&rs), (None, None), "{i}");

        let mut h = H::cfg(|c| c.autocorrect = false);
        on(&mut h);
        h.type_word("cat");
        h.key("space");
        h.key_toolbar("undo");
        boundary(&mut h);
        take(&mut h);
        let fx = h.key_toolbar("redo");
        assert!(
            !super::typing_features::edits(&fx).is_empty(),
            "{i}: redo runs"
        );
        assert!(!json(&take(&mut h)).contains("\"cat"), "{i}");
    }
}

#[test]
fn samples_actions_staged_words_and_the_outbox_are_bounded_and_count_losses() {
    let mut h = H::new();
    h.worker = false;
    on(&mut h);
    let (x, y) = super::centre(&h.s, "a");
    // The host's packed events (android action codes: down 0, up 1, move
    // 2); NaN marks an axis the device does not report.
    let n = f32::NAN;
    let packed = [0.0, 0.0, x, y, 0.4, n, 31.0, n, n, n, n, 1.0, 0.0];
    let moves = (0..MAX_SAMPLES as u64).map(|i| (2, 1001 + i));
    for (action, t) in [(0, 1000)].into_iter().chain(moves).chain([(1, 2000)]) {
        let bounds = h.s.bounds_generation();
        h.s.motion(&MotionInput::from_packed(action, 0, bounds, t, 7, &packed, 1, 1).unwrap());
    }
    // Backspace held far longer than the action bound.
    h.type_word("ab");
    let (bx, by) = super::centre(&h.s, "Backspace");
    let timer = |fx: &[_]| super::timers(fx).next_back().map(|(token, _)| token);
    let mut token = timer(&h.s.pointer_down(3, bx, by, h.s.bounds_generation(), 3000));
    let repeats = MAX_ACTIONS as u64 + 10;
    for i in 0..repeats {
        token = timer(&h.s.timer(token.unwrap(), 3400 + i * 50));
    }
    h.s.pointer_up(3, bx, by, 9000);
    let rs = take(&mut h);
    let gs = gestures(&rs);
    // down + MAX_SAMPLES moves + up: the last two are counted, not kept.
    assert_eq!(
        (gs[0].samples.len(), gs[0].samples_truncated),
        (MAX_SAMPLES, 2)
    );
    assert!(
        json(&rs).contains("\"size\":[null"),
        "a missing axis is null, never 0"
    );
    let held = gs.iter().find(|g| g.pointer == Some(3)).unwrap();
    assert_eq!(held.actions.len(), MAX_ACTIONS);
    assert_eq!(held.actions_truncated as u64, repeats - MAX_ACTIONS as u64);

    // A word past the staging bound is discarded, never released, and a
    // loss says so without content; committed, it ends redacted.
    let mut h = H::cfg(|c| c.autocorrect = false);
    on(&mut h);
    for _ in 0..MAX_STAGED {
        h.key("a");
    }
    h.key("space");
    let rs = take(&mut h);
    assert!(!json(&rs).contains("aaaa"));
    let loss = rs.iter().find_map(|r| match &r.body {
        Body::Loss(l) => Some(l),
        _ => None,
    });
    assert!(loss.is_some_and(|l| l.stage == "staging" && l.first_seq.is_none()));

    // The outbox drops what does not fit, counts it, and never hands out
    // records of an epoch a clear or stop ended.
    let mut h = H::new();
    on(&mut h);
    h.type_word("abc");
    h.key("space");
    let rs = take(&mut h);
    let n = rs.len();
    let mut out = Outbox::with_capacity(rs[..n - 2].iter().map(weight).sum());
    assert!(out.reset(4));
    out.push(rs.clone());
    let drained = out.drain(4);
    let Body::Loss(loss) = &drained[0].body else {
        panic!("{drained:?}")
    };
    assert_eq!((loss.stage.as_str(), loss.records), ("outbox", 2));
    assert_eq!(drained.len(), n - 1);
    out.push(rs);
    assert!(out.reset(5) && !out.reset(5));
    assert!(out.drain(4).is_empty() && out.drain(5).is_empty());
}

#[test]
fn stopping_keeps_what_was_typed_and_says_what_it_held_back() {
    let mut h = H::new();
    on(&mut h);
    h.type_word("ab");
    h.key("space");
    h.type_word("cd");
    let mut rs = take(&mut h);
    h.s.dataset_configure(None);
    rs.extend(take(&mut h));
    assert!(json(&rs).contains("\"text\":\"ab \"") && json(&rs).contains("\"composing\":\"cd\""));
    let cd = edits(&rs).last().and_then(|e| e.word);
    let stop = Stop {
        discarded: false,
        unfinished: cd,
    };
    assert_eq!(
        rs.last().unwrap().body,
        Body::Stop(stop),
        "no commit is invented"
    );
    assert!(take(&mut h).is_empty(), "nothing after the stop");

    // A finger still on Backspace: neither the touch nor what it did leaves.
    let mut h = H::new();
    on(&mut h);
    h.type_word("ef");
    let (x, y) = super::centre(&h.s, "Backspace");
    let fx = h.s.pointer_down(0, x, y, h.s.bounds_generation(), 9_000);
    h.pump(fx);
    h.s.dataset_configure(None);
    let rs = take(&mut h);
    assert!(
        !edits(&rs)
            .iter()
            .any(|e| matches!(e.op, EditOp::ComposeDelete { .. }))
    );
    assert!(matches!(
        rs.last().unwrap().body,
        Body::Stop(Stop {
            discarded: true,
            unfinished: Some(_)
        })
    ));

    // A session reset starts a new run, paused until the editor reports.
    let mut h = H::new();
    on(&mut h);
    let mut s = h.s.reset_from();
    let rs = s.take_dataset_records();
    assert_eq!((rs.len(), rs[0].run.as_str()), (1, "run-a.1"));
    assert_eq!(s.dataset_state(), "paused");
}
