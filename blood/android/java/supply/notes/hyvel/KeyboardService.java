package supply.notes.hyvel;

import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Paint;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.provider.Settings;
import android.text.InputType;
import android.util.Log;
import android.view.ContextThemeWrapper;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.View;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.autofill.AutofillManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InlineSuggestionsRequest;
import android.view.inputmethod.InlineSuggestionsResponse;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.SurroundingText;
import android.widget.FrameLayout;
import android.widget.PopupMenu;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;


/** Android's side: reports what happens and does what Blood orders. */
public class KeyboardService extends InputMethodService {
    /** Small files, in the order they are asked for, also across two lives of this service. */
    static final ExecutorService DISK = Executors.newSingleThreadExecutor();
    /** The one that runs now, for the settings app, which shares its thread. */
    private static KeyboardService running;

    private EditorInfo info;
    private Clips clips;
    private Gifs gifs;
    private Lexicon lexicon;
    private Dictation dictation;
    private TypingLog log;
    private FrameLayout frame;
    private Fills fills;
    private PopupMenu menu;
    private OnBackInvokedCallback back;
    private boolean panel, searches, awake, droppedPictures;
    /** Keys of a real keyboard that a panel took: the app never saw them go down. */
    private final java.util.Set<Integer> taken = new java.util.HashSet<>();
    /** Counts the times models were asked for: only the last ones are wanted. */
    private int loading;

    private final Keys keys = new Keys(Core.open()) {
        @Override InputConnection field() { return getCurrentInputConnection(); }
        @Override void act() { if (field() != null && action(info) != 0) field().performEditorAction(action(info)); }
        @Override void host(int what, int n, String text) { order(what, n, text); }
    };

    // Its life.

    @Override public void onCreate() {
        super.onCreate();
        clips = new Clips(this, keys);
        gifs = new Gifs(this, keys);
        lexicon = new Lexicon(this, keys);
        dictation = new Dictation(this, keys);
        Times.watch(getWindow().getWindow());
        // Only now: Blood may order something of any of them.
        running = this;
        reload();
        clips.look(false);
        log = TypingLog.of(this);
        log.begin(keys);
        // After all that the first key may want.
        Fetch.tidy(this);
        // An update starts the keyboard, and few people open the settings after one.
        DISK.execute(() -> {
            emojis();
            Watch.keep(this);
        });
    }

    @Override public void onDestroy() {
        if (running == this) running = null;
        keys.tell(Core.LEFT, 0, 0, "");
        log.keep(keys, true);
        clips.close();
        gifs.close();
        lexicon.close();
        dictation.end();
        super.onDestroy();
        keys.end();
    }

    /** Does something with the keyboard that runs, if one does. */
    static void running(Consumer<Keys> what) { if (running != null) what.accept(running.keys); }

    /** At the start, and when the settings app saved something: settings, words, a key or a model. */
    static void reload() {
        if (running == null) return;
        running.phone();
        running.settings();
        running.gifs.look();
        running.lexicon.read();
        running.lexicon.look();
        running.bars();
    }

    /** One of the files that are fetched is here now, or isn't any more. */
    static void changed(String file) {
        if (running == null) return;
        if (file.endsWith(".gif")) running.gifs.list(); else running.load(running.asked);
    }

    /** The setup that the microphone key led to is done. */
    static void speak() {
        if (running == null) return;
        running.phone();
        running.keys.tell(Core.SET_UP, 0, 0, "");
    }

    private void settings() {
        keys.tell(Core.SETTINGS, 0, 0, Errands.settings(this));
        DISK.execute(() -> {
            String hints = "";
            try { hints = new Vault(this).text("hints", "", ""); } catch (IOException e) { /* Then dictation goes without. */ }
            keys.later(Core.HINTS, 0, 0, hints);
        });
    }

    /** What `keyboard.Phone` wants to know. */
    private void phone() { keys.tell(Core.PHONE, 0, 0, Phone.of(this, getNoBackupFilesDir()).toString()); }

