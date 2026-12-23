//! Paste, clipboard history, pins and the just-copied chip, as the host
//! drives them. Synthetic clips only.
use super::TEXT;
use super::typing_features::{H, commit, edits};
use crate::action::ContextAction;
use crate::config::{ClipboardPolicy, Config, Retention};
use crate::effect::{ClipboardView, Copied, Effect};
use crate::session::ClipPaste::{Original, SavedLink, Shortcut};
use crate::session::{ClipPaste, EditorKind, EditorProfile};
use crate::text::Utf16;

const HOUR: u64 = 3_600_000;

impl H {
    fn copy(&mut self, text: &str, time: u64) -> Vec<Effect> {
        self.s.clipboard_changed(text, false, false, time)
    }

    fn paste(&mut self, id: u64, time: u64, kind: ClipPaste) -> Vec<Effect> {
        edits(&self.s.clipboard_paste(id, time, kind))
    }
}

fn history() -> H {
    H::cfg(|c| c.clipboard_history = true)
}

fn field(h: &mut H, kind: EditorKind) -> Vec<Effect> {
    h.s.finish_input();
    let text = (kind == EditorKind::Text).then(String::new);
    let profile = EditorProfile { kind, ..TEXT };
    h.s.start_input(profile, Utf16(0), Utf16(0), text.clone(), text, false)
}

pub(super) fn panel_of(fx: &[Effect]) -> ClipboardView {
    let view = fx.iter().find_map(|e| match e {
        Effect::ShowPanel { clipboard, .. } => clipboard.clone(),
        _ => None,
    });
    view.expect("clipboard panel")
}

pub(super) fn panel(h: &mut H) -> ClipboardView {
    panel_of(&h.key_toolbar("clipboard"))
}

fn saved(fx: &[Effect]) -> Option<&str> {
    fx.iter().find_map(|e| match e {
        Effect::SaveClips { pinned } => Some(pinned.as_str()),
        _ => None,
    })
}

/// The host must receive a status even when a chip disappears.
fn chip(fx: &[Effect]) -> Option<&Copied> {
    for effect in fx.iter().rev() {
        if let Effect::Status { status } = effect {
            return status.copied.as_ref();
        }
    }
    panic!("no clipboard status")
}

#[test]
fn paste_is_the_editors_own_except_in_a_terminal() {
    let mut h = H::new();
    let paste = [Effect::Context {
        action: ContextAction::Paste,
    }];
    assert_eq!(edits(&h.key_toolbar("paste")), paste);
    field(&mut h, EditorKind::Password);
    assert_eq!(edits(&h.key_toolbar("paste")), paste, "Android's paste");
    field(&mut h, EditorKind::Raw);
    let fx = h.key_toolbar("paste");
    assert!(fx.contains(&Effect::Paste) && edits(&fx).is_empty());
}

#[test]
fn history_keeps_only_what_it_may() {
    let mut h = H::new();
    h.copy("one", 0);
    assert!(panel(&mut h).recent.is_empty(), "opt-in");

    let mut h = history();
    h.s.clipboard_changed("password", true, false, 0);
    h.s.clipboard_changed("a dictation Hyvel copied", false, true, 0);
    h.copy(&"x".repeat(10_001), 0);
    field(&mut h, EditorKind::Password);
    h.copy("copied in a password field", 0);
    field(&mut h, EditorKind::Text);
    h.key_toolbar("private");
    h.copy("copied in private mode", 0);
    h.key_toolbar("private");
    assert!(panel(&mut h).recent.is_empty());

    for i in 0..25 {
        h.copy(&format!("clip {i}"), i);
    }
    h.copy("clip 20", 30);
    let clips = panel(&mut h).recent;
    assert_eq!(clips.len(), 20, "bounded");
    assert_eq!(clips[0].preview, "clip 20");
    assert_eq!(clips[1].preview, "clip 24");
    // Tap types it; after an hour it is gone.
    let id = clips[1].id;
    assert_eq!(h.paste(id, 40, Original), [commit("clip 24")]);
    assert!(h.paste(id, HOUR + 30, Original).is_empty());
    assert!(panel(&mut h).recent.is_empty());
}

