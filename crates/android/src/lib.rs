//! JNI boundary for `supply.notes.devkeyboard.NativeCore`: conversion only,
//! no Android policy.
//!
//! Few, coarse calls. Everything the host tells a session crosses as one
//! JSON command (`session`, decoded into `Command`) and returns the
//! session's effect list; everything the host asks crosses as one JSON
//! question (`query`, decoded into `Query`). Only what needs Java arrays,
//! a hot path or a Java callback has an entry of its own: touch (`motion`),
//! drawing (`measure`, `snapshot`, `pressedKeys`, `keyAt`), the worker
//! lanes (`compute`), audio and HTTP bodies, the dataset's byte streams,
//! the emoji catalogue's load and glyph mask and the vocabulary import that
//! persists through Java.
//!
//! Panics are caught at every entry so a core bug cannot take down the
//! input method process. A panic retires the session: it is replaced by a
//! fresh one built from its validated configuration (the poisoned lock is
//! cleared), and the host is told with a `session_reset` effect so it
//! cancels timers and voice work and reports bounds and the editor again.
//! Nothing is claimed reset unless it was.
//!
//! Threads: session commands come from the main thread (word actions from
//! the app-data worker). `compute` runs on a worker: it holds the session
//! lock only to read the query, computes against the shared models
//! (`vocab`) and parks the result for the main thread's `ready` command.
//!
//! Lifetimes: Java holds opaque ids, not pointers. Sessions live in a
//! registry of `Arc`s; a worker keeps its own reference for the whole call,
//! so `destroy` on the main thread never frees state a worker is still
//! using, and late calls with a destroyed id are no-ops.

use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use hyvel_core::config::Config;
use hyvel_core::dataset::{self, MotionInput, Outbox};
use hyvel_core::effect::{Effect, PROTOCOL_VERSION};
use hyvel_core::emoji::{EmojiCatalog, merge_recent};
use hyvel_core::layout::{Bounds, Screen};
use hyvel_core::predict::Prediction;
use hyvel_core::predict::personal::{MAX_JSON_BYTES, VocabOp};
use hyvel_core::session::{
    EditorKind, EditorProfile, EnterAction, Observed, Origin, Session, VoiceOutcome,
};
use hyvel_core::snapshot::snapshot;
use hyvel_core::text::Utf16;
use hyvel_core::voice_api;
use jni::JNIEnv;
use jni::objects::{
    JBooleanArray, JByteArray, JClass, JFloatArray, JObject, JShortArray, JString, JValue,
};
use jni::sys::{jboolean, jbyteArray, jfloat, jint, jintArray, jlong, jstring};
use serde::Deserialize;
use serde_json::{Value, json};

mod vocab;

type Env<'a> = JNIEnv<'a>;

/// The lock, whatever panic poisoned it (every guarded value stays valid).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Handle {
    session: Mutex<Session>,
    dictionary: Mutex<Option<Arc<hyvel_core::predict::dictionary::Dictionary>>>,
    /// Worker results parked for the main thread's `ready` command.
    suggestions: Mutex<HashMap<u64, Prediction>>,
    swipes: Mutex<HashMap<u64, hyvel_core::typing::swipe::Read>>,
    /// Generation of the suppressed-word snapshot the session last took.
    suppressed_gen: AtomicU64,
    /// The session was replaced after a panic outside a session call (a
    /// getter); the next session call tells the host.
    reset_pending: AtomicBool,
}

/// Number of sessions freed (lifetime tests only).
#[cfg(test)]
static HANDLES_DROPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
impl Drop for Handle {
    fn drop(&mut self) {
        HANDLES_DROPPED.fetch_add(1, SeqCst);
    }
}

/// Parked results are derived: a worker's panic clears them rather than
/// poisoning every later result.
fn parked<V>(m: &Mutex<HashMap<u64, V>>) -> MutexGuard<'_, HashMap<u64, V>> {
    m.lock().unwrap_or_else(|poisoned| {
        let mut g = poisoned.into_inner();
        g.clear();
        m.clear_poison();
        g
    })
}

impl Handle {
    /// The session, replacing it first if a panic poisoned it.
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|poisoned| {
            let mut g = poisoned.into_inner();
            // Replace a session an internal error may have left half-changed.
            *g = g.reset_from();
            parked(&self.suggestions).clear();
            // The new session takes the current suppressed set on its next call.
            self.suppressed_gen.store(0, SeqCst);
            self.reset_pending.store(true, SeqCst);
            self.session.clear_poison();
            g
        })
    }
}

const RESET_NOTICE: &str =
    "Keyboard error: typing state was reset (a word being typed may be lost)";

/// Opaque ids → shared values (sessions, emoji catalogues).
struct Registry<T> {
    items: Mutex<BTreeMap<jlong, Arc<T>>>,
}

static NEXT_ID: AtomicI64 = AtomicI64::new(1);

impl<T> Registry<T> {
    const fn new() -> Self {
        Registry {
            items: Mutex::new(BTreeMap::new()),
        }
    }

    fn insert(&self, value: T) -> jlong {
        let id = NEXT_ID.fetch_add(1, SeqCst);
        lock(&self.items).insert(id, Arc::new(value));
        id
    }

    fn get(&self, id: jlong) -> Option<Arc<T>> {
        lock(&self.items).get(&id).cloned()
    }

    /// Drops the registry's reference; the value is freed when the last
    /// in-flight user returns.
    fn remove(&self, id: jlong) {
        let removed = lock(&self.items).remove(&id);
        drop(removed);
    }
}

static SESSIONS: Registry<Handle> = Registry::new();
static CATALOGS: Registry<EmojiCatalog> = Registry::new();

fn create_session(cfg: Config) -> jlong {
    SESSIONS.insert(Handle {
        session: Mutex::new({
            let mut s = Session::new(cfg);
            s.share_learning(hyvel_core::typing::adaptive::shared().clone());
            s
        }),
        suggestions: Mutex::default(),
        swipes: Mutex::default(),
        dictionary: Mutex::default(),
        suppressed_gen: AtomicU64::new(0),
        reset_pending: AtomicBool::new(false),
    })
}

/// Personal dataset records released by every session, waiting for the
/// storage worker (bounded; see `hyvel_core::dataset::Outbox`). One queue
/// per process, not per session: what a session released before it was
/// destroyed is still drained by the worker, so a detach serializes
/// nothing on the main thread. Its own lock: draining never takes a
/// session lock.
static DATASET: LazyLock<Mutex<Outbox>> = LazyLock::new(|| Mutex::new(Outbox::new()));

/// The export's reading view being built (one export at a time; see
/// `hyvel_core::dataset::Reading`). The exporter thread feeds it the stored
/// segments, then writes what it returns before them.
static READING: Mutex<Option<dataset::Reading>> = Mutex::new(None);

/// "Export for hex" being converted (one export at a time; see
/// `hyvel_core::dataset::HexExport`).
static HEX: Mutex<Option<dataset::HexExport>> = Mutex::new(None);

fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

fn opt_string(env: &mut Env, s: &JString) -> Option<String> {
    if s.is_null() {
        return None;
    }
    env.get_string(s).ok().map(Into::into)
}

fn string(env: &mut Env, s: &JString) -> String {
    opt_string(env, s).unwrap_or_default()
}

