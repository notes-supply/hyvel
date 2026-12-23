//! Dictation: the one unfinished draft and the recent transcripts.
//!
//! The host records into an encrypted journal, uploads and edits; the session
//! decides when, what the surface shows, and where a transcript may go:
//! automatically only into the field of an uninterrupted dictation (typing
//! meanwhile is fine), otherwise by a deliberate Insert into the field that is
//! current then, through the common editing pipeline.
//!
//! Every finished transcript (and its cleaned version) joins the bounded
//! list of recent transcripts and is saved durably (the host acknowledges
//! `VoiceSave`) before anything may insert it. It stays there, for a one-tap
//! insert or copy from the clipboard panel, until the user dismisses it, it
//! is pushed out by newer ones, or voice input is turned off: a failed,
//! misplaced or wrongly confirmed insertion never loses it.
//!
//! Every host job (recording, request, save, insertion, copy) carries the
//! draft's current ticket; a result for any other ticket changes nothing.
//! Request deadlines are session timers.

mod formatting;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::editing::{History, Origin};
use super::{EditorKind, Expected, Session, TimerPurpose};
use crate::config::{Config, VOICE_CONSENT_VERSION, Voice};
use crate::effect::{ClipItem, DictationView, Effect, ReviewView};
use crate::text::Utf16;
use crate::voice_api::{
    CLEANUP_TIMEOUT_MS, MAX_SECONDS, TRANSCRIBE_TIMEOUT_MS, valid_draft, valid_text,
};

/// Recent transcripts kept (newest first).
const MAX_TRANSCRIPTS: usize = 20;

#[derive(Clone, Debug, Default)]
struct Transcription {
    percent: u8,
    last_check: u8,
    extended_ms: u32,
}

impl Transcription {
    fn extend_if_advancing(&mut self) -> Option<u32> {
        if self.percent == self.last_check || self.extended_ms >= MAX_SECONDS * 1000 {
            return None;
        }
        let delay = TRANSCRIBE_TIMEOUT_MS.min(MAX_SECONDS * 1000 - self.extended_ms);
        self.last_check = self.percent;
        self.extended_ms += delay;
        Some(delay)
    }
}

#[derive(Clone, Debug)]
enum Phase {
    Recording,
    /// Capture stopped with the audio kept; why, when it was not a pause.
    Paused(Paused),
    Transcribing(Transcription),
    /// Transcript `id` is being saved; `clean`: its cleanup follows.
    Saving {
        id: u64,
        clean: bool,
    },
    /// Transcript `id`'s cleanup runs; its original is saved.
    Cleaning(u64),
    Review(Review),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paused {
    Held,
    /// Stopped before the microphone delivered a sample: nothing to transcribe.
    NothingRecorded,
    /// Transcribed to no text; the audio is kept.
    NoSpeech,
    /// The request failed; the audio is kept.
    Failed,
    /// At the length limit: it can only be transcribed.
    Full,
    /// The system gave the microphone to another app (a call): audio kept.
    Silenced,
}

/// A finished transcript; every version stays until it is dismissed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Transcript {
    /// The session clock is only comparable with this session's copies.
    #[serde(skip)]
    at_ms: Option<u64>,
    #[serde(skip)]
    id: u64,
    original: String,
    cleaned: Option<String>,
    edited: Option<String>,
    /// original | cleaned | edited
    version: String,
}

impl Transcript {
    fn text(&self) -> &str {
        match self.version.as_str() {
            "cleaned" => self.cleaned.as_deref(),
            "edited" => self.edited.as_deref(),
            _ => None,
        }
        .unwrap_or(&self.original)
    }

    fn valid(&self) -> bool {
        let versions = [
            Some(&self.original),
            self.cleaned.as_ref(),
            self.edited.as_ref(),
        ];
        versions.into_iter().flatten().all(|t| valid_draft(t))
            && matches!(self.version.as_str(), "original" | "cleaned" | "edited")
    }
}

/// The transcript the draft presents, and what is being done with it.
#[derive(Clone, Debug)]
struct Review {
    id: u64,
    attempt: Option<Attempt>,
    copying: bool,
}

impl Review {
    fn of(id: u64) -> Review {
        Review {
            id,
            attempt: None,
            copying: false,
        }
    }

    fn idle(&self) -> bool {
        self.attempt.is_none() && !self.copying
    }
}

/// One insertion into one editor; never carried to another field.
#[derive(Clone, Debug)]
struct Attempt {
    instance: u64,
    /// Inserting an uninterrupted dictation by itself (no review shown).
    auto: bool,
    /// Once committed: the mirror to restore if the editor refused it.
    rollback: Option<Box<Mirror>>,
}

/// The editor mirror before a voice commit.
#[derive(Clone, Debug)]
struct Mirror {
    sel: (Utf16, Utf16),
    before: Option<String>,
    after: Option<String>,
    tail: String,
    expected: VecDeque<Expected>,
    history: History,
}

/// The editor as the host observed it just before an insertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub sel_start: Utf16,
    pub sel_end: Utf16,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What a host job reported.
pub enum VoiceOutcome {
    /// Transcript or cleanup and the time it arrived on the session clock.
    Text(String, u64),
    /// The microphone, storage or provider failed (already sanitised).
    Failed(String),
    /// The journal holds no audio (it is never sent).
    Empty,
    /// Resuming found the journal at the length limit.
    Full,
    /// The recording stopped itself at the length limit.
    Limit,
    /// The system silenced the microphone while recording.
    Silenced,
    /// The transcripts are saved durably.
    Saved,
}

