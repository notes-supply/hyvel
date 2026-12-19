//! The split keyboard on a wide (unfolded) screen: two thumb halves at the
//! outer edges built from the same keys and hold menus, the geometry at the
//! Fold7's widths, duplicate keys on both halves (tap, hold menu, hit
//! testing, the typing core's touch geometry), and switching on resize.

use crate::action::Action;
use crate::config::{Config, WideLayout};
use crate::effect::Effect;
use crate::layout::{self, Bounds, Mode, Rows, Screen};
use crate::session::Session;
use crate::snapshot::{KeySnapshot, snapshot};

use super::TEXT;

const D: f32 = 2.5;
/// 900 dp: split; 400 dp: compact.
const WIDE: u32 = 2250;
const NARROW: u32 = 1000;

fn session(cfg: Config, width: u32) -> Session {
    let mut s = Session::new(cfg);
    resize(&mut s, width);
    super::open(&mut s, TEXT, "");
    s
}

fn keys_labelled(s: &Session, label: &str) -> Vec<KeySnapshot> {
    snapshot(s)
        .keys
        .into_iter()
        .filter(|k| k.label == label)
        .collect()
}

fn tap(s: &mut Session, k: &KeySnapshot, t: &mut u64) -> Vec<Effect> {
    let (x, y) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
    *t += 50;
    let g = s.bounds_generation();
    let mut fx = s.pointer_down(0, x, y, g, *t);
    *t += 30;
    fx.extend(s.pointer_up(0, x, y, *t));
    fx
}

/// The suggestion request among `fx`.
fn requested(fx: &[Effect]) -> u64 {
    fx.iter()
        .find_map(|e| match e {
            Effect::Suggest { request } => Some(*request),
            _ => None,
        })
        .expect("suggestions requested")
}

/// The window becomes `width_px` wide, as the host measures it.
fn resize(s: &mut Session, width_px: u32) -> Vec<Effect> {
    let height_px = s.height_for_width(width_px, D);
    s.set_bounds(Bounds {
        width_px,
        height_px,
        density: D,
    })
}

#[test]
fn split_keeps_every_compact_key_and_hold_menu() {
    for numbers in [false, true] {
        let compact = crate::layouts::layers(numbers, false);
        let split = crate::layouts::layers(numbers, true);
        for (c, s) in compact.iter().zip(&split) {
            assert_eq!(c.id, s.id);
            for key in c.rows.iter().flatten() {
                let found = s
                    .rows
                    .iter()
                    .flatten()
                    .find(|k| k.tap == key.tap)
                    .unwrap_or_else(|| panic!("lost {:?} in {}", key.tap, c.id));
                assert!(
                    key.alts.iter().all(|a| found.alts.contains(a)),
                    "{:?}",
                    key.tap
                );
                assert_eq!(found.hold, key.hold);
            }
        }
        let base = &split[0].rows[usize::from(numbers)..];
        let taps = |r: usize| base[r].iter().map(|k| k.tap.label()).collect::<Vec<_>>();
        assert_eq!(taps(1).join(""), "asdfgghjkl");
        assert_eq!(taps(2)[1..9].join(""), "zxcvvbnm");
        assert_eq!(
            base[2][0].tap,
            Action::Modifier(crate::action::Modifier::Shift)
        );
        assert_eq!(base[2][9].tap, Action::Backspace);
        let bottom = &base[3];
        assert_eq!(bottom[1].tap.label(), ",");
        assert_eq!(bottom[3].tap, Action::Space);
        assert_eq!(bottom[4].tap, Action::Space);
        assert_eq!(bottom[5].tap.label(), ".");
        assert_eq!(bottom[6].tap, Action::Enter);
    }
}

