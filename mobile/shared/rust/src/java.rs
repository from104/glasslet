//! Calls into `io.github.from104.glasslet.Helper` (mobile/shared/android),
//! which each app's Gradle build compiles in. Loaded through the activity's
//! class loader: `FindClass` on a native thread sees only system classes.
use glasslet_num::to_int;
use jni::JavaVM;
use jni::objects::{JObject, JString, JValue};

const HELPER: &str = "io.github.from104.glasslet.Helper";

pub(crate) fn with_env<R>(
    f: impl FnOnce(&mut jni::JNIEnv, &JObject, &JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let app = crate::app()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    // Borrowed from android-activity; a JObject does not free its reference.
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    // A frame frees the call's local references: this thread never returns
    // to Java, so they would pile up (the theme check runs every second).
    if env.push_local_frame(32).is_err() {
        let _ = env.exception_clear();
        return None;
    }
    let out = (|| {
        let loader = env
            .call_method(
                &activity,
                "getClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )?
            .l()?;
        let name = env.new_string(HELPER)?;
        let class = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        f(&mut env, &activity, &class)
    })();
    if out.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    // SAFETY: the frame pushed above; nothing made in it is used after this.
    let _ = unsafe { env.pop_local_frame(&JObject::null()) };
    match out {
        Ok(r) => Some(r),
        Err(e) => {
            log::warn!("java call failed: {e}");
            None
        }
    }
}

/// Puts text on the clipboard.
#[must_use]
pub fn set_clipboard(text: &str) -> bool {
    with_env(|env, act, class| {
        let s = env.new_string(text)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "setClipboard",
            "(Landroid/app/Activity;Ljava/lang/String;)Z",
            &[JValue::Object(act), JValue::Object(&s)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// The clipboard's text, if any (only while the app has focus).
#[must_use]
pub fn clipboard() -> Option<String> {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        let v = env
            .call_static_method(
                class,
                "getClipboard",
                "(Landroid/app/Activity;)Ljava/lang/String;",
                &[JValue::Object(act)],
            )?
            .l()?;
        if v.is_null() {
            return Ok(None);
        }
        let s: String = env.get_string(&JString::from(v))?.into();
        Ok(Some(s))
    })
    .flatten()
}

fn act_str(method: &str, a: &str) {
    with_env(|env, act, class| {
        let s = env.new_string(a)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            method,
            "(Landroid/app/Activity;Ljava/lang/String;)V",
            &[JValue::Object(act), JValue::Object(&s)],
        )?;
        Ok(())
    });
}

/// A short tap feel: 0 light (a key), 1 medium (copy, paste).
pub fn haptic(strength: i32) {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "haptic",
            "(Landroid/app/Activity;I)V",
            &[JValue::Object(act), JValue::Int(strength)],
        )?;
        Ok(())
    });
}

/// Opens a web address in the browser.
pub fn open_url(url: &str) {
    act_str("openUrl", url);
}

/// The system share sheet with `text` (and a file name for apps that save it).
/// False when it could not be offered (too big for an intent, no activity).
#[must_use]
pub fn share_text(name: &str, text: &str) -> bool {
    with_env(|env, act, class| {
        let n = env.new_string(name)?;
        let s = env.new_string(text)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "shareText",
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Z",
            &[JValue::Object(act), JValue::Object(&n), JValue::Object(&s)],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// The system share sheet with `text` as the file `file` (a .md name).
/// False when it could not be offered.
#[must_use]
pub fn share_file(name: &str, file: &str, text: &str) -> bool {
    with_env(|env, act, class| {
        let n = env.new_string(name)?;
        let f = env.new_string(file)?;
        let s = env.new_string(text)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "shareFile",
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
            &[
                JValue::Object(act),
                JValue::Object(&n),
                JValue::Object(&f),
                JValue::Object(&s),
            ],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// `QCalc`: portrait on phones; tablets turn freely.
pub fn portrait_on_phones() {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "portraitOnPhones",
            "(Landroid/app/Activity;)V",
            &[JValue::Object(act)],
        )?;
        Ok(())
    });
}

/// The phone is in its dark theme now.
#[must_use]
pub fn is_night() -> Option<bool> {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "isNight",
            "(Landroid/app/Activity;)Z",
            &[JValue::Object(act)],
        )?
        .z()
    })
}

/// Dark bar icons for a light app, light ones for a dark app.
pub fn set_light_bars(light: bool) {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "setLightBars",
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(act), JValue::Bool(light.into())],
        )?;
        Ok(())
    });
}

/// Ring a WAV file at alarm volume (Glasslet Clock): looping and growing
/// louder, or once (`looping` false, the settings' "Try").
pub fn play_sound(path: &str, looping: bool) {
    with_env(|env, act, class| {
        let s = env.new_string(path)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "playSound",
            "(Landroid/app/Activity;Ljava/lang/String;Z)V",
            &[
                JValue::Object(act),
                JValue::Object(&s),
                JValue::Bool(looping.into()),
            ],
        )?;
        Ok(())
    });
}

fn act_only(method: &str) {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            method,
            "(Landroid/app/Activity;)V",
            &[JValue::Object(act)],
        )?;
        Ok(())
    });
}

