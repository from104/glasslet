package io.github.from104.glasslet;

import android.app.Activity;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.security.UnrecoverableKeyException;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicReference;

import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Memo's lock opened by the phone's own lock (fingerprint or screen PIN),
 * MEMO-LOCK-DESIGN §9.5. The open memo keys (bytes, from the app) are
 * encrypted by an AndroidKeyStore AES-GCM key that needs the user's
 * authentication (fingerprint or screen PIN) on every use;
 * the result is files/lock.bio. The password is never stored.
 * Calls answer at once; the prompt's outcome comes later through take():
 * "saved", "ok" (the keys wait in keys()), "gone" (the key died or the
 * file is bad), "err:<why>"; "" = not yet. Plain key bytes are wiped as
 * soon as they are handed over.
 */
final class LockBio {
    private LockBio() {}

    private static final String ALIAS = "glasslet_memo_lock";
    private static final String FILE = "lock.bio";
    private static final int AUTH = BiometricManager.Authenticators.BIOMETRIC_STRONG
            | BiometricManager.Authenticators.DEVICE_CREDENTIAL;
    private static final AtomicReference<String> RESULT = new AtomicReference<>("");
    private static final AtomicReference<byte[]> KEYS = new AtomicReference<>(null);
    private static final int IV = 12;
    private static final int TAG = 16;

    static boolean available(Activity a) {
        try {
            BiometricManager m = a.getSystemService(BiometricManager.class);
            return m != null && m.canAuthenticate(AUTH) == BiometricManager.BIOMETRIC_SUCCESS;
        } catch (RuntimeException e) {
            return false;
        }
    }

    static boolean stored(Activity a) {
        return new File(a.getFilesDir(), FILE).exists();
    }

    static void forget(Activity a) {
        byte[] k = KEYS.getAndSet(null);
        if (k != null) Arrays.fill(k, (byte) 0);
        new File(a.getFilesDir(), FILE).delete();
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            ks.deleteEntry(ALIAS);
        } catch (Exception ignored) {
        }
    }

    static String take() {
        return RESULT.getAndSet("");
    }

    /** The opened keys, once ("ok"); the caller wipes them. */
    static byte[] keys() {
        return KEYS.getAndSet(null);
    }

    private static SecretKey newKey() throws Exception {
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setUserAuthenticationRequired(true)
                .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG | KeyProperties.AUTH_DEVICE_CREDENTIAL)
                .build());
        return g.generateKey();
    }

    private static SecretKey oldKey() throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        return (SecretKey) ks.getKey(ALIAS, null);
    }

    private static void prompt(Activity a, String title, Cipher c, java.util.function.Consumer<Cipher> done) {
        a.runOnUiThread(() -> {
            try {
                BiometricPrompt p = new BiometricPrompt.Builder(a)
                        .setTitle(title)
                        .setAllowedAuthenticators(AUTH)
                        .build();
                p.authenticate(new BiometricPrompt.CryptoObject(c), new CancellationSignal(), a.getMainExecutor(),
                        new BiometricPrompt.AuthenticationCallback() {
                            @Override
                            public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult r) {
                                BiometricPrompt.CryptoObject o = r.getCryptoObject();
                                if (o == null || o.getCipher() == null) {
                                    RESULT.set("err:no cipher");
                                    return;
                                }
                                done.accept(o.getCipher());
                            }

                            @Override
                            public void onAuthenticationError(int code, CharSequence why) {
                                RESULT.set("err:" + why);
                            }
                        });
            } catch (Exception e) {
                RESULT.set("err:" + e);
            }
        });
    }

    /** Keep `keys` (the open keys) behind the phone's lock: asks once. Wipes `keys`. */
    static void save(Activity a, byte[] keys, String title) {
        RESULT.set("");
        try {
            forget(a);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, newKey());
            prompt(a, title, c, ok -> {
                try {
                    byte[] ct = ok.doFinal(keys);
                    byte[] iv = ok.getIV();
                    File tmp = new File(a.getFilesDir(), FILE + ".tmp");
                    try (FileOutputStream o = new FileOutputStream(tmp)) {
                        o.write(iv.length);
                        o.write(iv);
                        o.write(ct);
                        o.getFD().sync();
                    }
                    if (!tmp.renameTo(new File(a.getFilesDir(), FILE))) throw new java.io.IOException("rename");
                    RESULT.set("saved");
                } catch (Exception e) {
                    forget(a);
                    RESULT.set("err:" + e);
                } finally {
                    Arrays.fill(keys, (byte) 0);
                }
            });
        } catch (Exception e) {
            Arrays.fill(keys, (byte) 0);
            forget(a);
            RESULT.set("err:" + e);
        }
    }

    /** The kept keys back, after the phone's lock asks. */
    static void open(Activity a, String title) {
        RESULT.set("");
        try {
            File f = new File(a.getFilesDir(), FILE);
            long len = f.length();
            if (len < 1 + IV + TAG + 1 || len > 1 << 16) {
                gone(a);
                return;
            }
            byte[] all = new byte[(int) len];
            try (FileInputStream in = new FileInputStream(f)) {
                int n = 0;
                while (n < all.length) {
                    int r = in.read(all, n, all.length - n);
                    if (r < 0) break;
                    n += r;
                }
                if (n != all.length) {
                    gone(a);
                    return;
                }
            }
            if ((all[0] & 0xff) != IV) {
                gone(a);
                return;
            }
            byte[] iv = Arrays.copyOfRange(all, 1, 1 + IV);
            byte[] ct = Arrays.copyOfRange(all, 1 + IV, all.length);
            SecretKey k = oldKey();
            if (k == null) {
                gone(a);
                return;
            }
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(TAG * 8, iv));
            prompt(a, title, c, ok -> {
                try {
                    byte[] plain = ok.doFinal(ct);
                    byte[] old = KEYS.getAndSet(plain);
                    if (old != null) Arrays.fill(old, (byte) 0);
                    RESULT.set("ok");
                } catch (AEADBadTagException e) {
                    gone(a);
                } catch (Exception e) {
                    RESULT.set("err:" + e);
                }
            });
        } catch (KeyPermanentlyInvalidatedException | UnrecoverableKeyException e) {
            gone(a);
        } catch (Exception e) {
            RESULT.set("err:" + e);
        }
    }

    /** The kept keys can no longer open: they go, and the password opens. */
    private static void gone(Activity a) {
        forget(a);
        RESULT.set("gone");
    }
}