/// The Galaxy Z Fold7 at One UI's density (2.625): the cover screen
/// (411 x 960 dp) and the inner one (750 x 832 dp), each turned too, as
/// (smallest width, width, landscape).
const FOLD7: [(f32, f32, bool); 4] = [
    (411.0, 411.0, false),
    (411.0, 960.0, true),
    (750.0, 750.0, false),
    (750.0, 832.0, true),
];
const FOLD7_DENSITY: f32 = 2.625;

/// Every layer, including the minimum split width, with and without digits: no two keys
/// overlap (drawn or touched), cells tile their row (a touch between
/// keycaps types the nearer key), each centre types its own key and the
/// screen's edges reach the outer keys; split halves sit against them, a
/// thumb pitch per key at most, with a middle of at least 96 dp of which
/// half a key beside each inner key types it and the rest nothing.
#[test]
fn every_key_is_apart_and_reachable_at_the_fold7_widths() {
    let d = FOLD7_DENSITY;
    let apart = |a: layout::Rect, b: layout::Rect| {
        a.x + a.w <= b.x + 0.01
            || b.x + b.w <= a.x + 0.01
            || a.y + a.h <= b.y + 0.01
            || b.y + b.h <= a.y + 0.01
    };
    let screens = FOLD7.into_iter().chain([(600.0, 600.0, false)]);
    for ((sw, width, landscape), numbers, arrangement) in screens.flat_map(|screen| {
        crate::layouts::ARRANGEMENTS
            .into_iter()
            .flat_map(move |a| [(screen, false, a), (screen, true, a)])
    }) {
        let full = (width * d).floor();
        let mut bounds = Bounds {
            width_px: full as u32,
            height_px: 0,
            density: d,
        };
        let screen = Screen {
            smallest_width_dp: sw,
            landscape,
        };
        let split = layout::can_split(full / d, Some(screen));
        assert_eq!(split, sw >= 600.0);
        let rows = Rows::new(screen, 100, numbers, split);
        let cfg = Config {
            number_row: numbers,
            arrangement: arrangement.into(),
            ..Config::default()
        };
        let layers = crate::layouts::configured(&cfg, split);
        bounds.height_px = layers
            .iter()
            .map(|l| (rows.height_dp(l) * d) as u32)
            .max()
            .unwrap();
        let mode = if split { Mode::Split } else { Mode::Compact };
        for (index, layer) in layers.iter().enumerate() {
            let keys = layout::layout_layer(index, layer, &bounds, &rows, mode);
            let typed = |x: f32, y: f32| layout::hit_test(&keys, x, y).map(|i| keys[i].rect);
            for (i, k) in keys.iter().enumerate() {
                let r = k.rect;
                assert!(
                    keys[i + 1..]
                        .iter()
                        .all(|o| apart(r, o.rect) && apart(k.hit, o.hit))
                );
                assert_eq!(typed(r.x + r.w / 2.0, r.y + r.h / 2.0), Some(r));
                let edge = (k.row == 0)
                    .then_some(0.5)
                    .or((k.row + 1 == layer.rows.len()).then_some(bounds.height_px as f32 - 0.5));
                assert!(edge.is_none_or(|y| typed(r.x + r.w / 2.0, y) == Some(r)));
                let unit = r.w / layer.rows[k.row][k.col].width;
                assert!(!split || unit <= layout::THUMB_PITCH_DP * d + 0.01);
            }
            for row in 0..layer.rows.len() {
                let row_keys: Vec<_> = keys
                    .iter()
                    .filter(|k| k.row == row)
                    .map(|k| k.rect)
                    .collect();
                let (first, last) = (row_keys[0], row_keys[row_keys.len() - 1]);
                let y = first.y + first.h / 2.0;
                assert_eq!(
                    (typed(0.0, y), typed(full - 0.5, y)),
                    (Some(first), Some(last))
                );
                let gap = |p: &[layout::Rect]| p[1].x - p[0].x - p[0].w;
                let apart = row_keys.windows(2).filter(|p| gap(p) > 0.01).count();
                assert_eq!(apart, split as usize, "{} row {row}", layer.id);
                if !split {
                    continue;
                }
                let inset = if layer.id == "base" && row == usize::from(numbers) + 1 {
                    first.w / 2.0
                } else {
                    0.0
                };
                assert!((first.x - layout::SIDE_DP * d - inset).abs() < 0.01);
                assert!((last.x + last.w - full + layout::SIDE_DP * d + inset).abs() < 0.01);
                let pair = row_keys
                    .windows(2)
                    .max_by(|a, b| gap(a).total_cmp(&gap(b)))
                    .unwrap();
                let (left, right, middle) = (pair[0], pair[1], gap(pair));
                assert!(
                    middle >= layout::SPLIT_GAP_DP * d - 0.5,
                    "{} row {row}",
                    layer.id
                );
                let reach = (first.w / layer.rows[row][0].width).min(middle) / 2.0;
                assert_eq!(typed(left.x + left.w + reach - 1.0, y), Some(left));
                assert_eq!(typed(right.x - reach + 1.0, y), Some(right));
                if middle > 2.0 * reach + 2.0 {
                    assert_eq!(typed(left.x + left.w + middle / 2.0, y), None);
                }
            }
        }
    }
}

