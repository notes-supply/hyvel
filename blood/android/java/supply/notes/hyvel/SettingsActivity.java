package supply.notes.hyvel;

import android.Manifest;
import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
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
import android.net.ConnectivityManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PersistableBundle;
import android.os.SystemClock;
import android.provider.Settings;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.time.LocalDate;
import java.util.List;

/** Shows the page Blood has and does what it asks. Android makes this again when the phone turns, unfolds or goes dark. */
public final class SettingsActivity extends Activity {
    /** What `App.told` calls these. */
    private static final int USED = 1, BACK = 2, PHONE = 3, STORED = 4, OPEN = 5, RETURN = 6, PASTED = 7, UNSAVED = 8, FETCHING = 12, WORDS_ARE = 20, PLACE = 21, SHARED = 22, IMPORTING = 25, GETTING = 27, LOG = 40, EXPORTED = 41;
    private static final int MODEL = 1, WORDS = 2, EXPORT = 3, ALERTS = 4, RIGHT = 5, LOG_FILE = 40, LOG_FOR_HEX = 41;

    /** The app's state, and the keyboard to try. Both outlive this screen. Every test has an app of its own. */
    static long app = Core.settings();
    private static final long TRIAL = Core.open();
    private static boolean begun;
    private static SettingsActivity shown;
    private static ByteBuffer room = Surface.room(1 << 16);

    private Errands errands;
    private TypingLog log;
    private LinearLayout root, detail;
    private ScrollView index, scroll;
    private Rows menu, bar, rows;
    private Page page;
    private TextView status;
    private Keys keys;
    private EditText sample;
    /** Which keyboard that is: none, the one below, or the real one. */
    private int tried;
    private AlertDialog dialog;
    private Rows front;
    private String asking, lit;
    private OnBackInvokedCallback back;
    private boolean busy, resumed, seen, away, picking;
    /** A right to ask for once this is in front: Android shows its question over nothing else. */
    private String right;
    /** When it was asked for because a person pressed a button; 0 when nobody did. */
    private long pressed;
    private final Runnable quiet = () -> status.setVisibility(View.GONE);

