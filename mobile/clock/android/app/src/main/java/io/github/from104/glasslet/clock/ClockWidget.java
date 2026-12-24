package io.github.from104.glasslet.clock;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.text.format.DateFormat;
import android.view.View;
import android.widget.RemoteViews;

import java.util.Calendar;
import java.util.Locale;

/**
 * The home screen widgets: the time and date (TextClock and AnalogClock keep
 * them current) and the next alarm Clock set. A tap opens Clock. This one is
 * plain text; FlipWidget and DialWidget are the same with another layout.
 * The alarm list is the one Alarms.schedule keeps; it sends REFRESH.
 */
public class ClockWidget extends AppWidgetProvider {
    /** Sent by Alarms.schedule (any change to the list). */
    public static final String REFRESH = "io.github.from104.glasslet.WIDGET";

    /** The layout, with root, date and alarm views. */
    int layout() {
        return R.layout.clock_widget;
    }

    @Override
    public void onUpdate(Context c, AppWidgetManager m, int[] ids) {
        RemoteViews v = views(c);
        for (int id : ids) m.updateAppWidget(id, v);
    }

    @Override
    public void onReceive(Context c, Intent in) {
        super.onReceive(c, in);
        String a = in.getAction();
        if (a == null) return;
        switch (a) {
            case REFRESH:
            case "android.app.action.NEXT_ALARM_CLOCK_CHANGED":
            case Intent.ACTION_TIME_CHANGED:
            case Intent.ACTION_TIMEZONE_CHANGED:
            case Intent.ACTION_LOCALE_CHANGED:
                refresh(c);
                break;
            default:
                break;
        }
    }

    private void refresh(Context c) {
        AppWidgetManager m = AppWidgetManager.getInstance(c);
        int[] ids = m.getAppWidgetIds(new ComponentName(c, getClass()));
        if (ids.length > 0) m.updateAppWidget(ids, views(c));
    }

    private RemoteViews views(Context c) {
        RemoteViews v = new RemoteViews(c.getPackageName(), layout());
        String day = DateFormat.getBestDateTimePattern(Locale.getDefault(), "MMMMdEEEE");
        v.setCharSequence(R.id.date, "setFormat12Hour", day);
        v.setCharSequence(R.id.date, "setFormat24Hour", day);
        String next = nextAlarm(c);
        if (next == null) {
            v.setViewVisibility(R.id.alarm, View.GONE);
        } else {
            v.setViewVisibility(R.id.alarm, View.VISIBLE);
            v.setTextViewText(R.id.alarm, next);
            v.setContentDescription(R.id.alarm, c.getString(R.string.next_alarm, next));
        }
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        if (open != null) {
            open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
            v.setOnClickPendingIntent(R.id.root, PendingIntent.getActivity(c, 0, open,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        }
        return v;
    }

    /** "07:30 Wake up", "Tomorrow 07:30", "Fri 07:30 ..."; null when none is set. */
    private static String nextAlarm(Context c) {
        SharedPreferences p = c.getSharedPreferences("glasslet_alarms", Context.MODE_PRIVATE);
        String times = p.getString("at", "");
        if (times.isEmpty()) return null;
        String[] t = times.split(",");
        String[] n = p.getString("titles", "").split("\u001f", -1);
        long now = System.currentTimeMillis();
        long best = Long.MAX_VALUE;
        String title = "";
        for (int i = 0; i < t.length; i++) {
            long at;
            try {
                at = Long.parseLong(t[i]);
            } catch (NumberFormatException e) {
                continue;
            }
            if (at > now && at < best) {
                best = at;
                title = i < n.length ? n[i] : "";
            }
        }
        if (best == Long.MAX_VALUE) return null;
        Calendar when = Calendar.getInstance();
        when.setTimeInMillis(best);
        Calendar today = Calendar.getInstance();
        String clock = DateFormat.getTimeFormat(c).format(when.getTime());
        int days = dayNumber(when) - dayNumber(today);
        String s;
        if (days == 0) {
            s = clock;
        } else if (days == 1) {
            s = c.getString(R.string.tomorrow) + " " + clock;
        } else {
            String wd = DateFormat.getBestDateTimePattern(Locale.getDefault(), days < 7 ? "EEE" : "MMMdEEE");
            s = DateFormat.format(wd, when) + " " + clock;
        }
        return title.isEmpty() ? s : s + " · " + title;
    }

    private static int dayNumber(Calendar k) {
        return k.get(Calendar.YEAR) * 400 + k.get(Calendar.DAY_OF_YEAR);
    }
}
