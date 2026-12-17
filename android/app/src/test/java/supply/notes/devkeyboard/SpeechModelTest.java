package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.security.MessageDigest;
import org.junit.Test;

public class SpeechModelTest {
    @Test public void languageRowsHaveNativeNamesAndKeepTheModelToken() throws Exception {
        String[] options = SpeechLanguages.options(new org.json.JSONArray(
                "[\"auto\",\"zh\",\"de\",\"en_sv\",\"ko\",\"ja\",\"jw\"]"));
        assertArrayEquals(new String[]{"auto","Detect automatically","en_sv","English and Swedish"},
                java.util.Arrays.copyOf(options, 4));
        assertEquals("zh", options[4]);
        assertTrue(options[5].contains("中文"));
        assertEquals("de", options[6]);
        assertTrue(options[7].contains("Deutsch"));
        assertEquals("ja", options[8]);
        assertTrue(options[9].contains("日本語"));
        assertEquals("jw", options[10]);
        assertTrue(options[11].contains("Javanese"));
        assertTrue(options[13].contains("한국어"));
    }

    @Test public void localChoicesRequireTheirOwnVerifiedFile() throws Exception {
        File dir = Files.createTempDirectory("speech").toFile();
        try {
            assertNull(SpeechModel.find("cloud"));
            assertNull(SpeechModel.find("../tiny"));
            assertEquals("16.9 MB", SpeechModel.WHISTLE.megabytes());
            for (SpeechModel m : SpeechModel.LOCAL) {
                assertSame(m, SpeechModel.find(m.id()));
                assertFalse(m.ready(dir));
                assertTrue(m.digest().matches("[0-9a-f]{64}"));
                assertTrue(m.path().matches(".+/resolve/[0-9a-f]{40}/[^/]+"));
                var job = new SpeechModel.Download(m);
                assertThrows(IOException.class, () -> job.importFile(new ByteArrayInputStream(new byte[]{1,2}), dir));
                assertFalse(m.ready(dir));
            }
            // An APK or file name never vouches for the weights.
            var bad = new java.io.ByteArrayOutputStream();
            try (var zip = new java.util.zip.ZipOutputStream(bad)) {
                zip.putNextEntry(new java.util.zip.ZipEntry("assets/whisper-tiny.bin"));
                zip.write(new byte[]{1, 2, 3});
            }
            var job = new SpeechModel.Download(SpeechModel.TINY);
            assertThrows(IOException.class, () -> job.importFile(new ByteArrayInputStream(bad.toByteArray()), dir));
            assertEquals(0, dir.list().length);
        } finally { EngineData.deleteTree(dir); }
    }

    @Test public void onlyCompleteVerifiedWeightsBecomeAvailable() throws Exception {
        File dir = Files.createTempDirectory("speech").toFile();
        byte[] bytes = {1, 2, 3};
        SpeechModel model = new SpeechModel("test", "Test", 3,
                EngineData.hex(MessageDigest.getInstance("SHA-256").digest(bytes)), "");
        SpeechModel.Download job = new SpeechModel.Download(model);
        try {
            for (byte[] bad : new byte[][]{{1, 2}, {1, 2, 3, 4}, {1, 2, 4}}) {
                assertThrows(IOException.class, () -> job.install(new ByteArrayInputStream(bad), dir));
                assertFalse(model.ready(dir));
                assertEquals(0, dir.list().length);
            }
            job.cancelled = true;
            job.install(new ByteArrayInputStream(bytes), dir);
            assertFalse(model.ready(dir));
            job.cancelled = false;
            job.importFile(new ByteArrayInputStream(bytes), dir);
            assertTrue(model.ready(dir));
            assertArrayEquals(bytes, Files.readAllBytes(model.file(dir).toPath()));
        } finally { EngineData.deleteTree(dir); }
    }
}
