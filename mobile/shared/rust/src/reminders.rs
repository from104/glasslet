//! Reminders an app posts itself while it is closed (MOBILE-DESIGN §4.2):
//! a plain notification at a time, with an optional action button, not
//! Clock's ringing alarm. Java side: `Reminders.java`, `ReminderReceiver`,
//! `ReminderOpen` and `BootReceiver` (each app's manifest lists them).
//!
//! The app hands over a group's whole list with [`schedule`] whenever it
//! may have changed (cheap: an unchanged list is not sent again). A tap on a
//! notice and its action button are written down by Java, even while the
//! app is dead; the app reads them with [`take_events`] at its start and on
//! a timer, and acts (open the item, mark it done).
use glasslet_num::to_int;
use std::collections::HashMap;
use std::sync::Mutex;

use jni::objects::{JObject, JValue};

/// One notice to post at `at_ms` (Unix ms, wall clock).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reminder {
    /// Unique in its group (an alarm is kept per id).
    pub id: String,
    pub at_ms: i64,
    pub title: String,
    /// The second line; may be empty.
    pub body: String,
    /// What the app gets back with a tap or the action (an item's id).
    pub payload: String,
}

/// The notices' one button, e.g. `Action { id: "done", label: "완료" }`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Action {
    pub id: String,
    pub label: String,
}

/// A tap (`kind` "open") or an action (`kind` = the action's id) on a
/// group's notice, with the reminder's payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub group: String,
    pub kind: String,
    pub payload: String,
}

/// The most a group keeps scheduled (`AlarmManager` allows 500 an app).
pub const MAX: usize = 64;

/// How long a due reminder stays in the list callers hand over: an alarm
/// Android delays (no exact-alarm permission, deep sleep) must still find it.
pub const GRACE_MS: i64 = 30 * 60_000;

static LAST: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Forgets what was handed over, so the next [`schedule`] sends its list
/// again: after the app was away (the exact-alarm permission may have
/// changed in the system settings) and when `android_main` ends.
pub fn forget() {
    *LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

fn digest(channel: &str, list: &[Reminder], action: Option<&Action>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (channel, list, action).hash(&mut h);
    h.finish()
}

/// Replaces `group`'s reminders with `list` (the first [`MAX`]). `channel_name` is
/// the notification channel's name the user sees in the system settings.
/// Asks for the notification permission once, the first time a list is
/// not empty. False when Java could not be reached (no activity) or did not
/// store the list; then the next call tries again.
///
/// A just-due reminder may stay in `list` for a while (callers keep
/// [`GRACE_MS`]): Java never sets an alarm for a past time, but it keeps
/// that reminder's pending alarm and text, so a late (inexact) alarm still
/// posts it.
pub fn schedule(
    group: &str,
    channel_name: &str,
    list: &[Reminder],
    action: Option<&Action>,
) -> bool {
    let list = &list[..list.len().min(MAX)];
    let sum = digest(channel_name, list, action);
    {
        let sent = LAST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if sent.as_ref().and_then(|m| m.get(group)) == Some(&sum) {
            return true;
        }
    }
    let ok = crate::java::with_env(|env, act, class| {
        let n = to_int::<i32>(list.len());
        let ids = str_array(env, list.iter().map(|r| r.id.as_str()))?;
        let titles = str_array(env, list.iter().map(|r| r.title.as_str()))?;
        let bodies = str_array(env, list.iter().map(|r| r.body.as_str()))?;
        let payloads = str_array(env, list.iter().map(|r| r.payload.as_str()))?;
        let at = env.new_long_array(n)?;
        let ms: Vec<i64> = list.iter().map(|r| r.at_ms).collect();
        env.set_long_array_region(&at, 0, &ms)?;
        let g = env.new_string(group)?;
        let ch = env.new_string(channel_name)?;
        let aid = env.new_string(action.map_or("", |a| a.id.as_str()))?;
        let alabel = env.new_string(action.map_or("", |a| a.label.as_str()))?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        env.call_static_method(
            class,
            "scheduleReminders",
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[J[Ljava/lang/String;[Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z",
            &[JValue::Object(act), JValue::Object(&g), JValue::Object(&ch), JValue::Object(&ids), JValue::Object(&at), JValue::Object(&titles), JValue::Object(&bodies), JValue::Object(&payloads), JValue::Object(&aid), JValue::Object(&alabel)],
        )?
        .z()
    })
    .unwrap_or(false);
    log::info!(
        "reminders: {group}: {} handed over ({})",
        list.len(),
        if ok { "ok" } else { "failed" }
    );
    if ok {
        if !list.is_empty() {
            static ASKED: std::sync::Once = std::sync::Once::new();
            ASKED.call_once(crate::java::ask_notifications);
        }
        LAST.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(HashMap::new)
            .insert(group.to_string(), sum);
    }
    ok
}

fn str_array<'l, 's>(
    env: &mut jni::JNIEnv<'l>,
    v: impl ExactSizeIterator<Item = &'s str>,
) -> jni::errors::Result<jni::objects::JObjectArray<'l>> {
    let arr = env.new_object_array(to_int(v.len()), "java/lang/String", JObject::null())?;
    for (i, x) in v.enumerate() {
        let s = env.new_string(x)?;
        env.set_object_array_element(&arr, to_int(i), &s)?;
        env.delete_local_ref(s)?;
    }
    Ok(arr)
}

/// Taps and actions on `group`'s notices since the last call, oldest first.
/// Java hands them over under the lock its writer holds
/// (`Reminders.takeEvents`), so a tap written meanwhile is not lost.
#[must_use]
pub fn take_events(group: &str) -> Vec<Event> {
    let text = crate::java::with_env(|env, act, class| {
        let g = env.new_string(group)?;
        let class = jni::objects::JClass::from(env.new_local_ref(class)?);
        let s = env
            .call_static_method(
                class,
                "takeReminderEvents",
                "(Landroid/app/Activity;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(act), JValue::Object(&g)],
            )?
            .l()?;
        if s.is_null() {
            return Ok(String::new());
        }
        let s = jni::objects::JString::from(s);
        Ok(env.get_string(&s)?.into())
    })
    .unwrap_or_default();
    parse(&text)
        .into_iter()
        .filter(|e| e.group == group)
        .collect()
}

fn parse(text: &str) -> Vec<Event> {
    text.lines()
        .filter_map(|l| {
            let mut c = l.splitn(3, '\t');
            let (g, k, p) = (c.next()?, c.next()?, c.next().unwrap_or(""));
            (!g.is_empty() && !k.is_empty()).then(|| Event {
                group: g.into(),
                kind: k.into(),
                payload: p.into(),
            })
        })
        .collect()
}
