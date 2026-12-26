//! Reads questions (see `../../ask.py`) and prints the old core's answers, lengths in dp.
use hyvel_core::{config::Config, dataset::*, effect::*, layout::*, session::*, snapshot::snapshot, text::Utf16};
use std::io::{BufRead, Write};

fn open(w: &[&str]) -> (Session, f32) {
    let (n, f) = (|i: usize| w[i].parse::<u32>().unwrap(), |i: usize| w[i].parse::<f32>().unwrap());
    let cfg = serde_json::json!({
        "language": w[1], "languages": [w[1]], "arrangement": w[2], "number_row": w[3] == "1",
        "wide_layout": if w[4] == "1" { "split" } else { "full" }, "kana_flick": w[5] == "1", "keyboard_height": n(6),
        "word_delete_ms": 0, "haptics": 25,
        "shortcuts": if w[14] == "1" { serde_json::json!({"base:q": "=>", "sym:@": "::", "sym2:£": "&&", "base:ñ": "::"}) } else { serde_json::json!({}) },
    });
    let mut s = Session::new(Config::parse(&cfg.to_string()).unwrap());
    let d = f(8);
    s.set_screen(Screen { smallest_width_dp: f(9), landscape: w[10] == "1" });
    s.set_overlay_above((f(11) * d).round() as u32);
    let height_px = s.height_for_width(n(7), d);
    s.set_bounds(Bounds { width_px: n(7), height_px, density: d });
    let kind = match w[12] { "email" => EditorKind::Email, "url" => EditorKind::Url, "raw" => EditorKind::Raw, "emoji" => EditorKind::EmojiSearch, _ => EditorKind::Text };
    let search = w[12] == "search";
    let enter_action = if search { EnterAction::Standard } else { EnterAction::None };
    let profile = EditorProfile { kind, multiline: false, enter_action, private: false, search };
    s.start_input(profile, Utf16(0), Utf16(0), Some(String::new()), Some(String::new()), false);
    (s, d)
}

fn keys(w: &[&str], out: &mut impl Write) {
    let (mut s, d) = open(w);
    writeln!(out, "height {}", s.desired_height(d)).unwrap();
    let shift = snapshot(&s).keys.iter().find(|k| k.a11y.starts_with("Shift")).map(|k| k.id);
    for t in 0..w[13].parse::<u64>().unwrap() { if let Some(id) = shift { s.activate_key(id, 1000 + t * 100); } }
    let pages: &[&str] = if w[5] == "1" && w[1] == "ja" { &["base", "sym", "sym2", "nav", "num", "kana-toggle"] } else { &["base", "sym", "sym2", "nav", "num"] };
    for page in pages {
        if *page == "kana-toggle" { s.toolbar_action("layer:base", 0); s.toolbar_action(page, 0); } else { s.toolbar_action(&format!("layer:{page}"), 0); }
        let snap = snapshot(&s);
        writeln!(out, "page {} gap {} {}", snap.layer, snap.gap_x / d, snap.gap_y / d).unwrap();
        for k in &snap.keys {
            let menu = k.actions.iter().find(|a| a.id == "alternatives").map_or("", |a| &a.label);
            let drags = k.actions.iter().any(|a| a.id == "hold");
            writeln!(out, "key {} {} {} {}¦{}¦{}¦{}¦{}¦{}¦{}¦{}", k.x / d, k.y / d, k.w / d, k.h / d, k.label, k.icon.unwrap_or(""), k.a11y, k.style, k.hint.as_deref().unwrap_or(""), menu, drags).unwrap();
            if menu.is_empty() || w[15] == "0" { continue }
            s.open_alternatives(k.id);
            let p = snapshot(&s).popup.unwrap();
            for c in &p.cells { writeln!(out, "cell {} {} {} {}¦{}¦{}¦{}", c.x / d, c.y / d, c.w / d, c.h / d, c.label, c.icon.unwrap_or(""), c.a11y).unwrap(); }
            s.close_alternatives();
        }
        // Whose is a touch anywhere?
        let (wide, high) = (w[7].parse::<f32>().unwrap() / d, s.desired_height(d) as f32 / d);
        let mut hits = String::new();
        for i in 0..23 * 9 {
            let (x, y) = (wide * ((i % 23) as f32 + 0.37) / 23.0, high * ((i / 23) as f32 + 0.41) / 9.0);
            let at = s.key_at(x * d, y * d).map(|g| s.geometry().iter().position(|k| k.id == g.id).unwrap() as i32).unwrap_or(-1);
            hits.push_str(&format!("{at},"));
        }
        writeln!(out, "hits {hits}").unwrap();
    }
}

