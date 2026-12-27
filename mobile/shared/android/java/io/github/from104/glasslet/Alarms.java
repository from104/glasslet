package io.github.from104.glasslet;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.media.AudioAttributes;
import android.media.RingtoneManager;
import android.net.Uri;
import android.provider.Settings;

/**
 * Alarms that ring while the app is closed (Glasslet Clock). The app hands
 * over its next fire times; AlarmManager wakes AlarmReceiver at each, which
 * posts an alarm notification: it sounds (insistent, alarm volume) and opens
 * the app over the lock screen, where the app's own ring takes over.
 * The list is kept for BootReceiver (alarms do not survive a reboot).
 */
public final class Alarms {
    private Alarms() {}

    /** Extra of the intent that opens the app for a ringing alarm. */
    public static final String RING = "ring";
    /** AlarmReceiver's action for the notice's Dismiss button. */
    static final String DISMISS = "io.github.from104.glasslet.DISMISS";
    static final String PREFS = "glasslet_alarms";
    static final String CHANNEL = "alarms";
    /** The same notice without sound: the app itself rings. */
    static final String QUIET = "alarms_quiet";
    private static volatile String shown;
    static final int NOTICE_ID = 7001;
    private static final int CODE_BASE = 1000;

    /**
     * The next fire times (wall clock ms) with their titles; replaces the last
     * list. A title that starts with U+001E is a timer's (kept in "timers").
     */
    public static void schedule(Context c, long[] at, String[] titles) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        cancelAll(c, p.getInt("n", 0));
        StringBuilder times = new StringBuilder();
        StringBuilder names = new StringBuilder();
        StringBuilder timers = new StringBuilder();
        for (int i = 0; i < at.length; i++) {
            boolean timer = titles[i].startsWith("\u001e");
            timers.append(timer ? 't' : 'a');
            if (timer) titles[i] = titles[i].substring(1);
            set(c, i, at[i], titles[i]);
            if (i > 0) { times.append(','); names.append('\u001f'); }
            times.append(at[i]);
            names.append(titles[i]);
        }
        p.edit().putInt("n", at.length).putString("at", times.toString()).putString("titles", names.toString())
                .putString("timers", timers.toString()).apply();
        widgets(c);
    }

    /** Clock's home screen widgets show the next one (no receiver elsewhere). */
    static void widgets(Context c) {
        c.sendBroadcast(new Intent("io.github.from104.glasslet.WIDGET").setPackage(c.getPackageName()));
    }

    /** After a reboot or an update: the kept list again (future times only). */
    static void restore(Context c) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        String times = p.getString("at", "");
        String names = p.getString("titles", "");
        if (times.isEmpty()) return;
        String[] t = times.split(",");
        String[] n = names.split("\u001f", -1);
        long now = System.currentTimeMillis();
        for (int i = 0; i < t.length; i++) {
            long at = Long.parseLong(t[i]);
            if (at > now) set(c, i, at, i < n.length ? n[i] : "");
        }
    }

    private static PendingIntent fire(Context c, int i, String title) {
        Intent in = new Intent(c, AlarmReceiver.class).putExtra("title", title);
        return PendingIntent.getBroadcast(c, CODE_BASE + i, in, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    /** Opens the app; `ring`: for a ringing alarm (ClockActivity shows it over the lock screen). */
    static PendingIntent open(Context c, boolean ring) {
        Intent in = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        if (in == null) in = new Intent();
        in.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (ring) in.putExtra(RING, true);
        return PendingIntent.getActivity(c, ring ? 1 : 0, in, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private static void set(Context c, int i, long at, String title) {
        AlarmManager am = (AlarmManager) c.getSystemService(Context.ALARM_SERVICE);
        if (am == null) return;
        PendingIntent pi = fire(c, i, title);
        try {
            // canScheduleExactAlarms is API 31; on 30 exact alarms need no grant.
            if (android.os.Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms()) {
                am.setAlarmClock(new AlarmManager.AlarmClockInfo(at, open(c, false)), pi);
            } else {
                am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
            }
        } catch (SecurityException e) {
            am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
        }
    }

    private static void cancelAll(Context c, int n) {
        AlarmManager am = (AlarmManager) c.getSystemService(Context.ALARM_SERVICE);
        if (am == null) return;
        for (int i = 0; i < Math.max(n, 16); i++) am.cancel(fire(c, i, ""));
    }

    /** Post the ringing notice (from AlarmReceiver). Sounds unless the app rings already. */
    static void ring(Context c, String title) {
        post(c, title, !Helper.ringing());
    }

    private static void post(Context c, String title, boolean loud) {
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm == null) return;
        if (nm.getNotificationChannel(CHANNEL) == null) {
            NotificationChannel ch = new NotificationChannel(CHANNEL, "Alarms", NotificationManager.IMPORTANCE_HIGH);
            ch.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM), new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ALARM)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build());
            ch.enableVibration(true);
            ch.setBypassDnd(true);
            ch.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
            nm.createNotificationChannel(ch);
        }
        if (nm.getNotificationChannel(QUIET) == null) {
            NotificationChannel ch = new NotificationChannel(QUIET, "Ringing alarm", NotificationManager.IMPORTANCE_HIGH);
            ch.setSound(null, null);
            ch.enableVibration(false);
            ch.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
            nm.createNotificationChannel(ch);
        }
        shown = title == null || title.isEmpty() ? "Alarm" : title;
        Notification n = new Notification.Builder(c, loud ? CHANNEL : QUIET)
                .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
                .setContentTitle(shown)
                .setCategory(Notification.CATEGORY_ALARM)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setFullScreenIntent(open(c, true), true)
                .setContentIntent(open(c, true))
                // Off without unlocking, also where the full screen is refused.
                .addAction(new Notification.Action.Builder(null, off(), PendingIntent.getBroadcast(c, 2,
                        new Intent(c, AlarmReceiver.class).setAction(DISMISS),
                        PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE)).build())
                .setOngoing(true)
                // As the app's ring: it gives up after ten minutes.
                .setTimeoutAfter(10 * 60 * 1000)
                .build();
        if (loud) n.flags |= Notification.FLAG_INSISTENT;
        nm.notify(NOTICE_ID, n);
    }

    private static String off() {
        return "ko".equals(java.util.Locale.getDefault().getLanguage()) ? "끄기" : "Dismiss";
    }

    /** An alarm's notice is up, also one posted before the system ended the app. */
    public static boolean posted(Context c) {
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (shown == null && nm != null) {
            for (android.service.notification.StatusBarNotification s : nm.getActiveNotifications()) {
                if (s.getId() == NOTICE_ID) shown = String.valueOf(s.getNotification().extras.getCharSequence(Notification.EXTRA_TITLE));
            }
        }
        return shown != null;
    }

    /** The notice's Dismiss: silent at once; the app hears of it by takeDismissed. */
    static void dismiss(Context c) {
        c.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putLong("off", System.currentTimeMillis()).apply();
        Helper.hush();
        clear(c);
    }

    /** When Dismiss was pressed on the notice (wall clock ms), once; 0: not since the last call. */
    static long takeDismissed(Context c) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        long at = p.getLong("off", 0);
        if (at != 0) p.edit().remove("off").apply();
        return at;
    }

    /** What keeps an alarm off a dark, locked screen: "notices", "screen" (full-screen notices) or "". */
    static String blocked(Context c) {
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm == null) return "";
        NotificationChannel ch = nm.getNotificationChannel(CHANNEL);
        if (!nm.areNotificationsEnabled() || (ch != null && ch.getImportance() < NotificationManager.IMPORTANCE_HIGH)) return "notices";
        return android.os.Build.VERSION.SDK_INT >= 34 && !nm.canUseFullScreenIntent() ? "screen" : "";
    }

    /** The system's page where `blocked` is allowed. */
    static void unblock(Context c) {
        Intent in = "screen".equals(blocked(c))
                ? new Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, Uri.fromParts("package", c.getPackageName(), null))
                : new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, c.getPackageName());
        c.startActivity(in.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }

    /** The app rings now: a sounding notice goes quiet (it stays, to bring the app up). */
    static void quiet(Context c) {
        if (posted(c)) post(c, shown, false);
    }

    /** The ringing stopped in the app: its notice goes. */
    static void clear(Context c) {
        shown = null;
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm != null) nm.cancel(NOTICE_ID);
    }
}
