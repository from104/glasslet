//! Secrets (sign-in tokens, app passwords) in the system's keychain, never in
//! a file of ours (DAY-DESIGN §31.1):
//! - Linux: the Secret Service (GNOME Keyring, `KWallet`) through `secret-tool`
//!   (libsecret); it shows the system's unlock prompt when needed.
//! - Windows: the Credential Manager (generic credentials).
//! - macOS: the login keychain through `security`.
//!
//! A secret is named by a service ("glasslet-day") and a key (an account id).
//!
//! Test runs never touch the keychain (GCAL-PARITY §F, decision F3): with
//! `GLASSLET_SECRETS_DIR=<folder>`, or in any scratch run
//! ([`crate::paths::is_scratch`]: a Suite folder overridden), secrets are
//! plain files in that folder (else `<overridden folder>/secrets/`). Not for
//! real use: the files are only protected by their mode (0600).

use std::io;
#[cfg(not(windows))]
use std::io::Write;
#[cfg(not(windows))]
use std::process::{Command, Stdio};

#[cfg(not(windows))]
fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// Stores (or replaces) a secret.
///
/// # Errors
///
/// When the keychain or the secrets file cannot be written.
pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
    if let Some(d) = file_dir() {
        return file::set(&d, service, key, secret);
    }
    imp::set(service, key, secret)
}

/// The secret, or `None` when there is none.
///
/// # Errors
///
/// When the keychain or the secrets file cannot be read.
pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
    if let Some(d) = file_dir() {
        return file::get(&d, service, key);
    }
    imp::get(service, key)
}

/// Removes a secret (no error when there is none).
///
/// # Errors
///
/// When the keychain or the secrets file cannot be changed.
pub fn delete(service: &str, key: &str) -> io::Result<()> {
    if let Some(d) = file_dir() {
        return file::delete(&d, service, key);
    }
    imp::delete(service, key)
}

/// The folder that stands in for the keychain in a test run, or None for
/// the real keychain.
#[must_use]
pub fn file_dir() -> Option<std::path::PathBuf> {
    let var = |n: &str| {
        std::env::var_os(n)
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
    };
    if let Some(d) = var("GLASSLET_SECRETS_DIR") {
        return Some(d);
    }
    [
        "GLASSLET_CONFIG_DIR",
        "GLASSLET_STATE_DIR",
        "GLASSLET_DATA_DIR",
    ]
    .iter()
    .find_map(|n| var(n))
    .map(|d| d.join("secrets"))
}

/// Secrets as files: `<dir>/<hex(service)>.<hex(key)>`, so no name can
/// leave the folder.
mod file {
    use std::fmt::Write as _;
    use std::io;
    use std::path::{Path, PathBuf};

    fn hex(s: &str) -> String {
        s.bytes().fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
    }

    fn path(dir: &Path, service: &str, key: &str) -> PathBuf {
        dir.join(format!("{}.{}", hex(service), hex(key)))
    }