#[test]
fn previews_preserve_lines_and_shorten_only_the_display() {
    let check = |text: &str, preview: &str| {
        let mut h = history();
        h.copy(text, 0);
        let clip = &panel(&mut h).recent[0];
        assert_eq!(clip.preview, preview);
        assert_eq!(h.paste(clip.id, 1000, Original), [commit(text)]);
    };
    check("  one\t\u{7}two  \r\n\n tre\n四\n\t ", "one two\ntre\n四");
    check("one\n\n  two\nthree\nfour", "one\ntwo\nthree…");
    let full = "å".repeat(160);
    check(&format!("{full}  "), &full);
    check(&format!("{full}ä"), &format!("{full}…"));
}

#[test]
fn a_delayed_chip_timer_cannot_paste_an_expired_clip() {
    let mut h = history();
    h.copy("expired", 0);
    let id = panel(&mut h).recent[0].id;
    assert!(h.paste(id, HOUR, Original).is_empty());
}

#[test]
fn pins_outlive_clear_expiry_and_a_restart() {
    let mut h = history();
    h.copy("scratch", 0);
    let post = "https://x.com/demo/status/42";
    let pins = r#"["https://x.com/demo/status/42"]"#;
    h.copy(post, 0);
    let keep = panel(&mut h).recent[0].id;
    assert_eq!(saved(&h.s.clipboard_edit(keep, "pin", 1)), Some(pins));
    let v = panel(&mut h);
    assert_eq!((v.pinned.len(), v.recent.len()), (1, 1));
    assert_eq!(v.pinned[0].preview, post);
    assert_eq!(v.recent[0].preview, "scratch");
    // Clear and the hour keep pins.
    h.s.clipboard_clear(2);
    h.copy("later", 3);
    let v = panel_of(&h.s.clipboard_edit(keep, "pin", 2 * HOUR));
    assert_eq!((v.pinned.len(), v.recent.len()), (1, 0));
    // Nothing typed from history into a password field (Paste is Android's).
    field(&mut h, EditorKind::Password);
    let blocked = panel(&mut h);
    assert_eq!(blocked.blocked, Some("password"));
    assert!(blocked.pinned.is_empty() && blocked.recent.is_empty());
    assert!(h.paste(keep, 2 * HOUR, Original).is_empty());

    // The host keeps what `save_clips` said and gives it back on start;
    // unpinned, a clip is recent for an hour.
    let mut restarted = history();
    restarted.s.clipboard_saved(pins, "[]");
    let pin = &panel(&mut restarted).pinned[0];
    assert_eq!(pin.link, Some("sharing.sh"));
    let id = pin.id;
    let short = [commit("https://sharing.sh/x/demo/42")];
    assert_eq!(restarted.paste(id, 4, SavedLink), short);
    assert_eq!(restarted.paste(id, 5, Original), [commit(post)]);
    assert_eq!(
        saved(&restarted.s.clipboard_edit(id, "unpin", 6)),
        Some("[]")
    );
    assert_eq!(panel(&mut restarted).recent[0].preview, post);

    // Deleting a pin, or switching history off, deletes it from the phone.
    field(&mut h, EditorKind::Text);
    assert_eq!(
        saved(&h.s.clipboard_edit(keep, "delete", 2 * HOUR)),
        Some("[]")
    );
    h.s.clipboard_saved(r#"["again"]"#, "[]");
    let off = crate::config::Config::default_config();
    assert_eq!(saved(&h.s.set_config(off)), Some("[]"));
    let v = panel(&mut h);
    assert!(v.pinned.is_empty() && v.recent.is_empty());
    assert_eq!(
        saved(&h.s.clipboard_saved(r#"["again"]"#, "[]")),
        Some("[]")
    );
}

#[test]
fn a_plain_paste_or_typing_retires_the_two_minute_offer() {
    // With history off too: the chip is the current clip, not history.
    let mut h = H::new();
    let fx = h.copy("hello there", 0);
    super::deadline(&fx, 120_000);
    let copy = chip(&fx).unwrap();
    let id = copy.id;
    assert_eq!(copy.label.as_deref(), Some("hello there"));
    // The chip is hidden while a password field is active.
    assert!(chip(&field(&mut h, EditorKind::Password)).is_none());
    assert_eq!(chip(&field(&mut h, EditorKind::Text)).unwrap().id, id);
    // Tap types it once; typing past it, or two minutes, ends the offer.
    let fx = h.s.clipboard_paste(id, 2, Original);
    assert_eq!(edits(&fx), [commit("hello there")]);
    assert!(chip(&fx).is_none());
    h.copy("second", 3);
    assert!(chip(&h.type_word("a")).is_none());
    let token = super::deadline(&h.copy("third", 4), 120_000);
    assert!(chip(&h.s.timer(token, 120_004)).is_none());
}

#[test]
fn link_shortcuts_are_temporary_private_safe_and_redacted() {
    let mut h = history();
    let raw = "https://x.com/demo/status/42?s=20&t=private";
    h.s.dataset_configure(Some("synthetic".into()));
    let short = [commit("https://sharing.sh/x/demo/42")];
    let fx = h.copy(raw, 1);
    let id = chip(&fx).unwrap().id;
    assert_eq!(chip(&fx).unwrap().link, Some("sharing.sh"));
    assert_eq!(h.paste(id, 2, Shortcut), short);
    assert_eq!(h.paste(id, 3, Shortcut), short);
    h.key_toolbar("private");
    assert!(h.paste(id, 4, Shortcut).is_empty());
    assert!(h.paste(id, 4, SavedLink).is_empty());
    assert!(h.s.clipboard_share(raw, 4, false).is_empty());
    h.key_toolbar("private");
    h.copy("https://youtu.be/123?si=private&t=45", 5);
    assert!(h.paste(id, 6, Shortcut).is_empty());
    let other = panel(&mut h).recent[0].id;
    let clean = [commit("https://youtu.be/123?t=45")];
    assert_eq!(h.paste(other, 7, Shortcut), clean);
    assert!(h.paste(other, 120_005, Shortcut).is_empty());
    assert_eq!(h.paste(other, 120_006, SavedLink), clean);
    assert_eq!(h.paste(id, 120_007, SavedLink), short);
    assert_eq!(h.paste(id, 120_008, Original), [commit(raw)]);
    assert!(h.paste(id, HOUR + 1, SavedLink).is_empty());
    assert_eq!(edits(&h.s.clipboard_share(raw, HOUR + 2, false)), short);
    h.s.dataset_configure(None);
    let log = String::from_utf8(crate::dataset::to_jsonl(&h.s.take_dataset_records())).unwrap();
    for secret in ["https", "youtu", "status/42", "sharing.sh"] {
        assert!(!log.contains(secret), "clipboard content in typing log");
    }
}

#[test]
fn preview_options_open_only_the_requested_public_link_and_never_type_it() {
    use ClipPaste::{PreviewSaved, PreviewShortcut};
    let mut h = history();
    h.s.dataset_configure(Some("synthetic".into()));
    let raw = "https://github.com/o/r/blob/main/test.rs?private=ignored#L4-L8";
    let url = "https://sharing.sh/gh/o/r/b/main/test.rs?L4-L8";
    let open = [Effect::PreviewLink { url: raw.into() }];
    let id = chip(&h.copy(raw, 0)).unwrap().id;
    assert_eq!(h.s.clipboard_paste(id, 1, PreviewShortcut), open);
    assert_eq!(h.s.clipboard_share(raw, 2, true), open);
    assert_eq!(
        h.s.clipboard_share(url, 3, true),
        [Effect::PreviewLink { url: url.into() }]
    );
    h.copy("unrelated", 4);
    assert!(h.s.clipboard_paste(id, 5, PreviewShortcut).is_empty());
    assert_eq!(h.s.clipboard_paste(id, 6, PreviewSaved), open);
    h.key_toolbar("private");
    assert!(h.s.clipboard_paste(id, 7, PreviewSaved).is_empty());
    assert!(h.s.clipboard_share(raw, 8, true).is_empty());
    h.key_toolbar("private");
    let expired = h.s.clipboard_paste(id, HOUR, PreviewSaved);
    assert!(chip(&expired).is_none());
    assert!(
        !expired
            .iter()
            .any(|e| matches!(e, Effect::PreviewLink { .. }))
    );
    h.s.dataset_configure(None);
    let log = String::from_utf8(crate::dataset::to_jsonl(&h.s.take_dataset_records())).unwrap();
    assert!(!log.contains("test.rs") && !log.contains("sharing.sh"));
}

#[test]
fn preview_actions_keep_direct_links_and_open_existing_pins_by_id() {
    use ClipPaste::{PreviewSaved, PreviewShortcut};
    let mut h = history();
    for raw in [
        "https://github.com/o/r/blob/main/README.md?plain=1#L2",
        "https://raw.githubusercontent.com/o/r/main/test.rs#L2-L5",
        "https://github.com/o/r/blob/v1.2/日本の (案).md?utm_source=xyz#L11-L19",
        "https://hf.co/o/r/raw/main/model config.json#L5",
        "https://sharing.sh/sv,es/x/jack/20",
        "https://on.soundcloud.com/AbC?t=85",
        "https://sharing.sh/sv,es/www.reddit.com/r/demo/s/Ab_C-1",
        "https://arxiv.org/pdf/1706.03762v1#page=8",
    ] {
        let copy = h.copy(raw, 0);
        let current = chip(&copy).unwrap();
        let expected = [Effect::PreviewLink {
            url: raw.replace(' ', "%20"),
        }];
        if raw.contains("sharing.sh") {
            assert!(current.link.is_none());
            assert!(
                h.s.clipboard_paste(current.id, 0, PreviewShortcut)
                    .is_empty()
            );
        } else {
            assert_eq!(
                h.s.clipboard_paste(current.id, 0, PreviewShortcut),
                expected
            );
        }
        assert_eq!(h.s.clipboard_share(raw, 0, true), expected);
        h.s.clipboard_edit(current.id, "pin", 0);
        h.copy("unrelated", 1);
        let saved = panel(&mut h)
            .pinned
            .into_iter()
            .find(|p| p.id == current.id)
            .unwrap();
        assert!(saved.editable);
        assert_eq!(h.s.clipboard_paste(saved.id, 2, PreviewSaved), expected);
    }
}

#[test]
fn explicit_link_paste_needs_no_history_and_never_uses_a_previous_copy() {
    let mut h = H::new();
    let raw = "https://x.com/demo/status/42";
    for own in [true, false] {
        let id = chip(&h.copy(raw, 0)).unwrap().id;
        assert!(chip(&h.s.clipboard_changed("secret", !own, own, 1)).is_none());
        assert!(h.paste(id, 2, Shortcut).is_empty());
    }
    assert!(edits(&h.s.clipboard_share("plain text", 2, false)).is_empty());
    assert_eq!(
        edits(&h.s.clipboard_share(raw, 3, false)),
        [commit("https://sharing.sh/x/demo/42")]
    );
    assert!(panel(&mut h).recent.is_empty());
    field(&mut h, EditorKind::Password);
    assert!(h.s.clipboard_share(raw, 4, false).is_empty());
    h.s.finish_input();
    assert!(h.s.clipboard_share(raw, 4, false).is_empty());
}

#[test]
fn link_paste_survives_typing_without_extending_the_copy_deadline() {
    let raw = "https://x.com/demo/status/42";
    let wrapped = "https://sharing.sh/x/demo/42";
    for (url, name, paste) in [
        (raw, "sharing.sh", wrapped),
        (wrapped, "sharing.sh", wrapped),
        (
            "https://www.reddit.com/r/demo/s/AbC?share_id=drop",
            "sharing.sh",
            "https://sharing.sh/www.reddit.com/r/demo/s/AbC",
        ),
        (
            "https://example.org/a?utm_source=demo",
            "Clean link",
            "https://example.org/a",
        ),
    ] {
        let mut h = H::new();
        let fx = h.copy(url, 20);
        let id = chip(&fx).unwrap().id;
        let alarm = super::deadline(&fx, 120_000);
        let fx = h.type_word("hey");
        let retained = chip(&fx).unwrap();
        assert_eq!((retained.id, retained.link), (id, Some(name)));
        assert!(retained.label.is_none());
        assert!(h.strip().contains(&"hey".to_owned()));
        h.key("Backspace");
        h.key_toolbar("backspace");
        h.key("space");
        assert!(chip(&field(&mut h, EditorKind::Password)).is_none());
        assert!(h.paste(id, 1000, Shortcut).is_empty());
        assert_eq!(chip(&field(&mut h, EditorKind::Text)).unwrap().id, id);
        if name == "sharing.sh" {
            assert_eq!(
                h.s.clipboard_paste(id, 1100, ClipPaste::PreviewShortcut),
                [Effect::PreviewLink { url: url.into() }]
            );
        }
        assert_eq!(h.paste(id, 2000, Shortcut), [commit(paste)]);
        h.type_word(" ok ");
        assert_eq!(h.paste(id, 120_019, Shortcut), [commit(paste)]);
        assert!(chip(&h.s.timer(alarm, 120_020)).is_none());
        assert!(h.paste(id, 120_021, Shortcut).is_empty());
        assert!(panel(&mut h).recent.is_empty());
    }
}

#[test]
fn a_hold_alternative_keeps_the_link_but_a_control_paste_retires_it() {
    let mut h = H::new();
    let id = chip(&h.copy("https://x.com/demo/status/42", 1)).unwrap().id;
    let alt = h.alt("e", "é");
    let offered = chip(&alt).unwrap();
    assert_eq!(offered.id, id);
    assert!(offered.label.is_none());
    h.key_toolbar("text-edit");
    h.key("Control");
    h.key("abc");
    assert!(chip(&h.key("v")).is_none());
    assert!(h.paste(id, h.t, Shortcut).is_empty());
}

#[test]
fn an_edit_retires_the_offer_even_if_sleep_delayed_its_timer() {
    for already_compact in [false, true] {
        for toolbar in [false, true] {
            let mut h = H::new();
            let id = chip(&h.copy("https://x.com/demo/status/42", 1)).unwrap().id;
            if already_compact {
                assert_eq!(chip(&h.type_word("hi")).unwrap().id, id);
            }
            h.t = 120_001;
            let fx = if toolbar {
                h.key_toolbar("backspace")
            } else {
                h.key("a")
            };
            assert!(chip(&fx).is_none());
            assert!(h.paste(id, h.t, Shortcut).is_empty());
        }
    }
}

#[test]
fn dragging_space_checks_the_link_deadline_at_the_cursor_step() {
    for (time, fresh) in [(120_000, true), (120_001, false)] {
        let mut h = H::new();
        let id = chip(&h.copy("https://x.com/demo/status/42", 1)).unwrap().id;
        let (x, y) = super::centre(&h.s, "space");
        h.s.pointer_down(0, x, y, h.s.bounds_generation(), time - 250);
        let fx = h.s.pointer_up(0, x - 50.0, y, time);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::Key { key, .. } if key == "left"))
        );
        assert_eq!(chip(&fx).map(|offer| offer.id), fresh.then_some(id));
    }
}

