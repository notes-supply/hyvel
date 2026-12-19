//! The built-in layouts as a user sees them: QWERTY on hex's rows by screen
//! width, keys that stay put across layers, the number row and the size
//! setting (touches between or beside keys: `split.rs`, every Fold7 width).
use crate::action::{Action, Modifier};
use crate::config::{Config, WideLayout};
use crate::layout::{Bounds, GAP_DP, Mode, Rect, SIDE_DP, Screen, TOP_DP};
use crate::session::Session;
use crate::snapshot::snapshot;

#[test]
fn keyboard_height_preserves_each_saved_size_and_all_percent_steps() {
    for (size, percent) in [75, 83, 92, 100, 108, 117, 125].into_iter().enumerate() {
        let cfg = Config::parse(&serde_json::json!({"keyboard_size": size}).to_string()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&cfg.to_json()).unwrap();
        assert_eq!(saved["keyboard_height"], percent);
        assert!(saved.get("keyboard_size").is_none());
    }
    for percent in 74..=126 {
        let cfg =
            Config::parse(&serde_json::json!({"keyboard_height": percent}).to_string()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&cfg.to_json()).unwrap();
        assert_eq!(saved["keyboard_height"], percent.clamp(75, 125));
        assert_eq!(Config::parse(&cfg.to_json()).unwrap(), cfg);
    }
}

#[test]
fn regional_holds_keep_their_letters_and_custom_shortcuts() {
    for (code, key, symbol, letter) in [("es", "ñ", "/", "n"), ("tr", "ı", ">", "i")] {
        for split in [true, false] {
            let mut cfg = Config::default_config();
            cfg.arrangement = "auto".into();
            cfg.number_row = true;
            for expected in [symbol, "::"] {
                let layers = crate::layouts::configured_for(&cfg, split, code);
                let alts = layers[0]
                    .rows
                    .iter()
                    .flatten()
                    .find(|k| k.tap.label() == key)
                    .unwrap()
                    .alts
                    .iter()
                    .map(Action::label)
                    .collect::<Vec<_>>();
                assert_eq!(alts[0], expected);
                assert!(alts.iter().any(|a| a == letter));
                assert!(
                    layers[1]
                        .rows
                        .iter()
                        .flatten()
                        .any(|k| k.tap.label() == "$" && k.alts.iter().any(|a| a.label() == "₺"))
                );
                cfg.shortcuts.insert(format!("base:{key}"), "::".into());
                cfg = Config::parse(&cfg.to_json()).unwrap();
            }
        }
    }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.02, "{actual} != {expected}");
}

/// Rows fill the keyboard's whole-pixel height: within a pixel of the dp.
fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.5, "{actual} != {expected}");
}

fn session(cfg: Config, width_dp: f32, density: f32, screen: Screen) -> Session {
    let mut s = Session::new(cfg);
    s.set_screen(screen);
    s.set_bounds(Bounds {
        width_px: (width_dp * density).round() as u32,
        height_px: s.desired_height(density),
        density,
    });
    s
}

fn portrait(width_dp: f32) -> Screen {
    Screen {
        smallest_width_dp: width_dp,
        landscape: false,
    }
}

