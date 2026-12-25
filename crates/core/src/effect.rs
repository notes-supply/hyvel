//! Effects are the only way the core asks the host to do anything. Editing
//! effects are applied by the Java adapter to the current `InputConnection`
//! inside one batch edit per call.

use serde::{Deserialize, Serialize};

use crate::action::{ContextAction, NamedKey};
use crate::text::Utf16;

/// Bumped when a JNI signature or the effect or snapshot JSON shape changes.
/// The adapter refuses to start against a mismatched native library.
pub const PROTOCOL_VERSION: u32 = 45;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CandidateItem {
    pub text: String,
    /// typed | correction | completion | prediction
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClipItem {
    /// Stable per entry (not a position).
    pub id: u64,
    /// Up to three lines of the clip (real line breaks kept), ending in `…`
    /// when shortened.
    pub preview: String,
    /// Absent for pins and transcripts from a previous session.
    pub age_ms: Option<u64>,
    pub dictation: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub editable: bool,
    /// The version in use of a transcript that has two: original | cleaned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClipboardView {
    /// Copies and transcripts together, latest first.
    pub recent: Vec<ClipItem>,
    pub pinned: Vec<ClipItem>,
    pub history: bool,
    pub retention: crate::config::Retention,
    /// field (none open) | password | private | locked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<&'static str>,
}

/// The unfinished dictation as its bar shows it: a display between two
/// controls. The core decides what each does now and takes nothing else, so
/// the host draws a state without knowing which one it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DictationView {
    /// Identity of the draft; every action names it.
    pub draft: u64,
    #[serde(flatten)]
    pub shows: Shows,
    /// The one button: always the next step towards text in the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<DictationAction>,
    /// A tap on the display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tap: Option<DictationAction>,
    /// One step back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<DictationAction>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "shows", rename_all = "snake_case")]
pub enum Shows {
    /// The microphone's level.
    Listening,
    Working {
        #[serde(skip_serializing_if = "Option::is_none")]
        percent: Option<u8>,
    },
    /// A recording held until it is continued or finished.
    Paused,
    /// A recording without a word in it, held for more speech.
    Unheard,
    /// Something to read: a problem or the transcript.
    Words { text: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationAction {
    Transcribe,
    /// Transcribe again after a failure.
    Retry,
    /// Use the original instead of waiting for its cleanup.
    Skip,
    Insert,
    Pause,
    Resume,
    /// Open the recent dictations (the host's own panel).
    Recent,
    /// Throw the recording away.
    Discard,
    /// Stop transcribing and keep the recording.
    Stop,
    /// Put the transcript away; it stays among the recent ones.
    Dismiss,
}

/// Machine state for the host's strips. No display text is parsed back:
/// the host words and styles it; the toolbar items carry their spoken names.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    /// auto | en | sv
    pub language: &'static str,
    pub private: bool,
    /// Cloud voice can be started here (enabled and not private).
    pub voice_available: bool,
    /// prose | code (web addresses, terminals and filters)
    pub content_profile: &'static str,
    /// Personal dataset recording: off | paused (on, but not in this
    /// context) | held (paused by the user until `dataset_until`) |
    /// recording. The host shows it whenever it is not off.
    pub dataset: &'static str,
    /// While held: when recording resumes (session clock, ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset_until: Option<u64>,
    /// The toolbar row in display order.
    pub toolbar: crate::toolbar::ToolState,
    /// Group toolbar actions within thumb reach on each side.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub split: bool,
    /// What was just copied, offered in the suggestion row (`clipboard_paste`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copied: Option<Copied>,
}

/// The suggestion row's just-copied chip.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Copied {
    pub id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<&'static str>,
    /// Omitted once typing leaves only the link shortcut beside suggestions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Effect {
    /// `commitText(text, 1)`; replaces the composing region if there is one.
    CommitText {
        text: String,
    },
    /// `setComposingText(text, 1)`.
    SetComposing {
        text: String,
    },
    /// Guarded adoption of unchanged editor text, using setComposingRegion.
    ResumeComposing {
        start: Utf16,
        end: Utf16,
        expect: String,
    },
    /// `finishComposingText()`.
    FinishComposing,
    /// `deleteSurroundingText(before, 0)` in UTF-16 units.
    DeleteBefore {
        utf16: Utf16,
    },
    /// `setSelection(start, end)` in absolute UTF-16 positions.
    SetSelection {
        start: Utf16,
        end: Utf16,
    },
    /// Key down+up with `meta` built from [`crate::action::Modifier::bit`].
    Key {
        key: String,
        meta: u32,
    },
    /// `performContextMenuAction`.
    Context {
        action: ContextAction,
    },
    /// `performEditorAction` with the field's IME action.
    EditorAction,
    /// Guarded: if the text just before the cursor is exactly `expect`,
    /// replace it with `text`; otherwise change nothing and report
    /// `guarded_edit_rejected`. One bounded read, only for destructive
    /// edits the mirror cannot prove (undo, redo, correction revert).
    ReplaceBefore {
        expect: String,
        text: String,
    },
    /// The editor changed outside our control: read bounded surrounding text
    /// once and report it with `provide_context`.
    ReadContext,
    ScheduleTimer {
        token: u64,
        delay_ms: u32,
    },
    CancelTimer {
        token: u64,
    },
    /// Visual state changed. `layout` means geometry or labels changed and
    /// the full snapshot must be refetched; otherwise only key states.
    Redraw {
        layout: bool,
    },
    /// `strength`: the vibration setting in percent (0 is off). `style` selects
    /// the phone's feedback or one of Hyvel's press effects.
    Haptic {
        kind: HapticKind,
        strength: u32,
        style: crate::config::Vibration,
        /// Also play the key click (it follows the phone's touch sounds).
        sound: bool,
    },
    /// `strip` identifies the list; a pick names the strip it was made on.
    Candidates {
        items: Vec<CandidateItem>,
        autocorrect: Option<usize>,
        strip: u64,
    },
    /// Compute suggestions on a worker (`predict(request)`); results for
    /// superseded requests are ignored.
    Suggest {
        request: u64,
    },
    /// Decode a swipe on the swipe worker (`compute`, then the `ready`
    /// command on the main thread). Only the newest request
    /// matters; superseded ones may be skipped, and their results are
    /// ignored.
    Swipe {
        request: u64,
    },
    /// The swipe trail: shown from the swiping finger's press while
    /// `active` (the host keeps the finger's points), fading once not;
    /// `preview` is the word decoded so far, shown by the finger.
    SwipeTrail {
        active: bool,
        preview: Option<String>,
    },
    /// Personal vocabulary changed; persist it off the typing path.
    PersistVocab,
    /// One newly kept spelling, only after opting in to Android sharing.
    ShareWord {
        word: String,
        language: String,
    },
    Notice {
        text: String,
    },
    OpenSettings {
        page: String,
    },
    /// Open our own editor with the explicitly selected, validated source URL.
    PreviewLink {
        url: String,
    },
    SwitchIme,
    /// Ask the owner of the emoji picker to delete in the original editor.
    AppBackspace,
    /// emoji | clipboard | none
    ShowPanel {
        panel: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        clipboard: Option<ClipboardView>,
    },
    /// The dictation draft changed (None: there is none).
    Dictation {
        view: Option<DictationView>,
    },
    Status {
        status: Status,
    },
    /// Record 16 kHz mono PCM into the draft's encrypted journal (a new one
    /// unless `resume`), stopping by itself when it holds `max_seconds`.
    VoiceRecord {
        ticket: u64,
        engine: String,
        max_seconds: u32,
        resume: bool,
    },
    /// Check the current editor can receive a transcript and report it as it
    /// is now (`voice_insert_observed`); nothing is committed yet.
    VoiceInsert {
        ticket: u64,
    },
    /// After this list's edits: report whether all of them were applied
    /// (`voice_insert_checked`).
    VoiceInsertCheck {
        ticket: u64,
    },
    /// Paste the current clip into a raw editor, which has no paste of its
    /// own (others get `Context` paste): Termux's paste shortcut, or the
    /// clip as text.
    Paste,
    /// Keep the pinned clips (a JSON array of pins, newest pin
    /// first; `[]`: delete them) where no backup or export reaches.
    SaveClips {
        pinned: String,
    },
    /// Next expiration and, only when storage changes, the sealed list's
    /// new contents. "[]" deletes the file without needing its key.
    RecentClips {
        #[serde(skip_serializing_if = "Option::is_none")]
        recent: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        expire_ms: Option<u64>,
    },
    CopyTranscript {
        text: String,
    },
    /// Stop recording `ticket`, keeping its journal; the microphone is released.
    VoicePause {
        ticket: u64,
    },
    /// Transcribe the whole journal (once capture has stopped) with
    /// `settings`; an empty journal is reported, never sent.
    VoiceTranscribe {
        ticket: u64,
        recording: u64,
        settings: String,
    },
    /// The cleanup request of `text`, after the original is saved.
    VoiceClean {
        ticket: u64,
        settings: String,
        text: String,
    },
    /// Save the recent transcripts durably now, then report
    /// `saved` (or `failed`): nothing inserts a transcript before.
    VoiceSave {
        ticket: u64,
    },
    /// Stop recording (discarding it) or cancel the request; release the mic.
    VoiceCancel {
        ticket: u64,
    },
    /// The session was replaced after an internal error (see the JNI
    /// boundary). The host cancels every timer and voice job it holds for
    /// this session, drops its strips' state, and reports bounds and the
    /// current editor again; nothing from before the reset is replayed.
    SessionReset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HapticKind {
    /// A key went down.
    Press,
    /// A key held 200 ms or more lifted and typed.
    Release,
    /// A hold menu opened, or a hold took effect.
    Hold,
    /// A step: a hold-menu selection moved, the cursor moved a character,
    /// a held delete removed a word.
    Tick,
}

impl NamedKey {
    pub fn wire_name(&self) -> String {
        match self {
            NamedKey::Left => "left".into(),
            NamedKey::Right => "right".into(),
            NamedKey::Up => "up".into(),
            NamedKey::Down => "down".into(),
            NamedKey::Home => "home".into(),
            NamedKey::End => "end".into(),
            NamedKey::PageUp => "page_up".into(),
            NamedKey::PageDown => "page_down".into(),
            NamedKey::Tab => "tab".into(),
            NamedKey::Escape => "escape".into(),
            NamedKey::Enter => "enter".into(),
            NamedKey::Del => "del".into(),
            NamedKey::ForwardDel => "forward_del".into(),
            NamedKey::Char(c) => format!("char:{c}"),
        }
    }
}

impl Effect {
    pub fn key(key: NamedKey, meta: u32) -> Effect {
        Effect::Key {
            key: key.wire_name(),
            meta,
        }
    }

    pub fn is_edit(&self) -> bool {
        matches!(
            self,
            Effect::CommitText { .. }
                | Effect::SetComposing { .. }
                | Effect::ResumeComposing { .. }
                | Effect::FinishComposing
                | Effect::DeleteBefore { .. }
                | Effect::SetSelection { .. }
                | Effect::Key { .. }
                | Effect::Context { .. }
                | Effect::EditorAction
                | Effect::ReplaceBefore { .. }
        )
    }

    /// One example per variant. Use real projections for the strip, clipboard
    /// and draft so the host sees the combinations a session actually emits.
    #[cfg(test)]
    fn samples() -> Vec<Effect> {
        let mut cfg = crate::config::Config::default_config();
        cfg.language = "en".into();
        cfg.clipboard_history = true;
        cfg.gif_search = true;
        let mut s = crate::session::Session::new(cfg);
        crate::tests::open(&mut s, crate::tests::TEXT, "");
        s.clipboard_saved(r#"["https://x.com/demo/status/42"]"#, "[]");
        s.clipboard_changed("https://example.org/?utm_source=test", false, false, 0);
        s.dataset_configure(Some("synthetic".into()));
        let status = s
            .dataset_hold(true, 1000)
            .into_iter()
            .find(|e| matches!(e, Effect::Status { .. }))
            .unwrap();
        let recovery = s.config().with_voice_consent(true);
        s.set_config(recovery);
        let draft = serde_json::json!({
            "version": 2, "phase": "review", "options": s.config().voice,
            "original": "original sample", "cleaned": "Cleaned\nsample.",
            "text": "Cleaned\nsample.",
        });
        let review = s
            .voice_restore(&draft.to_string())
            .into_iter()
            .find(|e| matches!(e, Effect::Dictation { view: Some(_) }))
            .unwrap();
        vec![
            Effect::CommitText { text: "hé".into() },
            Effect::SetComposing { text: "h".into() },
            Effect::ResumeComposing {
                start: Utf16(0),
                end: Utf16(2),
                expect: "hi".into(),
            },
            Effect::FinishComposing,
            Effect::DeleteBefore { utf16: Utf16(2) },
            Effect::SetSelection {
                start: Utf16(1),
                end: Utf16(3),
            },
            Effect::key(NamedKey::Char('c'), 2),
            Effect::Context {
                action: ContextAction::SelectAll,
            },
            Effect::EditorAction,
            Effect::ReplaceBefore {
                expect: "the ".into(),
                text: "teh ".into(),
            },
            Effect::ReadContext,
            Effect::ScheduleTimer {
                token: 1,
                delay_ms: 220,
            },
            Effect::CancelTimer { token: 1 },
            Effect::Redraw { layout: false },
            Effect::Haptic {
                kind: HapticKind::Press,
                strength: 25,
                style: crate::config::Vibration::Hyvel,
                sound: true,
            },
            Effect::Candidates {
                items: vec![CandidateItem {
                    text: "the".into(),
                    kind: "correction",
                }],
                autocorrect: Some(0),
                strip: 3,
            },
            Effect::Suggest { request: 7 },
            Effect::Swipe { request: 8 },
            Effect::SwipeTrail {
                active: true,
                preview: Some("hello".into()),
            },
            Effect::PersistVocab,
            Effect::ShareWord {
                word: "Quivora".into(),
                language: "en".into(),
            },
            Effect::Notice { text: "n".into() },
            Effect::OpenSettings {
                page: "voice".into(),
            },
            Effect::PreviewLink {
                url: "https://sharing.sh/gh/o/r".into(),
            },
            Effect::SwitchIme,
            Effect::AppBackspace,
            s.clipboard_view(3000),
            review,
            status,
            Effect::VoiceRecord {
                ticket: 1,
                engine: "parakeet".into(),
                max_seconds: 120,
                resume: true,
            },
            Effect::VoiceInsert { ticket: 2 },
            Effect::VoiceInsertCheck { ticket: 2 },
            Effect::Paste,
            Effect::SaveClips {
                pinned: r#"["pinned clip"]"#.into(),
            },
            Effect::RecentClips {
                recent: Some("[]".into()),
                expire_ms: Some(60_000),
            },
            Effect::CopyTranscript {
                text: "sample transcript".into(),
            },
            Effect::VoicePause { ticket: 1 },
            Effect::VoiceTranscribe {
                ticket: 1,
                recording: 0,
                settings: "{}".into(),
            },
            Effect::VoiceClean {
                ticket: 1,
                settings: "{}".into(),
                text: "sample transcript".into(),
            },
            Effect::VoiceSave { ticket: 1 },
            Effect::VoiceCancel { ticket: 1 },
            Effect::SessionReset,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The golden protocol file is what the Java unit test checks the
    /// adapter against. Regenerate with `UPDATE_PROTOCOL=1 cargo test`.
    #[test]
    fn protocol_golden_matches() {
        let samples = Effect::samples();
        let mut ops: Vec<String> = samples
            .iter()
            .map(|e| serde_json::to_value(e).unwrap()["op"].to_string())
            .collect();
        ops.sort();
        ops.dedup();
        assert_eq!(ops.len(), samples.len(), "one sample per variant");
        let golden = format!(
            "{{\n  \"protocol\": {PROTOCOL_VERSION},\n  \"samples\": [\n{}\n  ]\n}}\n",
            samples
                .iter()
                .map(|e| format!("    {}", serde_json::to_string(e).unwrap()))
                .collect::<Vec<_>>()
                .join(",\n")
        );
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../android/app/src/test/resources/effect-protocol.json"
        );
        if std::env::var("UPDATE_PROTOCOL").is_ok() {
            std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
            std::fs::write(path, &golden).unwrap();
        }
        let on_disk = std::fs::read_to_string(path).unwrap_or_default();
        assert_eq!(
            on_disk, golden,
            "effect protocol changed: run `mise run protocol:update` and update the Java adapter"
        );
    }
}
