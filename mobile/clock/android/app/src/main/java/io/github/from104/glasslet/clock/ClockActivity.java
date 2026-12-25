package io.github.from104.glasslet.clock;

import android.app.NativeActivity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;

import io.github.from104.glasslet.Alarms;
import io.github.from104.glasslet.Helper;

/**
 * Clock's one screen. Opened by a ringing alarm it turns the screen on and
 * shows over the lock screen from the first frame, not only once the Rust
 * side rings (Helper.playSound). Helper.stopSound takes that back.
 */
public final class ClockActivity extends NativeActivity {
    /** A ring starts within this, or the lock screen covers the app again. */
    private static final long RING_WAIT_MS = 15_000;
    private final Handler ui = new Handler(Looper.getMainLooper());

    @Override
    protected void onCreate(Bundle state) {
        overLock(getIntent());
        super.onCreate(state);
    }

    @Override
    protected void onNewIntent(Intent in) {
        super.onNewIntent(in);
        overLock(in);
    }

    private void overLock(Intent in) {
        // An old intent (Recents, a re-creation) or a dismissed alarm: nothing rings.
        if (in == null || !in.getBooleanExtra(Alarms.RING, false) || !Alarms.posted(this)) return;
        setShowWhenLocked(true);
        setTurnScreenOn(true);
        ui.removeCallbacksAndMessages(null);
        ui.postDelayed(() -> {
            if (Helper.ringing()) return;
            setShowWhenLocked(false);
            setTurnScreenOn(false);
        }, RING_WAIT_MS);
    }

    @Override
    protected void onDestroy() {
        ui.removeCallbacksAndMessages(null);
        super.onDestroy();
    }
}
