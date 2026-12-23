package supply.notes.devkeyboard;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.nio.charset.StandardCharsets;
import java.security.KeyStore;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * A provider API key, encrypted with an Android Keystore AES-GCM key
 * and bound to one endpoint: the endpoint is authenticated data, so a key
 * saved for one endpoint can never be decrypted for (sent to) another. The
 * key is never logged, never in the configuration or its export, and the
 * app disables Android backup.
 */
final class SecretStore {
    private static final String KEY_ALIAS = "hyvel-voice-api-key";
    private static final String PREFS = "hyvel-secrets";

    enum Status { NONE, SAVED, OTHER_ENDPOINT }

    private final SharedPreferences prefs;

    SecretStore(Context c) { this(c, PREFS); }

    static SecretStore gifs(Context c) { return new SecretStore(c, "hyvel-gif-secrets"); }

    private SecretStore(Context c, String name) {
        prefs = c.getSharedPreferences(name, Context.MODE_PRIVATE);
    }

    /** Printable ASCII without spaces: safe in an Authorization header. */
    static boolean validKey(String k) {
        if (k == null || k.length() < 8 || k.length() > 512) return false;
        for (int i = 0; i < k.length(); i++) {
            char c = k.charAt(i);
            if (c < 0x21 || c > 0x7e) return false;
        }
        return true;
    }

    Status status(String endpoint) {
        String saved = prefs.getString("endpoint", null);
        if (saved == null) return Status.NONE;
        return saved.equals(endpoint) ? Status.SAVED : Status.OTHER_ENDPOINT;
    }

    enum SaveResult { SAVED, INVALID_KEY, KEYSTORE_FAILED, NOT_PERSISTED }

    /** Encrypts and persists synchronously; only SAVED means the key is stored. */
    SaveResult save(String endpoint, String apiKey) {
        if (!validKey(apiKey)) return SaveResult.INVALID_KEY;
        try {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, key());
            c.updateAAD(endpoint.getBytes(StandardCharsets.UTF_8));
            byte[] ct = c.doFinal(apiKey.getBytes(StandardCharsets.UTF_8));
            boolean written = prefs.edit()
                    .putString("endpoint", endpoint)
                    .putString("iv", Base64.encodeToString(c.getIV(), Base64.NO_WRAP))
                    .putString("ct", Base64.encodeToString(ct, Base64.NO_WRAP))
                    .commit();
            return written ? SaveResult.SAVED : SaveResult.NOT_PERSISTED;
        } catch (Exception e) {
            return SaveResult.KEYSTORE_FAILED;
        }
    }

    /** The key for exactly this endpoint, or null. */
    String get(String endpoint) {
        if (status(endpoint) != Status.SAVED) return null;
        try {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            byte[] iv = Base64.decode(prefs.getString("iv", ""), Base64.NO_WRAP);
            c.init(Cipher.DECRYPT_MODE, key(), new GCMParameterSpec(128, iv));
            c.updateAAD(endpoint.getBytes(StandardCharsets.UTF_8));
            return new String(c.doFinal(Base64.decode(prefs.getString("ct", ""), Base64.NO_WRAP)),
                    StandardCharsets.UTF_8);
        } catch (Exception e) {
            return null;
        }
    }

    /** True only if the removal reached storage. */
    boolean clear() {
        return prefs.edit().clear().commit();
    }

    private static SecretKey key() throws Exception { return key(KEY_ALIAS); }

    static synchronized void removeKey(String alias) {
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            ks.deleteEntry(alias);
        } catch (Exception unavailable) { /* File deletion is independent of Keystore. */ }
    }

    static synchronized SecretKey key(String alias) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(alias)) {
            return ((KeyStore.SecretKeyEntry) ks.getEntry(alias, null)).getSecretKey();
        }
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return g.generateKey();
    }
}
