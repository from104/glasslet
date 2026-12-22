//! What differs between the desktop and Android, in one place. The rest of
//! the app is the same on both (the Android build compiles main.rs too:
//! mobile/calc, MOBILE-DESIGN §3).

#[cfg(target_os = "android")]
pub use android::*;
#[cfg(not(target_os = "android"))]
pub use desktop::*;

/// The clipboard as text; the desktop and the phone each have their own.
pub trait TextClipboard {
    /// False when the text could not be copied.
    fn set(&mut self, text: &str) -> bool;
    fn get(&mut self) -> Option<String>;
}

#[cfg(not(target_os = "android"))]
mod desktop {
    pub use glasslet_shell::{look, open_url};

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
    }

    impl super::TextClipboard for Clipboard {
        fn set(&mut self, text: &str) -> bool {
            self.get_mut()
                .is_some_and(|c| c.set_text(text.to_string()).is_ok())
        }

        fn get(&mut self) -> Option<String> {
            self.get_mut()?.get_text().ok()
        }
    }

    /// The system TLS (OpenSSL, Schannel, Security.framework): 0.8 MB
    /// smaller than bundling rustls. With the system's own roots: ureq's
    /// default (bundled web roots) makes Schannel refuse every host
    /// (DEVELOP-en.md "HTTPS roots").
    pub fn tls() -> ureq::tls::TlsConfig {
        ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build()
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

    /// `{}`, not a unit struct: the desktop Clipboard has a field, so shared
    /// code writes `Clipboard::default()` for both.
    #[derive(Default)]
    pub struct Clipboard {}

    impl super::TextClipboard for Clipboard {
        fn set(&mut self, text: &str) -> bool {
            java::set_clipboard(text)
        }

        fn get(&mut self) -> Option<String> {
            java::clipboard()
        }
    }

    /// rustls with the bundled web roots: Android has no OpenSSL for apps.
    pub fn tls() -> ureq::tls::TlsConfig {
        ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .build()
    }

    pub fn haptic(strength: i32) {
        java::haptic(strength);
    }

    /// `QCalc`'s phone build: the share sheet (save to Files, Drive, a chat…).
    pub fn export(name: &str, text: &str) -> Result<Option<String>, ()> {
        if java::share_text(name, text) {
            Ok(None)
        } else {
            Err(())
        }
    }

    pub use glasslet_mobile_shell::look;
}
