//! Real Japanese layouts, gesture dispatch and offline candidates.
use super::{
    contextual::E,
    typing_features::{commit, edits},
    *,
};

fn keyboard() -> E {
    let mut e = languages::converting("ja");
    let mut cfg = e.s.config().clone();
    cfg.kana_flick = true;
    let fx = e.s.set_config(cfg);
    e.pump(fx);
    e
}

fn flick(e: &mut E, label: &str, dx: f32, dy: f32) -> Vec<Effect> {
    let (x, y) = centre(&e.s, label);
    let g = e.s.bounds_generation();
    e.t += 60;
    let mut fx = e.s.pointer_down(1, x, y, g, e.t);
    e.t += 60;
    fx.extend(e.s.pointer_up(1, x + dx * 75., y + dy * 75., e.t));
    e.pump(fx)
}

fn composing(t: &str) -> Effect {
    Effect::SetComposing { text: t.into() }
}

#[test]
fn directions_are_relative_to_the_press_and_the_lift_can_change_the_choice() {
    let mut e = keyboard();
    let (x, y) = centre(&e.s, "あ");
    let g = e.s.bounds_generation();
    assert!(
        timers(&e.s.pointer_down(7, x + 70., y, g, e.t))
            .next()
            .is_none()
    );
    let guide = e.s.popup_view().unwrap();
    assert!(guide.preview && !guide.accessible);
    assert_eq!(guide.selected, 0);
    assert_eq!(
        guide
            .cells
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>(),
        ["あ", "い", "う", "え", "お"]
    );
    assert!(e.s.pick_alternative(guide.id, 1, e.t).is_empty());
    for (dx, dy, i) in [
        (-75., 0., 1),
        (0., -80., 2),
        (75., 0., 3),
        (0., 81., 4),
        (8., 10., 0),
        (399., 0., -1),
    ] {
        assert!(edits(&e.s.pointer_move(7, x + 70. + dx, y + dy)).is_empty());
        assert_eq!(e.s.popup_view().unwrap().selected, i);
    }
    assert_eq!(
        edits(&e.s.pointer_up(7, x, y, e.t + 900)),
        [composing("い")]
    );
    assert!(e.s.popup_view().is_none());
    assert_eq!(edits(&flick(&mut e, "あ", 5., 0.)), []);
    assert_eq!(edits(&e.alt("あ", "え")), [composing("いえ")]);
    assert_eq!(edits(&flick(&mut e, "、", -1., 0.)), [commit("いえ。")]);
}

#[test]
fn kana_keys_convert_without_a_keyboard_switch_and_undo_one_touch_at_a_time() {
    let mut e = keyboard();
    assert!(edits(&e.key("小゛゜")).is_empty());
    flick(&mut e, "な", -1., 0.);
    flick(&mut e, "は", 0., 1.);
    flick(&mut e, "わ", 0., -1.);
    flick(&mut e, "か", 0., 1.);
    assert_eq!(edits(&e.key("小゛゜")), [composing("にほんご")]);
    assert_eq!(e.strip()[0], "日本語");
    assert!(e.strip().contains(&"ニホンゴ".into()));
    assert!(e.strip().iter().all(|c| !c.contains('゛')));
    assert_eq!(edits(&e.key("backspace")), [composing("にほんこ")]);
    e.key("小゛゜");
    assert_eq!(edits(&e.key("変換")), [commit("日本語")]);
    e.key("は");
    for expected in ["ば", "ぱ", "は"] {
        assert_eq!(edits(&e.key("小゛゜")), [composing(expected)]);
    }
    assert_eq!(edits(&e.key("backspace")), [composing("ぱ")]);
}

#[test]
fn a_prefix_pick_and_its_replay_keep_the_small_kana_editable() {
    let mut e = keyboard();
    e.key("か");
    e.alt("わ", "ん");
    e.alt("さ", "し");
    e.key("小゛゜");
    e.alt("か", "き");
    e.alt("や", "よ");
    e.key("小゛゜");
    assert!(
        e.strip().iter().take(6).any(|s| s == "漢字"),
        "{:?}",
        e.strip()
    );
    assert_eq!(edits(&e.pick("漢字")), [commit("漢字"), composing("きょ")]);
    assert!(edits(&e.key_toolbar("undo")).contains(&composing("かんじきょ")));
    assert!(edits(&e.key_toolbar("redo")).contains(&composing("きょ")));
    assert_eq!(edits(&e.key("backspace")), [composing("きよ")]);
}

