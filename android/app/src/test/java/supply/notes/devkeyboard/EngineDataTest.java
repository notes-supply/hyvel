package supply.notes.devkeyboard;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertThrows;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileNotFoundException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.HashMap;
import java.util.Map;

import org.junit.Test;

/** The typing models are unpacked only when they match their SHA256SUMS; a bad copy is never loaded. */
public class EngineDataTest {
    private static String sha(byte[] b) throws Exception {
        StringBuilder sb = new StringBuilder();
        for (byte x : MessageDigest.getInstance("SHA-256").digest(b)) sb.append(String.format("%02x", x & 0xff));
        return sb.toString();
    }

    private static EngineData.Source source(Map<String, byte[]> a) {
        return p -> {
            byte[] b = a.get(p);
            if (b == null) throw new FileNotFoundException(p);
            return new ByteArrayInputStream(b);
        };
    }

    @Test
    public void typingModelsInstallOnceVerifiedAndABadCopyLeavesNothing() throws Exception {
        File root = Files.createTempDirectory("typing").toFile();
        File old = new File(root, "0123456789abcdef");
        old.mkdirs();
        byte[] model = "model".getBytes(StandardCharsets.UTF_8);
        Map<String, byte[]> a = new HashMap<>();
        a.put("en.hextm", model);
        a.put("SHA256SUMS", (sha(model) + "  en.hextm\n").getBytes(StandardCharsets.UTF_8));
        File dir = EngineData.install(source(a), root, "SHA256SUMS");
        assertArrayEquals(model, Files.readAllBytes(new File(dir, "en.hextm").toPath()));
        assertFalse("older version removed", old.exists());
        // A healthy cache needs only the manifest from the APK.
        a.remove("en.hextm");
        assertEquals(dir, EngineData.install(source(a), root, "SHA256SUMS"));

        a.put("en.hextm", "other".getBytes(StandardCharsets.UTF_8));
        a.put("SHA256SUMS", (sha(model) + " *en.hextm\n").getBytes(StandardCharsets.UTF_8));
        File other = Files.createTempDirectory("typing").toFile();
        assertThrows(java.io.IOException.class, () -> EngineData.install(source(a), other, "SHA256SUMS"));
        String[] left = other.list();
        assertEquals(0, left == null ? 0 : left.length);
    }

    @Test
    public void aDamagedCachedModelIsRepairedFromTheApkBeforeLoadingThePair() throws Exception {
        File root = Files.createTempDirectory("repair").toFile();
        byte[] model = "HXTM".getBytes(StandardCharsets.UTF_8);
        byte[] kana = "日本語".getBytes(StandardCharsets.UTF_8);
        Map<String, byte[]> files = new HashMap<>();
        files.put("en.hextm", model);
        files.put("ja.kana", kana);
        files.put("SHA256SUMS", (sha(model) + "  en.hextm\n" + sha(kana) + "  ja.kana\n")
                .getBytes(StandardCharsets.UTF_8));
        File dir = EngineData.install(source(files), root, "SHA256SUMS", "en", "ja");
        var english = new File(dir, "en.hextm").toPath();
        var japanese = new File(dir, "ja.kana").toPath();
        Files.write(english, new byte[model.length]);
        EngineData.install(source(files), root, "SHA256SUMS", "en", "ja");
        assertArrayEquals(model, Files.readAllBytes(english));
        Files.delete(japanese);
        EngineData.install(source(files), root, "SHA256SUMS", "en", "ja");
        assertArrayEquals(kana, Files.readAllBytes(japanese));
        Files.write(english, new byte[0]);
        files.put("en.hextm", new byte[model.length]);
        assertThrows(java.io.IOException.class,
                () -> EngineData.install(source(files), root, "SHA256SUMS", "en", "ja"));
        assertFalse(dir.exists());
    }

