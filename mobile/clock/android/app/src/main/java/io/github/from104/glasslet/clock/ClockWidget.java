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
import java.util.Date;
import java.util.Locale;

/**
 * The home screen widgets: the time and date (TextClock and AnalogClock keep
 * them current) and the next alarm Clock set. A tap opens Clock. This one is
 * plain text; FlipWidget and DialWidget are the same with another layout,
 * NextWidget shows the next alarm and the next timer.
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
        fill(c, v);
        Intent open = c.getPackageManager().getLaunchIntentForPackage(c.getPackageName());
        if (open != null) {
            open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
            v.setOnClickPendingIntent(R.id.root, PendingIntent.getActivity(c, 0, open,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        }
        return v;
    }

    /** What the layout says. */
    void fill(Context c, RemoteViews v) {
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
    }

    /** The next time to ring and its title. */
    static final class Next {
        long at = Long.MAX_VALUE;
        String title = "";
    }

    /** The next alarm, or the next timer to end; null when none is set. */
    static Next next(Context c, boolean timer) {
        SharedPreferences p = c.getSharedPreferences("glasslet_alarms", Context.MODE_PRIVATE);
        String times = p.getString("at", "");
        if (times.isEmpty()) return null;
        String[] t = times.split(",");
        String[] n = p.getString("titles", "").split("\u001f", -1);
        String kinds = p.getString("timers", "");
        long now = System.currentTimeMillis();
        Next best = new Next();
        for (int i = 0; i < t.length; i++) {
            if (timer != (i < kinds.length() && kinds.charAt(i) == 't')) continue;
            long at;
            try {
                at = Long.parseLong(t[i]);
            } catch (NumberFormatException e) {
                continue;
            }
            if (at > now && at < best.at) {
                best.at = at;
                best.title = i < n.length ? n[i] : "";
            }
        }
        return best.at == Long.MAX_VALUE ? null : best;
    }

    /** "07:30 · Wake up", "Tomorrow 07:30", "Fri 07:30 ..."; null when none is set. */
    private static String nextAlarm(Context c) {
        Next n = next(c, false);
        if (n == null) return null;
        String day = day(c, n.at);
        String s = (day.isEmpty() ? "" : day + " ") + clock(c, n.at);
        return n.title.isEmpty() ? s : s + " · " + n.title;
    }

    static String clock(Context c, long at) {
        return DateFormat.getTimeFormat(c).format(new Date(at));
    }

    /** "" today, "Tomorrow", a weekday, or a date. */
    static String day(Context c, long at) {
        Calendar when = Calendar.getInstance();
        when.setTimeInMillis(at);
        int days = dayNumber(when) - dayNumber(Calendar.getInstance());
        if (days == 0) return "";
        if (days == 1) return c.getString(R.string.tomorrow);
        String wd = DateFormat.getBestDateTimePattern(Locale.getDefault(), days < 7 ? "EEE" : "MMMdEEE");
        return DateFormat.format(wd, when).toString();
    }

    private static int dayNumber(Calendar k) {
        return k.get(Calendar.YEAR) * 400 + k.get(Calendar.DAY_OF_YEAR);
    }
}