/// Unfolded, through the host's measure-and-resize path: square 52 dp
/// thumb cells (rows 95.6% of that beside the number row; phone landscape's
/// turned), a middle of 174 dp (256 turned) and 256 dp of rows (205 turned).
#[test]
fn the_fold7_unfolded_keys_are_square_thumb_keys_with_a_narrow_middle() {
    let d = FOLD7_DENSITY;
    for (width, landscape, step, middle, height) in [
        (750.0, false, 49.7, 174.2, 255.8),
        (832.0, true, 41.1, 256.2, 205.0),
    ] {
        let mut s = Session::new(Config::default());
        s.set_screen(Screen {
            smallest_width_dp: 750.0,
            landscape,
        });
        let width_px = (width * d).round() as u32;
        let height_px = s.height_for_width(width_px, d);
        s.set_bounds(Bounds {
            width_px,
            height_px,
            density: d,
        });
        assert_eq!(height_px, s.desired_height(d));
        let [q, a] = ["q", "a"].map(|l| keys_labelled(&s, l).remove(0));
        let v = keys_labelled(&s, "v");
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.6, "{a} != {b}");
        near(q.w / d, 52.0);
        near((a.y - q.y) / d, step);
        near((v[1].x - v[0].x - v[0].w) / d, middle);
        near(s.desired_height(d) as f32 / d, height);
    }
}

#[test]
fn the_keypad_is_on_the_right_with_zero_under_the_middle_column() {
    let layer = crate::layouts::layers(true, true).remove(4);
    let rows = Rows::new(
        Screen {
            smallest_width_dp: 840.0,
            landscape: false,
        },
        100,
        true,
        true,
    );
    let bounds = Bounds {
        width_px: 840,
        height_px: 300,
        density: 1.0,
    };
    let keys = layout::layout_layer(4, &layer, &bounds, &rows, Mode::Split);
    let digit = |text: &str| {
        keys.iter()
            .find(|g| layer.rows[g.row][g.col].tap == Action::Text(text.into()))
            .unwrap()
            .rect
    };
    for text in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"] {
        assert!(digit(text).x >= 420.0);
    }
    for column in [["1", "4", "7"], ["2", "5", "8"], ["3", "6", "9"]] {
        assert_eq!(digit(column[0]).x, digit(column[1]).x);
        assert_eq!(digit(column[1]).x, digit(column[2]).x);
    }
    let centre = |k: layout::Rect| k.x + k.w / 2.0;
    assert!((centre(digit("0")) - centre(digit("2"))).abs() < 0.01);
}