    @Test
    public void onlySelectedAssetsAreReadAndOrderDoesNotInvalidateThem() throws Exception {
        File root = Files.createTempDirectory("selected").toFile();
        Map<String, byte[]> files = new HashMap<>();
        StringBuilder manifest = new StringBuilder();
        for (String name : new String[] {"en.hextm", "en.valid", "en.spellings", "fr.hextm", "sv.hextm", "ja.kana", "zh.pinyin", "never-suggest.tsv"}) {
            byte[] data = name.getBytes(StandardCharsets.UTF_8);
            manifest.append(sha(data)).append("  ").append(name).append('\n');
            if (!name.startsWith("sv.")) files.put(name, data);
        }
        files.put("SHA256SUMS", manifest.toString().getBytes(StandardCharsets.UTF_8));
        File dir = EngineData.install(source(files), root, "SHA256SUMS", "en", "fr");
        assertEquals(5, dir.list().length);
        files.remove("en.hextm");
        assertEquals(dir, EngineData.install(source(files), root, "SHA256SUMS", "fr", "en"));
        File other = EngineData.install(source(files), root, "SHA256SUMS", "fr", "ko");
        assertFalse(dir.exists());
        assertEquals(2, other.list().length);
        assertThrows(java.io.IOException.class, () -> EngineData.install(source(files), root, "SHA256SUMS", "sv"));
        assertArrayEquals(files.get("fr.hextm"), Files.readAllBytes(new File(other, "fr.hextm").toPath()));
        File both = EngineData.install(source(files), root, "SHA256SUMS", "ja", "ko", "zh", "fr", "fr");
        assertEquals(4, both.list().length);
        assertEquals(both, EngineData.install(source(files), root, "SHA256SUMS", "fr", "zh", "ja"));
        assertArrayEquals(files.get("ja.kana"), Files.readAllBytes(new File(both, "ja.kana").toPath()));
        assertArrayEquals(files.get("zh.pinyin"), Files.readAllBytes(new File(both, "zh.pinyin").toPath()));
    }

    @Test
    public void languageSearchKeepsNativeNamesAndPutsAnExactCodeFirst() {
        String[] pairs = {"nl", "Dutch · Nederlands", "de", "German · Deutsch", "ko", "Korean · 한국어"};
        assertEquals(java.util.List.of(0, 2, 4), TypingLanguage.matchingRows(pairs, ""));
        assertEquals(java.util.List.of(2, 0), TypingLanguage.matchingRows(pairs, " DE "));
        assertEquals(java.util.List.of(4), TypingLanguage.matchingRows(pairs, "한국"));
        assertEquals(java.util.List.of(), TypingLanguage.matchingRows(pairs, "xyz"));
    }

    @Test
    public void localesShareOnlyTheIntendedModels() throws Exception {
        assertEquals("ja", TypingLanguage.localeCode(java.util.Locale.JAPAN));
        assertEquals("zh", TypingLanguage.localeCode(java.util.Locale.SIMPLIFIED_CHINESE));
        assertEquals("en", TypingLanguage.localeCode(java.util.Locale.TRADITIONAL_CHINESE));
        assertEquals("en", TypingLanguage.localeCode(java.util.Locale.forLanguageTag("zh-Hant")));
        assertEquals("en-GB", TypingLanguage.localeCode(java.util.Locale.UK));
        assertEquals("en", TypingLanguage.localeCode(java.util.Locale.US));
        assertEquals("fr-CA", TypingLanguage.localeCode(java.util.Locale.CANADA_FRENCH));
        assertEquals("nb", TypingLanguage.localeCode(java.util.Locale.forLanguageTag("no")));
        var languages = TypingLanguage.parse(new org.json.JSONArray("""
                [{"code":"ko","name":"Korean","native":"한국어","model":null},
                 {"code":"en-GB","name":"English (UK)","native":"English (UK)","model":"en"},
                 {"code":"es","name":"Spanish","native":"Español","model":"es"}]
                """));
        assertEquals("en", languages.get(0).asset());
        assertEquals("ko", languages.get(1).asset());
        assertEquals("Korean · 한국어", languages.get(1).label());
        assertEquals("English (UK)", languages.get(0).label());
        assertEquals("Spanish · Español", languages.get(2).label());
    }
}
