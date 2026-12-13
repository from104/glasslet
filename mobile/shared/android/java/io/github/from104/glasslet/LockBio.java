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

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Memo's lock opened by the phone's own lock (fingerprint or screen PIN),
 * MEMO-LOCK-DESIGN §9.5. The open memo keys (hex, from the app) are
 * encrypted by an AndroidKeyStore AES-GCM key that needs the user's
 * authentication on every use and dies when a new fingerprint is enrolled;
 * the result is files/lock.bio. The password is never stored.
 * Calls answer at once; the prompt's outcome comes later through take():
 * "saved", "ok:<hex>", "gone" (the key died), "err:<why>"; "" = not yet.
 */
final class LockBio {
    private LockBio() {}

    private static final String ALIAS = "glasslet_memo_lock";
    private static final String FILE = "lock.bio";
    private static final int AUTH = BiometricManager.Authenticators.BIOMETRIC_STRONG
            | BiometricManager.Authenticators.DEVICE_CREDENTIAL;
    private static volatile String result = "";

    static boolean available(Activity a) {
        BiometricManager m = a.getSystemService(BiometricManager.class);
        return m != null && m.canAuthenticate(AUTH) == BiometricManager.BIOMETRIC_SUCCESS;
    }

    static boolean stored(Activity a) {
        return new File(a.getFilesDir(), FILE).exists();
    }

    static void forget(Activity a) {
        new File(a.getFilesDir(), FILE).delete();
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            ks.deleteEntry(ALIAS);
        } catch (Exception ignored) {
        }
    }

    static String take() {
        String r = result;
        result = "";
        return r;
    }

    private static SecretKey newKey() throws Exception {
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setUserAuthenticationRequired(true)
                .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG | KeyProperties.AUTH_DEVICE_CREDENTIAL)
                .setInvalidatedByBiometricEnrollment(true)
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
                                done.accept(r.getCryptoObject().getCipher());
                            }

                            @Override
                            public void onAuthenticationError(int code, CharSequence why) {
                                result = "err:" + why;
                            }
                        });
            } catch (Exception e) {
                result = "err:" + e;
            }
        });
    }

    /** Keep `hex` (the open keys) behind the phone's lock: asks once. */
    static void save(Activity a, String hex, String title) {
        try {
            forget(a);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, newKey());
            prompt(a, title, c, ok -> {
                try {
                    byte[] ct = ok.doFinal(hex.getBytes(StandardCharsets.US_ASCII));
                    byte[] iv = ok.getIV();
                    File tmp = new File(a.getFilesDir(), FILE + ".tmp");
                    try (FileOutputStream o = new FileOutputStream(tmp)) {
                        o.write(iv.length);
                        o.write(iv);
                        o.write(ct);
                        o.getFD().sync();
                    }
                    if (!tmp.renameTo(new File(a.getFilesDir(), FILE))) throw new java.io.IOException("rename");
                    result = "saved";
                } catch (Exception e) {
                    forget(a);
                    result = "err:" + e;
                }
            });
        } catch (Exception e) {
            forget(a);
            result = "err:" + e;
        }
    }

    /** The kept keys back, after the phone's lock asks. */
    static void open(Activity a, String title) {
        try {
            File f = new File(a.getFilesDir(), FILE);
            byte[] all = new byte[(int) f.length()];
            try (FileInputStream in = new FileInputStream(f)) {
                int n = 0;
                while (n < all.length) {
                    int r = in.read(all, n, all.length - n);
                    if (r < 0) break;
                    n += r;
                }
            }
            int ivLen = all[0] & 0xff;
            byte[] iv = java.util.Arrays.copyOfRange(all, 1, 1 + ivLen);
            byte[] ct = java.util.Arrays.copyOfRange(all, 1 + ivLen, all.length);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            SecretKey k = oldKey();
            if (k == null) {
                forget(a);
                result = "gone";
                return;
            }
            c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv));
            prompt(a, title, c, ok -> {
                try {
                    result = "ok:" + new String(ok.doFinal(ct), StandardCharsets.US_ASCII);
                } catch (Exception e) {
                    result = "err:" + e;
                }
            });
        } catch (KeyPermanentlyInvalidatedException e) {
            forget(a);
            result = "gone";
        } catch (Exception e) {
            result = "err:" + e;
        }
    }
}
