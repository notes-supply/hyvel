//! Dictation end to end through the real session: transcripts saved before
//! any insertion and kept recent, the acknowledged insertion (request →
//! observation → commit → confirmation), interruption and recovery, typing
//! while recording, capture outcomes, deadlines and cleanup. Synthetic text
//! only; `Field` plays the Android editor at the effect boundary.
use DictationAction::*;

use super::TEXT;
use super::clipboard::{panel, panel_of};
use super::typing_features::{H, commit, edits};
use crate::config::VOICE_CONSENT_VERSION;
use crate::effect::{DictationAction, DictationView, Effect, Shows};
use crate::session::{EditorKind, EditorProfile, Observed, Session, VoiceOutcome};
use crate::text::Utf16;
use crate::voice_api::{CLEANUP_TIMEOUT_MS, TRANSCRIBE_TIMEOUT_MS};

fn voice(clean: bool) -> H {
    H::cfg(|c| {
        c.voice.enabled = true;
        c.voice.consent_version = VOICE_CONSENT_VERSION;
        c.voice.mode = if clean { "clean" } else { "literal" }.into();
    })
}

fn find<T>(fx: &[Effect], f: impl Fn(&Effect) -> Option<T>) -> Option<T> {
    fx.iter().find_map(f)
}

/// The recording started in `fx`: (ticket, resume).
fn recording(fx: &[Effect]) -> Option<(u64, bool)> {
    find(fx, |e| match e {
        Effect::VoiceRecord { ticket, resume, .. } => Some((*ticket, *resume)),
        _ => None,
    })
}

fn transcription(fx: &[Effect]) -> Option<u64> {
    find(fx, |e| match e {
        Effect::VoiceTranscribe { ticket, .. } => Some(*ticket),
        _ => None,
    })
}

fn cleanup(fx: &[Effect]) -> Option<(u64, String)> {
    find(fx, |e| match e {
        Effect::VoiceClean { ticket, text, .. } => Some((*ticket, text.clone())),
        _ => None,
    })
}

fn saving(fx: &[Effect]) -> Option<u64> {
    find(fx, |e| match e {
        Effect::VoiceSave { ticket } => Some(*ticket),
        _ => None,
    })
}

/// A job's result, with the host acknowledging the saves it asks for.
fn answer(s: &mut Session, ticket: u64, outcome: VoiceOutcome) -> Vec<Effect> {
    let mut fx = s.voice_result(ticket, outcome);
    while let Some(save) = saving(&fx) {
        fx.retain(|e| !matches!(e, Effect::VoiceSave { .. }));
        fx.extend(s.voice_result(save, VoiceOutcome::Saved));
    }
    fx
}

fn text(s: &str) -> VoiceOutcome {
    VoiceOutcome::Text(s.into(), 1000)
}

/// The bar's one button.
fn press(h: &mut H) -> Vec<Effect> {
    let button = h.s.dictation().and_then(|v| v.button).expect("a button");
    act(&mut h.s, button)
}

/// Start a recording and stop it; returns the transcription's ticket.
fn dictate(h: &mut H) -> u64 {
    recording(&h.key_toolbar("voice")).expect("recording");
    transcription(&press(h)).expect("transcribing")
}

/// Dictate, then switch fields and back: the result waits for review.
fn dictate_and_leave(h: &mut H) -> u64 {
    let t = dictate(h);
    h.s.finish_input();
    input(h, false);
    t
}

/// The last projection in `fx`: `Some(None)` retired, `None` unchanged.
fn dictation(fx: &[Effect]) -> Option<Option<DictationView>> {
    fx.iter().rev().find_map(|e| match e {
        Effect::Dictation { view } => Some(view.clone()),
        _ => None,
    })
}

fn view(fx: &[Effect]) -> DictationView {
    dictation(fx).flatten().expect("dictation shown")
}

fn words(view: &DictationView) -> &str {
    match &view.shows {
        Shows::Words { text } => text,
        other => panic!("{other:?} has no words"),
    }
}

/// The transcript that waits on the bar for a tap on Insert.
fn waiting(fx: &[Effect]) -> String {
    let view = view(fx);
    assert_eq!(view.button, Some(Insert), "{view:?}");
    words(&view).into()
}

fn act(s: &mut Session, action: DictationAction) -> Vec<Effect> {
    let draft = s.dictation().expect("a draft").draft;
    s.voice_action(draft, action)
}

fn insert_request(fx: &[Effect]) -> Option<u64> {
    find(fx, |e| match e {
        Effect::VoiceInsert { ticket } => Some(*ticket),
        _ => None,
    })
}

/// No microphone, request or insertion is started.
fn no_external_work(fx: &[Effect]) {
    assert!(!fx.iter().any(|e| matches!(
        e,
        Effect::VoiceRecord { .. }
            | Effect::VoiceTranscribe { .. }
            | Effect::VoiceClean { .. }
            | Effect::VoiceInsert { .. }
    )));
}

fn input(h: &mut H, private: bool) -> Vec<Effect> {
    let profile = EditorProfile { private, ..TEXT };
    super::open(&mut h.s, profile, "")
}

/// A synthetic Android editor with a collapsed cursor after `text`.
struct Field {
    text: String,
    /// `commitText` returns true.
    accepts: bool,
}

impl Field {
    fn with(text: &str) -> Field {
        Field {
            text: text.into(),
            accepts: true,
        }
    }

    fn observed(&self) -> Option<Observed> {
        let at = Utf16::of(&self.text);
        let (before, after) = (Some(self.text.clone()), Some(String::new()));
        Some(Observed {
            sel_start: at,
            sel_end: at,
            before,
            after,
        })
    }
}

/// Plays the Android side of one insertion request in `fx`: capability check
/// and observation, the batch with its commit, then the confirmation.
fn host_insert(s: &mut Session, fx: &[Effect], field: &mut Field) -> Vec<Effect> {
    let Some(ticket) = insert_request(fx) else {
        return Vec::new();
    };
    let mut out = s.voice_insert_observed(ticket, field.observed());
    let mut applied = true;
    for e in &out {
        if let Effect::CommitText { text } = e {
            field.text.push_str(text);
            applied &= field.accepts;
        }
    }
    let check = find(&out, |e| match e {
        Effect::VoiceInsertCheck { ticket } => Some(*ticket),
        _ => None,
    });
    if let Some(check) = check {
        out.extend(s.voice_insert_checked(check, applied));
    }
    out
}

