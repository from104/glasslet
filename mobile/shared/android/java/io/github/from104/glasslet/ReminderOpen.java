package io.github.from104.glasslet;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/**
 * A tap on a reminder: notes what to open for the app, then brings the app
 * up. An activity, not a receiver: Android 12+ lets a notification start an
 * activity only directly. The app's singleTask activity keeps its first
 * intent, so the note (not the intent) carries what to open.
 */
public class ReminderOpen extends Activity {
    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        try {
            Intent i = getIntent();
            String group = i.getStringExtra("group");
            if (group != null) Reminders.record(this, group, "open", i.getStringExtra("payload"));
            Reminders.dismiss(this, i.getIntExtra("notice", 0));
            Intent app = getPackageManager().getLaunchIntentForPackage(getPackageName());
            if (app != null) {
                app.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED);
                startActivity(app);
            }
        } catch (Throwable ignored) {
        }
        finish();
    }
}
