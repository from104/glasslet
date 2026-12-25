//! Where a half-opened screen bends (Fold.java), for the `Posture` global of
//! glasslet-ui. Told on every change; nothing is polled.
use jni::objects::{JClass, JObject, JValue};
use jni::sys::{jboolean, jfloat};
use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

/// The bend in the window, in logical pixels: left, top, right, bottom. None: flat.
pub type Bend = Option<[f32; 4]>;

type Told = Box<dyn Fn(Bend) + Send>;
static TOLD: Mutex<Option<Told>> = Mutex::new(None);

/// Calls `f` in the event loop now (if the screen is bent) and on each change.
pub fn follow(f: impl Fn(Bend) + Send + Clone + 'static) {
    *TOLD.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(move |bend| {
        let f = f.clone();
        let _ = slint::invoke_from_event_loop(move || f(bend));
    }));
    crate::java::with_env(|env, act, class| {
        let loader = env
            .call_method(class, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
            .l()?;
        let name = env.new_string("io.github.from104.glasslet.Fold")?;
        let fold = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        let fold = JClass::from(fold);
        env.register_native_methods(
            &fold,
            &[jni::NativeMethod {
                name: "changed".into(),
                sig: "(ZFFFF)V".into(),
                fn_ptr: changed as *mut c_void,
            }],
        )?;
        env.call_static_method(
            &fold,
            "watch",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(act)],
        )?;
        Ok(())
    });
}

/// `Fold.changed`, on Java's UI thread.
extern "system" fn changed(
    _env: jni::JNIEnv,
    _class: JObject,
    on: jboolean,
    left: jfloat,
    top: jfloat,
    right: jfloat,
    bottom: jfloat,
) {
    let bend = (on != 0).then_some([left, top, right, bottom]);
    if let Some(f) = &*TOLD.lock().unwrap_or_else(PoisonError::into_inner) {
        f(bend);
    }
}

/// Keeps a window's `Posture` (glasslet-ui) with the screen's bend.
#[macro_export]
macro_rules! follow_fold {
    ($ui:expr, $posture:ident) => {{
        let weak = slint::ComponentHandle::as_weak($ui);
        $crate::fold::follow(move |bend| {
            let Some(ui) = weak.upgrade() else { return };
            let [l, t, r, b] = bend.unwrap_or_default();
            let p = slint::ComponentHandle::global::<$posture>(&ui);
            // Where first: the panes glide to it.
            if bend.is_some() {
                p.set_left(l);
                p.set_top(t);
                p.set_right(r);
                p.set_bottom(b);
            }
            p.set_stand(bend.is_some() && r - l > b - t);
            p.set_book(bend.is_some() && r - l < b - t);
        });
    }};
}
