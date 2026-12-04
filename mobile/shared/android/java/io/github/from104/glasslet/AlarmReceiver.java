package io.github.from104.glasslet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** An alarm's time came (AlarmManager): ring through a notification. */
public class AlarmReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        try {
            Alarms.ring(c, i.getStringExtra("title"));
        } catch (Throwable ignored) {
        }
    }
}
