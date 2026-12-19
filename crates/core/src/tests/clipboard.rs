//! Paste, clipboard history, pins and the just-copied chip, as the host
//! drives them. Synthetic clips only.
use super::TEXT;
use super::typing_features::{H, commit, edits};
use crate::action::ContextAction;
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
    restarted.s.clipboard_saved(pins);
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
    assert_eq!(
        saved(&h.s.clipboard_edit(keep, "delete", 2 * HOUR)),
        Some("[]")
    );
    h.s.clipboard_saved(r#"["again"]"#);
    let off = crate::config::Config::default_config();
    assert_eq!(saved(&h.s.set_config(off)), Some("[]"));
    let v = panel(&mut h);
    assert!(v.pinned.is_empty() && v.recent.is_empty());
    assert_eq!(saved(&h.s.clipboard_saved(r#"["again"]"#)), Some("[]"));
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
