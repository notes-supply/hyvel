package supply.notes.hyvel;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.GeneralSecurityException;
import java.security.Key;
import java.security.KeyStore;
import java.security.ProviderException;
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

    static KeyStore keys() throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        return store;
    }

    private static synchronized Key key() throws GeneralSecurityException, IOException {
        Key old = keys().getKey("hyvel-vault", null);
        if (old != null) return old;
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder("hyvel-vault", KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build());
        return g.generateKey();
    }

    File file(String name) { return new File(dir(), name); }

    /** The whole file or, if anything fails, what was there before. */
    void write(String name, String with, byte[] plain, int length) throws IOException {
        try {
            byte[] bytes = seal(key(), name + '\0' + with, plain, length);
            Errands.replace(file(name + ".part"), file(name), ByteBuffer.wrap(bytes));
        } catch (GeneralSecurityException | ProviderException e) { throw new IOException(e); }
    }

    static byte[] seal(Key key, String name, byte[] plain, int length) throws GeneralSecurityException {
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.ENCRYPT_MODE, key);
        c.updateAAD(Errands.bytes(name));
        return ByteBuffer.allocate(28 + length).put(c.getIV()).put(c.doFinal(plain, 0, length)).array();
    }

    void write(String name, String with, String text) throws IOException {
        byte[] plain = Errands.bytes(text);
        write(name, with, plain, plain.length);
    }

    /** Null when there is none; fails when it can't be opened. */
    byte[] read(String name, String with) throws IOException {
        try {
            File f = file(name);
            return f.exists() ? open(key(), Files.readAllBytes(f.toPath()), name + '\0' + with) : null;
        } catch (GeneralSecurityException | ProviderException | IllegalArgumentException e) { throw new IOException(e); }
    }

    byte[] history(String name) throws IOException {
        try { return read(name, ""); }
        catch (IOException e) {
            Throwable why = e.getCause();
            if (!(why instanceof javax.crypto.BadPaddingException || why instanceof IllegalArgumentException ||
                    why instanceof android.security.keystore.KeyPermanentlyInvalidatedException)) throw e;
            aside(name);
            return null;
        }
    }

    void aside(String name) throws IOException {
        if (!file(name).renameTo(file("unreadable-" + name))) throw new IOException();
        if (file("unreadable-notice").createNewFile()) Errands.notice(c, "Some saved dictations or spellings couldn’t be read. They were set aside.");
    }

    String suggestions() throws IOException {
        synchronized (Dictations.class) {
            byte[] data = history("suggestions");
            return data == null ? "" : new String(data, StandardCharsets.UTF_8);
        }
    }

    private static final Object ONE = new Object();

    byte[] key(String name, String with) throws IOException {
        synchronized (ONE) {
            byte[] mine = read(name, with);
            for (String old : new String[] {"key", "own key"}) {
                if (mine != null || !name.endsWith(" key") || name.equals(old) || !file(old).exists()) continue;
                try { mine = read(old, with); } catch (IOException another) { continue; }
                write(name, with, mine, mine.length);
                Files.delete(file(old).toPath());
            }
            return mine;
        }
    }

    String text(String name, String with, String none) throws IOException {
        byte[] plain = read(name, with);
        return plain == null ? none : new String(plain, StandardCharsets.UTF_8);
    }

    /** What was sealed with this key and bound to `with`: 12 bytes to begin with, then the rest. */
    static byte[] open(Key key, byte[] sealed, String with) throws GeneralSecurityException {
        Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE, key, new GCMParameterSpec(128, sealed, 0, 12));
        c.updateAAD(Errands.bytes(with));
        return c.doFinal(sealed, 12, sealed.length - 12);
    }

    /** The files whose names start like this, in order. One that was still being written when the app ended is none. */
    File[] all(String start) {
        return Arrays.stream(Errands.files(dir())).filter(f -> f.getName().startsWith(start) && !f.getName().endsWith(".part")).sorted().toArray(File[]::new);
    }

    void drop(String start) throws IOException { for (File f : all(start)) Files.delete(f.toPath()); }
}
