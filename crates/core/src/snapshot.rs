//! Bounded presentation snapshot consumed by the Java key surface, its
//! hold-menu overlay and its accessibility node provider. Fetched only after
//! a `Redraw { layout: true }`. One geometry: the rectangles here are the
//! ones Rust hit-tests against.

use serde::Serialize;

use crate::action::{Action, Modifier};
use crate::session::Session;

#[derive(Serialize)]
pub struct Snapshot {
    /// Geometry generation; the host passes it back with each touch.
    pub bounds_gen: u32,
    pub layer: String,
    pub split: bool,
    /// Drawn space between keycaps (px): each key is drawn inset by half of
    /// it on every side. Decorative only; touches use the key rectangles.
    pub gap_x: f32,
    pub gap_y: f32,
    pub keys: Vec<KeySnapshot>,
    /// The open hold menu, drawn over the keys (and the strips above them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub popup: Option<PopupSnapshot>,
}

#[derive(Serialize)]
pub struct KeySnapshot {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Text drawn on the key (also the fallback when an icon is missing).
    pub label: String,
    /// Semantic icon token for function keys (host icon catalog). A custom
    /// label always wins over an icon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<&'static str>,
    /// Spoken label including state, e.g. "Shift, locked".
    pub a11y: String,
    /// 0 = ordinary text key, 1 = function key, 2 = active, 3 = locked,
    /// 4 = primary (enter).
    pub style: u8,
    /// Hint shown in the corner: the first alternative, or the hold layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Accessibility actions beyond a click: `alternatives` (open the hold
    /// menu) and `hold` (the non-gesture equivalent of holding).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<A11yAction>,
}

#[derive(Serialize)]
pub struct A11yAction {
    pub id: &'static str,
    pub label: String,
}

#[derive(Serialize)]
pub struct PopupSnapshot {
    /// Interaction token for `pick_alternative`.
    pub id: u64,
    pub key: u32,
    /// Opened by accessibility (no finger owns it).
    pub accessible: bool,
    /// Directional previews should leave the next key visible for rollover.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    /// Selected entry, -1 when the finger has slid away (release cancels).
    pub selected: i32,
    pub cells: Vec<CellSnapshot>,
}

#[derive(Serialize)]
pub struct CellSnapshot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
    /// Icon token for a command entry without a label (host icon catalog).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<&'static str>,
    pub a11y: String,
}

