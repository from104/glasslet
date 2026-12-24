package io.github.from104.glasslet;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.net.Uri;
import android.view.HapticFeedbackConstants;
import android.view.WindowInsetsController;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.os.Handler;
import android.os.Looper;
import android.content.pm.PackageManager;

/** Java calls the Glasslet Android apps make from Rust (glasslet-mobile-shell java.rs). */
public final class Helper {
    private Helper() {}

    public static boolean setClipboard(Activity a, String text) {
        ClipboardManager cm = (ClipboardManager) a.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null) return false;
        cm.setPrimaryClip(ClipData.newPlainText("Glasslet", text));
        return true;
    }

    public static String getClipboard(Activity a) {
        ClipboardManager cm = (ClipboardManager) a.getSystemService(Context.CLIPBOARD_SERVICE);
        if (cm == null || !cm.hasPrimaryClip()) return null;
        ClipData clip = cm.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return null;
        CharSequence t = clip.getItemAt(0).coerceToText(a);
        return t == null ? null : t.toString();
    }

    /** Posted work must never throw on the UI thread (it would end the app). */
    private static void onUi(Activity a, Runnable r) {
        a.runOnUiThread(() -> {
            if (a.isFinishing() || a.isDestroyed()) return;
            try {
                r.run();
            } catch (Exception ignored) {
            }
        });
    }

    /** 0: a key (light), 1: copy or paste (medium). */
    public static void haptic(Activity a, int strength) {
        onUi(a, () -> {
            if (a.getWindow() == null) return;
            a.getWindow().getDecorView().performHapticFeedback(
                    strength == 0 ? HapticFeedbackConstants.KEYBOARD_TAP : HapticFeedbackConstants.CONFIRM);
        });
    }

    public static void openUrl(Activity a, String url) {
        onUi(a, () -> a.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url))));
    }

    /** False when the text is too big for an intent (Binder's ~1 MB limit). */
    public static boolean shareText(Activity a, String name, String text) {
        if (text.length() > 200_000) return false;
        onUi(a, () -> {
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("text/plain");
            send.putExtra(Intent.EXTRA_SUBJECT, name);
            send.putExtra(Intent.EXTRA_TITLE, name);
            send.putExtra(Intent.EXTRA_TEXT, text);
            a.startActivity(Intent.createChooser(send, name));
        });
        return true;
    }

    /**
     * The system share sheet with `text` as a .md file (`file`, a safe name
     * the app made): written to cache/share/ and handed out read-only by
     * ShareFiles to the app the user picks. False when it could not be
     * written.
     */
    public static boolean shareFile(Activity a, String name, String file, String text) {
        if (file.contains("/") || file.startsWith(".")) return false;
        java.io.File root = new java.io.File(a.getCacheDir(), "share");
        // Shares older than a day go: the app that took one has read it.
        long dayAgo = System.currentTimeMillis() - 24L * 3600 * 1000;
        java.io.File[] old = root.listFiles();
        if (old != null) for (java.io.File o : old) {
            if (o.lastModified() >= dayAgo) continue;
            java.io.File[] in = o.listFiles();
            if (in != null) for (java.io.File g : in) g.delete();
            o.delete();
        }
        // A random folder per share: a uri given before never reads this one.
        byte[] r = new byte[16];
        new java.security.SecureRandom().nextBytes(r);
        StringBuilder key = new StringBuilder();
        for (byte b : r) key.append(String.format("%02x", b));
        java.io.File dir = new java.io.File(root, key.toString());
        if (!dir.mkdirs()) return false;
        java.io.File f = new java.io.File(dir, file);
        try (java.io.FileOutputStream out = new java.io.FileOutputStream(f)) {
            out.write(text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
        } catch (Exception e) {
            return false;
        }
        android.net.Uri uri = new android.net.Uri.Builder()
                .scheme("content")
                .authority(a.getPackageName() + ".share")
                .appendPath(key.toString())
                .appendPath(file)
                .build();
        onUi(a, () -> {
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("text/markdown");
            send.putExtra(Intent.EXTRA_STREAM, uri);
            send.putExtra(Intent.EXTRA_SUBJECT, name);
            send.putExtra(Intent.EXTRA_TITLE, name);
            send.setClipData(android.content.ClipData.newRawUri(name, uri));
            send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            Intent chooser = Intent.createChooser(send, name);
            chooser.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            a.startActivity(chooser);
        });
        return true;
    }

    /**
     * Dark status and navigation bar icons on a light app, light ones on a
     * dark app (WindowInsetsController, API 30+): the bars follow the app's
     * own light or dark, not the system's.
     */
    public static void setLightBars(Activity a, boolean light) {
        onUi(a, () -> {
            if (a.getWindow() == null) return;
            WindowInsetsController c = a.getWindow().getInsetsController();
            if (c == null) return;
            int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                    | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            c.setSystemBarsAppearance(light ? mask : 0, mask);
        });
    }

    // ---- Alarm sound: the app's own ring (alarm volume, growing louder).
    private static MediaPlayer player;
    private static final Handler ui = new Handler(Looper.getMainLooper());
    private static float gain;

    /** Ring `path` (a WAV the app made) in a loop until stopSound; or once. */
    public static void playSound(Activity a, String path, boolean loop) {
        onUi(a, () -> {
            stopNow();
            MediaPlayer m = new MediaPlayer();
            try {
                m.setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build());
                m.setDataSource(path);
                m.setLooping(loop);
                m.prepare();
                gain = loop ? 0.35f : 1f;
                m.setVolume(gain, gain);
                m.start();
                player = m;
                if (loop) {
                    // The app is on screen: its notice goes; else it stays, silent, to bring the app up.
                    if (a.hasWindowFocus()) Alarms.clear(a.getApplicationContext());
                    else {
                        Alarms.quiet(a.getApplicationContext());
                        // Just opened from the notice: focus comes a moment later.
                        ui.postDelayed(() -> {
                            if (player != null && a.hasWindowFocus()) Alarms.clear(a.getApplicationContext());
                        }, 1500);
                    }
                    // Over the lock screen only while it rings.
                    a.setShowWhenLocked(true);
                    a.setTurnScreenOn(true);
                }
                if (loop) ui.postDelayed(Helper::louder, 3000);
            } catch (Exception e) {
                m.release();
            }
        });
    }

    private static void louder() {
        if (player == null) return;
        gain = Math.min(1f, gain + 0.08f);
        try { player.setVolume(gain, gain); } catch (Exception ignored) {}
        if (gain < 1f) ui.postDelayed(Helper::louder, 3000);
    }

    private static void stopNow() {
        ui.removeCallbacksAndMessages(null);
        if (player != null) {
            try { player.stop(); } catch (Exception ignored) {}
            player.release();
            player = null;
        }
    }

    /** Stop ringing; `done` also takes the alarm notice away. */
    public static void stopSound(Activity a, boolean done) {
        onUi(a, () -> {
            stopNow();
            if (done) {
                Alarms.clear(a.getApplicationContext());
                a.setShowWhenLocked(false);
                a.setTurnScreenOn(false);
            }
        });
    }

    /** The notice's Dismiss: silent before the app hears of it. */
    static void hush() {
        ui.post(Helper::stopNow);
    }

    /** See Alarms.takeDismissed. */
    public static long takeDismissed(Activity a) {
        return Alarms.takeDismissed(a.getApplicationContext());
    }

    /** See Alarms.blocked. */
    public static String alarmBlocked(Activity a) {
        return Alarms.blocked(a.getApplicationContext());
    }

    /** See Alarms.unblock. */
    public static void alarmUnblock(Activity a) {
        onUi(a, () -> Alarms.unblock(a));
    }

    public static boolean ringing() {
        return player != null && player.isLooping();
    }

    /** Android 13+: ask once for notifications (alarms ring through one). */
    public static void askNotifications(Activity a) {
        onUi(a, () -> {
            if (android.os.Build.VERSION.SDK_INT >= 33
                    && a.checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED) {
                a.requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, 7);
            }
        });
    }

    private static volatile int screenOffs;
    private static boolean watchingScreen;

    /** Screen-offs since the first call (Memo's lock closes on them). */
    public static int screenOffs(Activity a) {
        if (!watchingScreen) {
            watchingScreen = true;
            a.getApplicationContext().registerReceiver(new android.content.BroadcastReceiver() {
                @Override
                public void onReceive(Context c, Intent i) {
                    screenOffs++;
                }
            }, new android.content.IntentFilter(Intent.ACTION_SCREEN_OFF));
        }
        return screenOffs;
    }

    /**
     * Memo's lock by the phone's own lock (LockBio): "available", "stored",
     * "forget", "open" (arg: the prompt's title), "take". Answers "1"/"0"
     * or take()'s text. Keys go through bioSave and bioKeys as bytes.
     */
    public static String bio(Activity a, String cmd, String arg) {
        switch (cmd) {
            case "available":
                return LockBio.available(a) ? "1" : "0";
            case "stored":
                return LockBio.stored(a) ? "1" : "0";
            case "forget":
                LockBio.forget(a);
                return "";
            case "open":
                LockBio.open(a, arg);
                return "";
            case "take":
                return LockBio.take();
            default:
                return "";
        }
    }

    /** Keep the open keys behind the phone's lock (wipes `keys`). */
    public static void bioSave(Activity a, byte[] keys, String title) {
        LockBio.save(a, keys, title);
    }

    /** The keys opened by the phone's lock, once ("ok"); null otherwise. */
    public static byte[] bioKeys(Activity a) {
        return LockBio.keys();
    }

    public static void scheduleAlarms(Activity a, long[] at, String[] titles) {
        try { Alarms.schedule(a.getApplicationContext(), at, titles); } catch (Throwable ignored) {}
    }

    /** A group's reminders (Reminders.schedule); replaces its last list. False when not stored. */
    public static boolean scheduleReminders(Activity a, String group, String channelName, String[] ids, long[] at,
            String[] titles, String[] bodies, String[] payloads, String actionId, String actionLabel) {
        try {
            return Reminders.schedule(a.getApplicationContext(), group, channelName, ids, at, titles, bodies, payloads, actionId, actionLabel);
        } catch (Throwable e) {
            android.util.Log.w("glasslet", "reminders: " + e);
            return false;
        }
    }

    /** Taps and actions on `group`'s notices since the last call, one per line (Reminders.takeEvents). */
    public static String takeReminderEvents(Activity a, String group) {
        try {
            return Reminders.takeEvents(a.getApplicationContext(), group);
        } catch (Throwable e) {
            return "";
        }
    }

    /** The phone's dark theme, as now (the native config is not refreshed). */
    public static boolean isNight(Activity a) {
        int night = a.getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        return night == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }

    /**
     * QCalc: phones stay upright; tablets and open foldables (600 dp and
     * wider) turn freely. Measured on the whole screen, not the window: a
     * tablet in split screen is still a tablet. Asked again when the screen
     * changes (a foldable opens or closes while the app runs; the manifests
     * keep the activity through smallestScreenSize changes).
     */
    public static void portraitOnPhones(Activity a) {
        portraitActivity = a;
        applyPortrait(a);
        if (!portraitWatched) {
            portraitWatched = true;
            // Registered on the application: the process can outlive an
            // activity (Back, then opened again), so act on the newest one.
            // A display listener, not ComponentCallbacks, whose required
            // onLowMemory() is deprecated since API 34.
            android.hardware.display.DisplayManager dm = a.getApplicationContext()
                .getSystemService(android.hardware.display.DisplayManager.class);
            dm.registerDisplayListener(new android.hardware.display.DisplayManager.DisplayListener() {
                @Override public void onDisplayChanged(int id) {
                    Activity now = portraitActivity;
                    if (now != null && !now.isDestroyed()) applyPortrait(now);
                }
                @Override public void onDisplayAdded(int id) {}
                @Override public void onDisplayRemoved(int id) {}
            }, new android.os.Handler(android.os.Looper.getMainLooper()));
        }
    }

    private static boolean portraitWatched;
    private static volatile Activity portraitActivity;

    private static void applyPortrait(Activity a) {
        onUi(a, () -> {
            boolean tablet = screenSmallestDp(a) >= 600;
            int want = tablet ? ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT;
            if (a.getRequestedOrientation() != want) a.setRequestedOrientation(want);
        });
    }

    /** The screen's shorter side in dp (the largest window the app can get). */
    static int screenSmallestDp(Activity a) {
        android.graphics.Rect b = a.getWindowManager().getMaximumWindowMetrics().getBounds();
        float d = a.getResources().getDisplayMetrics().density;
        return Math.round(Math.min(b.width(), b.height()) / d);
    }
}
