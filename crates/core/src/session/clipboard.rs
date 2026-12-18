//! What was copied: the opt-in history and the just-copied chip. Paste
//! itself is the editor's own and never depends on either.
//!
//! A copy counts only when it is text, not marked sensitive, not one of
//! Hyvel's own (a dictation it copied), and not made while a private or
//! password field is open. With history on it joins the recent clips (20,
//! each for an hour, in memory); the user can pin one (20, kept until
//! unpinned, saved by the host where no backup or export reaches). Either
//! way it is offered as a chip in the suggestion row for two minutes,
//! never in a private or password field. Typing keeps just the link shortcut
//! (after the idea in hex's `ClipboardHistory.kt` and `JustCopied.kt`, MIT).

use std::cmp::Reverse;
use std::collections::VecDeque;

use super::editing::Origin;
use super::{EditorKind, Session, TimerPurpose};
use crate::effect::{ClipItem, ClipboardView, Copied, Effect};

const MAX_CLIP_CHARS: usize = 10_000;
const MAX_RECENT: usize = 20;
const MAX_PINNED: usize = 20;
const RECENT_MS: u64 = 60 * 60_000;
const COPIED_MS: u32 = 2 * 60_000;
const PREVIEW_CHARS: usize = 160;
const PREVIEW_LINES: usize = 3;

/// Entries carry a stable id: the panel acts on the entry it displayed even
/// if clips arrived since it was drawn.
#[derive(Clone, Default)]
pub struct ClipHistory {
    /// Newest first.
    recent: VecDeque<Clip>,
    /// Newest pin first.
    pinned: Vec<Clip>,
    /// The copy the suggestion row offers (with history on, also in `recent`).
    copied: Option<Clip>,
    /// The first edit makes room for suggestions without changing the deadline.
    compact: bool,
}

/// Only a deliberate panel action can use an older link. An expired
/// shortcut must never resolve to the history item with the same ID.
#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ClipPaste {
    Original,
    Shortcut,
    SavedLink,
    PreviewShortcut,
    PreviewSaved,
}

#[derive(Clone)]
struct Clip {
    id: u64,
    text: String,
    at_ms: u64,
    /// Derived once per copy or pin restore. Only the original is saved.
    link: Option<(&'static str, String)>,
    editable: bool,
}

impl Clip {
    fn new(id: u64, text: String, at_ms: u64) -> Self {
        let link = crate::links::shortcut(&text);
        let editable =
            matches!(link, Some(("sharing.sh", _))) || crate::links::existing_preview(&text);
        Self {
            id,
            text,
            at_ms,
            link,
            editable,
        }
    }

    fn item(&self, now_ms: Option<u64>) -> ClipItem {
        ClipItem {
            id: self.id,
            preview: preview(&self.text),
            age_ms: now_ms.map(|now| now.saturating_sub(self.at_ms)),
            dictation: false,
            link: self.link.as_ref().map(|l| l.0),
            editable: self.editable,
        }
    }
}

/// Up to three nonblank lines with real breaks, other control characters as
/// spaces, runs of spaces collapsed; `…` marks anything left out.
pub(super) fn preview(text: &str) -> String {
    // The panel may ask for sixty previews on the input thread. Stop at
    // the first omitted character, skipping blank lines and trailing space.
    let mut out = String::with_capacity(text.len().min(PREVIEW_CHARS + '…'.len_utf8()));
    let (mut lines, mut left) = (1, PREVIEW_CHARS);
    let mut separator = None;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !out.is_empty() && (ch == '\n' || separator.is_none()) {
                separator = Some(if ch == '\n' { '\n' } else { ' ' });
            }
            continue;
        }
        for c in separator.take().into_iter().chain([ch]) {
            lines += usize::from(c == '\n');
            if lines > PREVIEW_LINES || left == 0 {
                out.push('…');
                return out;
            }
            out.push(c);
            left -= 1;
        }
    }
    out
}

impl ClipHistory {
    /// After a session reset: the clips, not the chip (its timer is gone).
    pub(super) fn reincarnate(&self) -> ClipHistory {
        ClipHistory {
            copied: None,
            ..self.clone()
        }
    }

    fn prune(&mut self, now_ms: u64) {
        self.recent
            .retain(|c| now_ms.saturating_sub(c.at_ms) < RECENT_MS);
    }
}

