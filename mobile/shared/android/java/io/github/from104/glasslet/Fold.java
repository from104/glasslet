package io.github.from104.glasslet;

import android.app.Activity;
import android.content.Context;
import android.graphics.Rect;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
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

    /** Registered by fold.rs. The bend in the window, in dp; `on` false: flat. */
    private static native void changed(boolean on, float left, float top, float right, float bottom);

    public static void watch(Activity a) {
        a.runOnUiThread(() -> {
            if (a.isFinishing() || a.isDestroyed()) return;
            try {
                Object ext = Class.forName("androidx.window.extensions.WindowExtensionsProvider")
                        .getMethod("getWindowExtensions").invoke(null);
                Object layout = ext == null ? null : Class.forName("androidx.window.extensions.WindowExtensions")
                        .getMethod("getWindowLayoutComponent").invoke(ext);
                if (layout == null) return;
                listen(Class.forName("androidx.window.extensions.layout.WindowLayoutComponent"), layout, a);
            } catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
                android.util.Log.i("glasslet", "no fold: " + e);
            }
        });
    }

    private static void listen(Class<?> component, Object layout, Activity a) throws ReflectiveOperationException {
        try {
            component.getMethod("addWindowLayoutInfoListener", Activity.class, Consumer.class)
                    .invoke(layout, a, (Consumer<Object>) info -> tell(a, info));
        } catch (NoSuchMethodException e) {
            // Newer extensions may keep only the listener with their own Consumer.
            Class<?> own = Class.forName("androidx.window.extensions.core.util.function.Consumer");
            Object tell = Proxy.newProxyInstance(own.getClassLoader(), new Class<?>[] {own}, (self, m, args) -> {
                switch (m.getName()) {
                    case "accept": tell(a, args[0]); return null;
                    case "equals": return self == args[0];
                    case "hashCode": return System.identityHashCode(self);
                    default: return "Fold";
                }
            });
            component.getMethod("addWindowLayoutInfoListener", Context.class, own).invoke(layout, a, tell);
        }
    }

    private static void tell(Activity a, Object info) {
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
        // Divided here: an app opened again hears of the bend before Slint's
        // window knows its own scale.
        float dp = a.getResources().getDisplayMetrics().density;
        if (at == null) changed(false, 0, 0, 0, 0);
        else changed(true, at.left / dp, at.top / dp, at.right / dp, at.bottom / dp);
    }
}
