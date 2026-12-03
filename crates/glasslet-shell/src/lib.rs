//! The shell every Glasslet Suite app shares: the display server choice,
//! window helpers (X11, KDE, Windows), config folders and atomic saves,
//! local time. No app logic and no Slint markup lives here.

#[cfg(feature = "window")]
pub mod desktop;
#[cfg(feature = "window")]
pub mod drag;
#[cfg(feature = "window")]
pub mod look;
pub mod id;
pub mod instance;
pub mod paths;
pub mod reminders;
pub mod secrets;
pub mod shared;
pub mod time;
pub mod tint;
pub mod update;
#[cfg(feature = "window")]
pub mod window;

/// Open a web page in the system browser.
pub fn open_url(url: &str) {
    let cmd = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(cmd).arg(url).spawn();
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
    // SAFETY: nothing else runs yet; winit reads these when it starts.
    unsafe {
        std::env::remove_var("WAYLAND_DISPLAY");
        if let Some(f) = scale {
            std::env::set_var("WINIT_X11_SCALE_FACTOR", f.to_string());
        }
    }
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
    let out = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd).args(args).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let dpi: f64 = out("xrdb", &["-query"])?
        .lines()
        .find_map(|l| l.strip_prefix("Xft.dpi:").map(|v| v.trim().parse().ok()))
        .flatten()?;
    let text: f64 = out("gsettings", &["get", "org.gnome.desktop.interface", "text-scaling-factor"])
        .and_then(|v| v.trim().parse().ok())
        .filter(|t: &f64| *t > 0.0)
        .unwrap_or(1.0);
    let scale = dpi / 96.0 / text;
    (scale >= 0.5).then(|| (scale * 100.0).round() / 100.0)
}

