package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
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
            job.cancel();
            job.install(new ByteArrayInputStream(bytes), dir);
            assertFalse(model.ready(dir));
            new SpeechModel.Download(model).importFile(new ByteArrayInputStream(bytes), dir);
            assertTrue(model.usable(dir));
            assertArrayEquals(bytes, Files.readAllBytes(model.file(dir).toPath()));
            assertTrue(model.file(dir).delete());
            assertFalse(model.usable(dir));
        } finally { EngineData.deleteTree(dir); }
    }

    @Test public void startupOnlyReclaimsAbandonedSpeechPartials() throws Exception {
        File dir = Files.createTempDirectory("speech").toFile();
        try {
            for (String name : new String[]{"whisper.part", "speech-1234.part", "other.part", "speech-notes"}) {
                assertTrue(new File(dir, name).createNewFile());
            }
            assertTrue(SpeechModel.TINY.file(dir).createNewFile());
            SpeechModel.Download.removeInterrupted(dir);
            assertFalse(new File(dir, "whisper.part").exists());
            assertFalse(new File(dir, "speech-1234.part").exists());
            assertTrue(new File(dir, "other.part").exists());
            assertTrue(new File(dir, "speech-notes").exists());
            assertTrue(SpeechModel.TINY.file(dir).exists());
        } finally { EngineData.deleteTree(dir); }
    }

    private static void waitFor(CountDownLatch latch) throws IOException {
        try {
            if (!latch.await(5, TimeUnit.SECONDS)) throw new IOException("timed out");
        } catch (InterruptedException e) { throw new IOException(e); }
    }

    @Test public void importedWeightsArePrivateUntilValidationAndCanBeCancelledDuringIt() throws Exception {
        File dir = Files.createTempDirectory("speech").toFile();
        byte[] bytes = {1, 2, 3};
        String hash = EngineData.hex(MessageDigest.getInstance("SHA-256").digest(bytes));
        SpeechModel model = new SpeechModel("local-base.en-3-" + hash, "Whisper Base", 3, hash,
                null, new SpeechModel.WhisperFile(true, false));
        CountDownLatch checking = new CountDownLatch(1), stop = new CountDownLatch(1);
        CountDownLatch release = new CountDownLatch(1), done = new CountDownLatch(1);
        try {
            assertFalse(SpeechModel.Download.start(model, dir, null));
            assertTrue(SpeechModel.Download.fromFile(dir, job -> new ByteArrayInputStream(bytes) {
                @Override public void close() { done.countDown(); }
            }, (job, file, digest) -> {
                if (!hash.equals(digest) || !java.util.Arrays.equals(bytes, Files.readAllBytes(file.toPath())))
                    throw new IOException();
                if (!job.onCancel(stop::countDown)) throw new IOException();
                checking.countDown();
                waitFor(release);
                return model;
            }));
            waitFor(checking);
            assertFalse(model.ready(dir));
            assertEquals(1, dir.list().length);
            var old = SpeechModel.Download.latest;
            assertFalse(SpeechModel.Download.start(SpeechModel.TINY, dir, null));
            old.cancel();
            waitFor(stop);
            assertTrue(old.complete);
            assertNull(old.installed);
            assertEquals(0, dir.list().length);

            CountDownLatch installed = new CountDownLatch(1);
            assertTrue(SpeechModel.Download.fromFile(dir, job -> new ByteArrayInputStream(bytes) {
                @Override public void close() { installed.countDown(); }
            }, (job, file, digest) -> model));
            waitFor(installed);
            assertSame(model, SpeechModel.Download.latest.installed);
            assertTrue(model.englishOnly());
            assertTrue(model.ready(dir));
            release.countDown();
            waitFor(done);
            assertNull(old.installed);
            assertArrayEquals(bytes, Files.readAllBytes(model.file(dir).toPath()));
            assertEquals(1, dir.list().length);
        } finally {
            release.countDown();
            EngineData.deleteTree(dir);
        }
    }

    @Test public void cancelFreesTheSlotEvenWhenFilesIgnoresCancelDuringOpenOrRead() throws Exception {
        byte[] bytes = {1, 2, 3};
        SpeechModel model = new SpeechModel("test", "Test", 3,
                EngineData.hex(MessageDigest.getInstance("SHA-256").digest(bytes)), "");
        for (boolean opening : new boolean[]{true, false}) {
            File dir = Files.createTempDirectory("speech").toFile();
            CountDownLatch blocked = new CountDownLatch(1), stop = new CountDownLatch(1);
            CountDownLatch released = new CountDownLatch(1), done = new CountDownLatch(1);
            try {
                assertTrue(SpeechModel.Download.start(model, dir, job -> {
                    if (opening) {
                        job.onCancel(stop::countDown);
                        blocked.countDown();
                        waitFor(released);
                    }
                    return new java.io.InputStream() {
                        boolean sent;
                        @Override public int read() { throw new AssertionError(); }
                        @Override public int read(byte[] b, int offset, int len) throws IOException {
                            if (!sent) {
                                System.arraycopy(bytes, 0, b, offset, bytes.length);
                                sent = true;
                                return bytes.length;
                            }
                            blocked.countDown();
                            waitFor(released);
                            return -1;
                        }
                        @Override public void close() {
                            if (released.getCount() > 0) stop.countDown();
                            else done.countDown();
                        }
                    };
                }));
                waitFor(blocked);
                var previous = SpeechModel.Download.latest;
                if (!opening) assertEquals(bytes.length, dir.listFiles()[0].length());
                previous.cancel();
                assertTrue(previous.complete);
                waitFor(stop);
                assertEquals("release partial storage before retry", 0, dir.list().length);
                // A second attempt can finish before the uncooperative provider returns.
                CountDownLatch installed = new CountDownLatch(1);
                assertTrue(SpeechModel.Download.start(model, dir, job -> new ByteArrayInputStream(bytes) {
                    @Override public void close() { installed.countDown(); }
                }));
                waitFor(installed);
                assertTrue(model.ready(dir));
                assertTrue(model.file(dir).delete());
                released.countDown();
                waitFor(done);
                assertFalse(model.ready(dir));
                assertNull(previous.error);
                assertEquals(0, dir.list().length);
            } finally {
                released.countDown();
                EngineData.deleteTree(dir);
            }
        }
    }
}