    @Override public void onConfigurationChanged(Configuration now) {
        super.onConfigurationChanged(now);
        phone();
        bars();
    }

    static void trim() {
        DISK.execute(() -> {
            System.gc();
            Core.trim();
        });
    }

    @Override public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        DISK.execute(Core::trim);
    }

    @Override public void onWindowShown() { super.onWindowShown(); bars(); }

    /** The phone's own buttons lie on the keyboard, so a light keyboard needs dark ones. */
    private void bars() {
        int dark = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        var bars = getWindow().getWindow().getInsetsController();
        if (bars != null) bars.setSystemBarsAppearance(Color.luminance(Core.ink(keys.core, 3)) > 0.5f ? dark : 0, dark);
    }

    @Override public View onCreateInputView() {
        phone();
        // After a fold the password manager's buttons were made for a view that is gone.
        if (fills != null) fills.clear();
        // Beside a camera, too. `Surface` keeps the keys clear of it.
        var window = getWindow().getWindow();
        var place = window.getAttributes();
        place.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        window.setAttributes(place);
        // Android does this by itself from 15 on: the keyboard goes on behind the phone's buttons, and only `Surface` leaves room for them.
        window.setDecorFitsSystemWindows(false);
        window.setNavigationBarColor(Color.TRANSPARENT);
        window.setNavigationBarContrastEnforced(false);
        frame = new FrameLayout(this);
        frame.addView(new Surface(this, keys, true, gifs), FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT);
        keys.surface.setKeepScreenOn(awake);
        fills = new Fills(this, keys, frame);
        return frame;
    }

    @Override public boolean onEvaluateFullscreenMode() { return false; }

    private final Insets covers = new Insets();
    private final int[] stood = new int[4], stands = new int[4];

    @Override public void onComputeInsets(Insets out) {
        View all = getWindow().getWindow().getDecorView();
        if (frame != null) frame.getLocationInWindow(stands);
        stands[2] = all.getHeight();
        stands[3] = isInputViewShown() ? 1 : 0;
        if (!java.util.Arrays.equals(stands, stood) || frame == null) {
            super.onComputeInsets(covers);
            System.arraycopy(stands, 0, stood, 0, stands.length);
        }
        out.contentTopInsets = covers.contentTopInsets;
        out.visibleTopInsets = covers.visibleTopInsets;
        out.touchableInsets = covers.touchableInsets;
        out.touchableRegion.set(covers.touchableRegion);
    }

    // The field.

    @Override public void onStartInput(EditorInfo info, boolean restarting) {
        super.onStartInput(info, restarting);
        close();
        if (fills != null && !restarting) fills.clear();
        boolean same = restarting && info == this.info;
        this.info = info;
        InputConnection ic = getCurrentInputConnection();
        CharSequence before = info.getInitialTextBeforeCursor(Keys.CONTEXT, 0), after = info.getInitialTextAfterCursor(Keys.CONTEXT, 0);
        // Android says again what a field was like when it was opened, for example after a fold. And an app that starts its field again may leave out its text.
        if (restarting && ic != null && (same || before == null)) {
            ic.finishComposingText();
            SurroundingText now = Keys.around(ic);
            if (now != null) { enter(true, Keys.at(now), Keys.text(now), Keys.bits(now)); return; }
        }
        int start = Math.max(0, info.initialSelStart), end = Math.max(0, info.initialSelEnd);
        CharSequence chosen = start == end ? "" : info.getInitialSelectedText(0);
        // Of a long text Android passes on only a part here, and doesn't say so.
        boolean all = before != null && after != null && chosen != null && before.length() + chosen.length() + after.length() < Keys.CONTEXT;
        enter(restarting, Keys.pair(start, end), before == null ? null : before + "\0" + (after == null ? "" : after) + "\0" + (chosen == null ? "" : chosen), (all ? 1 : 0) | (chosen == null ? 0 : 2));
    }

    /** `text` is null when the app doesn't tell; `bits` are those of `Keys.bits`. */
    private void enter(boolean again, long at, String text, int bits) {
        int enter = action(info) != 0 ? 1 : (info.inputType & InputType.TYPE_TEXT_FLAG_MULTI_LINE) != 0 ? 0 : 2;
        boolean hidden = (info.imeOptions & EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) != 0;
        String takes = info.contentMimeTypes == null ? "" : String.join(",", info.contentMimeTypes), app = info.packageName == null ? "" : info.packageName;
        keys.tell(Core.FIELD, kind(info) | enter << 8 | (hidden ? 1 << 16 : 0) | (again ? 1 << 17 : 0) | (text != null ? 1 << 18 : 0) | bits << 19, at,
                (text == null ? "\0\0" : text) + '\0' + takes + '\0' + app);
    }

    /** What Enter does for the app, or 0 for a return key. */
    private static int action(EditorInfo info) {
        if (info == null || (info.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0) return 0;
        if (info.actionLabel != null && info.actionLabel.length() > 0) return info.actionId;
        int action = info.imeOptions & EditorInfo.IME_MASK_ACTION;
        return action == EditorInfo.IME_ACTION_NONE ? 0 : action;
    }

    /** `KINDS` in `wire.blood`: text, search, address, email, url, number, plain, password, terminal. */
    private static int kind(EditorInfo info) {
        int type = info.inputType, variation = type & InputType.TYPE_MASK_VARIATION, options = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        // Omalauncher takes keys for Linux, and only says it is a visible password so that nothing is corrected.
        if ("dev.omalauncher".equals(info.packageName) && info.initialSelStart < 0 && (info.imeOptions & ~EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) == options
                && type == (InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS)) return 8;
        return switch (type & InputType.TYPE_MASK_CLASS) {
            case InputType.TYPE_NULL -> 8;
            case InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD ? 7 : 5;
            case InputType.TYPE_CLASS_TEXT -> switch (variation) {
                case InputType.TYPE_TEXT_VARIATION_PASSWORD, InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD, InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD -> 7;
                case InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> 3;
                case InputType.TYPE_TEXT_VARIATION_URI -> 4;
                case InputType.TYPE_TEXT_VARIATION_FILTER, InputType.TYPE_TEXT_VARIATION_POSTAL_ADDRESS -> 2;
                default -> (type & InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS) != 0 && (type & (InputType.TYPE_TEXT_FLAG_AUTO_CORRECT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES)) == 0 ? 2 : (info.imeOptions & EditorInfo.IME_MASK_ACTION) == EditorInfo.IME_ACTION_SEARCH ? 1 : 0;
            };
            default -> 5;
        };
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        clips.look(false);
        clips.missed();
        if (kind(info) == 7) keys.tell(Core.MANAGER, 0, 0, managerName());
        keys.tell(Core.SHOWN, 0, 0, "");
    }

    @Override public void onUpdateSelection(int oldStart, int oldEnd, int start, int end, int wordStart, int wordEnd) {
        super.onUpdateSelection(oldStart, oldEnd, start, end, wordStart, wordEnd);
        keys.tell(Core.SAW, Keys.pair(Math.max(0, start), Math.max(0, end)), wordStart < 0 || wordEnd <= wordStart ? -1 : Keys.pair(wordStart, wordEnd), "");
    }

    @Override public void onFinishInputView(boolean finishing) {
        close();
        keys.tell(Core.HIDDEN, 0, 0, "");
        super.onFinishInputView(finishing);
    }

    @Override public void onFinishInput() {
        keys.tell(Core.LEFT, 0, 0, "");
        info = null;
        super.onFinishInput();
    }

    // Autofill.

    @Override public InlineSuggestionsRequest onCreateInlineSuggestionsRequest(Bundle extras) {
        return info == null ? null : Fills.request(this, extras, Core.ink(keys.core, 0), Core.ink(keys.core, 1), Core.ink(keys.core, 2));
    }

    @Override public boolean onInlineSuggestionsResponse(InlineSuggestionsResponse all) { return fills != null && fills.show(all.getInlineSuggestions()); }

    // What Blood orders. The numbers are `wire.blood`'s.

    private void order(int what, int n, String text) {
        if (what >= Dictation.FIRST) { dictation.obey(what - Dictation.FIRST, n, text, keys.field() == null || !isInputViewShown() ? null : keys.went); return; }
        switch (what) {
            case 20 -> { if (keys.surface != null) Haptics.play(keys.surface, n, text); }
            case 24 -> open(new Intent(this, SettingsActivity.class).putExtra("page", text));
            case 25 -> { if (!switchToNextInputMethod(false)) getSystemService(InputMethodManager.class).showInputMethodPicker(); }
            case 26 -> hold((n & 1) != 0, (n & 2) != 0, (n & 4) != 0);
            case 27 -> show(n >> 16, n & 0xFFFF, text.split("\0", -1));
            case 28 -> clips.read(n);
            case 31 -> open(SettingsActivity.edit(this, text));
            case 32 -> open(manager());
            case 33 -> gifs.give(text, n == 1);
            case 34 -> emoji();
            case 35 -> lexicon.keep(text);
            case 36 -> Errands.discarded(this);
            case 48 -> lexicon.keepTouch(text);
            case 37 -> { String[] t = text.split("\0", -1); lexicon.share(t[0], t[1]); }
            case 38 -> load(asked = text.split("\0"));
            case 40 -> clips.seal(n, text);
            case 41 -> clips.wipe(n);
            case 42 -> gifs.ask(n, text);
            case 43 -> gifs.load(n >> 1, text, (n & 1) == 1);
            case 44 -> droppedPictures |= gifs.drop(n);
            case 45 -> emojis().edit().putString("recent_emoji", text).apply();
            case 46 -> { if (fills != null && keys.surface != null) fills.place(text.split(" ")); }
            case 47 -> Core.convert(keys.core, dictionary(text), SystemClock.uptimeMillis());
            case 49 -> android.widget.Toast.makeText(this, text, android.widget.Toast.LENGTH_LONG).show();
            case 50 -> log.keep(keys, false);
            case 51 -> keys.feels = n == 1;
            case 52 -> clips.mark(n);
            default -> throw new IllegalStateException("order " + what);
        }
    }

    private void open(Intent what) {
        try { startActivity(what.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)); }
        catch (RuntimeException e) { keys.sayLater("Android couldn’t open this"); }
    }

    /** While a panel is open, back is the panel's; and speech outlasts most screens. */
    private void hold(boolean open, boolean awake, boolean types) {
        if (panel && !open && droppedPictures) {
            droppedPictures = false;
            if (keys.surface != null && keys.surface.isHardwareAccelerated() && keys.surface.isShown()) keys.surface.getViewTreeObserver().registerFrameCommitCallback(KeyboardService::trim);
            else trim();
        }
        panel = open;
        searches = types;
        this.awake = awake;
        if (keys.surface != null) keys.surface.setKeepScreenOn(awake);
        if (Build.VERSION.SDK_INT < 33 || getWindow() == null) return;
        OnBackInvokedDispatcher d = getWindow().getOnBackInvokedDispatcher();
        if (back != null) d.unregisterOnBackInvokedCallback(back);
        back = open ? () -> { taken.remove(KeyEvent.KEYCODE_BACK); keys.tell(Core.BACK, 0, 0, ""); } : null;
        if (open) d.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back);
    }

    @Override public boolean onKeyDown(int code, KeyEvent e) {
        int c = e.getUnicodeChar();
        // Where apps get back as a call, that comes as the key lifts, to whoever listens by then. So the panel waits for it too.
        if (panel && code == KeyEvent.KEYCODE_BACK) { /* onKeyUp */ }
        else if (searches && code == KeyEvent.KEYCODE_ESCAPE) keys.tell(Core.BACK, 0, 0, "");
        else if (searches && code == KeyEvent.KEYCODE_DEL) keys.tell(Core.TYPED, 1, 0, "");
        else if (searches && code == KeyEvent.KEYCODE_ENTER) keys.tell(Core.TYPED, 2, 0, "");
        else if (searches && c > 0 && (c & KeyCharacterMap.COMBINING_ACCENT) == 0 && !Character.isISOControl(c)) keys.tell(Core.TYPED, 0, 0, Character.toString(c));
        else return super.onKeyDown(code, e);
        taken.add(code);
        return true;
    }

    @Override public boolean onKeyUp(int code, KeyEvent e) {
        if (!taken.remove(code)) return super.onKeyUp(code, e);
        if (panel && code == KeyEvent.KEYCODE_BACK && !e.isCanceled()) keys.tell(Core.BACK, 0, 0, "");
        return true;
    }

    private void close() {
        if (keys.surface != null) keys.surface.reader.forget();
        if (menu != null) menu.dismiss();
        menu = null;
    }

    /** `all`: a title, then for each item its id, its words and whether it is on. */
    private void show(int x, int y, String[] all) {
        close();
        if (frame == null || !frame.isAttachedToWindow()) return;
        float density = getResources().getDisplayMetrics().density;
        View at = new View(this);
        FrameLayout.LayoutParams place = new FrameLayout.LayoutParams(1, 1);
        place.leftMargin = Math.round(x * density);
        place.topMargin = Math.round(y * density);
        frame.addView(at, place);
        boolean night = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        PopupMenu mine = menu = new PopupMenu(new ContextThemeWrapper(this, night ? android.R.style.Theme_DeviceDefault : android.R.style.Theme_DeviceDefault_Light), at);
        if (!all[0].isEmpty()) mine.getMenu().add(all[0]).setEnabled(false);
        boolean picks = false;
        for (int i = 1; i + 2 < all.length; i += 3) {
            String id = all[i];
            boolean on = all[i + 2].equals("on");
            picks |= on;
            mine.getMenu().add(all[i + 1]).setChecked(on).setOnMenuItemClickListener(item -> { keys.tell(Core.CHOSEN, 0, 0, id); return true; });
        }
        if (picks) mine.getMenu().setGroupCheckable(Menu.NONE, true, true);
        mine.setOnDismissListener(m -> frame.removeView(at));
        // The view needs its place first.
        at.post(mine::show);
    }

    /** What order 38 asked for last: a language, then where its words are, and so on. */
    private String[] asked = {};

    /** The typing models take too long for the main thread. Until they are here the keyboard types without offers. */
    private void load(String[] all) {
        int mine = ++loading;
        new Thread(() -> {
            long box = Core.models();
            for (int i = 0; i + 1 < all.length; i += 2) {
                String code = all[i];
                if (DICTIONARIES.contains(code)) continue;
                ByteBuffer file = pressed(all[i + 1]);
                File path = new File(getCodeCacheDir(), code + ".laid");
                if (file == null || !Core.learn(box, file, Errands.bytes(path.getPath()))) Log.w("Hyvel", "no words yet for " + code);
            }
            Core.trim();
            hand("the typing models", () -> Core.equip(mine == loading ? keys.core : 0, box, SystemClock.uptimeMillis()));
            for (int i = 0; i + 1 < all.length; i += 2) if (DICTIONARIES.contains(all[i])) unpack(all[i], all[i + 1]);
        }, "hyvel-models").start();
    }

    /** Gives Blood what another thread got ready. */
    private void hand(String what, Runnable over) {
        getMainExecutor().execute(() -> {
            long began = Times.begin();
            over.run();
            keys.obey();
            Times.done(what, began);
        });
    }

    /** What the build made of a language: in the APK, or among the files that are fetched. Null while it isn't here. */
    private ByteBuffer pressed(String place) {
        if (!place.contains("/")) return Fetch.open(this, place);
        try (var file = getAssets().openFd(place); var in = file.createInputStream()) {
            return in.getChannel().map(FileChannel.MapMode.READ_ONLY, file.getStartOffset(), file.getLength());
        } catch (IOException e) { return null; }
    }

    private static final Set<String> DICTIONARIES = Set.of("ja", "zh");
    /** Those of the languages in use. Their pages are read when needed, and Android can drop them. */
    private final Map<String, ByteBuffer> dictionaries = new HashMap<>();
    /** The language that something was typed in before its dictionary was here. */
    private String waits = "";

    /** For order 47. */
    private ByteBuffer dictionary(String language) {
        ByteBuffer d = dictionaries.get(language);
        waits = d == null ? language : "";
        return d;
    }

    /** A dictionary is read where it lies, so it gets a file of its own, once. Android removes that when it updates the app. */
    private void unpack(String language, String place) {
        ByteBuffer d = null, from = pressed(place);
        if (from == null) return;
        try {
            File file = new File(getCodeCacheDir(), language + Integer.toHexString(from.getInt(from.limit() - 4)));
            if (!file.exists()) {
                ByteBuffer room = Surface.room(8 << 20);
                int size = Core.unpack(from, room);
                if (size == 0 || size > room.capacity()) throw new IOException("damaged");
                room.limit(size);
                d = room.slice();
                // On a full phone it stays in memory, and the next start tries again.
                try { Errands.replace(new File(file + ".part"), file, d.duplicate()); } catch (IOException e) { /* It is here all the same. */ }
            }
            if (file.exists()) d = Errands.map(file);
        } catch (IOException e) { Log.w("Hyvel", "no dictionary for " + language); }
        if (d == null) return;
        ByteBuffer whole = d;
        getMainExecutor().execute(() -> {
            dictionaries.put(language, whole);
            if (!waits.equals(language) || keys.core == 0) return;
            Core.convert(keys.core, dictionary(language), SystemClock.uptimeMillis());
            keys.obey();
        });
    }

    private android.content.SharedPreferences emojis() { return getSharedPreferences("hyvel-ui", MODE_PRIVATE); }

    private void emoji() {
        try (var file = getAssets().openFd("emoji.bin"); var in = file.createInputStream()) {
            long start = file.getStartOffset(), size = file.getLength();
            ByteBuffer table = in.getChannel().map(FileChannel.MapMode.READ_ONLY, start, size).order(java.nio.ByteOrder.LITTLE_ENDIAN);
            byte[] drawn = new byte[table.getInt(0)];
            int first = Math.min(drawn.length, 128);
            glyphs(table, drawn, 0, first);
            Core.stock(keys.core, file.getParcelFileDescriptor().getFd(), start, size, drawn, Errands.bytes(emojis().getString("recent_emoji", "")), SystemClock.uptimeMillis());
            DISK.execute(() -> {
                glyphs(table, drawn, first, drawn.length);
                hand("emoji in this font", () -> Core.glyphs(keys.core, drawn));
            });
        } catch (IOException e) { Log.w("Hyvel", "no emoji table", e); }
    }

    private static void glyphs(ByteBuffer table, byte[] drawn, int from, int to) {
        Paint paint = new Paint();
        byte[] text = new byte[255];
        for (int i = from; i < to; i++) {
            table.position(table.getInt(16 + 4 * i));
            int n = table.get() & 255;
            table.get(text, 0, n);
            drawn[i] = (byte) (paint.hasGlyph(new String(text, 0, n, StandardCharsets.UTF_8)) ? '1' : '0');
        }
    }

    /** The app behind Android's autofill service, else 1Password, else Android's own page to choose one. */
    private Intent manager() {
        PackageManager apps = getPackageManager();
        try {
            ComponentName chosen = getSystemService(AutofillManager.class).getAutofillServiceComponentName();
            for (String app : new String[] {chosen == null ? "" : chosen.getPackageName(), "com.onepassword.android"}) {
                Intent open = app.isEmpty() ? null : apps.getLaunchIntentForPackage(app);
                if (open != null) return open;
            }
        } catch (RuntimeException e) { /* Android didn't answer. */ }
        return new Intent(Build.VERSION.SDK_INT >= 35 ? Settings.ACTION_CREDENTIAL_PROVIDER : Settings.ACTION_SETTINGS);
    }

    private String managerName() {
        Intent open = manager();
        return open.getPackage() == null ? "Set up autofill" : open.resolveActivityInfo(getPackageManager(), 0).loadLabel(getPackageManager()).toString();
    }
}
