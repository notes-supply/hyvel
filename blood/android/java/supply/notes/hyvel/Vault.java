package supply.notes.hyvel;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.KeyStore;
import java.util.Arrays;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Files only this app on this phone can open: AES-GCM under a key that never leaves the Keystore. Each is bound to its
 * name and to `with`, so one can't stand in for another and an API key opens only for the endpoint it was saved for.
 */
final class Vault {
    private final Context c;

    Vault(Context c) { this.c = c; }

    private File dir() {
        Moving.in(c, this);
        File dir = new File(c.getNoBackupFilesDir(), "vault");
        if (dir.mkdirs()) try { Errands.settle(dir.getParentFile()); } catch (IOException e) { /* It is there, only not safe from a power cut yet. */ }
        return dir;
    }

    private static synchronized Key key() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        Key old = store.getKey("hyvel-vault", null);
        if (old != null) return old;
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder("hyvel-vault", KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build());
        return g.generateKey();
    }

    File file(String name) { return new File(dir(), name); }

    /** The whole file or, if anything fails, what was there before. */
    void write(String name, String with, byte[] plain, int length) throws IOException {
        File part = file(name + ".part");
        try (FileOutputStream out = new FileOutputStream(part)) {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, key());
            c.updateAAD((name + '\0' + with).getBytes(StandardCharsets.UTF_8));
            out.write(c.getIV());
            out.write(c.doFinal(plain, 0, length));
            out.getFD().sync();
        } catch (GeneralSecurityException e) { throw new IOException(e); }
        Errands.move(part, file(name));
    }

    /** Null when there is none; fails when it can't be opened. */
    byte[] read(String name, String with) throws IOException {
        if (!file(name).exists()) return null;
        byte[] sealed = Files.readAllBytes(file(name).toPath());
        try {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, sealed, 0, 12));
            c.updateAAD((name + '\0' + with).getBytes(StandardCharsets.UTF_8));
            return c.doFinal(sealed, 12, sealed.length - 12);
        } catch (GeneralSecurityException | IllegalArgumentException e) { throw new IOException(e); }
    }

    /** The files whose names start like this, in order. One that was still being written when the app ended is none. */
    File[] all(String start) {
        File[] found = dir().listFiles((d, name) -> name.startsWith(start) && !name.endsWith(".part"));
        if (found == null) return new File[0];
        Arrays.sort(found);
        return found;
    }

    void drop(String start) throws IOException { for (File f : all(start)) Files.delete(f.toPath()); }
}
