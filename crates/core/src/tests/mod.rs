//! Host tests of the core, by behaviour: each protects something a user,
//! the editor or the data export would notice. `docs/test-map.md` maps
//! each contract to its tests.
//!
//! - `typing_gate`, `autocorrect`: typing quality floors on the shipped
//!   models (held-out sentences; slips fixed, real words kept).
//! - `typing_core`, `contextual`, `typing_features`: the session typing
//!   through the typing core: corrections and their undo, next words,
//!   staleness, code and privacy rules, learning, voice consent (`typing_features`
//!   holds the shared `H` harness).
//! - `clipboard`: paste, clipboard history, pins and the just-copied chip.
//! - `swipe`: the decoder's accuracy floors and the gesture end to end.
//! - `keys_and_editing`, `hold_menu`, `layouts`, `split`: keys, modifiers,
//!   hold menus, the space drag, positions across layers and split mode.
//! - `dataset`, `agent_log`: the personal dataset's privacy, span and
//!   bounds rules; the demo session and the export's reading view.
//! - `dictation_flow`: dictation against a synthetic editor: insertion,
//!   interruption, recovery, cleanup.
//! - `emoji`: the emoji panel.

mod agent_log;
mod android_dictionary;
mod autocorrect;
mod clipboard;
mod contextual;
mod dataset;
mod dictation_flow;
mod emoji;
mod flick;
mod hold_menu;
mod keys_and_editing;
mod languages;
mod layouts;
mod split;
mod swipe;
mod typing_core;
pub(crate) mod typing_features;
mod typing_feel;
mod typing_gate;

use crate::config::Config;
use crate::dataset::{MotionAction, MotionInput, PointerTrack, RawSample};
use crate::effect::Effect;
use crate::layout::Bounds;
use crate::session::{EditorKind, EditorProfile, EnterAction, Session};
use crate::snapshot::snapshot;
use crate::text::Utf16;

/// Timers scheduled in one host call, in effect order.
fn timers(fx: &[Effect]) -> impl DoubleEndedIterator<Item = (u64, u32)> {
    fx.iter().filter_map(|e| match e {
        Effect::ScheduleTimer { token, delay_ms } => Some((*token, *delay_ms)),
        _ => None,
    })
}

fn deadline(fx: &[Effect], ms: u32) -> u64 {
    timers(fx)
        .find(|&(_, delay)| delay == ms)
        .expect("deadline scheduled")
        .0
}

/// One motion event of finger `id` from `device` on the current geometry.
pub(crate) fn motion(
    s: &Session,
    action: MotionAction,
    id: i32,
    samples: Vec<RawSample>,
    time_ms: u64,
    device: i32,
) -> MotionInput {
    MotionInput {
        action,
        action_index: 0,
        bounds_gen: s.bounds_generation(),
        time_ms,
        device: Some(device),
        pointers: vec![PointerTrack { id, samples }],
        history_dropped: 0,
    }
}

/// A plain multi-line text field.
pub(crate) const TEXT: EditorProfile = EditorProfile {
    kind: EditorKind::Text,
    multiline: true,
    enter_action: EnterAction::None,
    private: false,
    search: false,
};

/// A session laid out `width_px` wide at `density`, as the host measures it.
pub(crate) fn sized(cfg: Config, width_px: u32, density: f32) -> Session {
    let mut s = Session::new(cfg);
    let height_px = s.desired_height(density);
    s.set_bounds(Bounds {
        width_px,
        height_px,
        density,
    });
    s
}

/// The host focuses a field of `profile` holding `before`, the cursor at
/// its end and nothing after it.
pub(crate) fn open(s: &mut Session, profile: EditorProfile, before: &str) -> Vec<Effect> {
    let at = Utf16::of(before);
    s.start_input(
        profile,
        at,
        at,
        Some(before.into()),
        Some(String::new()),
        false,
    )
}

/// The rectangle (x, y, w, h) of the key labelled `label`, or named so for
/// accessibility.
pub(crate) fn key_rect(s: &Session, label: &str) -> (f32, f32, f32, f32) {
    let snap = snapshot(s);
    let k = snap
        .keys
        .iter()
        .find(|k| {
            k.label == label
                || k.a11y
                    .split(',')
                    .next()
                    .is_some_and(|a| a.eq_ignore_ascii_case(label))
        })
        .unwrap_or_else(|| panic!("no key {label:?} on layer {}", snap.layer));
    (k.x, k.y, k.w, k.h)
}

/// The centre of the key [`key_rect`] finds.
pub(crate) fn centre(s: &Session, label: &str) -> (f32, f32) {
    let (x, y, w, h) = key_rect(s, label);
    (x + w / 2.0, y + h / 2.0)
}
