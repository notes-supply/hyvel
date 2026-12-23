package supply.notes.devkeyboard;

import org.junit.Before;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;

import static org.junit.Assert.*;

public class ClipboardFilesTest {
    @Rule public TemporaryFolder tmp = new TemporaryFolder();
    private static final String LIST = "[{\"text\":\"synthetic sample\",\"at\":123}]";
    private final CountDownLatch writing = new CountDownLatch(1), resume = new CountDownLatch(1);
    private File recent, pins;
    private ClipboardFiles files;
    private boolean pause, fail, keyless;
    private int forgotten;

    private ClipboardFiles.Sealed sealed(String name, File file, SecretKey key) {
        VoiceRecoveryFiles.Metadata record = new VoiceRecoveryFiles.Metadata() {
            @Override public byte[] read() throws IOException {
                try (FileInputStream in = new FileInputStream(file)) { return in.readAllBytes(); }
            }
            @Override public void write(byte[] bytes) throws IOException {
                if (pause) {
                    writing.countDown();
                    try {
                        if (!resume.await(5, TimeUnit.SECONDS)) throw new IOException();
                    } catch (InterruptedException e) { throw new IOException(e); }
                }
                if (fail) throw new IOException("Synthetic failure");
                Files.write(file.toPath(), bytes);
            }
            @Override public void delete() throws IOException { Files.deleteIfExists(file.toPath()); }
            @Override public void setAside() throws IOException {
                Files.move(file.toPath(), new File(file.getPath() + ".unreadable").toPath());
            }
        };
        return new ClipboardFiles.Sealed(name, name.startsWith("pinned"), () -> record, () -> {
            if (keyless) throw new java.security.KeyStoreException("Synthetic failure");
            return key;
        }, () -> forgotten++);
    }

    @Before public void setup() throws Exception {
        KeyGenerator generator = KeyGenerator.getInstance("AES");
        generator.init(256);
        SecretKey key = generator.generateKey();
        pins = new File(tmp.getRoot(), "pins");
        recent = new File(tmp.getRoot(), "recent");
        // Even with the very same key, the associated data must reject a swap.
        files = new ClipboardFiles(sealed("pinned-clips", pins, key), sealed("recent-clips", recent, key));
    }

    private String[] read() throws Exception {
        CompletableFuture<String[]> result = new CompletableFuture<>();
        files.load((p, r) -> result.complete(new String[]{p, r}));
        return result.get(5, TimeUnit.SECONDS);
    }

    @Test public void onlySealedRecentsReachStorageAndTamperingDropsThem() throws Exception {
        files.recents(LIST);
        assertEquals(LIST, read()[1]);
        byte[] bytes = Files.readAllBytes(recent.toPath());
        assertFalse(new String(bytes, StandardCharsets.ISO_8859_1).contains("synthetic sample"));
        bytes[bytes.length - 1] ^= 1;
        Files.write(recent.toPath(), bytes);
        assertEquals("[]", read()[1]);
        assertFalse(recent.exists());
    }

    @Test public void aPinCannotBeSubstitutedForARecentOrViceVersa() throws Exception {
        files.pins("[\"pin\"]");
        files.recents(LIST);
        assertArrayEquals(new String[]{"[\"pin\"]", LIST}, read());
        byte[] bytes = Files.readAllBytes(recent.toPath());
        Files.write(recent.toPath(), Files.readAllBytes(pins.toPath()));
        Files.write(pins.toPath(), bytes);
        assertArrayEquals(new String[]{"[]", "[]"}, read());
    }

    @Test public void wipeAfterPendingSaveWins() throws Exception {
        pause = true;
        files.recents(LIST);
        try {
            assertTrue(writing.await(5, TimeUnit.SECONDS));
            files.recents("[]");
        } finally { resume.countDown(); }
        assertEquals("[]", read()[1]);
        assertFalse(recent.exists());
    }

    @Test public void aKeystoreOrStorageFaultNeverCostsAPin() throws Exception {
        files.pins("[\"pin\"]");
        assertEquals("[\"pin\"]", read()[0]);
        fail = true;
        files.pins("[\"new\",\"pin\"]");
        assertEquals("[\"pin\"]", read()[0]);
        fail = false;
        byte[] sealed = Files.readAllBytes(pins.toPath());
        keyless = true;
        assertEquals("[]", read()[0]);
        assertArrayEquals(sealed, Files.readAllBytes(new File(tmp.getRoot(), "pins.unreadable").toPath()));
        assertEquals(0, forgotten);
        files.pins("[]"); // deliberate: without the key, the file set aside cannot come back
        read();
        assertEquals(1, forgotten);
    }

    @Test public void failedReplacementCannotRestoreThePreviousExpiry() throws Exception {
        files.recents(LIST);
        assertEquals(LIST, read()[1]);
        fail = true;
        files.recents("[\"replacement\"]");
        assertEquals("[]", read()[1]);
        assertFalse(recent.exists());
    }
}