#[derive(Clone, Debug)]
struct Draft {
    /// Identity; the surface's actions name it.
    id: u64,
    /// The current host job.
    ticket: u64,
    /// Settings frozen at the start, through pause and restore.
    options: Voice,
    /// The field of an uninterrupted dictation; None once interrupted or restored.
    field: Option<u64>,
    /// Presented on the surface; otherwise behind the strip's voice button.
    open: bool,
    problem: Option<String>,
    phase: Phase,
}

impl Draft {
    /// A closed draft whose id is its first job's ticket.
    fn new(ticket: u64, options: Voice, field: Option<u64>, phase: Phase) -> Draft {
        Draft {
            id: ticket,
            ticket,
            options,
            field,
            open: false,
            problem: None,
            phase,
        }
    }
}

#[derive(Default)]
pub(super) struct VoiceState {
    draft: Option<Draft>,
    /// Newest first.
    transcripts: VecDeque<Transcript>,
    /// The projection last sent (None: resend).
    sent: Option<Option<DictationView>>,
}

impl VoiceState {
    pub(super) fn state_name(&self) -> &'static str {
        match self.draft.as_ref().map(|d| &d.phase) {
            None => "idle",
            Some(Phase::Recording) => "recording",
            Some(Phase::Paused(_)) => "paused",
            Some(Phase::Transcribing(_)) => "transcribing",
            Some(Phase::Saving { .. }) => "saving",
            Some(Phase::Cleaning(_)) => "cleaning",
            Some(Phase::Review(_)) => "review",
        }
    }

    fn transcript(&self, id: u64) -> Option<&Transcript> {
        self.transcripts.iter().find(|t| t.id == id)
    }

    fn transcript_mut(&mut self, id: u64) -> Option<&mut Transcript> {
        self.transcripts.iter_mut().find(|t| t.id == id)
    }

    fn review(&self) -> Option<&Review> {
        match &self.draft.as_ref()?.phase {
            Phase::Review(r) => Some(r),
            _ => None,
        }
    }

    /// The text the draft's review would insert or copy.
    fn review_text(&self) -> Option<String> {
        Some(self.transcript(self.review()?.id)?.text().to_string())
    }

    fn review_job(&mut self, ticket: u64) -> Option<&mut Review> {
        self.draft.as_ref().filter(|d| d.ticket == ticket)?;
        self.review_mut()
    }

    fn review_mut(&mut self) -> Option<&mut Review> {
        match &mut self.draft.as_mut()?.phase {
            Phase::Review(r) => Some(r),
            _ => None,
        }
    }
}

const NO_FIELD: &str = "No text field is ready. Tap the field, then Insert.";
const NOT_APPLIED: &str = "The app didn't accept the text. Try again, or Copy it.";
const SILENCED: &str = "The system gave the microphone to another app, such as a call. Your recording is kept; resume when it is free.";

impl Session {
    fn voice_allowed(&self, fx: &mut Vec<Effect>) -> bool {
        if !self.cfg.voice.enabled
            || (self.cfg.voice.engine == "cloud"
                && self.cfg.voice.consent_version < VOICE_CONSENT_VERSION)
        {
            let text = "Voice input is off. Choose an engine in Dictation.";
            fx.push(Effect::Notice { text: text.into() });
            fx.push(Effect::OpenSettings {
                page: "voice".into(),
            });
            return false;
        }
        if self.is_private() {
            let text = "Voice input is disabled in private mode and sensitive fields";
            fx.push(Effect::Notice { text: text.into() });
            return false;
        }
        self.editor.is_some()
    }

    /// A new job for the draft; older jobs' results become stale.
    fn voice_ticket(&mut self) -> u64 {
        let ticket = self.next_id();
        if let Some(d) = &mut self.voice.draft {
            d.ticket = ticket;
        }
        ticket
    }

    /// The microphone button: starts a dictation (shown in the suggestion
    /// row while the keys keep typing), stops a recording, or presents the
    /// existing draft on the surface (there is one unfinished dictation).
    pub(super) fn voice_toggle(&mut self, fx: &mut Vec<Effect>) {
        match self.voice.draft.as_ref().map(|d| &d.phase) {
            None => {
                if !self.voice_allowed(fx) {
                    return;
                }
                self.finalize_composition(fx);
                let ticket = self.next_id();
                self.voice.draft = Some(Draft::new(
                    ticket,
                    self.cfg.voice.clone(),
                    self.editor.as_ref().map(|e| e.instance),
                    Phase::Recording,
                ));
                fx.push(Effect::VoiceRecord {
                    ticket,
                    engine: self.cfg.voice.engine.clone(),
                    max_seconds: MAX_SECONDS,
                    resume: false,
                });
            }
            Some(Phase::Recording) => self.voice_transcribe(fx),
            Some(_) => {
                // The surface replaces the keys; settle the typed word first.
                self.finalize_composition(fx);
                if let Some(d) = &mut self.voice.draft {
                    d.open = true;
                }
            }
        }
        self.voice_changed(fx);
    }

