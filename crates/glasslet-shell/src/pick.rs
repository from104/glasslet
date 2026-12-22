//! Ask the person for a folder with the system's own dialog: the XDG
//! desktop portal on Linux (GNOME, KDE, Flatpak; kdialog or zenity when no
//! portal answers), the shell's folder dialog on Windows. Blocking: call it
//! on a thread, as the dialog is another program.

use std::path::PathBuf;

/// No folder dialog could be shown here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoPicker;

/// The folder picked, `Ok(None)` when the person cancelled.
///
/// # Errors
///
/// `NoPicker` when no folder dialog can be shown here.
pub fn folder(title: &str) -> Result<Option<PathBuf>, NoPicker> {
    #[cfg(windows)]
    {
        Ok(imp::folder(title))
    }
    #[cfg(not(windows))]
    {
        imp::folder(title)
    }
}

/// `file:///a/b%20c` → `/a/b c` (a portal's answer). None for another
/// scheme or bad escapes.
#[cfg(any(all(target_os = "linux", feature = "window"), test))]
fn file_uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut out = Vec::with_capacity(rest.len());
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let s = String::from_utf8(out).ok()?;
    s.starts_with('/').then(|| PathBuf::from(s))
}

#[cfg(all(target_os = "linux", feature = "window"))]
mod imp {
    use super::{NoPicker, file_uri_path};
    use futures_util::StreamExt;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use zbus::zvariant::{OwnedValue, Value};

    pub fn folder(title: &str) -> Result<Option<PathBuf>, NoPicker> {
        match zbus::block_on(portal(title)) {
            Ok(r) => return Ok(r),
            Err(e) => log::info!("no folder portal ({e}); trying kdialog, zenity"),
        }
        for (cmd, args) in [
            (
                "kdialog",
                vec!["--getexistingdirectory", "~", "--title", title],
            ),
            (
                "zenity",
                vec!["--file-selection", "--directory", "--title", title],
            ),
        ] {
            if let Ok(out) = std::process::Command::new(cmd).args(&args).output() {
                if !out.status.success() {
                    return Ok(None); // cancelled
                }
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return Ok((!s.is_empty()).then(|| PathBuf::from(s)));
            }
        }
        Err(NoPicker)
    }

    async fn portal(title: &str) -> zbus::Result<Option<PathBuf>> {
        let conn = zbus::Connection::session().await?;
        // The request's object path is known before the call, so the answer
        // cannot come before we listen (the portal's documented way).
        let token = format!(
            "glasslet{}",
            crate::time::now_ms().unsigned_abs() ^ u64::from(std::process::id())
        );
        let sender = conn
            .unique_name()
            .map(|n| n.trim_start_matches(':').replace('.', "_"))
            .unwrap_or_default();
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let request = zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            path,
            "org.freedesktop.portal.Request",
        )
        .await?;
        let mut answers = request.receive_signal("Response").await?;
        let chooser = zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.FileChooser",
        )
        .await?;
        let mut opts: HashMap<&str, Value> = HashMap::new();
        opts.insert("handle_token", Value::from(token.as_str()));
        opts.insert("directory", Value::from(true));
        opts.insert("modal", Value::from(true));
        let _: zbus::zvariant::OwnedObjectPath =
            chooser.call("OpenFile", &("", title, opts)).await?;
        let Some(msg) = answers.next().await else {
            return Ok(None);
        };
        let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize()?;
        if code != 0 {
            return Ok(None);
        }
        let uris: Vec<String> = results
            .get("uris")
            .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
            .unwrap_or_default();
        Ok(uris.first().and_then(|u| file_uri_path(u)))
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{
        BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
        SHGetPathFromIDListW,
    };

    pub fn folder(title: &str) -> Option<PathBuf> {
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        let mut name = [0u16; 260];
        // SAFETY: plain Win32 calls with buffers that live for the call; the
        // id list the dialog returns is freed with CoTaskMemFree once read.
        unsafe {
            let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            let info = BROWSEINFOW {
                hwndOwner: std::ptr::null_mut(),
                pidlRoot: std::ptr::null_mut(),
                pszDisplayName: name.as_mut_ptr(),
                lpszTitle: title.as_ptr(),
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                lpfn: None,
                lParam: 0,
                iImage: 0,
            };
            let list = SHBrowseForFolderW(&raw const info);
            let mut out = None;
            if !list.is_null() {
                let mut buf = [0u16; 1024];
                if SHGetPathFromIDListW(list, buf.as_mut_ptr()) != 0 {
                    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    out = Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])));
                }
                CoTaskMemFree(list as *const _);
            }
            if com >= 0 {
                CoUninitialize();
            }
            out
        }
    }
}

#[cfg(not(any(all(target_os = "linux", feature = "window"), windows)))]
mod imp {
    use super::NoPicker;
    use std::path::PathBuf;

    pub fn folder(_title: &str) -> Result<Option<PathBuf>, NoPicker> {
        Err(NoPicker)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_uris_become_paths() {
        assert_eq!(
            file_uri_path("file:///home/a/My%20Memos"),
            Some(PathBuf::from("/home/a/My Memos"))
        );
        assert_eq!(
            file_uri_path("file:///home/a/%EB%A9%94%EB%AA%A8"),
            Some(PathBuf::from("/home/a/메모"))
        );
        assert_eq!(file_uri_path("https://example.com/"), None);
        assert_eq!(file_uri_path("file:///bad%zz"), None);
    }
}
