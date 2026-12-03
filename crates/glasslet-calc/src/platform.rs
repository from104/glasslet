//! What differs between the desktop and Android, in one place. The rest of
//! main.rs is the same on both (the Android build compiles main.rs too:
//! mobile/calc, MOBILE-DESIGN §3).

#[cfg(not(target_os = "android"))]
pub use desktop::*;

#[cfg(target_os = "android")]
pub use android::*;

#[cfg(not(target_os = "android"))]
mod desktop {
    pub use glasslet_shell::look;
    pub use glasslet_shell::open_url;

    /// A phone build: shown in the view as `mobile`.
    pub const MOBILE: bool = false;

    /// The system clipboard, opened on first use.
    #[derive(Default)]
    pub struct Clipboard(Option<arboard::Clipboard>);

    impl Clipboard {
        fn get_mut(&mut self) -> Option<&mut arboard::Clipboard> {
            if self.0.is_none() {
                self.0 = arboard::Clipboard::new().ok();
            }
            self.0.as_mut()
        }

        pub fn set(&mut self, text: &str) -> bool {
            self.get_mut().is_some_and(|c| c.set_text(text.to_string()).is_ok())
        }

        pub fn get(&mut self) -> Option<String> {
            self.get_mut()?.get_text().ok()
        }
    }

    /// The system TLS (OpenSSL, Schannel, Security.framework): 0.8 MB
    /// smaller than bundling rustls.
    pub fn tls() -> ureq::tls::TlsConfig {
        ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build()
    }

    /// No buzz on a desktop.
    pub fn haptic(_strength: i32) {}

    /// Writes an export into Downloads; Ok(where) for the notice.
    pub fn export(name: &str, text: &str) -> Result<Option<String>, ()> {
        let path = glasslet_shell::paths::export_dir().join(name);
        glasslet_shell::paths::write_atomic(&path, text).map_err(|_| ())?;
        Ok(Some(path.display().to_string()))
    }
}

#[cfg(target_os = "android")]
mod android {
    use glasslet_mobile_shell::java;

    pub const MOBILE: bool = true;

    pub fn open_url(url: &str) {
        java::open_url(url);
    }

    #[derive(Default)]
    pub struct Clipboard;

    impl Clipboard {
        pub fn set(&mut self, text: &str) -> bool {
            java::set_clipboard(text)
        }

        pub fn get(&mut self) -> Option<String> {
            java::clipboard()
        }
    }

    /// rustls with the bundled web roots: Android has no OpenSSL for apps.
    pub fn tls() -> ureq::tls::TlsConfig {
        ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::Rustls).build()
    }

    pub fn haptic(strength: i32) {
        java::haptic(strength);
    }

    /// QCalc's phone build: the share sheet (save to Files, Drive, a chat…).
    pub fn export(name: &str, text: &str) -> Result<Option<String>, ()> {
        java::share_text(name, text);
        Ok(None)
    }

    /// Light or dark, as glasslet_shell::look on the desktop: Calc's own
    /// mode (a file in its folder) and the phone's dark theme, which the
    /// view reports (`system-light-changed`).
    pub mod look {
        use std::cell::RefCell;
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicU32, Ordering};

        pub const AUTO: i32 = 0;
        pub const LIGHT: i32 = 1;

        // mode in bits 0-1, the phone is light in bit 2.
        static STATE: AtomicU32 = AtomicU32::new(4);

        thread_local! {
            static APPLY: RefCell<Option<Box<dyn Fn(i32, bool)>>> = const { RefCell::new(None) };
        }

        fn file() -> Option<PathBuf> {
            glasslet_shell::paths::config_root().map(|r| r.join("calc").join("look"))
        }

        fn store(mode: Option<i32>, light: Option<bool>) {
            let old = STATE.load(Ordering::SeqCst);
            let m = mode.map_or(old & 3, |m| m.clamp(0, 2) as u32);
            let l = light.map_or(old & 4, |l| if l { 4 } else { 0 });
            STATE.store(m | l, Ordering::SeqCst);
            let (m, l) = current();
            APPLY.with(|a| {
                if let Some(f) = &*a.borrow() {
                    f(m, l);
                }
            });
        }

        pub fn set_mode(m: i32) {
            if let Some(f) = file() {
                let word = ["auto", "light", "dark"][m.clamp(0, 2) as usize];
                let _ = glasslet_shell::paths::write_atomic(&f, &format!("{word}\n"));
            }
            store(Some(m), None);
        }

        pub fn next(m: i32) -> i32 {
            (m + 1).rem_euclid(3)
        }

        pub fn current() -> (i32, bool) {
            let s = STATE.load(Ordering::SeqCst);
            ((s & 3) as i32, s & 4 != 0)
        }

        pub fn light() -> bool {
            let (m, l) = current();
            m == LIGHT || (m == AUTO && l)
        }

        pub fn mark() -> &'static str {
            if light() { "#b26a00" } else { "#ffd54f" }
        }

        /// Android's "remove animations" reaches Slint's own animation
        /// switch; the view's motion token stays on.
        pub fn reduce_motion() -> bool {
            false
        }

        /// The phone's theme changed (from the view).
        pub fn set_system_light(light: bool) {
            store(None, Some(light));
        }

        pub fn follow(_app: &str, apply: impl Fn(i32, bool) + 'static) {
            let saved = file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(AUTO, |s| match s.trim() {
                "light" => 1,
                "dark" => 2,
                _ => AUTO,
            });
            APPLY.with(|a| *a.borrow_mut() = Some(Box::new(apply)));
            store(Some(saved), None);
        }
    }
}
