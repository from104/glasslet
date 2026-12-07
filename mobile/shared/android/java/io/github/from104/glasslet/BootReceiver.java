package io.github.from104.glasslet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** After a reboot or an update, alarms and reminders are set again (AlarmManager forgets them). */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        // Only the system's own broadcasts: the receiver is exported, and
        // another app must not be able to wake this one at will.
        String a = i == null ? null : i.getAction();
        if (!Intent.ACTION_BOOT_COMPLETED.equals(a) && !Intent.ACTION_MY_PACKAGE_REPLACED.equals(a)) return;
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