    @Override protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        shown = this;
        errands = new Errands(this, (what, n, text) -> getMainExecutor().execute(() -> tell(what, n, text)));
        log = TypingLog.of(this);
        lay();
        IntentFilter answers = new IntentFilter(Errands.INSTALL);
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(installed, answers, Context.RECEIVER_NOT_EXPORTED); else registerReceiver(installed, answers);
        phone();
        // On a new phone this may come before the keyboard.
        Fetch.look(this);
        if (saved == null) open(getIntent());
        else if (!begun) Core.told(app, RETURN, 0, bytes(saved.getString("place", "")));
        begun = true;
        refresh();
    }

    @Override protected void onSaveInstanceState(Bundle out) { super.onSaveInstanceState(out); out.putString("place", Core.place(app)); }
    @Override protected void onNewIntent(Intent intent) { super.onNewIntent(intent); open(intent); refresh(); }
    @Override public void onRequestPermissionsResult(int code, String[] what, int[] how) {
        super.onRequestPermissionsResult(code, what, how);
        if (code == ALERTS) Watch.turn(this, true);
        // Refused for good, Android answers at once and shows nothing. Its own page is the only way then.
        boolean silent = how.length > 0 && how[0] != PackageManager.PERMISSION_GRANTED && !shouldShowRequestPermissionRationale(what[0]);
        if (code == RIGHT && silent && SystemClock.uptimeMillis() - pressed < 400) go(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + getPackageName())), "Android couldn’t open this action");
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

    /** A field that is being written in is left. */
    @Override protected void onPause() {
        seen = false;
        if (getCurrentFocus() instanceof EditText e && e != sample) e.clearFocus();
        super.onPause();
    }

    @Override protected void onDestroy() {
        if (shown == this) shown = null;
        if (dialog != null) dialog.dismiss();
        unregisterReceiver(installed);
        super.onDestroy();
    }

    /** A page by its name, or a text with a link that another app shares. */
    private static void open(Intent intent) {
        boolean send = Intent.ACTION_SEND.equals(intent.getAction());
        CharSequence text = intent.getCharSequenceExtra(send ? Intent.EXTRA_TEXT : Intent.EXTRA_PROCESS_TEXT);
        String page = intent.getStringExtra("page");
        if (send || Intent.ACTION_PROCESS_TEXT.equals(intent.getAction())) Core.told(app, SHARED, 0, bytes(text == null || text.length() > 10_000 ? "" : text.toString()));
        // The keyboard has already said which.
        else if (!"link".equals(page)) Core.told(app, OPEN, 0, bytes(page == null ? "" : page));
    }

    /** Edits a link's preview. The link itself stays out of the intent, which Android keeps. */
    static Intent edit(Context c, String link) {
        Core.told(app, SHARED, 1, bytes(link));
        return new Intent(c, SettingsActivity.class).putExtra("page", "link");
    }

    private static byte[] bytes(String s) { return Errands.bytes(s); }

    // ---- what Blood is told ----

    /** From any errand, whichever screen asked for it. */
    private void tell(int what, long n, String text) {
        // The first three say often how far they are. The last two answer the phone's own news.
        if (shown != null && what != FETCHING && what != IMPORTING && what != GETTING && what != WORDS_ARE && what != LOG) shown.phone();
        Core.told(app, what, n, bytes(text));
        if (shown != null) { shown.refresh(); return; }
        // Nobody is looking any more. A model that arrived is in use all the same.
        Errands.asks(app, (order, k, words) -> { if (order == 2) save(words); else errands.run(order, k, words.split("\0", -1)); });
    }

    private void save(String settings) {
        String failed = errands.save(settings);
        if (failed != null) { Core.told(app, UNSAVED, 0, bytes(failed)); return; }
        KeyboardService.reload();
        Fetch.look(this);
    }

    /** How far a file is that was chosen here or before. */
    static void hear(int what, long n, String name) { if (shown != null) shown.tell(what, n, name); }

    private void use(String id, String value, boolean moving) { Core.told(app, USED, moving ? 1 : 0, bytes(id + '\0' + value)); refresh(); }
    private void back() { Core.told(app, BACK, 0, bytes("")); refresh(); }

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

    /** Everything in `settings.Phone`, and the settings as they are stored. */
    private void phone() {
        try {
            var info = getPackageManager().getPackageInfo(getPackageName(), 0);
            Configuration now = getResources().getConfiguration();
            JSONArray files = Phone.files(errands.models()), updates = Phone.files(errands.updates());
            for (int i = 0; i < updates.length(); i++) files.put(updates.get(i));
            JSONArray fetched = Phone.files(Fetch.dir(this));
            for (int i = 0; i < fetched.length(); i++) files.put(fetched.get(i));
            var net = getSystemService(ConnectivityManager.class);
            var memory = new ActivityManager.MemoryInfo();
            getSystemService(ActivityManager.class).getMemoryInfo(memory);
            Core.told(app, PHONE, 0, bytes(Phone.of(this)
                    .put("version", info.versionName).put("build", info.getLongVersionCode()).put("package", getPackageName())
                    .put("device", "Android " + Build.VERSION.RELEASE + " · API " + Build.VERSION.SDK_INT + "\n" + Build.MANUFACTURER + " " + Build.MODEL + " · " + (android.os.Process.is64Bit() ? "64-bit" : "32-bit"))
                    .put("exits", exits()).put("timings", Times.say(getSystemService(android.hardware.display.DisplayManager.class).getDisplay(android.view.Display.DEFAULT_DISPLAY)))
                    .put("width", now.screenWidthDp).put("text", Math.round(now.fontScale * 100))
                    .put("chosen", chosen()).put("keyboard", getSystemService(InputMethodManager.class).getEnabledInputMethodList().stream().anyMatch(i -> i.getPackageName().equals(getPackageName())))
                    .put("memory", memory.totalMem >> 20).put("fast", Speech.quick).put("room", errands.models().getUsableSpace()).put("metered", net.isActiveNetworkMetered()).put("online", net.getActiveNetwork() != null).put("stuck", new JSONArray(Fetch.stuck()))
                    .put("aside", new java.io.File(getNoBackupFilesDir(), "vault/unreadable-transcripts").exists()).put("giphy", !Giphy.KEY.isEmpty()).put("installs", getPackageManager().canRequestPackageInstalls()).put("files", files).toString()));
        } catch (JSONException | PackageManager.NameNotFoundException e) { throw new IllegalStateException(e); }
        Watch.tell(this, app);
        Core.told(app, STORED, 0, bytes(Errands.settings(this)));
        log.look(found -> tell(LOG, 0, found));
    }

    // ---- the page ----

    private static LinearLayout column(Context c) { LinearLayout l = new LinearLayout(c); l.setOrientation(LinearLayout.VERTICAL); return l; }
    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    private ScrollView scrolling(LinearLayout column, int top) {
        ScrollView s = new ScrollView(this);
        column.setPadding(dp(16), dp(top), dp(16), dp(24));
        s.addView(column);
        return s;
    }

    private void lay() {
        getWindow().setDecorFitsSystemWindows(false);
        root = column(this);
        // So that no field is written in until a person chooses one.
        root.setFocusableInTouchMode(true);
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            var in = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(in.left, in.top, in.right, in.bottom);
            return insets;
        });
        LinearLayout panes = new LinearLayout(this), left = column(this), head = column(this), right = column(this);
        root.addView(panes, new LinearLayout.LayoutParams(-1, 0, 1));
        panes.addView(index = scrolling(left, 0));
        panes.addView(detail = column(this), new LinearLayout.LayoutParams(0, -1, 1));
        detail.addView(head);
        detail.addView(scroll = scrolling(right, 4), new LinearLayout.LayoutParams(-1, 0, 1));
        index.setId(R.id.index);
        scroll.setId(R.id.page);
        menu = new Rows(left, false, this::use);
        bar = new Rows(head, false, this::use);
        rows = new Rows(right, false, this::use);
        status = new TextView(this);
        status.setTextSize(14);
        status.setPadding(dp(20), dp(8), dp(20), dp(8));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        status.setVisibility(View.GONE);
        root.addView(status);
        setContentView(root);
    }

    private Page read() {
        long trial = keys == null ? 0 : TRIAL, now = SystemClock.uptimeMillis();
        int n = Core.page(app, trial, now, room);
        if (n > room.capacity()) { room = Surface.room(2 * n); Core.page(app, trial, now, room); }
        if (keys != null) keys.obey();
        return Page.read(room);
    }

    /** Does what Blood asks, then shows the page as it is now. */
    private void refresh() {
        if (busy) return;
        busy = true;
        Errands.asks(app, this::obey);
        Page next = read();
        if (tried != (next.keys() ? next.real() ? 2 : 1 : 0)) { tryKeys(next); next = read(); }
        boolean turned = page == null || !page.key().equals(next.key());
        if (page == null || page.dark() != next.dark() || page.page() != next.page()) {
            root.setBackgroundColor(next.page());
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            getWindow().getInsetsController().setSystemBarsAppearance(next.dark() ? 0 : light, light);
        }
        page = next;
        View typed = root.findFocus();
        pane(index, menu, next.index());
        index.setLayoutParams(new LinearLayout.LayoutParams(next.rows().isEmpty() ? -1 : dp(312), -1));
        pane(detail, rows, next.rows());
        if (!next.rows().isEmpty()) bar.show(next, next.bar());
        if (turned) {
            detail.setAccessibilityPaneTitle(next.title());
            // A saved place comes back after this, and wins.
            scroll.scrollTo(0, 0);
            // The field that the keyboard was for is on the page before.
            if (typed instanceof EditText && !typed.isAttachedToWindow() && sample == null) getSystemService(InputMethodManager.class).hideSoftInputFromWindow(root.getWindowToken(), 0);
        }
        front(next.sheet());
        backs(next.back());
        if (!next.lit().isEmpty() && (turned || !next.lit().equals(lit))) rows.light(next.lit());
        lit = next.lit();
        busy = false;
    }

    /** A pane without rows is out of sight, as it was. */
    private void pane(View pane, Rows of, List<Page.Row> all) {
        pane.setVisibility(all.isEmpty() ? View.GONE : View.VISIBLE);
        if (!all.isEmpty()) of.show(page, all);
    }

    /** Only while Back does something here: without it Android shows where Back leads as the finger moves. */
    private void backs(boolean here) {
        if (Build.VERSION.SDK_INT < 33 || here == (back != null)) return;
        OnBackInvokedDispatcher d = getOnBackInvokedDispatcher();
        if (here) d.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, back = this::back);
        else { d.unregisterOnBackInvokedCallback(back); back = null; }
    }

    @SuppressWarnings("deprecation") // Android 12 only.
    @Override public void onBackPressed() { if (page.back()) back(); else super.onBackPressed(); }

    private void front(Page.Sheet sheet) {
        if (dialog != null && (sheet == null || !sheet.title().equals(asking))) {
            dialog.setOnCancelListener(null);
            dialog.dismiss();
            dialog = null;
        }
        if (sheet == null) return;
        List<Page.Row> buttons = sheet.buttons();
        int[] which = {AlertDialog.BUTTON_NEGATIVE, AlertDialog.BUTTON_NEUTRAL, AlertDialog.BUTTON_POSITIVE};
        if (dialog == null) {
            AlertDialog.Builder b = new AlertDialog.Builder(this, page.dark() ? android.R.style.Theme_DeviceDefault_Dialog_Alert : android.R.style.Theme_DeviceDefault_Light_Dialog_Alert);
            LinearLayout column = column(b.getContext());
            ScrollView body = new ScrollView(b.getContext());
            column.setPadding(dp(24), dp(4), dp(24), dp(4));
            body.addView(column);
            front = new Rows(column, true, this::use);
            dialog = b.setTitle(sheet.title()).setView(body).setOnCancelListener(d -> back()).create();
            for (int i = 0; i < buttons.size(); i++) dialog.setButton(which[place(i, buttons.size())], buttons.get(i).title(), (d, w) -> {});
            front.show(page, sheet.rows());
            dialog.show();
            asking = sheet.title();
        } else front.show(page, sheet.rows());
        for (int i = 0; i < buttons.size(); i++) {
            Page.Row row = buttons.get(i);
            var button = dialog.getButton(which[place(i, buttons.size())]);
            button.setAllCaps(false);
            button.setText(row.title());
            button.setEnabled(row.live());
            // Blood closes the dialog, or keeps it open to say what is wrong.
            button.setOnClickListener(v -> use(row.id(), "", false));
        }
    }

    /** The main button is last, the way out first. */
    private static int place(int i, int of) { return i == of - 1 ? 2 : i; }

    /**
     * The keyboard under the page, and a line above it to write in where the page has one. Someone who uses Hyvel gets the real one, as
     * for any other app; the other shows what a hand on a slider does.
     */
    private void tryKeys(Page next) {
        if (keys != null) root.removeView(keys.surface);
        if (sample != null) {
            getSystemService(InputMethodManager.class).hideSoftInputFromWindow(sample.getWindowToken(), 0);
            root.removeView(sample);
        }
        keys = null;
        sample = null;
        tried = next.keys() ? next.real() ? 2 : 1 : 0;
        if (!next.keys()) return;
        String text = next.sample() == null ? "" : next.sample();
        int above = root.indexOfChild(status);
        InputConnection[] field = {null};
        if (!next.real()) {
            keys = new Keys(TRIAL) {
                @Override InputConnection field() { return field[0]; }
                /** Whatever was tried goes, and there is a new line to write in. */
                @Override void act() { if (sample != null) { sample.setText(""); tell(Core.FIELD, 1 << 8 | 1 << 18, 0, "\0"); } }
                @Override void host(int what, int amount, String text) { if (what == 20) Haptics.play(surface, amount, text); }
            };
            root.addView(new Surface(this, keys, false, null), above, new LinearLayout.LayoutParams(-1, -2));
            keys.tell(Core.FIELD, 1 << 8 | 1 << 18, Keys.pair(text.length(), text.length()), text + "\0");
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
        sample.setShowSoftInputOnFocus(next.real());
        sample.setContentDescription("Try keys");
        if (!next.real()) field[0] = sample.onCreateInputConnection(new EditorInfo());
        root.addView(sample, above);
        sample.requestFocus();
        sample.setSelection(text.length());
        if (next.real()) { EditText line = sample; line.post(() -> getSystemService(InputMethodManager.class).showSoftInput(line, 0)); }
    }

    // ---- what Blood asks ----

    private void obey(int what, int n, String text) {
        String[] t = text.split("\0", -1);
        switch (what) {
            case 1 -> say(text, n == 1);
            case 2 -> save(text);
            case 4 -> root.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            case 5 -> {
                Uri data = t[1].isEmpty() ? null : Uri.parse(t[1].equals("package:") ? t[1] + getPackageName() : t[1]);
                go(new Intent(t[0], data).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()), t[2]);
            }
            case 6 -> { picking = true; getSystemService(InputMethodManager.class).showInputMethodPicker(); }
            case 7 -> {
                ClipData clip = ClipData.newPlainText("Hyvel", t[1]);
                PersistableBundle extras = new PersistableBundle();
                extras.putBoolean("android.content.extra.IS_SENSITIVE", n == 1);
                clip.getDescription().setExtras(extras);
                getSystemService(ClipboardManager.class).setPrimaryClip(clip);
                say(t[0], false);
            }
            case 8 -> {
                ClipData d = getSystemService(ClipboardManager.class).getPrimaryClip();
                Core.told(app, PASTED, 0, bytes(d == null || d.getItemCount() == 0 ? "" : d.getItemAt(0).coerceToText(this).toString()));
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
            case 24 -> ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/json").putExtra(Intent.EXTRA_TITLE, "hyvel-vocabulary-v2-" + java.time.LocalDate.now() + ".json"), EXPORT);
            case 26 -> {
                if (!text.isEmpty()) Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
                finish();
            }
            // Someone who went on to something else meanwhile doesn't expect the microphone to open.
            case 33 -> { if (!away) KeyboardService.speak(); finish(); }
            case 27 -> {
                if (n == 1 && Watch.mustAsk(this)) requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, ALERTS);
                else { String failed = Watch.turn(this, n == 1); if (failed != null) say(failed, true); }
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
            case EXPORT -> tell(PLACE, 0, data.getData().toString());
            case LOG_FILE, LOG_FOR_HEX -> {
                say("Exporting…", false);
                log.export(data.getData(), code == LOG_FOR_HEX, (ok, said) -> tell(EXPORTED, ok ? 1 : 0, said));
            }
            default -> errands.picked(data.getData(), code == WORDS);
        }
    }

    private void ask() {
        requestPermissions(new String[] {right}, RIGHT);
        right = null;
    }

    private void ask(Intent file, int code) { try { startActivityForResult(file, code); } catch (ActivityNotFoundException e) { say("No file picker available", true); } }

    private void go(Intent intent, String otherwise) { try { startActivity(intent); } catch (ActivityNotFoundException | SecurityException e) { say(otherwise, true); } }

    private void say(String words, boolean bad) {
        status.removeCallbacks(quiet);
        status.setText(words);
        status.setTextColor(page == null ? 0xFF808080 : bad ? page.danger() : page.words());
        status.setVisibility(View.VISIBLE);
        status.postDelayed(quiet, 4000);
    }

    /** Android asks the person before it installs, and hands over the question here. */
    private final BroadcastReceiver installed = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) {
            if (i.getIntExtra(PackageInstaller.EXTRA_STATUS, 1) != PackageInstaller.STATUS_PENDING_USER_ACTION) return;
            Intent ask = i.getParcelableExtra(Intent.EXTRA_INTENT);
            if (ask != null) go(ask, "Android couldn’t open this action");
        }
    };
}
