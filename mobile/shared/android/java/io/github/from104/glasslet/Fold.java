package io.github.from104.glasslet;

import android.app.Activity;
import android.graphics.Rect;
import java.lang.reflect.Method;
import java.util.List;
import java.util.function.Consumer;

/**
 * Where a half-opened screen bends (glasslet-mobile-shell fold.rs). Read
 * from the phone's own window extensions, which Jetpack's androidx.window
 * wraps: by reflection, as that library and its Kotlin runtime would add
 * more to each app than this whole class. A phone without them never bends.
 */
public final class Fold {
    private Fold() {}

    /** Registered by fold.rs. The bend in window pixels; `on` false: flat. */
    private static native void changed(boolean on, int left, int top, int right, int bottom);

    public static void watch(Activity a) {
        a.runOnUiThread(() -> {
            if (a.isFinishing() || a.isDestroyed()) return;
            try {
                Object ext = Class.forName("androidx.window.extensions.WindowExtensionsProvider")
                        .getMethod("getWindowExtensions").invoke(null);
                Object layout = ext == null ? null : Class.forName("androidx.window.extensions.WindowExtensions")
                        .getMethod("getWindowLayoutComponent").invoke(ext);
                if (layout == null) return;
                Class.forName("androidx.window.extensions.layout.WindowLayoutComponent")
                        .getMethod("addWindowLayoutInfoListener", Activity.class, Consumer.class)
                        .invoke(layout, a, (Consumer<Object>) Fold::tell);
            } catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
                android.util.Log.i("glasslet", "no fold: " + e);
            }
        });
    }

    private static void tell(Object info) {
        Rect at = null;
        try {
            Method features = Class.forName("androidx.window.extensions.layout.WindowLayoutInfo")
                    .getMethod("getDisplayFeatures");
            Class<?> fold = Class.forName("androidx.window.extensions.layout.FoldingFeature");
            for (Object f : (List<?>) features.invoke(info)) {
                if (!fold.isInstance(f)) continue;
                // FoldingFeature: STATE_HALF_OPENED = 2.
                if ((int) fold.getMethod("getState").invoke(f) != 2) continue;
                at = (Rect) fold.getMethod("getBounds").invoke(f);
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            android.util.Log.w("glasslet", "fold not read: " + e);
        }
        if (at == null) changed(false, 0, 0, 0, 0);
        else changed(true, at.left, at.top, at.right, at.bottom);
    }
}