struct Play { s: Session, timers: Vec<(u64, u64)> }

impl Play {
    fn take(&mut self, fx: Vec<Effect>, now: u64, out: &mut Vec<String>) {
        for e in fx {
            match e {
                Effect::ScheduleTimer { token, delay_ms } => self.timers.push((now + u64::from(delay_ms), token)),
                Effect::CancelTimer { token } => self.timers.retain(|t| t.1 != token),
                Effect::CommitText { text } => out.push(format!("T{text}")),
                Effect::Key { key, meta } => out.push(format!("K{key}:{meta}")),
                Effect::Haptic { kind, .. } => out.push(format!("H{kind:?}")),
                Effect::OpenSettings { .. } => out.push("settings".into()),
                Effect::SwitchIme => out.push("keyboards".into()),
                Effect::ShowPanel { panel, .. } => out.push(panel),
                Effect::Context { action } => out.push(format!("{action:?}")),
                Effect::Paste => out.push("Paste".into()),
                _ => {}
            }
        }
    }
    fn until(&mut self, now: u64, out: &mut Vec<String>) {
        while let Some(i) = (0..self.timers.len()).filter(|&i| self.timers[i].0 <= now).min_by_key(|&i| self.timers[i]) {
            let (at, token) = self.timers.remove(i);
            let fx = self.s.timer(token, at);
            self.take(fx, at, out);
        }
    }
}

/// Microseconds each, the best of ten rounds.
fn speed(w: &[&str]) {
    let (mut s, _) = open(w);
    let (keys, generation) = (s.geometry().to_vec(), s.bounds_generation());
    let time = |what: &str, n: u64, f: &mut dyn FnMut(u64)| {
        let best = (0..10).map(|r| { let t = std::time::Instant::now(); for i in 0..n { f(r * n + i) } t.elapsed().as_secs_f64() }).fold(f64::MAX, f64::min);
        println!("{what} {:.2}", best * 1e6 / n as f64);
    };
    time("tap", 2000, &mut |i| {
        let k = keys[10 + (i % 19) as usize].rect;
        let (x, y) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
        s.pointer_down(1, x, y, generation, i * 100);
        std::hint::black_box(s.pointer_up(1, x, y, i * 100 + 50));
    });
    let mut bytes = 0;
    time("draw", 500, &mut |_| bytes = serde_json::to_string(&snapshot(&s)).unwrap().len());
    let height_px = s.desired_height(2.625);
    time("resize", 200, &mut |i| { s.set_bounds(Bounds { width_px: 1079 + (i % 2) as u32, height_px, density: 2.625 }); });
    let mut cfg = s.config().clone();
    time("settings", 200, &mut |i| { cfg.number_row = i % 2 == 0; s.set_config(cfg.clone()); });
    println!("bytes {bytes}");
}

fn main() {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut play: Option<Play> = None;
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let w: Vec<&str> = line.split(' ').collect();
        writeln!(out, "# {line}").unwrap();
        match w[0] {
            "keys" => keys(&w, &mut out),
            "speed" => { out.flush().unwrap(); speed(&w) }
            "play" => play = Some(Play { s: open(&w).0, timers: vec![] }),
            action => {
                let p = play.as_mut().unwrap();
                let (id, x, y, now) = (w[1].parse::<i32>().unwrap(), w[2].parse::<f32>().unwrap(), w[3].parse::<f32>().unwrap(), w[4].parse::<u64>().unwrap());
                let mut did = Vec::new();
                p.until(now, &mut did);
                let fx = match action {
                    "cancel" => p.s.cancel_all(),
                    "wait" => vec![],
                    _ => p.s.motion(&MotionInput {
                        action: match action { "down" => MotionAction::Down, "move" => MotionAction::Move, _ => MotionAction::Up },
                        action_index: 0, bounds_gen: p.s.bounds_generation(), time_ms: now, device: None, history_dropped: 0,
                        pointers: vec![PointerTrack { id, samples: vec![RawSample { x, y, ..Default::default() }] }],
                    }),
                };
                p.take(fx, now, &mut did);
                let snap = snapshot(&p.s);
                let menu = snap.popup.as_ref().map_or("-".into(), |m| m.selected.to_string());
                let shift = p.s.modifier_state(hyvel_core::action::Modifier::Shift);
                let mut down: Vec<usize> = p.s.pressed_keys().filter_map(|id| snap.keys.iter().position(|k| k.id == id)).collect();
                down.sort_unstable();
                down.dedup();
                writeln!(out, "did {} page {} shift {shift} menu {menu} down {down:?}", did.join(" "), snap.layer).unwrap();
            }
        }
    }
}