impl Session {
    /// Why no clip may be typed now: no field, or a password field.
    fn clip_blocked(&self) -> Option<&'static str> {
        match &self.editor {
            None => Some("field"),
            Some(e) => (e.profile.kind == EditorKind::Password).then_some("password"),
        }
    }

    /// The system clipboard changed. `sensitive` and `own` come from the
    /// clip's description; the host does not read the text of such a clip.
    pub fn clipboard_changed(
        &mut self,
        text: &str,
        sensitive: bool,
        own: bool,
        now_ms: u64,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        if sensitive
            || own
            || self.is_private()
            || text.trim().is_empty()
            || text.chars().count() > MAX_CLIP_CHARS
        {
            self.copied_passed(&mut fx);
            return fx;
        }
        let clip = Clip::new(self.next_id(), text.into(), now_ms);
        let pinned = self.clips.pinned.iter().any(|c| c.text == text);
        if self.cfg.clipboard_history && !pinned {
            self.clips.recent.retain(|c| c.text != text);
            self.clips.recent.push_front(clip.clone());
            self.clips.recent.truncate(MAX_RECENT);
        }
        self.schedule(TimerPurpose::Copied(clip.id), COPIED_MS, &mut fx);
        self.clips.copied = Some(clip);
        self.clips.compact = false;
        self.push_status(&mut fx);
        fx
    }

    /// The chip, where it may be offered.
    pub(super) fn copied(&self) -> Option<Copied> {
        if self.editor.is_none() || self.is_private() {
            return None;
        }
        let clip = self.clips.copied.as_ref()?;
        Some(Copied {
            id: clip.id,
            link: clip.link.as_ref().map(|l| l.0),
            label: if self.clips.compact {
                None
            } else {
                Some(preview(&clip.text).lines().next()?.into())
            },
        })
    }

    pub(super) fn copied_expired(&mut self, id: u64, fx: &mut Vec<Effect>) {
        if self.clips.copied.as_ref().is_some_and(|c| c.id == id) {
            self.copied_passed(fx);
        }
    }

    /// Handler timers pause in deep sleep. Check elapsed time before
    /// showing or using the offer again. The caller publishes the status.
    pub fn expire_clipboard_offer(&mut self, now_ms: u64) -> bool {
        self.clips
            .copied
            .take_if(|c| now_ms.saturating_sub(c.at_ms) >= u64::from(COPIED_MS))
            .is_some()
    }

    /// A link often follows a typed message. Keep the original ID and timer.
    pub(super) fn copied_edited(&mut self, now_ms: u64, fx: &mut Vec<Effect>) {
        if self.expire_clipboard_offer(now_ms) {
            return self.push_status(fx);
        }
        let Some(clip) = self.clips.copied.as_mut() else {
            return;
        };
        if self.clips.compact {
            return;
        }
        if clip.link.is_none() {
            if !clip.editable {
                return self.copied_passed(fx);
            }
            // An existing sharing.sh URL starts with just the original chip.
            clip.link = Some(("sharing.sh", clip.text.trim().to_owned()));
        }
        self.clips.compact = true;
        self.push_status(fx);
    }

    /// A plain paste, replacement, removal or expiry retires the whole offer.
    pub(super) fn copied_passed(&mut self, fx: &mut Vec<Effect>) {
        if self.clips.copied.take().is_some() {
            self.push_status(fx);
        }
    }

    /// History switched off: every clip goes, pinned ones too.
    pub(super) fn clipboard_config(&mut self, fx: &mut Vec<Effect>) {
        if !self.cfg.clipboard_history {
            self.clips.recent.clear();
            if !self.clips.pinned.is_empty() {
                self.clips.pinned.clear();
                self.save_clips(fx);
            }
        }
    }

    fn save_clips(&self, fx: &mut Vec<Effect>) {
        let texts: Vec<&str> = self.clips.pinned.iter().map(|c| c.text.as_str()).collect();
        fx.push(Effect::SaveClips {
            pinned: serde_json::to_string(&texts).unwrap_or_else(|_| "[]".into()),
        });
    }

    /// The pinned clips the host saved, as the keyboard starts. With history
    /// off they are deleted instead; a pin made before they arrived was
    /// saved without them, so they are saved again.
    pub fn clipboard_saved(&mut self, saved: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        let history = self.cfg.clipboard_history;
        let rewrite = !history || !self.clips.pinned.is_empty();
        let texts: Vec<String> = serde_json::from_str(saved).unwrap_or_default();
        for text in texts.into_iter().filter(|_| history) {
            if self.clips.pinned.len() < MAX_PINNED
                && !self.clips.pinned.iter().any(|c| c.text == text)
            {
                let id = self.next_id();
                self.clips.recent.retain(|c| c.text != text);
                self.clips.pinned.push(Clip::new(id, text, 0));
            }
        }
        if rewrite {
            self.save_clips(&mut fx);
        }
        fx
    }

    /// The panel as it is now.
    pub fn clipboard_view(&mut self, now_ms: u64) -> Effect {
        self.clips.prune(now_ms);
        let blocked = self.clip_blocked();
        let mut view = ClipboardView {
            history: self.cfg.clipboard_history,
            blocked,
            recent: Vec::new(),
            pinned: Vec::new(),
        };
        if blocked.is_none() {
            view.pinned
                .extend(self.clips.pinned.iter().map(|c| c.item(None)));
            view.recent
                .extend(self.clips.recent.iter().map(|c| c.item(Some(now_ms))));
            view.recent.extend(self.voice_items(now_ms));
            // IDs break same-millisecond ties. A stable sort leaves restored
            // transcripts in their saved order after this session's entries.
            view.recent.sort_by_key(|i| match i.age_ms {
                Some(age) => (age, Reverse(i.id)),
                None => (u64::MAX, Reverse(0)),
            });
        }
        Effect::ShowPanel {
            panel: "clipboard".into(),
            clipboard: Some(view),
        }
    }

    /// Types the clip `id` (from the panel or the chip). Nothing is typed
    /// into a password field, nor an expired or deleted clip.
    pub fn clipboard_paste(&mut self, id: u64, now_ms: u64, kind: ClipPaste) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset_clock(now_ms);
        if self.expire_clipboard_offer(now_ms) {
            self.push_status(&mut fx);
        }
        self.clips.prune(now_ms);
        let clips = &self.clips;
        let current = clips.copied.as_ref().filter(|c| c.id == id);
        let history = || clips.pinned.iter().chain(&clips.recent);
        let saved = || history().find(|c| c.id == id);
        if self.clip_blocked().is_some() || kind != ClipPaste::Original && self.is_private() {
            return fx;
        }
        let clip = match kind {
            ClipPaste::Original => current.or_else(saved),
            ClipPaste::Shortcut | ClipPaste::PreviewShortcut => current,
            ClipPaste::SavedLink | ClipPaste::PreviewSaved => saved(),
        };
        let Some(clip) = clip else { return fx };
        let text = match kind {
            ClipPaste::Original => Some(&clip.text),
            ClipPaste::Shortcut | ClipPaste::SavedLink => clip.link.as_ref().map(|l| &l.1),
            ClipPaste::PreviewShortcut | ClipPaste::PreviewSaved => {
                if clip.editable
                    && (kind == ClipPaste::PreviewSaved
                        || matches!(clip.link, Some(("sharing.sh", _))))
                {
                    // A preview alone cannot recover a raw URL or explicit Markdown mode.
                    fx.push(Effect::PreviewLink {
                        url: clip.text.trim().replace(' ', "%20"),
                    });
                }
                return fx;
            }
        };
        if let Some(text) = text.cloned() {
            if kind == ClipPaste::Original {
                self.copied_passed(&mut fx);
            }
            self.insert(&text, Origin::Clipboard, &mut fx);
        }
        fx
    }

    /// Explicit paste from a fresh Android clipboard read. No history or chip.
    pub fn clipboard_share(&mut self, text: &str, now_ms: u64, options: bool) -> Vec<Effect> {
        self.dataset_clock(now_ms);
        if self.editor.is_none() || self.is_private() {
            return Vec::new();
        }
        match crate::links::preview_url(text) {
            Some(_) if options => vec![Effect::PreviewLink {
                url: text.trim().replace(' ', "%20"),
            }],
            Some(url) => self.insert_text(&url, Origin::Clipboard),
            None => vec![Effect::Notice {
                text: "Copy one public link supported by sharing.sh first.".into(),
            }],
        }
    }

    /// A held clip's menu: `pin` a recent clip, `unpin` a pinned one (recent
    /// again, for an hour from now), or `delete` either.
    pub fn clipboard_edit(&mut self, id: u64, action: &str, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.clips.prune(now_ms);
        let recent = self.clips.recent.iter().position(|c| c.id == id);
        let pinned = self.clips.pinned.iter().position(|c| c.id == id);
        match (action, recent, pinned) {
            ("pin", Some(_), _) if self.clips.pinned.len() >= MAX_PINNED => {
                fx.push(Effect::Notice {
                    text: format!("{MAX_PINNED} clips are pinned. Unpin one first."),
                });
            }
            ("pin", Some(at), _) => {
                let clip = self.clips.recent.remove(at);
                self.clips.pinned.splice(0..0, clip);
                self.save_clips(&mut fx);
            }
            ("unpin", _, Some(at)) => {
                let mut clip = self.clips.pinned.remove(at);
                clip.at_ms = now_ms;
                self.clips.recent.push_front(clip);
                self.clips.recent.truncate(MAX_RECENT);
                self.save_clips(&mut fx);
            }
            ("delete", at, None) => {
                at.and_then(|at| self.clips.recent.remove(at));
            }
            ("delete", _, Some(at)) => {
                self.clips.pinned.remove(at);
                self.save_clips(&mut fx);
            }
            _ => {}
        }
        if action == "delete" && self.clips.copied.as_ref().is_some_and(|c| c.id == id) {
            self.copied_passed(&mut fx);
        }
        fx.push(self.clipboard_view(now_ms));
        fx
    }

    /// Clear: the recent clips (and the chip) go; pinned ones stay.
    pub fn clipboard_clear(&mut self, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.clips.recent.clear();
        self.copied_passed(&mut fx);
        fx.push(self.clipboard_view(now_ms));
        fx
    }
}