#[test]
fn rollover_uses_the_movement_reported_alongside_the_second_press() {
    let mut e = keyboard();
    let (x, y) = centre(&e.s, "は");
    let (a, b) = centre(&e.s, "な");
    e.s.pointer_down(1, x, y, e.s.bounds_generation(), 1000);
    let point = |x, y| RawSample {
        x,
        y,
        ..Default::default()
    };
    let mut m = motion(
        &e.s,
        MotionAction::PointerDown,
        2,
        vec![point(a, b)],
        1050,
        1,
    );
    m.pointers.push(PointerTrack {
        id: 1,
        samples: vec![point(x, y - 80.)],
    });
    assert_eq!(edits(&e.s.motion(&m)), [composing("ふ")]);
    assert!(edits(&e.s.pointer_up(1, x, y, 1070)).is_empty());
    assert_eq!(edits(&e.s.pointer_up(2, a, b, 1080)), [composing("ふな")]);
}

#[test]
fn field_layout_and_language_changes_retire_the_guide_without_typing() {
    use crate::config::WideLayout;
    let mut e = keyboard();
    for kind in [
        EditorKind::Email,
        EditorKind::Password,
        EditorKind::Url,
        EditorKind::Raw,
        EditorKind::EmojiSearch,
    ] {
        open(&mut e.s, EditorProfile { kind, ..TEXT }, "");
        assert_eq!(snapshot(&e.s).layer, "base");
    }
    open(&mut e.s, TEXT, "");
    for digits in [false, true] {
        let mut cfg = e.s.config().clone();
        cfg.number_row = digits;
        cfg.wide_layout = WideLayout::Split;
        e.s.set_config(cfg);
        for width_px in [2076, 840] {
            let (x, y) = centre(&e.s, "か");
            e.s.pointer_down(1, x, y, e.s.bounds_generation(), e.t);
            e.s.set_bounds(Bounds {
                width_px,
                height_px: e.s.desired_height(2.4),
                density: 2.4,
            });
            assert!(e.s.popup_view().is_none());
            assert!(edits(&e.s.pointer_up(1, x, y, e.t + 60)).is_empty());
            let keys = snapshot(&e.s).keys;
            assert_eq!(
                keys.iter().filter(|k| k.label == "か").count(),
                if width_px > 1000 { 2 } else { 1 }
            );
            assert_eq!(keys.iter().any(|k| k.label == "1"), digits);
            for k in keys {
                let hit = e.s.key_at(k.x + k.w * 0.5, k.y + k.h * 0.5).unwrap();
                assert_eq!(hit.id, k.id);
            }
            e.key("?123");
            e.key("かな");
            assert_eq!(snapshot(&e.s).layer, "kana");
        }
    }
    let (x, y) = centre(&e.s, "か");
    e.s.pointer_down(1, x, y, e.s.bounds_generation(), e.t);
    e.key_toolbar("language");
    assert_eq!(snapshot(&e.s).layer, "base");
    assert!(edits(&e.s.pointer_up(1, x, y, e.t + 60)).is_empty());
    e.key_toolbar("language");
    assert_eq!(edits(&e.key("か")), [composing("か")]);
}

#[test]
fn latin_names_stay_literal_and_symbol_pages_return_to_the_same_keyboard() {
    let mut e = keyboard();
    e.key("か");
    assert!(edits(&e.key("ABC")).contains(&Effect::FinishComposing));
    assert_eq!(snapshot(&e.s).layer, "abc");
    assert_eq!(edits(&e.type_text("ai")), [composing("a"), composing("ai")]);
    assert!(e.strip().iter().all(|c| !c.contains("あい")));
    e.key("?123");
    e.key("ABC");
    assert_eq!(snapshot(&e.s).layer, "abc");
    assert!(edits(&e.key("かな")).contains(&Effect::FinishComposing));
    assert_eq!(edits(&e.key("た")), [composing("た")]);
    e.key("ABC");
    e.key_toolbar("language");
    assert_eq!(snapshot(&e.s).layer, "base");
    e.key_toolbar("language");
    assert_eq!(snapshot(&e.s).layer, "kana");
    e.key("ABC");
    open(&mut e.s, TEXT, "");
    assert_eq!(snapshot(&e.s).layer, "kana");
}

#[test]
fn rollover_cannot_type_a_hidden_key_during_an_abc_switch() {
    let mut e = keyboard();
    for (toggle, other, next) in [("ABC", "か", "abc"), ("かな", "u", "kana")] {
        let (x, y) = centre(&e.s, toggle);
        let (a, b) = centre(&e.s, other);
        let g = e.s.bounds_generation();
        e.s.pointer_down(1, x, y, g, e.t);
        let fx = e.s.pointer_down(2, a, b, g, e.t + 20);
        assert!(edits(&fx).is_empty() && timers(&fx).next().is_none());
        assert_eq!(snapshot(&e.s).layer, next);
        assert!(edits(&e.s.pointer_up(1, x, y, e.t + 30)).is_empty());
        assert!(edits(&e.s.pointer_up(2, a, b, e.t + 40)).is_empty());
        e.t += 60;
    }
    assert_eq!(edits(&e.key("か")), [composing("か")]);
}
