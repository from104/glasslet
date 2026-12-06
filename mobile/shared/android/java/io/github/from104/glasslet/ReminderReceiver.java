package io.github.from104.glasslet;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** A reminder's time (post its notice) or its notice's action (note it for the app). */
public class ReminderReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        try {
            String group = i.getStringExtra("group");
            if (group == null) return;
            if (Reminders.FIRE.equals(i.getAction())) {
                String id = i.getStringExtra("id");
                if (id != null) Reminders.post(c, group, id);
            } else if (Reminders.ACT.equals(i.getAction())) {
                Reminders.record(c, group, i.getStringExtra("action"), i.getStringExtra("payload"));
                Reminders.dismiss(c, i.getIntExtra("notice", 0));
            }
        } catch (Throwable ignored) {
        }
    }
}
