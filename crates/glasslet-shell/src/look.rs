//! Light or dark (docs/LIGHT-THEME-DESIGN.md).
//!
//! The mode (auto, light, dark) is each app's own choice, in the file `look`
//! in that app's config folder (`calc/look`, `memo/look`), so Calc can be
//! dark while Memo is light. The Suite once kept one shared `look` at the
//! config root; an app with no file of its own starts from that one.
//! Auto follows the desktop: the xdg desktop portal's
//! `org.freedesktop.appearance` `color-scheme` (1 dark, 2 light, 0 none).
//! Slint reads that too but shows it only through std-widgets' `Palette`, so
//! the Suite reads it here (zbus is already in the binary through accesskit).
//! Each window puts both in its `Look` global (`mode`, `system-light`).
//!
//! `GLASSLET_SYSTEM_LOOK=light|dark` skips the portal (headless tests).
//!
//! The same portal says whether the desktop wants less motion:
//! `org.freedesktop.appearance` `reduced-motion` (1 reduce), or on older
//! GNOME portals `org.gnome.desktop.interface` `enable-animations` (false).
//! Windows put it in `Look.system-reduce-motion`, and `Motion` in
//! glasslet-ui stops every animation while it is on (docs/UX-GUIDELINES.md
//! §9). `GLASSLET_SYSTEM_MOTION=reduce|full` skips the portal for it.
//!
//! High contrast: the portal's `org.freedesktop.appearance` `contrast` (1
//! high; GNOME's Accessibility > High Contrast), on Windows the system's
//! high-contrast theme (read at start). Windows put it in
//! `Look.system-contrast`: solid glass, strong inks.
//! `GLASSLET_SYSTEM_CONTRAST=high|normal` skips the portal for it.

use glasslet_num::{to_index, to_int};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::zvariant::{OwnedValue, Value};

pub const AUTO: i32 = 0;
pub const LIGHT: i32 = 1;
pub const DARK: i32 = 2;

const NS: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";
const MOTION_KEY: &str = "reduced-motion";
const CONTRAST_KEY: &str = "contrast";
const GNOME_NS: &str = "org.gnome.desktop.interface";
const GNOME_KEY: &str = "enable-animations";

// The desktop wants less motion (bit 0). Kept apart from STATE so the
// light-or-dark bits and their file stay as they are.
static REDUCE: AtomicU32 = AtomicU32::new(0);

fn store_reduce(on: bool) -> bool {
    crate::shown::set_reduce_motion(on);
    REDUCE.swap(u32::from(on), Ordering::SeqCst) != u32::from(on)
}

/// The desktop asks for less motion (as last known).
pub fn reduce_motion() -> bool {
    REDUCE.load(Ordering::SeqCst) != 0
}

static CONTRAST: AtomicU32 = AtomicU32::new(0);

fn store_contrast(on: bool) -> bool {
    CONTRAST.swap(u32::from(on), Ordering::SeqCst) != u32::from(on)
}

/// The desktop asks for high contrast (as last known).
pub fn high_contrast() -> bool {
    CONTRAST.load(Ordering::SeqCst) != 0
}

/// Windows' high-contrast theme is on.
#[cfg(windows)]
fn windows_high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
    let mut hc = HIGHCONTRASTW {
        cbSize: glasslet_num::to_int::<u32>(std::mem::size_of::<HIGHCONTRASTW>()),
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    // SAFETY: `hc` is a HIGHCONTRASTW with its size set, as the call asks.
    let ok =
        unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0) };
    ok != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
}

// The app whose mode this process keeps (set by `follow`).
static APP: OnceLock<String> = OnceLock::new();

fn file() -> Option<PathBuf> {
    let app = APP.get()?;
    crate::paths::config_root().map(|r| r.join(app).join("look"))
}

/// The Suite's old shared file (before each app kept its own).
fn shared_file() -> Option<PathBuf> {
    crate::paths::config_root().map(|r| r.join("look"))
}

/// An app with no `look` of its own takes the old shared one's word, once.
fn seed() {
    if let (Some(own), Some(old)) = (file(), shared_file()) {
        seed_from(&own, &old);
    }
}

fn seed_from(own: &std::path::Path, old: &std::path::Path) {
    if own.exists() {
        return;
    }
    if let Ok(word) = std::fs::read_to_string(old) {
        let _ = crate::paths::write_atomic(
            own,
            &format!("{}\n", ["auto", "light", "dark"][to_index(parse(&word))]),
        );
    }
}

fn parse(s: &str) -> i32 {
    match s.trim() {
        "light" => LIGHT,
        "dark" => DARK,
        _ => AUTO,
    }
}

