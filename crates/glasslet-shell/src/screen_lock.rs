//! The desktop's screen lock, as a count of locks since the app started
//! (MEMO-LOCK-DESIGN §9.4). [`start`] watches in the background; the app
//! compares [`count`] on its tick. Linux: `ActiveChanged(true)` of
//! `org.gnome.ScreenSaver` or `org.freedesktop.ScreenSaver` (session bus)
//! and the logind session's `Lock` (system bus). Windows: the input
//! desktop is not "Default" (checked every 5 s). Elsewhere nothing.

use std::sync::atomic::{AtomicU32, Ordering};

static LOCKS: AtomicU32 = AtomicU32::new(0);

/// Screen locks seen since [`start`].
pub fn count() -> u32 {
    LOCKS.load(Ordering::Relaxed)
}

#[cfg(any(target_os = "linux", windows))]
fn locked() {
    LOCKS.fetch_add(1, Ordering::Relaxed);
}

/// Watch for screen locks (once per process; later calls do nothing).
pub fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        #[cfg(target_os = "linux")]
        {
            let _ = std::thread::Builder::new()
                .name("glasslet-screen-lock".into())
                .spawn(|| {
                    let _ = zbus::block_on(linux::session());
                });
            let _ = std::thread::Builder::new()
                .name("glasslet-screen-lock-logind".into())
                .spawn(|| {
                    let _ = zbus::block_on(linux::logind());
                });
        }
        #[cfg(windows)]
        {
            let _ = std::thread::Builder::new()
                .name("glasslet-screen-lock".into())
                .spawn(windows::poll);
        }
    });
}

#[cfg(target_os = "linux")]
mod linux {
    use futures_util::StreamExt;
    use zbus::message::Type;
    use zbus::{MatchRule, MessageStream};

    /// The screensavers' `ActiveChanged(true)`: any sender (a desktop that
    /// owns the name by another connection still counts).
    pub async fn session() -> zbus::Result<()> {
        let conn = zbus::Connection::session().await?;
        let mut streams = Vec::new();
        for iface in ["org.gnome.ScreenSaver", "org.freedesktop.ScreenSaver"] {
            let rule = MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(iface)?
                .member("ActiveChanged")?
                .build();
            streams.push(MessageStream::for_match_rule(rule, &conn, None).await?);
        }
        let mut all = futures_util::stream::select_all(streams);
        while let Some(m) = all.next().await {
            let Ok(m) = m else { continue };
            if m.body().deserialize::<bool>().unwrap_or(false) {
                super::locked();
            }
        }
        Ok(())
    }

    /// logind's `Lock` for this process's session (`loginctl lock-session`).
    /// A Flatpak has no system bus access for it; the screensavers do.
    pub async fn logind() -> zbus::Result<()> {
        let conn = zbus::Connection::system().await?;
        let manager = zbus::Proxy::new(
            &conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await?;
        // "auto": the caller's session (a sandbox's own pid would not do).
        // Started outside a session (a systemd user unit): the user's
        // graphical one.
        let session: zbus::zvariant::OwnedObjectPath =
            match manager.call("GetSession", &("auto",)).await {
                Ok(p) => p,
                Err(_) => {
                    let user = zbus::Proxy::new(
                        &conn,
                        "org.freedesktop.login1",
                        "/org/freedesktop/login1/user/self",
                        "org.freedesktop.login1.User",
                    )
                    .await?;
                    let (_, path): (String, zbus::zvariant::OwnedObjectPath) =
                        user.get_property("Display").await?;
                    path
                }
            };
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface("org.freedesktop.login1.Session")?
            .member("Lock")?
            .path(session)?
            .build();
        let mut s = MessageStream::for_match_rule(rule, &conn, None).await?;
        while let Some(m) = s.next().await {
            if m.is_ok() {
                super::locked();
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
    };

    /// The input desktop's name: "Default" while the user works; "Winlogon"
    /// (or nothing we may open) while locked.
    fn locked_now() -> bool {
        // SAFETY: plain Win32 calls; the buffer outlives the call and the
        // handle is closed once.
        unsafe {
            let h = OpenInputDesktop(0, 0, 0x0001);
            if h.is_null() {
                return true;
            }
            let mut name = [0u16; 64];
            let mut need = 0u32;
            let ok = GetUserObjectInformationW(
                h,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                (name.len() * 2) as u32,
                &mut need,
            );
            CloseDesktop(h);
            if ok == 0 {
                return false;
            }
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            String::from_utf16_lossy(&name[..end]) != "Default"
        }
    }

    pub fn poll() {
        let mut was = false;
        loop {
            let now = locked_now();
            if now && !was {
                super::locked();
            }
            was = now;
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    }
}
