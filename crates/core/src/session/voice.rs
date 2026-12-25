//! Dictation: the one unfinished draft and the recent transcripts.
//!
//! The host records into an encrypted journal, uploads and edits; the session
//! decides when, what the bar shows and offers, and where a transcript may go:
//! automatically only into the field it was last asked for in (typing
//! meanwhile is fine), otherwise by a deliberate Insert into the field that is
//! current then, through the common editing pipeline.
//!
//! Every finished transcript (and its cleaned version) joins the bounded
//! list of recent transcripts and is saved durably (the host acknowledges
//! `VoiceSave`) before anything may insert it. It stays there, for a one-tap
//! insert or copy from the clipboard panel, until the user dismisses it, it
//! is pushed out by newer ones, or voice input is turned off: a failed,
//! misplaced or wrongly confirmed insertion never loses it. The host keeps
//! the draft's files as long as there is a draft, and `voice_retire` ends one
//! only once its transcript is saved.
//!
//! [`Session::dictation`] is the one table of what each state shows and
//! offers; an action it does not offer does nothing.
//!
//! Every host job (recording, request, save, insertion) carries the
//! draft's current ticket; a result for any other ticket changes nothing.
//! Request deadlines are session timers.

mod formatting;

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::editing::{History, Origin};
use super::{EditorKind, Expected, Session, TimerPurpose};
use crate::config::{Config, VOICE_CONSENT_VERSION, Voice};
use crate::effect::{ClipItem, DictationAction, DictationView, Effect, Shows};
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
    /// Capture stopped with the audio kept; `problem` says what went wrong,
    /// if anything did.
    Paused {
        next: Next,
        problem: Option<String>,
    },
    Transcribing(Transcription),
    /// Transcript `id` is being saved.
    Saving {
        id: u64,
        then: Then,
    },
    /// Transcript `id`'s cleanup runs; its original is saved.
    Cleaning(u64),
    Review(Review),
}

/// What a saved transcript is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Clean,
    Insert,
    /// The user put it away: it only had to be kept.
    Close,
}

impl Phase {
    fn failed(next: Next, problem: impl Into<String>) -> Phase {
        let problem = Some(problem.into());
        Phase::Paused { next, problem }
    }

    fn held(next: Next) -> Phase {
        Phase::Paused {
            next,
            problem: None,
        }
    }
}

/// What the button does with a kept recording.
#[derive(Clone, Copy, Debug)]
enum Next {
    Transcribe,
    /// Transcribed to no text: more speech helps, the same audio does not.
    Resume,
    /// The request failed.
    Retry,
}

/// A finished transcript; both versions stay until it is dismissed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Transcript {
    /// The session clock is only comparable with this session's copies.
    #[serde(skip)]
    at_ms: Option<u64>,
    #[serde(skip)]
    id: u64,
    /// In the host's file; otherwise the draft's files are its only copy.
    #[serde(skip)]
    saved: bool,
    original: String,
    cleaned: Option<String>,
    /// original | cleaned
    version: String,
    /// Builds up to 126 could edit a transcript before inserting it.
    #[serde(default, skip_serializing)]
    edited: Option<String>,
}

impl Transcript {
    fn text(&self) -> &str {
        let cleaned = self.cleaned.as_ref().filter(|_| self.version == "cleaned");
        cleaned.unwrap_or(&self.original)
    }

    /// An edit in use becomes the text that replaced the original.
    fn without_edit(mut self) -> Transcript {
        let edited = self.edited.take().filter(|t| valid_text(t));
        if self.version == "edited" {
            self.cleaned = edited.or(self.cleaned);
            self.version = "cleaned".into();
        }
        self
    }

    fn valid(&self) -> bool {
        valid_text(&self.original)
            && self.cleaned.as_ref().is_none_or(|t| valid_text(t))
            && matches!(self.version.as_str(), "original" | "cleaned")
    }
}

/// The transcript the draft presents, and what is being done with it.
#[derive(Clone, Debug)]
struct Review {
    id: u64,
    attempt: Option<Attempt>,
    /// Shown in place of the text.
    problem: Option<&'static str>,
}

