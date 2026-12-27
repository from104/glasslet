package io.github.from104.glasslet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** An alarm's time came (AlarmManager): ring through a notification. Also the notification's Dismiss. */
public class AlarmReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        try {
            if (Alarms.DISMISS.equals(i.getAction())) Alarms.dismiss(c);
            else {
                Alarms.ring(c, i.getStringExtra("title"));
                // The next one now.
                Alarms.widgets(c);
            }
        } catch (Throwable ignored) {
        }
    }
}
