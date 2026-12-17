//! What every session shares: the process-wide predictor with the personal
//! vocabulary (the keyboard and the settings screens edit the same one) and
//! the typing models with the language evidence they give.
//!
//! The main thread never waits for the predictor. A session's vocabulary
//! edits are queued and applied at once only if the lock is free; otherwise
//! the next worker applies them before it reads (order preserved). Every
//! change publishes the suppressed words, so each session filters every
//! candidate source by the same set.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

use hyvel_core::predict::Predictor;
use hyvel_core::predict::browse::{self, BrowseQuery};
use hyvel_core::predict::language::LanguageEvidence;
use hyvel_core::predict::personal::{Personal, VocabOp};
use hyvel_core::typing::Languages;
use serde_json::{Value, json};

use super::lock;

pub(crate) static PREDICTOR: LazyLock<RwLock<Predictor>> =
    LazyLock::new(|| RwLock::new(Predictor::new()));

/// Queued session edits with their sequence numbers (from 1), in order.
static PENDING: Mutex<Vec<(u64, VocabOp)>> = Mutex::new(Vec::new());
static VOCAB_SEQ: AtomicU64 = AtomicU64::new(0);
/// Highest sequence number applied to the predictor (under its write lock).
static VOCAB_APPLIED: AtomicU64 = AtomicU64::new(0);
/// The startup load has ended (see [`finish_startup_load`]).
pub(crate) static STORED_LOADED: AtomicBool = AtomicBool::new(false);
/// Edits applied before the stored vocabulary was loaded (bounded).
pub(crate) static EARLY_EDITS: Mutex<Vec<VocabOp>> = Mutex::new(Vec::new());

/// The suppressed words as last published.
#[derive(Clone, Default)]
pub(crate) struct Suppressed {
    pub generation: u64,
    pub words: Arc<BTreeSet<String>>,
    pub never_correct: Arc<BTreeSet<String>>,
    /// Every queued edit up to this sequence number is included; a
    /// session's own later edits are not (it keeps them applied itself).
    pub applied_seq: u64,
}

static SUPPRESSED: LazyLock<Mutex<Suppressed>> = LazyLock::new(Mutex::default);

pub(crate) fn suppressed() -> Suppressed {
    lock(&SUPPRESSED).clone()
}

/// The typing models and their language evidence, published together by
/// the load worker; `None` until loaded (typing goes without suggestions,
/// swipes and the language guess). Readers clone the `Arc`s under this
/// small lock, never the predictor's.
#[derive(Clone, Default)]
pub(crate) struct Models {
    pub typing: Option<Arc<Languages>>,
    pub evidence: Option<Arc<LanguageEvidence>>,
}

static MODELS: Mutex<Models> = Mutex::new(Models {
    typing: None,
    evidence: None,
});

pub(crate) fn models() -> Models {
    lock(&MODELS).clone()
}

/// Loads the typing models in `dir` (the verified copy of assets/typing)
/// and publishes them to every session.
pub(crate) fn load_typing<'a>(
    dir: &std::path::Path,
    codes: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<String>, String> {
    let langs = hyvel_core::typing::load_selected(dir, codes)?;
    let names = langs.names().iter().map(|s| s.to_string()).collect();
    let evidence = LanguageEvidence::new(&langs);
    *lock(&MODELS) = Models {
        typing: Some(Arc::new(langs)),
        evidence: Some(Arc::new(evidence)),
    };
    Ok(names)
}

fn apply_pending(p: &mut Predictor) {
    let ops = std::mem::take(&mut *lock(&PENDING));
    if ops.is_empty() {
        return;
    }
    for (seq, op) in ops {
        let _ = p.personal.apply(&op);
        log_early_edit(&op);
        VOCAB_APPLIED.fetch_max(seq, SeqCst);
    }
    publish_suppressed(p);
}

/// Caller holds the predictor's write lock (so `VOCAB_APPLIED` is stable).
fn publish_suppressed(p: &Predictor) {
    let applied_seq = VOCAB_APPLIED.load(SeqCst);
    let mut s = lock(&SUPPRESSED);
    if *s.words != p.personal.suppressed
        || *s.never_correct != p.personal.never_correct
        || s.applied_seq != applied_seq
    {
        *s = Suppressed {
            generation: s.generation + 1,
            words: Arc::new(p.personal.suppressed.clone()),
            never_correct: Arc::new(p.personal.never_correct.clone()),
            applied_seq,
        };
    }
}

/// Queues a session's edits, returning them with their sequence numbers.
pub(crate) fn enqueue(ops: Vec<VocabOp>) -> Vec<(u64, VocabOp)> {
    let mut q = lock(&PENDING);
    let queued: Vec<(u64, VocabOp)> = ops
        .into_iter()
        .map(|op| (VOCAB_SEQ.fetch_add(1, SeqCst) + 1, op))
        .collect();
    q.extend(queued.iter().cloned());
    queued
}

/// The main thread: apply queued edits only if nobody holds the predictor.
pub(crate) fn try_apply_pending() {
    if let Ok(mut p) = PREDICTOR.try_write() {
        apply_pending(&mut p);
    }
}

/// Workers and settings screens: may wait; applies queued edits first.
pub(crate) fn predictor_write() -> RwLockWriteGuard<'static, Predictor> {
    let mut p = PREDICTOR.write().unwrap_or_else(|e| e.into_inner());
    apply_pending(&mut p);
    p
}

