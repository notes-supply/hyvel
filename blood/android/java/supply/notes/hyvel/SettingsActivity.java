package supply.notes.hyvel;

import android.Manifest;
import android.app.Activity;
import android.app.ActivityManager;
import android.content.ActivityNotFoundException;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.net.ConnectivityManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.provider.Settings;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.Toast;
import android.window.BackEvent;
import android.window.OnBackAnimationCallback;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import org.json.JSONArray;
import org.json.JSONException;

import java.io.File;
import java.time.LocalDate;

/** The window the settings app is drawn in, and the doors to Android that it asks for. Android makes this again when the phone turns, unfolds or goes dark. */
public final class SettingsActivity extends Activity {
    /** What `App.told` calls these. */
    private static final int SAY = 0, BACK = 2, PHONE = 3, STORED = 4, OPEN = 5, RETURN = 6, PASTED = 7, UNSAVED = 8, FETCHING = 12, FETCHED = 13, WORDS_ARE = 20, PLACE = 21, SHARED = 22, IMPORTING = 25, GETTING = 27, LOG = 40, EXPORTED = 41;
    private static final int MODEL = 1, WORDS = 2, EXPORT = 3, ALERTS = 4, RIGHT = 5, LOG_FILE = 40, LOG_FOR_HEX = 41, ARCHIVE = 50;

    /** The app's state, and the keyboard to try. Both outlive this screen. Every test has an app of its own. */
    static long app = Core.settings();
    private static final long TRIAL = Core.open();
    private static boolean begun;
    private static SettingsActivity shown;