#[test]
fn qwerty_follows_hex_rows_by_screen_width_and_size() {
    // (smallest width, landscape) → (row step, keycap) in dp, as Gboard's.
    for (screen, step, key) in [
        (portrait(320.0), 48.0, 37.7),
        (portrait(375.0), 50.3, 40.3),
        (portrait(411.0), 58.9, 47.0),
        (
            Screen {
                smallest_width_dp: 411.0,
                landscape: true,
            },
            43.0,
            39.0,
        ),
    ] {
        let width_dp = if screen.landscape {
            590.0
        } else {
            screen.smallest_width_dp
        };
        for density in [1.0, 2.625] {
            for (size, share) in [(75, 0.75), (97, 0.97), (100, 1.0), (111, 1.11), (125, 1.25)] {
                for numbers in [false, true] {
                    let mut cfg = Config::default_config();
                    cfg.number_row = numbers;
                    cfg.keyboard_height = size;
                    let s = session(cfg, width_dp, density, screen);
                    let snap = snapshot(&s);
                    let width = (width_dp * density).round();
                    let pitch = (width - 2.0 * SIDE_DP * density) / 10.0;
                    let origin = SIDE_DP * density;
                    let rows = [(0.5, "qwertyuiop"), (1.0, "asdfghjkl"), (2.0, "zxcvbnm")];
                    for (start, letters) in rows {
                        for (col, letter) in letters.chars().enumerate() {
                            let key = snap
                                .keys
                                .iter()
                                .find(|k| k.label == letter.to_string())
                                .unwrap();
                            let x = origin + (start + col as f32) * pitch;
                            close(key.x + key.w / 2.0, x);
                            close(key.w, pitch);
                            assert_eq!(
                                s.key_at(x, key.y + key.h / 2.0).map(|g| g.id),
                                Some(key.id)
                            );
                        }
                    }
                    // Keycaps: the step scaled, the gap kept; with the number
                    // row the letters close up to 95.6% and keep their keycap.
                    let gap = step - key;
                    let step = step * share;
                    let letters = if numbers { step * 0.956 } else { step };
                    let q = snap.keys.iter().find(|k| k.label == "q").unwrap();
                    near(q.h, letters * density);
                    let keycap = if numbers {
                        (step - gap).min(letters - 2.0)
                    } else {
                        step - gap
                    };
                    near(q.h - snap.gap_y, keycap * density);
                    close(snap.gap_x, GAP_DP * density);
                    let digits = if screen.landscape { 0.814 } else { 0.892 };
                    let bottom = if screen.landscape { 2.0 } else { 6.25 };
                    let expected = if numbers {
                        TOP_DP + step * digits + 4.0 * letters + bottom + step - letters
                    } else {
                        TOP_DP + 4.0 * step + bottom
                    };
                    assert!(
                        s.desired_height(density)
                            .abs_diff((expected * density).round() as u32)
                            <= 1
                    );
                }
            }
        }
    }
}

#[test]
fn period_and_enter_share_the_corner_without_moving_space_or_backspace() {
    let s = session(Config::default_config(), 411.0, 2.5, portrait(411.0));
    let pitch = ((411.0f32 * 2.5).round() - 2.0 * SIDE_DP * 2.5) / 10.0;
    for (action, centre, units) in [
        (Action::Modifier(Modifier::Shift), 0.75, 1.5),
        (Action::Backspace, 9.25, 1.5),
        (Action::Layer("sym".into()), 0.75, 1.5),
        (Action::Text(",".into()), 2.0, 1.0),
        (Action::Emoji, 3.0, 1.0),
        (Action::Space, 5.5, 4.0),
        (Action::Text(".".into()), 8.125, 1.25),
        (Action::Enter, 9.375, 1.25),
    ] {
        let g = s
            .geometry()
            .iter()
            .find(|g| s.resolved_key(g).tap == action)
            .unwrap();
        close(g.rect.x + g.rect.w / 2.0, SIDE_DP * 2.5 + centre * pitch);
        close(g.rect.w, units * pitch);
        if action == Action::Enter {
            assert!(s.resolved_key(g).alts.is_empty());
        }
    }
}

/// The keys a thumb finds without looking, by role, on the shown layer: the
/// control row's switch, comma, spaces, period and Enter, the key starting
/// the row above it (Shift or a switch), and Backspace.
fn thumb_keys(session: &Session) -> Vec<(&'static str, Rect)> {
    let geometry = session.geometry();
    let bottom = geometry.iter().map(|g| g.row).max().unwrap();
    let mut keys = Vec::new();
    for g in geometry {
        let role = match &session.resolved_key(g).tap {
            _ if g.row == bottom && g.col == 0 => "switch",
            _ if g.row + 1 == bottom && g.col == 0 => "shift row start",
            Action::Text(t) if g.row == bottom && t == "," => "comma",
            Action::Text(t) if g.row == bottom && t == "." => "period",
            Action::Space if g.row == bottom => "space",
            Action::Enter => "enter",
            Action::Backspace => "backspace",
            _ => continue,
        };
        keys.push((role, g.rect));
    }
    keys
}

