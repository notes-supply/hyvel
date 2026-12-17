//! "Export for hex": the stored records as hex's typing logs (iPhone Hex's
//! "Record typing logs", NDJSON schema 1, one file per local day), hex's
//! zero-text replay scorecard over them, and the personal vocabulary as a
//! `hex.words` version 1 file. Formats: anomalyco/hex `ios/docs/typing-logs.md`
//! and `docs/specs/hex-words.md` (MIT). Field mapping: `docs/personal-dataset.md`.
//!
//! The output is a stream of lines for the host to zip: a line `#<name>`
//! starts the file `<name>`; every other line belongs to the file started
//! last. `#!summary` is followed by one JSON line for the host's message,
//! never written. Nothing is added that the records do not hold, and what
//! the records leave out (text of the app, clipboard, dictation) stays out.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::card::{Scorecard, hex_words};
use super::{Body, EditOp, Envelope, Geometry, Gesture, Outcome, Via, content_id};

/// A moved sample is written once the finger moved this far (pt) and this
/// long (ms) since the last line for it (hex's throttle).
const MOVE_PT: f64 = 2.0;
const MOVE_MS: f64 = 8.0;
/// Gestures remembered for the edits that follow them, and records held
/// for a gesture at most.
const GESTURES: usize = 64;
const HELD: usize = 512;

/// A touch sample: time (ms), x, y (px), event, touch major, pressure.
type Sample<'a> = (f64, f32, f32, &'a str, Option<f32>, Option<f32>);

/// One segment's clock anchor and the facts `session_start` reports.
#[derive(Default, Clone)]
struct Segment {
    wall: i64,
    elapsed: i64,
    app: Value,
    device: String,
    system: String,
    /// The screen's short side (px): keys wider than it are landscape.
    short_px: f64,
}

/// A hex session: one field shown, from its `context` to the next.
#[derive(Default)]
struct Session {
    id: String,
    field: u64,
    seq: u64,
    layout: Option<String>,
    touches: u64,
    edits: u64,
    start_mt: f64,
    /// The last swipe gesture, until its word arrives.
    swipe: Option<u64>,
}

#[derive(Default)]
struct Run {
    session: Option<Session>,
    /// Sessions begun in this run.
    sessions: u64,
    geometries: HashMap<String, Geometry>,
    /// The last strip shown (hex `candidates` items), for `suggestion`.
    strip: Vec<Value>,
    gestures: HashMap<u64, Gesture>,
    last_gesture: u64,
    /// Records waiting for the gesture that caused them (it is stored after
    /// its edits; hex writes a touch before what it did).
    held: Vec<Envelope>,
    last_ms: Option<u64>,
}

/// The typing-log converter (see the module).
#[derive(Default)]
pub struct HexExport {
    offset_ms: i64,
    pending: Vec<u8>,
    segment: Segment,
    runs: HashMap<String, Run>,
    day: Option<i64>,
    day_layouts: HashSet<String>,
    out: Vec<u8>,
    card: Scorecard,
    days: Vec<String>,
    lines: u64,
    /// Stored lines it could not read (cut by a crash, or of a shape it
    /// does not know): left out and counted in the summary.
    unreadable: u64,
}

impl HexExport {
    /// `utc_offset_min`: the phone's offset from UTC, which decides each
    /// line's day.
    pub fn new(utc_offset_min: i32) -> HexExport {
        HexExport {
            offset_ms: i64::from(utc_offset_min) * 60_000,
            ..HexExport::default()
        }
    }

