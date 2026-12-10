//! The shell every Glasslet Suite app shares: the display server choice,
//! window helpers (X11, KDE, Windows), config folders and atomic saves,
//! local time. No app logic and no Slint markup lives here.

#[cfg(feature = "window")]
pub mod desktop;
#[cfg(feature = "window")]
pub mod drag;
#[cfg(feature = "window")]
pub mod fonts;
#[cfg(feature = "window")]
pub mod look;
pub mod fullscreen;
pub mod id;
pub mod instance;
pub mod logfile;
pub mod paths;
pub mod reminders;
pub mod secrets;
pub mod shared;
pub mod shown;
pub mod snap;
pub mod time;
pub mod tint;
pub mod update;
#[cfg(feature = "window")]
pub mod window;
#[cfg(feature = "window")]
pub mod native;

/// Open a web page in the system browser (or a folder in the file manager).
///
/// Windows: ShellExecuteW "open", which hands the URL to the default browser.
/// `explorer <url>` was used before, but explorer.exe parses its own command
/// line (commas, quotes, length) and a long sign-in URL with a query made it
/// open a File Explorer window instead (기현님, 2026-12-07).
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(url));
        // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
        unsafe {
            ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
        }
    }
    #[cfg(not(windows))]
    {
        let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = std::process::Command::new(cmd).arg(url).spawn();
    }
}

/// Glasslet runs on X11 (XWayland) in a Wayland session (기현님,
/// 2026-11-26): Wayland has no "always on top" request, and nothing else
/// differs for Glasslet. `GLASSLET_WAYLAND=1` keeps native Wayland.
pub fn choose_display_server() {
    if !cfg!(target_os = "linux")
        || std::env::var_os("WAYLAND_DISPLAY").is_none()
        || std::env::var_os("DISPLAY").is_none()
        || std::env::var_os("GLASSLET_WAYLAND").is_some()
    {
        return;
    }
    let scale = xwayland_scale();
    // Qt takes its scale from Xft.dpi / 96 as winit does: the same text
    // factor comes out through QT_SCALE_FACTOR (1 / 1.25 here). Set by the
    // user, it wins.
    let qt_factor = match (std::env::var_os("QT_SCALE_FACTOR"), scale, xft_dpi()) {
        (None, Some(f), Some(dpi)) if (f - dpi / 96.0).abs() > 0.01 => Some(((f / (dpi / 96.0)) * 1000.0).round() / 1000.0),
        _ => None,
    };
    // SAFETY: nothing else runs yet; winit and Qt read these when they start.
    unsafe {
        std::env::remove_var("WAYLAND_DISPLAY");
        if let Some(f) = scale {
            std::env::set_var("WINIT_X11_SCALE_FACTOR", f.to_string());
        }
        if let Some(f) = qt_factor {
            std::env::set_var("QT_SCALE_FACTOR", f.to_string());
        }
        // Qt picks Wayland from XDG_SESSION_TYPE even without WAYLAND_DISPLAY.
        if std::env::var_os("QT_QPA_PLATFORM").is_none() {
            std::env::set_var("QT_QPA_PLATFORM", "xcb");
        }
    }
}

fn out(cmd: &str, args: &[&str]) -> Option<String> {
    std::process::Command::new(cmd).args(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The X server's Xft.dpi (96 is scale 1).
fn xft_dpi() -> Option<f64> {
    out("xrdb", &["-query"])?.lines().find_map(|l| l.strip_prefix("Xft.dpi:").map(|v| v.trim().parse().ok())).flatten()
}

/// The scale for an X11 window that matches the Wayland one. winit reads
/// Xft.dpi / 96, but GNOME folds its text scaling into Xft.dpi (240 =
/// 96 × 2 × 1.25 here), which made the window 1.25 times too big; take
/// the text factor out. KDE puts only the screen scale in Xft.dpi, so
/// without GNOME's setting nothing changes. WINIT_X11_SCALE_FACTOR set by
/// the user wins.
pub fn xwayland_scale() -> Option<f64> {
    if std::env::var_os("WINIT_X11_SCALE_FACTOR").is_some() {
        return None;
    }
    let dpi = xft_dpi()?;
    let text: f64 = out("gsettings", &["get", "org.gnome.desktop.interface", "text-scaling-factor"])
        .and_then(|v| v.trim().parse().ok())
        .filter(|t: &f64| *t > 0.0)
        .unwrap_or(1.0);
    let scale = dpi / 96.0 / text;
    (scale >= 0.5).then(|| (scale * 100.0).round() / 100.0)
}

