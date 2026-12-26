package supply.notes.keys;

import android.security.keystore.KeyGenParameterSpec;

import java.io.File;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.security.Key;
import java.security.KeyStoreException;
import java.security.KeyStoreSpi;
import java.security.Provider;
import java.security.SecureRandom;
import java.security.Security;
import java.security.cert.Certificate;
import java.security.spec.AlgorithmParameterSpec;
import java.util.Collections;
import java.util.Date;
import java.util.Enumeration;
import java.util.HexFormat;
import java.util.Map;
import java.util.Properties;
import java.util.TreeMap;

import javax.crypto.KeyGeneratorSpi;
import javax.crypto.SecretKey;
import javax.crypto.spec.SecretKeySpec;

/** The computer has no Android Keystore. This one keeps its keys in memory, or in a file of synthetic ones that goes with a test's data. */
public final class FakeKeys {
    private FakeKeys() {}

    public static final Map<String, byte[]> KEYS = Collections.synchronizedMap(new TreeMap<>());
    /** Whether Android can't get at any key now, as happens on real phones. */
    public static volatile boolean broken;

    public static void install() {
        remove();
        KEYS.clear();
        broken = false;
        Security.addProvider(new Provider("AndroidKeyStore", "1", "") {{
            putService(new Service(this, "KeyStore", "AndroidKeyStore", Store.class.getName(), null, null) { @Override public Object newInstance(Object with) { return new Store(); } });
            putService(new Service(this, "KeyGenerator", "AES", Maker.class.getName(), null, null) { @Override public Object newInstance(Object with) { return new Maker(); } });
        }});
    }

    public static void remove() { Security.removeProvider("AndroidKeyStore"); }

    public static void write(File to) throws Exception {
        Properties all = new Properties();
        KEYS.forEach((name, key) -> all.put(name, HexFormat.of().formatHex(key)));
        try (OutputStream out = Files.newOutputStream(to.toPath())) { all.store(out, "synthetic"); }
    }

    public static void read(File from) throws Exception {
        Properties all = new Properties();
        try (InputStream in = Files.newInputStream(from.toPath())) { all.load(in); }
        all.forEach((name, key) -> KEYS.put((String) name, HexFormat.of().parseHex((String) key)));
    }

    public static final class Maker extends KeyGeneratorSpi {
        private String name;
        @Override protected void engineInit(SecureRandom r) {}
        @Override protected void engineInit(int size, SecureRandom r) {}
        @Override protected void engineInit(AlgorithmParameterSpec how, SecureRandom r) { name = ((KeyGenParameterSpec) how).getKeystoreAlias(); }
        @Override protected SecretKey engineGenerateKey() {
            if (broken) throw new java.security.ProviderException("the Keystore doesn't answer");
            byte[] key = new byte[32];
            new SecureRandom().nextBytes(key);
            KEYS.put(name, key);
            return new SecretKeySpec(key, "AES");
        }
    }

    public static final class Store extends KeyStoreSpi {
        @Override public Key engineGetKey(String name, char[] password) throws java.security.UnrecoverableKeyException {
            if (broken) throw new java.security.UnrecoverableKeyException("the Keystore doesn't answer");
            byte[] key = KEYS.get(name);
            return key == null ? null : new SecretKeySpec(key, "AES");
        }
        /** Java's own wants a password here; Android's has none. */
        @Override public java.security.KeyStore.Entry engineGetEntry(String name, java.security.KeyStore.ProtectionParameter none) throws java.security.UnrecoverableEntryException {
            Key key = engineGetKey(name, null);
            return key == null ? null : new java.security.KeyStore.SecretKeyEntry((SecretKey) key);
        }
        @Override public boolean engineContainsAlias(String name) { return KEYS.containsKey(name); }
        @Override public boolean engineIsKeyEntry(String name) { return KEYS.containsKey(name); }
        @Override public void engineDeleteEntry(String name) throws KeyStoreException { if (broken) throw new KeyStoreException(); KEYS.remove(name); }
        @Override public Enumeration<String> engineAliases() { return Collections.enumeration(KEYS.keySet()); }
        @Override public int engineSize() { return KEYS.size(); }
        @Override public void engineLoad(InputStream in, char[] password) {}
        @Override public Certificate[] engineGetCertificateChain(String name) { return null; }
        @Override public Certificate engineGetCertificate(String name) { return null; }
        @Override public Date engineGetCreationDate(String name) { return new Date(0); }
        @Override public void engineSetKeyEntry(String name, Key key, char[] password, Certificate[] chain) { throw new UnsupportedOperationException(); }
        @Override public void engineSetKeyEntry(String name, byte[] key, Certificate[] chain) { throw new UnsupportedOperationException(); }
        @Override public void engineSetCertificateEntry(String name, Certificate cert) { throw new UnsupportedOperationException(); }
        @Override public boolean engineIsCertificateEntry(String name) { return false; }
        @Override public String engineGetCertificateAlias(Certificate cert) { return null; }
        @Override public void engineStore(OutputStream out, char[] password) {}
    }
}