    /// The recording strip's stop: never starts anything.
    pub(super) fn voice_stop_action(&mut self, fx: &mut Vec<Effect>) {
        if let Some(Phase::Recording) = self.voice.draft.as_ref().map(|d| &d.phase) {
            self.voice_toggle(fx);
        }
    }

    /// Capture stops (if it runs) and the whole journal is transcribed.
    fn voice_transcribe(&mut self, fx: &mut Vec<Effect>) {
        // Defence in depth: never hand audio over once the policy is private.
        if self.is_private() {
            return self.voice_cancel_internal(fx);
        }
        let Some(d) = &mut self.voice.draft else {
            return;
        };
        let recording = if matches!(d.phase, Phase::Recording) {
            d.ticket
        } else {
            0
        };
        (d.phase, d.problem) = (Phase::Transcribing(Transcription::default()), None);
        let deadline = if d.options.engine == "cloud" {
            TRANSCRIBE_TIMEOUT_MS
        } else {
            TRANSCRIBE_TIMEOUT_MS + MAX_SECONDS * 1000
        };
        let settings = settings(&d.options);
        let ticket = self.voice_ticket();
        fx.push(Effect::VoiceTranscribe {
            ticket,
            recording,
            settings,
        });
        self.schedule(TimerPurpose::Voice(ticket), deadline, fx);
    }

    /// Ends the draft without inserting it (discard, privacy, voice off):
    /// its capture or request is cancelled. Its transcript stays recent.
    pub(super) fn voice_cancel_internal(&mut self, fx: &mut Vec<Effect>) {
        if let Some(d) = &self.voice.draft {
            if !matches!(d.phase, Phase::Review(_)) {
                fx.push(Effect::VoiceCancel { ticket: d.ticket });
            }
            self.voice_retire(fx);
        }
    }

    /// Voice input turned off: the draft and every saved transcript go.
    pub(super) fn voice_forget(&mut self, fx: &mut Vec<Effect>) {
        self.voice_cancel_internal(fx);
        if !self.voice.transcripts.is_empty() {
            self.voice.transcripts.clear();
            self.voice_persist(fx);
        }
    }

    /// The transcripts changed outside a dictation's own save: the host saves
    /// them (its acknowledgement names no job and changes nothing).
    fn voice_persist(&mut self, fx: &mut Vec<Effect>) {
        let ticket = self.next_id();
        fx.push(Effect::VoiceSave { ticket });
    }

    fn voice_retire(&mut self, fx: &mut Vec<Effect>) {
        self.voice.draft = None;
        self.voice_changed(fx);
    }

    fn voice_changed(&mut self, fx: &mut Vec<Effect>) {
        self.push_dictation(fx);
        self.push_status(fx);
    }

    /// Losing the view or field pauses capture, not the work. The result
    /// then needs a deliberate Insert, and an insertion in progress is
    /// abandoned, never carried to another field.
    pub(super) fn voice_on_editor_gone(&mut self, fx: &mut Vec<Effect>) {
        let Some(d) = &mut self.voice.draft else {
            return;
        };
        d.field = None;
        match &mut d.phase {
            Phase::Recording => {
                fx.push(Effect::VoicePause { ticket: d.ticket });
                d.phase = Phase::Paused(Paused::Held);
            }
            Phase::Review(r) => r.attempt = None,
            _ => {}
        }
        self.voice_changed(fx);
    }

    /// The host stops capture for an interruption (view finished, teardown).
    pub fn voice_pause(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.voice_on_editor_gone(&mut fx);
        fx
    }

    /// Back to the keyboard: the draft continues behind the voice button
    /// (a recording keeps recording while the user types) and its result
    /// still goes to its field, at the cursor as it is then.
    pub fn voice_close(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(d) = &mut self.voice.draft {
            d.open = false;
            self.voice_changed(&mut fx);
        }
        fx
    }

    /// The editor changed: an insertion in progress is abandoned and the
    /// projection is resent for the new editor (views may be recreated).
    pub(super) fn voice_editor_changed(&mut self, fx: &mut Vec<Effect>) {
        if let Some(r) = self.voice.review_mut() {
            r.attempt = None;
        }
        self.voice_show_into(fx);
    }

    /// Resend the projection (after local editing, or to recreated views).
    pub fn voice_show(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.voice_show_into(&mut fx);
        fx
    }

    fn voice_show_into(&mut self, fx: &mut Vec<Effect>) {
        self.voice.sent = None;
        self.push_dictation(fx);
    }