#[test]
fn either_thumb_types_the_same_letter_and_opens_its_own_shortcut() {
    for letter in ["g", "v"] {
        let mut cfg = Config::default();
        cfg.shortcuts.insert(format!("base:{letter}"), "=>".into());
        let mut s = session(cfg, WIDE);
        let keys = keys_labelled(&s, letter);
        assert_eq!(keys.len(), 2);
        let centre = WIDE as f32 / 2.0;
        assert!(keys[0].x + keys[0].w <= centre && keys[1].x >= centre);
        assert_ne!(keys[0].id, keys[1].id);
        let mut t = 1000;
        let mut text = String::new();
        for k in keys {
            assert_eq!(s.key_at(k.x + k.w / 2.0, k.y + k.h / 2.0).unwrap().id, k.id);
            text.push_str(letter);
            assert!(tap(&mut s, &k, &mut t).contains(&Effect::SetComposing { text: text.clone() }));
            assert!(!s.open_alternatives(k.id).is_empty());
            let menu = snapshot(&s).popup.expect("menu");
            assert_eq!(menu.key, k.id);
            assert!(menu.cells.iter().any(|key| key.label == "=>"));
            s.cancel_all();
        }
    }
}

#[test]
fn the_typing_core_sees_a_right_half_g_as_g() {
    let mut s = session(Config::default(), WIDE);
    let gs = keys_labelled(&s, "g");
    // Near the top-left corner of the right-half G.
    let k = &gs[1];
    let (x, y) = (k.x + k.w * 0.25, k.y + k.h * 0.25);
    let g = s.bounds_generation();
    let mut fx = s.pointer_down(0, x, y, g, 1050);
    fx.extend(s.pointer_up(0, x, y, 1080));
    let request = requested(&fx);
    let q = s.suggestion_query(request).unwrap();
    assert_eq!(q.typed, "g");
    let (tx, ty) = q.extra.touches[0];
    // Mapped onto the left G (the key the typing core's grid has), at the
    // same relative position.
    let left = &gs[0];
    assert!(
        (tx as f32 - (left.x + left.w * 0.25)).abs() <= 1.5
            && (ty as f32 - (left.y + left.h * 0.25)).abs() <= 1.5,
        "({tx}, {ty}) vs left G at {:?}",
        (left.x, left.y)
    );
    let grid = q.extra.grid.expect("grid");
    assert_eq!(grid.centres.iter().filter(|(c, _)| *c == 'g').count(), 1);
}

#[test]
fn resizing_switches_the_arrangement_and_cancels_what_belonged_to_the_old_one() {
    let mut s = session(Config::default(), WIDE);
    let gs = keys_labelled(&s, "g");
    // Type a letter, then hold the right-half G while the window narrows.
    let mut t = 1000;
    tap(&mut s, &gs[0], &mut t);
    let g = s.bounds_generation();
    let k = &gs[1];
    s.pointer_down(7, k.x + k.w / 2.0, k.y + k.h / 2.0, g, t + 50);
    let pending = s.pending_timers();
    let fx = resize(&mut s, NARROW);
    assert_eq!(s.mode(), Some(Mode::Compact));
    assert!(fx.contains(&Effect::Redraw { layout: true }));
    assert_eq!(keys_labelled(&s, "g").len(), 1);
    // The held key is gone: releasing it types nothing.
    let up = s.pointer_up(7, 0.0, 0.0, t + 100);
    assert!(
        !up.iter()
            .any(|e| matches!(e, Effect::SetComposing { text } if text.len() > 1)),
        "{up:?}"
    );
    assert!(s.pending_timers() <= pending);
    // Touches recorded on the split keys are not used on the compact ones.
    let fx = {
        let k = &keys_labelled(&s, "h")[0];
        let g = s.bounds_generation();
        let mut f = s.pointer_down(0, k.x + k.w / 2.0, k.y + k.h / 2.0, g, t + 200);
        f.extend(s.pointer_up(0, k.x + k.w / 2.0, k.y + k.h / 2.0, t + 230));
        f
    };
    let request = requested(&fx);
    let q = s.suggestion_query(request).unwrap();
    assert_eq!(q.typed, "gh");
    assert!(
        q.extra.touches.is_empty(),
        "stale split touches dropped: {:?}",
        q.extra.touches
    );
    // Wide again: split.
    resize(&mut s, WIDE);
    assert_eq!(keys_labelled(&s, "g").len(), 2);
}

