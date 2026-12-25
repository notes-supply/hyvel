//! The system paste belongs to the editor. Hyvel offers a two-minute chip
//! even without history. History adds bounded recents and deliberate pins.
//! Only the core decides which copies may cross the storage boundary.

use crate::config::{ClipboardPolicy, Config, Retention};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::VecDeque;

use super::editing::Origin;
use super::{EditorKind, Session, TimerPurpose};
use crate::effect::{ClipItem, ClipboardView, Copied, Effect};

const MAX_CLIP_CHARS: usize = 10_000;
const MAX_RECENT: usize = 20;
const MAX_PINNED: usize = 20;
const HOUR: u64 = 60 * 60_000;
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
    clock: Stamp,
    locked: bool,
    // A destructive action may race the first asynchronous read.
    cleared: bool,
    disabled: bool,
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

impl Retention {
    fn lifetime(self) -> u64 {
        match self {
            Self::TenMinutes => 10 * 60_000,
            Self::Hour => HOUR,
            Self::Day => 24 * HOUR,
            Self::Week => 7 * 24 * HOUR,
            Self::Forever => u64::MAX,
        }
    }
}

impl ClipboardPolicy {
    /// A lock clears copies even while no keyboard runs to see it, so then
    /// none may wait on disk.
    fn saves(self) -> bool {
        self.retention.lifetime() > HOUR && !self.clear_on_lock
    }
}

impl Config {
    fn clip_policy(&self) -> ClipboardPolicy {
        if self.clipboard_history {
            self.clipboard
        } else {
            ClipboardPolicy::default()
        }
    }
}

/// Keep the permissions a copy depended on, including after pinning.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Source {
    locked: bool,
    password: bool,
    private: bool,
}

impl Source {
    fn blocked(self, policy: ClipboardPolicy) -> Option<&'static str> {
        if self.locked && !policy.lock_screen {
            Some("locked")
        } else if self.password && !policy.passwords {
            Some("password")
        } else if self.private && !policy.private {
            Some("private")
        } else {
            None
        }
    }
}

/// The monotonic origin can precede this boot for a restored entry.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Stamp {
    wall: u64,
    time: i64,
    boot: i32,
}