    /// An action on the surface of draft `draft`; an older view's actions do
    /// nothing. `text`: an edit's text.
    pub fn voice_action(&mut self, draft: u64, action: &str, text: Option<String>) -> Vec<Effect> {
        let mut fx = Vec::new();
        let private = self.is_private();
        let Some(d) = self.voice.draft.as_mut().filter(|d| d.id == draft) else {
            return fx;
        };
        match (action, &mut d.phase) {
            // Discarding a transcript dismisses it from the recent ones too.
            ("discard", Phase::Review(r)) => {
                let id = r.id;
                self.voice.transcripts.retain(|t| t.id != id);
                self.voice_retire(&mut fx);
                self.voice_persist(&mut fx);
            }
            ("discard", _) => self.voice_cancel_internal(&mut fx),
            // Pause on the surface: nothing left the field, so it is no interruption.
            ("pause", Phase::Recording) => {
                fx.push(Effect::VoicePause { ticket: d.ticket });
                d.phase = Phase::Paused(Paused::Held);
                self.voice_changed(&mut fx);
            }
            ("stop_transcription", Phase::Transcribing(_)) => {
                fx.push(Effect::VoiceCancel { ticket: d.ticket });
                d.phase = Phase::Paused(Paused::Held);
                self.voice_changed(&mut fx);
            }
            ("resume" | "transcribe", Phase::Paused(why)) => {
                let resume = action == "resume";
                let unusable = if resume {
                    Paused::Full
                } else {
                    Paused::NothingRecorded
                };
                if *why == unusable || !self.voice_allowed(&mut fx) {
                    return fx;
                }
                let Some(d) = &mut self.voice.draft else {
                    return fx;
                };
                d.problem = None;
                if resume {
                    d.phase = Phase::Recording;
                    let engine = d.options.engine.clone();
                    let ticket = self.voice_ticket();
                    fx.push(Effect::VoiceRecord {
                        ticket,
                        engine,
                        max_seconds: MAX_SECONDS,
                        resume: true,
                    });
                } else {
                    self.voice_transcribe(&mut fx);
                }
                self.voice_changed(&mut fx);
            }
            // The saved original is used now; only that cleanup request is cancelled.
            ("skip_cleanup", Phase::Cleaning(id)) => {
                let id = *id;
                fx.push(Effect::VoiceCancel { ticket: d.ticket });
                self.voice_reviewed(id, None, &mut fx);
            }
            ("insert", Phase::Review(_)) => {
                self.voice_begin_insert(false, &mut fx);
                self.voice_changed(&mut fx);
            }
            ("copy", Phase::Review(r)) if r.idle() && !private => {
                r.copying = true;
                d.problem = None;
                self.voice_copy(&mut fx);
            }
            // The local editor shows the edit; the next projection carries it.
            ("edit", Phase::Review(r)) if r.idle() => {
                let (id, text) = (r.id, text.filter(|t| valid_draft(t)));
                if let Some(text) = text {
                    d.problem = None;
                    if let Some(t) = self.voice.transcript_mut(id) {
                        (t.edited, t.version) = (Some(text), "edited".into());
                    }
                    self.voice_persist(&mut fx);
                }
            }
            ("original" | "cleaned" | "edited", Phase::Review(r)) if r.idle() => {
                d.problem = None;
                let id = r.id;
                if let Some(t) = self.voice.transcript_mut(id) {
                    let exists = match action {
                        "cleaned" => t.cleaned.is_some(),
                        "edited" => t.edited.is_some(),
                        _ => true,
                    };
                    if exists {
                        t.version = action.into();
                    }
                }
                self.voice_persist(&mut fx);
                self.push_dictation(&mut fx);
            }
            _ => {}
        }
        fx
    }

    /// The recent transcripts, for one-tap insert, copy or dismiss (the
    /// clipboard panel). Not in private or password fields. Insert and copy
    /// present the transcript as the draft's review, so a failure shows there.
    pub fn voice_recent(&mut self, id: u64, action: &str, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        let busy = self.voice.draft.is_some() && self.voice.review().is_none();
        if self.clips_locked() {
            return fx;
        }
        let usable = self.voice.transcript(id).is_some() && !self.is_private();
        match action {
            // The panel shows the list as it is now.
            "dismiss" => {
                if usable {
                    self.voice.transcripts.retain(|t| t.id != id);
                    self.voice_persist(&mut fx);
                }
                if self.voice.review().is_some_and(|r| r.id == id) {
                    self.voice_retire(&mut fx);
                }
                fx.push(self.clipboard_view(now_ms));
            }
            "insert" | "copy" if usable && !busy => {
                let options = self.cfg.voice.clone();
                let ticket = self.next_id();
                let review = Review {
                    copying: action == "copy",
                    ..Review::of(id)
                };
                let phase = Phase::Review(review);
                self.voice.draft = Some(Draft::new(ticket, options, None, phase));
                if action == "copy" {
                    self.voice_copy(&mut fx);
                } else {
                    self.voice_begin_insert(false, &mut fx);
                }
                self.voice_changed(&mut fx);
            }
            "insert" | "copy" if busy => {
                fx.push(Effect::Notice {
                    text: "Finish the current dictation first".into(),
                });
            }
            _ => {}
        }
        fx
    }

    pub(super) fn voice_items(&self, now_ms: u64) -> impl Iterator<Item = ClipItem> {
        self.voice
            .transcripts
            .iter()
            .filter(|_| !self.is_private())
            .map(move |t| ClipItem {
                id: t.id,
                preview: super::clipboard::preview(t.text()),
                age_ms: t.at_ms.map(|at| now_ms.saturating_sub(at)),
                dictation: true,
                sensitive: false,
                link: None,
                editable: false,
            })
    }

    fn voice_copy(&mut self, fx: &mut Vec<Effect>) {
        if let Some(text) = self.voice.review_text() {
            let ticket = self.voice_ticket();
            fx.push(Effect::CopyTranscript { ticket, text });
            self.push_dictation(fx);
        }
    }

    /// A new recent transcript, saved before anything else happens to it.
    fn voice_save(&mut self, original: String, at_ms: u64, clean: bool, fx: &mut Vec<Effect>) {
        let id = self.next_id();
        self.voice.transcripts.push_front(Transcript {
            id,
            at_ms: Some(at_ms),
            original,
            cleaned: None,
            edited: None,
            version: "original".into(),
        });
        self.voice.transcripts.truncate(MAX_TRANSCRIPTS);
        self.voice_save_version(id, clean, fx);
    }

