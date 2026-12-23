package supply.notes.devkeyboard;

import android.app.KeyguardManager;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.res.Configuration;
import android.inputmethodservice.InputMethodService;
import android.os.Handler;
import android.os.Looper;
import android.os.Process;
import android.os.SystemClock;
import android.text.InputType;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.SurroundingText;
import android.widget.LinearLayout;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.BooleanSupplier;

/**
 * Android IME adapter. Converts platform callbacks into core calls and
 * applies the returned effects; all editing goes through {@link #applyEffects}.
 * Work that may be slow — prediction, disk, network — runs on
 * workers and re-enters through ticketed core calls.
 */
public final class KeyboardService extends InputMethodService
        implements KeyboardView.Host, EffectDispatcher.Target {
    private static final String TAG = "Hyvel";
    private static final int CONTEXT_CHARS = 64;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final EffectDispatcher.Timers timers = new EffectDispatcher.Timers(token -> session("timer", "token", token));
    private long handle;
    private ConfigStore store;
    private String settingsJson;
    private AndroidDictionary dictionary;
    SpeechModel localModel;
    boolean voiceEnabled;
    private long configVersion = -1;
    private Haptics tactile;
    private String themePref = "auto";
    private JSONObject themeCustom;
    private Theme theme;
    private final ExecutorService suggestWorker = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-suggest"));
    /** Swipe decoding has its own thread: a swipe never waits behind suggestions. */
    private final ExecutorService swipeWorker = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-swipe"));
    private final AtomicLong latestSwipe = new AtomicLong();
    private boolean swipeTyping = true;
    private boolean compactToolbar;
    private final AtomicLong latestSuggest = new AtomicLong();
    /** Dictation's host side: microphone, requests, the saved draft. */
    private Dictation dictation;
    /** The opt-in personal dataset (off unless the user started it). */
    private DatasetRecorder dataset;
    private ClipboardManager clipboard;
    private final ClipboardManager.OnPrimaryClipChangedListener clipListener = this::onClipChanged;
    /** On Hyvel's own copies (a dictation), so clipboard history never keeps them. */
    static final String OWN_COPY = "supply.notes.devkeyboard.extra.OWN_COPY";
    // ClipDescription.EXTRA_IS_SENSITIVE also applies on API 31–32, before the constant was public.
    private static final String SENSITIVE_COPY = "android.content.extra.IS_SENSITIVE";
    private ClipboardFiles clipFiles;
    private KeyguardManager keyguard;
    private int boot;
    private final Runnable expireClips = () -> {
        clipboardState();
        refreshClipboard();
    };
    private final BroadcastReceiver screen = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            // SCREEN_OFF can precede the keyguard transition.
            clipboardState(Intent.ACTION_SCREEN_OFF.equals(intent.getAction()));
            refreshClipboard();
        }
    };

    private KeyboardView keyboard;
    Panels panels;
    private Strips strips;
    private final java.util.Set<Integer> emojiKeys = new java.util.HashSet<>();
    /** Only the current emoji visit owns these effective configuration values. */
    private String emojiToml;
    /** The emoji panel keeps the split keyboard's middle gap at least this wide. */
    private static final int SPLIT_GAP_DP = 96;
    private boolean hiddenKeyboardDirty;
    /**
     * Last status and pending review panel from the core. Rotation and fold
     * recreate the input view; the new strip must show the voice state (a
     * recording in progress) and the review at once, not a blank toolbar.
     */
    JSONObject lastStatus;
    /** Latest core slate, including results delivered before the input view exists. */
    private long candidateStrip;
    private JSONArray lastCandidates = new JSONArray();
    private int lastAutocorrect = -1;
    /** The core's last dictation projection (null: none), for recreated views. */
    JSONObject lastDictation;
    /** Commits the editor took (a clip typed from the panel closes it). */
    private int commits;
    /**
     * Notices cover the suggestion strip's fixed-height row (a tap dismisses
     * them), so they never change the keyboard's height: a lagging IME
     * window resize can neither move the keys under the finger nor push
     * panel buttons off screen. Hold menus likewise overlay the strips.
     */
    private final Runnable hideNotice = () -> {
        if (strips != null) strips.hideNotice();
    };
    /** The current editor, to report it again after a session reset. */
    EditorInfo currentEditor;
    volatile long fieldGeneration;
    private long actionMenuGeneration;
    private record ActionMenu(android.widget.PopupMenu popup, boolean forWord) {}
    private ActionMenu actionMenu;
    private android.window.OnBackInvokedCallback panelBack;
    /** Autofill chips of an older request, field or strip are never shown. */
    private long inlineGeneration;

    private final Editor editor = new Editor();

    int editorKind;
    /** The editor's selection as last reported (onUpdateSelection, or the field's start). */
    int lastSelStart, lastSelEnd;
    private long startViewAt = -1;
    private long drawsAtShow;

    // The IME and Settings share the main thread. Retire active tickets at the
    // consent change, even if the input view is hidden until after a reply.
    private static WeakReference<KeyboardService> running = new WeakReference<>(null);

    static void reloadSettings() {
        KeyboardService service = running.get();
        if (service != null) service.reloadConfig();
    }

    static void clipboardSettingsChanged(Context app, String settings) {
        KeyboardService service = running.get();
        if (service != null) {
            service.clipboardState();
            service.reloadConfig();
        } else new ClipboardFiles(app).applySettings(app, settings);
    }

    static void voiceSettingsChanged(android.content.Context app) {
        KeyboardService service = running.get();
        if (service != null) {
            service.reloadConfig();
            service.dictation.retireRecovery();
        } else VoiceRecoveryFiles.afterDiscard(app, null);
    }

    @Override
    public void onCreate() {
        long t0 = SystemClock.uptimeMillis();
        super.onCreate();
        tactile = new Haptics(this);
        if (NativeCore.protocolVersion() != NativeCore.PROTOCOL_VERSION) {
            throw new IllegalStateException("native library protocol mismatch");
        }
        long tLib = SystemClock.uptimeMillis();
        store = new ConfigStore(this);
        settingsJson = settings(store.read());
        long tCfg = SystemClock.uptimeMillis();
        configVersion = store.version();
        handle = NativeCore.create(settingsJson, false);
        dictionary = new AndroidDictionary(getContentResolver(), main, handle, ready -> {
            if (ready) session("dictionary_ready");
            else session("dictionary_clear");
        }, () -> notice("Couldn't save this word in Android’s personal dictionary"));
        readSettings(settingsJson);
        long tSession = SystemClock.uptimeMillis();
        dictation = new Dictation(this);
        clipboard = getSystemService(ClipboardManager.class);
        keyguard = getSystemService(KeyguardManager.class);
        boot = ClipboardFiles.boot(this);
        clipFiles = new ClipboardFiles(this);
        IntentFilter events = new IntentFilter(Intent.ACTION_SCREEN_OFF);
        events.addAction(Intent.ACTION_SCREEN_ON);
        events.addAction(Intent.ACTION_USER_PRESENT);
        events.addAction(Intent.ACTION_TIME_CHANGED);
        registerReceiver(screen, events);
        clipboardState();
        clipboard.addPrimaryClipChangedListener(clipListener);
        clipFiles.load((pinned, recent) -> main.post(() -> {
            if (handle == 0) return;
            clipboardState();
            // While the service was gone it could have missed a secure lock.
            session("clipboard_saved", "pinned", pinned, "recent", recent, "secure_start", keyguard.isDeviceSecure());
            refreshClipboard();
        }));
        AppData.get(this).ensureLoaded();
        dataset = DatasetRecorder.get(this);
        dataset.attach(handle, this::applyEffects);
        Log.i("HyvelPerf", "startup lib_ms=" + (tLib - t0) + " config_ms=" + (tCfg - tLib) + " session_ms=" + (tSession - tCfg));
        Log.i("HyvelPerf", "startup service_create_ms=" + (SystemClock.uptimeMillis() - t0)
                + " since_process_start_ms=" + (SystemClock.uptimeMillis() - Process.getStartUptimeMillis()));
        running = new WeakReference<>(this);
        Diagnostics.record(DiagnosticLog.Event.SERVICE_CREATED, SystemClock.uptimeMillis() - t0);
    }

    @Override
    public void onDestroy() {
        if (running.get() == this) running.clear();
        retireInputActions();
        if (panels != null) panels.dispose();
        timers.clear();
        clipboard.removePrimaryClipChangedListener(clipListener);
        unregisterReceiver(screen);
        main.removeCallbacks(expireClips);
        session("voice_pause");
        dictation.destroy(); // the journal keeps the captured audio; requests are cancelled
        suggestWorker.shutdownNow();
        dictionary.close();
        swipeWorker.shutdownNow();
        long h = handle;
        dataset.detach(h); // what the session released is stored, nothing after
        handle = 0;
        NativeCore.destroy(h);
        super.onDestroy();
    }

    @Override public long handle() { return handle; }

    /** Contact axes and batched history only while the dataset records here. */
    @Override
    public boolean motionDetail() { return lastStatus != null && lastStatus.optString("dataset").equals("recording"); }

    /** A swipe's path wants batched positions (never contact axes). */
    @Override public boolean swipePath() { return swipeTyping; }

    /** TalkBack: lifting the exploring finger types the key. */
    @Override public boolean liftToType() { return true; }

    @Override
    public View onCreateInputView() {
        dismissActionMenu();
        if (strips != null) retireInputActions();
        long t0 = SystemClock.uptimeMillis();
        if (panels != null) panels.dispose();
        emojiToml = null;
        hiddenKeyboardDirty = false;
        theme = Theme.of(this, themePref, themeCustom);
        strips = new Strips(this, this, theme);
        strips.setCompactToolbar(compactToolbar);
        keyboard = new KeyboardView(this, this, theme);
        keyboard.setDrawPopupSelf(false);
        InputRoot root = new InputRoot(keyboard);
        panels = new Panels(this, this, theme, keyboard);
        int match = ViewGroup.LayoutParams.MATCH_PARENT, wrap = ViewGroup.LayoutParams.WRAP_CONTENT;
        root.addView(strips.toolbarRow, match, dp(Theme.STRIP_DP));
        root.addView(strips.suggestionRow, match, dp(Theme.STRIP_DP));
        root.addView(keyboard, match, wrap);
        root.addView(panels.panelArea, match, wrap);
        root.setBackgroundColor(theme.background);
        if (lastStatus != null) strips.setStatus(lastStatus);
        strips.setCandidates(lastCandidates, lastAutocorrect, candidateStrip);
        strips.setDictation(lastDictation);
        if (lastDictation != null) {
            panels.dictation(lastDictation);
            // Local transcript edits update the core without a projection, so
            // the cached one may predate them: ask the core to resend it.
            if (handle != 0) session("voice_show");
        }
        dictation.feedback();
        Log.i("HyvelPerf", "startup create_input_view_ms=" + (SystemClock.uptimeMillis() - t0));
        return root;
    }

    /** Keep the app visible in landscape; the extract UI adds nothing here. */
    @Override public boolean onEvaluateFullscreenMode() { return false; }

    // ---- editor lifecycle ------------------------------------------------

    @Override
    public void onStartInput(EditorInfo info, boolean restarting) {
        super.onStartInput(info, restarting);
        clipboardState();
        // Field-bound panels close; the dictation surface follows the core's draft.
        if (panels != null) panels.fieldChanged();
        emojiKeys.clear();
        retireInputActions();
        boolean reused = restarting && info == currentEditor;
        currentEditor = info;
        reportEditor(info, restarting, reused);
        dictation.restore();
    }

    private void reportEditor(EditorInfo info, boolean restarting, boolean current) {
        if (info == null) return;
        int kind = EditorPolicy.kind(info);
        boolean multiline = (info.inputType & InputType.TYPE_TEXT_FLAG_MULTI_LINE) != 0;
        boolean enterAction = EditorPolicy.enterAction(info) != null;
        boolean privateMode = EditorPolicy.privateMode(info);
        boolean search = EditorPolicy.search(info);
        editorKind = kind;
        EditorObservation now;
        if (current) {
            // Android can replay the original EditorInfo on a fold. The app
            // still owns a composing span that the new session won't know.
            InputConnection ic = getCurrentInputConnection();
            if (ic != null) ic.finishComposingText();
            now = EditorObservation.current(textEditor(), textEditor() ? readSurrounding() : null,
                    lastSelStart, lastSelEnd);
        } else {
            // Never mirror password text; raw editors have no text model.
            boolean read = textEditor() && info.initialSelStart >= 0;
            CharSequence b = read ? info.getInitialTextBeforeCursor(CONTEXT_CHARS, 0) : null;
            CharSequence a = read ? info.getInitialTextAfterCursor(CONTEXT_CHARS, 0) : null;
            now = new EditorObservation(info.initialSelStart, info.initialSelEnd,
                    b == null ? null : b.toString(), a == null ? null : a.toString());
        }
        String before = textEditor() ? now.before : null, after = textEditor() ? now.after : null;
        lastSelStart = now.selStart;
        lastSelEnd = now.selEnd;
        Log.i(TAG, "startInput kind=" + kind + " multiline=" + multiline + " enterAction=" + enterAction
                + " private=" + privateMode + " restarting=" + restarting + (current ? " (current editor)" : ""));
        Diagnostics.record(DiagnosticLog.Event.EDITOR_STARTED, kind, privateMode ? 1 : 0, restarting ? 1 : 0);
        Diagnostics.record(DiagnosticLog.Event.EDITOR_FLAGS, info.inputType, info.imeOptions,
                kind, privateMode ? 1 : 0);
        session("start_input", "kind", kind, "multiline", multiline, "enter_action", enterAction,
                "custom_action", EditorPolicy.customAction(info),
                "private", (info.imeOptions & EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) != 0,
                "search", search, "sel_start", lastSelStart, "sel_end", lastSelEnd,
                "before", before, "after", after, "restarting", restarting);
    }

    @Override
    public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        clipboardState();
        if (strips != null) strips.setPasswordManager(editorKind == 1 ? passwordManagerLabel() : null);
        syncPanelBack(panelOpen());
        startViewAt = SystemClock.uptimeMillis();
        if (keyboard != null) keyboard.resetAccessibilityContext();
        if (store.version() != configVersion) reloadConfig();
        dictionary.onShow();
        drawsAtShow = KeyboardView.drawCount;
        Diagnostics.record(DiagnosticLog.Event.VIEW_SHOWN);
        if (keyboard != null) {
            keyboard.refreshSnapshot();
            keyboard.getViewTreeObserver().addOnDrawListener(new android.view.ViewTreeObserver.OnDrawListener() {
                @Override
                public void onDraw() {
                    if (startViewAt >= 0) {
                        Log.i("HyvelPerf", "startup start_view_to_first_draw_ms=" + (SystemClock.uptimeMillis() - startViewAt));
                        startViewAt = -1;
                    }
                    main.post(() -> keyboard.getViewTreeObserver().removeOnDrawListener(this));
                }
            });
        }
    }

    @Override
    public void onFinishInputView(boolean finishingInput) {
        session("voice_pause");
        retireInputActions();
        session("cancel_all");
        if (keyboard != null) keyboard.resetAccessibilityContext();
        if (panels != null) panels.fieldChanged();
        Log.i("HyvelPerf", "frames_while_shown=" + (KeyboardView.drawCount - drawsAtShow));
        Perf.dump();
        Diagnostics.record(DiagnosticLog.Event.VIEW_HIDDEN, KeyboardView.drawCount - drawsAtShow);
        Diagnostics.checkpoint(this);
        super.onFinishInputView(finishingInput);
    }

    @Override
    public void onFinishInput() {
        if (panels != null) panels.fieldChanged();
        // Ordinary finalization: a composing word is committed (with the
        // configured suffix) while the old connection is still usable.
        session("finish_input");
        dataset.flush();
        currentEditor = null;
        retireInputActions();
        super.onFinishInput();
    }

    @Override
    public void onWindowShown() {
        clipboardState();
        refreshClipboard();
        super.onWindowShown();
    }

    @Override
    public void onWindowHidden() {
        retireInputActions();
        if (panels != null) panels.fieldChanged();
        session("window_hidden");
        if (keyboard != null) keyboard.resetAccessibilityContext();
        dataset.flush();
        super.onWindowHidden();
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        // Rotation, fold/unfold and multi-window resizes arrive here; any
        // held keys are cancelled by the resulting setBounds.
        Log.i(TAG, "configuration changed " + newConfig.screenWidthDp + "x" + newConfig.screenHeightDp + "dp");
        super.onConfigurationChanged(newConfig);
    }

    /**
     * No IPC here: the core compares the observation with what it expects
     * from its own edits and asks for context (read_context) only after an
     * external change.
     */
    @Override
    public void onUpdateSelection(int oldSelStart, int oldSelEnd, int newSelStart, int newSelEnd,
            int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart, candidatesEnd);
        lastSelStart = newSelStart;
        lastSelEnd = newSelEnd;
        session("update_selection", "sel_start", newSelStart, "sel_end", newSelEnd,
                "cand_start", candidatesStart, "cand_end", candidatesEnd);
    }

    /** Not a password or raw editor: its text may be read and mirrored. */
    private boolean textEditor() { return editorKind != 1 && editorKind != 2; }

    @Override
    public void readContext() {
        if (!textEditor()) return;
        EditorObservation o = readSurrounding();
        if (o == null) return;
        session("provide_context", "sel_start", o.selStart, "sel_end", o.selEnd, "before", o.before, "after", o.after);
    }

    /** The editor's text around the selection now, or null (no connection, unusable read). */
    private EditorObservation readSurrounding() {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null) return null;
        long t0 = SystemClock.elapsedRealtimeNanos();
        SurroundingText st = ic.getSurroundingText(CONTEXT_CHARS, CONTEXT_CHARS, 0);
        Perf.contextRead.add((SystemClock.elapsedRealtimeNanos() - t0) / 1000);
        if (st == null) return null;
        return EditorObservation.fromSurrounding(st.getText(), st.getOffset(), st.getSelectionStart(),
                st.getSelectionEnd());
    }

    private void reloadConfig() {
        // Retire local search and displayed clipboard history before reloading.
        if (panels != null) panels.fieldChanged();
        configVersion = store.version();
        settingsJson = settings(store.read());
        readSettings(settingsJson);
        session("set_config", "settings", settingsJson);
        if (keyboard != null) keyboard.requestLayout();
        Log.i(TAG, "settings reloaded");
    }

    /** The stored settings with every default filled in (the defaults when they cannot be read). */
    private static String settings(String stored) {
        JSONObject r = NativeCore.ask("settings", "settings", stored);
        if (!r.optBoolean("ok")) r = NativeCore.ask("settings", "settings", "{}");
        return r.optString("settings", "{}");
    }

    private void readSettings(String json) {
        try {
            JSONObject s = new JSONObject(json);
            swipeTyping = s.optBoolean("swipe", true);
            boolean compact = s.optBoolean("compact_toolbar");
            if (compactToolbar != compact) {
                compactToolbar = compact;
                if (strips != null) {
                    dismissActionMenu();
                    strips.setCompactToolbar(compact);
                    keyboard.overlayChanged();
                    keyboard.requestApplyInsets();
                }
            }
            dictionary.configure(s.optBoolean("android_dictionary", true),
                    s.optBoolean("learn_words") && s.optBoolean("share_dictionary"));
            JSONObject voice = s.optJSONObject("voice");
            voiceEnabled = voice != null && voice.optBoolean("enabled");
            localModel = voiceEnabled ? SpeechModel.find(voice.optString("engine")) : null;
            setThemePref(s.optString("theme", "auto"), s.optJSONObject("theme_custom"));
        } catch (JSONException e) {
            Log.w(TAG, "settings", e);
        }
    }

    private void setThemePref(String pref, JSONObject custom) {
        if (pref.equals(themePref) && String.valueOf(custom).equals(String.valueOf(themeCustom))) return;
        themePref = pref;
        themeCustom = custom;
        if (keyboard == null) return;
        theme = Theme.of(this, pref, custom);
        keyboard.setTheme(theme);
        strips.applyTheme(theme);
        panels.applyTheme(theme);
        if (keyboard.getParent() instanceof View root) root.setBackgroundColor(theme.background);
    }

    // ---- effects -----------------------------------------------------------

    @Override
    public void applyEffects(String json) {
        if (handle == 0) return;
        EffectDispatcher.apply(json, this);
        dictation.checkpoint();
    }

    // ---- EffectDispatcher.Target ---------------------------------------------

    @Override
    public EffectDispatcher.Editor editor() {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null) return null;
        editor.ic = ic;
        return editor;
    }

    @Override
    public void redraw(boolean layout) {
        if (keyboard == null) return;
        if (panels != null && panels.fieldPanel()) {
            // Opening a panel and inserting from it can both request key
            // redraws. Take one fresh snapshot on return to the keys.
            hiddenKeyboardDirty = true;
            return;
        }
        if (layout) keyboard.refreshSnapshot();
        else keyboard.refreshPressed();
    }

    @Override public void scheduleTimer(long token, long delayMs) { timers.schedule(token, delayMs); }

    @Override public void cancelTimer(long token) { timers.cancel(token); }

    @Override
    public void candidates(JSONArray items, int autocorrect, long strip) {
        if (candidateStrip != strip) {
            // A fresh prediction retires pending and visible word actions.
            // The globe is anchored to the toolbar, independent of the strip.
            if (actionMenu == null || actionMenu.forWord()) dismissActionMenu();
            if (panels != null && panels.panel().equals("conversions")) panels.show("none", null);
        }
        candidateStrip = strip;
        lastCandidates = items;
        lastAutocorrect = autocorrect;
        if (strips != null) strips.setCandidates(items, autocorrect, strip);
    }

    void expandConversions(long shownStrip) {
        if (panels != null && !panelOpen() && candidateStrip == shownStrip && ConversionPanel.hasChoices(lastCandidates)) {
            // The hidden keyboard won't receive the release of a held key.
            session("cancel_all");
            panels.show("conversions", null);
        }
    }

    ConversionPanel conversionPanel(Theme theme) {
        return new ConversionPanel(this, theme, lastCandidates, candidateStrip);
    }

    @Override public void persistVocab() { AppData.get(this).persistVocab(); }
    @Override public void shareWord(String word, String language) { dictionary.share(word, language); }

    @Override
    public void openSettings(String page) {
        startActivity(new Intent(this, SettingsActivity.class).putExtra("page", page)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }

    @Override
    public void switchIme() {
        if (!switchToNextInputMethod(false)) {
            getSystemService(android.view.inputmethod.InputMethodManager.class).showInputMethodPicker();
        }
    }

    @Override public void showPanel(String panel, JSONObject effect) { if (panels != null) panels.show(panel, effect); }

    @Override
    public void dictation(JSONObject view) {
        // The draft must survive recreated views (rotation, fold, restart).
        lastDictation = view;
        if (strips != null) strips.setDictation(view);
        if (panels != null) panels.dictation(view);
    }

    @Override
    public void status(JSONObject status) {
        boolean privacyChanged = lastStatus != null
                && lastStatus.optBoolean("private", true) != status.optBoolean("private", true);
        if (privacyChanged) dismissActionMenu();
        lastStatus = status;
        if (privacyChanged && panels != null) panels.fieldChanged();
        if (strips != null) strips.setStatus(status);
    }

    @Override
    public void voice(String op, JSONObject effect, boolean applied) {
        try {
            dictation.effect(op, effect, applied);
        } catch (JSONException e) {
            malformed(effect.toString(), e);
        }
    }

    /**
     * The core replaced the session after an internal error: nothing the
     * old session started may continue. Timers, voice work and strips are
     * dropped; bounds and the current editor are reported to the new one.
     */
    @Override
    public void sessionReset() {
        Diagnostics.record(DiagnosticLog.Event.SESSION_RESET);
        retireInputActions();
        Log.w(TAG, "session reset after an internal error");
        timers.clear();
        dictation.reset();
        dictation(null);
        lastStatus = null;
        candidates(new JSONArray(), -1, 0);
        if (panels != null) panels.show("none", null);
        main.post(() -> {
            if (handle == 0) return;
            if (keyboard != null) keyboard.overlayChanged();
            if (currentEditor != null) reportEditor(currentEditor, false, true);
        });
    }

    @Override
    public void guardedEditRejected() {
        Diagnostics.record(DiagnosticLog.Event.GUARDED_EDIT_REJECTED);
        session("guarded_edit_rejected");
    }

    @Override
    public void droppedEdit(String op) {
        Diagnostics.record(DiagnosticLog.Event.EDIT_DROPPED);
        Log.w(TAG, "no input connection; dropped " + op);
    }

    @Override public void unknown(String op) { Log.w(TAG, "unknown effect " + op); }

    @Override
    public void malformed(String json, Exception e) {
        Diagnostics.record(DiagnosticLog.Event.MALFORMED_EFFECT);
        Log.e(TAG, "bad effects"); // A JSON exception can include clipboard text.
    }

    /** The current InputConnection as the dispatcher's editor. */
    private final class Editor implements EffectDispatcher.Editor {
        InputConnection ic;
        long field;
        boolean submit;

        @Override public void begin() {
            field = fieldGeneration;
            submit = false;
            ic.beginBatchEdit();
        }
        @Override public void end() {
            // Some editors apply finishComposingText only at the end of the batch.
            InputConnection target = ic;
            long owner = field;
            Integer action = submit && owner == fieldGeneration ? EditorPolicy.enterAction(currentEditor) : null;
            target.endBatchEdit();
            if (action != null && owner == fieldGeneration && target == getCurrentInputConnection())
                target.performEditorAction(action);
        }

        @Override
        public boolean replaceBefore(String expect, String text) {
            // One bounded read, only for destructive edits the mirror
            // cannot prove (undo, redo, correction revert).
            CharSequence cur = ic.getTextBeforeCursor(expect.length(), 0);
            CharSequence sel = ic.getSelectedText(0);
            if (cur == null || !cur.toString().equals(expect) || (sel != null && sel.length() > 0)) return false;
            ic.deleteSurroundingText(expect.length(), 0);
            if (!text.isEmpty()) ic.commitText(text, 1);
            return true;
        }

        @Override public boolean commit(String text) {
            // False: the connection is no longer valid and nothing was committed.
            boolean accepted = ic.commitText(text, 1);
            if (accepted) commits++;
            return accepted;
        }
        @Override public void setComposing(String text) { ic.setComposingText(text, 1); }
        @Override public boolean resumeComposing(int start, int end, String expect) {
            SurroundingText st = ic.getSurroundingText(expect.length(), 0, 0);
            if (st == null || st.getOffset() < 0 || st.getSelectionStart() != st.getSelectionEnd()
                    || st.getOffset() + st.getSelectionEnd() != end || end - start != expect.length()
                    || st.getSelectionStart() < expect.length()) return false;
            CharSequence before = st.getText().subSequence(st.getSelectionStart() - expect.length(), st.getSelectionStart());
            if (!expect.contentEquals(before)) return false;
            return ic.setComposingRegion(start, end);
        }
        @Override public void finishComposing() { ic.finishComposingText(); }
        @Override public void deleteBefore(int utf16) { ic.deleteSurroundingText(utf16, 0); }
        @Override public void setSelection(int start, int end) { ic.setSelection(start, end); }
        @Override public void key(String key, int bits) {
            int code = EffectDispatcher.keyCode(key);
            if (code == KeyEvent.KEYCODE_UNKNOWN) {
                Log.w(TAG, "unknown key " + key);
                return;
            }
            int meta = 0;
            if ((bits & 1) != 0) meta |= KeyEvent.META_SHIFT_ON | KeyEvent.META_SHIFT_LEFT_ON;
            if ((bits & 2) != 0) meta |= KeyEvent.META_CTRL_ON | KeyEvent.META_CTRL_LEFT_ON;
            if ((bits & 4) != 0) meta |= KeyEvent.META_ALT_ON | KeyEvent.META_ALT_LEFT_ON;
            sendKey(ic, code, meta);
        }
        @Override public void context(String action) {
            ic.performContextMenuAction(switch (action) {
                case "select_all" -> android.R.id.selectAll;
                case "cut" -> android.R.id.cut;
                case "copy" -> android.R.id.copy;
                default -> android.R.id.paste;
            });
        }

        @Override public void editorAction() { submit = true; }
    }

    /** A soft key's down and up; true when the editor took both. */
    private static boolean sendKey(InputConnection ic, int code, int meta) {
        long now = SystemClock.uptimeMillis();
        int flags = KeyEvent.FLAG_SOFT_KEYBOARD | KeyEvent.FLAG_KEEP_TOUCH_MODE;
        boolean down = ic.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0, meta, -1, 0, flags));
        return ic.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_UP, code, 0, meta, -1, 0, flags)) && down;
    }

    @Override
    public void haptic(String kind, int strength, String style, boolean sound) {
        if (handle != 0) tactile.play(keyboard, kind, strength, style, sound);
    }

    // ---- suggestions -------------------------------------------------------

    /** Latest request only; the core ignores stale results anyway. */
    @Override
    public void suggest(long request) {
        latestSuggest.set(request);
        suggestWorker.execute(() -> {
            if (latestSuggest.get() != request) return;
            long t0 = SystemClock.elapsedRealtimeNanos();
            boolean ready = NativeCore.compute(handle, false, request);
            Perf.suggest.add((SystemClock.elapsedRealtimeNanos() - t0) / 1000);
            if (ready) main.post(() -> session("ready", "swipe", false, "request", request));
        });
    }

    // ---- swipe typing --------------------------------------------------------

    /** Latest request only; live previews superseded by newer ones are skipped. */
    @Override
    public void swipe(long request) {
        latestSwipe.set(request);
        long h = handle;
        swipeWorker.execute(() -> {
            if (latestSwipe.get() != request || h != handle) return;
            boolean ready = NativeCore.compute(h, true, request);
            if (ready) main.post(() -> {
                if (h == handle) session("ready", "swipe", true, "request", request);
            });
        });
    }

    @Override
    public void swipeTrail(boolean active, String preview) {
        if (keyboard != null) keyboard.setSwipeTrail(active, preview);
    }

    // ---- paste, clipboard, autofill, password manager -----------------------------

    private boolean addressActive(long field, InputConnection ic) {
        return field == fieldGeneration && ic != null && ic == getCurrentInputConnection()
                && currentEditor != null && editorKind == 7 && !EditorPolicy.privateMode(currentEditor)
                && !privateContext() && isInputViewShown();
    }

    /** Read the live URL field only on tap. Recheck ownership after editor IPC. */
    void copyAddress() {
        long field = fieldGeneration;
        InputConnection ic = getCurrentInputConnection();
        if (!addressActive(field, ic)) return;
        CharSequence text = readAddress(field, ic);
        if (!addressActive(field, ic)) return;
        String url = LinkActivity.link(text, false).optString("clean");
        if (url.isEmpty()) notice("Can’t read this address. Use Share → Clean link.");
        else LinkActivity.copy(this, url);
    }

    private CharSequence readAddress(long field, InputConnection ic) {
        SurroundingText st = ic.getSurroundingText(LinkActivity.LIMIT + 1, LinkActivity.LIMIT + 1, 0);
        if (st != null && st.getText().length() > 0) {
            return EditorObservation.address(st.getText(), st.getOffset(), st.getSelectionStart(),
                    st.getSelectionEnd(), lastSelStart, lastSelEnd);
        }
        // A browser without surrounding text can still confirm a Select All.
        int end = Math.max(lastSelStart, lastSelEnd);
        if (Math.min(lastSelStart, lastSelEnd) != 0 || end <= 0 || end > LinkActivity.LIMIT
                || !addressActive(field, ic)) return null;
        CharSequence selected = ic.getSelectedText(0);
        if (selected == null || selected.length() != end || !addressActive(field, ic)) return null;
        CharSequence after = ic.getTextAfterCursor(1, 0);
        return after != null && after.length() == 0 ? selected : null;
    }

    /**
     * Paste into a raw editor, which has no paste of its own (the core gives
     * every other editor `context` paste): Termux's terminal gets its
     * Ctrl+Alt+V shortcut (emulator paste, bracketed-paste aware), another
     * raw editor the clip as text, as its typing arrives.
     */
    @Override
    public void paste() {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null || currentEditor == null) return;
        if ("com.termux".equals(currentEditor.packageName)) {
            sendKey(ic, KeyEvent.KEYCODE_V, KeyEvent.META_CTRL_ON | KeyEvent.META_CTRL_LEFT_ON
                    | KeyEvent.META_ALT_ON | KeyEvent.META_ALT_LEFT_ON);
            return;
        }
        try {
            ClipData clip = clipboard.getPrimaryClip();
            CharSequence text = clip == null || clip.getItemCount() == 0 ? null : clip.getItemAt(0).coerceToText(this);
            if (text == null || text.length() == 0) notice("The clipboard is empty.");
            else applyEffects(NativeCore.call(handle, "insert_text", "text", text.toString(), "origin", "clipboard"));
        } catch (SecurityException denied) {
            notice("Paste unavailable: clipboard access was denied.");
        }
    }

    private static boolean flagged(ClipDescription d, String key) {
        return d != null && d.getExtras() != null && d.getExtras().getBoolean(key);
    }

    private void clipboardState() { clipboardState(false); }

    private void clipboardState(boolean screenOff) {
        boolean locked = keyguard.isDeviceSecure() && (screenOff || keyguard.isDeviceLocked() || keyguard.isKeyguardLocked());
        session("clipboard_state", "wall", System.currentTimeMillis(), "boot", boot, "locked", locked);
    }

    private boolean readable(ClipDescription d, boolean share) {
        return d != null && d.hasMimeType("text/*") && NativeCore.ask("clipboard_readable", "handle", handle,
                "sensitive", flagged(d, SENSITIVE_COPY), "own", flagged(d, OWN_COPY), "share", share).optBoolean("read");
    }

    /** Inspect both descriptions in case a copy changes between binder calls. */
    private ClipData clipboardData(boolean share) {
        if (!readable(clipboard.getPrimaryClipDescription(), share)) return null;
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0 || !readable(clip.getDescription(), share)) return null;
        return share && clip.getItemCount() != 1 ? null : clip;
    }

    private static String clipboardText(ClipData clip) {
        if (clip == null) return "";
        CharSequence text = clip.getItemAt(0).getText(); // Never coerce a content URI.
        return text != null && text.length() <= LinkActivity.LIMIT ? text.toString() : "";
    }

    private void onClipChanged() {
        if (handle == 0) return;
        clipboardState();
        ClipData clip = null;
        try { clip = clipboardData(false); }
        catch (SecurityException denied) { /* Retire the previous offer too. */ }
        ClipDescription d = clip == null ? null : clip.getDescription();
        session("clipboard_changed", "text", clipboardText(clip),
                "sensitive", flagged(d, SENSITIVE_COPY), "own", flagged(d, OWN_COPY));
        if (clip != null) refreshClipboard();
    }

    /** Hold Paste or choose the explicit action in the clipboard panel. */
    boolean pasteShareLink() {
        shareClipboard(false);
        return true;
    }

    void shareClipboard(boolean options) {
        long field = fieldGeneration;
        if (currentEditor == null || privateContext() || !isInputViewShown()) return;
        try {
            clipboardState();
            String text = clipboardText(clipboardData(true));
            if (field == fieldGeneration && !privateContext() && isInputViewShown()) {
                int before = commits;
                session("clipboard_share", "text", text, "options", options);
                if (commits != before && panels != null && panels.panel().equals("clipboard")) panels.show("none", null);
            }
        } catch (SecurityException denied) { notice("Clipboard unavailable."); }
    }

    @Override public void previewLink(String url) {
        if (currentEditor == null || privateContext() || !isInputViewShown()) return;
        // Keep the preview in its own transient task, away from Settings and Recents.
        startActivity(LinkActivity.preview(this, url)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_MULTIPLE_TASK
                        | Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS | Intent.FLAG_ACTIVITY_NO_HISTORY));
    }

    void refreshClipboard() {
        if (panels != null && panels.panel().equals("clipboard")) session("clipboard_refresh");
    }

    @Override public void saveClips(String pinned) { clipFiles.pins(pinned); }

    @Override public void recentClips(String recent, long expireMs) {
        if (recent != null) clipFiles.recents(recent);
        main.removeCallbacks(expireClips);
        if (expireMs >= 0) main.postDelayed(expireClips, expireMs);
    }

    void editClip(long id, String action) {
        clipboardState();
        if (action.equals("clear")) session("clipboard_clear");
        else session("clipboard_edit", "id", id, "action", action);
    }

    /**
     * Android's inline autofill (a password manager's logins as chips in
     * the suggestion row): the provider draws and fills them, Hyvel only
     * lays them out and never reads one. hex's sizes (`InlineAutofill.kt`,
     * MIT): 30 dp tall, 56–240 dp wide, at most six. No request while the
     * dictation row covers the strip: Android then shows its own autofill UI.
     */
    @Override
    public android.view.inputmethod.InlineSuggestionsRequest onCreateInlineSuggestionsRequest(android.os.Bundle uiExtras) {
        if (currentEditor == null || lastDictation != null || !androidx.autofill.inline.UiVersions.getVersions(uiExtras)
                .contains(androidx.autofill.inline.UiVersions.INLINE_UI_VERSION_1)) return null;
        clearInline();
        Theme colors = theme != null ? theme : Theme.of(this, themePref, themeCustom);
        // The key colour behind the strip's text: a provider's default white
        // pill under a dark theme's light text is unreadable (hex #2888).
        android.graphics.drawable.Icon background = android.graphics.drawable.Icon
                .createWithResource(this, R.drawable.inline_chip).setTint(colors.chip);
        androidx.autofill.inline.common.ViewStyle chip = inlineChipStyle(background, dp(12));
        androidx.autofill.inline.v1.InlineSuggestionUi.Style style = androidx.autofill.inline.v1.InlineSuggestionUi
                .newStyleBuilder().setChipStyle(chip).setSingleIconChipStyle(chip)
                .setTitleStyle(new androidx.autofill.inline.common.TextViewStyle.Builder()
                        .setTextColor(colors.stripText).setTextSize(android.util.TypedValue.COMPLEX_UNIT_DIP, 14).build())
                .setSubtitleStyle(new androidx.autofill.inline.common.TextViewStyle.Builder()
                        .setTextColor(colors.stripSecondary).setTextSize(android.util.TypedValue.COMPLEX_UNIT_DIP, 12).build())
                .build();
        android.os.Bundle styles = androidx.autofill.inline.UiVersions.newStylesBuilder().addStyle(style).build();
        int height = Math.min(dp(30), dp(Theme.STRIP_DP));
        android.widget.inline.InlinePresentationSpec spec = new android.widget.inline.InlinePresentationSpec.Builder(
                new android.util.Size(dp(56), height), new android.util.Size(dp(240), height)).setStyle(styles).build();
        return new android.view.inputmethod.InlineSuggestionsRequest.Builder(List.of(spec))
                .setMaxSuggestionCount(6).build();
    }

    // The public ViewStyle.Builder inherits an annotated library-only base in
    // Autofill 1.3.0, although Android's IME sample explicitly documents these
    // setters: developer.android.com/reference/androidx/autofill/inline/v1/InlineSuggestionUi
    // Keep this exception confined to the documented style construction.
    @android.annotation.SuppressLint("RestrictedApi")
    private static androidx.autofill.inline.common.ViewStyle inlineChipStyle(
            android.graphics.drawable.Icon background, int padding) {
        return new androidx.autofill.inline.common.ViewStyle.Builder()
                .setBackground(background).setPadding(padding, 0, padding, 0).build();
    }

    /**
     * The provider's answer replaces the row at once; each chip appears as
     * its inflation lands. Pinned chips sit at the row's end (Android does
     * not let them scroll), the rest scroll, each in Android's order.
     */
    @Override
    public boolean onInlineSuggestionsResponse(android.view.inputmethod.InlineSuggestionsResponse response) {
        // Android sends the response for the current field; a newer field or strip retires it (generation).
        if (strips == null) return false;
        List<android.view.inputmethod.InlineSuggestion> all = response.getInlineSuggestions();
        List<android.view.inputmethod.InlineSuggestion> provided = all.subList(0, Math.min(6, all.size()));
        clearInline();
        long generation = inlineGeneration;
        Strips target = strips;
        View[] views = new View[provided.size()];
        for (int i = 0; i < views.length; i++) {
            int index = i;
            try {
                provided.get(i).inflate(this, new android.util.Size(ViewGroup.LayoutParams.WRAP_CONTENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT), getMainExecutor(), view -> {
                    if (view == null || generation != inlineGeneration || target != strips) return;
                    views[index] = view;
                    List<View> scrolling = new ArrayList<>(), pinned = new ArrayList<>();
                    for (int j = 0; j < views.length; j++) {
                        if (views[j] != null) (provided.get(j).getInfo().isPinned() ? pinned : scrolling).add(views[j]);
                    }
                    target.setInlineViews(scrolling, pinned);
                });
            } catch (IllegalArgumentException | IllegalStateException unavailable) {
                // A provider presentation can fail on its own; never logged.
            }
        }
        return !provided.isEmpty();
    }

    private void clearInline() {
        inlineGeneration++;
        if (strips != null) strips.setInlineViews(List.of(), List.of());
    }

    /**
     * What a password field's button opens: the app behind Android's
     * autofill service, else 1Password, else Android 15+'s Passwords,
     * passkeys & accounts, where the autofill service is chosen.
     */
    private Intent passwordManagerIntent() {
        String service = null;
        try {
            android.content.ComponentName chosen = getSystemService(android.view.autofill.AutofillManager.class)
                    .getAutofillServiceComponentName();
            service = chosen == null ? null : chosen.getPackageName();
        } catch (RuntimeException unavailable) {
            // No autofill service, or Android did not answer.
        }
        String pkg = PasswordManager.choose(service, p -> getPackageManager().getLaunchIntentForPackage(p) != null);
        return pkg != null ? getPackageManager().getLaunchIntentForPackage(pkg)
                : new Intent(android.os.Build.VERSION.SDK_INT >= 35 ? android.provider.Settings.ACTION_CREDENTIAL_PROVIDER
                        : android.provider.Settings.ACTION_SETTINGS);
    }

    private String passwordManagerLabel() {
        Intent launch = passwordManagerIntent();
        return launch == null || launch.getPackage() == null ? "Set up autofill"
                : launch.resolveActivityInfo(getPackageManager(), 0).loadLabel(getPackageManager()).toString();
    }

    void openPasswordManager() {
        try {
            startActivity(passwordManagerIntent().addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (RuntimeException unavailable) {
            notice("Android could not open the password manager.");
        }
    }

    // ---- panels -------------------------------------------------------------

    private boolean panelOpen() { return panels != null && !panels.panel().equals("none"); }

    boolean gifTarget(GifPanel owner, long field, InputConnection connection) {
        return fieldGeneration == field && panels != null && panels.owns(owner)
                && currentEditor != null && editorKind == 0 && !EditorPolicy.privateMode(currentEditor)
                && !privateContext() && connection != null && connection == getCurrentInputConnection()
                && isInputViewShown();
    }

    boolean insertGifLink(String url) {
        int before = commits;
        session("insert_text", "origin", "gif", "text", url);
        return commits != before;
    }

    public boolean privateContext() { return lastStatus == null || lastStatus.optBoolean("private", true); }

    /** Local search and dictation drafts share the field's layout and language. */
    public String emojiSearchConfig() {
        if (emojiToml != null) return emojiToml;
        try {
            JSONObject s = new JSONObject(settingsJson);
            if (lastStatus != null) s.put("language", lastStatus.optString("language", "auto"));
            emojiToml = s.toString();
        } catch (JSONException e) {
            emojiToml = settingsJson;
        }
        return emojiToml;
    }

    public void panelChanged() {
        dismissActionMenu();
        syncPanelBack(panelOpen());
        if (strips == null || panels == null) return;
        boolean hidden = panels.fieldPanel();
        if (keyboard != null) {
            keyboard.setTouchable(!hidden);
            if (hidden) keyboard.resetAccessibilityContext();
        }
        if (!panels.panel().equals("emoji") && !panels.panel().equals("gif")) emojiToml = null;
        if (!hidden && hiddenKeyboardDirty && keyboard != null) {
            hiddenKeyboardDirty = false;
            keyboard.refreshSnapshot();
        }
        strips.setPanelMode(hidden);
        strips.setVoiceMode(panels.voiceSurface());
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (strips != null) strips.closeTools(true);
        if (panelOpen()) {
            boolean back = keyCode == KeyEvent.KEYCODE_BACK;
            if (back && !panels.back()) toolbar("close-panel");
            if (back || panels.key(event)) {
                emojiKeys.add(keyCode);
                return true;
            }
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        return emojiKeys.remove(keyCode) || super.onKeyUp(keyCode, event);
    }

    @Override public void onKeyInput() { strips.closeTools(true); }

    @Override public int overlayAbove() { return dp(Theme.STRIP_DP) * (compactToolbar ? 1 : 2); }

    public void toolbar(String action) {
        dismissActionMenu();
        if (action.equals("voice") && !dictation.mayStart()) return;
        if (action.equals("close-panel")) {
            // Leaving the dictation surface keeps its draft (pausing capture).
            if (panels.voiceSurface()) session("voice_close");
            if (!panels.panel().equals("none")) panels.show("none", null);
            return;
        }
        // A toolbar mode/voice/clipboard action returns ownership to the normal
        // keyboard; no old local query survives a language or layout switch.
        if (panels != null && (panels.panel().equals("gif")
                || panels.panel().equals("emoji") && !action.equals("backspace"))) panels.show("none", null);
        if (action.equals("clipboard") || action.equals("recent-dictations")) {
            clipboardState();
            long start = SystemClock.elapsedRealtimeNanos();
            session("toolbar", "action", "clipboard");
            if (panels != null) panels.clipboardOpened(start, action.equals("recent-dictations"));
        } else {
            if (action.equals("paste")) clipboardState();
            session("toolbar", "action", action);
        }
    }

    boolean languageMenu() {
        dismissActionMenu();
        if (handle == 0 || lastStatus == null || strips == null) return false;
        if (store.version() != configVersion) reloadConfig();
        session("cancel_all");
        // A settings change can rebuild the toolbar, including the pressed button.
        View anchor = strips.languageAnchor();
        if (anchor == null || !anchor.isAttachedToWindow()) return true;
        final long owner = handle, field = fieldGeneration, request = actionMenuGeneration, version = configVersion;
        String selected = lastStatus.optString("language");
        BooleanSupplier current = () -> owner == handle && field == fieldGeneration && request == actionMenuGeneration
                && version == configVersion && version == store.version() && anchor.isAttachedToWindow();
        String[] modes = TypingLanguage.selection(settingsJson).modes();
        android.widget.PopupMenu menu = actionMenu(anchor, false);
        for (int i = 0; i < modes.length; i += 2) {
            String code = modes[i];
            entry(menu, modes[i + 1], current, () -> toolbar("language:" + code))
                    .setChecked(code.equals(selected));
        }
        menu.getMenu().setGroupCheckable(android.view.Menu.NONE, true, true);
        entry(menu, "Manage languages", current, () -> openSettings("languages"));
        menu.show();
        return true;
    }

    void wordMenu(View anchor, int index, long strip) {
        dismissActionMenu();
        if (privateContext() || handle == 0) {
            notice("Word actions are unavailable in private fields.");
            return;
        }
        final long owner = handle, field = fieldGeneration, request = actionMenuGeneration;
        AppData.get(this).io.execute(() -> {
            JSONObject state = NativeCore.ask("word_state", "handle", owner, "index", index, "strip", strip);
            main.post(() -> {
                if (owner != handle || field != fieldGeneration || request != actionMenuGeneration || strip != candidateStrip
                        || privateContext() || !anchor.isAttachedToWindow()) return;
                showWordMenu(anchor, index, strip, state);
            });
        });
    }

    private void showWordMenu(View anchor, int index, long strip, JSONObject json) {
        dismissActionMenu();
        WordActions state;
        try {
            state = new WordActions(json);
        } catch (JSONException ignored) {
            notice("Word actions are unavailable.");
            return;
        }
        String word = state.word;
        if (word.isEmpty()) return;
        android.widget.PopupMenu menu = actionMenu(anchor, true);
        menu.getMenu().add("“" + word + "”").setEnabled(false);
        final long owner = handle, field = fieldGeneration;
        BooleanSupplier current = () -> owner == handle && field == fieldGeneration && strip == candidateStrip
                && !privateContext();
        for (WordActions.Action action : state.actions()) {
            entry(menu, action.label(), current, () -> AppData.get(this).io.execute(() -> {
                if (field != fieldGeneration) return;
                String effects = NativeCore.call(owner, "word_action", "index", index, "strip", strip,
                        "word", word, "action", action.op());
                // Persistence is not lost if the field changes before the UI callback.
                AppData.get(this).persistVocab();
                main.post(() -> {
                    if (current.getAsBoolean()) applyEffects(effects);
                });
            }));
        }
        menu.show();
    }

    /** A menu entry that acts only while `current` holds. */
    private static android.view.MenuItem entry(android.widget.PopupMenu menu, String label, BooleanSupplier current, Runnable action) {
        return menu.getMenu().add(label).setOnMenuItemClickListener(item -> {
            if (current.getAsBoolean()) action.run();
            return true;
        });
    }

    private android.widget.PopupMenu actionMenu(View anchor, boolean forWord) {
        android.view.ContextThemeWrapper context = new android.view.ContextThemeWrapper(this,
                theme.dark ? android.R.style.Theme_DeviceDefault : android.R.style.Theme_DeviceDefault_Light);
        android.widget.PopupMenu menu = new android.widget.PopupMenu(context, anchor);
        ActionMenu opened = new ActionMenu(menu, forWord);
        actionMenu = opened;
        menu.setOnDismissListener(m -> { if (actionMenu == opened) actionMenu = null; });
        return menu;
    }

    /** While a panel is open, back is the panel's (its own back first, then close). */
    private void syncPanelBack(boolean on) {
        if (android.os.Build.VERSION.SDK_INT < 33 || getWindow() == null) return;
        android.window.OnBackInvokedDispatcher dispatcher = getWindow().getOnBackInvokedDispatcher();
        if (panelBack != null) dispatcher.unregisterOnBackInvokedCallback(panelBack);
        panelBack = null;
        if (on) {
            panelBack = () -> { if (!panels.back()) toolbar("close-panel"); };
            dispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, panelBack);
        }
    }

    private void retireInputActions() {
        syncPanelBack(false);
        fieldGeneration++;
        if (strips != null) {
            strips.toolbarRow.cancelPendingInputEvents();
            strips.suggestionRow.cancelPendingInputEvents();
            strips.closeTools(false);
        }
        dismissActionMenu();
        clearInline();
    }

    private void dismissActionMenu() {
        actionMenuGeneration++;
        if (actionMenu != null) actionMenu.popup().dismiss();
        actionMenu = null;
    }

    /**
     * A clip from the panel or the just-copied chip: type it and return to
     * typing. A clip that expired meanwhile (or a field that refused it)
     * types nothing; the panel then shows the clips as they are now.
     */
    void clipboardPaste(long id, String kind) {
        clipboardState();
        int committed = commits;
        session("clipboard_paste", "id", id, "kind", kind);
        if (panels == null || !panels.panel().equals("clipboard")) return;
        if (commits != committed) panels.show("none", null);
        else refreshClipboard();
    }

    void voiceDiscardUnreadable() { dictation.discardUnreadable(); }

    /** A recent transcript from the clipboard panel: insert and copy return to typing. */
    void voiceRecent(long id, String action) {
        clipboardState();
        if (!action.equals("dismiss") && panels != null) panels.show("none", null);
        session("voice_recent", "id", id, "action", action);
    }

    /**
     * Elapsed seconds (-1: the microphone is not open yet) and the newest
     * loudness (dBFS) of the recording, for whatever presents it (the
     * dictation row, the surface). State, problem and transcript are the
     * core's `dictation` projection ({@link #lastDictation}).
     */
    void dictationFeedback(long seconds, float db, int processed) {
        if (strips != null) strips.dictationFeedback(seconds, db, processed);
        if (panels != null) panels.voiceFeedback(seconds, db, processed);
    }


    @Override
    public void notice(String text) {
        // Notices can contain words the user typed: never log their text.
        Log.i(TAG, "notice shown (" + text.length() + " chars)");
        if (strips == null) return;
        strips.showNotice(text);
        main.removeCallbacks(hideNotice);
        main.postDelayed(hideNotice, 6000);
    }

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    /**
     * Pads for the system's bar over the keyboard (its back and switcher
     * buttons and the gesture handle) during measurement, as hex's
     * KeyboardView does: Android 14 and later report the buttons' 48 dp as
     * the caption bar inside systemBars; navigationBars alone is the handle,
     * which left the bottom row half under the buttons. Setting padding from
     * the insets callback alone raced the IME window size: after folds or
     * font-scale changes the window kept its old height and the bottom key
     * row sat under the bar.
     */
    private final class InputRoot extends LinearLayout {
        private final int bars = WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout();
        private final KeyboardView keys;
        private int screenHeight;

        InputRoot(KeyboardView keys) {
            super(KeyboardService.this);
            this.keys = keys;
            setOrientation(VERTICAL);
            setWillNotDraw(false);
            updateScreenHeight();
        }

        private void updateScreenHeight() {
            var screen = getSystemService(android.view.WindowManager.class).getMaximumWindowMetrics();
            screenHeight = screen.getBounds().height() - screen.getWindowInsets().getInsetsIgnoringVisibility(bars).top;
        }

        @Override public WindowInsets onApplyWindowInsets(WindowInsets insets) {
            updateScreenHeight();
            requestLayout();
            return insets;
        }

        /** The hold menu, over the keys and the strip above them. */
        @Override
        protected void dispatchDraw(android.graphics.Canvas canvas) {
            super.dispatchDraw(canvas);
            if (keys.getVisibility() == VISIBLE) keys.drawPopup(canvas, keys.getLeft(), keys.getTop());
        }

        /**
         * Touch exploration over menu entries drawn above the keys (over the
         * strips) belongs to the keyboard view, which owns those entries.
         */
        @Override
        public boolean dispatchHoverEvent(android.view.MotionEvent e) {
            if (keys.getVisibility() == VISIBLE
                    && keys.accessiblePopupAt(e.getX() - keys.getLeft(), e.getY() - keys.getTop())) {
                android.view.MotionEvent c = android.view.MotionEvent.obtain(e);
                c.offsetLocation(-keys.getLeft(), -keys.getTop());
                boolean handled = keys.dispatchHoverEvent(c);
                c.recycle();
                return handled;
            }
            return super.dispatchHoverEvent(e);
        }

        @Override
        protected void onMeasure(int widthSpec, int heightSpec) {
            WindowInsets wi = getRootWindowInsets();
            if (wi != null) {
                android.graphics.Insets nav = wi.getInsets(bars);
                if (getPaddingBottom() != nav.bottom || getPaddingLeft() != nav.left
                        || getPaddingRight() != nav.right) {
                    setPadding(nav.left, 0, nav.right, nav.bottom);
                    Log.i(TAG, "nav inset padding " + nav);
                }
            }
            int available = screenHeight - getPaddingBottom() - overlayAbove();
            keys.setHeightLimit(KeyboardView.keyHeightLimit(Math.max(1, available), dp(48)));
            if (keys == keyboard && keys.getVisibility() == GONE) {
                int width = Math.max(0, MeasureSpec.getSize(widthSpec) - getPaddingLeft() - getPaddingRight());
                int height = keys.panelKeyHeight(width) + strips.reclaimedHeight();
                panels.size(height, keys.presentation(), dp(SPLIT_GAP_DP));
            }
            super.onMeasure(widthSpec, heightSpec);
        }
    }
}