/// A deliberate Insert tap, played through the host.
fn tap_insert(s: &mut Session, field: &mut Field) -> Vec<Effect> {
    let mut out = act(s, Insert);
    out.extend(host_insert(s, &out.clone(), field));
    out
}

#[test]
fn recent_interleaves_copies_and_dictations_before_restored_history() {
    let mut h = voice(false);
    let mut cfg = h.s.config().clone();
    cfg.clipboard_history = true;
    h.s.set_config(cfg);
    let t = dictate(&mut h);
    let at = h.t;
    h.s.clipboard_changed("first", false, false, at - 1);
    answer(&mut h.s, t, VoiceOutcome::Text("spoken".into(), at));
    h.s.clipboard_changed("last", false, false, at);
    // Disk restore can finish after the user has made another copy.
    h.s.voice_transcripts_restore(
        r#"[{"original":"older","version":"original"},{"original":"oldest","version":"original"}]"#,
    );
    let items = panel(&mut h).recent;
    let names: Vec<_> = items.iter().map(|i| i.preview.as_str()).collect();
    assert_eq!(names, ["last", "spoken", "first", "older", "oldest"]);
    assert!(!items[0].dictation && items[1].dictation);
    assert_eq!(items[1].age_ms, Some(h.t - at));
    assert_eq!(items[3].age_ms, None);
    let remaining = panel_of(&h.s.clipboard_clear(h.t)).recent;
    let spoken: Vec<_> = items.into_iter().filter(|i| i.dictation).collect();
    assert_eq!(remaining, spoken);
}

#[test]
fn a_transcript_is_saved_before_any_insertion_and_stays_recent_until_dismissed() {
    let mut h = voice(false);
    let t = dictate(&mut h);
    let fx = h.s.voice_result(t, text("never lost"));
    let save = saving(&fx).expect("saved first");
    assert!(
        insert_request(&fx).is_none(),
        "nothing inserts an unsaved transcript"
    );
    assert!(
        h.s.voice_transcripts().contains("never lost"),
        "what the host saves"
    );
    // A failed save: kept and shown, never inserted by itself.
    let failed =
        h.s.voice_result(save, VoiceOutcome::Failed("disk full".into()));
    assert!(insert_request(&failed).is_none() && waiting(&failed).starts_with("Couldn't save"));
    let mut field = Field::with("");
    tap_insert(&mut h.s, &mut field);
    assert_eq!(field.text, "never lost");
    assert!(h.s.voice_snapshot().is_none(), "the draft is done");

    // Still recent after the insertion (it may have been wrongly confirmed):
    // one tap inserts it again into the current field, or copies it.
    let items = panel(&mut h).recent;
    assert_eq!(items.len(), 1);
    assert!(items[0].dictation && items[0].preview == "never lost");
    let fx = h.s.voice_recent(items[0].id, "insert", 0);
    let mut other = Field::with("x ");
    host_insert(&mut h.s, &fx, &mut other);
    assert_eq!(other.text, "x never lost");
    let fx = h.s.voice_recent(items[0].id, "copy", 0);
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::CopyTranscript { text } if text == "never lost"))
    );
    // Kept across a restart; never shown or used in a private field.
    let mut reopened = voice(false);
    reopened
        .s
        .voice_transcripts_restore(&h.s.voice_transcripts());
    assert_eq!(panel(&mut reopened).recent.len(), 1);
    input(&mut reopened, true);
    assert!(panel(&mut reopened).recent.is_empty());
    assert!(
        reopened
            .s
            .voice_recent(items[0].id, "insert", 0)
            .iter()
            .all(|e| !matches!(e, Effect::VoiceInsert { .. }))
    );
    // Dismissed by the user, or forgotten when voice input is turned off.
    let id = panel(&mut h).recent[0].id;
    assert!(
        saving(&h.s.voice_recent(id, "dismiss", 0)).is_some(),
        "the dismissal is saved"
    );
    assert!(panel(&mut h).recent.is_empty());
    let mut off = voice(false);
    let t = dictate(&mut off);
    answer(&mut off.s, t, text("forget me"));
    let mut cfg = off.s.config().clone();
    cfg.voice.enabled = false;
    off.s.set_config(cfg);
    assert_eq!(off.s.voice_transcripts(), "[]");
}

#[test]
fn the_draft_is_kept_until_the_editor_applied_all_of_it_and_inserts_once() {
    let mut h = voice(false);
    let t = dictate(&mut h);
    let fx = answer(&mut h.s, t, text("keep this draft"));
    assert!(
        edits(&fx).is_empty(),
        "nothing is committed before observation"
    );
    let ticket = insert_request(&fx).expect("automatic insertion requested");
    let observed =
        h.s.voice_insert_observed(ticket, Field::with("").observed());
    assert_eq!(edits(&observed), [commit("keep this draft")]);
    let failed = h.s.voice_insert_checked(ticket, false);
    assert!(waiting(&failed).starts_with("The app didn't take the text"));
    assert!(h.s.voice_snapshot().is_some());
    assert!(
        h.s.voice_insert_checked(ticket, true).is_empty(),
        "late confirmation"
    );
    let mut field = Field::with("");
    let first = act(&mut h.s, Insert);
    assert!(
        insert_request(&act(&mut h.s, Insert)).is_none(),
        "a second tap joins"
    );
    let done = host_insert(&mut h.s, &first, &mut field);
    assert_eq!(field.text, "keep this draft");
    assert_eq!(
        dictation(&done),
        Some(None),
        "inserted: the draft is retired"
    );
}

#[test]
fn a_changed_or_lost_field_never_receives_the_text_unasked() {
    for private in [false, true] {
        let mut h = voice(false);
        let t = dictate_and_leave(&mut h);
        answer(&mut h.s, t, text("owned"));
        let ticket = insert_request(&act(&mut h.s, Insert)).unwrap();
        input(&mut h, private);
        let late =
            h.s.voice_insert_observed(ticket, Field::with("").observed());
        assert!(
            edits(&late).is_empty(),
            "never into the newly focused field"
        );
        if private {
            assert!(
                h.s.voice_snapshot().is_none(),
                "a private field discards the draft"
            );
            continue;
        }
        let mut field = Field::with("");
        tap_insert(&mut h.s, &mut field);
        assert_eq!(
            field.text, "owned",
            "a new tap inserts into the current field"
        );
    }
    // The field went away while transcribing: kept, inserted only on a tap.
    let mut h = voice(false);
    let t = dictate(&mut h);
    h.s.finish_input();
    let fx = answer(&mut h.s, t, text("kept result"));
    assert!(insert_request(&fx).is_none() && waiting(&fx) == "kept result");
    let fx = act(&mut h.s, Insert);
    assert!(insert_request(&fx).is_none() && waiting(&fx).starts_with("No text field"));
    input(&mut h, false);
    let mut field = Field::with("");
    tap_insert(&mut h.s, &mut field);
    assert_eq!(field.text, "kept result");
}