    pub fn voice_progress(&mut self, ticket: u64, percent: u8) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(d) = &mut self.voice.draft
            && d.ticket == ticket
            && d.options.engine != "cloud"
            && let Phase::Transcribing(job) = &mut d.phase
            && percent > job.percent
            && percent < 100
        {
            job.percent = percent;
            self.push_dictation(&mut fx);
        }
        fx
    }

    /// The result of the draft's current job (recording, transcription,
    /// save or cleanup). Any other ticket is stale and changes nothing.
    pub fn voice_result(&mut self, ticket: u64, outcome: VoiceOutcome) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(d) = self.voice.draft.as_mut().filter(|d| d.ticket == ticket) else {
            return fx;
        };
        let (paused, problem) = match (&d.phase, outcome) {
            (Phase::Recording, VoiceOutcome::Limit) => {
                self.voice_transcribe(&mut fx);
                self.voice_changed(&mut fx);
                return fx;
            }
            (Phase::Recording, VoiceOutcome::Full) => (
                Paused::Full,
                "This recording is at its length limit.".into(),
            ),
            (Phase::Recording, VoiceOutcome::Silenced) => (Paused::Silenced, SILENCED.into()),
            (Phase::Recording, VoiceOutcome::Failed(reason)) => {
                d.field = None;
                (Paused::Held, reason)
            }
            (Phase::Transcribing(_), VoiceOutcome::Empty) => {
                (Paused::NothingRecorded, "Nothing was recorded.".into())
            }
            (Phase::Transcribing(_), VoiceOutcome::Failed(reason)) => {
                d.field = None;
                (
                    Paused::Failed,
                    format!(
                        "Couldn't transcribe: {}.",
                        reason.trim().trim_end_matches('.')
                    ),
                )
            }
            (Phase::Transcribing(_), VoiceOutcome::Text(text, _)) if text.trim().is_empty() => {
                (Paused::NoSpeech, "No speech was recognized.".into())
            }
            (Phase::Transcribing(_), VoiceOutcome::Text(text, at_ms)) => {
                let clean = d.options.engine == "cloud" && d.options.mode == "clean";
                let original = d.options.format_transcript(&text);
                self.voice_save(original, at_ms, clean, &mut fx);
                return fx;
            }
            (&Phase::Saving { id, clean }, outcome) => {
                let saved = matches!(outcome, VoiceOutcome::Saved);
                let original = self
                    .voice
                    .transcripts
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.original.clone());
                let original = original.unwrap_or_default();
                if saved && clean {
                    // The original is saved: now its cleanup may be sent.
                    let settings = settings(&d.options);
                    d.phase = Phase::Cleaning(id);
                    let ticket = self.voice_ticket();
                    fx.push(Effect::VoiceClean {
                        ticket,
                        settings,
                        text: original,
                    });
                    self.schedule(TimerPurpose::Voice(ticket), CLEANUP_TIMEOUT_MS, &mut fx);
                    self.voice_changed(&mut fx);
                } else if saved {
                    self.voice_reviewed(id, None, &mut fx);
                } else {
                    // Kept in memory and shown: never inserted unsaved by itself.
                    d.field = None;
                    let problem =
                        "Couldn't save the transcript. It's kept here: Insert or Copy it.";
                    self.voice_reviewed(id, Some(problem), &mut fx);
                }
                return fx;
            }
            (&Phase::Cleaning(id), outcome) => {
                match outcome {
                    VoiceOutcome::Text(clean, _) if valid_text(&clean) => {
                        let clean = d.options.format_transcript(&clean);
                        if let Some(t) = self.voice.transcript_mut(id) {
                            (t.cleaned, t.version) = (Some(clean), "cleaned".into());
                        }
                        self.voice_save_version(id, false, &mut fx);
                    }
                    _ => self.voice_reviewed(
                        id,
                        Some("Cleanup unavailable; using original transcript"),
                        &mut fx,
                    ),
                }
                return fx;
            }
            _ => return fx,
        };
        d.phase = Phase::Paused(paused);
        self.voice_problem(problem);
        self.voice_changed(&mut fx);
        fx
    }

    /// Both original and cleaned transcripts must be saved before insertion.
    fn voice_save_version(&mut self, id: u64, clean: bool, fx: &mut Vec<Effect>) {
        if let Some(d) = &mut self.voice.draft {
            d.phase = Phase::Saving { id, clean };
        }
        let ticket = self.voice_ticket();
        fx.push(Effect::VoiceSave { ticket });
        self.voice_changed(fx);
    }

    /// A request's deadline: the transcription failed, or the cleanup's
    /// saved original is used. The request itself is cancelled.
    pub(super) fn voice_deadline(&mut self, ticket: u64, fx: &mut Vec<Effect>) {
        let Some(d) = self.voice.draft.as_mut().filter(|d| d.ticket == ticket) else {
            return;
        };
        match d.phase {
            Phase::Transcribing(ref mut job) => {
                if let Some(delay) = job.extend_if_advancing() {
                    self.schedule(TimerPurpose::Voice(ticket), delay, fx);
                    return;
                }
                fx.push(Effect::VoiceCancel { ticket });
                (d.field, d.phase) = (None, Phase::Paused(Paused::Failed));
                let message = if d.options.engine == "cloud" {
                    "Couldn't transcribe: the provider did not answer in time."
                } else {
                    "Transcription took too long. Your recording is saved. Try again."
                };
                self.voice_problem(message.into());
                self.voice_changed(fx);
            }
            Phase::Cleaning(id) => {
                fx.push(Effect::VoiceCancel { ticket });
                self.voice_reviewed(id, Some("Cleanup timed out; using original transcript"), fx);
            }
            _ => {}
        }
    }

    /// Shown on the surface, or on the suggestion row's dictation line.
    fn voice_problem(&mut self, text: String) {
        if let Some(d) = &mut self.voice.draft {
            d.problem = Some(text);
        }
    }

    /// Saved transcript `id` is ready: an uninterrupted dictation inserts it
    /// into its field; otherwise it waits for review.
    fn voice_reviewed(&mut self, id: u64, problem: Option<&str>, fx: &mut Vec<Effect>) {
        let Some(d) = &mut self.voice.draft else {
            return;
        };
        (d.phase, d.problem) = (Phase::Review(Review::of(id)), None);
        if d.field.is_some_and(|f| self.voice_target_safe(f)) {
            if let Some(p) = problem {
                fx.push(Effect::Notice { text: p.into() });
            }
            self.voice_begin_insert(true, fx);
        } else if let Some(p) = problem {
            // The row says the transcript is ready; a problem goes with it.
            self.voice_problem(p.into());
        }
        self.voice_changed(fx);
    }

    /// The editor `instance` is current and may take inserted text.
    fn voice_target_safe(&self, instance: u64) -> bool {
        let current = self
            .editor
            .as_ref()
            .is_some_and(|e| e.instance == instance && e.profile.kind != EditorKind::Password);
        current && !self.is_private()
    }

    /// Where an insertion would go now: the field of an uninterrupted
    /// dictation, otherwise the current one; None when that is not safe.
    fn voice_target(&self, d: &Draft) -> Option<u64> {
        d.field
            .or(self.editor.as_ref().map(|e| e.instance))
            .filter(|&i| self.voice_target_safe(i))
    }

    /// One insertion of the selected text; the host first observes the editor.
    fn voice_begin_insert(&mut self, auto: bool, fx: &mut Vec<Effect>) {
        let Some(d) = &self.voice.draft else { return };
        let Phase::Review(r) = &d.phase else { return };
        if !r.idle() {
            return; // a repeated tap joins the insertion in progress
        }
        let empty = self.voice.review_text().is_none_or(|t| t.trim().is_empty());
        let Some(instance) = self.voice_target(d).filter(|_| !empty) else {
            let problem = if empty {
                "The transcript is empty; nothing to insert."
            } else {
                NO_FIELD
            };
            if let Some(d) = &mut self.voice.draft {
                d.open = true;
            }
            return self.voice_problem(problem.into());
        };
        self.finalize_composition(fx);
        let ticket = self.voice_ticket();
        if let Some(d) = &mut self.voice.draft
            && let Phase::Review(r) = &mut d.phase
        {
            d.problem = None;
            r.attempt = Some(Attempt {
                instance,
                auto,
                rollback: None,
            });
        }
        fx.push(Effect::VoiceInsert { ticket });
    }

    /// The review whose insertion attempt is `ticket`.
    fn voice_attempt(&mut self, ticket: u64) -> Option<&mut Review> {
        self.voice
            .review_job(ticket)
            .filter(|r| r.attempt.is_some())
    }

    /// Step two: the host checked the editor (`observed` None: unusable) and
    /// read it as it is now. The session adopts that, so a stale mirror can
    /// neither reject nor misplace the insertion, then commits and asks for
    /// confirmation.
    pub fn voice_insert_observed(
        &mut self,
        ticket: u64,
        observed: Option<Observed>,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(r) = self.voice_attempt(ticket) else {
            return fx;
        };
        let Some(Attempt {
            instance,
            rollback: None,
            ..
        }) = r.attempt
        else {
            return fx;
        };
        let text = self.voice.review_text().unwrap_or_default();
        match observed {
            Some(o) if self.voice_target_safe(instance) => {
                // Raw editors are streams: the connection was checked, but
                // their composing buffer is no document or cursor.
                let raw = self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.profile.kind == EditorKind::Raw);
                let text = if raw {
                    text
                } else {
                    self.adopt_observation(o, &text)
                };
                let rollback = self.mirror();
                self.insert(&text, Origin::Voice, &mut fx);
                fx.push(Effect::VoiceInsertCheck { ticket });
                if let Some(Review {
                    attempt: Some(a), ..
                }) = self.voice_attempt(ticket)
                {
                    a.rollback = Some(Box::new(rollback));
                }
            }
            _ => self.voice_insert_failed(NO_FIELD),
        }
        self.voice_changed(&mut fx);
        fx
    }

    /// Step three: whether the editor applied the batch with the commit.
    /// Only an applied commit retires the draft. An app may still have
    /// filtered or dropped it unseen: the transcript stays recent for that.
    pub fn voice_insert_checked(&mut self, ticket: u64, applied: bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        let committed = self
            .voice_attempt(ticket)
            .and_then(|r| r.attempt.as_ref()?.rollback.clone());
        let Some(rollback) = committed else {
            return fx;
        };
        if applied {
            self.voice_retire(&mut fx);
            return fx;
        }
        self.restore_mirror(*rollback);
        self.voice_insert_failed(NOT_APPLIED);
        fx.push(Effect::ReadContext);
        self.voice_changed(&mut fx);
        fx
    }

    fn voice_insert_failed(&mut self, problem: &str) {
        if let Some(d) = &mut self.voice.draft
            && let Phase::Review(r) = &mut d.phase
        {
            r.attempt = None;
            d.open = true; // a failed automatic insertion shows its review
            d.problem = Some(problem.into());
        }
    }

    /// The clipboard took the transcript (Copy closes the draft) or refused it.
    pub fn voice_copy_result(&mut self, ticket: u64, success: bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(r) = self.voice.review_job(ticket).filter(|r| r.copying) {
            r.copying = false;
            if success {
                self.voice_retire(&mut fx);
            } else {
                self.push_dictation(&mut fx);
            }
        }
        fx
    }

    /// Adopt the editor as the host just observed it, and return the text
    /// spaced for it. A moved selection is an external change.
    fn adopt_observation(&mut self, o: Observed, text: &str) -> String {
        // Our own composition is authoritative until it is finalized.
        if let Some(ed) = &mut self.editor
            && ed.composing.is_none()
            && ed.profile.kind != EditorKind::Password
        {
            let moved = (ed.sel_start, ed.sel_end) != (o.sel_start, o.sel_end);
            if moved {
                self.stats.external_selection_changes += 1;
                (ed.sel_start, ed.sel_end) = (o.sel_start, o.sel_end);
                (ed.cursor_relocated, ed.key_edit_pending) = (false, false);
                (ed.before, ed.after) = (None, None);
                ed.expected.clear();
                ed.tail.clear();
            }
            if o.before.is_some() {
                (ed.before, ed.after) = (o.before, o.after);
                ed.tail.clear();
            }
            if moved {
                self.edit.invalidate_prediction();
                self.edit.clear_history();
            }
        }
        let ed = self.editor.as_ref();
        let before = ed.and_then(|e| e.before.as_deref()).unwrap_or_default();
        let after = ed.and_then(|e| e.after.as_deref()).unwrap_or_default();
        formatting::insertion(before, text, after)
    }

    fn mirror(&self) -> Mirror {
        let ed = self.editor.as_ref();
        Mirror {
            sel: ed.map_or((Utf16(0), Utf16(0)), |e| (e.sel_start, e.sel_end)),
            before: ed.and_then(|e| e.before.clone()),
            after: ed.and_then(|e| e.after.clone()),
            tail: ed.map(|e| e.tail.clone()).unwrap_or_default(),
            expected: ed.map(|e| e.expected.clone()).unwrap_or_default(),
            history: self.edit.history(),
        }
    }

    /// The commit did not happen: the mirror and history are as before it.
    fn restore_mirror(&mut self, m: Mirror) {
        self.edit.restore_history(m.history);
        if let Some(ed) = &mut self.editor {
            (ed.sel_start, ed.sel_end) = m.sel;
            (ed.before, ed.after, ed.tail, ed.expected) = (m.before, m.after, m.tail, m.expected);
        }
    }

    /// The document is not what the keyboard believes; reread it.
    pub(super) fn forget_mirror_text(&mut self) {
        self.edit.clear_history();
        if let Some(ed) = &mut self.editor {
            (ed.before, ed.after) = (None, None);
            ed.tail.clear();
            ed.expected.clear();
        }
    }

    pub(super) fn push_dictation(&mut self, fx: &mut Vec<Effect>) {
        // An automatic insertion keeps the processing view; the review
        // appears only if that insertion does not complete.
        if self
            .voice
            .review()
            .and_then(|r| r.attempt.as_ref())
            .is_some_and(|a| a.auto)
        {
            return;
        }
        let view = self.voice.draft.as_ref().map(|d| self.dictation_view(d));
        if self.voice.sent.as_ref() != Some(&view) {
            self.voice.sent = Some(view.clone());
            fx.push(Effect::Dictation { view });
        }
    }

    fn dictation_view(&self, d: &Draft) -> DictationView {
        let review = match &d.phase {
            Phase::Review(r) => self.voice.transcript(r.id).map(|t| ReviewView {
                text: t.text().into(),
                original: t.original.clone(),
                cleaned: t.cleaned.clone(),
                edited: t.edited.clone(),
                version: version(&t.version),
                blocked: if t.text().trim().is_empty() {
                    Some("empty")
                } else if self.is_private() {
                    Some("private")
                } else {
                    self.voice_target(d).is_none().then_some("field")
                },
                inserting: r.attempt.is_some(),
                copying: r.copying,
            }),
            _ => None,
        };
        let outcome = match d.phase {
            Phase::Paused(Paused::NothingRecorded) => Some("nothing_recorded"),
            Phase::Paused(Paused::NoSpeech) => Some("no_speech"),
            Phase::Paused(Paused::Failed) => Some("failed"),
            Phase::Paused(Paused::Full) => Some("full"),
            Phase::Paused(Paused::Silenced) => Some("silenced"),
            _ => None,
        };
        let phase = self.voice.state_name();
        DictationView {
            draft: d.id,
            phase,
            percent: match &d.phase {
                Phase::Transcribing(job) if job.percent > 0 => Some(job.percent),
                _ => None,
            },
            outcome,
            open: d.open,
            problem: d.problem.clone(),
            review,
        }
    }

    /// The durable draft: settings and its transcript's text, no field,
    /// cursor, key or insertion. Reopening never restarts a request or the
    /// microphone.
    pub fn voice_snapshot(&self) -> Option<String> {
        let d = self.voice.draft.as_ref()?;
        let id = match &d.phase {
            Phase::Saving { id, .. } | Phase::Cleaning(id) | Phase::Review(Review { id, .. }) => {
                Some(*id)
            }
            _ => None,
        };
        let t = id.and_then(|id| self.voice.transcript(id));
        let recovery = Recovery {
            version: 2,
            phase: if t.is_some() { "review" } else { "audio" }.into(),
            options: d.options.clone(),
            original: t.map(|t| t.original.clone()).unwrap_or_default(),
            cleaned: t.and_then(|t| t.cleaned.clone()),
            edited: t.and_then(|t| t.edited.clone()),
            text: t.map(|t| t.text().to_string()).unwrap_or_default(),
        };
        serde_json::to_string(&recovery).ok()
    }

    /// The recent transcripts, as the host saves them (no ids).
    pub fn voice_transcripts(&self) -> String {
        serde_json::to_string(&self.voice.transcripts).unwrap_or_default()
    }

    /// The saved recent transcripts, before any draft is restored. Unusable
    /// entries are dropped; the list stays bounded.
    pub fn voice_transcripts_restore(&mut self, saved: &str) {
        if !self.cfg.voice.enabled {
            return;
        }
        let Ok(list) = serde_json::from_str::<Vec<Transcript>>(saved) else {
            return;
        };
        for mut t in list
            .into_iter()
            .filter(Transcript::valid)
            .take(MAX_TRANSCRIPTS)
        {
            t.id = self.next_id();
            self.voice.transcripts.push_back(t);
        }
        self.voice.transcripts.truncate(MAX_TRANSCRIPTS);
    }

    /// A saved draft, paused or in review, always needing a deliberate Insert.
    pub fn voice_restore(&mut self, snapshot: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        if !self.cfg.voice.enabled || self.is_private() || self.voice.draft.is_some() {
            return fx;
        }
        let Some(r) = Recovery::parse(snapshot) else {
            fx.push(Effect::Notice {
                text: "Interrupted dictation could not be recovered".into(),
            });
            return fx;
        };
        if r.options.engine != self.cfg.voice.engine {
            fx.push(Effect::Notice {
                text: "The draft belongs to another dictation engine".into(),
            });
            return fx;
        }
        let phase = if r.phase == "audio" {
            Phase::Paused(Paused::Held)
        } else {
            let version = if r.edited.as_ref() == Some(&r.text) {
                "edited"
            } else if r.cleaned.as_ref() == Some(&r.text) {
                "cleaned"
            } else {
                "original"
            };
            let restored = Transcript {
                id: 0,
                at_ms: None,
                original: r.original,
                cleaned: r.cleaned,
                edited: r.edited,
                version: version.into(),
            };
            let same = |t: &&mut Transcript| {
                t.original == restored.original && t.cleaned == restored.cleaned
            };
            let id = match self.voice.transcripts.iter_mut().find(same) {
                Some(t) => {
                    (t.edited, t.version) = (restored.edited, restored.version);
                    t.id
                }
                None => {
                    let id = self.next_id();
                    self.voice
                        .transcripts
                        .push_front(Transcript { id, ..restored });
                    self.voice.transcripts.truncate(MAX_TRANSCRIPTS);
                    id
                }
            };
            self.voice_persist(&mut fx);
            Phase::Review(Review::of(id))
        };
        let id = self.next_id();

        self.voice.draft = Some(Draft {
            open: true,
            ..Draft::new(id, r.options, None, phase)
        });
        self.voice_changed(&mut fx);
        fx
    }
}