/// Stop ringing; `done` also takes the alarm notice away.
pub fn stop_sound(done: bool) {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "stopSound",
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(act), JValue::Bool(done.into())],
        )?;
        Ok(())
    });
}

/// Android 13+: the notification permission (an alarm rings through one
/// while the app is closed).
pub fn ask_notifications() {
    act_only("askNotifications");
}

/// Hand the next fire times (Unix ms) and titles to `AlarmManager`, so they
/// ring while the app is closed. Replaces the list given before.
pub fn schedule_alarms(list: &[(i64, String)]) {
    with_env(|env, act, class| {
        let at = env.new_long_array(to_int(list.len()))?;
        let ms: Vec<i64> = list.iter().map(|(t, _)| *t).collect();
        env.set_long_array_region(&at, 0, &ms)?;
        let titles = env.new_object_array(
            to_int(list.len()),
            "java/lang/String",
            jni::objects::JObject::null(),
        )?;
        for (i, (_, t)) in list.iter().enumerate() {
            let s = env.new_string(t)?;
            env.set_object_array_element(&titles, to_int(i), &s)?;
            env.delete_local_ref(s)?;
        }
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "scheduleAlarms",
            "(Landroid/app/Activity;[J[Ljava/lang/String;)V",
            &[
                JValue::Object(act),
                JValue::Object(&at),
                JValue::Object(&titles),
            ],
        )?;
        Ok(())
    });
}

/// When Dismiss was pressed on an alarm's notice (Unix ms), once.
#[must_use]
pub fn take_dismissed() -> Option<i64> {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "takeDismissed",
            "(Landroid/app/Activity;)J",
            &[JValue::Object(act)],
        )?
        .j()
    })
    .filter(|at| *at != 0)
}

/// What keeps an alarm off a dark, locked screen (Alarms.java): "notices",
/// "screen" or "".
#[must_use]
pub fn alarm_blocked() -> String {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        let s = env
            .call_static_method(
                class,
                "alarmBlocked",
                "(Landroid/app/Activity;)Ljava/lang/String;",
                &[JValue::Object(act)],
            )?
            .l()?;
        let s = jni::objects::JString::from(s);
        Ok(env.get_string(&s)?.into())
    })
    .unwrap_or_default()
}

/// Open the system's page where [`alarm_blocked`] is allowed.
pub fn alarm_unblock() {
    act_only("alarmUnblock");
}

/// The phone's font size setting (Settings > Display > Font size), 1.0 at
/// the default.
#[must_use]
pub fn font_scale() -> Option<f32> {
    with_env(|env, act, _| {
        let res = env
            .call_method(
                act,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
        let conf = env
            .call_method(
                &res,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
        env.get_field(&conf, "fontScale", "F")?.f()
    })
}

/// Screen-offs since the first call (Memo's lock closes on them).
#[must_use]
pub fn screen_offs() -> Option<i32> {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "screenOffs",
            "(Landroid/app/Activity;)I",
            &[JValue::Object(act)],
        )?
        .i()
    })
}

/// Memo's lock by the phone's own lock (Helper.bio, LockBio.java):
/// `cmd` "available", "stored", "forget", "open", "take". None: the call
/// failed (nothing was started).
#[must_use]
pub fn bio(cmd: &str, arg: &str) -> Option<String> {
    with_env(|env, act, class| {
        let c = env.new_string(cmd)?;
        let a = env.new_string(arg)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        let v = env
            .call_static_method(
                class,
                "bio",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(act), JValue::Object(&c), JValue::Object(&a)],
            )?
            .l()?;
        if v.is_null() {
            return Ok(String::new());
        }
        let s: String = env.get_string(&JString::from(v))?.into();
        Ok(s)
    })
}

/// Keep `keys` behind the phone's lock (its prompt follows; the answer
/// through `bio("take")`). The Java copy is wiped there. False: not started.
#[must_use]
pub fn bio_save(keys: &[u8], title: &str) -> bool {
    with_env(|env, act, class| {
        let k = env.byte_array_from_slice(keys)?;
        let t = env.new_string(title)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "bioSave",
            "(Landroid/app/Activity;[BLjava/lang/String;)V",
            &[JValue::Object(act), JValue::Object(&k), JValue::Object(&t)],
        )?;
        Ok(())
    })
    .is_some()
}

/// The keys the phone's lock opened ("ok"), taken once; the Java copy is
/// wiped here.
#[must_use]
pub fn bio_keys() -> Option<zeroize::Zeroizing<Vec<u8>>> {
    with_env(|env, act, class| {
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        let v = env
            .call_static_method(
                class,
                "bioKeys",
                "(Landroid/app/Activity;)[B",
                &[JValue::Object(act)],
            )?
            .l()?;
        if v.is_null() {
            return Ok(None);
        }
        let arr = jni::objects::JByteArray::from(v);
        let out = zeroize::Zeroizing::new(env.convert_byte_array(&arr)?);
        let zeros = vec![0i8; out.len()];
        env.set_byte_array_region(&arr, 0, &zeros)?;
        Ok(Some(out))
    })
    .flatten()
}
