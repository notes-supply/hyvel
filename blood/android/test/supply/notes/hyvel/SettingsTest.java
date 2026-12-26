package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.provider.Settings;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction;
import android.view.inputmethod.InputMethodInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.SeekBar;

import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.Shadows;
import org.robolectric.annotation.Config;

import java.io.File;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

/** The real screen over the real library, on Android's own view code. What a page holds is tested in Blood. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35, qualifiers = "w411dp-h891dp-420dpi")
public final class SettingsTest {
    private static final String CLOUD = "{\"voice\":{\"enabled\":true,\"consent_version\":1}}";

    /** Counts how often a view leaves the screen, which would cost it focus and TalkBack's place. */
    private static int[] watch(View v) {
        int[] left = {0};
        v.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override public void onViewAttachedToWindow(View w) {}
            @Override public void onViewDetachedFromWindow(View w) { left[0]++; }
        });
        return left;
    }

    private static int top(View v) { int[] at = new int[2]; v.getLocationInWindow(at); return at[1]; }

    /** Every test is another phone. */
    @Before public void forget() { TypingLog.one = null; }

    @Test public void aSwitchIsStoredAndEveryOtherRowKeepsItsView() throws Exception {
        Hand h = new Hand("{}");
        h.press("Words");
        View other = h.find("Use its words and shortcuts");
        int[] left = watch(h.find("Learn new words")), others = watch(other);
        h.press("Learn new words");
        assertTrue(Hand.saved().contains("\"learn_words\":false"));
        assertNull(h.find("Share new words with it"));
        assertSame(other, h.find("Use its words and shortcuts"));
        assertEquals(0, left[0] + others[0]);
    }

    @Test public void theArrowInUseStaysUnderTheFinger() throws Exception {
        // Low enough for the page to have somewhere to scroll.
        RuntimeEnvironment.setQualifiers("w411dp-h600dp");
        Hand h = new Hand("{}");
        h.press("Words");
        h.press("Vocabulary packs");
        View up = h.find("Move Databases up");
        ScrollView page = h.screen.get().findViewById(R.id.page);
        page.scrollTo(0, 1 << 20);
        Hand.settle();
        int[] left = watch(up);
        int y = top(up);
        h.press("Move Databases up");
        assertEquals(y, top(up), 2);
        for (int i = 0; i < 2; i++) h.press("Move Databases up");
        assertTrue(Hand.saved(), Hand.saved().contains("\"pack_order\":[\"underclass\",\"chat\",\"db\""));
        assertEquals("the pressed arrow never left the screen", 0, left[0]);
    }

    @Test public void aSwitchThatAsksGoesBackWhenTheAnswerIsNo() throws Exception {
        Hand h = new Hand("{\"clipboard_history\":true}");
        var pins = new Vault(RuntimeEnvironment.getApplication()).file("pins");
        java.nio.file.Files.writeString(pins.toPath(), "sealed");
        h.press("Clipboard");
        var history = (CompoundButton) h.press("Clipboard history");
        assertTrue(history.isChecked());
        h.press("Cancel");
        assertTrue(history.isChecked() && !Hand.saved().contains("false") && pins.exists());
        h.press("Clipboard history");
        h.press("Turn off and delete");
        assertFalse(history.isChecked());
        assertEquals("{}", Hand.saved());
        assertFalse("also while the keyboard isn't running", pins.exists());
    }

    @Test public void aFieldKeepsItsFocusAndTextWhileThePageChangesAroundIt() throws Exception {
        Phoney.keystore(true);
        byte[] secret = "synthetic-key".getBytes();
        new Vault(RuntimeEnvironment.getApplication()).write("key", "https://api.openai.com/v1", secret, secret.length);
        Hand h = new Hand(CLOUD);
        h.press("Dictation");
        var field = (EditText) h.find("Provider");
        field.requestFocus();
        field.setText("http://example.com");
        field.setSelection(4);
        h.press("Keep final periods");
        assertTrue(field.hasFocus() && field.getSelectionStart() == 4 && field.getError() == null);
        field.clearFocus();
        Hand.settle();
        assertEquals("http://example.com", field.getText().toString());
        assertTrue(field.getError().toString().contains("https://") && !Hand.saved().contains("example"));
        field.requestFocus();
        field.setText("https://example.com/v1");
        h.press("Back");
        Phoney.keystore(false);
        assertTrue(Hand.saved().contains("https://example.com/v1"));
    }

    @Test public void aScreenReaderMovesASliderAndHearsWhereItIs() throws Exception {
        Hand h = new Hand("{}");
        h.press("Sound and touch");
        var bar = (SeekBar) h.find("Strength");
        assertEquals("25%", bar.getStateDescription());
        bar.performAccessibilityAction(AccessibilityAction.ACTION_SCROLL_FORWARD.getId(), null);
        Hand.settle();
        assertEquals("30%", bar.getStateDescription());
        assertTrue(Hand.saved().contains("\"haptics\":30"));
    }

    @Test public void theKeyboardToTryTypesIntoItsLine() throws Exception {
        Hand h = new Hand("{\"theme\":\"nord\"}");
        h.press("Look");
        h.press("Try keys");
        List<View> all = new ArrayList<>();
        Hand.each(h.root(), all);
        View keys = all.stream().filter(v -> v instanceof Surface).findFirst().get();
        var line = (EditText) h.find("Try keys");
        // The keys are laid out as they are drawn.
        keys.draw(new android.graphics.Canvas(android.graphics.Bitmap.createBitmap(keys.getWidth(), keys.getHeight(), android.graphics.Bitmap.Config.ARGB_8888)));
        float d = keys.getResources().getDisplayMetrics().density;
        // The middle of "a", at the left of the second letter row.
        for (int phase : new int[] {MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP}) keys.dispatchTouchEvent(MotionEvent.obtain(0, 20, phase, 40 * d, 96 * d + (keys.getHeight() - 96 * d) * .5f, 0));
        assertEquals("a", line.getText().toString());
        assertTrue(line.hasFocus());
        h.press("Hide keys");
        assertFalse(keys.isAttachedToWindow());
    }

    @Test public void turningOrUnfoldingKeepsThePageItsDialogAndWhatIsBeingWritten() throws Exception {
        Hand h = new Hand("{}");
        h.press("Typing");
        h.press("Symbols on the keys");
        h.press("Hold q, now %");
        ((EditText) h.find("One to three punctuation marks")).setText("=>");
        RuntimeEnvironment.setQualifiers("w884dp-h840dp-night");
        h.screen.recreate().visible();
        Hand.settle();
        assertEquals("=>", ((EditText) h.find("One to three punctuation marks")).getText().toString());
        h.press("Save");
        assertTrue(Hand.saved().contains("\"base:q\":\"=>\""));
        h.press("Back");
        assertNotNull("two panes", h.find("Sound and touch"));
        assertNotNull(h.find("Swipe typing"));
    }

    @Test public void aKeyTheKeystoreRefusesStaysInItsField() throws Exception {
        // There is no AndroidKeyStore on the computer, which is one way for it to fail.
        Hand h = new Hand(CLOUD);
        h.press("Dictation");
        ((EditText) h.find("API key")).setText("synthetic-key");
        h.press("Save key");
        assertEquals("synthetic-key", ((EditText) h.find("API key")).getText().toString());
        assertTrue(h.says("Not saved: the Android keystore could not encrypt the key"));
        assertFalse(Hand.saved().contains("synthetic"));
    }

    @Test public void aDiscardDictationHasNotDoneOutlivesOtherChanges() throws Exception {
        Hand h = new Hand("{\"_discard_dictation\":\"all\"}");
        h.press("Typing");
        h.press("Auto-correct");
        assertTrue(Hand.saved().contains("\"_discard_dictation\":\"all\"") && Hand.saved().contains("\"autocorrect\":false"));
    }

    @Test public void theTypingLogIsAgreedToExportedAndDeleted() throws Exception {
        var app = RuntimeEnvironment.getApplication();
        Hand h = new Hand("{}");
        h.press("Privacy");
        h.press("Typing log");
        var on = (CompoundButton) h.press("Record a typing log");
        assertFalse(app.getSharedPreferences("hyvel-dataset", 0).getBoolean("enabled", false));
        h.press("Start recording");
        assertTrue(on.isChecked() && app.getSharedPreferences("hyvel-dataset", 0).getBoolean("enabled", false));
        // As the old app left it.
        File log = new File(app.getNoBackupFilesDir(), "personal-dataset/seg-000000000001.jsonl");
        log.getParentFile().mkdirs();
        Files.writeString(log.toPath(), "{\"type\":\"segment\",\"schema\":\"hyvel.personal-dataset\",\"schema_version\":3,\"epoch\":1,\"created_wall_ms\":1795000000000,\"created_elapsed_ms\":5}\n{\"run\":\"r\",\"seq\":1,\"ms\":5,\"type\":\"pause\"}\n");
        for (String[] what : new String[][] {{"Export typing log", "application/x-ndjson"}, {"Export for hex", "application/zip"}}) {
            h.press(what[0]);
            h.press("Choose file");
            var asked = Shadows.shadowOf(h.screen.get()).getNextStartedActivityForResult();
            assertEquals(what[1], asked.intent.getType());
            File to = new File(app.getCacheDir(), asked.intent.getStringExtra(Intent.EXTRA_TITLE));
            h.screen.get().onActivityResult(asked.requestCode, Activity.RESULT_OK, new Intent().setData(Uri.fromFile(to)));
            Hand.await(() -> to.length() > 0);
            byte[] got = Files.readAllBytes(to.toPath());
            if (to.getName().endsWith(".jsonl")) {
                String[] lines = new String(got, "UTF-8").split("\n");
                assertTrue(lines[0], lines[0].startsWith("{\"type\":\"export\"") && lines[0].contains("\"segments\":1}") && lines[0].contains("\"version\":\"" + app.getPackageManager().getPackageInfo(app.getPackageName(), 0).versionName + "\""));
                assertEquals("{\"type\":\"end\",\"lines\":" + (lines.length - 1) + "}", lines[lines.length - 1]);
            } else {
                List<String> names = new ArrayList<>();
                try (var zip = new java.util.zip.ZipFile(to)) { zip.stream().forEach(e -> names.add(e.getName())); }
                assertTrue(names.toString(), names.containsAll(List.of("typing-replay-scorecard.json", "hex-words.hexwords")));
            }
        }
        // A place that takes nothing.
        h.press("Export typing log");
        h.press("Choose file");
        int code = Shadows.shadowOf(h.screen.get()).getNextStartedActivityForResult().requestCode;
        h.screen.get().onActivityResult(code, Activity.RESULT_OK, new Intent().setData(Uri.fromFile(new File("/dev/full"))));
        Hand.await(() -> h.find("OK") != null);
        h.press("OK");
        h.press("Delete the typing log");
        h.press("Delete");
        // It answers once the disk has it, and must not answer the next test.
        Hand.await(() -> h.says("Recorded data deleted."));
        assertFalse(log.exists());
        assertEquals(2, app.getSharedPreferences("hyvel-dataset", 0).getLong("epoch", 1));
    }

    @Test public void aLinkFromAnotherAppIsCopiedCleanAndItsLinesAreChosen() throws Exception {
        Hand h = new Hand("{}");
        var share = new android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, "See https://github.com/o/r/blob/main/a.rs?utm_source=x");
        h.screen.newIntent(share);
        Hand.settle();
        h.press("Choose lines");
        ((EditText) h.find("From line")).setText("7");
        h.press("Apply");
        h.press("Copy public preview");
        var board = RuntimeEnvironment.getApplication().getSystemService(android.content.ClipboardManager.class);
        String copied = board.getPrimaryClip().getItemAt(0).getText().toString();
        assertTrue(copied, copied.startsWith("https://sharing.sh/") && copied.contains("7") && !copied.contains("utm"));
        assertTrue(h.screen.get().isFinishing());
    }

    @Test public void wordsAreSavedChangedImportedAndRestoredInTheirFile() throws Exception {
        java.io.File file = Lexicon.file(RuntimeEnvironment.getApplication()), picked = java.io.File.createTempFile("words", ".json");
        java.nio.file.Files.writeString(file.toPath(), "{\"version\":2,\"accepted\":{\"github\":{\"display\":\"GitHub\",\"count\":1,\"origin\":\"saved\"}},\"pending\":{\"newslang\":1}}");
        Hand h = new Hand("{}");
        h.press("Words");
        assertNotNull(h.names().toString(), h.find("newslang"));
        h.press("GitHub");
        h.press("Never autocorrect");
        assertTrue(java.nio.file.Files.readString(file.toPath()).contains("\"never_correct\":[\"github\"]"));
        h.press("Back");
        java.nio.file.Files.writeString(picked.toPath(), "{\"version\":2,\"suppressed\":[\"exampletypo\"]}");
        h.screen.get().onActivityResult(2, android.app.Activity.RESULT_OK, new android.content.Intent().setData(android.net.Uri.fromFile(picked)));
        Hand.settle();
        assertNotNull(h.names().toString(), h.find("exampletypo"));
        h.press("Replace my words");
        assertFalse(java.nio.file.Files.readString(file.toPath()).contains("github"));
        h.press("Export and import");
        h.press("Undo the last import…");
        h.press("Bring them back");
        assertTrue(java.nio.file.Files.readString(file.toPath()).contains("\"never_correct\":[\"github\"]"));
        h.press("Export my words");
        var asked = org.robolectric.Shadows.shadowOf(h.screen.get()).getNextStartedActivityForResult();
        assertEquals(android.content.Intent.ACTION_CREATE_DOCUMENT, asked.intent.getAction());
        h.screen.get().onActivityResult(asked.requestCode, android.app.Activity.RESULT_OK, new android.content.Intent().setData(android.net.Uri.fromFile(picked)));
        Hand.settle();
        assertTrue(java.nio.file.Files.readString(picked.toPath()).contains("\"display\": \"GitHub\""));
    }

    @Test public void aFileThatIsNoModelIsCopiedLookedAtAndThrownAway() throws Exception {
        java.io.File picked = java.io.File.createTempFile("model", ".bin"), inside = RuntimeEnvironment.getApplication().getNoBackupFilesDir();
        java.nio.file.Files.write(picked.toPath(), new byte[3 << 20]);
        Hand h = new Hand("{}");
        h.press("Dictation");
        h.press("Other choices");
        h.press("Use a Whisper file");
        for (boolean stops : new boolean[] {false, true}) {
            // Until this opens, nothing is copied.
            var gate = new java.util.concurrent.CountDownLatch(1);
            Errands.MODELS.submit(() -> { gate.await(); return null; });
            h.screen.get().onActivityResult(1, android.app.Activity.RESULT_OK, new android.content.Intent().setData(android.net.Uri.fromFile(picked)));
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
            View cancel = h.find("Cancel");
            assertNotNull(h.names().toString(), cancel);
            if (stops) cancel.performClick();
            gate.countDown();
            Hand.settle();
            assertNotNull(h.names().toString(), h.find("Other choices"));
            assertFalse(new java.io.File(inside, "import.part").exists());
        }
    }

    @Test public void whatIsFoundWorksThereAndIsInViewOnItsPage() throws Exception {
        RuntimeEnvironment.setQualifiers("w411dp-h500dp");
        Hand h = new Hand("{\"clipboard_history\":true}");
        h.press("Search");
        var field = (EditText) h.find("Search settings");
        assertTrue("it can be written in at once", field.hasFocus() && Shadows.shadowOf(h.screen.get().getSystemService(InputMethodManager.class)).isSoftInputVisible());
        for (String words : new String[] {"pass", "sensitive"}) field.setText(words);
        Hand.settle();
        assertTrue("the field keeps its place while the rows come and go", field.hasFocus() && field.isAttachedToWindow());
        h.press("Open Clipboard");
        assertFalse("a page without a field needs no keyboard", Shadows.shadowOf(h.screen.get().getSystemService(InputMethodManager.class)).isSoftInputVisible());
        ScrollView page = h.screen.get().findViewById(R.id.page);
        View row = h.find("Sensitive copies");
        assertTrue(page.getScrollY() > 0 && top(row) >= top(page) && top(row) + row.getHeight() <= top(page) + page.getHeight());
        h.press("Back");
        assertNotNull(h.names().toString(), h.find("Sensitive copies"));
        assertEquals("sensitive", ((EditText) h.find("Search settings")).getText().toString());
    }

    @Test public void whoeverUsesHyvelTriesTheRealOne() throws Exception {
        var app = RuntimeEnvironment.getApplication();
        var hyvel = new InputMethodInfo(app.getPackageName(), "supply.notes.devkeyboard.KeyboardService", "Hyvel", null);
        var keyboards = Shadows.shadowOf(app.getSystemService(InputMethodManager.class));
        keyboards.setEnabledInputMethodInfoList(List.of(hyvel));
        Hand h = new Hand("{}");
        assertNotNull(h.names().toString(), h.find("Switch to Hyvel"));
        h.press("Switch to Hyvel");
        Settings.Secure.putString(app.getContentResolver(), Settings.Secure.DEFAULT_INPUT_METHOD, hyvel.getId());
        // Android's list is gone, and this window has the focus again.
        h.screen.get().onWindowFocusChanged(true);
        Hand.settle();
        assertNull(h.names().toString(), h.find("Switch to Hyvel"));
        h.press("Typing");
        h.press("Try keys");
        assertTrue(h.find("Try keys") instanceof EditText e && e.hasFocus() && keyboards.isSoftInputVisible());
        h.press("Hide keys");
        assertFalse(keyboards.isSoftInputVisible());
        assertFalse(h.find("Try keys") instanceof EditText);
    }

    /** Whatever is pressed, nothing breaks, everything has a name, and nothing is too small to hit. */
    @Test public void anyoneCanPressAnything() throws Exception {
        for (int seed = 1; seed <= 6; seed++) {
            RuntimeEnvironment.setQualifiers(seed % 2 == 0 ? "w884dp-h840dp" : "w411dp-h891dp");
            RuntimeEnvironment.setFontScale(seed % 3 == 0 ? 2 : 1);
            Hand h = new Hand("{\"languages\":[\"en\",\"sv\",\"ja\"],\"gif_search\":true,\"clipboard_history\":true}");
            Random r = new Random(seed);
            for (int step = 0; step < 150; step++) {
                List<View> all = new ArrayList<>(), press = new ArrayList<>();
                Hand.each(h.root(), all);
                float d = h.root().getResources().getDisplayMetrics().density;
                for (View v : all) if (v.isClickable() && v.isEnabled() && v.getHeight() > 0) {
                    assertFalse("a " + v.getClass() + " without a name among " + h.names(), Hand.name(v).isEmpty());
                    boolean cap = Hand.name(v).startsWith("Hold ") || Hand.name(v).startsWith("Replace ");
                    if (h.root() == h.screen.get().getWindow().getDecorView()) assertTrue(Hand.name(v) + " is " + v.getWidth() / d + " by " + v.getHeight() / d, v.getHeight() / d >= 43.5 && (cap || v.getWidth() / d >= 43.5));
                    press.add(v);
                }
                View v = press.get(r.nextInt(press.size()));
                if (v instanceof EditText e) e.setText(new String[] {"", "=>", "nord", "x y"}[r.nextInt(4)]); else v.performClick();
                org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
                if (r.nextInt(12) == 0) h.screen.get().onBackPressed();
                if (h.screen.get().isFinishing()) break;
            }
            h.screen.pause().stop().destroy();
        }
    }
}