    /// The next bytes of the stored segments, in order; returns the lines
    /// ready so far.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut rest = bytes;
        while let Some(i) = rest.iter().position(|b| *b == b'\n') {
            let mut l = std::mem::take(&mut self.pending);
            l.extend_from_slice(&rest[..i]);
            self.line(&l);
            rest = &rest[i + 1..];
        }
        self.pending.extend_from_slice(rest);
        std::mem::take(&mut self.out)
    }

    /// A segment file ends here (it may lack its last newline).
    pub fn end_segment(&mut self) -> Vec<u8> {
        let l = std::mem::take(&mut self.pending);
        self.line(&l);
        std::mem::take(&mut self.out)
    }

    /// The rest: every open session ended, the scorecard, the vocabulary
    /// as `hex.words` (`app`: this app's version) and the summary.
    pub fn finish(mut self, personal: &crate::predict::personal::Personal, app: &str) -> Vec<u8> {
        self.end_segment();
        let mut runs: Vec<String> = self.runs.keys().cloned().collect();
        runs.sort();
        for r in runs {
            self.flush(&r, true);
            self.end_session(&r, "disappear");
        }
        let (words, left_out) = hex_words(personal, app);
        let summary = json!({
            "days": self.days, "lines": self.lines, "unreadable": self.unreadable,
            "terms": words["vocabulary"].as_array().map_or(0, Vec::len), "left_out": left_out,
        });
        let mut out = std::mem::take(&mut self.out);
        for (name, body) in [
            ("typing-replay-scorecard.json", self.card.json()),
            ("hex-words.hexwords", words),
            ("!summary", summary),
        ] {
            out.extend_from_slice(format!("#{name}\n{body}\n").as_bytes());
        }
        out
    }

    fn line(&mut self, l: &[u8]) {
        let l = l.trim_ascii();
        if l.is_empty() {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(l) else {
            self.unreadable += 1;
            return;
        };
        if v.get("type").and_then(Value::as_str) == Some("segment") {
            let d = &v["device"];
            self.segment = Segment {
                wall: v["created_wall_ms"].as_i64().unwrap_or(0),
                elapsed: v["created_elapsed_ms"].as_i64().unwrap_or(0),
                app: v["app"].clone(),
                device: format!(
                    "{} {}",
                    d["manufacturer"].as_str().unwrap_or(""),
                    d["model"].as_str().unwrap_or("")
                )
                .trim()
                .to_string(),
                system: d["android_api"]
                    .as_u64()
                    .map_or_else(String::new, |a| format!("Android API {a}")),
                short_px: ["width_px", "height_px"]
                    .iter()
                    .filter_map(|k| v["display"][k].as_f64())
                    .fold(f64::INFINITY, f64::min),
            };
            return;
        }
        match serde_json::from_value::<Envelope>(v) {
            Ok(e) => self.record(e),
            Err(_) => self.unreadable += 1,
        }
    }

    fn record(&mut self, e: Envelope) {
        let run = e.run.clone();
        let r = self.runs.entry(run.clone()).or_default();
        if e.ms.is_some() {
            r.last_ms = e.ms;
        }
        // A record caused by a gesture not yet stored waits for it, and so
        // does everything after it.
        let waits = match &e.body {
            Body::Edit(ed) => ed.cause.is_some_and(|g| g > r.last_gesture),
            Body::Gesture(_) => false,
            _ => !r.held.is_empty(),
        };
        if waits && r.held.len() < HELD {
            r.held.push(e);
            return;
        }
        match e.body {
            Body::Gesture(g) => {
                let r = self.run_mut(&run);
                r.last_gesture = r.last_gesture.max(g.gesture);
                if r.gestures.len() >= GESTURES {
                    let old = g.gesture.saturating_sub(GESTURES as u64);
                    r.gestures.retain(|k, _| *k > old);
                }
                self.gesture(&run, &g);
                self.run_mut(&run).gestures.insert(g.gesture, *g);
                self.flush(&run, false);
            }
            _ => self.apply(&run, e),
        }
    }

    /// Records held for their gesture, once it is stored (those still
    /// waiting are held again), or all of them at the end (`all`).
    fn flush(&mut self, run: &str, all: bool) {
        let held = std::mem::take(&mut self.run_mut(run).held);
        for e in held {
            if all {
                self.apply(run, e);
            } else {
                self.record(e);
            }
        }
    }

    fn apply(&mut self, run: &str, e: Envelope) {
        // An untimed record (editor lifecycle) takes the last time known,
        // or its segment's start.
        let ms =
            e.ms.or(self.runs[run].last_ms)
                .or(u64::try_from(self.segment.elapsed).ok());
        match e.body {
            Body::Run(_) => {
                self.end_session(run, "replaced");
            }
            Body::Context(c) => {
                let same = self.runs[run]
                    .session
                    .as_ref()
                    .is_some_and(|s| s.field == c.field);
                if !same {
                    let trigger = if self.runs[run].sessions > 0 {
                        "field"
                    } else {
                        "enabled"
                    };
                    self.end_session(run, "field_changed");
                    self.start_session(run, &c, ms, trigger);
                }
            }
            Body::Pause(_) => {
                self.end_session(run, "disappear");
                // What was not recorded says nothing of why.
                self.emit_free(
                    ms,
                    "skipped",
                    json!({"reason": "not_recorded", "surface": "full"}),
                );
            }
            Body::Stop(_) => self.end_session(run, "disabled"),
            Body::Geometry(g) => {
                let r = self.run_mut(run);
                r.geometries.insert(g.geometry_id.clone(), g);
            }
            Body::Loss(_) => {
                // A gap in `seq`, as hex shows lost lines.
                if let Some(s) = self.runs.get_mut(run).and_then(|r| r.session.as_mut()) {
                    s.seq += 1;
                }
            }
            Body::Candidates(c) => {
                let Some(items) = c.items else { return };
                let items: Vec<Value> = items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, it)| {
                        let kind = match (it.kind.as_str(), c.autocorrect == Some(i)) {
                            ("typed", _) => "literal",
                            (_, true) => "primary",
                            _ => "secondary",
                        };
                        let mut o = json!({"slot": i, "text": it.text.as_ref()?, "kind": kind});
                        if c.autocorrect == Some(i) {
                            o["auto"] = json!(true);
                        }
                        Some(o)
                    })
                    .collect();
                // Written only when it changed, as hex does.
                let r = self.run_mut(run);
                if r.strip == items {
                    return;
                }
                r.strip = items.clone();
                self.emit(run, ms, "candidates", json!({ "items": items }));
            }
            Body::Edit(ed) => {
                let g = ed
                    .cause
                    .and_then(|g| self.runs[run].gestures.get(&g).cloned());
                self.edit(run, ms, &ed.op, g.as_ref());
            }
            Body::Gesture(_) | Body::Invalidate(_) => {}
        }
    }

    fn start_session(&mut self, run: &str, c: &super::ContextInfo, ms: Option<u64>, trigger: &str) {
        let mt = ms.map_or(0.0, |m| m as f64);
        let s = self.settings(c);
        let seg = self.segment.clone();
        let r = self.run_mut(run);
        r.sessions += 1;
        r.session = Some(Session {
            id: content_id(format!("{run}\u{0}{}", r.sessions).as_bytes())[..12].to_string(),
            field: c.field,
            start_mt: mt,
            ..Session::default()
        });
        let return_key = if c.enter_action { "send" } else { "default" };
        self.emit(
            run,
            ms,
            "session_start",
            json!({
                "trigger": trigger, "surface": "full", "document": c.field.to_string(),
                "traits": {
                    "keyboardType": "default", "returnKeyType": return_key, "secure": false,
                    "autocorrection": if s["autocorrect"] == json!(true) { "default" } else { "no" },
                    "multiline": c.multiline,
                },
                "device": seg.device, "system": seg.system,
                "version": seg.app["version"], "build": seg.app["version_code"],
                "keyboardLanguage": c.language, "fullAccess": true, "settings": s,
            }),
        );
    }

    /// hex's settings names for what Hyvel has, and all of Hyvel's.
    fn settings(&self, c: &super::ContextInfo) -> Value {
        let h = c.settings.clone().unwrap_or(Value::Null);
        let a = c.adaptive.as_ref();
        json!({
            "autocorrect": h["autocorrect"], "spatialAutocorrect": h["autocorrect"],
            "swipeTyping": h["swipe"], "haptics": h["haptics"].as_u64().map(|v| v > 0 && h["vibration_style"] != "off"),
            "learnHowIType": h["learn_words"], "keyboardLayout": c.language,
            "adaptiveTouch": a.map(|a| a.on), "adaptiveTouchActive": a.map(|a| a.in_use),
            // Hyvel never moves a key's touch area.
            "adaptiveTouchHitTest": false, "hyvel": h,
        })
    }

    fn end_session(&mut self, run: &str, reason: &str) {
        let Some(r) = self.runs.get_mut(run) else {
            return;
        };
        let ms = r.last_ms;
        let Some(s) = r.session.as_ref() else { return };
        let body = json!({
            "reason": reason, "touches": s.touches, "edits": s.edits, "dictations": 0,
            "durationMS": ms.map_or(0.0, |m| round(m as f64 - s.start_mt, 3)),
        });
        if s.swipe.is_some() {
            self.emit(
                run,
                ms,
                "ui",
                json!({"action": "swipe_end", "chosenRank": "miss"}),
            );
        }
        self.emit(run, ms, "session_end", body);
        self.run_mut(run).session = None;
    }

    // ---- touches ---------------------------------------------------------------

    fn gesture(&mut self, run: &str, g: &Gesture) {
        let Some(geo) = g
            .geometry_id
            .as_ref()
            .and_then(|id| self.runs[run].geometries.get(id))
        else {
            return;
        };
        let geo = geo.clone();
        let Some(down) = &g.down else { return };
        if self.runs[run].session.is_none() {
            return;
        }
        let d = f64::from(geo.density.max(0.1));
        let lift = f64::from(geo.overlay_above_px);
        let pt = |x: f32, y: f32| {
            (
                round(f64::from(x) / d, 2),
                round((f64::from(y) + lift) / d, 2),
            )
        };
        let hash = geo.geometry_id.chars().take(16).collect::<String>();
        let key = g.key.as_ref().map(|k| key_id(&k.action));
        let down_ms = down.ms.unwrap_or(0) as f64;
        // The samples, or the down and up points when none were kept;
        // columns of unequal length are read as far as all of them go.
        let s = &g.samples;
        let n = [
            s.x.len(),
            s.y.len(),
            s.event.len(),
            s.touch_major.len(),
            s.pressure.len(),
        ]
        .into_iter()
        .fold(s.len(), usize::min);
        let mut points: Vec<Sample> = (0..n)
            .map(|i| {
                (
                    down_ms + f64::from(s.t_ms[i]),
                    s.x[i],
                    s.y[i],
                    s.event[i].as_str(),
                    s.touch_major[i],
                    s.pressure[i],
                )
            })
            .collect();
        if points.is_empty() {
            points.push((down_ms, down.x, down.y, "down", None, None));
        }
        let pressures: HashSet<u32> = points
            .iter()
            .filter_map(|p| p.5.map(f32::to_bits))
            .collect();
        let force = pressures.len() > 1;
        let cancelled = g.outcome == Outcome::Cancelled;
        let swipe = g.outcome == Outcome::Swipe;
        let mut last: Option<(f64, f64, f64)> = None;
        let (mut began, mut ended) = (false, false);
        if let (Some(up), false) = (&g.up, points.iter().any(|p| matches!(p.3, "up" | "cancel"))) {
            // No samples kept, or none past the bound: the release still
            // ends the touch.
            points.push((
                up.ms.map_or(down_ms, |m| m as f64),
                up.x,
                up.y,
                "up",
                None,
                None,
            ));
        }
        let n = points.len();
        for (i, &(ms, x, y, event, major, pressure)) in points.iter().enumerate() {
            let (px, py) = pt(x, y);
            let phase = match event {
                "down" if !began => "began",
                "up" | "cancel" => {
                    if cancelled || event == "cancel" {
                        "cancelled"
                    } else {
                        "ended"
                    }
                }
                _ if i == n - 1 && !began => "began",
                _ => "moved",
            };
            if phase == "moved"
                && last.is_some_and(|(lt, lx, ly)| {
                    ms - lt < MOVE_MS || ((px - lx).powi(2) + (py - ly).powi(2)).sqrt() < MOVE_PT
                })
            {
                continue;
            }
            if !began && phase != "began" {
                continue;
            }
            began = true;
            last = Some((ms, px, py));
            self.ensure_layout(run, &geo, &hash, ms);
            let mut o = json!({
                "phase": phase, "id": g.pointer.unwrap_or(0), "x": px, "y": py,
                "ts": round(ms, 3), "layout": hash, "key": key,
            });
            if let Some(m) = major {
                o["r"] = json!(round(f64::from(m) / 2.0 / d, 2));
            }
            if force && let Some(p) = pressure {
                o["force"] = json!(round(f64::from(p), 3));
                o["maxForce"] = json!(1.0);
            }
            if matches!(phase, "ended" | "cancelled") {
                ended = true;
                let under = key_under(&geo, x, y);
                if under != key {
                    o["under"] = json!(under);
                }
            }
            self.emit_at(run, ms, "touch", o);
            if phase == "began" {
                if let Some(s) = self.session(run) {
                    s.touches += 1;
                }
                if swipe {
                    self.emit_at(
                        run,
                        ms,
                        "ui",
                        json!({"action": "swipe_start", "id": g.pointer.unwrap_or(0)}),
                    );
                }
            }
            if ended {
                break;
            }
        }
        if swipe && let Some(s) = self.session(run) {
            s.swipe = Some(g.gesture);
        }
    }

    /// A `layout` line before a touch on keys the session hasn't shown yet,
    /// in full the first time its hash appears in a day's file.
    fn ensure_layout(&mut self, run: &str, geo: &Geometry, hash: &str, ms: f64) {
        self.switch_day(self.wall(ms));
        let full = !self.day_layouts.contains(hash);
        let Some(s) = self.session(run) else { return };
        if !full && s.layout.as_deref() == Some(hash) {
            return;
        }
        let cause = if s.layout.is_none() {
            "session"
        } else {
            "layout"
        };
        s.layout = Some(hash.to_string());
        let d = f64::from(geo.density.max(0.1));
        let lift = f64::from(geo.overlay_above_px);
        let (w, h) = (f64::from(geo.width_px) / d, f64::from(geo.height_px) / d);
        let short = self.segment.short_px;
        let mut o = json!({
            "hash": hash, "cause": cause,
            "layer": match geo.layer_id.as_str() { "base" => "letters", "symbols" => "symbols", o => o },
            "shift": "off", "field": "text",
            "orientation": if f64::from(geo.width_px) > short + 1.0 { "landscape" } else { "portrait" },
            "width": round(w, 2), "height": round(h, 2), "view": [round(w, 2), round(h + lift / d, 2)],
        });
        if full {
            self.day_layouts.insert(hash.to_string());
            let r = |v: [f32; 4]| {
                json!([
                    round(f64::from(v[0]) / d, 2),
                    round((f64::from(v[1]) + lift) / d, 2),
                    round(f64::from(v[2]) / d, 2),
                    round(f64::from(v[3]) / d, 2)
                ])
            };
            o["keys"] = geo
                .keys
                .iter()
                .map(|k| {
                    json!({
                        "id": key_id(&k.action), "label": k.label.clone().unwrap_or_else(|| key_id(&k.action)),
                        "row": k.row, "frame": r(k.rect), "hitFrame": r(k.hit),
                    })
                })
                .collect();
        } else {
            o["repeat"] = json!(true);
        }
        self.emit_at(run, ms, "layout", o);
    }

    // ---- edits -----------------------------------------------------------------

    fn edit(&mut self, run: &str, ms: Option<u64>, op: &EditOp, g: Option<&Gesture>) {
        let via = g.and_then(|g| g.actions.first()).map(|a| a.via);
        let src = match via {
            Some(Via::Popup) => "accent",
            Some(Via::Repeat) => "repeat",
            Some(Via::Swipe) => "swipe",
            _ => "key",
        };
        let body = match op {
            // The converted prefix was inserted by the previous edit.
            // Replaying the tail belongs to the keyboard.
            EditOp::Compose {
                appended: Some(a),
                composing,
                ..
            } if a.is_empty() => {
                let Some(text) = composing else {
                    return;
                };
                json!({"op":"insert","inserted":text,"src":"conversion"})
            }
            EditOp::Compose {
                appended: Some(a),
                decoded,
                ..
            } => {
                let swipe = self.session(run).and_then(|s| s.swipe.take());
                let us = decoded.as_ref().and_then(|d| d.decode_us);
                if let (Some(_), Some(d)) = (swipe, decoded) {
                    let c: Vec<f32> = d.readings.iter().map(|r| r.cost).collect();
                    let mut end = json!({
                        "action": "swipe_end", "chosenRank": 1,
                        "readings": d.readings.iter().map(|r| json!({"text": r.text, "score": round(-f64::from(r.cost), 3)})).collect::<Vec<_>>(),
                    });
                    if let Some(&top) = c.first() {
                        end["topScore"] = json!(round(-f64::from(top), 3));
                    }
                    if c.len() > 1 {
                        end["margin"] = json!(round(f64::from(c[1] - c[0]), 3));
                    }
                    if let Some(us) = us {
                        end["ms"] = json!(round(us as f64 / 1000.0, 3));
                    }
                    self.emit(run, ms, "ui", end);
                }
                let mut o = json!({"op": "insert", "inserted": a, "src": src});
                if let Some(us) = us {
                    o["decode_us"] = json!(us);
                }
                o
            }
            EditOp::ComposeDelete { removed, .. } => delete("delete", removed.as_deref(), 1, src),
            EditOp::Commit {
                typed,
                committed,
                text,
                separator,
                autocorrected,
                revised,
                decoded,
                ..
            } => {
                if *autocorrected {
                    let before = revised
                        .as_ref()
                        .and_then(|r| r.removed.clone())
                        .unwrap_or_default();
                    let from = typed.as_ref().map(|t| format!("{before}{t}"));
                    let to = text
                        .as_ref()
                        .map(|t| t.strip_suffix(separator.as_str()).unwrap_or(t).to_string());
                    let mut o = json!({"op": "autocorrect", "from": from, "to": to, "deleted": from, "inserted": text});
                    if let (Some(f), Some(t)) = (&from, &to) {
                        o["editDist"] = json!(levenshtein(f, t));
                    }
                    if let (Some(t), Some(c), Some(geo)) = (typed, committed, self.layout_of(run)) {
                        o["keyDist"] = json!(key_distance(&geo, t, c));
                    }
                    if let Some(d) = decoded {
                        o["fromInDict"] = json!(d.typed_known);
                        o["decode_us"] = json!(d.decode_us);
                        if committed.as_ref().is_some_and(|c| {
                            d.readings.iter().any(|r| r.text.eq_ignore_ascii_case(c))
                        }) {
                            o["toInDict"] = json!(true);
                        }
                    }
                    o
                } else if separator.is_empty() {
                    return;
                } else {
                    json!({"op": "insert", "inserted": separator, "src": "key"})
                }
            }
            EditOp::Pick {
                typed,
                picked,
                index,
                text,
                ..
            } => {
                let strip = self.runs[run].strip.clone();
                json!({"op": "suggestion", "slot": index, "text": picked, "deleted": typed, "inserted": text, "candidates": strip})
            }
            EditOp::PredictionPick {
                picked,
                index,
                text,
                ..
            } => {
                json!({"op": "suggestion", "slot": index, "text": picked, "deleted": "", "inserted": text})
            }
            EditOp::Insert { origin, text, .. } => match origin.as_str() {
                "clipboard" => json!({"op": "paste"}),
                "voice" => {
                    self.emit(run, ms, "dictation", json!({"source": "keyboard"}));
                    return;
                }
                _ => {
                    json!({"op": "insert", "inserted": text, "src": if origin == "emoji" { "emoji" } else { "key" }})
                }
            },
            EditOp::Delete { utf16, removed } => match via {
                Some(Via::WordRepeat) => {
                    delete("delete_word", removed.as_deref(), *utf16, "repeat_word")
                }
                Some(Via::Slide) => delete("delete_word", removed.as_deref(), *utf16, "slide"),
                _ => delete("delete", removed.as_deref(), *utf16, src),
            },
            EditOp::DeleteSelection => json!({"op": "delete", "src": "selection"}),
            EditOp::RevertAutocorrect {
                removed, inserted, ..
            } => {
                json!({"op": "autocorrect_undo", "deleted": removed, "inserted": inserted, "src": "backspace"})
            }
            EditOp::Undo {
                removed, inserted, ..
            } => json!({"op": "undo", "deleted": removed, "inserted": inserted}),
            EditOp::Redo {
                removed, inserted, ..
            } => json!({"op": "redo", "deleted": removed, "inserted": inserted}),
            EditOp::Key { key, removed, .. } => match key.as_str() {
                "enter" => json!({"op": "return", "inserted": "\n"}),
                "del" | "backspace" => delete("delete", removed.as_deref(), 1, src),
                _ => json!({"op": "key", "key": key}),
            },
            EditOp::Context { action } if action == "paste" => json!({"op": "paste"}),
            EditOp::EditorAction => {
                json!({"op": "return", "returnKeyType": "action", "send": true})
            }
            _ => return,
        };
        let mut body = body;
        if let Some(o) = body.as_object_mut() {
            o.retain(|_, v| !v.is_null());
        }
        if let Some(s) = self.session(run) {
            s.edits += 1;
        }
        self.emit(run, ms, "edit", body);
    }

    // ---- writing ---------------------------------------------------------------

    /// The geometry of the keys the open session shows.
    fn layout_of(&self, run: &str) -> Option<Geometry> {
        let r = &self.runs[run];
        let hash = r.session.as_ref()?.layout.as_ref()?;
        r.geometries
            .values()
            .find(|g| g.geometry_id.starts_with(hash.as_str()))
            .cloned()
    }

    fn run_mut(&mut self, run: &str) -> &mut Run {
        self.runs.entry(run.to_string()).or_default()
    }

    fn session(&mut self, run: &str) -> Option<&mut Session> {
        self.runs.get_mut(run).and_then(|r| r.session.as_mut())
    }

    fn wall(&self, mt: f64) -> i64 {
        self.segment.wall + (mt as i64 - self.segment.elapsed)
    }

    fn emit(&mut self, run: &str, ms: Option<u64>, kind: &str, body: Value) {
        let mt = ms.map_or_else(|| self.runs[run].last_ms.unwrap_or(0) as f64, |m| m as f64);
        self.emit_at(run, mt, kind, body);
    }

    /// One line of the open session at monotonic time `mt` (ms).
    fn emit_at(&mut self, run: &str, mt: f64, kind: &str, body: Value) {
        let Some(s) = self.runs.get_mut(run).and_then(|r| r.session.as_mut()) else {
            return;
        };
        s.seq += 1;
        let (id, seq) = (s.id.clone(), s.seq);
        self.write(mt, kind, Some((&id, seq)), body);
    }

    /// A line outside any session (`skipped`).
    fn emit_free(&mut self, ms: Option<u64>, kind: &str, body: Value) {
        self.write(ms.unwrap_or(0) as f64, kind, None, body);
    }

    fn write(&mut self, mt: f64, kind: &str, session: Option<(&str, u64)>, body: Value) {
        let t = self.wall(mt);
        self.switch_day(t);
        let mut line = format!(
            "{{\"v\":1,\"t\":{t},\"mt\":{},\"type\":{}",
            json!(round(mt, 3)),
            json!(kind)
        );
        if let Some((id, seq)) = session {
            line.push_str(&format!(",\"session\":{},\"seq\":{seq}", json!(id)));
        }
        if let Value::Object(o) = &body {
            for (k, v) in o {
                line.push_str(&format!(",{}:{v}", json!(k)));
            }
        }
        line.push('}');
        let mut full = body;
        full["v"] = json!(1);
        full["type"] = json!(kind);
        self.card.ingest(&full);
        self.out.extend_from_slice(line.as_bytes());
        self.out.push(b'\n');
        self.lines += 1;
    }

    /// Lines go to the file of the local day their wall time falls in.
    fn switch_day(&mut self, t: i64) {
        let day = (t + self.offset_ms).div_euclid(86_400_000);
        if self.day == Some(day) {
            return;
        }
        self.day = Some(day);
        self.day_layouts.clear();
        // A day met again (the clock moved back) gets a file of its own.
        let base = format!("typing-logs/{}", civil(day));
        let name = match self.days.iter().filter(|d| d.starts_with(&base)).count() {
            0 => format!("{base}.ndjson"),
            n => format!("{base}-{}.ndjson", n + 1),
        };
        self.days.push(name.clone());
        self.out.extend_from_slice(format!("#{name}\n").as_bytes());
    }
}

