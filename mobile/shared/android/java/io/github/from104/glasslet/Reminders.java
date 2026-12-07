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
    public static synchronized boolean schedule(Context c, String group, String channelName, String[] ids, long[] at,
            String[] titles, String[] bodies, String[] payloads, String actionId, String actionLabel) {
        SharedPreferences p = c.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        JSONObject old = read(p, group);
        JSONObject g = new JSONObject();
        JSONArray items = new JSONArray();
        java.util.HashMap<String, Long> next = new java.util.HashMap<>();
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
                next.put(ids[i], at[i]);
            }
            g.put("items", items);
        } catch (Exception e) {
            return false;
        }
        // Written (synchronously) before any alarm is set: ReminderReceiver
        // reads the list when one fires, which may be at once.
        if (!p.edit().putString("g:" + group, g.toString()).commit()) return false;
        ensureChannel(c, channelName);
        // Only alarms whose reminder left the list or moved are taken back. A
        // just-due one the app still lists keeps its alarm: an inexact or late
        // alarm may not have fired yet, and the list above still names it.
        JSONArray was = old == null ? null : old.optJSONArray("items");
        for (int i = 0; was != null && i < was.length(); i++) {
            JSONObject it = was.optJSONObject(i);
            if (it == null) continue;
            Long to = next.get(it.optString("id"));
            if (to == null || to != it.optLong("at")) cancel(c, group, it.optString("id"));
        }
        // Future ones are set again (the same alarm is replaced, and a newly
        // granted exact-alarm permission takes effect); a past one never is.
        long t = System.currentTimeMillis();
        for (int i = 0; i < ids.length; i++) {
            if (at[i] > t) set(c, group, ids[i], at[i]);
        }
        return true;
    }

    /** After a reboot or an update: every group's future reminders again. */
    static synchronized void restore(Context c) {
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
            try {
                am.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, pi);
            } catch (RuntimeException ignored) {
            }
        } catch (RuntimeException ignored) {
            // One alarm that fails (the app's alarm limit) does not stop the rest.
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
    static synchronized void post(Context c, String group, String id) {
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

    /**
     * The app takes `group`'s events (glasslet-mobile-shell
     * `reminders::take_events`): under the same lock as record(), so a tap
     * written meanwhile is never lost, and other groups' lines stay.
     */
    static synchronized String takeEvents(Context c, String group) {
        File f = new File(c.getFilesDir(), EVENTS);
        // Left by an older build that renamed the file before reading it.
        File old = new File(c.getFilesDir(), "glasslet-reminder-events.taking");
        StringBuilder mine = new StringBuilder();
        StringBuilder rest = new StringBuilder();
        for (File x : new File[] {old, f}) {
            if (!x.exists()) continue;
            String text;
            try {
                text = new String(java.nio.file.Files.readAllBytes(x.toPath()), StandardCharsets.UTF_8);
            } catch (Exception e) {
                continue;
            }
            for (String line : text.split("\n")) {
                if (line.isEmpty()) continue;
                (line.startsWith(clean(group) + "\t") ? mine : rest).append(line).append('\n');
            }
        }
        if (mine.length() == 0 && !old.exists()) return "";
        try {
            if (rest.length() == 0) {
                f.delete();
            } else {
                try (FileOutputStream out = new FileOutputStream(f, false)) {
                    out.write(rest.toString().getBytes(StandardCharsets.UTF_8));
                }
            }
            old.delete();
        } catch (Exception e) {
            // Not rewritten: hand nothing over, so nothing is taken twice.
            return "";
        }
        return mine.toString();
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
