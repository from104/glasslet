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

    /** The phone's dark theme, as now (the native config is not refreshed). */
    public static boolean isNight(Activity a) {
        int night = a.getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        return night == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }

    /** QCalc: phones stay upright; tablets (600 dp and wider) turn freely. */
    public static void portraitOnPhones(Activity a) {
        boolean tablet = a.getResources().getConfiguration().smallestScreenWidthDp >= 600;
        onUi(a, () -> a.setRequestedOrientation(tablet
                ? ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT));
    }
}
