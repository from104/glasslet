package io.github.from104.glasslet;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.net.Uri;
import android.view.HapticFeedbackConstants;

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

    /** 0: a key (light), 1: copy or paste (medium). */
    public static void haptic(Activity a, int strength) {
        a.runOnUiThread(() -> a.getWindow().getDecorView().performHapticFeedback(
                strength == 0 ? HapticFeedbackConstants.KEYBOARD_TAP : HapticFeedbackConstants.CONFIRM));
    }

    public static void openUrl(Activity a, String url) {
        a.runOnUiThread(() -> {
            try {
                a.startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (Exception ignored) {
            }
        });
    }

    public static void shareText(Activity a, String name, String text) {
        a.runOnUiThread(() -> {
            Intent send = new Intent(Intent.ACTION_SEND);
            send.setType("text/plain");
            send.putExtra(Intent.EXTRA_SUBJECT, name);
            send.putExtra(Intent.EXTRA_TITLE, name);
            send.putExtra(Intent.EXTRA_TEXT, text);
            a.startActivity(Intent.createChooser(send, name));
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
        a.runOnUiThread(() -> a.setRequestedOrientation(tablet
                ? ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT));
    }
}