    pub fn set(dir: &Path, service: &str, key: &str, secret: &str) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let p = path(dir, service, key);
        // A new file then a rename: a stop halfway never leaves a cut token
        // (Android keeps its sign-ins here; agy implementation audit #9).
        let mut tmp = p.clone().into_os_string();
        tmp.push(".new");
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let written = o.open(&tmp).and_then(|mut f| {
            io::Write::write_all(&mut f, secret.as_bytes())?;
            f.sync_all()
        });
        // A failed write (a full disk, a /tmp over the user's quota) leaves no
        // empty stand-in behind, and the error says it is this folder, not
        // the system keychain (2026-12-09: "keychain: Disk quota exceeded" was
        // a scratch run's /tmp).
        if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, &p)) {
            let _ = std::fs::remove_file(&tmp);
            return Err(io::Error::new(
                e.kind(),
                format!("the test secrets folder {}: {e}", dir.display()),
            ));
        }
        Ok(())
    }

    pub fn get(dir: &Path, service: &str, key: &str) -> io::Result<Option<String>> {
        match std::fs::read_to_string(path(dir, service, key)) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn delete(dir: &Path, service: &str, key: &str) -> io::Result<()> {
        match std::fs::remove_file(path(dir, service, key)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// A keychain tool's failure in words (its own message, never a secret:
/// only deletes use it).
#[cfg(not(windows))]
fn failed(what: &str, out: &std::process::Output) -> String {
    let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if e.is_empty() {
        format!("{what} failed ({})", out.status)
    } else {
        e
    }
}

#[cfg(not(windows))]
fn run(cmd: &mut Command, input: Option<&str>) -> io::Result<std::process::Output> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                err(format!(
                    "{} is not installed (needed for the system keychain)",
                    cmd.get_program().to_string_lossy()
                ))
            } else {
                e
            }
        })?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(text.as_bytes())?;
    }
    child.wait_with_output()
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::{Command, err, failed, io, run};

    pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
        let label = format!("Glasslet {service} {key}");
        let out = run(
            Command::new("secret-tool")
                .args(["store", "--label", &label, "service", service, "key", key]),
            Some(secret),
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(err(String::from_utf8_lossy(&out.stderr).trim().to_string()))
        }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let out = run(
            Command::new("secret-tool").args(["lookup", "service", service, "key", key]),
            None,
        )?;
        // lookup exits 1 when nothing matches.
        if !out.status.success() || out.stdout.is_empty() {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).to_string()))
    }

    pub fn delete(service: &str, key: &str) -> io::Result<()> {
        // clear exits 0 when nothing matched too; anything else is a failure.
        let out = run(
            Command::new("secret-tool").args(["clear", "service", service, "key", key]),
            None,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(err(failed("secret-tool clear", &out)))
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Command, err, failed, io, run};

    pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
        // `security -i` reads the command from stdin, so the secret is never
        // on a command line (a trailing -w would ask on the terminal instead).
        let q = |x: &str| format!("\"{}\"", x.replace('\\', "\\\\").replace('"', "\\\""));
        let line = format!(
            "add-generic-password -U -s {} -a {} -w {}\n",
            q(service),
            q(key),
            q(secret)
        );
        let out = run(Command::new("security").arg("-i"), Some(&line))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(err(String::from_utf8_lossy(&out.stderr).trim().to_string()))
        }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let out = run(
            Command::new("security").args([
                "find-generic-password",
                "-s",
                service,
                "-a",
                key,
                "-w",
            ]),
            None,
        )?;
        if !out.status.success() {
            return Ok(None);
        }
        Ok(Some(
            String::from_utf8_lossy(&out.stdout)
                .trim_end_matches('\n')
                .to_string(),
        ))
    }

    pub fn delete(service: &str, key: &str) -> io::Result<()> {
        let out = run(
            Command::new("security").args(["delete-generic-password", "-s", service, "-a", key]),
            None,
        )?;
        // 44: no such item.
        if out.status.success() || out.status.code() == Some(44) {
            Ok(())
        } else {
            Err(err(failed("security delete-generic-password", &out)))
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::io;
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target(service: &str, key: &str) -> Vec<u16> {
        wide(&format!("{service}:{key}"))
    }

    pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
        let mut t = target(service, key);
        let mut user = wide(key);
        let blob = secret.as_bytes();
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: t.as_mut_ptr(),
            Comment: std::ptr::null_mut(),
            LastWritten: windows_sys::Win32::Foundation::FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: glasslet_num::to_int::<u32>(blob.len()),
            CredentialBlob: blob.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user.as_mut_ptr(),
        };
        // SAFETY: every pointer in `cred` is valid for the call.
        if unsafe { CredWriteW(&raw const cred, 0) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let t = target(service, key);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: CredReadW fills `p` with memory freed by CredFree below.
        if unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut p) } == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `p` points to a valid credential until CredFree.
        let s = unsafe {
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let s = String::from_utf8_lossy(bytes).into_owned();
            CredFree(p as *const _);
            s
        };
        Ok(Some(s))
    }

    pub fn delete(service: &str, key: &str) -> io::Result<()> {
        let t = target(service, key);
        // SAFETY: `t` is a valid wide string.
        if unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0
            && unsafe { GetLastError() } != ERROR_NOT_FOUND
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_store_round_trip() {
        let d = std::env::temp_dir().join(format!("glasslet-secrets-test-{}", std::process::id()));
        let (s, k) = ("glasslet-test", "../round trip");
        super::file::set(&d, s, k, "pa ss\nword").unwrap();
        assert_eq!(
            super::file::get(&d, s, k).unwrap().as_deref(),
            Some("pa ss\nword")
        );
        // The key cannot name a path outside the folder.
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        super::file::delete(&d, s, k).unwrap();
        super::file::delete(&d, s, k).unwrap();
        assert_eq!(super::file::get(&d, s, k).unwrap(), None);
        // A failed store leaves nothing behind and names the folder: here the
        // name is taken by a folder, so the rename fails.
        std::fs::create_dir_all(d.join("676c6173736c65742d74657374.78").join("x")).unwrap();
        let e = super::file::set(&d, s, "x", "t").unwrap_err().to_string();
        assert!(e.starts_with("the test secrets folder "), "{e}");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no .new left");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Writes to the real keychain: run by hand (`cargo test -- --ignored`).
    #[test]
    #[ignore = "writes to the real keychain"]
    fn round_trip_in_the_real_keychain() {
        let (s, k) = ("glasslet-test", "round-trip");
        super::set(s, k, "pa ss\nword").unwrap();
        assert_eq!(super::get(s, k).unwrap().as_deref(), Some("pa ss\nword"));
        super::delete(s, k).unwrap();
        assert_eq!(super::get(s, k).unwrap(), None);
    }
}