fn to_java(env: &mut Env, s: &str) -> jstring {
    env.new_string(s)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn bytes_to_java(env: &mut Env, b: &[u8]) -> jbyteArray {
    env.byte_array_from_slice(b)
        .map(|a| a.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[expect(
    clippy::expect_used,
    reason = "Effects contain only derived JSON-supported values with string field names"
)]
fn effects_json(fx: &[Effect]) -> String {
    serde_json::to_string(fx).expect("effects serialize")
}

fn error_json(error: impl std::fmt::Display) -> String {
    json!({"ok": false, "error": error.to_string()}).to_string()
}

/// `{"ok": true, key: value}`, or `{"ok": false, "error": …}`.
fn ok_json(key: &str, r: Result<impl serde::Serialize, impl std::fmt::Display>) -> Value {
    match r {
        Ok(v) => json!({"ok": true, key: v}),
        Err(error) => json!({"ok": false, "error": error.to_string()}),
    }
}

/// What the host is told when a session was replaced after a panic.
fn reset_effects() -> [Effect; 2] {
    [
        Effect::SessionReset,
        Effect::Notice {
            text: RESET_NOTICE.into(),
        },
    ]
}

fn utf16(v: i32) -> Utf16 {
    Utf16(v.max(0) as u32)
}

/// Run `f` with the session locked, hand released dataset records and
/// vocabulary edits to their shared owners, and return the effects as JSON.
fn session_call_json(h: jlong, f: impl FnOnce(&mut Session) -> Vec<Effect>) -> String {
    let Some(hd) = SESSIONS.get(h) else {
        return "[]".into(); // 0 or destroyed: a late callback
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut s = hd.lock();
        let mut fx = s.set_language_evidence(vocab::models().evidence);
        if hd.reset_pending.swap(false, SeqCst) {
            fx.extend(reset_effects());
        }
        let snap = vocab::suppressed();
        if hd.suppressed_gen.swap(snap.generation, SeqCst) != snap.generation {
            // Retires shown/pending candidates the new set excludes, before `f` acts.
            fx.extend(s.set_never_correct(snap.never_correct));
            fx.extend(s.apply_suppression_snapshot(snap.words.iter().cloned(), snap.applied_seq));
        }
        fx.extend(f(&mut s));
        // Moved, never serialized, on the calling (main) thread.
        let records = s.take_dataset_records();
        if !records.is_empty() {
            lock(&DATASET).push(records);
        }
        let ops = s.take_vocab_ops();
        if !ops.is_empty() {
            // Queued under the session lock, so the session knows the
            // sequence numbers before any other call can refresh it.
            let queued = vocab::enqueue(ops);
            s.vocab_ops_queued(&queued);
        }
        drop(s);
        vocab::try_apply_pending();
        effects_json(&fx)
    }));
    result.unwrap_or_else(|_| {
        // The lock was poisoned by the panic: replace the session now, so
        // no later call sees its half-changed state, and say so. The repair
        // itself stays inside catch_unwind: nothing may unwind into Java.
        let _ = catch_unwind(AssertUnwindSafe(|| drop(hd.lock())));
        hd.reset_pending.store(false, SeqCst);
        effects_json(&reset_effects())
    })
}

/// What the host tells a session (`NativeCore.call`): the op and its
/// arguments; offsets are UTF-16 units as Android reports them, `time` is
/// the session clock (`SessionClock`).
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Command {
    /// Validated settings (`query` `settings`).
    SetConfig {
        settings: String,
    },
    /// `overlay_above`: pixels above the keys a hold menu may cover (the strips).
    SetBounds {
        width: i32,
        height: i32,
        density: f32,
        overlay_above: i32,
    },
    /// A negative selection: the editor reported none.
    StartInput {
        #[serde(default)]
        time: u64,
        kind: i32,
        multiline: bool,
        enter_action: bool,
        #[serde(default)]
        custom_action: bool,
        private: bool,
        search: bool,
        sel_start: i32,
        sel_end: i32,
        before: Option<String>,
        after: Option<String>,
        restarting: bool,
    },
    FinishInput,
    WindowHidden,
    UpdateSelection {
        sel_start: i32,
        sel_end: i32,
        cand_start: i32,
        cand_end: i32,
    },
    ProvideContext {
        sel_start: i32,
        sel_end: i32,
        before: Option<String>,
        after: Option<String>,
    },
    CancelAll,
    Timer {
        token: u64,
        time: u64,
    },
    /// Accessibility: a key, its hold, its hold menu without a gesture.
    ActivateKey {
        key: u32,
        time: u64,
    },
    ActivateHold {
        key: u32,
        time: u64,
    },
    OpenAlternatives {
        key: u32,
    },
    /// Stale menus are ignored.
    PickAlternative {
        popup: u64,
        index: usize,
        time: u64,
    },
    CloseAlternatives,
    /// A toolbar tool or a host action by name (`voice`, `backspace`, …).
    Toolbar {
        action: String,
        time: u64,
    },
    InsertText {
        text: String,
        origin: String,
    },
    GuardedEditRejected,
    DictionaryReady,
    DictionaryClear,
    /// A worker's parked result (`compute`): the suggestions or a swipe's words.
    Ready {
        swipe: bool,
        request: u64,
    },
    PickCandidate {
        index: usize,
        strip: u64,
        time: u64,
    },
    /// A strip word's menu action, checked against the strip it was shown on.
    WordAction {
        index: usize,
        strip: u64,
        word: String,
        action: String,
    },
    /// Start (`run`) or stop recording; `epoch` names the storage generation
    /// the host accepts batches for. Anything queued for an earlier epoch is
    /// dropped here, under the session lock; a session joining the current
    /// epoch keeps what is queued.
    DatasetConfigure {
        run: Option<String>,
        epoch: u64,
    },
    /// Hold on the record mark (pause for a while) or tap it while held (resume).
    DatasetHold {
        hold: bool,
        time: u64,
    },
    ClipboardState {
        time: u64,
        wall: u64,
        boot: i32,
        locked: bool,
    },
    /// Content is empty if the description did not pass clipboard_readable.
    ClipboardChanged {
        text: String,
        sensitive: bool,
        own: bool,
        time: u64,
    },
    ClipboardPaste {
        id: u64,
        time: u64,
        kind: hyvel_core::session::ClipPaste,
    },
    ClipboardShare {
        text: String,
        time: u64,
        #[serde(default)]
        options: bool,
    },
    /// pin | unpin | delete (a held clip's menu).
    ClipboardEdit {
        id: u64,
        action: String,
        time: u64,
    },
    /// Update an open list without recording another toolbar tap.
    ClipboardRefresh {
        time: u64,
    },
    ClipboardClear {
        time: u64,
    },
    ClipboardSaved {
        pinned: String,
        recent: String,
    },
    /// A dictation job's result. `outcome`: text | failed (`text` says why) |
    /// empty (no audio) | full (at the length limit) | limit (stopped there)
    /// | silenced (by the system) | saved (the transcripts are durable).
    VoiceResult {
        time: u64,
        ticket: u64,
        outcome: String,
        #[serde(default)]
        text: String,
    },
    VoiceProgress {
        ticket: u64,
        percent: u8,
    },
    VoicePause,
    VoiceClose,
    VoiceShow,
    /// An action on the draft's surface (see `Session::voice_action`).
    VoiceAction {
        draft: u64,
        action: String,
        #[serde(default)]
        text: Option<String>,
    },
    VoiceRestore {
        snapshot: String,
    },
    /// The saved recent transcripts (`voice_transcripts`), restored first.
    VoiceTranscripts {
        saved: String,
    },
    /// insert | copy | dismiss a recent transcript (the clipboard panel).
    VoiceRecent {
        id: u64,
        action: String,
        time: u64,
    },
    /// `usable` false: no current safe editor (nothing was read).
    VoiceInsertObserved {
        ticket: u64,
        usable: bool,
        sel_start: i32,
        sel_end: i32,
        before: Option<String>,
        after: Option<String>,
    },
    VoiceInsertChecked {
        ticket: u64,
        applied: bool,
    },
    VoiceCopyResult {
        ticket: u64,
        success: bool,
    },
}

impl Command {
    fn apply(self, s: &mut Session) -> Vec<Effect> {
        use Command::*;
        match self {
            // Stored settings are checked when saved.
            SetConfig { settings } => Config::parse(&settings)
                .map(|cfg| s.set_config(cfg))
                .unwrap_or_default(),
            SetBounds {
                width,
                height,
                density,
                overlay_above,
            } => {
                s.set_overlay_above(overlay_above.max(0) as u32);
                s.set_bounds(Bounds {
                    width_px: width.max(0) as u32,
                    height_px: height.max(0) as u32,
                    density,
                })
            }
            StartInput {
                time,
                kind,
                multiline,
                enter_action,
                custom_action,
                private,
                search,
                sel_start,
                sel_end,
                before,
                after,
                restarting,
            } => {
                let profile = EditorProfile {
                    kind: EditorKind::from_code(kind),
                    multiline,
                    enter_action: if !enter_action {
                        EnterAction::None
                    } else if custom_action {
                        EnterAction::Custom
                    } else {
                        EnterAction::Standard
                    },
                    private,
                    search,
                };
                let (before, after) = if sel_start < 0 {
                    (None, None)
                } else {
                    (before, after)
                };
                s.expire_clipboard_offer(time);
                s.start_input(
                    profile,
                    utf16(sel_start),
                    utf16(sel_end),
                    before,
                    after,
                    restarting,
                )
            }
            FinishInput => s.finish_input(),
            WindowHidden => s.window_hidden(),
            UpdateSelection {
                sel_start,
                sel_end,
                cand_start,
                cand_end,
            } => {
                let composing = (cand_start >= 0 && cand_end > cand_start)
                    .then(|| (utf16(cand_start), utf16(cand_end)));
                s.update_selection(utf16(sel_start), utf16(sel_end), composing)
            }
            ProvideContext {
                sel_start,
                sel_end,
                before,
                after,
            } => s.provide_context(utf16(sel_start), utf16(sel_end), before, after),
            CancelAll => s.cancel_all(),
            Timer { token, time } => s.timer(token, time),
            ActivateKey { key, time } => s.activate_key(key, time),
            ActivateHold { key, time } => s.activate_hold(key, time),
            OpenAlternatives { key } => s.open_alternatives(key),
            PickAlternative { popup, index, time } => s.pick_alternative(popup, index, time),
            CloseAlternatives => s.close_alternatives(),
            Toolbar { action, time } => s.toolbar_action(&action, time),
            InsertText { text, origin } => {
                let origin = match origin.as_str() {
                    "emoji" => Origin::Emoji,
                    "gif" => Origin::Gif,
                    "clipboard" => Origin::Clipboard,
                    "voice" => Origin::Voice,
                    _ => Origin::Typing,
                };
                s.insert_text(&text, origin)
            }
            GuardedEditRejected => s.guarded_edit_rejected(),
            Ready { .. } | DictionaryReady => Vec::new(), // delivered before the session call
            DictionaryClear => s.set_dictionary(None),
            PickCandidate { index, strip, time } => {
                s.dataset_clock(time);
                s.pick_shown(index, strip)
            }
            WordAction {
                index,
                strip,
                word,
                action,
            } => word_action(s, index, strip, &word, &action),
            DatasetConfigure { run, epoch } => {
                lock(&DATASET).reset(epoch);
                s.dataset_configure(run.filter(|r| !r.is_empty() && r.len() <= 64))
            }
            DatasetHold { hold, time } => s.dataset_hold(hold, time),
            ClipboardChanged {
                text,
                sensitive,
                own,
                time,
            } => s.clipboard_changed(&text, sensitive, own, time),
            ClipboardPaste { id, time, kind } => s.clipboard_paste(id, time, kind),
            ClipboardShare {
                text,
                time,
                options,
            } => s.clipboard_share(&text, time, options),
            ClipboardEdit { id, action, time } => s.clipboard_edit(id, &action, time),
            ClipboardRefresh { time } => vec![s.clipboard_view(time)],
            ClipboardClear { time } => s.clipboard_clear(time),
            ClipboardState {
                time,
                wall,
                boot,
                locked,
            } => s.clipboard_state(time, wall, boot, locked),
            ClipboardSaved { pinned, recent } => s.clipboard_saved(&pinned, &recent),
            VoiceResult {
                time,
                ticket,
                outcome,
                text,
            } => {
                let outcome = match outcome.as_str() {
                    "text" => VoiceOutcome::Text(text, time),
                    "empty" => VoiceOutcome::Empty,
                    "full" => VoiceOutcome::Full,
                    "limit" => VoiceOutcome::Limit,
                    "silenced" => VoiceOutcome::Silenced,
                    "saved" => VoiceOutcome::Saved,
                    _ => VoiceOutcome::Failed(text),
                };
                s.voice_result(ticket, outcome)
            }
            VoiceProgress { ticket, percent } => s.voice_progress(ticket, percent),
            VoicePause => s.voice_pause(),
            VoiceClose => s.voice_close(),
            VoiceShow => s.voice_show(),
            VoiceAction {
                draft,
                action,
                text,
            } => s.voice_action(draft, &action, text),
            VoiceRestore { snapshot } => s.voice_restore(&snapshot),
            VoiceTranscripts { saved } => {
                s.voice_transcripts_restore(&saved);
                Vec::new()
            }
            VoiceRecent { id, action, time } => s.voice_recent(id, &action, time),

            VoiceInsertObserved {
                ticket,
                usable,
                sel_start,
                sel_end,
                before,
                after,
            } => {
                let observed = (usable && sel_start >= 0 && sel_end >= 0).then(|| Observed {
                    sel_start: utf16(sel_start),
                    sel_end: utf16(sel_end),
                    before,
                    after,
                });
                s.voice_insert_observed(ticket, observed)
            }
            VoiceInsertChecked { ticket, applied } => s.voice_insert_checked(ticket, applied),
            VoiceCopyResult { ticket, success } => s.voice_copy_result(ticket, success),
        }
    }
}

/// One host command, decoded; a command this library does not know does
/// nothing (the Rust test `every_java_op_is_known` keeps them in step).
fn command(h: jlong, json: &str) -> String {
    let Ok(cmd) = serde_json::from_str::<Command>(json) else {
        return "[]".into();
    };
    match cmd {
        Command::DictionaryReady => {
            // Keep the worker's reference until its next update. Swapping
            // thousands of spellings out of the session must not free them
            // all on the keyboard thread.
            let d = SESSIONS.get(h).and_then(|hd| lock(&hd.dictionary).clone());
            session_call_json(h, |s| s.set_dictionary(d))
        }
        Command::Ready { swipe, request } => ready(h, swipe, request),
        cmd => session_call_json(h, |s| cmd.apply(s)),
    }
}

/// The main thread's half of a worker lane: the parked result, if any.
fn ready(h: jlong, swipe: bool, request: u64) -> String {
    let Some(hd) = SESSIONS.get(h) else {
        return "[]".into();
    };
    if swipe {
        if let Some(words) = guard(None, || parked(&hd.swipes).remove(&request)) {
            return session_call_json(h, |s| s.swipe_result(request, words));
        }
    } else if let Some(p) = guard(None, || parked(&hd.suggestions).remove(&request)) {
        return session_call_json(h, |s| s.suggestion_result(request, p));
    }
    "[]".into()
}

/// Microseconds since `start`, for the dataset's decoder timings.
fn micros(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Swipe choices decoded per swipe.
const SWIPE_CHOICES: usize = 5;

/// Worker thread: read the session's query, compute it against the shared
/// models off the session lock, and park the answer for `ready`. True when
/// a result is parked. `between` runs after the query was read (a test hook
/// for destruction during the computation).
fn compute(h: jlong, swipe: bool, request: u64, between: impl FnOnce()) -> bool {
    // Our own reference: destroy() cannot free the session under us.
    let Some(hd) = SESSIONS.get(h) else {
        return false;
    };
    guard(false, || {
        if swipe {
            let Some(q) = hd.lock().swipe_query(request) else {
                return false;
            };
            between();
            let start = std::time::Instant::now();
            let mut words = match vocab::models().typing {
                Some(models) => {
                    let p = vocab::predictor_read();
                    hyvel_core::typing::swipe::read_scored(
                        &models,
                        &p.typing_user_words(&q.mode, q.dictionary.as_deref()),
                        &p.personal,
                        &q,
                        SWIPE_CHOICES,
                    )
                }
                None => Default::default(),
            };
            words.decode_us = Some(micros(start));
            let mut r = parked(&hd.swipes);
            r.retain(|k, _| k.saturating_add(64) > request); // bounded
            r.insert(request, words);
        } else {
            let Some(q) = hd.lock().suggestion_query(request) else {
                return false;
            };
            let p = vocab::predictor_read();
            between();
            let start = std::time::Instant::now();
            let mut pred = p.suggest(vocab::models().typing.as_deref(), &q);
            drop(p);
            if let Some(d) = pred.decoded.as_mut() {
                d.decode_us = Some(micros(start));
            }
            let mut r = parked(&hd.suggestions);
            r.retain(|k, _| k.saturating_add(64) > request); // bounded
            r.insert(request, pred);
        }
        true
    })
}

/// The app-data worker: check the displayed identity under the session
/// lock, then apply exactly once to the real personal store.
fn word_action(s: &mut Session, index: usize, strip: u64, word: &str, action: &str) -> Vec<Effect> {
    if s.shown_word(index, strip) != Some(word) {
        return Vec::new();
    }
    let Some(op) = VocabOp::for_word_action(word, action) else {
        return Vec::new();
    };
    if let Err(error) = vocab::vocab_apply(&op) {
        return vec![Effect::Notice {
            text: format!("Vocabulary: {error}"),
        }];
    }
    let snap = vocab::suppressed();
    let mut fx = s.set_never_correct(snap.never_correct);
    fx.extend(s.word_action_applied(snap.words.iter().cloned(), snap.applied_seq));
    fx.push(Effect::PersistVocab);
    fx.push(Effect::Notice {
        text: format!("{}: “{word}”", op.feedback()),
    });
    fx
}

/// What the host asks (`NativeCore.ask`/`read`): settings, the vocabulary,
/// dictation settings, emoji, a session's read-only state. The answer is
/// JSON, or text where noted.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Query {
    FilterClipboard {
        settings: String,
        pinned: String,
        recent: String,
        time: u64,
        wall: u64,
        boot: i32,
    },
    ClipboardReadable {
        handle: jlong,
        sensitive: bool,
        own: bool,
        share: bool,
    },
    CleanLink {
        text: String,
        shared: bool,
        languages: Option<Vec<String>>,
        lines: Option<[String; 2]>,
    },
    PreviewLanguages,
    /// The settings as stored: every default filled in, or an error
    /// (nothing is stored then).
    Settings {
        settings: String,
    },
    TypingLanguages,
    TypingModes {
        settings: String,
    },
    SpeechLanguages {
        engine: String,
    },
    LocalWhisper {
        id: String,
    },
    InspectWhisper {
        file: String,
        digest: String,
    },
    VoiceHints {
        text: String,
    },
    VoicePreview {
        settings: String,
        text: String,
    },
    WordPacks {
        #[serde(default)]
        order: Vec<String>,
    },
    CustomKeys {
        settings: String,
        layer: String,
    },
    /// Text: the settings a person chose in the old configuration file
    /// (once, on the first start after the upgrade).
    SettingsCarryOver {
        old: String,
    },
    /// Accept (or withdraw) the cloud voice disclosure.
    VoiceConsent {
        settings: String,
        accepted: bool,
    },
    /// The configured endpoint (policy-checked) of the transcription or
    /// the cleanup.
    VoiceUrl {
        settings: String,
        #[serde(default)]
        cleanup: bool,
    },
    /// Text: the session's dictation draft for durable recovery ("" if none).
    VoiceSnapshot {
        handle: jlong,
    },
    /// Text: the session's recent transcripts as they are saved.
    VoiceTranscripts {
        handle: jlong,
    },
    /// The personal state of a shown strip word (the word menu), never
    /// more editor text than that word.
    WordState {
        handle: jlong,
        index: usize,
        strip: u64,
    },
    PrepareDictionary {
        handle: jlong,
        entries: Vec<[String; 3]>,
    },
    /// Worker: load the typing models in `dir` and publish them.
    LoadTyping {
        dir: String,
        languages: Vec<String>,
    },
    /// Worker: what typing taught (adaptive touch, undone corrections),
    /// read from and kept in `dir`, the app's no-backup storage.
    OpenLearning {
        dir: String,
    },
    /// Completes the startup load (`vocab` null: nothing readable stored).
    LoadStoredVocab {
        vocab: Option<String>,
    },
    /// Text: the whole personal vocabulary.
    ExportVocab,
    VocabImportMaxBytes,
    /// IO only: what an import would change (never published).
    PreviewVocabImport {
        vocab: String,
    },
    /// IO only: one browse batch; `selected` may be null.
    VocabBrowse {
        query: String,
        selected: Option<String>,
    },
    /// An explicit edit from the settings screen.
    VocabApply {
        change: String,
    },
    /// Emoji worker: entry indices for a search or the recent list (U+0001
    /// joined); stale or released catalogues answer empty.
    EmojiSearch {
        catalog: jlong,
        query: String,
        limit: i64,
    },
    EmojiRecent {
        catalog: jlong,
        recent: String,
    },
    /// Text: the U+0001-joined recent list after putting `newest` before `older`.
    EmojiRecentMerge {
        newest: String,
        older: String,
    },
    EmojiRelease {
        catalog: jlong,
    },
}

const RECENT_SEPARATOR: char = '\u{1}';

impl Query {
    /// What a panicking question answers.
    fn fallback(&self) -> String {
        match self {
            Query::SettingsCarryOver { .. } => Config::default_config().to_json(),
            Query::VoiceSnapshot { .. } | Query::VoiceTranscripts { .. } => String::new(),
            Query::ExportVocab => "{}".into(),
            Query::EmojiRecentMerge { older, .. } => older.clone(),
            _ => error_json("internal error"),
        }
    }

    fn answer(self) -> String {
        use Query::*;
        let parsed = |settings: &str| Config::parse(settings);
        let value = match self {
            FilterClipboard {
                settings,
                pinned,
                recent,
                time,
                wall,
                boot,
            } => {
                // Without a policy to apply, the host keeps what it has.
                match parsed(&settings) {
                    Ok(cfg) => {
                        let mut s = Session::new(cfg);
                        s.clipboard_state(time, wall, boot, false);
                        let (pinned, recent) = s.filter_clipboard(&pinned, &recent);
                        json!({"pinned": pinned, "recent": recent})
                    }
                    Err(_) => json!({}),
                }
            }
            ClipboardReadable {
                handle,
                sensitive,
                own,
                share,
            } => json!({
                "read": SESSIONS.get(handle).is_some_and(|h| h.lock().clipboard_readable(sensitive, own, share))
            }),
            CleanLink {
                text,
                shared,
                languages,
                lines,
            } => {
                if shared {
                    hyvel_core::links::share(&text, languages, lines)
                        .map_or_else(|| json!({}), |link| json!(link))
                } else {
                    hyvel_core::links::address(&text).map_or_else(|| json!({}), |link| json!(link))
                }
            }
            PreviewLanguages => json!({
                "languages": hyvel_core::links::preview_languages(),
                "max_languages": hyvel_core::links::MAX_LANGUAGES,
            }),
            Settings { settings } => {
                let mut reply = ok_json("settings", parsed(&settings).map(|c| c.to_json()));
                // Empty pack_order means catalogue order. Don't materialize it in saved settings.
                reply["pack_count"] = json!(hyvel_core::packs::PACKS.len());
                reply
            }
            TypingLanguages => json!({"languages": hyvel_core::typing::profiles::PROFILES}),
            TypingModes { settings } => ok_json(
                "modes",
                parsed(&settings).map(|config| {
                    let automatic: Vec<_> =
                        config.automatic_languages().map(|(code, _)| code).collect();
                    json!({"languages": config.languages, "automatic": automatic})
                }),
            ),
            SpeechLanguages { engine } => {
                json!({"languages": hyvel_core::config::Voice::languages_for(&engine)})
            }
            LocalWhisper { id } => {
                json!({"model": hyvel_core::offline::whisper::Model::from_id(&id)})
            }
            InspectWhisper { file, digest } => {
                let model = std::fs::File::open(file)
                    .ok()
                    .and_then(|f| hyvel_core::offline::whisper::Model::inspect(f, &digest));
                json!({"model": model})
            }
            VoiceHints { text } => ok_json("terms", hyvel_core::offline::hints(&text)),
            VoicePreview { settings, text } => ok_json(
                "text",
                parsed(&settings).map(|config| config.voice.format_transcript(&text)),
            ),
            WordPacks { order } => json!({"packs": hyvel_core::packs::ordered(&order)}),
            CustomKeys { settings, layer } => ok_json(
                "rows",
                parsed(&settings).map(|c| hyvel_core::layouts::editable(&c, &layer)),
            ),
            SettingsCarryOver { old } => return Config::carry_over(&old).to_json(),
            VoiceConsent { settings, accepted } => ok_json(
                "settings",
                parsed(&settings).map(|c| c.with_voice_consent(accepted).to_json()),
            ),
            VoiceUrl { settings, cleanup } => ok_json(
                "url",
                parsed(&settings).and_then(|c| voice_api::url(&c.voice, cleanup)),
            ),
            VoiceSnapshot { handle } => {
                return SESSIONS
                    .get(handle)
                    .and_then(|hd| hd.lock().voice_snapshot())
                    .unwrap_or_default();
            }
            VoiceTranscripts { handle } => {
                return SESSIONS
                    .get(handle)
                    .map(|hd| hd.lock().voice_transcripts())
                    .unwrap_or_default();
            }

            WordState {
                handle,
                index,
                strip,
            } => {
                let Some(hd) = SESSIONS.get(handle) else {
                    return "{}".into();
                };
                let s = hd.lock();
                let Some(word) = s.shown_word(index, strip) else {
                    return "{}".into();
                };
                let mut state = vocab::predictor_read().personal.word_state(word);
                state.word = word.to_string(); // menu identity is the exact shown spelling
                json!(state)
            }
            OpenLearning { dir } => {
                vocab::learning().open(std::path::Path::new(&dir));
                json!({"ok": true})
            }
            PrepareDictionary { handle, entries } => {
                let Some(h) = SESSIONS.get(handle) else {
                    return error_json("closed session");
                };
                let d = hyvel_core::predict::dictionary::Dictionary::from_rows(entries);
                *lock(&h.dictionary) = d.map(Arc::new);
                json!({"ok": true})
            }
            LoadTyping { dir, languages } => ok_json(
                "languages",
                vocab::load_typing(
                    std::path::Path::new(&dir),
                    languages.iter().map(String::as_str),
                ),
            ),
            LoadStoredVocab { vocab } => match vocab::finish_startup_load(vocab.as_deref()) {
                Ok(None) => json!({"ok": true, "merged": 0, "superseded": true}),
                merged => ok_json("merged", merged.map(Option::unwrap_or_default)),
            },
            ExportVocab => return vocab::export_vocab(),
            VocabImportMaxBytes => json!({"max": MAX_JSON_BYTES}),
            PreviewVocabImport { vocab } => vocab::preview_vocab_import(&vocab)
                .unwrap_or_else(|error| json!({"ok": false, "error": error})),
            VocabBrowse { query, selected } => vocab::browse(&query, selected.as_deref()),
            VocabApply { change } => ok_json(
                "feedback",
                serde_json::from_str::<VocabOp>(&change)
                    .map_err(|e| e.to_string())
                    .and_then(|op| vocab::vocab_apply(&op).map(|()| op.feedback())),
            ),
            EmojiSearch {
                catalog,
                query,
                limit,
            } => {
                let found = CATALOGS.get(catalog).map_or_else(Vec::new, |c| {
                    c.search(&query, usize::try_from(limit).unwrap_or(0))
                });
                json!({"found": found})
            }
            EmojiRecent { catalog, recent } => {
                let history: Vec<&str> = recent.split(RECENT_SEPARATOR).collect();
                let found = CATALOGS
                    .get(catalog)
                    .map_or_else(Vec::new, |c| c.recent(&history));
                json!({"found": found})
            }
            EmojiRecentMerge { newest, older } => {
                let newest: Vec<&str> = newest.split(RECENT_SEPARATOR).collect();
                let older: Vec<&str> = older.split(RECENT_SEPARATOR).collect();
                return merge_recent(&newest, &older).join("\u{1}");
            }
            EmojiRelease { catalog } => {
                CATALOGS.remove(catalog);
                json!({"ok": true})
            }
        };
        value.to_string()
    }
}

fn query(request: &str) -> String {
    match serde_json::from_str::<Query>(request) {
        Ok(q) => {
            let fallback = q.fallback();
            guard(fallback, || q.answer())
        }
        Err(e) => error_json(e),
    }
}

/// The first `n` floats of `a` (None if it is shorter or `n` is absurd).
fn floats_prefix(env: &mut Env, a: &JFloatArray, n: usize) -> Option<Vec<f32>> {
    let len = env.get_array_length(a).ok()? as usize;
    if n == 0 || n > len || n > 16 * MotionInput::MAX_PER_POINTER * MotionInput::STRIDE {
        return None;
    }
    let mut v = vec![0f32; n];
    env.get_float_array_region(a, 0, &mut v).ok()?;
    Some(v)
}

/// A request body, cleared once Java has its copy; an error becomes an
/// `IllegalArgumentException`.
fn body_to_java(env: &mut Env, body: Result<Vec<u8>, String>) -> jbyteArray {
    match body {
        Ok(mut b) => {
            let out = bytes_to_java(env, &b);
            voice_api::clear(&mut b);
            out
        }
        Err(e) => {
            let _ = env.throw_new("java/lang/IllegalArgumentException", e);
            std::ptr::null_mut()
        }
    }
}

// ---- exports: names must match the Java native declarations exactly ----------

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_protocolVersion(
    _: Env,
    _: JClass,
) -> jint {
    PROTOCOL_VERSION as jint
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_create(
    mut env: Env,
    _: JClass,
    settings: JString,
    emoji_search: jboolean,
) -> jlong {
    let src = opt_string(&mut env, &settings);
    guard(0, || {
        // Stored settings are checked when saved; anything unreadable means defaults.
        let cfg = src
            .as_deref()
            .and_then(|s| Config::parse(s).ok())
            .unwrap_or_else(Config::default_config);
        create_session(if emoji_search != 0 {
            cfg.for_emoji_search()
        } else {
            cfg
        })
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_destroy(
    _: Env,
    _: JClass,
    h: jlong,
) {
    SESSIONS.remove(h);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_session(
    mut env: Env,
    _: JClass,
    h: jlong,
    json: JString,
) -> jstring {
    let json = string(&mut env, &json);
    let fx = guard("[]".into(), || command(h, &json));
    to_java(&mut env, &fx)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_query(
    mut env: Env,
    _: JClass,
    request: JString,
) -> jstring {
    let request = string(&mut env, &request);
    let answer = query(&request);
    to_java(&mut env, &answer)
}

/// One whole `MotionEvent` (see `MotionInput::from_packed` for the layout):
/// one call per event, whatever the pointer and history counts.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_motion(
    mut env: Env,
    _: JClass,
    h: jlong,
    action: jint,
    action_index: jint,
    bounds_gen: jint,
    time_ms: jlong,
    device: jint,
    packed: JFloatArray,
    pointers: jint,
    per_pointer: jint,
    history_dropped: jint,
) -> jstring {
    // The host reuses one growing buffer: only the used prefix is read.
    let used = (pointers.max(0) as usize)
        .saturating_mul(per_pointer.max(0) as usize)
        .saturating_mul(MotionInput::STRIDE);
    let Some(samples) = floats_prefix(&mut env, &packed, used) else {
        return to_java(&mut env, "[]");
    };
    let Some(mut m) = MotionInput::from_packed(
        action,
        action_index,
        bounds_gen as u32,
        time_ms.max(0) as u64,
        device,
        &samples,
        pointers.max(0) as usize,
        per_pointer.max(0) as usize,
    ) else {
        return to_java(&mut env, "[]");
    };
    m.history_dropped = history_dropped.max(0) as u32;
    let fx = session_call_json(h, |s| s.motion(&m));
    to_java(&mut env, &fx)
}

/// The keys' height for the incoming width and Android's screen profile.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_measure(
    _: Env,
    _: JClass,
    h: jlong,
    width_px: jint,
    smallest_width_dp: jint,
    landscape: jboolean,
    density: jfloat,
) -> jint {
    guard(0, || {
        SESSIONS.get(h).map_or(0, |hd| {
            let mut s = hd.lock();
            s.set_screen(Screen {
                smallest_width_dp: smallest_width_dp as f32,
                landscape: landscape != 0,
            });
            s.height_for_width(width_px.max(0) as u32, density) as jint
        })
    })
}

#[unsafe(no_mangle)]
#[expect(
    clippy::expect_used,
    reason = "Snapshot contains only derived JSON-supported values; no user-defined serializer"
)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_snapshot(
    mut env: Env,
    _: JClass,
    h: jlong,
) -> jstring {
    let json = guard(String::from("{}"), || {
        SESSIONS.get(h).map_or_else(
            || "{}".into(),
            |hd| serde_json::to_string(&snapshot(&hd.lock())).expect("snapshot serializes"),
        )
    });
    to_java(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_pressedKeys(
    env: Env,
    _: JClass,
    h: jlong,
) -> jintArray {
    let ids: Vec<jint> = guard(Vec::new(), || {
        SESSIONS
            .get(h)
            .map(|hd| hd.lock().pressed_keys().map(|k| k as jint).collect())
            .unwrap_or_default()
    });
    match env.new_int_array(ids.len() as i32) {
        Ok(arr) => {
            let _ = env.set_int_array_region(&arr, 0, &ids);
            arr.into_raw()
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_keyAt(
    _: Env,
    _: JClass,
    h: jlong,
    x: jfloat,
    y: jfloat,
) -> jint {
    guard(-1, || {
        SESSIONS
            .get(h)
            .and_then(|hd| hd.lock().key_at(x, y).map(|g| g.id as jint))
            .unwrap_or(-1)
    })
}

/// Worker thread: a suggestion request or (`swipe`) a swipe's decoding.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_compute(
    _: Env,
    _: JClass,
    h: jlong,
    swipe: jboolean,
    request: jlong,
) -> jboolean {
    compute(h, swipe != 0, request as u64, || {}) as jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_voiceSplit(
    env: Env,
    _: JClass,
    pcm: JShortArray,
    start: jint,
    end: jint,
) -> jint {
    use hyvel_core::offline::{WINDOW, speech_break};
    if start < 0
        || end < start
        || end - start < WINDOW as jint
        || end > env.get_array_length(&pcm).unwrap_or(0)
    {
        return 0;
    }
    let from = end - WINDOW as jint;
    let mut samples = vec![0i16; WINDOW];
    let split = if env.get_short_array_region(&pcm, from, &mut samples).is_ok() {
        guard(None, || speech_break(&samples)).map_or(0, |point| from + point as jint)
    } else {
        0
    };
    voice_api::clear(&mut samples);
    split
}

/// Worker thread. Multipart body, or null with an IllegalArgumentException.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_voiceBody(
    mut env: Env,
    _: JClass,
    settings: JString,
    boundary: JString,
    pcm: JShortArray,
) -> jbyteArray {
    let src = string(&mut env, &settings);
    let boundary = string(&mut env, &boundary);
    let len = env.get_array_length(&pcm).unwrap_or(0) as usize;
    let mut samples = vec![0i16; len];
    if env.get_short_array_region(&pcm, 0, &mut samples).is_err() {
        let _ = env.throw_new("java/lang/IllegalArgumentException", "cannot read audio");
        return std::ptr::null_mut();
    }
    let body = guard(Err("internal error".to_string()), || {
        let cfg = Config::parse(&src)?;
        voice_api::body(&cfg.voice, &boundary, &samples)
    });
    voice_api::clear(&mut samples);
    body_to_java(&mut env, body)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_voiceCleanBody(
    mut env: Env,
    _: JClass,
    settings: JString,
    text: JString,
    context: JString,
) -> jbyteArray {
    let src = string(&mut env, &settings);
    let text = string(&mut env, &text);
    let context = string(&mut env, &context);
    let body = guard(Err("internal error".to_string()), || {
        Config::parse(&src).and_then(|c| voice_api::clean_body(&c.voice, &text, &context))
    });
    body_to_java(&mut env, body)
}

/// A provider's answer: the transcription's (`original` null) or the
/// cleanup's of `original`. `{"ok","text"}` or `{"ok":false,"error"}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_voiceParse(
    mut env: Env,
    _: JClass,
    status: jint,
    body: JByteArray,
    original: JString,
    context: JString,
) -> jstring {
    let original = opt_string(&mut env, &original);
    let context = string(&mut env, &context);
    let mut bytes = env.convert_byte_array(&body).unwrap_or_default();
    let status = status.clamp(0, 999) as u16;
    let parsed = guard(Err("internal error".to_string()), || match &original {
        None => voice_api::parse_response(status, &bytes),
        Some(original) => voice_api::clean_parse(status, &bytes, original, &context),
    });

    voice_api::clear(&mut bytes);
    to_java(&mut env, &ok_json("text", parsed).to_string())
}

/// IO only: apply a previewed import at `revision`, persisting the old and
/// new vocabulary through `writer.save` before publishing.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_applyVocabImport(
    mut env: Env,
    _: JClass,
    src: JString,
    revision: JString,
    writer: JObject,
) -> jstring {
    let src = string(&mut env, &src);
    let revision = string(&mut env, &revision).parse::<u64>();
    let result = guard(Err("Import could not be applied".to_string()), || {
        let revision = revision.map_err(|_| "Invalid preview revision".to_string())?;
        vocab::apply_vocab_import(&src, revision, |before, after| {
            let call = (|| -> jni::errors::Result<Option<String>> {
                let before = env.new_string(before)?;
                let after = env.new_string(after)?;
                let error = env
                    .call_method(
                        &writer,
                        "save",
                        "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                        &[
                            JValue::Object(before.as_ref()),
                            JValue::Object(after.as_ref()),
                        ],
                    )?
                    .l()?;
                if error.is_null() {
                    Ok(None)
                } else {
                    Ok(Some(env.get_string(&JString::from(error))?.into()))
                }
            })();
            match call {
                Ok(None) => Ok(()),
                Ok(Some(error)) => Err(error),
                Err(_) => {
                    // Do not propagate a Java IO exception into the IME or log words.
                    let _ = env.exception_clear();
                    Err("Import persistence failed; vocabulary was not published".into())
                }
            }
        })
    });
    let answer = match result {
        Ok(()) => json!({"ok": true}).to_string(),
        Err(error) => error_json(error),
    };
    to_java(&mut env, &answer)
}

/// Storage worker: everything queued for `epoch` as JSON lines (null when
/// nothing is), sessions since destroyed included. Holds only the queue's
/// lock, for one swap; serializes outside it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_datasetDrain(
    mut env: Env,
    _: JClass,
    epoch: jlong,
) -> jbyteArray {
    let bytes = guard(Vec::new(), || dataset_drain(epoch as u64));
    if bytes.is_empty() {
        return std::ptr::null_mut();
    }
    bytes_to_java(&mut env, &bytes)
}

fn dataset_drain(epoch: u64) -> Vec<u8> {
    let records = lock(&DATASET).drain(epoch);
    dataset::to_jsonl(&records)
}

/// Exporter thread: start a reading view (discarding an unfinished one).
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_datasetReadingBegin(
    _: Env,
    _: JClass,
) {
    guard((), || *lock(&READING) = Some(dataset::Reading::new()));
}

/// The next `len` bytes of the stored segments; `segmentEnd`: the segment
/// file ends here.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_datasetReadingFeed(
    env: Env,
    _: JClass,
    chunk: JByteArray,
    len: jint,
    segment_end: jboolean,
) {
    let Ok(mut b) = env.convert_byte_array(&chunk) else {
        return;
    };
    b.truncate(len.max(0) as usize);
    guard((), || {
        if let Some(r) = lock(&READING).as_mut() {
            r.feed(&b);
            if segment_end != 0 {
                r.end_segment();
            }
        }
    });
}

/// The guide, summary and passage lines (JSON lines); the view is gone
/// afterwards. Empty when none was begun.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_datasetReadingFinish(
    mut env: Env,
    _: JClass,
) -> jbyteArray {
    let bytes = guard(Vec::new(), || {
        lock(&READING)
            .take()
            .map(dataset::Reading::finish)
            .unwrap_or_default()
    });
    bytes_to_java(&mut env, &bytes)
}

/// Exporter thread: start an export for hex (discarding an unfinished
/// one); `utc_offset_min` decides each line's day.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_hexExportBegin(
    _: Env,
    _: JClass,
    utc_offset_min: jint,
) {
    guard((), || {
        *lock(&HEX) = Some(dataset::HexExport::new(utc_offset_min));
    });
}

/// The next `len` bytes of the stored segments (`segmentEnd`: the file ends
/// here); returns the converted lines ready so far, or null when the
/// converter failed (the export must fail, not go on without them).
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_hexExportFeed(
    mut env: Env,
    _: JClass,
    chunk: JByteArray,
    len: jint,
    segment_end: jboolean,
) -> jbyteArray {
    let Ok(mut b) = env.convert_byte_array(&chunk) else {
        return std::ptr::null_mut();
    };
    b.truncate(len.max(0) as usize);
    let out = guard(None, || {
        let mut h = lock(&HEX);
        let x = h.as_mut()?;
        let mut out = x.feed(&b);
        if segment_end != 0 {
            out.extend(x.end_segment());
        }
        Some(out)
    });
    out.map_or(std::ptr::null_mut(), |o| bytes_to_java(&mut env, &o))
}

/// The rest of the export: the last lines, the scorecard, the vocabulary
/// as `hex.words` and the summary; the converter is gone afterwards. Null
/// when none was begun or it failed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_hexExportFinish(
    mut env: Env,
    _: JClass,
    app: JString,
) -> jbyteArray {
    let app = string(&mut env, &app);
    let out = guard(None, || {
        let x = lock(&HEX).take()?;
        Some(x.finish(&vocab::predictor_read().personal, &app))
    });
    out.map_or(std::ptr::null_mut(), |o| bytes_to_java(&mut env, &o))
}

/// Emoji worker: parse the packaged catalogue. `{"ok","id","sequences"}`;
/// the host answers which sequences its font draws (`emojiFilter`).
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_emojiLoad(
    mut env: Env,
    _: JClass,
    tsv: JByteArray,
) -> jstring {
    let bytes = (!tsv.is_null())
        .then(|| env.convert_byte_array(&tsv).ok())
        .flatten();
    let answer = guard(error_json("internal error"), || {
        let Some(bytes) = bytes else {
            return error_json("no emoji metadata");
        };
        match EmojiCatalog::parse(&bytes) {
            Ok(catalog) => {
                let sequences: Vec<&str> = catalog.sequences();
                let sequences = json!(sequences);
                json!({"ok": true, "id": CATALOGS.insert(catalog), "sequences": sequences})
                    .to_string()
            }
            Err(error) => error_json(error),
        }
    });
    to_java(&mut env, &answer)
}

/// One mask entry per sequence; retires `id`.
/// `{"ok","id","entries":[{"e","n","sv","b"}],"categories":[{"name","entries"}]}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_supply_notes_devkeyboard_NativeCore_emojiFilter(
    mut env: Env,
    _: JClass,
    id: jlong,
    supported: JBooleanArray,
) -> jstring {
    let mask = (!supported.is_null())
        .then(|| {
            let len = usize::try_from(env.get_array_length(&supported).ok()?).ok()?;
            let mut raw: Vec<jboolean> = vec![0; len];
            env.get_boolean_array_region(&supported, 0, &mut raw).ok()?;
            Some(raw.into_iter().map(|b| b != 0).collect::<Vec<bool>>())
        })
        .flatten();
    let answer = guard(error_json("internal error"), || {
        let catalog = CATALOGS.get(id);
        CATALOGS.remove(id);
        let (Some(catalog), Some(mask)) = (catalog, mask) else {
            return error_json("stale emoji catalog or no glyph mask");
        };
        match catalog.filtered(&mask) {
            Ok(filtered) => {
                let entries: Vec<Value> = filtered
                    .entries()
                    .iter()
                    .map(|e| {
                        let base = e.base.and_then(|b| i64::try_from(b).ok()).unwrap_or(-1);
                        json!({"e": e.emoji, "n": e.name, "sv": e.swedish_name, "b": base})
                    })
                    .collect();
                let categories: Vec<Value> = filtered
                    .categories()
                    .map(|name| json!({"name": name, "entries": filtered.category(name)}))
                    .collect();
                let id = CATALOGS.insert(filtered);
                json!({"ok": true, "id": id, "entries": entries, "categories": categories})
                    .to_string()
            }
            Err(error) => error_json(error),
        }
    });
    to_java(&mut env, &answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    use hyvel_core::predict::personal::{Personal, VocabOp};
    use serde_json::Value;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use vocab::{
        apply_vocab_import, finish_startup_load, load_vocab, predictor_read, predictor_write,
        preview_vocab_import, vocab_apply,
    };

    /// Tests share the process-wide predictor; run them one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        lock(&SERIAL)
    }

    fn handle(h: jlong) -> Arc<Handle> {
        SESSIONS.get(h).expect("live fixture session")
    }

    const TEXT: EditorProfile = EditorProfile {
        kind: EditorKind::Text,
        multiline: true,
        enter_action: EnterAction::None,
        private: false,
        search: false,
    };

    /// A session as the host makes one: the shipped typing models
    /// published once, then bounds and an editor.
    fn new_session() -> jlong {
        static LOADED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        LOADED.get_or_init(|| {
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../android/app/src/main/assets/typing");
            vocab::load_typing(&dir, ["en", "sv"]).unwrap();
        });
        let h = create_session(Config::default_config());
        attach(h);
        h
    }

    /// What the host sends a (new or reset) session: bounds, then the editor.
    fn attach(h: jlong) {
        session_call_json(h, |s| {
            let height = s.desired_height(2.5);
            let mut fx = s.set_bounds(Bounds {
                width_px: 1028,
                height_px: height,
                density: 2.5,
            });
            fx.extend(s.start_input(
                TEXT,
                Utf16(0),
                Utf16(0),
                Some(String::new()),
                Some(String::new()),
                false,
            ));
            fx
        });
    }

    fn fx_of(json: &str) -> Vec<Value> {
        serde_json::from_str(json).unwrap()
    }

    fn ops(json: &str) -> Vec<String> {
        fx_of(json)
            .iter()
            .map(|e| e["op"].as_str().unwrap_or("").to_string())
            .collect()
    }

    fn suggest_request_in(fx: &[Value]) -> Option<u64> {
        fx.iter()
            .rev()
            .find(|e| e["op"] == "suggest")
            .and_then(|e| e["request"].as_u64())
    }

    /// Activate the key whose label (or spoken name) is `name`: the
    /// accessibility path, the same action path as touch.
    fn press(h: jlong, name: &str) -> Vec<Value> {
        fx_of(&session_call_json(h, |s| {
            let id = snapshot(s)
                .keys
                .iter()
                .find(|k| k.label == name || k.a11y.split(", ").next() == Some(name))
                .map(|k| k.id)
                .expect("key");
            s.activate_key(id, 0)
        }))
    }

    fn type_keys(h: jlong, word: &str) -> Vec<Value> {
        word.chars()
            .flat_map(|c| press(h, &c.to_string()))
            .collect()
    }

    /// Type `word` and return the pending suggestion request.
    fn compose(h: jlong, word: &str) -> u64 {
        suggest_request_in(&type_keys(h, word)).expect("suggestion requested")
    }

    fn committed(fx: &[Value]) -> Vec<String> {
        fx.iter()
            .filter(|e| e["op"] == "commit_text")
            .map(|e| e["text"].as_str().unwrap_or("").to_string())
            .collect()
    }

    fn shown(h: jlong) -> Vec<String> {
        handle(h).lock().candidates()
    }

    fn personal_with(accepted: &str) -> String {
        let mut p = Personal::new();
        p.apply(&VocabOp::Accept {
            word: accepted.into(),
        })
        .unwrap();
        p.to_json()
    }

    /// A fresh process: startup load pending, nothing logged, empty vocabulary.
    fn fresh_startup() {
        vocab_apply(&VocabOp::Clear).unwrap();
        vocab::STORED_LOADED.store(false, SeqCst);
        lock(&vocab::EARLY_EDITS).clear();
    }

    fn java_sources() -> Vec<String> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../android/app/src/main/java/supply/notes/devkeyboard");
        std::fs::read_dir(dir)
            .unwrap()
            .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
            .collect()
    }

    /// A `native` method without its export crashes the keyboard with
    /// `UnsatisfiedLinkError` the first time it is called; an export without
    /// a declaration is dead code.
    #[test]
    fn every_java_native_has_its_export_and_no_export_is_orphaned() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let java = std::fs::read_to_string(
            root.join("../../android/app/src/main/java/supply/notes/devkeyboard/NativeCore.java"),
        )
        .unwrap();
        let mut declared: Vec<String> = java
            .lines()
            .filter_map(|l| {
                l.split_once(" native ")?
                    .1
                    .split_once('(')?
                    .0
                    .rsplit(' ')
                    .next()
            })
            .map(str::to_string)
            .collect();
        let mut exported = Vec::new();
        for file in std::fs::read_dir(root.join("src")).unwrap() {
            let src = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let export = concat!(
                "extern \"system\" fn ",
                "Java_supply_notes_devkeyboard_NativeCore_"
            );
            for part in src.split(export).skip(1) {
                exported.push(part.split('(').next().unwrap().to_string());
            }
        }
        declared.sort();
        exported.sort();
        assert!(declared.len() > 15, "{declared:?}");
        assert_eq!(declared, exported);
    }

    /// The first string literal after `marker` on its line, when it is an
    /// argument of that call (before the call's first closing parenthesis).
    fn ops_after(src: &str, marker: &str) -> Vec<String> {
        src.split(marker)
            .skip(1)
            .filter_map(|rest| {
                let line = rest.split('\n').next()?;
                let start = line.find('"')?;
                if line[..start].contains(')') {
                    return None;
                }
                let literal = &line[start + 1..];
                Some(literal[..literal.find('"')?].to_string())
            })
            .collect()
    }

    /// Every command and question the Java side sends names one this
    /// library decodes: a renamed or misspelled op would silently do
    /// nothing at runtime.
    #[test]
    fn every_java_op_is_known() {
        let unknown = |op: &str, as_command: bool| {
            let probe = json!({ "op": op });
            let error = if as_command {
                serde_json::from_value::<Command>(probe).err()
            } else {
                serde_json::from_value::<Query>(probe).err()
            };
            error.is_some_and(|e| e.to_string().contains("unknown variant"))
        };
        let (mut commands, mut questions) = (Vec::new(), Vec::new());
        for src in java_sources() {
            commands.extend(ops_after(&src, "NativeCore.call("));
            // A host's own command helper: `session("op", …)`.
            commands.extend(
                ops_after(&src, "session(")
                    .into_iter()
                    .filter(|op| !op.is_empty()),
            );
            for marker in ["NativeCore.ask(", "NativeCore.read("] {
                questions.extend(ops_after(&src, marker));
            }
        }
        assert!(
            commands.len() > 30 && questions.len() > 15,
            "{commands:?} {questions:?}"
        );
        let bad: Vec<&String> = commands
            .iter()
            .filter(|op| unknown(op, true))
            .chain(questions.iter().filter(|op| unknown(op, false)))
            .collect();
        assert!(bad.is_empty(), "unknown ops: {bad:?}");
    }

    #[test]
    fn shared_text_cannot_silently_extend_a_filename_past_the_url() {
        let ask = |text: &str| {
            let request = json!({"op":"clean_link","text":text,"shared":true});
            serde_json::from_str::<Value>(&query(&request.to_string())).unwrap()
        };
        let file = "https://github.com/o/r/blob/main/a.rs";
        for caption in [" see more#L5", " see more#L5 via App"] {
            let sheet = ask(&format!("Notes {file}{caption}"));
            assert_eq!(sheet["url_only"], file);
            assert_eq!(sheet["clean"], format!("{file}%20see%20more#L5"));
            assert!(ask(sheet["url_only"].as_str().unwrap())["url_only"].is_null());
        }
        let model = ask("https://hf.co/o/r/raw/main/model config.json#L5 via App");
        assert_eq!(model["url_only"], "https://hf.co/o/r/raw/main/model");
        assert_eq!(
            model["clean"],
            "https://hf.co/o/r/raw/main/model%20config.json#L5"
        );
        for caption in [" see #L5", "#L5 via App", " see more\n#L5", "%20more#L5"] {
            let sheet = ask(&format!("{file}{caption}"));
            assert!(sheet["url_only"].is_null(), "{caption}");
            assert!(sheet["clean"].is_string());
        }
    }

    #[test]
    fn preview_picker_and_shared_links_follow_the_bundled_parser() {
        let options: Value = serde_json::from_str(&query(r#"{"op":"preview_languages"}"#)).unwrap();
        let languages = options["languages"].as_array().unwrap();
        let limit = usize::try_from(options["max_languages"].as_u64().unwrap()).unwrap();
        assert!(limit > 0 && languages.len() > limit);
        let selected: Vec<_> = languages.iter().take(limit).map(|p| &p[0]).collect();
        let ask =
            |request: Value| serde_json::from_str::<Value>(&query(&request.to_string())).unwrap();
        let blog = ask(
            json!({"op":"clean_link","text":"https://hf.co/blog/smolagents",
            "shared":true,"languages":selected}),
        );
        assert_eq!(blog["languages"], json!(selected));
        let code = ask(
            json!({"op":"clean_link","text":"https://sharing.sh/sv/gh/o/r/b/main/a.rs?L5-L7",
            "shared":true}),
        );
        assert_eq!(code["embed"], "https://sharing.sh/gh/o/r/b/main/a.rs?L5-L7");
        assert_eq!(code["lines"], json!(["5", "7"]));
        assert!(code["languages"].is_null());
    }

    #[test]
    fn share_dialog_keeps_the_direct_link_and_only_edits_the_preview() {
        let ask = |text, options: Value| {
            let mut request = json!({"op":"clean_link","text":text,"shared":true});
            request
                .as_object_mut()
                .unwrap()
                .extend(options.as_object().unwrap().clone());
            serde_json::from_str::<Value>(&query(&request.to_string())).unwrap()
        };
        let file = "https://github.com/o/r/blob/main/a.rs#L3C5-L7C3";
        let code = ask(file, json!({}));
        assert_eq!(code["lines"], json!(["3", "7"]));
        assert!(code["languages"].is_null());
        let changed = ask(file, json!({"lines":["5","9"]}));
        assert_eq!(changed["clean"], file);
        assert_eq!(
            changed["embed"],
            "https://sharing.sh/gh/o/r/b/main/a.rs?L5-L9"
        );
        let video = "https://youtu.be/ABC_d3FZ-01?t=85";
        let translated = ask(video, json!({"languages":["sv","es"]}));
        assert_eq!(translated["clean"], video);
        assert_eq!(
            translated["embed"],
            "https://sharing.sh/sv,es/ABC_d3FZ-01?t=85"
        );
        let wrapped = ask(translated["embed"].as_str().unwrap(), json!({}));
        assert_eq!(wrapped["languages"], json!(["sv", "es"]));
        assert_eq!(wrapped["wrapped"], true);
        let reset = ask(
            translated["embed"].as_str().unwrap(),
            json!({"languages":[]}),
        );
        assert_eq!(reset["embed"], "https://sharing.sh/ABC_d3FZ-01?t=85");
        for (text, edit) in [
            (file, json!({"languages":["sv"]})),
            (file, json!({"lines":["4","2"]})),
            (video, json!({"lines":["4",""]})),
            (video, json!({"languages":["en","en"]})),
            (video, json!({"languages":["sv","en","es"]})),
            (video, json!({"languages":["zh/gh/other/repo"]})),
        ] {
            assert!(ask(text, edit)["embed"].is_null());
        }
    }

    #[test]
    fn reopening_a_field_after_sleep_retires_a_link_before_the_first_key() {
        let _serial = serial();
        let h = new_session();
        let send = |op: Value| fx_of(&command(h, &op.to_string()));
        send(
            json!({"op":"clipboard_changed","text":"https://x.com/demo/status/42","time":1,"sensitive":false,"own":false}),
        );
        for time in [120_000, 120_001] {
            let fx = send(
                json!({"op":"start_input","kind":0,"multiline":false,"enter_action":false,
                "private":false,"search":false,"sel_start":0,"sel_end":0,"before":"","after":"",
                "restarting":true,"time":time}),
            );
            let status = fx.iter().rev().find_map(|e| e.get("status")).unwrap();
            assert_eq!(status["copied"].is_null(), time == 120_001);
        }
        SESSIONS.remove(h);
    }

    #[test]
    fn a_shared_post_and_the_optional_clipboard_shortcut_agree() {
        let _serial = serial();
        let text = "https://x.com/demo/status/42?s=20&t=share";
        let answer = query(&json!({"op":"clean_link", "text":text, "shared":true}).to_string());
        let links: Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(links["clean"], "https://x.com/demo/status/42");
        let h = new_session(); // copy history off
        let send = |op: Value| fx_of(&command(h, &op.to_string()));
        let fx = send(
            json!({"op":"clipboard_changed","text":text,"time":1,"sensitive":false,"own":false}),
        );
        let id = fx
            .iter()
            .find_map(|e| e["status"]["copied"]["id"].as_u64())
            .unwrap();
        let edited = type_keys(h, "hey");
        let retained = edited.iter().rev().find_map(|e| e.get("status")).unwrap();
        assert_eq!(retained["copied"]["id"], id);
        assert_eq!(retained["copied"]["link"], "sharing.sh");
        assert!(retained["copied"]["label"].is_null());
        press(h, "Space");
        for op in [
            json!({"op":"clipboard_paste","id":id,"kind":"shortcut","time":2}),
            json!({"op":"clipboard_paste","id":id,"kind":"shortcut","time":3}),
            json!({"op":"clipboard_share","text":text,"time":120_002}),
        ] {
            assert_eq!(committed(&send(op)), [links["embed"].as_str().unwrap()]);
        }
        SESSIONS.remove(h);
    }

    /// Commands reach the session through the one entry, and the worker
    /// lane's parked result is typed by `ready`.
    #[test]
    fn a_command_crosses_as_one_json_object() {
        let _serial = serial();
        let h = new_session();
        let key = snapshot(&handle(h).lock())
            .keys
            .iter()
            .find(|k| k.label == "a")
            .map(|k| k.id)
            .unwrap();
        let fx = fx_of(&command(
            h,
            &json!({"op": "activate_key", "key": key, "time": 5_u64}).to_string(),
        ));
        assert!(
            fx.iter()
                .any(|e| e["op"] == "set_composing" && e["text"] == "a"),
            "{fx:?}"
        );
        let request = suggest_request_in(&fx).unwrap();
        assert!(compute(h, false, request, || {}));
        let ready = command(
            h,
            &json!({"op": "ready", "swipe": false, "request": request}).to_string(),
        );
        assert!(ops(&ready).contains(&"candidates".to_string()), "{ready}");
        assert_eq!(command(h, r#"{"op":"no_such_op"}"#), "[]");
        let settings: Value =
            serde_json::from_str(&query(r#"{"op":"settings","settings":"{}"}"#)).unwrap();
        assert_eq!(settings["ok"], true);
        assert!(query(r#"{"op":"no_such_question"}"#).contains("\"ok\":false"));
        SESSIONS.remove(h);
    }
    #[test]
    fn android_dictionary_reloads_retire_stale_results_without_importing_words() {
        let _serial = serial();
        let h = new_session();
        let other = new_session();
        let original = vocab::export_vocab();
        let publish = |entries: Value| {
            let r =
                query(&json!({"op":"prepare_dictionary","handle":h,"entries":entries}).to_string());
            assert_eq!(
                serde_json::from_str::<Value>(&r).unwrap()["ok"],
                true,
                "{r}"
            );
            fx_of(&command(h, r#"{"op":"dictionary_ready"}"#))
        };
        let deliver = |handle, request: u64| {
            command(
                handle,
                &json!({"op":"ready","swipe":false,"request":request}).to_string(),
            );
        };
        publish(json!([
            ["Quivora", "", "en_US"],
            ["on my way from Hyvel", "omw", "en_GB"]
        ]));
        for id in [h, other] {
            let request = compose(id, "quiv");
            assert!(compute(id, false, request, || {}));
            deliver(id, request);
            assert_eq!(shown(id).contains(&"Quivora".to_string()), id == h);
        }
        let fx = publish(json!([["Quivoli", "", "en"]]));
        let request = suggest_request_in(&fx).unwrap();
        assert_eq!(shown(h), ["quiv"]);
        assert!(compute(h, false, request, || {}));
        publish(json!([]));
        deliver(h, request);
        assert_eq!(shown(h), ["quiv"]);
        assert_eq!(vocab::export_vocab(), original);
        SESSIONS.remove(h);
        SESSIONS.remove(other);
    }

    /// Personal words are never lost to ordering: an edit made before the
    /// stored vocabulary finished loading survives the load; an import
    /// beats an older startup load and keeps the edits made after it; a
    /// stale import preview cannot erase a newer edit; a broken file
    /// changes nothing.
    #[test]
    fn personal_words_survive_a_late_startup_load_an_import_and_a_stale_preview() {
        let _serial = serial();
        let original = predictor_read().personal.to_json();

        // Cold start: a suppression from the keyboard before the load.
        fresh_startup();
        let h = new_session();
        session_call_json(h, |s| {
            s.vocab_edit(VocabOp::Suppress {
                word: "quxzEarly".into(),
            })
        });
        drop(predictor_write()); // the edit reaches the predictor first
        finish_startup_load(Some(&personal_with("storedword"))).unwrap();
        {
            let p = predictor_read();
            assert!(p.personal.is_suppressed("quxzEarly"), "lost by the load");
            assert!(p.personal.is_known("storedword"), "the load was applied");
        }
        SESSIONS.remove(h);

        // Back from the document picker: the import lands before the old
        // stored vocabulary finishes loading.
        fresh_startup();
        vocab_apply(&VocabOp::Accept {
            word: "beforeimport".into(),
        })
        .unwrap();
        load_vocab(&personal_with("importedword")).unwrap();
        vocab_apply(&VocabOp::Suppress {
            word: "afterimport".into(),
        })
        .unwrap();
        let merged = finish_startup_load(Some(&personal_with("olddiskword"))).unwrap();
        assert_eq!(
            merged, None,
            "a superseded load must not save over the import"
        );
        {
            let p = predictor_read();
            assert!(p.personal.is_known("importedword"));
            assert!(!p.personal.is_known("olddiskword"));
            assert!(!p.personal.is_known("beforeimport"), "the import replaces");
            assert!(
                p.personal.is_suppressed("afterimport"),
                "a later edit stays"
            );
        }

        // A preview taken before a newly typed word cannot erase it.
        let empty = Personal::new().to_json();
        load_vocab(&empty).unwrap();
        let preview = preview_vocab_import(&empty).unwrap();
        let revision = preview["revision"].as_str().unwrap().parse().unwrap();
        vocab::enqueue(vec![VocabOp::Observe {
            word: "passiveword".into(),
        }]);
        assert!(
            apply_vocab_import(&empty, revision, |_, _| panic!("stale must not write")).is_err()
        );
        assert_ne!(predictor_read().personal.to_json(), empty);
        let fresh = preview_vocab_import(&empty).unwrap();
        let revision = fresh["revision"].as_str().unwrap().parse().unwrap();
        apply_vocab_import(&empty, revision, |_, _| Ok(())).unwrap();
        assert_eq!(predictor_read().personal.to_json(), empty);
        let revision = predictor_read().personal.revision;
        assert!(preview_vocab_import(r#"{"version":99}"#).is_err());
        assert!(apply_vocab_import("{broken", revision, |_, _| panic!("must not write")).is_err());
        assert_eq!(predictor_read().personal.to_json(), empty);
        load_vocab(&original).unwrap();
    }

    /// Destroying the session while a prediction is in flight must not
    /// free it under the worker; a long prediction never stalls a
    /// main-thread edit, which still reaches the next prediction.
    #[test]
    fn the_worker_never_frees_or_blocks_the_session() {
        let _serial = serial();
        let h = new_session();
        let request = compose(h, "teh");
        let before = HANDLES_DROPPED.load(SeqCst);
        let mut freed_in_flight = false;
        compute(h, false, request, || {
            SESSIONS.remove(h); // service onDestroy on the main thread
            freed_in_flight = HANDLES_DROPPED.load(SeqCst) != before;
        });
        assert!(!freed_in_flight, "freed while a prediction was in flight");
        assert_eq!(HANDLES_DROPPED.load(SeqCst), before + 1);
        assert_eq!(
            session_call_json(h, |s| s.cancel_all()),
            "[]",
            "late calls are no-ops"
        );
        assert!(!compute(h, false, request, || {}));

        let h = new_session();
        let (held_tx, held_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let _query = vocab::PREDICTOR.read().unwrap(); // a slow lookup in progress
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(400));
        });
        held_rx.recv().unwrap();
        let t0 = Instant::now();
        let fx = session_call_json(h, |s| {
            s.vocab_edit(VocabOp::Accept {
                word: "hyvel".into(),
            })
        });
        let waited = t0.elapsed();
        worker.join().unwrap();
        assert!(fx.contains("persist_vocab"));
        assert!(waited < Duration::from_millis(100), "blocked {waited:?}");
        let request = compose(h, "hyve");
        assert!(compute(h, false, request, || {}));
        assert!(vocab::PREDICTOR.read().unwrap().personal.is_known("hyvel"));
        SESSIONS.remove(h);
    }

    /// An engine result computed before a suppression, delivered after
    /// it, must not suggest or auto-correct to the suppressed word.
    #[test]
    fn a_result_computed_before_a_suppression_never_shows_or_corrects_to_it() {
        let _serial = serial();
        vocab_apply(&VocabOp::Clear).unwrap();
        // Activated keys are read as typed: the user's own spelling is the fix.
        vocab_apply(&VocabOp::Accept {
            word: "Hyvelboard".into(),
        })
        .unwrap();
        let h = new_session();
        let request = compose(h, "hyvelboard");
        assert!(compute(h, false, request, || {}));
        let pred = parked(&handle(h).suggestions).remove(&request).unwrap();
        assert_eq!(
            pred.fix.as_ref().map(|f| f.replacement.as_str()),
            Some("Hyvelboard"),
            "precondition"
        );
        vocab_apply(&VocabOp::Suppress {
            word: "hyvelboard".into(),
        })
        .unwrap();
        session_call_json(h, |s| s.suggestion_result(request, pred));
        assert!(
            !shown(h).iter().any(|c| c == "Hyvelboard"),
            "{:?}",
            shown(h)
        );
        let c = committed(&press(h, "Space"));
        assert!(c.iter().all(|t| t != "Hyvelboard "), "{c:?}");
        vocab_apply(&VocabOp::Clear).unwrap();
        SESSIONS.remove(h);
    }

    #[test]
    fn settings_count_installed_packs_independently_of_saved_priorities() {
        for settings in [
            json!({}),
            json!({"word_packs":["chat"]}),
            json!({"pack_order":["db","chat"],"word_packs":["chat"]}),
        ] {
            let request = json!({"op":"settings","settings":settings.to_string()});
            let response: Value = serde_json::from_str(&query(&request.to_string())).unwrap();
            assert_eq!(response["pack_count"], hyvel_core::packs::PACKS.len());
        }
    }

    #[test]
    fn pack_preview_follows_the_saved_order_including_disabled_packs() {
        for (order, first) in [
            (json!([]), "underclass"),
            (json!(["chat", "db", "chat", "other"]), "chat"),
        ] {
            let request = json!({"op":"word_packs","order":order});
            let response: Value = serde_json::from_str(&query(&request.to_string())).unwrap();
            let packs = response["packs"].as_array().unwrap();
            assert_eq!(packs.len(), 6);
            assert_eq!(packs[0]["id"], first);
            if first == "chat" {
                assert_eq!(packs[1]["id"], "db");
                assert_eq!(packs[0]["entries"][0], "tbf");
            }
        }
    }

    #[test]
    fn preview_uses_the_saved_dictation_options() {
        for (voice, expected) in [
            (json!({}), "See you in five."),
            (json!({"sentence_capitals":false}), "see you in five."),
            (json!({"final_period":false}), "See you in five"),
            (
                json!({"sentence_capitals":false,"final_period":false}),
                "see you in five",
            ),
        ] {
            let request = json!({"op":"voice_preview","settings":json!({"voice":voice}).to_string(),"text":"See you in five."});
            let response: Value = serde_json::from_str(&query(&request.to_string())).unwrap();
            assert_eq!(response["text"], expected);
        }
    }

    #[test]
    fn typing_modes_and_the_loader_accept_more_than_a_pair() {
        let _serial = serial();
        let codes = json!(["ja", "en-GB", "es", "en", "sv", "ko", "zh"]);
        let settings = json!({"languages":codes}).to_string();
        let request = json!({"op":"typing_modes","settings":settings});
        let response: Value = serde_json::from_str(&query(&request.to_string())).unwrap();
        assert_eq!(response["modes"]["languages"], codes);
        assert_eq!(response["modes"]["automatic"], json!(["en-GB", "es", "sv"]));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../android/app/src/main/assets/typing");
        let request = json!({"op":"load_typing","languages":codes,"dir":dir});
        let result = query(&request.to_string());
        let published = vocab::models().evidence;
        vocab::load_typing(&dir, ["en", "sv"]).unwrap();
        let response: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(response["languages"], json!(["en", "es", "sv"]));
        assert_eq!(published.unwrap().languages(), ["en", "es", "sv"]);
    }

    #[test]
    fn bilingual_evidence_is_published_with_the_typing_models() {
        let _serial = serial();
        SESSIONS.remove(new_session()); // the models are published
        let snapshot = vocab::models().evidence.unwrap();
        // Held without the predictor: the evidence never waits for it.
        let _p = predictor_write();
        for word in ["please", "send", "message", "when", "I'm", "I’m"] {
            assert_eq!(snapshot.known_in(word), ["en"], "{word}");
        }
        for word in ["jag", "skriver", "är", "och"] {
            assert_eq!(snapshot.known_in(word), ["sv"], "{word}");
        }
        assert!(snapshot.known_in("UnicodeUnknown").is_empty());
    }

    /// A panic inside a reducer call after it changed state, or a getter's
    /// panic that poisoned the lock, retires the session: the host is told
    /// once, the half-changed state is gone, and input from before the
    /// reset cannot continue.
    #[test]
    fn a_panic_or_a_poisoned_lock_replaces_the_session_and_says_so_once() {
        let _serial = serial();
        let h = new_session();
        let (x, y, g) = {
            let hd = handle(h);
            let s = hd.lock();
            let snap = snapshot(&s);
            let k = snap.keys.iter().find(|k| k.label == "a").expect("key");
            (k.x + k.w / 2.0, k.y + k.h / 2.0, s.bounds_generation())
        };
        let mut token = 0;
        let out = session_call_json(h, |s| {
            let fx = s.pointer_down(0, x, y, g, 10);
            token = fx
                .iter()
                .find_map(|e| match e {
                    Effect::ScheduleTimer { token, .. } => Some(*token),
                    _ => None,
                })
                .unwrap();
            panic!("injected reducer fault");
        });
        assert_eq!(ops(&out), ["session_reset", "notice"]);
        assert!(
            !ops(&session_call_json(h, |s| s.timer(token, 400)))
                .iter()
                .any(|o| o != "redraw")
        );
        let up = ops(&session_call_json(h, |s| s.pointer_up(0, x, y, 20)));
        assert!(
            !up.iter()
                .any(|o| o == "commit_text" || o == "set_composing")
        );
        attach(h);
        let typed = type_keys(h, "hej");
        assert!(!typed.iter().any(|e| e["op"] == "session_reset"));
        assert!(
            typed
                .iter()
                .any(|e| e["op"] == "set_composing" && e["text"] == "hej")
        );

        let hd = handle(h);
        let hd2 = Arc::clone(&hd);
        let _ = std::thread::spawn(move || {
            let _g = hd2.session.lock().unwrap();
            panic!("injected getter fault");
        })
        .join();
        assert!(
            hd.lock().desired_height(2.5) > 0,
            "a getter works after repair"
        );
        let first = ops(&session_call_json(h, Session::cancel_all));
        assert_eq!(&first[..2], ["session_reset", "notice"]);
        let second = ops(&session_call_json(h, Session::cancel_all));
        assert!(!second.iter().any(|o| o == "session_reset"));
        drop(hd);
        SESSIONS.remove(h);
    }

    fn configure(h: jlong, run: Option<&str>, epoch: u64) {
        command(
            h,
            &json!({"op": "dataset_configure", "run": run, "epoch": epoch}).to_string(),
        );
    }

    fn drained(epoch: u64) -> Vec<Value> {
        String::from_utf8(dataset_drain(epoch))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// Records leave each session call into the process queue; the storage
    /// worker drains only the epoch it names, and a stop, a restart or a
    /// reset never lets queued or in-progress records cross over.
    #[test]
    fn dataset_records_queue_per_epoch_and_never_cross_a_stop_or_reset() {
        let _serial = serial();
        let h = new_session();
        assert!(dataset_drain(0).is_empty(), "off by default");
        configure(h, Some("r1"), 1);
        type_keys(h, "ab");
        press(h, "Space");
        assert!(dataset_drain(0).is_empty(), "another epoch gets nothing");
        let first = drained(1);
        let kinds: Vec<&str> = first.iter().map(|r| r["type"].as_str().unwrap()).collect();
        for k in ["run", "context", "geometry", "gesture", "edit"] {
            assert!(kinds.contains(&k), "{k} in {kinds:?}");
        }
        assert!(first.iter().all(|r| r["run"] == "r1"));
        assert!(dataset_drain(1).is_empty(), "drained once");

        // Stopping keeps what was recorded, including the word in progress
        // (named unfinished by the `stop`), and nothing typed after it.
        type_keys(h, "cd");
        configure(h, None, 1);
        type_keys(h, "ef");
        press(h, "Space");
        let stopped = drained(1);
        let last = stopped.last().unwrap();
        assert_eq!(
            (&last["type"], &last["discarded"]),
            (&"stop".into(), &false.into())
        );
        assert!(last["unfinished"].is_u64());
        let text: String = stopped.iter().map(|r| r.to_string()).collect();
        assert!(text.contains("\"composing\":\"cd\""), "{text}");
        assert!(!text.contains("\"appended\":\"e\"") && !text.contains("\"commit\""));
        assert!(dataset_drain(2).is_empty());
        // A clear moves to a new epoch; a reset starts a new run in it.
        configure(h, Some("r2"), 3);
        type_keys(h, "g");
        let out = session_call_json(h, |_| panic!("injected reducer fault"));
        assert_eq!(ops(&out), ["session_reset", "notice"]);
        attach(h);
        type_keys(h, "h");
        press(h, "Space");
        // Another session on the same epoch keeps the queue, and what a
        // destroyed session released is still drained.
        let h2 = new_session();
        configure(h2, Some("r3"), 3);
        SESSIONS.remove(h);
        let after = drained(3);
        let text: String = after.iter().map(|r| r.to_string() + "\n").collect();
        for gone in ["\"cd", "\"ef", "\"g\""] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        assert_eq!(after[0]["run"], "r2");
        assert!(
            after
                .iter()
                .any(|r| r["run"] == "r2.1" && r["reason"] == "session_reset")
        );
        assert!(text.contains("\"composing\":\"h\""));
        assert!(after.iter().any(|r| r["run"] == "r3"));
        configure(h2, None, 4);
        SESSIONS.remove(h2);
    }

    /// Swipe typing's worker lane: the session asks (`swipe`), the worker
    /// decodes off the session lock and parks the words, the main thread
    /// types them; an answered request decodes nothing more.
    #[test]
    fn a_swipe_is_decoded_on_the_worker_and_typed_when_ready() {
        let _serial = serial();
        let original = vocab::export_vocab();
        let h = new_session();
        session_call_json(h, |s| {
            s.vocab_edit(VocabOp::Accept {
                word: "hyvel".into(),
            })
        });
        let fx = fx_of(&session_call_json(h, |s| {
            let snap = snapshot(s);
            let pts: Vec<(f32, f32)> = "hyvel"
                .chars()
                .map(|c| {
                    let k = snap.keys.iter().find(|k| k.label == c.to_string()).unwrap();
                    (k.x + k.w / 2.0, k.y + k.h / 2.0)
                })
                .collect();
            let g = s.bounds_generation();
            let mut fx = s.pointer_down(0, pts[0].0, pts[0].1, g, 1_000);
            for w in pts.windows(2) {
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let (x, y) = (
                        w[0].0 + t * (w[1].0 - w[0].0),
                        w[0].1 + t * (w[1].1 - w[0].1),
                    );
                    fx.extend(s.pointer_move(0, x, y));
                }
            }
            let end = pts[pts.len() - 1];
            fx.extend(s.pointer_up(0, end.0, end.1, 1_400));
            fx
        }));
        let request = fx
            .iter()
            .rev()
            .find(|e| e["op"] == "swipe")
            .and_then(|e| e["request"].as_u64())
            .expect("a swipe request");
        assert!(compute(h, true, request, || {}));
        let words = parked(&handle(h).swipes).remove(&request).unwrap();
        assert_eq!(
            words.words.first().map(String::as_str),
            Some("hyvel"),
            "{words:?}"
        );
        let typed = session_call_json(h, |s| s.swipe_result(request, words));
        assert!(
            typed.contains(r#"{"op":"set_composing","text":"hyvel"}"#),
            "{typed}"
        );
        assert!(
            !compute(h, true, request, || {}),
            "an answered request is no longer pending"
        );
        SESSIONS.remove(h);
        load_vocab(&original).unwrap();
    }
}
