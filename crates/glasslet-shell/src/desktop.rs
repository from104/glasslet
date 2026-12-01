//! The desktop around the app (Linux, over D-Bus with zbus, already in the
//! tree): system notifications with buttons, and whether a tray host is
//! there to show a tray icon. Elsewhere these do nothing.

use std::sync::mpsc::Sender;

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
pub fn notify(app: &str, icon: &str, summary: &str, body: &str, actions: &[(&str, &str)], tag: &str, reply: Option<Sender<Answer>>) {
    let (app, icon, summary, body, tag) = (app.to_owned(), icon.to_owned(), summary.to_owned(), body.to_owned(), tag.to_owned());
    let actions: Vec<String> = actions.iter().flat_map(|(a, l)| [a.to_string(), l.to_string()]).collect();
    let _ = std::thread::Builder::new().name("glasslet-notify".into()).spawn(move || {
        let _ = zbus::block_on(notify_async(app, icon, summary, body, actions, tag, reply));
    });
}

#[cfg(all(unix, not(target_os = "macos")))]
async fn notify_async(app: String, icon: String, summary: String, body: String, actions: Vec<String>, tag: String, reply: Option<Sender<Answer>>) -> zbus::Result<()> {
    use futures_util::StreamExt;
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let conn = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(&conn, "org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications").await?;
    let invoked = proxy.receive_signal("ActionInvoked").await?;
    let closed = proxy.receive_signal("NotificationClosed").await?;
    let mut hints: HashMap<&str, Value> = HashMap::new();
    // Critical: stays until answered (alarms).
    hints.insert("urgency", Value::U8(2));
    hints.insert("category", Value::from("x-glasslet.alarm"));
    let id: u32 = proxy.call("Notify", &(app.as_str(), 0u32, icon.as_str(), summary.as_str(), body.as_str(), &actions, hints, -1i32)).await?;
    let Some(reply) = reply else { return Ok(()) };
    // Both signals in one stream: (closed?, message).
    let mut both = futures_util::stream::select(invoked.map(|m| (false, m)), closed.map(|m| (true, m)));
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
            let _ = reply.send(Answer { tag: tag.clone(), action });
            break;
        }
    }
    Ok(())
}

/// Close notifications this app showed with `notify` is not tracked: the
/// desktop drops them when the app answers in its own window.
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn notify(_app: &str, _icon: &str, _summary: &str, _body: &str, _actions: &[(&str, &str)], _tag: &str, _reply: Option<Sender<Answer>>) {}

/// Whether a tray (StatusNotifierItem host) is running: KDE, or GNOME with
/// the AppIndicator extension. Plain GNOME has none (CLOCK-DESIGN §2).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn tray_host() -> bool {
    let probe = async {
        let conn = zbus::Connection::session().await.ok()?;
        let proxy = zbus::Proxy::new(&conn, "org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", "org.kde.StatusNotifierWatcher").await.ok()?;
        proxy.get_property::<bool>("IsStatusNotifierHostRegistered").await.ok()
    };
    zbus::block_on(probe).unwrap_or(false)
}

/// Windows always has a notification area.
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn tray_host() -> bool {
    cfg!(windows)
}