#[test]
fn typing_continues_while_recording_and_the_result_follows_the_cursor() {
    let mut h = voice(false);
    let fx = h.key_toolbar("voice");
    recording(&fx).unwrap();
    assert!(
        !edits(&h.type_word("hi")).is_empty(),
        "the keys type meanwhile"
    );
    let t = transcription(&press(&mut h)).expect("the same button transcribes");
    let fx = answer(&mut h.s, t, text("there"));
    let mut field = Field::with("hi");
    host_insert(&mut h.s, &fx, &mut field);
    assert_eq!(
        field.text, "hi there",
        "inserted by itself, after what was typed"
    );
    // Hiding the keyboard still stops the microphone.
    let (t, _) = recording(&h.key_toolbar("voice")).unwrap();
    assert!(
        h.s.window_hidden()
            .contains(&Effect::VoicePause { ticket: t })
    );
}

#[test]
fn hiding_pauses_and_resuming_appends_to_the_same_audio_as_a_new_job() {
    let mut h = voice(false);
    let (first, resume) = recording(&h.key_toolbar("voice")).unwrap();
    assert!(!resume, "a new journal");
    let fx = h.s.window_hidden();
    assert!(fx.contains(&Effect::VoicePause { ticket: first }));
    assert_eq!(view(&fx).tap, Some(Resume));
    assert!(
        h.s.voice_pause()
            .iter()
            .all(|e| !matches!(e, Effect::VoiceCancel { .. })),
        "never destructive"
    );
    let saved = h.s.voice_snapshot().unwrap();
    let (second, resume) = recording(&act(&mut h.s, Resume)).unwrap();
    assert!(resume && second != first, "appends to the journal");
    assert_eq!(h.s.voice_snapshot().unwrap(), saved);
    assert!(
        h.s.voice_result(first, VoiceOutcome::Limit).is_empty(),
        "the old recording is stale"
    );
    // The recording stops itself at the length limit: transcribed like Stop.
    let t = transcription(&h.s.voice_result(second, VoiceOutcome::Limit)).unwrap();
    let fx = answer(&mut h.s, t, text("both segments"));
    assert!(insert_request(&fx).is_some(), "resumed in this field");

    // The user's own pause is no interruption.
    let mut h = voice(false);
    recording(&h.key_toolbar("voice")).unwrap();
    act(&mut h.s, Pause);
    let t = transcription(&press(&mut h)).unwrap();
    assert!(insert_request(&answer(&mut h.s, t, text("paused here"))).is_some());
    // Left, then asked for in another field: it goes there. Left again: it waits.
    let mut h = voice(false);
    recording(&h.key_toolbar("voice")).unwrap();
    h.s.finish_input();
    input(&mut h, false);
    let t = transcription(&act(&mut h.s, Transcribe)).unwrap();
    let mut there = voice(false);
    recording(&there.key_toolbar("voice")).unwrap();
    there.s.finish_input();
    input(&mut there, false);
    let left = transcription(&act(&mut there.s, Transcribe)).unwrap();
    there.s.finish_input();
    input(&mut there, false);
    assert!(insert_request(&answer(&mut h.s, t, text("here"))).is_some());
    assert_eq!(waiting(&answer(&mut there.s, left, text("here"))), "here");
}

/// The whole bar: what each state shows and what its three controls do.
#[test]
fn each_state_offers_one_way_on_and_one_way_back_and_takes_nothing_else() {
    type Row = (
        &'static str,
        fn() -> H,
        &'static str,
        [Option<DictationAction>; 3],
    );
    fn recorded() -> H {
        let mut h = voice(true);
        h.key_toolbar("voice");
        h
    }
    fn result(outcome: VoiceOutcome) -> H {
        let mut h = voice(true);
        let t = dictate(&mut h);
        answer(&mut h.s, t, outcome);
        h
    }
    let rows: [Row; 9] = [
        (
            "recording",
            recorded,
            "listening",
            [Some(Transcribe), Some(Pause), Some(Discard)],
        ),
        (
            "paused",
            || {
                let mut h = recorded();
                act(&mut h.s, Pause);
                h
            },
            "paused",
            [Some(Transcribe), Some(Resume), Some(Discard)],
        ),
        (
            "silenced",
            || {
                let mut h = voice(true);
                let (t, _) = recording(&h.key_toolbar("voice")).unwrap();
                h.s.voice_result(t, VoiceOutcome::Silenced);
                h
            },
            "Another app took the microphone. Tap to continue.",
            [Some(Transcribe), Some(Resume), Some(Discard)],
        ),
        (
            "microphone failed",
            || {
                let mut h = voice(true);
                let (t, _) = recording(&h.key_toolbar("voice")).unwrap();
                let why = VoiceOutcome::Failed("Microphone unavailable".into());
                h.s.voice_result(t, why);
                h
            },
            "Microphone unavailable. Tap to continue.",
            [Some(Transcribe), Some(Resume), Some(Discard)],
        ),
        (
            "transcribing",
            || {
                let mut h = voice(true);
                dictate(&mut h);
                h
            },
            "working",
            [None, None, Some(Stop)],
        ),
        (
            "no speech",
            || result(text(" \n ")),
            "unheard",
            [Some(Resume), Some(Resume), Some(Discard)],
        ),
        (
            "request failed",
            || result(VoiceOutcome::Failed("no network connection.".into())),
            "Couldn't transcribe: no network connection.",
            [Some(Retry), None, Some(Discard)],
        ),
        (
            "cleaning",
            || result(text("words")),
            "working",
            [Some(Skip), None, None],
        ),
        (
            "waiting",
            || {
                let mut h = voice(true);
                let t = dictate_and_leave(&mut h);
                let (c, _) = cleanup(&answer(&mut h.s, t, text("words"))).unwrap();
                answer(&mut h.s, c, text("Words."));
                h
            },
            "Words.",
            [Some(Insert), Some(Recent), Some(Dismiss)],
        ),
    ];
    for (name, reach, shows, offers) in rows {
        let view = reach().s.dictation().unwrap();
        let shown = match &view.shows {
            Shows::Listening => "listening",
            Shows::Working { .. } => "working",
            Shows::Paused => "paused",
            Shows::Unheard => "unheard",
            Shows::Words { text } => text,
        };
        assert_eq!(shown, shows, "{name}");
        assert_eq!([view.button, view.tap, view.back], offers, "{name}");
        for action in [
            Transcribe, Retry, Skip, Insert, Pause, Resume, Recent, Discard, Stop, Dismiss,
        ] {
            let mut h = reach();
            let fx = h.s.voice_action(view.draft, action);
            if offers.contains(&Some(action)) {
                assert_eq!(fx.is_empty(), action == Recent, "{name}: {action:?}");
            } else {
                assert!(fx.is_empty(), "{name}: {action:?} came too late");
            }
            assert!(h.s.voice_action(view.draft + 100, action).is_empty());
        }
    }
}

