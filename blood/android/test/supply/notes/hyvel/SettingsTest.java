package supply.notes.hyvel;

import static org.junit.Assert.*;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Rect;
import android.net.Uri;
import android.provider.Settings;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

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

    /** Every test is another phone. */
    @Before public void forget() { TypingLog.one = null; }

    @Test public void aSwitchIsStoredAndTurnsWhereItIs() throws Exception {
        Hand h = new Hand("{}");
        h.press("Words");
        assertNotNull(h.find("Share new words with it"));
        h.press("Learn new words");
        assertTrue(Hand.saved().contains("\"learn_words\":false"));
        assertFalse(h.on("Learn new words"));
        assertNull(h.find("Share new words with it"));
    }

    @Test public void aFingerScrollsPressesAndDrags() throws Exception {
        Hand h = new Hand("{}");
        h.press("Toolbar");
        Rect from = h.find("Move Clipboard down").at(), to = h.find("Move Redo down").at();
        h.drag(from.centerX(), from.top, to.centerX(), to.top);
        assertTrue(Hand.saved(), Hand.saved().contains("\"redo\",\"clipboard\""));
        Rect copy = h.find("Copy").at();
        h.drag(copy.centerX(), copy.centerY(), copy.centerX(), copy.centerY());
        assertFalse("a tap turns it off", h.on("Copy"));
        // Its name moves it too.
        h.press("Move Clipboard up");
        assertTrue(Hand.saved(), Hand.saved().contains("\"clipboard\",\"redo\""));
    }

    @Test public void aSwitchThatAsksStaysWhenTheAnswerIsNo() throws Exception {
        Hand h = new Hand("{\"clipboard_history\":true}");
        var pins = new Vault(RuntimeEnvironment.getApplication()).file("pins");
        java.nio.file.Files.writeString(pins.toPath(), "sealed");
        h.press("Clipboard");
        h.press("Clipboard history");
        assertNull("what is behind the question can't be used", h.find("Clipboard history"));
        h.press("Cancel");
        assertTrue(h.on("Clipboard history") && !Hand.saved().contains("false") && pins.exists());
        h.press("Clipboard history");
        h.press("Turn off and delete");
        assertFalse(h.on("Clipboard history"));
        assertEquals("{}", Hand.saved());
        assertFalse("also while the keyboard isn't running", pins.exists());
    }

    @Test public void aFieldIsWrittenInAndStoredOnceItIsLeft() throws Exception {
        Phoney.keystore(true);
        byte[] secret = "synthetic-key".getBytes();
        new Vault(RuntimeEnvironment.getApplication()).write("key", "https://api.openai.com/v1", secret, secret.length);
        Hand h = new Hand(CLOUD);
        h.press("Dictation");
        EditText field = h.write("Provider", "http://example.com");
        assertTrue(field.hasFocus() && Shadows.shadowOf(h.screen.get().getSystemService(InputMethodManager.class)).isSoftInputVisible());
        assertFalse("nothing is stored while someone writes", Hand.saved().contains("example"));
        field.onEditorAction(EditorInfo.IME_ACTION_DONE);
        Hand.settle();
        assertNull(h.field());
        assertFalse(Shadows.shadowOf(h.screen.get().getSystemService(InputMethodManager.class)).isSoftInputVisible());
        assertTrue(h.all().toString(), h.find("Provider").state().equals("http://example.com") && !Hand.saved().contains("example"));
        h.write("Provider", "https://example.com/v1");
        // Going on to something else leaves it.
        h.press("Keep final periods");
        Phoney.keystore(false);
        assertTrue(Hand.saved().contains("https://example.com/v1") && Hand.saved().contains("\"final_period\":false"));
    }

    @Test public void aScreenReaderMovesASliderAndHearsWhereItIs() throws Exception {
        Hand h = new Hand("{}");
        h.press("Sound and touch");
        Reader reader = h.page().reader;
        AccessibilityNodeInfo bar = reader.createAccessibilityNodeInfo(h.find("Strength").id());
        assertEquals("25%", bar.getStateDescription());
        assertEquals("android.widget.SeekBar", bar.getClassName());
        assertTrue(reader.performAction(h.find("Strength").id(), AccessibilityAction.ACTION_SCROLL_FORWARD.getId(), null));
        Hand.settle();
        assertEquals("30%", h.find("Strength").state());
        assertTrue(Hand.saved().contains("\"haptics\":30"));
        AccessibilityNodeInfo sound = reader.createAccessibilityNodeInfo(h.find("Key sound").id());
        assertTrue(sound.isCheckable() && sound.isChecked() && sound.getContentDescription().toString().startsWith("Key sound\n"));
        assertTrue(h.all().stream().anyMatch(n -> n.role() == Reader.Role.Heading && n.name().equals("Sound and touch")));
    }

    @Test public void newsIsSaidWhenItIsNewsAndNotWhenItOnlyMoved() throws Exception {
        java.nio.file.Files.writeString(Lexicon.file(RuntimeEnvironment.getApplication()).toPath(), "{\"version\":2,\"accepted\":{\"github\":{\"display\":\"GitHub\",\"count\":1,\"origin\":\"saved\"}}}");
        RuntimeEnvironment.setQualifiers("w411dp-h500dp");
        var ears = Shadows.shadowOf(RuntimeEnvironment.getApplication().getSystemService(android.view.accessibility.AccessibilityManager.class));
        ears.setEnabled(true);
        Hand h = new Hand("{}");
        h.press("Words");
        assertTrue(h.says("1 word"));
        int before = said(ears).size();
        Rect page = new Rect();
        h.page().getGlobalVisibleRect(page);
        h.drag(page.centerX(), page.bottom - 60, page.centerX(), page.bottom - 90);
        assertEquals(said(ears).toString(), before, said(ears).size());
        h.press("Add");
        h.write("Word or name", "Quivora");
        h.press("Add");
        h.press("Back");
        assertTrue(said(ears).toString(), said(ears).contains("2 words"));
    }

    private static List<String> said(org.robolectric.shadows.ShadowAccessibilityManager ears) {
        return ears.getSentAccessibilityEvents().stream().filter(e -> e.getEventType() == android.view.accessibility.AccessibilityEvent.TYPE_ANNOUNCEMENT).map(e -> String.join("", e.getText())).toList();
    }

    @Test public void aFieldThatScrolledBehindTheHeadLeavesItsButtonsAlone() throws Exception {
        RuntimeEnvironment.setQualifiers("w411dp-h260dp");
        Hand h = new Hand("{\"gif_search\":true}");
        h.press("Toolbar");
        h.press("API key");
        EditText field = h.field();
        Rect button = h.find("Try keys").at(), page = new Rect();
        h.page().getGlobalVisibleRect(page);
        // Until the field, which Android lays over the page, is right under the button.
        for (int i = 0; i < 40 && field.getTranslationY() > button.centerY() - field.getHeight() / 2f; i++) h.drag(page.centerX(), page.bottom - 60, page.centerX(), page.bottom - 90);
        float x = button.centerX(), y = button.centerY();
        assertTrue(field.getTranslationY() + " by " + field.getHeight() + " at " + button, field.getTranslationY() < y && field.getTranslationY() + field.getHeight() > y && field.getTranslationX() + field.getWidth() > x);
        for (int phase : new int[] {MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP}) h.root().dispatchTouchEvent(MotionEvent.obtain(0, 20, phase, x, y, 0));
        Hand.settle();
        assertNotNull(h.names().toString(), h.find("Hide keys"));
    }

    @Test public void tabLeavesAFieldAndGoesOnFromThere() throws Exception {
        Hand h = new Hand(CLOUD);
        h.press("Dictation");
        h.write("Provider", "https://example.com/v1");
        for (int phase : new int[] {KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP}) h.screen.get().dispatchKeyEvent(new KeyEvent(phase, KeyEvent.KEYCODE_TAB));
        Hand.settle();
        assertNull(h.field());
        assertTrue(Hand.saved(), Hand.saved().contains("https://example.com/v1"));
    }

    @Test public void theKeyboardToTryTypesIntoItsLine() throws Exception {
        Hand h = new Hand("{\"theme\":\"nord\"}");
        h.press("Look");
        h.press("Try keys");
        List<View> all = new ArrayList<>();
        Hand.each(h.root(), all);
        View keys = all.stream().filter(v -> v instanceof Surface && v != h.page()).findFirst().get();
        EditText line = h.field();
        // The keys are laid out as they are drawn.
        keys.draw(new android.graphics.Canvas(android.graphics.Bitmap.createBitmap(keys.getWidth(), keys.getHeight(), android.graphics.Bitmap.Config.ARGB_8888)));
        float d = keys.getResources().getDisplayMetrics().density;
        // The middle of "a", at the left of the second letter row.
        for (int phase : new int[] {MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP}) keys.dispatchTouchEvent(MotionEvent.obtain(0, 20, phase, 40 * d, 96 * d + (keys.getHeight() - 96 * d) * .5f, 0));
        assertEquals("a", line.getText().toString());
        assertTrue(line.hasFocus());
        // Out of the line with Tab, and on to the page.
        h.screen.get().dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_TAB));
        assertFalse(line.hasFocus());
        h.press("Hide keys");
        assertFalse(keys.isAttachedToWindow());
    }

    @Test public void turningOrUnfoldingKeepsThePageItsDialogAndWhatIsBeingWritten() throws Exception {
        Hand h = new Hand("{}");
        h.press("Typing");
        h.press("Symbols on the keys");
        h.press("Hold q, now %");
        h.write("One to three punctuation marks", "=>");
        RuntimeEnvironment.setQualifiers("w884dp-h840dp-night");
        h.screen.recreate().visible();
        Hand.settle();
        assertEquals("=>", h.field().getText().toString());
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
        h.write("API key", "synthetic-key");
        h.press("Save key");
        assertEquals("a secret is never read out", "", h.find("API key").state());
        h.press("API key");
        assertEquals("synthetic-key", h.field().getText().toString());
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
        h.press("Record a typing log");
        assertFalse(app.getSharedPreferences("hyvel-dataset", 0).getBoolean("enabled", false));
        h.press("Start recording");
        assertTrue(h.on("Record a typing log") && app.getSharedPreferences("hyvel-dataset", 0).getBoolean("enabled", false));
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
        h.write("From line", "7");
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
            Reader.Node cancel = h.find("Cancel");
            assertNotNull(h.names().toString(), cancel);
            if (stops) h.page().reader.performAction(cancel.id(), AccessibilityNodeInfo.ACTION_CLICK, null);
            gate.countDown();
            Hand.settle();
            assertNotNull(h.names().toString(), h.find("Other choices"));
            assertFalse(new java.io.File(inside, "import.part").exists());
        }
    }

    @Test public void whatIsFoundWorksThereAndIsInViewOnItsPage() throws Exception {
        RuntimeEnvironment.setQualifiers("w411dp-h500dp");
        Hand h = new Hand("{\"clipboard_history\":true}");
        h.press("Search settings");
        EditText field = h.field();
        var keyboards = Shadows.shadowOf(h.screen.get().getSystemService(InputMethodManager.class));
        assertTrue("it can be written in at once", field.hasFocus() && keyboards.isSoftInputVisible());
        for (String words : new String[] {"pass", "sensitive"}) field.setText(words);
        Hand.settle();
        assertTrue("the field stays while the rows come and go", field.hasFocus() && field.isAttachedToWindow() && h.field() == field);
        h.press("Open Clipboard");
        assertFalse("a page without a field needs no keyboard", keyboards.isSoftInputVisible());
        assertTrue(h.find("Sensitive copies").seen() && !h.find("Clipboard history").seen());
        h.press("Back");
        assertNotNull(h.names().toString(), h.find("Sensitive copies"));
        assertEquals("sensitive", h.find("Search settings").state());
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
        assertTrue(h.field().hasFocus() && keyboards.isSoftInputVisible());
        h.press("Hide keys");
        assertFalse(keyboards.isSoftInputVisible());
        assertNull(h.field());
    }

    /** Whatever is pressed, nothing breaks, and everything has a name. How large things are is tested in Blood. */
    @Test public void anyoneCanPressAnything() throws Exception {
        for (int seed = 1; seed <= 6; seed++) {
            RuntimeEnvironment.setQualifiers(seed % 2 == 0 ? "w884dp-h840dp" : "w411dp-h891dp");
            RuntimeEnvironment.setFontScale(seed % 3 == 0 ? 2 : 1);
            Hand h = new Hand("{\"languages\":[\"en\",\"sv\",\"ja\"],\"gif_search\":true,\"clipboard_history\":true}");
            Random r = new Random(seed);
            for (int step = 0; step < 150; step++) {
                List<Reader.Node> press = new ArrayList<>();
                for (Reader.Node n : h.all()) if (!n.fixed() && !n.role().reads()) {
                    assertFalse("a " + n.role() + " without a name among " + h.names(), n.name().isEmpty());
                    press.add(n);
                }
                EditText e = h.field();
                if (e != null && r.nextInt(3) > 0) e.setText(new String[] {"", "=>", "nord", "x y"}[r.nextInt(4)]);
                else h.page().reader.performAction(press.get(r.nextInt(press.size())).id(), AccessibilityNodeInfo.ACTION_CLICK, null);
                org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle();
                if (r.nextInt(12) == 0) h.screen.get().onBackPressed();
                if (h.screen.get().isFinishing()) break;
            }
            h.screen.pause().stop().destroy();
        }
    }
}
