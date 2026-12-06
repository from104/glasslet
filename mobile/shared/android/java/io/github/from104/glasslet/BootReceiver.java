package io.github.from104.glasslet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** After a reboot or an update, alarms and reminders are set again (AlarmManager forgets them). */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        try {
            Alarms.restore(c);
        } catch (Throwable ignored) {
        }
        try {
            Reminders.restore(c);
        } catch (Throwable ignored) {
        }
    }
}