#[test]
fn a_failure_keeps_the_audio_and_an_empty_recording_leaves_nothing_behind() {
    for how in ["silent", "failed", "timed out"] {
        let mut h = voice(false);
        h.key_toolbar("voice");
        let fx = press(&mut h);
        let t = transcription(&fx).unwrap();
        let fx = match how {
            "silent" => h.s.voice_result(t, text(" \n ")),
            "failed" => {
                h.s.voice_result(t, VoiceOutcome::Failed("no network connection".into()))
            }
            _ => {
                let fx = h.s.timer(super::deadline(&fx, TRANSCRIBE_TIMEOUT_MS), 0);
                assert!(
                    fx.contains(&Effect::VoiceCancel { ticket: t }),
                    "the request is cancelled"
                );
                fx
            }
        };
        no_external_work(&fx);
        assert!(h.s.voice_snapshot().is_some(), "{how}");
        let next = press(&mut h);
        assert_eq!(recording(&next).is_some(), how == "silent", "{how}");
        assert_eq!(transcription(&next).is_some(), how != "silent", "{how}");
        assert!(h.s.voice_result(t, text("late")).is_empty());
    }
    let mut h = voice(false);
    let t = dictate(&mut h);
    let fx = h.s.voice_result(t, VoiceOutcome::Empty);
    assert_eq!(dictation(&fx), Some(None));
    assert!(fx.iter().any(|e| matches!(e, Effect::Notice { .. })));
    assert!(h.s.voice_snapshot().is_none());
    // Resuming a full recording: there is nothing to add, so it is transcribed.
    let mut h = voice(false);
    h.key_toolbar("voice");
    h.s.window_hidden();
    let (t, _) = recording(&act(&mut h.s, Resume)).unwrap();
    assert!(transcription(&h.s.voice_result(t, VoiceOutcome::Limit)).is_some());
}

#[test]
fn a_locked_phone_gives_out_only_what_was_dictated_on_it() {
    let lock = |h: &mut H, locked: bool| h.s.clipboard_state(h.t, 0, 1, locked);
    let mut h = voice(false);
    let t = dictate_and_leave(&mut h);
    let fx = answer(&mut h.s, t, text("private words"));
    assert_eq!(waiting(&fx), "private words");
    let locked = view(&lock(&mut h, true));
    assert_eq!(words(&locked), "Unlock to use your dictation.");
    assert_eq!([locked.button, locked.tap], [None, None]);
    assert!(h.s.voice_action(locked.draft, Insert).is_empty());
    assert_eq!(waiting(&lock(&mut h, false)), "private words");

    // Nor can a recording be transcribed, continued or thrown away there.
    let mut h = voice(false);
    h.key_toolbar("voice");
    h.s.window_hidden();
    lock(&mut h, true);
    input(&mut h, false);
    let locked = h.s.dictation().unwrap();
    assert_eq!([locked.button, locked.tap, locked.back], [None; 3]);
    lock(&mut h, false);
    assert!(transcription(&press(&mut h)).is_some());

    // What starts there works there, also when it fails first.
    let mut h = voice(false);
    lock(&mut h, true);
    let t = dictate(&mut h);
    let fx =
        h.s.voice_result(t, VoiceOutcome::Failed("no network connection".into()));
    assert_eq!(view(&fx).button, Some(Retry));
    let t = transcription(&press(&mut h)).unwrap();
    assert!(insert_request(&answer(&mut h.s, t, text("a reply"))).is_some());
}

#[test]
fn an_unsaved_transcript_is_put_away_only_once_it_is_saved() {
    let failed = || VoiceOutcome::Failed("disk full".into());
    let mut h = voice(false);
    let t = dictate(&mut h);
    answer(&mut h.s, t, text("older"));
    insert_waiting(&mut h);
    let older = panel(&mut h).recent[0].id;
    let t = dictate(&mut h);
    let save = saving(&h.s.voice_result(t, text("only copy"))).unwrap();
    h.s.voice_result(save, failed());
    // Its files go with the draft, so nothing may take the draft's place.
    let fx = h.s.voice_recent(older, "insert", 0);
    assert!(insert_request(&fx).is_none() && h.s.voice_snapshot().is_some());

    let again = saving(&act(&mut h.s, Dismiss)).expect("saved again first");
    let fx = h.s.voice_result(again, failed());
    assert!(waiting(&fx).starts_with("Couldn't save"));
    let again = saving(&act(&mut h.s, Dismiss)).unwrap();
    let fx = h.s.voice_result(again, VoiceOutcome::Saved);
    assert_eq!(dictation(&fx), Some(None));
    assert_eq!(panel(&mut h).recent[0].preview, "only copy");
}

/// Dictates, but the transcript cannot be saved.
fn dictate_unsaved(h: &mut H, words: &str) {
    let t = dictate(h);
    let save = saving(&h.s.voice_result(t, text(words))).unwrap();
    h.s.voice_result(save, VoiceOutcome::Failed("disk full".into()));
}