#[test]
fn switching_layers_keeps_every_thumb_control_in_place() {
    let density = 2.5;
    let symbols = Action::Layer("sym".into());
    let same = |a: &Rect, b: &Rect| {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h]
            .iter()
            .all(|d| d.abs() < 0.01)
    };
    for (width_dp, split) in [
        (320.0, false),
        (360.0, false),
        (411.0, false),
        (840.0, false),
        (840.0, true),
    ] {
        for numbers in [true, false] {
            let mut cfg = Config::default_config();
            cfg.number_row = numbers;
            cfg.wide_layout = if split {
                WideLayout::Split
            } else {
                WideLayout::Full
            };
            // Reach each layer the way a user does: its switch keys, or the
            // toolbar's text-editing tool.
            let open = |tool: Option<&str>, path: &[Action]| {
                let mut session = session(cfg.clone(), width_dp, density, portrait(width_dp));
                assert_eq!(session.mode() == Some(Mode::Split), split);
                if let Some(tool) = tool {
                    session.toolbar_action(tool, 0);
                }
                for (t, action) in (1..).zip(path) {
                    let key = session
                        .geometry()
                        .iter()
                        .find(|g| session.resolved_key(g).tap == *action)
                        .unwrap_or_else(|| panic!("no {action:?}"));
                    session.activate_key(key.id, 100 * t);
                }
                // The drawn edge and the hit boundary must agree, including
                // the part of the old Enter target now used for punctuation.
                let layer = snapshot(&session).layer;
                let keys = thumb_keys(&session);
                let enter = keys.iter().find(|(role, _)| *role == "enter").unwrap().1;
                let y = enter.y + enter.h / 2.0;
                let left = session.key_at(enter.x - 1.0, y).unwrap();
                let right = session.key_at(enter.x + 1.0, y).unwrap();
                close(left.rect.w, enter.w);
                let neighbor = if layer == "nav" {
                    Action::Clipboard
                } else {
                    Action::Text(".".into())
                };
                assert_eq!(session.resolved_key(left).tap, neighbor, "{layer}");
                assert_eq!(session.resolved_key(right).tap, Action::Enter, "{layer}");
                (layer, keys)
            };
            let (_, base) = open(None, &[]);
            let roles = |keys: &[(&'static str, Rect)]| {
                let mut roles: Vec<_> = keys.iter().map(|(role, _)| *role).collect();
                roles.sort_unstable();
                roles.dedup();
                roles
            };
            for (tool, path, layer) in [
                (None, vec![symbols.clone()], "sym"),
                (
                    None,
                    vec![symbols.clone(), Action::Layer("sym2".into())],
                    "sym2",
                ),
                (
                    None,
                    vec![symbols.clone(), Action::Layer("num".into())],
                    "num",
                ),
                (Some("text-edit"), vec![], "nav"),
            ] {
                let (shown, keys) = open(tool, &path);
                let context = format!("{layer} at {width_dp}dp, number row {numbers}");
                assert_eq!(shown, layer, "{context}");
                let mut expected = roles(&base);
                if layer == "nav" {
                    expected.retain(|role| !matches!(*role, "comma" | "period"));
                }
                assert_eq!(roles(&keys), expected, "{context}");
                for (role, rect) in &keys {
                    let at_base = base.iter().filter(|(r, _)| r == role);
                    if layer == "num" && *role == "space" {
                        // The keypad's space is narrower, but on the same row
                        // and overlapping base's space.
                        assert!(
                            at_base.clone().any(|(_, b)| b.y == rect.y
                                && b.h == rect.h
                                && rect.x < b.x + b.w
                                && b.x < rect.x + rect.w),
                            "{context}: space at {rect:?}"
                        );
                        continue;
                    }
                    assert!(
                        at_base.clone().any(|(_, b)| same(b, rect)),
                        "{context}: {role} at {rect:?}, base {:?}",
                        at_base.collect::<Vec<_>>()
                    );
                }
            }
        }
    }
}