#[test]
fn surrounding_whitespace_does_not_replace_a_preview_with_clean_link() {
    let mut h = H::new();
    let url = "https://sharing.sh/sv,es/x/jack/20";
    let fx = h.copy(&format!("  {url}\n"), 1);
    let original = chip(&fx).unwrap();
    assert!(original.link.is_none());
    assert_eq!(chip(&h.type_word("hi")).unwrap().link, Some("sharing.sh"));
    assert_eq!(
        h.s.clipboard_paste(original.id, h.t, ClipPaste::PreviewShortcut),
        [Effect::PreviewLink { url: url.into() }]
    );
    assert_eq!(
        h.paste(original.id, h.t, Shortcut),
        [Effect::FinishComposing, commit(url)]
    );
}

#[test]
fn a_retained_link_retires_on_plain_paste_clear_or_replacement() {
    let mut h = history();
    for action in ["paste", "clear", "sensitive", "replace", "expire"] {
        let id = chip(&h.copy("https://x.com/demo/status/42", 1)).unwrap().id;
        assert_eq!(chip(&h.type_word("a")).unwrap().id, id);
        match action {
            "paste" => {
                h.key_toolbar("paste");
            }
            "clear" => {
                h.s.clipboard_clear(2);
            }
            "sensitive" => {
                h.s.clipboard_changed("", true, false, 2);
            }
            "replace" => {
                assert!(chip(&h.copy("next clip", 2)).unwrap().link.is_none());
            }
            _ => {
                assert!(h.paste(id, 120_001, Shortcut).is_empty());
            }
        }
        assert!(h.paste(id, 120_000, Shortcut).is_empty(), "{action}");
        assert!(
            h.s.clipboard_paste(id, 120_000, ClipPaste::PreviewShortcut)
                .is_empty(),
            "{action}"
        );
    }
}