fn version(name: &str) -> &'static str {
    match name {
        "cleaned" => "cleaned",
        "edited" => "edited",
        _ => "original",
    }
}

/// The frozen dictation options as the settings the host's requests use.
fn settings(v: &Voice) -> String {
    Config {
        voice: v.clone(),
        ..Config::default()
    }
    .to_json()
}

/// The durable draft's format.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recovery {
    version: u32,
    /// audio | review
    phase: String,
    options: Voice,
    original: String,
    cleaned: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edited: Option<String>,
    /// The selected version's text.
    text: String,
}

impl Recovery {
    fn parse(snapshot: &str) -> Option<Recovery> {
        if snapshot.len() > 512 * 1024 {
            return None;
        }
        let r: Recovery = serde_json::from_str(snapshot).ok()?;
        let versions = [Some(&r.original), r.cleaned.as_ref(), r.edited.as_ref()];
        let audio = r.phase == "audio"
            && r.original.is_empty()
            && r.text.is_empty()
            && r.cleaned.is_none()
            && r.edited.is_none();
        let review = r.phase == "review" && versions.contains(&Some(&r.text));
        let valid = r.version == 2
            && versions
                .into_iter()
                .flatten()
                .chain([&r.text])
                .all(|t| valid_draft(t));
        (valid && (audio || review) && r.options.problem().is_none()).then_some(r)
    }
}
