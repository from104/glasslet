package io.github.from104.glasslet.clock;

import android.content.Context;
import android.os.SystemClock;
import android.view.View;
import android.widget.RemoteViews;

/** Two tiles: the next alarm, and the next timer counting down. */
public final class NextWidget extends ClockWidget {
    @Override
    int layout() {
        return R.layout.next_widget;
    }

    @Override
    void fill(Context c, RemoteViews v) {
        Next a = next(c, false);
        v.setTextViewText(R.id.alarm_name, a == null || a.title.isEmpty() ? c.getString(R.string.alarm) : a.title);
        v.setTextViewText(R.id.alarm_time, a == null ? c.getString(R.string.none) : clock(c, a.at));
        String day = a == null ? "" : day(c, a.at);
        v.setTextViewText(R.id.alarm_day, day);
        v.setViewVisibility(R.id.alarm_day, day.isEmpty() ? View.GONE : View.VISIBLE);

        Next t = next(c, true);
        v.setTextViewText(R.id.timer_name, t == null || t.title.isEmpty() ? c.getString(R.string.timer) : t.title);
        v.setViewVisibility(R.id.timer_time, t == null ? View.GONE : View.VISIBLE);
        v.setViewVisibility(R.id.timer_none, t == null ? View.VISIBLE : View.GONE);
        // The system counts it down; nothing to update each second.
        long base = t == null ? 0 : SystemClock.elapsedRealtime() + t.at - System.currentTimeMillis();
        v.setChronometer(R.id.timer_time, base, null, t != null);
    }
}