#[test]
fn an_unsaved_transcript_outlives_a_private_field_and_a_restart() {
    let failed = || VoiceOutcome::Failed("disk full".into());
    let mut h = voice(false);
    dictate_unsaved(&mut h, "only copy");
    let snapshot = h.s.voice_snapshot().unwrap();
    // Out of sight in a private field, but its files stay until it is saved.
    let save = saving(&input(&mut h, true)).expect("saved again first");
    assert!(h.s.dictation().is_none() && h.s.voice_snapshot().is_some());
    h.s.voice_result(save, failed());
    assert!(h.s.dictation().is_none() && h.s.voice_snapshot().is_some());
    assert!(waiting(&input(&mut h, false)).starts_with("Couldn't save"));
    let mut field = Field::with("");
    tap_insert(&mut h.s, &mut field);
    assert_eq!(field.text, "only copy");

    let mut h = voice(false);
    dictate_unsaved(&mut h, "only copy");
    let save = saving(&input(&mut h, true)).unwrap();
    h.s.voice_result(save, VoiceOutcome::Saved);
    assert!(h.s.voice_snapshot().is_none(), "saved, so it may go");

    let mut h = voice(false);
    let save = saving(&h.s.voice_restore(&snapshot)).unwrap();
    h.s.voice_result(save, failed());
    assert!(
        saving(&act(&mut h.s, Dismiss)).is_some(),
        "saved again first"
    );
    assert!(h.s.voice_snapshot().is_some());
}

#[test]
fn any_later_save_counts_for_every_transcript() {
    let mut h = voice(false);
    dictate_unsaved(&mut h, "first");
    let fx = tap_insert(&mut h.s, &mut Field::with(""));
    h.s.voice_result(saving(&fx).unwrap(), VoiceOutcome::Saved);
    let id = panel(&mut h).recent[0].id;
    let fx = h.s.voice_recent(id, "insert", 0);
    let mut refusing = Field::with("");
    refusing.accepts = false;
    host_insert(&mut h.s, &fx, &mut refusing);
    assert_eq!(dictation(&act(&mut h.s, Dismiss)), Some(None));
}

#[test]
fn a_restored_list_leaves_out_what_could_only_insert_nothing() {
    let mut h = voice(false);
    h.s.voice_transcripts_restore(
        r#"[{"original":" ","version":"original"},{"original":"kept","edited":"","version":"edited"}]"#,
    );
    let recent = panel(&mut h).recent;
    assert_eq!((recent.len(), recent[0].preview.as_str()), (1, "kept"));
}

/// Leaves the field and inserts the transcript that then waits.
fn insert_waiting(h: &mut H) {
    h.s.finish_input();
    input(h, false);
    tap_insert(&mut h.s, &mut Field::with(""));
    assert!(h.s.dictation().is_none());
}

#[test]
fn dismissing_a_dictation_while_it_is_worked_on_ends_it() {
    for at in ["saving", "cleaning"] {
        let mut h = voice(true);
        let t = dictate(&mut h);
        let fx = h.s.voice_result(t, text("words"));
        let mut job = saving(&fx).unwrap();
        if at == "cleaning" {
            let fx = h.s.voice_result(job, VoiceOutcome::Saved);
            job = cleanup(&fx).unwrap().0;
        }
        let id = panel(&mut h).recent[0].id;
        let fx = h.s.voice_recent(id, "dismiss", 0);
        assert!(fx.contains(&Effect::VoiceCancel { ticket: job }), "{at}");
        assert_eq!(dictation(&fx), Some(None), "{at}");
        assert!(h.s.voice_result(job, text("Words.")).is_empty(), "{at}");
    }
}

#[test]
fn a_restart_restores_every_version_without_opening_the_mic_or_paying_again() {
    for transcribing in [false, true] {
        let mut old = voice(false);
        old.key_toolbar("voice");
        if transcribing {
            press(&mut old);
        }
        let snapshot = old.s.voice_snapshot().unwrap();
        assert!(!snapshot.contains("api_key"));
        let mut reopened = voice(false);
        let fx = reopened.s.voice_restore(&snapshot);
        no_external_work(&fx);
        assert_eq!(view(&fx).shows, Shows::Paused, "as if it never closed");
        let t = transcription(&press(&mut reopened)).unwrap();
        let fx = answer(&mut reopened.s, t, text("recovered"));
        assert!(insert_request(&fx).is_some(), "asked for in this field");
    }

    let mut h = voice(true);
    let t = dictate_and_leave(&mut h);
    let (c, _) = cleanup(&answer(&mut h.s, t, text("original words"))).unwrap();
    let pending = voice(true).s.voice_restore(&h.s.voice_snapshot().unwrap());
    assert_eq!(waiting(&pending), "original words", "outlives its cleanup");
    let fx = answer(&mut h.s, c, text("Cleaned words."));
    assert_eq!(waiting(&fx), "Cleaned words.");
    let mut reopened = voice(true);
    reopened
        .s
        .voice_transcripts_restore(&h.s.voice_transcripts());
    let fx = reopened.s.voice_restore(&h.s.voice_snapshot().unwrap());
    no_external_work(&fx);
    assert_eq!(waiting(&fx), "Cleaned words.");
    let recent = panel(&mut reopened).recent;
    assert_eq!(recent.len(), 1, "the draft's transcript is the saved one");
    let mut field = Field::with("");
    tap_insert(&mut reopened.s, &mut field);
    assert_eq!(field.text, "Cleaned words.");

    // Up to build 126 a transcript could be edited: that text is kept.
    let edited = |s: String| {
        s.replace(
            "\"version\":\"cleaned\"",
            "\"edited\":\"My edit.\",\"version\":\"edited\"",
        )
        .replace(
            "\"text\":\"Cleaned words.\"",
            "\"edited\":\"My edit.\",\"text\":\"My edit.\"",
        )
    };
    let mut upgraded = voice(true);
    upgraded
        .s
        .voice_transcripts_restore(&edited(h.s.voice_transcripts()));
    let fx = upgraded
        .s
        .voice_restore(&edited(h.s.voice_snapshot().unwrap()));
    assert_eq!(waiting(&fx), "My edit.");
    let recent = panel(&mut upgraded).recent;
    assert_eq!((recent.len(), recent[0].preview.as_str()), (1, "My edit."));

    // A malformed or oversized snapshot restores nothing and starts nothing.
    let good = h.s.voice_snapshot().unwrap();
    for changed in [
        good.replace("\"version\":2", "\"version\":9"),
        good.replace("original words", " "),
        "x".repeat(512 * 1024 + 1),
    ] {
        let mut reopened = voice(true);
        no_external_work(&reopened.s.voice_restore(&changed));
        assert!(reopened.s.voice_snapshot().is_none());
    }
}