impl Review {
    fn of(id: u64) -> Review {
        Review {
            id,
            attempt: None,
            problem: None,
        }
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
    /// The recording stopped itself at the length limit, or resuming found
    /// the journal there.
    Limit,
    /// The system silenced the microphone while recording.
    Silenced,
    /// The transcripts are saved durably.
    Saved,
}

#[derive(Clone, Debug)]
struct Draft {
    /// Identity; the bar's actions name it.
    id: u64,
    /// The current host job.
    ticket: u64,
    /// Settings frozen at the start, through pause and restore.
    options: Voice,
    /// The field it was asked for in; None once that is interrupted or restored.
    field: Option<u64>,
    phase: Phase,
}

impl Draft {
    /// Its id is its first job's ticket.
    fn new(ticket: u64, options: Voice, field: Option<u64>, phase: Phase) -> Draft {
        Draft {
            id: ticket,
            ticket,
            options,
            field,
            phase,
        }
    }
}

#[derive(Default)]
pub(super) struct VoiceState {
    draft: Option<Draft>,
    /// Newest first.
    transcripts: VecDeque<Transcript>,
    /// The newest save's ticket.
    saving: u64,
    /// The projection last sent.
    sent: Option<DictationView>,
}

impl VoiceState {
    fn transcript(&self, id: u64) -> Option<&Transcript> {
        self.transcripts.iter().find(|t| t.id == id)
    }

    fn transcript_mut(&mut self, id: u64) -> Option<&mut Transcript> {
        self.transcripts.iter_mut().find(|t| t.id == id)
    }

    /// The transcript the draft became.
    fn draft_transcript(&self) -> Option<u64> {
        match &self.draft.as_ref()?.phase {
            Phase::Saving { id, .. } | Phase::Cleaning(id) | Phase::Review(Review { id, .. }) => {
                Some(*id)
            }
            _ => None,
        }
    }

    /// The draft holds the only durable copy of its transcript.
    fn unsaved(&self) -> bool {
        let id = self.draft_transcript();
        id.and_then(|id| self.transcript(id))
            .is_some_and(|t| !t.saved)
    }

    fn review(&self) -> Option<&Review> {
        match &self.draft.as_ref()?.phase {
            Phase::Review(r) => Some(r),
            _ => None,
        }
    }

    /// The text the draft's review would insert.
    fn review_text(&self) -> Option<String> {
        Some(self.transcript(self.review()?.id)?.text().to_string())
    }

    /// The review whose insertion attempt is `ticket`.
    fn attempt(&mut self, ticket: u64) -> Option<&mut Attempt> {
        self.draft.as_ref().filter(|d| d.ticket == ticket)?;
        self.review_mut()?.attempt.as_mut()
    }

    fn review_mut(&mut self) -> Option<&mut Review> {
        match &mut self.draft.as_mut()?.phase {
            Phase::Review(r) => Some(r),
            _ => None,
        }
    }
}

const NO_FIELD: &str = "No text field is ready. Tap the field, then insert.";
const NOT_APPLIED: &str = "The app didn't take the text. Insert again, or tap here to copy it.";
const UNSAVED: &str = "Couldn't save this dictation. Insert it now, or tap here to copy it.";
const SILENCED: &str = "Another app took the microphone. Tap to continue.";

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

    /// The microphone, which the bar of an unfinished dictation covers.
    pub(super) fn voice_start(&mut self, fx: &mut Vec<Effect>) {
        if !self.voice_allowed(fx) || self.voice.draft.is_some() {
            return;
        }
        self.finalize_composition(fx);
        let ticket = self.next_id();
        let field = self.editor.as_ref().map(|e| e.instance);
        let options = self.cfg.voice.clone();
        self.voice.draft = Some(Draft::new(ticket, options, field, Phase::Recording));
        self.voice_record(ticket, false, fx);
        self.voice_changed(fx);
    }

