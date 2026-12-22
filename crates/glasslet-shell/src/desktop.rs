//! The desktop around the app (Linux, over D-Bus with zbus, already in the
//! tree): system notifications with buttons, and whether a tray host is
//! there to show a tray icon. Elsewhere these do nothing.

#[cfg(all(unix, not(target_os = "macos")))]
use std::sync::Mutex;
use std::sync::mpsc::Sender;

/// Shown notifications by the caller's tag, to close them later.
#[cfg(all(unix, not(target_os = "macos")))]
static SHOWN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// A notification's button was pressed (`action`), or it was closed
/// (`action` = ""). `tag` is what the caller gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub tag: String,
    pub action: String,
}

/// Show a desktop notification with buttons (`(id, label)`), and send the
/// answer to `reply`. Returns at once; the work is on a thread.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn notify(
    app: &str,
    icon: &str,
    summary: &str,
    body: &str,
    actions: &[(&str, &str)],
    tag: &str,
    reply: Option<Sender<Answer>>,
) {
    let (app, icon, summary, body, tag) = (
        app.to_owned(),
        icon.to_owned(),
        summary.to_owned(),
        body.to_owned(),
        tag.to_owned(),
    );
    let actions: Vec<String> = actions
        .iter()
        .flat_map(|(a, l)| [a.to_string(), l.to_string()])
        .collect();
    let _ = std::thread::Builder::new()
        .name("glasslet-notify".into())
        .spawn(move || {
            let _ = zbus::block_on(notify_async(app, icon, summary, body, actions, tag, reply));
        });
}

#[cfg(all(unix, not(target_os = "macos")))]
async fn notify_async(
    app: String,
    icon: String,
    summary: String,
    body: String,
    actions: Vec<String>,
    tag: String,
    reply: Option<Sender<Answer>>,
) -> zbus::Result<()> {
    use futures_util::StreamExt;
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let conn = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;
    let invoked = proxy.receive_signal("ActionInvoked").await?;
    let closed = proxy.receive_signal("NotificationClosed").await?;
    let mut hints: HashMap<&str, Value> = HashMap::new();
    // Normal: the app's own window is where it is answered; the desktop
    // lets this one go by itself, and the app closes it when answered.
    hints.insert("urgency", Value::U8(1));
    hints.insert("category", Value::from("x-glasslet.alarm"));
    let id: u32 = proxy
        .call(
            "Notify",
            &(
                app.as_str(),
                0u32,
                icon.as_str(),
                summary.as_str(),
                body.as_str(),
                &actions,
                hints,
                -1i32,
            ),
        )
        .await?;
    if let Ok(mut v) = SHOWN.lock() {
        v.push((tag.clone(), id));
    }
    let Some(reply) = reply else { return Ok(()) };
    // Both signals in one stream: (closed?, message).
    let mut both =
        futures_util::stream::select(invoked.map(|m| (false, m)), closed.map(|m| (true, m)));
    while let Some((was_closed, m)) = both.next().await {
        let (nid, action) = if was_closed {
            match m.body().deserialize::<(u32, u32)>() {
                Ok((n, _)) => (n, String::new()),
                Err(_) => continue,
            }
        } else {
            match m.body().deserialize::<(u32, String)>() {
                Ok(x) => x,
                Err(_) => continue,
            }
        };
        if nid == id {
            let _ = reply.send(Answer {
                tag: tag.clone(),
                action,
            });
            break;
        }
    }
    if let Ok(mut v) = SHOWN.lock() {
        v.retain(|(_, n)| *n != id);
    }
    Ok(())
}

/// Close the notification shown with `tag` (it was answered in the app).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn close(tag: &str) {
    let ids: Vec<u32> = SHOWN
        .lock()
        .map(|mut v| {
            let ids = v
                .iter()
                .filter(|(t, _)| t == tag)
                .map(|(_, n)| *n)
                .collect();
            v.retain(|(t, _)| t != tag);
            ids
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("glasslet-notify-close".into())
        .spawn(move || {
            let _ = zbus::block_on(async move {
                let conn = zbus::Connection::session().await?;
                let proxy = zbus::Proxy::new(
                    &conn,
                    "org.freedesktop.Notifications",
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                )
                .await?;
                for id in ids {
                    let _: zbus::Result<()> = proxy.call("CloseNotification", &(id,)).await;
                }
                zbus::Result::Ok(())
            });
        });
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn close(_tag: &str) {}

#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn notify(
    _app: &str,
    _icon: &str,
    _summary: &str,
    _body: &str,
    _actions: &[(&str, &str)],
    _tag: &str,
    _reply: Option<Sender<Answer>>,
) {
}

/// Whether a tray (`StatusNotifierItem` host) is running: KDE, or GNOME with
/// the `AppIndicator` extension. Plain GNOME has none (CLOCK-DESIGN §2).
#[cfg(all(unix, not(target_os = "macos")))]
#[must_use]
pub fn tray_host() -> bool {
    let probe = async {
        let conn = zbus::Connection::session().await.ok()?;
        let proxy = zbus::Proxy::new(
            &conn,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
        )
        .await
        .ok()?;
        proxy
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .await
            .ok()
    };
    zbus::block_on(probe).unwrap_or(false)
}

/// Windows always has a notification area.
#[cfg(not(all(unix, not(target_os = "macos"))))]
#[must_use]
pub fn tray_host() -> bool {
    cfg!(windows)
}