    private Errands errands;
    private TypingLog log;
    private LinearLayout root;
    private Pages pages;
    private Keys keys;
    private EditText sample;
    /** Which keyboard that is, as `Stage` has it. */
    private int tried;
    private OnBackInvokedCallback back;
    private boolean busy, resumed, seen, away, picking;
    private String said = "";
    private int painted;
    /** What the phone's own bars cover, and the keyboard. */
    private Insets bars = Insets.NONE, typing = Insets.NONE;
    /** A right to ask for once this is in front: Android shows its question over nothing else. */
    private String right;
    /** When it was asked for because a person pressed a button; 0 when nobody did. */
    private long pressed;

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        shown = this;
        errands = new Errands(this, (what, n, text) -> runOnUiThread(() -> tell(what, n, text)));
        log = TypingLog.of(this);
        lay();
        IntentFilter answers = new IntentFilter(Errands.INSTALL);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(installed, answers, Context.RECEIVER_NOT_EXPORTED); else registerReceiver(installed, answers);
        phone();
        // On a new phone this may come before the keyboard.
        Fetch.look(this);
        if (saved == null) open(getIntent());
        else if (!begun) Core.told(app, RETURN, 0, saved.getString("place", ""));
        begun = true;
        refresh();
    }

    @Override protected void onSaveInstanceState(Bundle out) { super.onSaveInstanceState(out); out.putString("place", Core.text(name -> Core.place(app, name))); }
    @Override protected void onNewIntent(Intent intent) { super.onNewIntent(intent); open(intent); refresh(); }
    @Override public void onRequestPermissionsResult(int code, String[] what, int[] how) {
        super.onRequestPermissionsResult(code, what, how);
        if (code == ALERTS) Watch.turn(this, true);
        // Refused for good, Android answers at once and shows nothing. Its own page is the only way then.
        boolean silent = how.length > 0 && how[0] != PackageManager.PERMISSION_GRANTED && !shouldShowRequestPermissionRationale(what[0]);
        if (code == RIGHT && silent && pressed != 0 && SystemClock.uptimeMillis() - pressed < 400) go(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + getPackageName())), "Android couldn’t open this action");
        phone();
        refresh();
    }

    /** Anything may have changed while another app was in front. */
    @Override protected void onResume() {
        super.onResume();
        seen = true;
        if (resumed) { phone(); refresh(); }
        resumed = true;
        if (right != null) ask();
    }

    /** Android's list of keyboards stands in front of this screen, which stays resumed. */
    @Override public void onWindowFocusChanged(boolean has) {
        super.onWindowFocusChanged(has);
        if (!has || !picking) return;
        picking = false;
        phone();
        refresh();
    }

    @Override protected void onStart() { super.onStart(); away = false; }
    @Override protected void onStop() { away = true; super.onStop(); }

    /** A field that is being written in is left, but not when the phone only turns or unfolds. */
    @Override protected void onPause() {
        seen = false;
        if (!isChangingConfigurations()) pages.done();
        super.onPause();
    }

    /** Keys are for the line that someone tries them in, but Tab goes from there to the page. */
    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        boolean tries = sample != null && sample.hasFocus();
        if (tries && e.getKeyCode() == KeyEvent.KEYCODE_TAB) tries = !pages.surface.requestFocus();
        return !tries && pages.key(e) || super.dispatchKeyEvent(e);
    }

    @Override protected void onDestroy() {
        if (shown == this) shown = null;
        unregisterReceiver(installed);
        super.onDestroy();
        if (isFinishing()) KeyboardService.trim();
    }

    /** A page by its name, or a text with a link that another app shares. */
    private void open(Intent intent) {
        boolean send = Intent.ACTION_SEND.equals(intent.getAction());
        CharSequence text = intent.getCharSequenceExtra(send ? Intent.EXTRA_TEXT : Intent.EXTRA_PROCESS_TEXT);
        if (Intent.ACTION_VIEW.equals(intent.getAction()) || send && "application/json".equals(intent.getType())) {
            Object stream = send ? intent.getParcelableExtra(Intent.EXTRA_STREAM) : intent.getData();
            errands.proposed(stream instanceof Uri uri ? uri : null, text);
            return;
        }
        String page = intent.getStringExtra("page");
        if (send || Intent.ACTION_PROCESS_TEXT.equals(intent.getAction())) Core.told(app, SHARED, 0, text == null || text.length() > 10_000 ? "" : text.toString());
        // The keyboard has already said which.
        else if (!"link".equals(page)) Core.told(app, OPEN, 0, page == null ? "" : page);
    }

    /** Edits a link's preview. The link itself stays out of the intent, which Android keeps. */
    static Intent edit(Context c, String link) {
        Core.told(app, SHARED, 1, link);
        return new Intent(c, SettingsActivity.class).putExtra("page", "link");
    }

    // ---- what Blood is told ----

    static void stopped() {
        if (shown != null) { shown.phone(); shown.refresh(); }
    }

    /** From any errand, whichever screen asked for it. */
    private void tell(int what, long n, String text) {
        // The first three say often how far they are. The last two answer the phone's own news.
        if (shown != null && what != FETCHED && what != FETCHING && what != IMPORTING && what != GETTING && what != WORDS_ARE && what != LOG) shown.phone();
        Core.told(app, what, n, text);
        if (shown != null && what == FETCHED) shown.phone();
        if (shown != null) { shown.refresh(); return; }
        // Nobody is looking any more. A model that arrived is in use all the same.
        Errands.asks(app, (order, k, words) -> { if (order == 2) save(words); else errands.run(order, k, words.split("\0", -1)); });
    }

    private void save(String settings) {
        String failed = errands.save(settings);
        if (failed != null) { Core.told(app, UNSAVED, 0, failed); return; }
        KeyboardService.reload();
        Fetch.look(this);
    }

    /** How far a file is that was chosen here or before. */
    static void hear(int what, long n, String name) { if (shown != null) shown.tell(what, n, name); }

    private void back() { Core.told(app, BACK, 0, ""); refresh(); }

    /** How Android ended the app the last times, by its own numbers. Its descriptions could hold anything, so they stay out. */
    private String exits() {
        StringBuilder out = new StringBuilder();
        for (var e : getSystemService(ActivityManager.class).getHistoricalProcessExitReasons(getPackageName(), 0, 3))
            out.append(String.format(java.util.Locale.ROOT, "\n%tF %<tR: reason %d, status %d, %d MB", e.getTimestamp(), e.getReason(), e.getStatus(), e.getPss() / 1024));
        return out.length() == 0 ? "\nnever" : out.toString();
    }

    /** Hyvel is the keyboard in use. */
    private boolean chosen() {
        String now = Settings.Secure.getString(getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD);
        return now != null && now.startsWith(getPackageName() + "/");
    }

    private boolean aside() {
        for (var f : Errands.files(new java.io.File(getNoBackupFilesDir(), "vault"))) if (f.getName().startsWith("unreadable-")) return true;
        return false;
    }

    /** Everything in `settings.Phone`, and the settings as they are stored. */
    private void phone() {
        try {
            var info = getPackageManager().getPackageInfo(getPackageName(), 0);
            Configuration now = getResources().getConfiguration();
            var net = getSystemService(ConnectivityManager.class);
            var memory = new ActivityManager.MemoryInfo();
            getSystemService(ActivityManager.class).getMemoryInfo(memory);
            Core.told(app, PHONE, 0, Phone.of(this, errands.models(), errands.updates(), Fetch.dir(this))
                    .put("version", info.versionName).put("build", info.getLongVersionCode()).put("package", getPackageName())
                    .put("device", "Android " + Build.VERSION.RELEASE + " · API " + Build.VERSION.SDK_INT + "\n" + Build.MANUFACTURER + " " + Build.MODEL + " · " + (android.os.Process.is64Bit() ? "64-bit" : "32-bit"))
                    .put("exits", exits()).put("timings", Times.say(getSystemService(android.hardware.display.DisplayManager.class).getDisplay(android.view.Display.DEFAULT_DISPLAY)))
                    .put("width", now.screenWidthDp).put("text", Math.round(now.fontScale * 100))
                    .put("chosen", chosen()).put("keyboard", getSystemService(InputMethodManager.class).getEnabledInputMethodList().stream().anyMatch(i -> i.getPackageName().equals(getPackageName())))
                    .put("memory", memory.totalMem >> 20).put("fast", Phone.quick).put("room", errands.models().getUsableSpace()).put("metered", net.isActiveNetworkMetered()).put("online", net.getActiveNetwork() != null).put("stuck", new JSONArray(Fetch.stuck()))
                    .put("aside", aside()).put("giphy", !Giphy.KEY.isEmpty()).put("installs", getPackageManager().canRequestPackageInstalls()).toString());
        } catch (JSONException | PackageManager.NameNotFoundException e) { throw new IllegalStateException(e); }
        Watch.tell(this, app);
        Core.told(app, STORED, 0, Errands.settings(this));
        log.look(found -> tell(LOG, 0, found));
    }

    // ---- the window ----

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    private void lay() {
        getWindow().setDecorFitsSystemWindows(false);
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        FrameLayout stage = new FrameLayout(this);
        root.addView(stage, new LinearLayout.LayoutParams(-1, 0, 1));
        pages = new Pages(this, app, stage, () -> Errands.asks(app, this::obey), this::shown);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            typing = insets.getInsets(WindowInsets.Type.ime());
            place();
            return insets;
        });
        stage.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> { if (r - l != or - ol || b - t != ob - ot) fit(r - l, b - t); });
        setContentView(root);
    }

    /** Whatever is under the page keeps clear of the phone's own bar, and the page of the keyboard. */
    private void place() {
        boolean under = keys != null || sample != null || typing.bottom > 0;
        root.setPadding(0, 0, 0, Math.max(typing.bottom, under ? bars.bottom : 0));
        for (int i = 1; i < root.getChildCount(); i++) {
            var at = (LinearLayout.LayoutParams) root.getChildAt(i).getLayoutParams();
            at.setMargins(bars.left, 0, bars.right, 0);
            root.getChildAt(i).setLayoutParams(at);
        }
        View stage = root.getChildAt(0);
        if (stage.getWidth() > 0) fit(stage.getWidth(), stage.getHeight());
    }

    private void fit(int w, int h) {
        float d = getResources().getDisplayMetrics().density;
        pages.fit(w / d, h / d, bars.left / d, bars.top / d, bars.right / d, root.getPaddingBottom() > 0 ? 0 : bars.bottom / d);
    }

    /** Does what Blood asks, then shows the page as it is now. */
    private void refresh() { pages.changed(); }

    /** The page is another, or looks otherwise. */
    private void shown(Pages.Stage now) {
        if (busy) return;
        busy = true;
        if (painted != now.page()) {
            painted = now.page();
            root.setBackgroundColor(painted);
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            getWindow().getInsetsController().setSystemBarsAppearance(now.dark() ? 0 : light, light);
        }
        if (tried != now.keys()) { tryKeys(now); place(); }
        if (keys != null) keys.obey();
        if (!now.title().equals(said)) pages.surface.setAccessibilityPaneTitle(said = now.title());
        backs(now.back());
        busy = false;
    }

    /** Only while Back does something here: without it Android shows where Back leads as the finger moves. */
    private void backs(boolean here) {
        if (Build.VERSION.SDK_INT < 33 || here == (back != null)) return;
        OnBackInvokedDispatcher d = getOnBackInvokedDispatcher();
        if (here) d.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back = Build.VERSION.SDK_INT < 34 ? this::back : new Pull());
        else { d.unregisterOnBackInvokedCallback(back); back = null; }
    }

    private final class Pull implements OnBackAnimationCallback {
        @Override public void onBackProgressed(BackEvent e) { pages.pull(e.getProgress(), e.getSwipeEdge() == BackEvent.EDGE_RIGHT); }
        @Override public void onBackCancelled() { pages.pull(0, false); }
        @Override public void onBackInvoked() { back(); }
    }

    @SuppressWarnings("deprecation") // Android 12 only.
    @Override public void onBackPressed() { if (pages.stage.back()) back(); else super.onBackPressed(); }

    /**
     * The keyboard under the page, and a line above it to write in where the page has one. Someone who uses Hyvel gets the real one, as
     * for any other app; the other shows what a hand on a slider does.
     */
    private void tryKeys(Pages.Stage next) {
        if (keys != null) root.removeView(keys.surface);
        if (sample != null) {
            getSystemService(InputMethodManager.class).hideSoftInputFromWindow(sample.getWindowToken(), 0);
            root.removeView(sample);
        }
        keys = null;
        sample = null;
        tried = next.keys();
        boolean ours = tried == Pages.Stage.OURS;
        pages.trial = ours ? TRIAL : 0;
        if (tried == Pages.Stage.NONE) return;
        String text = next.sample() == null ? "" : next.sample();
        InputConnection[] field = {null};
        if (ours) {
            keys = new Keys(TRIAL) {
                @Override InputConnection field() { return field[0]; }
                /** Whatever was tried goes, and there is a new line to write in. */
                @Override void act() { if (sample != null) { sample.setText(""); tell(Core.FIELD, 1 << 8 | 7 << 18, 0, "\0"); } }
                @Override void host(int what, int amount, String text) { if (what == 20) Haptics.play(surface, amount, text); }
            };
            root.addView(new Surface(this, keys, false, null), new LinearLayout.LayoutParams(-1, -2));
            keys.tell(Core.FIELD, 1 << 8 | 7 << 18, Keys.pair(text.length(), text.length()), text + "\0");
        }
        if (next.sample() == null) return;
        sample = new EditText(this);
        sample.setText(text);
        sample.setTextSize(17);
        sample.setTextColor(next.words());
        sample.setHint("Write here");
        sample.setHintTextColor(next.quiet());
        sample.setGravity(Gravity.CENTER);
        sample.setMaxLines(2);
        sample.setMinHeight(dp(48));
        sample.setBackground(null);
        sample.setSaveEnabled(false);
        sample.setShowSoftInputOnFocus(!ours);
        sample.setContentDescription("Try keys");
        if (ours) field[0] = sample.onCreateInputConnection(new EditorInfo());
        root.addView(sample, 1);
        sample.requestFocus();
        sample.setSelection(text.length());
        if (!ours) { EditText line = sample; line.post(() -> getSystemService(InputMethodManager.class).showSoftInput(line, 0)); }
    }

    // ---- what Blood asks ----

    private void obey(int what, long n, String text) {
        String[] t = text.split("\0", -1);
        switch (what) {
            case 2 -> save(text);
            case 4 -> root.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            case 35 -> root.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            case 36 -> { if (pages.surface.reader.listens()) pages.surface.announceForAccessibility(text); }
            case 5 -> {
                Uri data = t[1].isEmpty() ? null : Uri.parse(t[1].equals("package:") ? t[1] + getPackageName() : t[1]);
                go(new Intent(t[0], data).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()), t[2]);
            }
            case 6 -> { picking = true; getSystemService(InputMethodManager.class).showInputMethodPicker(); }
            case 7 -> { Clips.copy(this, "Hyvel", t[1], Clips.SENSITIVE, n == 1); say(t[0]); }
            case 8 -> {
                ClipData d = getSystemService(ClipboardManager.class).getPrimaryClip();
                Core.told(app, PASTED, 0, d == null || d.getItemCount() == 0 ? "" : d.getItemAt(0).coerceToText(this).toString());
            }
            case 9 -> {
                right = text;
                pressed = n == 1 ? SystemClock.uptimeMillis() : 0;
                if (seen) ask();
            }
            case 10 -> go(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_SUBJECT, t[0]).putExtra(Intent.EXTRA_TEXT, t[1]), null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, new ComponentName[] {new ComponentName(this, "supply.notes.devkeyboard.LinkActivity")}), "Android couldn’t open this action");
            case 11 -> {
                Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*").putExtra(Intent.EXTRA_LOCAL_ONLY, true);
                ask(pick, n == 1 ? WORDS : MODEL);
            }
            case 50 -> ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/zip").putExtra(Intent.EXTRA_TITLE, "Hyvel-dictations.zip"), ARCHIVE);
            case 24 -> ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/json").putExtra(Intent.EXTRA_TITLE, "hyvel-vocabulary-v2-" + java.time.LocalDate.now() + ".json"), EXPORT);
            case 26 -> {
                if (!text.isEmpty()) Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
                finish();
            }
            // Someone who went on to something else meanwhile doesn't expect the microphone to open.
            case 33 -> { if (!away) KeyboardService.speak(); finish(); }
            case 27 -> {
                if (n == 1 && Watch.mustAsk(this)) requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, ALERTS);
                else { String failed = Watch.turn(this, n == 1); if (failed != null) say(failed); }
            }
            case 28 -> { Watch.found(this, t[0], t[1], System.currentTimeMillis()); Watch.seen(this); }
            case 29 -> Watch.seen(this);
            case 34 -> Fetch.again(this);
            case 40 -> log.use(n == 1);
            case 41 -> ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(t[0]).putExtra(Intent.EXTRA_TITLE, t[1] + LocalDate.now() + t[2]), n == 1 ? LOG_FOR_HEX : LOG_FILE);
            case 42 -> log.clear(gone -> tell(0, 0, gone ? "Recorded data deleted." : "Not all recorded data could be deleted. Try again; what remains is shown above."));
            default -> { if (!errands.run(what, n, t)) throw new IllegalStateException("order " + what); }
        }
        if (what == 20 || what == 21 || what == 27 || what == 28 || what == 34 || what == 40) phone();
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        switch (code) {
            case ARCHIVE -> errands.archive(data.getData());
            case EXPORT -> tell(PLACE, 0, data.getData().toString());
            case LOG_FILE, LOG_FOR_HEX -> {
                say("Exporting…");
                log.export(data.getData(), code == LOG_FOR_HEX, (ok, said) -> tell(EXPORTED, ok ? 1 : 0, said));
            }
            case WORDS -> errands.pickedWords(data.getData());
            case MODEL -> errands.pickedModel(data.getData());
        }
    }

    private void ask() {
        requestPermissions(new String[] {right}, RIGHT);
        right = null;
    }

    private void ask(Intent file, int code) { try { startActivityForResult(file, code); } catch (ActivityNotFoundException e) { say("No file picker available"); } }

    private void go(Intent intent, String otherwise) { try { startActivity(intent); } catch (ActivityNotFoundException | SecurityException e) { say(otherwise); } }

    /** Blood shows it at the bottom of the page for a moment. */
    private void say(String words) { tell(SAY, 0, words); }

    /** Android asks the person before it installs, and hands over the question here. */
    private final BroadcastReceiver installed = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            if (i.getIntExtra(PackageInstaller.EXTRA_STATUS, 1) != PackageInstaller.STATUS_PENDING_USER_ACTION) return;
            Intent ask = i.getParcelableExtra(Intent.EXTRA_INTENT);
            if (ask != null) go(ask, "Android couldn’t open this action");
        }
    };
}
