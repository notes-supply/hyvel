//! The bounded queue between a recording session and storage. The session
//! moves released records here after each call (main thread); the storage
//! worker drains it (one lock, one swap) and serializes outside the lock.
//! Every configuration change starts a new epoch: records of an older epoch
//! are never handed out again, so a clear or stop cannot be undone by a
//! write that was already queued.

use super::schema::{Body, Envelope, Loss};

/// Upper bound on queued work, in estimated serialized bytes ([`weight`]).
pub const OUTBOX_WEIGHT: usize = 16 << 20;

fn text(s: &Option<String>) -> usize {
    s.as_ref().map_or(0, String::len)
}

/// A record's estimated serialized size in bytes: a fixed share for its
/// fields plus everything variable (samples, actions, phases, cells, keys,
/// text). Computed without serializing (this runs on the typing thread);
/// an overestimate for typical records.
pub fn weight(e: &Envelope) -> usize {
    use super::schema::EditOp as Op;
    256 + e.run.len()
        + match &e.body {
            Body::Gesture(g) => {
                g.samples.len() * 160
                    + g.actions.iter().map(|a| 64 + a.action.len()).sum::<usize>()
                    + g.phases.iter().map(|p| 32 + p.phase.len()).sum::<usize>()
                    + g.popup.as_ref().map_or(0, |p| {
                        p.cells.len() * 64
                            + p.items.iter().map(|i| 8 + i.len()).sum::<usize>()
                            + p.selections.len() * 32
                    })
            }
            Body::Geometry(g) => g
                .keys
                .iter()
                .map(|k| {
                    320 + k.action.len()
                        + text(&k.shifted)
                        + text(&k.hold)
                        + text(&k.label)
                        + k.alts.iter().map(|a| 8 + a.len()).sum::<usize>()
                })
                .sum(),
            Body::Candidates(c) => c.items.as_ref().map_or(0, |i| {
                i.iter().map(|c| 32 + text(&c.text) + c.kind.len()).sum()
            }),
            Body::Edit(e) => match &e.op {
                Op::Compose {
                    appended,
                    composing,
                    ..
                } => text(appended) + text(composing),
                Op::ComposeDelete {
                    removed, composing, ..
                } => text(removed) + text(composing),
                Op::Commit {
                    typed,
                    committed,
                    text: t,
                    separator,
                    revised,
                    ..
                } => {
                    text(typed)
                        + text(committed)
                        + text(t)
                        + separator.len()
                        + revised
                            .as_ref()
                            .map_or(0, |r| text(&r.removed) + text(&r.result))
                }
                Op::Pick {
                    typed,
                    picked,
                    text: t,
                    ..
                } => text(typed) + text(picked) + text(t),
                Op::PredictionPick {
                    picked, text: t, ..
                } => picked.len() + t.len(),
                Op::Insert { text: t, .. } => text(t),
                Op::RevertAutocorrect { restored, .. } => text(restored),
                _ => 64,
            },
            _ => 0,
        }
}

#[derive(Debug, Default)]
pub struct Outbox {
    epoch: u64,
    records: Vec<Envelope>,
    weight: usize,
    capacity: usize,
    lost: Loss,
    lost_run: Option<String>,
}

impl Outbox {
    pub fn new() -> Outbox {
        Outbox::with_capacity(OUTBOX_WEIGHT)
    }

    pub fn with_capacity(capacity: usize) -> Outbox {
        Outbox {
            capacity,
            ..Outbox::default()
        }
    }

    /// The recording epoch records are queued for. A new one (enable,
    /// disable, clear) discards everything queued for the old one, losses
    /// included; the same one (another session joining it) keeps the queue.
    /// True if it was a new one: then what the session still holds goes too.
    #[must_use]
    pub fn reset(&mut self, epoch: u64) -> bool {
        if epoch == self.epoch {
            return false;
        }
        let capacity = self.capacity;
        *self = Outbox::with_capacity(capacity);
        self.epoch = epoch;
        true
    }

    /// Queue released records; whatever does not fit is counted as lost.
    pub fn push(&mut self, records: Vec<Envelope>) {
        for r in records {
            let w = weight(&r);
            if self.weight + w <= self.capacity {
                self.weight += w;
                self.records.push(r);
                continue;
            }
            let l = &mut self.lost;
            l.count(&r);
            if let Some(s) = r.seq {
                l.first_seq = Some(l.first_seq.map_or(s, |f| f.min(s)));
                l.last_seq = Some(l.last_seq.map_or(s, |f| f.max(s)));
            }
            self.lost_run = Some(r.run);
        }
    }

    /// Everything queued for `epoch`, with a loss record first if records
    /// were dropped since the last drain. Empty for any other epoch.
    pub fn drain(&mut self, epoch: u64) -> Vec<Envelope> {
        if epoch != self.epoch {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(self.records.len() + 1);
        if self.lost.records > 0 {
            let lost = std::mem::take(&mut self.lost);
            out.push(Envelope {
                run: self.lost_run.take().unwrap_or_default(),
                seq: None,
                ms: None,
                body: Body::Loss(Loss {
                    stage: "outbox".into(),
                    ..lost
                }),
            });
        }
        out.append(&mut self.records);
        self.weight = 0;
        out
    }
}

/// One JSON object per line.
pub fn to_jsonl(records: &[Envelope]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        // Derived serializers of owned values (non-finite floats become
        // null); a line is written whole or not at all.
        super::reading::push(&mut out, r);
    }
    out
}