#[test]
fn a_cancel_at_any_point_a_private_field_and_withdrawn_consent_never_upload() {
    // Discarded while recording or paused, also after stopping a request:
    // the job is cancelled and its late result does nothing.
    for at in ["recording", "paused", "transcribing"] {
        let mut h = voice(true);
        let (mut job, _) = recording(&h.key_toolbar("voice")).unwrap();
        if at == "paused" {
            act(&mut h.s, Pause);
        } else if at == "transcribing" {
            job = transcription(&press(&mut h)).unwrap();
            act(&mut h.s, Stop);
        }
        let fx = act(&mut h.s, Discard);
        assert!(fx.contains(&Effect::VoiceCancel { ticket: job }), "{at}");
        assert_eq!(dictation(&fx), Some(None));
        assert!(h.s.voice_result(job, text("late")).is_empty(), "{at}");
    }
    // Stop after the field became private: never transcribed.
    let mut h = voice(false);
    let (t, _) = recording(&h.key_toolbar("voice")).unwrap();
    let fx = h.key_toolbar("private");
    assert!(fx.contains(&Effect::VoiceCancel { ticket: t }) && transcription(&fx).is_none());
    assert!(h.s.voice_snapshot().is_none());
    // A password field: no recording.
    let mut h = voice(false);
    h.s.start_input(
        EditorProfile {
            kind: EditorKind::Password,
            ..TEXT
        },
        Utf16(0),
        Utf16(0),
        None,
        None,
        false,
    );
    assert!(recording(&h.key_toolbar("voice")).is_none());

    let mut old = voice(false);
    old.key_toolbar("voice");
    old.s.voice_pause();
    let snapshot = old.s.voice_snapshot().unwrap();
    let mut private = voice(false);
    private.key_toolbar("private");
    no_external_work(&private.s.voice_restore(&snapshot));
    assert!(private.s.voice_snapshot().is_none());
    let mut withdrawn = voice(false);
    withdrawn.s.voice_restore(&snapshot);
    let mut cfg = withdrawn.s.config().clone();
    cfg.voice.enabled = false;
    assert!(
        dictation(&withdrawn.s.set_config(cfg)) == Some(None),
        "voice off discards the draft"
    );
}

#[test]
fn disabled_voice_ignores_an_old_recovery_read() {
    let mut h = voice(false);
    let t = dictate(&mut h);
    answer(&mut h.s, t, text("private test phrase"));
    let snapshot = h.s.voice_snapshot().unwrap();
    let saved = h.s.voice_transcripts();
    let mut reopened = voice(false);
    let cfg = reopened.s.config().clone().with_voice_consent(false);
    reopened.s.set_config(cfg);
    reopened.s.voice_transcripts_restore(&saved);
    no_external_work(&reopened.s.voice_restore(&snapshot));
    assert!(reopened.s.voice_snapshot().is_none());
    assert_eq!(reopened.s.voice_transcripts(), "[]");
    assert!(panel(&mut reopened).recent.is_empty());
}

#[test]
fn switching_off_cloud_retires_transcription_and_pending_cleanup() {
    for offline in [false, true] {
        for saved_next in [false, true] {
            let mut h = voice(true);
            let t = dictate(&mut h);
            let (pending, outcome) = if saved_next {
                let fx = h.s.voice_result(t, text("Original words"));
                (saving(&fx).unwrap(), VoiceOutcome::Saved)
            } else {
                (t, text("Late words"))
            };
            let mut cfg = h.s.config().clone();
            if offline {
                cfg.voice.engine = "tiny".into();
            }
            let fx = h.s.set_config(cfg.with_voice_consent(offline));
            assert!(fx.contains(&Effect::VoiceCancel { ticket: pending }));
            assert!(h.s.voice_result(pending, outcome).is_empty());
        }
    }
}

#[test]
fn a_failed_skipped_timed_out_or_late_cleanup_keeps_the_saved_original() {
    for how in ["failed", "skipped", "timed out"] {
        // Frozen at the start: a later settings change does not apply.
        let mut h = voice(true);
        let t = dictate(&mut h);
        let fx = h.s.voice_result(t, text("Original words"));
        assert!(
            cleanup(&fx).is_none(),
            "the original is saved before its cleanup is sent"
        );
        let fx = h.s.voice_result(saving(&fx).unwrap(), VoiceOutcome::Saved);
        let (c, original) = cleanup(&fx).unwrap();
        assert_eq!(original, "Original words");
        let mut cfg = h.s.config().clone();
        cfg.voice.mode = "literal".into();
        h.s.set_config(cfg);
        let fx = match how {
            "failed" => h.s.voice_result(c, VoiceOutcome::Failed("refused".into())),
            "skipped" => act(&mut h.s, Skip),
            _ => h.s.timer(super::deadline(&fx, CLEANUP_TIMEOUT_MS), 0),
        };
        if how != "failed" {
            assert!(fx.contains(&Effect::VoiceCancel { ticket: c }), "{how}");
        }
        assert!(h.s.voice_result(c, text("late text")).is_empty());
        let mut field = Field::with("");
        host_insert(&mut h.s, &fx, &mut field);
        assert_eq!(field.text, "Original words", "{how}");
        assert!(h.s.voice_snapshot().is_none(), "{how}: inserted once");
    }
}

#[test]
fn dictation_keeps_formatting_choices_across_engines_the_bar_and_copy() {
    for engine in ["tiny", "parakeet", "whisper", "whistle", "cloud"] {
        for (capitals, period, expected) in [
            (true, true, "See you in five."),
            (true, false, "See you in five"),
            (false, true, "see you in five."),
            (false, false, "see you in five"),
        ] {
            let mut h = H::cfg(|c| {
                c.voice.engine = engine.into();
                c.voice.enabled = true;
                c.voice.consent_version = VOICE_CONSENT_VERSION;
                c.voice.sentence_capitals = capitals;
                c.voice.final_period = period;
            });
            let transcribe = dictate_and_leave(&mut h);
            let fx = answer(&mut h.s, transcribe, text(" See you in five. "));
            assert_eq!(waiting(&fx), expected, "{engine}");
            let recent = panel(&mut h).recent;
            assert_eq!(recent[0].preview, expected);
            let copy = h.s.voice_recent(recent[0].id, "copy", 0);
            assert_eq!(dictation(&copy), Some(None), "used: it stops waiting");
            assert!(
                copy.iter()
                    .any(|e| matches!(e, Effect::CopyTranscript { text } if text == expected))
            );
        }
    }
}