/// hex's key id: the character for a character key, a word for the others.
fn key_id(action: &str) -> String {
    match action {
        "backspace" => "delete".into(),
        "enter" => "return".into(),
        "layer:base" => "layer:letters".into(),
        a => match a.strip_prefix("text:") {
            Some(t) if t.chars().count() == 1 => t.to_lowercase(),
            Some(t) => t.into(),
            None => a.into(),
        },
    }
}

/// The key whose touch area holds the point, as hex's id.
fn key_under(g: &Geometry, x: f32, y: f32) -> Option<String> {
    g.keys
        .iter()
        .find(|k| k.hits(x, y))
        .map(|k| key_id(&k.action))
}

/// The key widths between the letters `typed` and `fixed` differ in, place
/// by place (hex `keyDist`, rounded); `None` for words of other lengths or
/// letters without a key.
fn key_distance(g: &Geometry, typed: &str, fixed: &str) -> Option<i64> {
    let (a, b): (Vec<char>, Vec<char>) = (
        typed.to_lowercase().chars().collect(),
        fixed.to_lowercase().chars().collect(),
    );
    if a.len() != b.len() {
        return None;
    }
    let centre = |c: char| {
        let k = g.keys.iter().find(|k| k.action == format!("text:{c}"))?;
        Some((
            k.rect[0] + k.rect[2] / 2.0,
            k.rect[1] + k.rect[3] / 2.0,
            k.rect[2],
        ))
    };
    let mut sum = 0.0;
    for (&x, &y) in a.iter().zip(&b).filter(|(x, y)| x != y) {
        let ((ax, ay, w), (bx, by, _)) = (centre(x)?, centre(y)?);
        sum += f64::from(((ax - bx).powi(2) + (ay - by).powi(2)).sqrt() / w.max(1.0));
    }
    Some(sum.round() as i64)
}

fn delete(op: &str, removed: Option<&str>, count: u32, src: &str) -> Value {
    match removed {
        Some(r) => json!({"op": op, "deleted": r, "src": src}),
        None => json!({"op": op, "deletedCount": count, "src": src}),
    }
}

fn round(v: f64, places: i32) -> f64 {
    let s = 10f64.powi(places);
    let r = (v * s).round() / s;
    if r == 0.0 { 0.0 } else { r }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != b[j]))
                .min(row[j] + 1)
                .min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// `yyyy-mm-dd` of a day count since 1970-01-01 (proleptic Gregorian).
pub(super) fn civil(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_distances() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_797), "2026-12-10");
        assert_eq!(levenshtein("teh", "the"), 2);
        assert_eq!(levenshtein("irs", "its"), 1);
        assert_eq!(key_id("text:A"), "a");
        assert_eq!(key_id("backspace"), "delete");
    }
}
