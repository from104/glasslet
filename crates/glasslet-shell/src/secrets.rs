//! Secrets (sign-in tokens, app passwords) in the system's keychain, never in
//! a file of ours (DAY-DESIGN §31.1):
//! - Linux: the Secret Service (GNOME Keyring, KWallet) through `secret-tool`
//!   (libsecret); it shows the system's unlock prompt when needed.
//! - Windows: the Credential Manager (generic credentials).
//! - macOS: the login keychain through `security`.
//!
//! A secret is named by a service ("glasslet-day") and a key (an account id).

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
pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
    imp::set(service, key, secret)
}

/// The secret, or `None` when there is none.
pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
    imp::get(service, key)
}

/// Removes a secret (no error when there is none).
pub fn delete(service: &str, key: &str) -> io::Result<()> {
    imp::delete(service, key)
}

#[cfg(not(windows))]
fn run(cmd: &mut Command, input: Option<&str>) -> io::Result<std::process::Output> {
    let mut child = cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            err(format!("{} is not installed (needed for the system keychain)", cmd.get_program().to_string_lossy()))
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
    use super::*;

    pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
        let label = format!("Glasslet {service} {key}");
        let out = run(Command::new("secret-tool").args(["store", "--label", &label, "service", service, "key", key]), Some(secret))?;
        if out.status.success() { Ok(()) } else { Err(err(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let out = run(Command::new("secret-tool").args(["lookup", "service", service, "key", key]), None)?;
        // lookup exits 1 when nothing matches.
        if !out.status.success() || out.stdout.is_empty() {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).to_string()))
    }

    pub fn delete(service: &str, key: &str) -> io::Result<()> {
        run(Command::new("secret-tool").args(["clear", "service", service, "key", key]), None)?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    pub fn set(service: &str, key: &str, secret: &str) -> io::Result<()> {
        // `security -i` reads the command from stdin, so the secret is never
        // on a command line (a trailing -w would ask on the terminal instead).
        let q = |x: &str| format!("\"{}\"", x.replace('\\', "\\\\").replace('"', "\\\""));
        let line = format!("add-generic-password -U -s {} -a {} -w {}\n", q(service), q(key), q(secret));
        let out = run(Command::new("security").arg("-i"), Some(&line))?;
        if out.status.success() { Ok(()) } else { Err(err(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let out = run(Command::new("security").args(["find-generic-password", "-s", service, "-a", key, "-w"]), None)?;
        if !out.status.success() {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string()))
    }

    pub fn delete(service: &str, key: &str) -> io::Result<()> {
        run(Command::new("security").args(["delete-generic-password", "-s", service, "-a", key]), None)?;
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};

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
            LastWritten: windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: std::ptr::null_mut(),
            UserName: user.as_mut_ptr(),
        };
        // SAFETY: every pointer in `cred` is valid for the call.
        if unsafe { CredWriteW(&cred, 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    pub fn get(service: &str, key: &str) -> io::Result<Option<String>> {
        let t = target(service, key);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: CredReadW fills `p` with memory freed by CredFree below.
        if unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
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
        if unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 && unsafe { GetLastError() } != ERROR_NOT_FOUND {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// Writes to the real keychain: run by hand (`cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn round_trip_in_the_real_keychain() {
        let (s, k) = ("glasslet-test", "round-trip");
        super::set(s, k, "pa ss\nword").unwrap();
        assert_eq!(super::get(s, k).unwrap().as_deref(), Some("pa ss\nword"));
        super::delete(s, k).unwrap();
        assert_eq!(super::get(s, k).unwrap(), None);
    }
}