#[test]
fn each_version_is_formatted_once_and_the_original_stays_a_tap_away() {
    let mut h = voice(true);
    let mut cfg = h.s.config().clone();
    cfg.voice.final_period = false;
    cfg.voice.sentence_capitals = false;
    h.s.set_config(cfg);
    let t = dictate_and_leave(&mut h);
    let (clean, _) = cleanup(&answer(&mut h.s, t, text("On my way."))).unwrap();
    let mut cfg = h.s.config().clone();
    cfg.voice.final_period = true;
    cfg.voice.sentence_capitals = true;
    h.s.set_config(cfg);
    let fx = answer(&mut h.s, clean, text("On my way! Meet at five."));
    assert_eq!(waiting(&fx), "on my way! meet at five");
    let id = panel(&mut h).recent[0].id;
    for (version, shown) in [
        ("original", "on my way"),
        ("cleaned", "on my way! meet at five"),
    ] {
        let fx = h.s.voice_recent(id, "version", h.t);
        assert!(saving(&fx).is_some());
        let item = &panel_of(&fx).recent[0];
        assert_eq!(item.version.as_deref(), Some(version));
        assert_eq!(item.preview, shown);
        assert_eq!(waiting(&fx), shown);
    }
}

#[test]
fn stopping_transcription_keeps_the_recording_and_rejects_late_answers() {
    let mut h = voice(false);
    let first = dictate(&mut h);
    let stopped = act(&mut h.s, Stop);
    assert!(stopped.contains(&Effect::VoiceCancel { ticket: first }));
    assert_eq!(view(&stopped).tap, Some(Resume));
    assert!(h.s.voice_result(first, text("late")).is_empty());
    assert!(h.s.voice_snapshot().is_some());
    let second = transcription(&act(&mut h.s, Transcribe)).unwrap();
    assert_ne!(second, first);
    assert!(h.s.voice_result(first, text("even later")).is_empty());
    let fx = h.s.voice_result(second, text("Try again."));
    assert!(act(&mut h.s, Stop).is_empty(), "too late to stop");
    let saved = answer(&mut h.s, saving(&fx).unwrap(), VoiceOutcome::Saved);
    assert!(insert_request(&saved).is_some());
    assert!(h.s.voice_action(view(&stopped).draft, Stop).is_empty());
    assert!(h.s.voice_transcripts().contains("Try again."));
    assert!(!h.s.voice_transcripts().contains("late"));
}

#[test]
fn dictation_separates_words_at_both_ends_of_a_selection() {
    for (before, words, after, inserted) in [
        ("今", "天", "见", "天"),
        ("𠀀", "好", "啊", "好"),
        ("あ", "り", "がとう", "り"),
        ("「", "OK", "」。", "OK"),
        ("明天，", "OK", "！", "OK"),
        ("发", "email", "给我", " email "),
        ("go", "now", "please", " now "),
        ("go ", "now", " please", "now"),
        ("(", "hello", ")", "hello"),
        ("wait", ", really", "?", ", really"),
        ("tomorrow", "“yes”", "again", " “yes” "),
        ("He said \"hello", "there", "\"", " there"),
        ("He said 'hello", "there", "' today", " there"),
        ("He said \"", "hello", "\"", "hello"),
        ("He said \"hello\"", "again", "today", " again "),
        ("He said \"Go!\"", "Then left.", "", " Then left."),
        ("She asked 'Why?'", "I knew.", "", " I knew."),
        ("She said 'No.'", "Fine.", "", " Fine."),
        ("He said:", "\"Go!\"", "Then left.", " \"Go!\" "),
        ("He said:\"", "Go!", "\"", "Go!"),
        ("('", "hello", "')", "hello"),
        ("He said \"", "Go!", "\" today", "Go!"),
        ("He said \"Hi 🙂\"", "and left", "", " and left"),
        ("say", "\"yes\"", "again", " \"yes\" "),
        ("say", "hello", "\"there\"", " hello "),
        ("", "Jack", "'s car", "Jack"),
        ("", "we", "'ll go", "we"),
        ("", "they", "'re sure it's fine", "they"),
        ("", "Jack", "'s car is 'new'", "Jack"),
        ("", "Jack", "’s car", "Jack"),
        ("say", "hello", "'there'", " hello "),
        ("say", "hello", "'we'll talk later'", " hello "),
    ] {
        let mut h = voice(false);
        let t = dictate(&mut h);
        let ticket = insert_request(&answer(&mut h.s, t, text(words))).unwrap();
        let selection = Observed {
            before: Some(before.into()),
            after: Some(after.into()),
            sel_start: Utf16::of(before),
            sel_end: Utf16::of(&format!("{before}old")),
        };
        let fx = h.s.voice_insert_observed(ticket, Some(selection));
        assert_eq!(edits(&fx), [commit(inserted)], "{before}[{words}]{after}");
    }
}

#[test]
fn casual_messages_preserve_punctuation_acronyms_and_interior_case() {
    for (spoken, expected) in [
        ("Are we there?", "are we there?"),
        ("Great! I’ll tell Jo.", "great! I’ll tell Jo"),
        ("Wait... What?", "wait... what?"),
        ("Keep going…", "keep going…"),
        ("“Sounds good.”", "“sounds good”"),
        ("NASA called. Meet at HQ.", "NASA called. meet at HQ"),
        ("OpenAI. iOS. PhD.", "OpenAI. iOS. PhD"),
        ("Visit the U.S.", "visit the U.S."),
        ("Ask J. R.", "ask J. R."),
        ("J. R. called.", "J. R. called"),
        ("Ask J.\u{a0}R. Smith.", "ask J.\u{a0}R. Smith"),
        ("Ask J. R. Then go.", "ask J. R. Then go"),
        ("Talk to Dr. Smith tomorrow.", "talk to Dr. Smith tomorrow"),
        ("We flew to St. Louis.", "we flew to St. Louis"),
        ("The U.S. Army called.", "the U.S. Army called"),
        ("Dr. Lee went to Mt. Fuji.", "dr. Lee went to Mt. Fuji"),
        ("She said no. We left.", "she said no. we left"),
        ("Wait 10 ms. Try again.", "wait 10 ms. try again"),
        ("Go. Stop. Run!", "go. stop. run!"),
        ("Visit the U.S.\nSee Boston.", "visit the U.S.\nsee Boston"),
        ("Ship 1.2.3.", "ship 1.2.3"),
        ("今天见。", "今天见"),
        ("好的！", "好的！"),
        ("¿Qué pasa?", "¿qué pasa?"),
        ("İyi günler.", "iyi günler"),
        ("I can't. I'm sure.", "I can't. I'm sure"),
        ("你好。你好。", "你好。你好"),
        ("Åk hem.\nSes imorgon.", "åk hem.\nses imorgon"),
        ("...", "..."),
        (".", "."),
    ] {
        let mut h = H::cfg(|c| {
            c.voice.engine = "tiny".into();
            c.voice.enabled = true;
            c.voice.sentence_capitals = false;
            c.voice.final_period = false;
        });
        let t = dictate(&mut h);
        let fx = answer(&mut h.s, t, text(spoken));
        let mut field = Field::with("");
        host_insert(&mut h.s, &fx, &mut field);
        assert_eq!(field.text, expected, "{spoken}");
    }
}