impl Stamp {
    fn restore(self, now: Stamp) -> Option<i64> {
        let mut age = now.wall.checked_sub(self.wall)?;
        if self.boot >= 0 && self.boot == now.boot {
            age = age.max(u64::try_from(now.time.checked_sub(self.time)?).ok()?);
        }
        now.time.checked_sub(i64::try_from(age).ok()?)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored<T> {
    // Existing pins are plain strings inside the sealed list.
    Pin(T),
    Entry {
        text: T,
        source: Source,
        at: Option<Stamp>,
    },
}

#[derive(Clone)]
struct Clip {
    id: u64,
    text: String,
    at_ms: i64,
    source: Source,
    sensitive: bool,
    link: Option<(&'static str, String)>,
    editable: bool,
}

impl Clip {
    fn new(id: u64, text: String, at_ms: i64, source: Source, sensitive: bool) -> Self {
        let link = if sensitive {
            None
        } else {
            crate::links::shortcut(&text)
        };
        let editable = !sensitive
            && (matches!(link, Some(("sharing.sh", _))) || crate::links::existing_preview(&text));
        Self {
            id,
            text,
            at_ms,
            source,
            sensitive,
            link,
            editable,
        }
    }

    fn preview(&self) -> String {
        if self.sensitive {
            "Sensitive copy".into()
        } else {
            preview(&self.text)
        }
    }

    fn age(&self, now: u64) -> u64 {
        now.saturating_sub_signed(self.at_ms)
    }

    fn remaining(&self, retention: Retention, now: u64) -> u64 {
        let lifetime = retention.lifetime();
        if lifetime == u64::MAX && !self.sensitive {
            return u64::MAX;
        }
        let limit = if self.sensitive {
            lifetime.min(HOUR)
        } else {
            lifetime
        };
        limit.saturating_sub(self.age(now))
    }

    fn allowed(&self, policy: ClipboardPolicy) -> bool {
        (!self.sensitive || policy.sensitive) && self.source.blocked(policy).is_none()
    }

    fn item(&self, now_ms: Option<u64>) -> ClipItem {
        ClipItem {
            id: self.id,
            preview: self.preview(),
            age_ms: now_ms.map(|now| self.age(now)),
            dictation: false,
            sensitive: self.sensitive,
            link: self.link.as_ref().map(|l| l.0),
            editable: self.editable,
            version: None,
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

    fn pins(&self) -> String {
        let pins: Vec<_> = self
            .pinned
            .iter()
            .map(|c| {
                if c.source == Source::default() {
                    Stored::Pin(&c.text)
                } else {
                    Stored::Entry {
                        text: &c.text,
                        source: c.source,
                        at: None,
                    }
                }
            })
            .collect();
        serde_json::to_string(&pins).unwrap_or_else(|_| "[]".into())
    }

    fn recents(&self, policy: ClipboardPolicy) -> String {
        if !policy.saves() {
            return "[]".into();
        }
        let recent: Vec<_> = self
            .recent
            .iter()
            .filter(|c| !c.sensitive)
            .map(|c| {
                let at = Stamp {
                    wall: self
                        .clock
                        .wall
                        .saturating_sub(c.age(self.clock.time as u64)),
                    time: c.at_ms,
                    boot: self.clock.boot,
                };
                Stored::Entry {
                    text: c.text.as_str(),
                    source: c.source,
                    at: Some(at),
                }
            })
            .collect();
        serde_json::to_string(&recent).unwrap_or_else(|_| "[]".into())
    }

    fn changed(&self, policy: ClipboardPolicy, wipe: bool, now: u64, fx: &mut Vec<Effect>) {
        let recent = (wipe || policy.saves()).then(|| self.recents(policy));
        self.schedule(policy, recent, now, fx);
    }

    fn schedule(
        &self,
        policy: ClipboardPolicy,
        recent: Option<String>,
        now: u64,
        fx: &mut Vec<Effect>,
    ) {
        let expire_ms = self
            .recent
            .iter()
            .map(|c| c.remaining(policy.retention, now))
            .filter(|&ms| ms != u64::MAX)
            .min();
        fx.push(Effect::RecentClips { recent, expire_ms });
    }
}

fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_CLIP_CHARS
}

impl Session {
    fn clip_source(&self) -> Source {
        let password = self
            .editor
            .as_ref()
            .is_some_and(|e| e.profile.kind == EditorKind::Password);
        Source {
            locked: self.clips.locked,
            password,
            private: self.private_override
                || self.editor.as_ref().is_some_and(|e| e.profile.private),
        }
    }

    pub(super) fn clips_locked(&self) -> bool {
        self.clips.locked && !self.cfg.clip_policy().lock_screen
    }

    fn clip_blocked(&self) -> Option<&'static str> {
        self.clip_source()
            .blocked(self.cfg.clip_policy())
            .or_else(|| self.editor.is_none().then_some("field"))
    }

    /// Check before Android reads any text, and again when the copy arrives.
    pub fn clipboard_readable(&self, sensitive: bool, own: bool, share: bool) -> bool {
        let policy = self.cfg.clip_policy();
        !own && (!sensitive || policy.sensitive)
            && self.clip_source().blocked(policy).is_none()
            && (!share || (!sensitive && !self.is_private() && self.editor.is_some()))
    }

    pub fn clipboard_changed(
        &mut self,
        text: &str,
        sensitive: bool,
        own: bool,
        now_ms: u64,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        if !self.clipboard_readable(sensitive, own, false) || !valid(text) {
            self.copied_passed(&mut fx);
            return fx;
        }
        let clip = Clip::new(
            self.next_id(),
            text.into(),
            now_ms as i64,
            self.clip_source(),
            sensitive,
        );
        let pinned = self.clips.pinned.iter().any(|c| c.text == text);
        // A newly marked secret must not retain an older unmasked preview.
        if sensitive && pinned {
            self.clips.pinned.retain(|c| c.text != text);
            self.save_clips(&mut fx);
        }
        if self.cfg.clipboard_history && (sensitive || !pinned) {
            self.clips.recent.retain(|c| c.text != text);
            self.clips.recent.push_front(clip.clone());
            self.clips.recent.truncate(MAX_RECENT);
            self.clips
                .changed(self.cfg.clip_policy(), false, now_ms, &mut fx);
        }
        self.schedule(TimerPurpose::Copied(clip.id), COPIED_MS, &mut fx);
        self.clips.copied = Some(clip);
        self.clips.compact = false;
        self.push_status(&mut fx);
        fx
    }

    /// The chip, where it may be offered.
    pub(super) fn copied(&self) -> Option<Copied> {
        if self.clip_blocked().is_some() {
            return None;
        }
        let clip = self.clips.copied.as_ref()?;
        Some(Copied {
            id: clip.id,
            link: clip
                .link
                .as_ref()
                .filter(|_| !self.is_private())
                .map(|l| l.0),
            label: if self.clips.compact {
                None
            } else {
                Some(clip.preview().lines().next()?.into())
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
            .take_if(|c| c.age(now_ms) >= u64::from(COPIED_MS))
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

    fn save_clips(&self, fx: &mut Vec<Effect>) {
        fx.push(Effect::SaveClips {
            pinned: self.clips.pins(),
        });
    }

    pub(super) fn prune_clips(&mut self, now: u64, fx: &mut Vec<Effect>) {
        let policy = self.cfg.clip_policy();
        let count = self.clips.recent.len();
        self.clips
            .recent
            .retain(|c| c.remaining(policy.retention, now) > 0);
        if count != self.clips.recent.len() {
            self.clips.changed(policy, false, now, fx);
        }
    }

    fn clear_recent(&mut self, policy: ClipboardPolicy, fx: &mut Vec<Effect>) {
        self.clips.cleared = true;
        self.clips.recent.clear();
        self.clips.copied = None;
        self.clips.changed(policy, true, 0, fx);
    }

    /// The host samples both clocks on lifecycle and clipboard events.
    /// Elapsed time keeps running through sleep and wall-clock adjustments.
    pub fn clipboard_state(&mut self, now: u64, wall: u64, boot: i32, locked: bool) -> Vec<Effect> {
        let mut fx = Vec::new();
        let policy = self.cfg.clip_policy();
        let change = self.clips.locked != locked;
        self.clips.locked = locked;
        self.clips.clock = Stamp {
            time: now as i64,
            wall,
            boot,
        };
        let expired = self.expire_clipboard_offer(now);
        if change && locked && policy.clear_on_lock {
            self.clear_recent(policy, &mut fx);
        } else {
            self.prune_clips(now, &mut fx);
            // Handler deadlines pause during sleep. Rearm from elapsed time.
            if fx.is_empty() && !self.clips.recent.is_empty() {
                self.clips.schedule(policy, None, now, &mut fx);
            }
        }
        if change || expired {
            self.push_status(&mut fx);
        }
        self.push_dictation(&mut fx);
        fx
    }

    pub(super) fn clipboard_config(&mut self, cfg: &Config, fx: &mut Vec<Effect>) {
        let policy = cfg.clip_policy();
        let old = self.cfg.clip_policy();
        if policy == old && cfg.clipboard_history == self.cfg.clipboard_history {
            return;
        }
        if !cfg.clipboard_history {
            self.clips.disabled = true;
            self.clips.pinned.clear();
            self.save_clips(fx);
            self.clear_recent(policy, fx);
            return;
        }
        let count = self.clips.pinned.len();
        self.clips.pinned.retain(|c| c.allowed(policy));
        if self.clips.pinned.len() != count {
            self.save_clips(fx);
        }
        if self.clips.locked && policy.clear_on_lock && !old.clear_on_lock {
            return self.clear_recent(policy, fx);
        }
        self.clips.copied.take_if(|c| !c.allowed(policy));
        let now = self.clips.clock.time as u64;
        self.clips
            .recent
            .retain(|c| c.allowed(policy) && c.remaining(policy.retention, now) > 0);
        self.clips.changed(policy, old.saves(), now, fx);
    }

    /// Merge the initial read behind newer copies. A late read cannot undo
    /// Clear, switching off, or a lock that occurred during decryption.
    pub fn clipboard_saved(&mut self, pinned: &str, recent: &str) -> Vec<Effect> {
        let mut fx = Vec::new();
        let policy = self.cfg.clip_policy();
        let clock = self.clips.clock;
        let now = clock.time as u64;
        let pins = self.cfg.clipboard_history && !std::mem::take(&mut self.clips.disabled);
        let recents = !std::mem::take(&mut self.clips.cleared) && pins && policy.saves();
        for (list, is_pin, restore) in [(pinned, true, pins), (recent, false, recents)] {
            if !restore {
                continue;
            }
            let entries: Vec<Stored<String>> = serde_json::from_str(list).unwrap_or_default();
            for entry in entries {
                let (text, source, at) = match entry {
                    Stored::Pin(text) => (text, Source::default(), None),
                    Stored::Entry { text, source, at } => (text, source, at),
                };
                if !valid(&text)
                    || source.blocked(policy).is_some()
                    || self.clips.pinned.iter().any(|c| c.text == text)
                    || self
                        .clips
                        .recent
                        .iter()
                        .any(|c| c.sensitive && c.text == text)
                {
                    continue;
                }
                if is_pin && at.is_none() && self.clips.pinned.len() < MAX_PINNED {
                    self.clips.recent.retain(|c| c.text != text);
                    let clip = Clip::new(self.next_id(), text, 0, source, false);
                    self.clips.pinned.push(clip);
                } else if !is_pin
                    && self.clips.recent.len() < MAX_RECENT
                    && let Some(time) = at.and_then(|stamp| stamp.restore(clock))
                    && now.saturating_sub_signed(time) < policy.retention.lifetime()
                    && !self.clips.recent.iter().any(|c| c.text == text)
                {
                    let clip = Clip::new(self.next_id(), text, time, source, false);
                    self.clips.recent.push_back(clip);
                }
            }
        }
        let kept = self.clips.pins();
        if kept != pinned {
            fx.push(Effect::SaveClips { pinned: kept });
        }
        if !self.clips.recent.is_empty() || recent != "[]" {
            self.clips.changed(policy, recent != "[]", now, &mut fx);
        }
        fx
    }

    /// Settings can change while there is no keyboard service to reload.
    pub fn filter_clipboard(&mut self, pinned: &str, recent: &str) -> (String, String) {
        self.clipboard_saved(pinned, recent);
        (
            self.clips.pins(),
            self.clips.recents(self.cfg.clip_policy()),
        )
    }

    /// The panel as it is now.
    pub fn clipboard_view(&mut self, now_ms: u64) -> Effect {
        let blocked = self.clip_blocked();
        let mut view = ClipboardView {
            history: self.cfg.clipboard_history,
            retention: self.cfg.clip_policy().retention,
            blocked,
            recent: Vec::new(),
            pinned: Vec::new(),
        };
        if blocked.is_none() {
            view.pinned
                .extend(self.clips.pinned.iter().map(|c| c.item(None)));
            view.recent.extend(
                self.clips
                    .recent
                    .iter()
                    .filter(|c| c.remaining(view.retention, now_ms) > 0)
                    .map(|c| c.item(Some(now_ms))),
            );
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

    /// Resolve by id under the current policy, including for a stale tap.
    pub fn clipboard_paste(&mut self, id: u64, now_ms: u64, kind: ClipPaste) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset_clock(now_ms);
        if self.expire_clipboard_offer(now_ms) {
            self.push_status(&mut fx);
        }
        self.prune_clips(now_ms, &mut fx);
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
        let confidential = clip.sensitive || self.is_private();
        if let Some(text) = text.cloned() {
            if kind == ClipPaste::Original {
                self.copied_passed(&mut fx);
            }
            self.insert(&text, Origin::Clipboard, &mut fx);
            if confidential {
                // A second copy in the editor mirror or Redo could outlive the clip.
                self.forget_mirror_text();
                self.push_status(&mut fx);
            }
        }
        fx
    }

    /// Explicit paste from a fresh Android clipboard read. No history or chip.
    pub fn clipboard_share(&mut self, text: &str, now_ms: u64, options: bool) -> Vec<Effect> {
        self.dataset_clock(now_ms);
        if self.clip_blocked().is_some() || self.is_private() {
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

    /// Unpin starts a new retention period.
    pub fn clipboard_edit(&mut self, id: u64, action: &str, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.prune_clips(now_ms, &mut fx);
        if self.clip_blocked().is_some() {
            return fx;
        }
        let recent = self.clips.recent.iter().position(|c| c.id == id);
        let pinned = self.clips.pinned.iter().position(|c| c.id == id);
        match (action, recent, pinned) {
            ("pin", Some(at), _) if self.clips.recent[at].sensitive => {}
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
                clip.at_ms = now_ms as i64;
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
        if recent.is_some() || (action == "unpin" && pinned.is_some()) {
            self.clips
                .changed(self.cfg.clip_policy(), false, now_ms, &mut fx);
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
        if self.clip_blocked().is_none() {
            self.clear_recent(self.cfg.clip_policy(), &mut fx);
            self.push_status(&mut fx);
        }
        fx.push(self.clipboard_view(now_ms));
        fx
    }
}
