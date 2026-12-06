package io.github.from104.glasslet;

import android.app.AlarmManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Reminders an app posts while it is closed (Glasslet Todo, Day): a plain
 * notification at a time, not Clock's ringing alarm. The app hands over a
 * group's whole list (replacing the last one); AlarmManager wakes
 * ReminderReceiver at each time, which posts the notice. A tap opens the
 * app through ReminderOpen; the notice's one action (Todo's "Done") goes to
 * ReminderReceiver. Both are written as events to a file in the app's
 * files folder, which the app reads when it runs (glasslet-mobile-shell
 * `reminders::take_events`): the app may be dead when they happen.
 * The lists are kept for BootReceiver (alarms do not survive a reboot).
 */
public final class Reminders {
    private Reminders() {}

    static final String PREFS = "glasslet_reminders";
    static final String CHANNEL = "reminders";
    static final String FIRE = "io.github.from104.glasslet.REMINDER_FIRE";
    static final String ACT = "io.github.from104.glasslet.REMINDER_ACTION";
    /** The events file (glasslet-mobile-shell reads it). */
    static final String EVENTS = "glasslet-reminder-events";

    /**
     * A group's reminders (all arrays the same length; times are wall clock
     * ms). `actionId` empty: the notices have no button. Replaces the group's
     * last list.
     */
    public static void schedule(Context c, String group, String channelName, String[] ids, long[] at,
            String[] titles, String[] bodies, String[] payloads, String actionId, String actionLabel) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        JSONObject old = read(p, group);
        if (old != null) {
            JSONArray items = old.optJSONArray("items");
            for (int i = 0; items != null && i < items.length(); i++) {
                JSONObject it = items.optJSONObject(i);
                if (it != null) cancel(c, group, it.optString("id"));
            }
        }
        JSONObject g = new JSONObject();
        JSONArray items = new JSONArray();
        try {
            g.put("channel", channelName);
            g.put("action", actionId == null ? "" : actionId);
            g.put("label", actionLabel == null ? "" : actionLabel);
            for (int i = 0; i < ids.length; i++) {
                JSONObject it = new JSONObject();
                it.put("id", ids[i]);
                it.put("at", at[i]);
                it.put("title", titles[i]);
                it.put("body", bodies[i]);
                it.put("payload", payloads[i]);
                items.put(it);
                set(c, group, ids[i], at[i]);
            }
            g.put("items", items);
        } catch (Exception e) {
            return;
        }
        p.edit().putString("g:" + group, g.toString()).apply();
        ensureChannel(c, channelName);
    }

    /** After a reboot or an update: every group's future reminders again. */
    static void restore(Context c) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        long now = System.currentTimeMillis();
        for (String k : p.getAll().keySet()) {
            if (!k.startsWith("g:")) continue;
            String group = k.substring(2);
            JSONObject g = read(p, group);
            JSONArray items = g == null ? null : g.optJSONArray("items");
            for (int i = 0; items != null && i < items.length(); i++) {
                JSONObject it = items.optJSONObject(i);
                if (it != null && it.optLong("at") > now) set(c, group, it.optString("id"), it.optLong("at"));
            }
        }
    }

    private static JSONObject read(SharedPreferences p, String group) {
        String s = p.getString("g:" + group, null);
        if (s == null) return null;
        try {
            return new JSONObject(s);
        } catch (Exception e) {
            return null;
        }
    }

    private static Uri key(String group, String id) {
        return new Uri.Builder().scheme("glasslet-reminder").authority(group).appendPath(id).build();
    }

    static int noticeId(String group, String id) {
        return (group + "/" + id).hashCode();
    }

    /** One reminder's alarm: the data URI keeps each one apart. */
    private static PendingIntent fire(Context c, String group, String id) {
        Intent in = new Intent(c, ReminderReceiver.class).setAction(FIRE).setData(key(group, id))
                .putExtra("group", group).putExtra("id", id);
        return PendingIntent.getBroadcast(c, 0, in, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private static void set(Context c, String group, String id, long at) {
        AlarmManager am = (AlarmManager) c.getSystemService(Context.ALARM_SERVICE);
        if (am == null) return;
        PendingIntent pi = fire(c, group, id);
        try {
            // Exact when allowed (API 31+ asks the user); else within minutes
            // in deep sleep. canScheduleExactAlarms is API 31.
            if (android.os.Build.VERSION.SDK_INT < 31 || am.canScheduleExactAlarms()) {
                am.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
            } else {
                am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
            }
        } catch (SecurityException e) {
            am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
        }
    }

    private static void cancel(Context c, String group, String id) {
        AlarmManager am = (AlarmManager) c.getSystemService(Context.ALARM_SERVICE);
        if (am != null) am.cancel(fire(c, group, id));
    }

    private static void ensureChannel(Context c, String name) {
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm == null) return;
        NotificationChannel ch = nm.getNotificationChannel(CHANNEL);
        if (ch == null) {
            ch = new NotificationChannel(CHANNEL, name == null || name.isEmpty() ? "Reminders" : name, NotificationManager.IMPORTANCE_HIGH);
            ch.enableVibration(true);
            nm.createNotificationChannel(ch);
        } else if (name != null && !name.isEmpty() && !name.contentEquals(ch.getName())) {
            // A language change renames it (the user's settings stay).
            ch.setName(name);
            nm.createNotificationChannel(ch);
        }
    }

    /** From ReminderReceiver at the time: post the group's notice for `id`. */
    static void post(Context c, String group, String id) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        JSONObject g = read(p, group);
        if (g == null) return;
        JSONArray items = g.optJSONArray("items");
        JSONObject it = null;
        for (int i = 0; items != null && i < items.length(); i++) {
            JSONObject x = items.optJSONObject(i);
            if (x != null && id.equals(x.optString("id"))) it = x;
        }
        // Taken back since (done, deleted): nothing to say.
        if (it == null) return;
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm == null) return;
        ensureChannel(c, g.optString("channel"));
        int nid = noticeId(group, id);
        String payload = it.optString("payload");
        Intent open = new Intent(c, ReminderOpen.class).setData(key(group, id))
                .putExtra("group", group).putExtra("payload", payload).putExtra("notice", nid);
        PendingIntent tap = PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder b = new Notification.Builder(c, CHANNEL)
                .setSmallIcon(android.R.drawable.ic_popup_reminder)
                .setContentTitle(it.optString("title"))
                .setCategory(Notification.CATEGORY_REMINDER)
                .setContentIntent(tap)
                .setAutoCancel(true)
                .setWhen(it.optLong("at"))
                .setShowWhen(true);
        String body = it.optString("body");
        if (!body.isEmpty()) b.setContentText(body);
        String action = g.optString("action");
        if (!action.isEmpty()) {
            Intent act = new Intent(c, ReminderReceiver.class).setAction(ACT).setData(key(group, id))
                    .putExtra("group", group).putExtra("payload", payload).putExtra("action", action).putExtra("notice", nid);
            PendingIntent pi = PendingIntent.getBroadcast(c, 0, act, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
            b.addAction(new Notification.Action.Builder(null, g.optString("label", action), pi).build());
        }
        nm.notify(nid, b.build());
    }

    static void dismiss(Context c, int notice) {
        NotificationManager nm = (NotificationManager) c.getSystemService(Context.NOTIFICATION_SERVICE);
        if (nm != null && notice != 0) nm.cancel(notice);
    }

    /** One line per event: group, kind ("open" or the action id), payload. */
    static synchronized void record(Context c, String group, String kind, String payload) {
        String line = clean(group) + "\t" + clean(kind) + "\t" + clean(payload) + "\n";
        try (FileOutputStream out = new FileOutputStream(new File(c.getFilesDir(), EVENTS), true)) {
            out.write(line.getBytes(StandardCharsets.UTF_8));
        } catch (Exception ignored) {
        }
    }

    private static String clean(String s) {
        return s == null ? "" : s.replace('\t', ' ').replace('\n', ' ');
    }
}