pub fn snapshot(s: &Session) -> Snapshot {
    let mode = s.lang_mode();
    let shift = s.shift_letters();
    let active = s.active_layer();
    let active_kana = s.layer_id(active) == Some("kana");
    let converting = s.converting();
    let keys = s
        .geometry()
        .iter()
        .map(|g| {
            let key = s.resolved_key(g);
            let mut label = key
                .label
                .clone()
                .unwrap_or_else(|| match s.tap_action(key) {
                    Action::Text(t) | Action::Layer(t) => t,
                    other => other.label(),
                });
            if shift && matches!(key.tap, Action::Text(_)) && key.label.is_none() {
                label = crate::typing::orthography::shifted(mode.layout(), &label);
            }
            if key.tap == Action::Space && key.label.is_none() {
                let profile = crate::typing::profiles::lookup;
                label = match &mode {
                    crate::predict::LangMode::Auto(group) => {
                        let badge =
                            |i: usize| profile(group[i].code).map_or(group[i].code, |p| p.badge);
                        if group.len() == 2 {
                            format!("{} · {}", badge(0), badge(1))
                        } else {
                            format!("{} +{}", badge(0), group.len() - 1)
                        }
                    }
                    crate::predict::LangMode::Single(c) => {
                        profile(c).map_or(*c, |p| p.native).into()
                    }
                };
            }
            let kana_return =
                matches!(&key.tap, Action::Layer(layer) if layer == "base") && s.kana_flick();
            if kana_return {
                label = "かな".into();
            }
            if converting {
                match (
                    key.tap == Action::Space,
                    key.tap == Action::Enter,
                    mode.layout(),
                ) {
                    (true, _, "ja") => label = "変換".into(),
                    (true, _, _) => label = "转换".into(),
                    (_, true, "ja") => label = "確定".into(),
                    (_, true, _) => label = "原文".into(),
                    _ => {}
                }
            }
            let icon = if key.label.is_none() {
                match &key.tap {
                    Action::Enter if converting => None,
                    Action::Enter if s.enter_searches() => Some("search"),
                    Action::Modifier(Modifier::Shift) if s.modifier_state(Modifier::Shift) == 2 => {
                        Some("shift_locked")
                    }
                    a => a.icon(),
                }
            } else {
                None
            };
            let mut a11y = match (&key.label, &key.tap) {
                (_, Action::Enter) if converting => "Enter, keep as typed".into(),
                (_, Action::Space) if converting => "Space, convert".into(),
                (_, Action::Enter) if icon == Some("search") => "Search".into(),
                (_, Action::Backspace) if s.emoji_search() => "Backspace, delete in app".into(),
                (_, Action::Layer(_)) if kana_return => "Japanese kana".into(),
                (_, Action::KanaToggle) if label == "ABC" => "Latin letters".into(),
                (_, Action::Text(_)) if label == "小゛゜" => {
                    "Small kana, dakuten, handakuten".into()
                }
                (_, Action::Text(_)) => label.clone(),
                (_, tap) => tap.spoken(),
            };
            if key.tap == Action::Space {
                match &mode {
                    crate::predict::LangMode::Single(c) => {
                        a11y.push_str(", ");
                        a11y.push_str(crate::typing::profiles::lookup(c).map_or(c, |p| p.name));
                    }
                    crate::predict::LangMode::Auto(group) => {
                        a11y.push_str(&format!(", automatic, {} languages", group.len()));
                    }
                }
            }
            let mut style = match key.tap {
                Action::Space if active_kana => 1,
                Action::Text(_) if active_kana && label == "小゛゜" => 1,
                Action::Text(_) | Action::Space => 0,
                Action::Enter => 4,
                _ => 1,
            };
            if let Action::Modifier(m) = key.tap {
                let state = s.modifier_state(m);
                if state == 2 {
                    style = 3;
                    a11y.push_str(", locked");
                } else if state == 1 || (m == Modifier::Shift && shift) {
                    style = 2;
                    a11y.push_str(", on");
                }
            }
            if let Action::Layer(l) = &key.tap
                && s.layer_id(active).is_some_and(|x| x == l)
            {
                style = 2;
            }
            let mut actions = Vec::new();
            let mut hint = None;
            if let Some(Action::Cursor) = &key.hold {
                // The drag has no accessible form of its own: the action
                // opens the text-editing keys instead.
                a11y.push_str(", drag sideways to move the cursor");
                actions.push(A11yAction {
                    id: "hold",
                    label: Action::TextEdit.spoken(),
                });
            }
            if !key.alts.is_empty() {
                let mut label = String::with_capacity(48);
                label.push_str("Alternatives: ");
                for (i, alt) in key.alts.iter().take(6).enumerate() {
                    if i != 0 {
                        label.push_str(", ");
                    }
                    match alt {
                        Action::Text(t) => label.push_str(t),
                        other => label.push_str(&other.spoken()),
                    }
                }
                if key.alts.len() > 6 {
                    label.push_str(", …");
                }
                actions.push(A11yAction {
                    id: "alternatives",
                    label,
                });
                if !s.is_flick_key(g) {
                    hint = Some(key.alts[0].label());
                }
            }
            KeySnapshot {
                id: g.id,
                x: g.rect.x,
                y: g.rect.y,
                w: g.rect.w,
                h: g.rect.h,
                label,
                icon,
                a11y,
                style,
                hint,
                actions,
            }
        })
        .collect();
    let popup = s.popup_view();
    let (gap_x, gap_y) = s.key_gaps_px();
    Snapshot {
        bounds_gen: s.bounds_generation(),
        layer: s.layer_id(active).unwrap_or("base").to_string(),
        split: s.mode() == Some(crate::layout::Mode::Split),
        gap_x,
        gap_y,
        keys,
        popup,
    }
}