    fn voice_record(&self, ticket: u64, resume: bool, fx: &mut Vec<Effect>) {
        if let Some(d) = &self.voice.draft {
            fx.push(Effect::VoiceRecord {
                ticket,
                engine: d.options.engine.clone(),
                max_seconds: MAX_SECONDS,
                resume,
            });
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
        d.phase = Phase::Transcribing(Transcription::default());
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
        if let Some(d) = &mut self.voice.draft {
            d.field = None;
            if !matches!(d.phase, Phase::Review(_)) {
                fx.push(Effect::VoiceCancel { ticket: d.ticket });
            }
            self.voice_retire(fx);
        }
    }

    /// Voice input turned off: the draft and every saved transcript go.
    pub(super) fn voice_forget(&mut self, fx: &mut Vec<Effect>) {
        let any = !self.voice.transcripts.is_empty();
        self.voice.transcripts.clear();
        self.voice_cancel_internal(fx);
        if any {
            self.voice_persist(fx);
        }
    }

    /// The transcripts changed outside a dictation's own save.
    fn voice_persist(&mut self, fx: &mut Vec<Effect>) {
        let ticket = self.next_id();
        self.voice_save_list(ticket, fx);
    }

    fn voice_save_list(&mut self, ticket: u64, fx: &mut Vec<Effect>) {
        self.voice.saving = ticket;
        fx.push(Effect::VoiceSave { ticket });
    }

    /// Ends the draft, whose files go with it: an unsaved transcript is saved first.
    fn voice_retire(&mut self, fx: &mut Vec<Effect>) {
        match self.voice.draft_transcript() {
            Some(id) if self.voice.unsaved() => self.voice_save_version(id, Then::Close, fx),
            _ => self.voice_end(fx),
        }
    }

    fn voice_end(&mut self, fx: &mut Vec<Effect>) {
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
                d.phase = Phase::held(Next::Transcribe);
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

    /// The editor changed: an insertion in progress is abandoned.
    pub(super) fn voice_editor_changed(&mut self, fx: &mut Vec<Effect>) {
        if let Some(r) = self.voice.review_mut() {
            r.attempt = None;
        }
        self.push_dictation(fx);
    }

    /// What the bar shows and offers now: the whole of its behaviour.
    pub(crate) fn dictation(&self) -> Option<DictationView> {
        use DictationAction::*;
        // Private mode ends every draft; one still being saved stays out of sight.
        let d = self.voice.draft.as_ref().filter(|_| !self.is_private())?;
        let working = |percent| Shows::Working { percent };
        let words = |text: &str| Shows::Words { text: text.into() };
        // Whoever holds a locked phone gets only what was dictated there.
        let locked = d.field.is_none() && self.clips_locked();
        let unlock = words("Unlock to use your dictation.");
        let (shows, button, tap, back) = match &d.phase {
            Phase::Paused { .. } if locked => (unlock, None, None, None),
            Phase::Review(_) if locked => (unlock, None, None, Some(Dismiss)),
            Phase::Recording => (
                Shows::Listening,
                Some(Transcribe),
                Some(Pause),
                Some(Discard),
            ),
            Phase::Paused { next, problem } => {
                let (button, tap) = match next {
                    Next::Transcribe => (Transcribe, Some(Resume)),
                    Next::Resume => (Resume, Some(Resume)),
                    Next::Retry => (Retry, None),
                };
                let shows = match (problem, next) {
                    (Some(problem), _) => words(problem),
                    (None, Next::Resume) => Shows::Unheard,
                    (None, _) => Shows::Paused,
                };
                (shows, Some(button), tap, Some(Discard))
            }
            Phase::Transcribing(job) => {
                let percent = Some(job.percent).filter(|&p| p > 0);
                (working(percent), None, None, Some(Stop))
            }
            Phase::Cleaning(_) => (working(None), Some(Skip), None, None),
            // Inserting by itself still looks like the work before it.
            Phase::Saving { .. }
            | Phase::Review(Review {
                attempt: Some(Attempt { auto: true, .. }),
                ..
            }) => (working(None), None, None, None),
            Phase::Review(r) => {
                let text = self.voice.transcript(r.id).map_or("", Transcript::text);
                let shown = match r.problem {
                    Some(problem) => words(problem),
                    None => words(&super::clipboard::preview(text)),
                };
                (shown, Some(Insert), Some(Recent), Some(Dismiss))
            }
        };
        Some(DictationView {
            draft: d.id,
            shows,
            button,
            tap,
            back,
        })
    }

    /// A control of draft `draft`'s bar; an older view's does nothing.
    pub fn voice_action(&mut self, draft: u64, action: DictationAction) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.voice.draft.as_ref().is_some_and(|d| d.id == draft) {
            self.voice_do(action, &mut fx);
        }
        fx
    }

    /// Only what the bar offers now: a tap that came too late does nothing.
    fn voice_do(&mut self, action: DictationAction, fx: &mut Vec<Effect>) {
        use DictationAction::*;
        let offered = self
            .dictation()
            .is_some_and(|v| [v.button, v.tap, v.back].contains(&Some(action)));
        let Some(d) = self.voice.draft.as_mut().filter(|_| offered) else {
            return;
        };
        let ticket = d.ticket;
        match action {
            // The user's own pause is no interruption: the field stays the target.
            Pause => {
                d.phase = Phase::held(Next::Transcribe);
                fx.push(Effect::VoicePause { ticket });
            }
            Stop => {
                d.phase = Phase::held(Next::Transcribe);
                fx.push(Effect::VoiceCancel { ticket });
            }
            Resume | Transcribe | Retry => {
                if !self.voice_allowed(fx) {
                    return;
                }
                // Asked for here, so this is the field it goes to.
                let field = self.editor.as_ref().map(|e| e.instance);
                if let Some(d) = &mut self.voice.draft {
                    d.field = field;
                }
                if action == Resume {
                    let ticket = self.voice_ticket();
                    if let Some(d) = &mut self.voice.draft {
                        d.phase = Phase::Recording;
                    }
                    self.voice_record(ticket, true, fx);
                } else {
                    self.voice_transcribe(fx);
                }
            }
            // The saved original is used now; only that cleanup request is cancelled.
            Skip => {
                if let Phase::Cleaning(id) = d.phase {
                    fx.push(Effect::VoiceCancel { ticket });
                    self.voice_reviewed(id, None, fx);
                }
            }
            Insert => self.voice_begin_insert(false, fx),
            Discard => self.voice_cancel_internal(fx),
            Dismiss => self.voice_retire(fx),
            Recent => {}
        }
        self.voice_changed(fx);
    }

    /// A recent transcript in the clipboard panel: insert, copy or dismiss
    /// it, or switch between its cleaned and original text. Not in private or
    /// password fields. Insert presents it on the bar, so a failure shows there.
    pub fn voice_recent(&mut self, id: u64, action: &str, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.clips_locked() {
            return fx;
        }
        let own = self.voice.draft_transcript() == Some(id);
        let waiting = self.voice.review().is_some();
        let busy = self.voice.draft.is_some() && (!waiting || self.voice.unsaved() && !own);
        let usable = !self.is_private();
        if let Some(t) = self.voice.transcript_mut(id).filter(|_| usable) {
            match action {
                "insert" if busy => fx.push(Effect::Notice {
                    text: "Finish the current dictation first".into(),
                }),
                "insert" => {
                    let options = self.cfg.voice.clone();
                    let ticket = self.next_id();
                    let phase = Phase::Review(Review::of(id));
                    self.voice.draft = Some(Draft::new(ticket, options, None, phase));
                    self.voice_begin_insert(false, &mut fx);
                    self.voice_changed(&mut fx);
                }
                "copy" => {
                    let text = t.text().into();
                    fx.push(Effect::CopyTranscript { text });
                    if own && waiting {
                        self.voice_retire(&mut fx);
                    }
                }
                "version" if t.cleaned.is_some() => {
                    let cleaned = t.version == "cleaned";
                    t.version = if cleaned { "original" } else { "cleaned" }.into();
                    self.voice_persist(&mut fx);
                    self.push_dictation(&mut fx);
                }
                "dismiss" => {
                    self.voice.transcripts.retain(|t| t.id != id);
                    self.voice_persist(&mut fx);
                    if own {
                        self.voice_cancel_internal(&mut fx);
                    }
                }
                _ => {}
            }
        }
        // The panel shows the list as it is now.
        if matches!(action, "dismiss" | "version") {
            fx.push(self.clipboard_view(now_ms));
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
                version: t.cleaned.is_some().then(|| t.version.clone()),
            })
    }