#[test]
fn offline_progress_can_extend_only_an_advancing_transcription() {
    let mut h = H::cfg(|c| {
        c.voice.engine = "whisper".into();
        c.voice.enabled = true;
    });
    h.key_toolbar("voice");
    let start = press(&mut h);
    let ticket = transcription(&start).unwrap();
    let (timer, _) = super::timers(&start).next_back().unwrap();
    assert!(h.s.voice_progress(ticket + 1, 25).is_empty());
    let percent = |fx: &[Effect]| match view(fx).shows {
        Shows::Working { percent } => percent,
        other => panic!("{other:?}"),
    };
    assert_eq!(percent(&h.s.voice_progress(ticket, 25)), Some(25));
    for repeated in [0, 25, 17, 100, 255] {
        assert!(h.s.voice_progress(ticket, repeated).is_empty());
    }
    let extended = h.s.timer(timer, 0);
    assert!(!extended.contains(&Effect::VoiceCancel { ticket }));
    let next = super::deadline(&extended, TRANSCRIBE_TIMEOUT_MS);
    assert!(h.s.voice_progress(ticket, 25).is_empty());
    let stalled = h.s.timer(next, 0);
    assert!(stalled.contains(&Effect::VoiceCancel { ticket }));
    assert_eq!(view(&stalled).button, Some(Retry));
    let retry = act(&mut h.s, Retry);
    let fresh = transcription(&retry).unwrap();
    assert!(h.s.voice_progress(ticket, 88).is_empty());
    assert_eq!(percent(&retry), None);
    let mut timer = super::timers(&retry).next_back().unwrap().0;
    for now in [33, 66] {
        assert_eq!(percent(&h.s.voice_progress(fresh, now)), Some(now));
        timer = super::deadline(&h.s.timer(timer, 0), TRANSCRIBE_TIMEOUT_MS);
    }
    h.s.voice_progress(fresh, 99);
    assert!(
        h.s.timer(timer, 0)
            .contains(&Effect::VoiceCancel { ticket: fresh })
    );
}

#[test]
fn cloud_deadlines_never_accept_decoder_progress() {
    let mut h = voice(false);
    h.key_toolbar("voice");
    let start = press(&mut h);
    let ticket = transcription(&start).unwrap();
    assert!(h.s.voice_progress(ticket, 50).is_empty());
    let timer = super::deadline(&start, TRANSCRIBE_TIMEOUT_MS);
    assert!(
        h.s.timer(timer, 0)
            .contains(&Effect::VoiceCancel { ticket })
    );
}

#[test]
fn offline_deadlines_allow_a_full_recording_and_keep_a_timed_out_draft() {
    let imported = format!("local-small.en-487614201-{}", "ae".repeat(32));
    for engine in ["whisper", imported.as_str()] {
        let mut h = H::cfg(|c| {
            c.voice.engine = engine.into();
            c.voice.enabled = true;
        });
        h.key_toolbar("voice");
        let started = press(&mut h);
        let job = transcription(&started).unwrap();
        let (timer, delay) = super::timers(&started).next_back().unwrap();
        assert!(delay >= crate::voice_api::MAX_SECONDS * 1000);
        let expired = h.s.timer(timer, 0);
        assert!(expired.contains(&Effect::VoiceCancel { ticket: job }));
        assert!(!words(&view(&expired)).contains("provider"));
        assert!(h.s.voice_result(job, text("too late")).is_empty());
        let retry = transcription(&act(&mut h.s, Retry)).unwrap();
        assert_ne!(job, retry);
        let result = answer(&mut h.s, retry, text("retry worked"));
        assert!(insert_request(&result).is_some());
    }
}

#[test]
fn finishing_hands_off_only_the_current_recording_and_its_original_engine() {
    let mut h = H::cfg(|c| {
        c.voice.engine = "parakeet".into();
        c.voice.enabled = true;
    });
    let started = h.key_toolbar("voice");
    let (first, _) = recording(&started).unwrap();
    let record = |fx: &[Effect]| {
        let (ticket, _) = recording(fx).unwrap();
        let event = fx
            .iter()
            .find(|e| matches!(e, Effect::VoiceRecord { .. }))
            .unwrap();
        assert_eq!(serde_json::to_value(event).unwrap()["engine"], "parakeet");
        ticket
    };
    assert_eq!(record(&started), first);
    assert!(act(&mut h.s, Pause).contains(&Effect::VoicePause { ticket: first }));
    let mut config = h.s.config().clone();
    config.voice.sentence_capitals = false;
    h.s.set_config(config);
    let next = record(&act(&mut h.s, Resume));
    assert_ne!(first, next);
    let stop = press(&mut h);
    let job = transcription(&stop).unwrap();
    let handoff = |fx: &[Effect]| {
        let event = fx
            .iter()
            .find(|e| matches!(e, Effect::VoiceTranscribe { .. }))
            .unwrap();
        serde_json::to_value(event).unwrap()["recording"].clone()
    };
    assert_eq!(handoff(&stop), next);
    assert!(!stop.contains(&Effect::VoicePause { ticket: next }));
    answer(&mut h.s, job, VoiceOutcome::Failed("try again".into()));
    assert_eq!(handoff(&act(&mut h.s, Retry)), 0);
}
