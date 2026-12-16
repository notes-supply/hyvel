//! Host estimate of per-event core cost including JSON encoding, i.e. what
//! each JNI call does besides crossing the boundary.
//! `cargo run -p hyvel-core --release --example boundary_cost`
use std::time::Instant;

use hyvel_core::config::Config;
use hyvel_core::layout::Bounds;
use hyvel_core::session::{EditorKind, EditorProfile, EnterAction, Session};
use hyvel_core::snapshot::snapshot;
use hyvel_core::text::Utf16;

fn main() -> Result<(), serde_json::Error> {
    let mut s = Session::new(Config::default_config());
    let h = s.desired_height(2.4375);
    s.set_bounds(Bounds {
        width_px: 1080,
        height_px: h,
        density: 2.4375,
    });
    let profile = EditorProfile {
        kind: EditorKind::Text,
        multiline: true,
        enter_action: EnterAction::None,
        private: false,
        search: false,
    };
    s.start_input(
        profile,
        Utf16(0),
        Utf16(0),
        Some(String::new()),
        Some(String::new()),
        false,
    );
    let keys: Vec<(f32, f32)> = s
        .geometry()
        .iter()
        .filter(|g| g.row < 2)
        .map(|g| (g.rect.x + g.rect.w / 2.0, g.rect.y + g.rect.h / 2.0))
        .collect();
    let n = 20_000;
    let mut bytes = 0usize;
    let t = Instant::now();
    for i in 0..n {
        let (x, y) = keys[i % keys.len()];
        let g = s.bounds_generation();
        bytes += serde_json::to_string(&s.pointer_down(0, x, y, g, i as u64 * 100))?.len();
        bytes += serde_json::to_string(&s.pointer_up(0, x, y, i as u64 * 100 + 50))?.len();
        if i % 30 == 29 {
            // Commit a word now and then so composition stays bounded.
            s.finish_input();
            s.start_input(
                profile,
                Utf16(0),
                Utf16(0),
                Some(String::new()),
                Some(String::new()),
                false,
            );
        }
    }
    let per_tap = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    let t = Instant::now();
    let mut snap_bytes = 0;
    for _ in 0..2000 {
        snap_bytes = serde_json::to_string(&snapshot(&s))?.len();
    }
    let per_snap = t.elapsed().as_secs_f64() * 1e6 / 2000.0;
    println!(
        "tap (down+up) reducer+JSON: {per_tap:.2} µs, {:.0} bytes of effects JSON per tap",
        bytes as f64 / n as f64
    );
    println!(
        "snapshot build+JSON: {per_snap:.1} µs, {snap_bytes} bytes for {} keys",
        s.geometry().len()
    );
    Ok(())
}