    /// A new recent transcript, saved before anything else happens to it.
    fn voice_save(&mut self, original: String, at_ms: u64, clean: bool, fx: &mut Vec<Effect>) {
        let id = self.next_id();
        self.voice.transcripts.push_front(Transcript {
            id,
            at_ms: Some(at_ms),
            saved: false,
            original,
            cleaned: None,
            edited: None,
            version: "original".into(),
        });
        self.voice.transcripts.truncate(MAX_TRANSCRIPTS);
        let then = if clean { Then::Clean } else { Then::Insert };
        self.voice_save_version(id, then, fx);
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

    /// The result of a save or of the draft's current job (recording,
    /// transcription, save or cleanup). Any other ticket is stale and changes
    /// nothing.
    pub fn voice_result(&mut self, ticket: u64, outcome: VoiceOutcome) -> Vec<Effect> {
        let mut fx = Vec::new();
        // Every save holds the whole list, so the newest one speaks for all.
        if ticket == self.voice.saving && matches!(outcome, VoiceOutcome::Saved) {
            for t in &mut self.voice.transcripts {
                t.saved = true;
            }
        }
        let Some(d) = self.voice.draft.as_mut().filter(|d| d.ticket == ticket) else {
            return fx;
        };
        let (next, text) = match (&d.phase, outcome) {
            (Phase::Recording, VoiceOutcome::Limit) => {
                self.voice_transcribe(&mut fx);
                self.voice_changed(&mut fx);
                return fx;
            }
            (Phase::Recording, VoiceOutcome::Silenced) => (Next::Transcribe, SILENCED.into()),
            (Phase::Recording, VoiceOutcome::Failed(why)) => {
                let text = format!("{}. Tap to continue.", clause(&why));
                (Next::Transcribe, text)
            }
            // Stopped before the microphone delivered a sample: nothing to keep.
            (Phase::Transcribing(_), VoiceOutcome::Empty) => {
                let text = "Nothing was recorded.".into();
                fx.push(Effect::Notice { text });
                self.voice_retire(&mut fx);
                return fx;
            }
            (Phase::Transcribing(_), VoiceOutcome::Failed(why)) => (
                Next::Retry,
                format!("Couldn't transcribe: {}.", clause(&why)),
            ),
            (Phase::Transcribing(_), VoiceOutcome::Text(text, _)) if text.trim().is_empty() => {
                d.phase = Phase::held(Next::Resume);
                self.voice_changed(&mut fx);
                return fx;
            }
            (Phase::Transcribing(_), VoiceOutcome::Text(text, at_ms)) => {
                let clean = d.options.engine == "cloud" && d.options.mode == "clean";
                let original = d.options.format_transcript(&text);
                self.voice_save(original, at_ms, clean, &mut fx);
                return fx;
            }
            (&Phase::Saving { id, then }, outcome) => {
                let saved = matches!(outcome, VoiceOutcome::Saved);
                let original = self
                    .voice
                    .transcripts
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.original.clone());
                let original = original.unwrap_or_default();
                if saved && then == Then::Clean {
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
                } else if saved && then == Then::Close {
                    self.voice_retire(&mut fx);
                } else if saved {
                    self.voice_reviewed(id, None, &mut fx);
                } else {
                    self.voice_reviewed(id, Some(UNSAVED), &mut fx);
                }
                return fx;
            }
            (&Phase::Cleaning(id), outcome) => {
                match outcome {
                    VoiceOutcome::Text(clean, _) if valid_text(&clean) => {
                        let clean = d.options.format_transcript(&clean);
                        if let Some(t) = self.voice.transcript_mut(id) {
                            (t.cleaned, t.version) = (Some(clean), "cleaned".into());
                            t.saved = false;
                        }
                        self.voice_save_version(id, Then::Insert, &mut fx);
                    }
                    _ => self.voice_uncleaned(
                        id,
                        "Cleanup didn't work, so this is the original",
                        &mut fx,
                    ),
                }
                return fx;
            }
            _ => return fx,
        };
        d.phase = Phase::failed(next, text);
        self.voice_changed(&mut fx);
        fx
    }