pub(crate) fn predictor_read() -> RwLockReadGuard<'static, Predictor> {
    if !lock(&PENDING).is_empty() {
        drop(predictor_write());
    }
    PREDICTOR.read().unwrap_or_else(|e| e.into_inner())
}

/// Caller holds the predictor's write lock.
fn log_early_edit(op: &VocabOp) {
    if !STORED_LOADED.load(SeqCst) {
        let mut e = lock(&EARLY_EDITS);
        if e.len() < 1024 {
            e.push(op.clone());
        }
    }
}

/// Ends the startup phase (caller holds the predictor's write lock): no
/// early edits are kept or logged from now on.
fn end_startup(_: &Predictor) {
    STORED_LOADED.store(true, SeqCst);
    lock(&EARLY_EDITS).clear();
}

/// Completes the startup load of the stored vocabulary, on every path
/// (`AppData` calls it once, whatever it found). It runs asynchronously, so
/// the user may already have edited the vocabulary:
/// - stored data: loaded, and the edits made before it arrived applied
///   again on top (returns how many; the host then saves);
/// - no (readable) stored data: the in-memory vocabulary, with those edits,
///   simply stays;
/// - invalid stored data: reported; the in-memory edits stay;
/// - an accepted import already ended the phase: the older stored state is
///   ignored (the import wins and was saved by the importer).
///
/// In every case the phase ends and the log of early edits is dropped.
/// `Ok(None)`: superseded by an import; `Ok(Some(n))`: n edits merged.
pub(crate) fn finish_startup_load(src: Option<&str>) -> Result<Option<usize>, String> {
    let parsed = src.map(Personal::from_json);
    let mut w = predictor_write(); // applies (and logs) queued edits first
    if STORED_LOADED.load(SeqCst) {
        return Ok(None); // superseded by an import
    }
    let early = std::mem::take(&mut *lock(&EARLY_EDITS));
    end_startup(&w);
    match parsed {
        None => Ok(Some(0)),
        Some(Err(e)) => Err(e),
        Some(Ok(mut loaded)) => {
            for op in &early {
                let _ = loaded.apply(op);
            }
            w.personal = loaded;
            publish_suppressed(&w);
            Ok(Some(early.len()))
        }
    }
}

/// An explicit edit (settings screen, strip word menu); every session sees
/// the new suppressed set on its next call.
pub(crate) fn vocab_apply(op: &VocabOp) -> Result<(), String> {
    let mut w = predictor_write();
    let r = w.personal.apply(op);
    if r.is_ok() {
        log_early_edit(op);
    }
    publish_suppressed(&w);
    // Clearing personal data clears what typing taught too.
    if matches!(op, VocabOp::Clear) && !learning().clear() {
        return Err("typing learning could not be deleted".into());
    }
    r.map_err(|e| e.to_string())
}

/// What typing taught, shared by every session (see `typing::adaptive`).
pub(crate) fn learning() -> std::sync::MutexGuard<'static, hyvel_core::typing::adaptive::Learning> {
    hyvel_core::typing::adaptive::shared()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn export_vocab() -> String {
    predictor_read().personal.to_json()
}

/// Replaces the personal vocabulary (as an accepted import does) and publishes it.
#[cfg(test)]
pub(crate) fn load_vocab(src: &str) -> Result<(), String> {
    let p = Personal::from_json(src)?; // a rejected import changes nothing
    let mut w = predictor_write(); // earlier queued edits first: the import replaces them
    w.personal = p;
    // An accepted import supersedes a startup load still in flight (the
    // older stored state must not replace it); later edits apply on top.
    end_startup(&w);
    publish_suppressed(&w);
    Ok(())
}

/// Off-main preview drains preceding edits but never publishes the candidate.
pub(crate) fn preview_vocab_import(src: &str) -> Result<Value, String> {
    let candidate = Personal::from_json(src)?;
    let w = predictor_write();
    Ok(
        json!({"ok": true, "revision": w.personal.revision.to_string(),
        "candidate": candidate.to_json(), "changes": w.personal.import_changes(&candidate)}),
    )
}

/// IO owner linearizes revision check, durable backup/write and publication.
/// Main-thread edits remain queued; edits arriving during persistence apply after
/// this replacement. The persistence callback must not call back into the core.
pub(crate) fn apply_vocab_import(
    src: &str,
    revision: u64,
    persist: impl FnOnce(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    let candidate = Personal::from_json(src)?;
    let mut w = predictor_write();
    if w.personal.revision != revision {
        return Err(
            "Vocabulary changed since preview. Review a fresh preview before applying.".into(),
        );
    }
    persist(&w.personal.to_json(), &candidate.to_json())?;
    w.personal = candidate;
    end_startup(&w);
    publish_suppressed(&w);
    Ok(())
}

/// One browse batch: rows, overlapping counts and the revision they belong to.
pub(crate) fn browse(query: &str, selected: Option<&str>) -> Value {
    match serde_json::from_str::<BrowseQuery>(query) {
        Ok(query) => {
            let p = predictor_write();
            let result = browse::browse(&p.personal, &query);
            json!({
                "ok": true,
                "revision": result.revision,
                "total": result.total,
                "counts": result.counts,
                "rows": result.rows,
                "selected": selected.map(|w| p.personal.word_state(w)),
            })
        }
        Err(e) => json!({"ok": false, "error": format!("Invalid vocabulary query: {e}")}),
    }
}