/// A suggestion still in flight when the arrangement changes is dropped.
#[test]
fn a_suggestion_in_flight_is_dropped_on_a_mode_change() {
    let mut s = session(Config::default(), WIDE);
    let mut t = 1000;
    let g = keys_labelled(&s, "g").remove(1);
    let fx = tap(&mut s, &g, &mut t);
    let request = requested(&fx);
    let q = s.suggestion_query(request).unwrap();
    let pred = crate::predict::Predictor::new().suggest(Some(&super::contextual::typing()), &q);
    resize(&mut s, NARROW);
    assert!(s.suggestion_result(request, pred).is_empty());
    assert_eq!(s.candidates(), ["g"], "only the word as typed is pickable");
}

#[test]
fn switching_to_full_width_keeps_the_word_and_restores_the_original_frame() {
    let d = FOLD7_DENSITY;
    let width = (750.0 * d).round() as u32;
    let mut s = Session::new(Config::parse(r#"{"unfolded_split":false,"theme":"dark"}"#).unwrap());
    s.set_screen(Screen {
        smallest_width_dp: 750.0,
        landscape: false,
    });
    let height_px = s.height_for_width(width, d);
    s.set_bounds(Bounds {
        width_px: width,
        height_px,
        density: d,
    });
    super::open(&mut s, TEXT, "");
    assert_eq!(s.mode(), Some(Mode::Split));
    let mut t = 1000;
    let g = keys_labelled(&s, "g").remove(1);
    tap(&mut s, &g, &mut t);
    let mut cfg = s.config().clone();
    cfg.wide_layout = WideLayout::Full;
    let fx = s.set_config(cfg);
    assert!(fx.iter().all(|e| !e.is_edit()));
    assert_eq!(s.mode(), Some(Mode::Compact));
    let saved = Config::parse(&s.config().to_json()).unwrap();
    assert_eq!(saved.theme, "dark");
    assert_eq!(session(saved, WIDE).mode(), Some(Mode::Compact));
    let a = keys_labelled(&s, "a").remove(0);
    assert!(tap(&mut s, &a, &mut t).contains(&Effect::SetComposing { text: "ga".into() }));
    let row: Vec<KeySnapshot> = "qwertyuiop"
        .chars()
        .map(|c| keys_labelled(&s, &c.to_string()).remove(0))
        .collect();
    assert!(row[0].x / d < 6.0, "Q at the left edge");
    assert!(
        (width as f32 - (row[9].x + row[9].w)) / d < 6.0,
        "P at the right edge"
    );
    for pair in row.windows(2) {
        let gap = (pair[1].x - pair[0].x - pair[0].w) / d;
        assert!(gap < 8.0, "no dead middle: {gap} dp between keys");
    }
    assert_eq!(keys_labelled(&s, "g").len(), 1);
}

#[test]
fn keyboard_and_toolbar_follow_the_width_across_apps_folds_and_turns() {
    let mut s = session(Config::default(), NARROW);
    for (smallest_width_dp, landscape, width, expected) in [
        (343., false, 1802, true),    // IME spans both apps
        (685., false, NARROW, false), // a narrow window
        (750., true, WIDE, true),
        (411., true, WIDE, false), // rotated cover
        (750., false, WIDE, true),
    ] {
        s.set_screen(Screen {
            smallest_width_dp,
            landscape,
        });
        let fx = resize(&mut s, width);
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::Status {status} if status.split == expected))
        );
        assert_eq!(snapshot(&s).split, expected);
    }
}