    /// Both original and cleaned transcripts must be saved before insertion.
    fn voice_save_version(&mut self, id: u64, then: Then, fx: &mut Vec<Effect>) {
        if let Some(d) = &mut self.voice.draft {
            d.phase = Phase::Saving { id, then };
        }
        let ticket = self.voice_ticket();
        self.voice_save_list(ticket, fx);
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
                let text = if d.options.engine == "cloud" {
                    "Couldn't transcribe: the provider did not answer in time."
                } else {
                    "Transcription took too long. Your recording is saved."
                };
                d.phase = Phase::failed(Next::Retry, text);
                self.voice_changed(fx);
            }
            Phase::Cleaning(id) => {
                fx.push(Effect::VoiceCancel { ticket });
                self.voice_uncleaned(id, "Cleanup took too long, so this is the original", fx);
            }
            _ => {}
        }
    }

    /// The original instead; on the bar it speaks for itself.
    fn voice_uncleaned(&mut self, id: u64, why: &str, fx: &mut Vec<Effect>) {
        self.voice_reviewed(id, None, fx);
        if self.voice.review().is_some_and(|r| r.attempt.is_some()) {
            fx.push(Effect::Notice { text: why.into() });
        }
    }

    /// Transcript `id` is ready: an uninterrupted dictation inserts it into
    /// its field; otherwise, or with a `problem`, it waits on the bar.
    fn voice_reviewed(&mut self, id: u64, problem: Option<&'static str>, fx: &mut Vec<Effect>) {
        let Some(d) = &mut self.voice.draft else {
            return;
        };
        d.phase = Phase::Review(Review {
            problem,
            ..Review::of(id)
        });
        let field = d.field.filter(|_| problem.is_none());
        if field.is_some_and(|f| self.voice_target_safe(f)) {
            self.voice_begin_insert(true, fx);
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
        if self.voice.review().is_none_or(|r| r.attempt.is_some()) {
            return; // a repeated tap joins the insertion in progress
        }
        let Some(instance) = self.voice_target(d) else {
            return self.voice_insert_failed(NO_FIELD);
        };
        self.finalize_composition(fx);
        let ticket = self.voice_ticket();
        if let Some(r) = self.voice.review_mut() {
            r.problem = None;
            r.attempt = Some(Attempt {
                instance,
                auto,
                rollback: None,
            });
        }
        fx.push(Effect::VoiceInsert { ticket });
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
        let Some(Attempt {
            instance,
            rollback: None,
            ..
        }) = self.voice.attempt(ticket)
        else {
            return fx;
        };
        let instance = *instance;
        match (observed, self.voice.review_text()) {
            (Some(o), Some(text)) if self.voice_target_safe(instance) => {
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
                if let Some(a) = self.voice.attempt(ticket) {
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
        let Some(rollback) = self.voice.attempt(ticket).and_then(|a| a.rollback.take()) else {
            return fx;
        };
        if applied {
            // The field has the text now, so it need not wait for a save.
            if self.voice.unsaved() {
                self.voice_persist(&mut fx);
            }
            self.voice_end(&mut fx);
            return fx;
        }
        self.restore_mirror(*rollback);
        self.voice_insert_failed(NOT_APPLIED);
        fx.push(Effect::ReadContext);
        self.voice_changed(&mut fx);
        fx
    }

    fn voice_insert_failed(&mut self, problem: &'static str) {
        if let Some(r) = self.voice.review_mut() {
            (r.attempt, r.problem) = (None, Some(problem));
        }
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
        let view = self.dictation();
        if self.voice.sent != view {
            self.voice.sent.clone_from(&view);
            fx.push(Effect::Dictation { view });
        }
    }

    /// The durable draft: settings and its transcript's text, no field,
    /// cursor, key or insertion. Reopening never restarts a request or the
    /// microphone.
    pub fn voice_snapshot(&self) -> Option<String> {
        let d = self.voice.draft.as_ref()?;
        let id = self.voice.draft_transcript();
        let t = id.and_then(|id| self.voice.transcript(id));
        let recovery = Recovery {
            version: 2,
            phase: if t.is_some() { "review" } else { "audio" }.into(),
            options: d.options.clone(),
            original: t.map(|t| t.original.clone()).unwrap_or_default(),
            cleaned: t.and_then(|t| t.cleaned.clone()),
            edited: None,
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
            .map(Transcript::without_edit)
            .filter(Transcript::valid)
            .take(MAX_TRANSCRIPTS)
        {
            (t.id, t.saved) = (self.next_id(), true);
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
        if r.phase == "audio" && r.options.engine != self.cfg.voice.engine {
            fx.push(Effect::Notice {
                text: "The draft belongs to another dictation engine".into(),
            });
            return fx;
        }
        let phase = if r.phase == "audio" {
            Phase::held(Next::Transcribe)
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
                saved: false,
                original: r.original,
                cleaned: r.cleaned,
                edited: r.edited,
                version: version.into(),
            }
            .without_edit();
            let same = |t: &&mut Transcript| {
                t.original == restored.original && t.cleaned == restored.cleaned
            };
            let id = match self.voice.transcripts.iter_mut().find(same) {
                Some(t) => {
                    t.version = restored.version;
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
        self.voice.draft = Some(Draft::new(id, r.options, None, phase));
        self.voice_changed(&mut fx);
        fx
    }
}

/// A reason as a part of a sentence.
fn clause(why: &str) -> &str {
    why.trim().trim_end_matches('.')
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
        let review =
            r.phase == "review" && valid_text(&r.original) && versions.contains(&Some(&r.text));
        let valid = r.version == 2
            && versions
                .into_iter()
                .flatten()
                .chain([&r.text])
                .all(|t| valid_draft(t));
        (valid && (audio || review) && r.options.problem().is_none()).then_some(r)
    }
}