/// This app's mode, from its file (auto when there is none).
#[must_use]
pub fn mode() -> i32 {
    file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map_or(AUTO, |s| parse(&s))
}

/// Saves this app's mode and applies it to its windows (through `follow`'s
/// `apply`). Other apps keep theirs.
pub fn set_mode(m: i32) {
    if let Some(f) = file() {
        let word = ["auto", "light", "dark"][to_int::<usize>(m.clamp(0, 2))];
        let _ = crate::paths::write_atomic(&f, &format!("{word}\n"));
    }
    // This app's windows now (after `follow`); another copy of the same app
    // follows the file.
    if store(Some(m), None) {
        changed();
    }
}

/// auto → light → dark → auto.
#[must_use]
pub fn next(m: i32) -> i32 {
    (m + 1).rem_euclid(3)
}

// mode in bits 0-1, the desktop's light in bit 2.
static STATE: AtomicU32 = AtomicU32::new(0);

fn store(mode: Option<i32>, light: Option<bool>) -> bool {
    let old = STATE.load(Ordering::SeqCst);
    let m = mode.map_or(old & 3, |m| to_int::<u32>(m.clamp(0, 2)));
    let l = light.map_or(old & 4, |l| if l { 4 } else { 0 });
    crate::shown::set_light(m == LIGHT as u32 || (m == AUTO as u32 && l != 0));
    STATE.swap(m | l, Ordering::SeqCst) != m | l
}

/// (mode, the desktop is light) as last known.
pub fn current() -> (i32, bool) {
    let s = STATE.load(Ordering::SeqCst);
    (to_int::<i32>(s & 3), s & 4 != 0)
}

/// The glass is light now (light mode, or auto on a light desktop).
#[must_use]
pub fn light() -> bool {
    let (m, l) = current();
    m == LIGHT || (m == AUTO && l)
}

/// Search hits in Rust-made markup (`Look.mark` in Slint).
#[must_use]
pub fn mark() -> &'static str {
    if light() { "#b26a00" } else { "#ffd54f" }
}

/// The app's `apply(mode, system_light)` from `follow`.
type Apply = Box<dyn Fn(i32, bool)>;

thread_local! {
    static APPLY: RefCell<Option<Apply>> = const { RefCell::new(None) };
}

fn changed() {
    let _ = slint::invoke_from_event_loop(|| {
        let (m, l) = current();
        APPLY.with(|a| {
            if let Some(f) = &*a.borrow() {
                f(m, l);
            }
        });
    });
}

/// Call once on the UI thread, after the first window exists, with the app's
/// config folder name (`"calc"`, `"memo"`). `apply(mode,
/// system_light)` runs now and on every change, on the UI thread; it should
/// set `Look.mode` and `Look.system-light` on every open window (new windows
/// take `current()`). Waits at most 150 ms for the desktop's answer, so the
/// first frame is already in the right colours.
pub fn follow(app: &str, apply: impl Fn(i32, bool) + 'static) {
    let _ = APP.set(app.to_owned());
    seed();
    store(Some(mode()), None);
    let (tx, rx) = mpsc::channel::<()>();
    if let Some(v) = std::env::var_os("GLASSLET_SYSTEM_MOTION") {
        store_reduce(v == "reduce");
    }
    if let Some(v) = std::env::var_os("GLASSLET_SYSTEM_CONTRAST") {
        store_contrast(v == "high");
    } else {
        #[cfg(windows)]
        store_contrast(windows_high_contrast());
    }
    if let Some(v) = std::env::var_os("GLASSLET_SYSTEM_LOOK") {
        store(None, Some(v == "light"));
    } else {
        let _ = std::thread::Builder::new()
            .name("glasslet-look".into())
            .spawn(move || {
                let _ = zbus::block_on(portal(tx));
            });
        let _ = rx.recv_timeout(Duration::from_millis(150));
    }
    let (m, l) = current();
    apply(m, l);
    APPLY.with(|a| *a.borrow_mut() = Some(Box::new(apply)));
    // Another copy of this app changed the mode: look at the file's time
    // once a second.
    let _ = std::thread::Builder::new()
        .name("glasslet-look-file".into())
        .spawn(|| {
            let mut seen = file().and_then(|f| crate::paths::mtime(&f));
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = file().and_then(|f| crate::paths::mtime(&f));
                if now != seen {
                    seen = now;
                    if store(Some(mode()), None) {
                        changed();
                    }
                }
            }
        });
}