#[test]
fn the_number_row_switch_moves_the_digits_not_the_keys() {
    for numbers in [true, false] {
        let layers = crate::layouts::layers(numbers, false);
        let taps = |layer: usize, row: usize| -> Vec<String> {
            layers[layer].rows[row]
                .iter()
                .map(|k| k.tap.label())
                .collect()
        };
        let digits: Vec<String> = "1234567890".chars().map(String::from).collect();
        assert!(
            layers
                .iter()
                .all(|l| l.rows.len() == if numbers { 5 } else { 4 })
        );
        assert_eq!(
            taps(1, 0),
            digits,
            "the symbols page always shows the digits"
        );
        if numbers {
            assert_eq!(taps(0, 0), digits);
            assert_eq!(layers[0].rows[0][0].tap_shifted.as_deref(), Some("!"));
            assert_eq!(
                taps(1, 1)[0],
                "%",
                "with the row, symbols keep their first row"
            );
            assert_eq!(taps(4, 0), ["(", ")", "/", ":"]);
        } else {
            assert_eq!(taps(0, 0)[0], "q");
            assert_eq!(layers[0].rows[0][0].alts[0], Action::Text("1".into()));
            assert_eq!(layers[0].rows[0][9].alts[0], Action::Text("0".into()));
            assert_eq!(taps(1, 1)[0], "@");
            assert_eq!(taps(4, 0)[0], "+");
        }
    }
}

#[test]
fn alternate_keyboards_keep_every_letter_and_their_shortcuts_on_both_sizes() {
    for arrangement in crate::layouts::ARRANGEMENTS {
        for split in [true, false] {
            for number_row in [true, false] {
                let mut cfg = Config {
                    arrangement: arrangement.into(),
                    number_row,
                    ..Default::default()
                };
                for (id, value) in [("base:q", "=>"), ("sym:@", "::"), ("sym2:£", "&&")] {
                    cfg.shortcuts.insert(id.into(), value.into());
                }
                let cfg = Config::parse(&cfg.to_json()).unwrap();
                let layers = crate::layouts::configured(&cfg, split);
                let keys = |i: usize| layers[i].rows.iter().flatten();
                for c in 'a'..='z' {
                    assert!(
                        keys(0).any(|k| k.tap.label() == c.to_string()),
                        "{arrangement} missing {c}"
                    );
                }
                if arrangement == "workman" || arrangement == "dvorak" {
                    let top: String = layers[0].rows[usize::from(number_row)]
                        .iter()
                        .map(|k| k.tap.label())
                        .collect();
                    assert_eq!(
                        top,
                        if arrangement == "workman" {
                            "qdrwbjfup;"
                        } else {
                            "',.pyfgcrl"
                        }
                    );
                }
                assert!(keys(0).any(|k| k.tap.label() == "q" && k.alts[0].label() == "=>"));
                for (page, tap, hold) in [(1, "::", "@"), (2, "&&", "£")] {
                    assert!(keys(page).any(|k| k.tap.label() == tap && k.alts[0].label() == hold));
                }
                assert!(keys(0).any(|k| k.tap == Action::Backspace));
                assert!(
                    keys(0).any(|k| k.tap.label() == "c"
                        && k.alts.contains(&Action::parse("copy").unwrap()))
                );
            }
        }
    }
}

#[test]
fn only_punctuation_can_be_bound_to_a_shortcut() {
    let c = Config::parse(r#"{"shortcuts":{"base:a":"paste","base:b":"ABC","base:e":"{}","sym:@":"\n","base:z":"123","base:k":"&&&&"}}"#).unwrap();
    assert_eq!(c.shortcuts.len(), 1);
    assert_eq!(c.shortcuts["base:e"], "{}");
}