fn configured(retention: Retention) -> H {
    H::cfg(|cfg| {
        cfg.clipboard_history = true;
        cfg.clipboard.retention = retention;
    })
}

fn change(h: &mut H, update: impl FnOnce(&mut ClipboardPolicy)) -> Vec<Effect> {
    let mut cfg = h.s.config().clone();
    update(&mut cfg.clipboard);
    h.s.set_config(cfg)
}

fn stored_recent(fx: &[Effect]) -> Option<&str> {
    fx.iter().rev().find_map(|e| match e {
        Effect::RecentClips { recent, .. } => recent.as_deref(),
        _ => None,
    })
}

const WALL: u64 = 1_800_000_000_000;

#[test]
fn retention_expires_at_the_boundary_and_only_long_choices_are_saved() {
    let legacy = Config::parse(r#"{"clipboard_history":true}"#).unwrap();
    assert!(legacy.clipboard_history);
    assert_eq!(legacy.clipboard, ClipboardPolicy::default());
    assert_eq!(legacy.clipboard.retention, Retention::Hour);
    for (retention, limit) in [
        (Retention::TenMinutes, HOUR / 6),
        (Retention::Hour, HOUR),
        (Retention::Day, 24 * HOUR),
        (Retention::Week, 168 * HOUR),
        (Retention::Forever, 365 * 24 * HOUR),
    ] {
        let mut h = configured(retention);
        h.s.clipboard_state(0, WALL, 1, false);
        let fx = h.copy("sample", 0);
        let id = chip(&fx).unwrap().id;
        assert_eq!(stored_recent(&fx).is_some(), limit > HOUR);
        assert_eq!(h.paste(id, limit - 1, Original), [commit("sample")]);
        let fx = h.s.clipboard_state(limit, WALL + limit, 1, false);
        if retention == Retention::Forever {
            assert_eq!(h.paste(id, limit, Original), [commit("sample")]);
        } else {
            assert!(h.paste(id, limit, Original).is_empty());
            assert_eq!(stored_recent(&fx), (limit > HOUR).then_some("[]"));
        }
    }
}

#[test]
fn shorter_retention_prunes_immediately_and_history_off_erases_everything() {
    let mut h = configured(Retention::Week);
    h.s.clipboard_state(0, WALL, 3, false);
    h.copy("old", 0);
    h.s.clipboard_state(25 * HOUR, WALL + 25 * HOUR, 3, false);
    h.copy("new", 25 * HOUR);
    let fx = change(&mut h, |p| p.retention = Retention::Day);
    let list = stored_recent(&fx).unwrap();
    assert!(!list.contains("old") && list.contains("new"));
    let fx = change(&mut h, |p| p.retention = Retention::Hour);
    assert_eq!(stored_recent(&fx), Some("[]"));
    let id = panel(&mut h).recent[0].id;
    h.s.clipboard_edit(id, "pin", 25 * HOUR);
    h.copy("other", 25 * HOUR);
    let fx = h.s.set_config(Config::default());
    assert_eq!((saved(&fx), stored_recent(&fx)), (Some("[]"), Some("[]")));
    assert!(chip(&fx).is_none());
    assert!(h.paste(id, 25 * HOUR, Original).is_empty());
    assert!(panel(&mut h).recent.is_empty());
}

#[test]
fn restore_uses_wall_time_across_boots_and_never_extends_a_lifetime_on_rollback() {
    let mut h = configured(Retention::Day);
    h.s.clipboard_state(0, WALL, 1, false);
    h.copy("earlier", 0);
    h.s.clipboard_state(HOUR, WALL + HOUR, 1, false);
    let fx = h.copy("later", HOUR);
    let list = stored_recent(&fx).unwrap();
    let mut reboot = configured(Retention::Day);
    reboot.s.clipboard_state(5, WALL + 24 * HOUR, 2, false);
    let fx = reboot.s.clipboard_saved("[]", list);
    let kept = stored_recent(&fx).unwrap();
    assert!(!kept.contains("earlier") && kept.contains("later"));
    let view = panel_of(&[reboot.s.clipboard_view(5)]);
    assert_eq!(view.recent.len(), 1);
    assert_eq!(view.recent[0].age_ms, Some(23 * HOUR));
    assert!(
        reboot
            .paste(view.recent[0].id, HOUR + 5, Original)
            .is_empty()
    );
    for (elapsed, wall, boot) in [(0, WALL - 1, 2), (25 * HOUR, WALL + HOUR, 1)] {
        let mut after = configured(Retention::Day);
        after.s.clipboard_state(elapsed, wall, boot, false);
        let fx = after.s.clipboard_saved("[]", list);
        assert_eq!(stored_recent(&fx), Some("[]"));
        assert!(panel(&mut after).recent.is_empty());
    }
}

#[test]
fn lock_gates_every_clip_action_and_clear_on_lock_preserves_pins() {
    let mut h = configured(Retention::Week);
    h.s.clipboard_state(0, WALL, 1, false);
    let pin = chip(&h.copy("pin", 0)).unwrap().id;
    h.s.clipboard_edit(pin, "pin", 0);
    let url = "https://x.com/demo/status/42";
    let fx = h.copy(url, 1);
    let id = chip(&fx).unwrap().id;
    let list = stored_recent(&fx).unwrap();
    assert!(chip(&h.s.clipboard_state(2, WALL + 2, 1, true)).is_none());
    let v = panel(&mut h);
    assert_eq!(v.blocked, Some("locked"));
    assert!(v.recent.is_empty() && v.pinned.is_empty());
    assert!(!h.s.clipboard_readable(false, false, false));
    assert!(h.paste(id, 3, Original).is_empty());
    assert!(h.paste(pin, 3, Original).is_empty());
    assert!(h.s.clipboard_share(url, 3, true).is_empty());
    assert!(edits(&h.key_toolbar("paste")).is_empty());
    assert!(h.s.clipboard_edit(id, "pin", 3).is_empty());
    change(&mut h, |p| p.lock_screen = true);
    assert_eq!(h.paste(id, 4, Original), [commit(url)]);
    h.s.clipboard_state(5, WALL + 5, 1, false);
    let fx = change(&mut h, |p| p.clear_on_lock = true);
    assert_eq!(stored_recent(&fx), Some("[]"), "a lock could pass unseen");
    assert_eq!(stored_recent(&h.copy("short", 5)), None);
    let cleared = h.s.clipboard_state(6, WALL + 6, 1, true);
    assert_eq!(stored_recent(&cleared), Some("[]"));
    assert!(chip(&cleared).is_none());
    h.s.clipboard_saved("[]", list);
    assert!(
        panel(&mut h).recent.is_empty(),
        "a pending read cannot undo a lock"
    );
    assert_eq!(h.paste(pin, 7, Original), [commit("pin")]);
    let mut restarted = configured(Retention::Week);
    change(&mut restarted, |p| p.clear_on_lock = true);
    restarted.s.clipboard_state(8, WALL + 8, 1, false);
    assert_eq!(
        stored_recent(&restarted.s.clipboard_saved("[]", list)),
        Some("[]")
    );
}

#[test]
fn restricted_copies_and_pins_follow_the_permission_that_allowed_them() {
    let mut h = configured(Retention::Day);
    h.s.clipboard_state(0, WALL, 1, false);
    h.copy("normal", 0);
    h.key_toolbar("private");
    assert_eq!(panel(&mut h).blocked, Some("private"));
    assert!(!h.s.clipboard_readable(false, false, false));
    change(&mut h, |p| p.private = true);
    let id = chip(&h.copy("private copy", 1)).unwrap().id;
    assert_eq!(h.paste(id, 2, Original), [commit("private copy")]);
    let pins = h.s.clipboard_edit(id, "pin", 3);
    h.key_toolbar("private");
    field(&mut h, EditorKind::Password);
    assert_eq!(panel(&mut h).blocked, Some("password"));
    assert!(!h.s.clipboard_readable(false, false, false));
    change(&mut h, |p| p.passwords = true);
    let copy = h.copy("password field", 4);
    let id = chip(&copy).unwrap().id;
    assert_eq!(h.paste(id, 5, Original), [commit("password field")]);
    field(&mut h, EditorKind::Text);
    assert_eq!(saved(&change(&mut h, |p| p.private = false)), Some("[]"));
    let fx = change(&mut h, |p| p.passwords = false);
    assert!(!stored_recent(&fx).unwrap().contains("password field"));
    assert!(h.paste(id, 6, Original).is_empty());
    let mut restarted = configured(Retention::Day);
    restarted.s.clipboard_state(7, WALL + 7, 1, false);
    let fx = restarted
        .s
        .clipboard_saved(saved(&pins).unwrap(), stored_recent(&copy).unwrap());
    assert_eq!(saved(&fx), Some("[]"));
    let view = panel(&mut restarted);
    assert!(view.pinned.is_empty());
    assert_eq!(view.recent.len(), 1);
    assert_eq!(view.recent[0].preview, "normal");
}

#[test]
fn app_private_fields_require_their_own_permission_even_with_password_access() {
    let mut h = history();
    let id = chip(&h.copy("sample", 0)).unwrap().id;
    change(&mut h, |p| p.passwords = true);
    for kind in [EditorKind::Text, EditorKind::Password] {
        h.s.finish_input();
        let profile = EditorProfile {
            private: true,
            kind,
            ..TEXT
        };
        h.s.start_input(profile, Utf16(0), Utf16(0), None, None, false);
        assert_eq!(panel(&mut h).blocked, Some("private"));
        assert!(!h.s.clipboard_readable(false, false, false));
        assert!(h.paste(id, 1, Original).is_empty());
        change(&mut h, |p| p.private = true);
        assert!(h.s.clipboard_readable(false, false, false));
        assert_eq!(h.paste(id, 2, Original), [commit("sample")]);
        change(&mut h, |p| p.private = false);
    }
}

#[test]
fn sensitive_clips_are_masked_unpinnable_redacted_and_capped() {
    let secret = "https://x.com/synthetic/status/424242";
    for (retention, limit) in [
        (Retention::Forever, HOUR),
        (Retention::TenMinutes, HOUR / 6),
    ] {
        let mut h = configured(retention);
        h.s.dataset_configure(Some("synthetic".into()));
        assert!(!h.s.clipboard_readable(true, false, false));
        change(&mut h, |p| p.sensitive = true);
        assert!(h.s.clipboard_readable(true, false, false));
        assert!(!h.s.clipboard_readable(true, true, false));
        assert!(!h.s.clipboard_readable(true, false, true));
        let pin = chip(&h.copy(secret, 0)).unwrap().id;
        h.s.clipboard_edit(pin, "pin", 0);
        let fx = h.s.clipboard_changed(secret, true, false, 0);
        assert_eq!(saved(&fx), Some("[]"));
        assert!(panel(&mut h).pinned.is_empty());
        let id = chip(&fx).unwrap().id;
        assert!(chip(&fx).unwrap().link.is_none());
        let view = panel(&mut h);
        assert!(view.recent[0].sensitive && !view.recent[0].editable);
        assert!(!serde_json::to_string(&view).unwrap().contains("424242"));
        let pin = h.s.clipboard_edit(id, "pin", 1);
        assert!(panel_of(&pin).pinned.is_empty());
        for batch in [fx, pin, h.copy("ordinary", 2)] {
            assert!(!serde_json::to_string(&batch).unwrap().contains("424242"));
        }
        assert!(h.paste(id, 3, SavedLink).is_empty());
        assert_eq!(h.paste(id, limit - 1, Original), [commit(secret)]);
        assert!(h.paste(id, limit, Original).is_empty());
        let again = h.s.clipboard_changed(secret, true, false, limit);
        let id = chip(&again).unwrap().id;
        assert!(chip(&change(&mut h, |p| p.sensitive = false)).is_none());
        assert!(h.paste(id, limit + 1, Original).is_empty());
        h.s.dataset_configure(None);
        let log = String::from_utf8(crate::dataset::to_jsonl(&h.s.take_dataset_records())).unwrap();
        assert!(!log.contains("424242"));
    }
}

#[test]
fn choices_wait_unused_while_history_is_off() {
    let mut cfg = Config {
        clipboard_history: true,
        clipboard: ClipboardPolicy {
            retention: Retention::Week,
            passwords: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let chosen = cfg.clipboard;
    cfg.clipboard_history = false;
    let mut off = Config::parse(&serde_json::to_string(&cfg).unwrap()).unwrap();
    assert_eq!(off.clipboard, chosen);
    let mut h = H::cfg(|c| *c = off.clone());
    field(&mut h, EditorKind::Password);
    h.copy("synthetic", 0);
    assert_eq!(panel(&mut h).blocked, Some("password"));
    off.clipboard_history = true;
    assert_eq!(H::cfg(|c| *c = off).s.config().clipboard, chosen);
}