async fn portal(first: mpsc::Sender<()>) -> zbus::Result<()> {
    let conn = zbus::Connection::session().await?;
    let proxy = zbus::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    )
    .await?;
    // Subscribe first, so a change between the read and the watch is kept.
    let mut changes = proxy.receive_signal("SettingChanged").await?;
    let now: zbus::Result<OwnedValue> = match proxy.call("ReadOne", &(NS, KEY)).await {
        Ok(v) => Ok(v),
        // Portals before version 2 only have Read (a variant in a variant).
        Err(_) => proxy.call("Read", &(NS, KEY)).await,
    };
    if let Ok(v) = now {
        store(None, Some(scheme(&v) == Some(2)));
    }
    let fixed_motion = std::env::var_os("GLASSLET_SYSTEM_MOTION").is_some();
    // Less motion: the appearance key, else GNOME's switch. A portal that
    // knows neither leaves motion on.
    let mut gnome_motion = false;
    if !fixed_motion {
        let r: zbus::Result<OwnedValue> = proxy.call("ReadOne", &(NS, MOTION_KEY)).await;
        if let Ok(v) = r {
            store_reduce(scheme(&v) == Some(1));
        } else {
            let r: zbus::Result<OwnedValue> =
                match proxy.call("ReadOne", &(GNOME_NS, GNOME_KEY)).await {
                    Ok(v) => Ok(v),
                    Err(_) => proxy.call("Read", &(GNOME_NS, GNOME_KEY)).await,
                };
            if let Ok(v) = r {
                gnome_motion = true;
                store_reduce(flag(&v) == Some(false));
            }
        }
    }
    let fixed_contrast = std::env::var_os("GLASSLET_SYSTEM_CONTRAST").is_some();
    if !fixed_contrast {
        let r: zbus::Result<OwnedValue> = proxy.call("ReadOne", &(NS, CONTRAST_KEY)).await;
        if let Ok(v) = r {
            store_contrast(scheme(&v) == Some(1));
        }
    }
    let _ = first.send(());
    // An answer that came after `follow` stopped waiting still reaches the
    // windows.
    changed();
    while let Some(msg) = changes.next().await {
        if let Ok((ns, key, v)) = msg.body().deserialize::<(String, String, OwnedValue)>() {
            let moved = if ns == NS && key == KEY {
                store(None, Some(scheme(&v) == Some(2)))
            } else if ns == NS && key == CONTRAST_KEY {
                !fixed_contrast && store_contrast(scheme(&v) == Some(1))
            } else if fixed_motion {
                false
            } else if ns == NS && key == MOTION_KEY && !gnome_motion {
                store_reduce(scheme(&v) == Some(1))
            } else if ns == GNOME_NS && key == GNOME_KEY && gnome_motion {
                store_reduce(flag(&v) == Some(false))
            } else {
                false
            };
            if moved {
                changed();
            }
        }
    }
    Ok(())
}

fn scheme(v: &Value) -> Option<u32> {
    match v {
        Value::U32(n) => Some(*n),
        Value::Value(inner) => scheme(inner),
        _ => None,
    }
}

fn flag(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => flag(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_plain_and_nested() {
        assert_eq!(scheme(&Value::U32(2)), Some(2));
        assert_eq!(scheme(&Value::Value(Box::new(Value::U32(1)))), Some(1));
        assert_eq!(scheme(&Value::from("x")), None);
        assert_eq!(
            flag(&Value::Value(Box::new(Value::Bool(false)))),
            Some(false)
        );
        assert_eq!(flag(&Value::U32(0)), None);
    }

    #[test]
    fn words_and_cycle() {
        assert_eq!(parse("light\n"), LIGHT);
        assert_eq!(parse("dark"), DARK);
        assert_eq!(parse("?"), AUTO);
        assert_eq!(next(DARK), AUTO);
    }

    #[test]
    fn own_file_starts_from_the_shared_one() {
        let dir = std::env::temp_dir().join(format!("glasslet-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("look");
        std::fs::write(&old, "light\n").unwrap();
        let calc = dir.join("calc").join("look");
        seed_from(&calc, &old);
        assert_eq!(parse(&std::fs::read_to_string(&calc).unwrap()), LIGHT);
        // Once it has its own, the shared file no longer speaks for it.
        std::fs::write(&calc, "dark\n").unwrap();
        std::fs::write(&old, "auto\n").unwrap();
        seed_from(&calc, &old);
        assert_eq!(parse(&std::fs::read_to_string(&calc).unwrap()), DARK);
        // No shared file: no own file either (auto).
        let memo = dir.join("memo").join("look");
        std::fs::remove_file(&old).unwrap();
        seed_from(&memo, &old);
        assert!(!memo.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
