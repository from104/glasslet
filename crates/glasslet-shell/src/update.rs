//! The update check (docs/PACKAGING-PLAN.md §5). Glasslet ships only on
//! GitHub releases, so the apps look for a newer release themselves, once a
//! day, from Clock (the app that stays in the tray).
//!
//! How a copy was installed decides what an update does:
//! - MSI (a `package.txt` saying `msi` next to the exe): download, check,
//!   close the apps, run the MSI, start Clock again.
//! - deb, rpm (`/usr/share/glasslet/package`): download, check, install
//!   with `pkexec`.
//! - Flatpak: the sandbox cannot install, so tell the person the file
//!   and the command.
//! - Anything else (a zip, a build from source): only tell, never install.
//!
//! The parts without the network are always built and unit-tested; the
//! download needs the `update` feature (ureq with the system TLS).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const REPO: &str = "from104/glasslet";
#[cfg(feature = "update")]
const API: &str = "https://api.github.com/repos/from104/glasslet/releases/latest";
const DOWNLOADS: &str = "https://github.com/from104/glasslet/releases/download/";
/// Check at most this often.
pub const EVERY_MS: i64 = 24 * 60 * 60 * 1000;

/// This build's version (the workspace version).
#[must_use]
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Msi,
    Deb,
    Rpm,
    Flatpak,
    /// A zip, a build from source, macOS: tell only.
    Other,
}

impl Format {
    /// Whether the app can install the update itself.
    #[must_use]
    pub fn installs(self) -> bool {
        matches!(self, Format::Msi | Format::Deb | Format::Rpm)
    }
}

/// How this copy was installed, from what the package put next to it.
#[must_use]
pub fn format() -> Format {
    if std::env::var_os("FLATPAK_ID").is_some() {
        return Format::Flatpak;
    }
    let Ok(exe) = std::env::current_exe() else {
        return Format::Other;
    };
    format_for(&exe)
}

/// The marker for an exe at `exe`: `<dir>/package.txt` (Windows) or
/// `<dir>/../share/glasslet/package` (Linux).
#[must_use]
pub fn format_for(exe: &Path) -> Format {
    let Some(dir) = exe.parent() else {
        return Format::Other;
    };
    let marker = if cfg!(windows) {
        dir.join("package.txt")
    } else {
        dir.join("../share/glasslet/package")
    };
    match std::fs::read_to_string(marker)
        .map(|s| s.trim().to_string())
        .as_deref()
    {
        Ok("msi") if cfg!(windows) => Format::Msi,
        Ok("deb") if cfg!(target_os = "linux") => Format::Deb,
        Ok("rpm") if cfg!(target_os = "linux") => Format::Rpm,
        _ => Format::Other,
    }
}

/// The release file for `format` and `version` (the names packaging/build.sh
/// gives). None where there is none to fetch.
#[must_use]
pub fn asset_name(format: Format, version: &str) -> Option<String> {
    Some(match format {
        Format::Msi => format!("GlassletSuite-{version}-x86_64.msi"),
        Format::Deb => format!("glasslet-suite_{version}_amd64.deb"),
        Format::Rpm => format!("glasslet-suite-{version}-1.x86_64.rpm"),
        Format::Flatpak => format!("GlassletSuite-{version}-x86_64.flatpak"),
        Format::Other => return None,
    })
}

/// `a.b.c` as numbers; anything after a `-` or `+` is ignored.
fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let t = (
        it.next()??,
        it.next().unwrap_or(Some(0))?,
        it.next().unwrap_or(Some(0))?,
    );
    it.next().is_none().then_some(t)
}

/// Whether `latest` is newer than `current`. A version either side cannot
/// read is never newer.
#[must_use]
pub fn newer(current: &str, latest: &str) -> bool {
    matches!((parse(current), parse(latest)), (Some(c), Some(l)) if l > c)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The release page, to open in a browser.
    pub page: String,
    /// The first lines of the notes.
    pub notes: String,
    /// The file for this copy's format, when the release has it.
    pub asset: Option<(String, String)>,
    /// The SHA256SUMS file's address.
    pub sums: Option<String>,
}

/// Read GitHub's `releases/latest` answer. Only files under this
/// repository's release downloads count.
pub fn parse_release(json: &str, format: Format) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("draft").and_then(serde_json::Value::as_bool) == Some(true)
        || v.get("prerelease").and_then(serde_json::Value::as_bool) == Some(true)
    {
        return None;
    }
    let tag = v.get("tag_name")?.as_str()?;
    let version = tag.trim_start_matches('v').to_string();
    parse(&version)?;
    let page = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .filter(|u| u.starts_with("https://github.com/from104/glasslet/releases/"))
        .map_or_else(
            || format!("https://github.com/{REPO}/releases/tag/{tag}"),
            String::from,
        );
    let notes: String = v
        .get("body")
        .and_then(|b| b.as_str())
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(3)
        .collect::<Vec<_>>()
        .join("\n");
    let want = asset_name(format, &version);
    let mut asset = None;
    let mut sums = None;
    for a in v
        .get("assets")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
    {
        let (Some(name), Some(url)) = (
            a.get("name").and_then(|n| n.as_str()),
            a.get("browser_download_url").and_then(|n| n.as_str()),
        ) else {
            continue;
        };
        if !url.starts_with(DOWNLOADS) || !url.ends_with(&format!("/{name}")) {
            continue;
        }
        if Some(name) == want.as_deref() {
            asset = Some((name.to_string(), url.to_string()));
        } else if name == "SHA256SUMS" {
            sums = Some(url.to_string());
        }
    }
    Some(Release {
        version,
        page,
        notes,
        asset,
        sums,
    })
}

/// The hash for `name` in a SHA256SUMS file (`<hex>  <name>` lines).
#[must_use]
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64)
            .then(|| hash.to_ascii_lowercase())
    })
}

/// The command a person runs to install `file` where the app cannot.
#[must_use]
pub fn manual_command(format: Format, file: &str) -> Option<String> {
    match format {
        Format::Flatpak => Some(format!("flatpak install --user {file}")),
        Format::Deb => Some(format!("sudo apt install ./{file}")),
        Format::Rpm => Some(format!("sudo dnf install ./{file}")),
        _ => None,
    }
}

// ---------------------------------------------------------------- when

/// The file that remembers the last check (`<state>/update.json`).
fn stamp(state_root: &Path) -> PathBuf {
    state_root.join("update.json")
}

fn read_stamp(state_root: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(stamp(state_root))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_stamp(state_root: &Path, key: &str, value: serde_json::Value) {
    let mut o = read_stamp(state_root);
    o.insert("v".into(), 1.into());
    o.insert(key.into(), value);
    let _ = crate::paths::write_atomic(
        &stamp(state_root),
        &serde_json::Value::Object(o).to_string(),
    );
}

/// Whether a daily check is due.
#[must_use]
pub fn due(state_root: &Path, now_ms: i64) -> bool {
    let last = read_stamp(state_root)
        .get("checked")
        .and_then(serde_json::Value::as_i64);
    // Never checked, a day gone, or a clock set back.
    last.is_none_or(|last| now_ms - last >= EVERY_MS || now_ms < last)
}

/// A check got its answer (only then: a failed one is tried again soon).
pub fn mark_checked(state_root: &Path, now_ms: i64) {
    write_stamp(state_root, "checked", now_ms.into());
}

/// The version the person said no to: the daily check does not offer it again.
pub fn skipped(state_root: &Path) -> Option<String> {
    read_stamp(state_root)
        .get("skip")
        .and_then(|v| v.as_str())
        .map(String::from)
}

pub fn skip(state_root: &Path, version: &str) {
    write_stamp(state_root, "skip", version.into());
}

/// Whether this run may reach the network: never in a test run (scratch
/// folders) or a development build.
#[must_use]
pub fn allowed() -> bool {
    if crate::paths::is_scratch() || std::env::var_os("GLASSLET_NO_UPDATE").is_some() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    !exe.components().any(|c| c.as_os_str() == "target")
}

/// Whether to check at all: a real install, or a test run pointed at a
/// fake release with `GLASSLET_UPDATE_URL` (which never installs).
#[must_use]
pub fn may_check() -> bool {
    allowed() || (crate::paths::is_scratch() && std::env::var_os("GLASSLET_UPDATE_URL").is_some())
}

// ---------------------------------------------------------------- SHA-256

/// SHA-256 of `data`, as lower-case hex (FIPS 180-4; no crate for 60 lines).
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut s = Sha256::new();
    s.update(data);
    s.hex()
}

pub struct Sha256 {
    h: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    #[must_use]
    pub fn new() -> Self {
        Self {
            h: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: Vec::with_capacity(64),
            len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let take = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == 64 {
                let block: [u8; 64] = self.buf[..].try_into().unwrap_or([0; 64]);
                self.block(&block);
                self.buf.clear();
            }
        }
        let (blocks, rest) = data.as_chunks::<64>();
        for block in blocks {
            self.block(block);
        }
        self.buf.extend_from_slice(rest);
    }

    #[must_use]
    pub fn hex(mut self) -> String {
        let bits = self.len.wrapping_mul(8);
        let mut tail = std::mem::take(&mut self.buf);
        tail.push(0x80);
        while tail.len() % 64 != 56 {
            tail.push(0);
        }
        tail.extend_from_slice(&bits.to_be_bytes());
        for block in tail.as_chunks::<64>().0 {
            self.block(block);
        }
        self.h.iter().fold(String::new(), |mut out, word| {
            let _ = write!(out, "{word:08x}");
            out
        })
    }

    fn block(&mut self, bytes: &[u8; 64]) {
        let mut sched = [0u32; 64];
        for step in 0..16 {
            sched[step] = u32::from_be_bytes([
                bytes[4 * step],
                bytes[4 * step + 1],
                bytes[4 * step + 2],
                bytes[4 * step + 3],
            ]);
        }
        for step in 16..64 {
            let s0 = sched[step - 15].rotate_right(7)
                ^ sched[step - 15].rotate_right(18)
                ^ (sched[step - 15] >> 3);
            let s1 = sched[step - 2].rotate_right(17)
                ^ sched[step - 2].rotate_right(19)
                ^ (sched[step - 2] >> 10);
            sched[step] = sched[step - 16]
                .wrapping_add(s0)
                .wrapping_add(sched[step - 7])
                .wrapping_add(s1);
        }
        // The working registers a..h.
        let mut v = self.h;
        for step in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[step])
                .wrapping_add(sched[step]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (word, add) in self.h.iter_mut().zip(v) {
            *word = word.wrapping_add(add);
        }
    }
}

// ---------------------------------------------------------------- network

#[cfg(feature = "update")]
mod net {
    use super::{
        API, Format, Path, PathBuf, Release, Sha256, current, newer, parse_release, sum_for,
    };
    use std::io::{Read, Write};

    fn agent(secs: u64) -> ureq::Agent {
        // The system TLS and its own roots, as Calc's rates: smaller than
        // rustls (DEVELOP-en.md "HTTPS roots").
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(std::time::Duration::from_secs(secs)))
            .user_agent(concat!("glasslet/", env!("CARGO_PKG_VERSION")))
            .build()
            .into()
    }

    /// The latest release when it is newer than this build. `Ok(None)`: up
    /// to date. The address is GitHub's, or `GLASSLET_UPDATE_URL` in a test
    /// run (then nothing is ever installed: see `install`).
    ///
    /// # Errors
    ///
    /// When the release list cannot be fetched or is not understood.
    pub fn check(format: Format) -> Result<Option<Release>, String> {
        let url = match std::env::var("GLASSLET_UPDATE_URL") {
            Ok(u) if crate::paths::is_scratch() => u,
            _ => API.to_string(),
        };
        let text = agent(15)
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let r = parse_release(&text, format).ok_or("no release")?;
        Ok(newer(current(), &r.version).then_some(r))
    }

    /// Fetch the release's file for this copy into `dir` and check it
    /// against SHA256SUMS. Returns the file.
    ///
    /// # Errors
    ///
    /// When the release has no file for this install, the download fails, or its checksum does not match SHA256SUMS.
    pub fn download(r: &Release, dir: &Path) -> Result<PathBuf, String> {
        let (name, url) = r
            .asset
            .clone()
            .ok_or("this release has no file for this kind of install")?;
        let sums_url = r.sums.clone().ok_or("this release has no SHA256SUMS")?;
        let a = agent(600);
        let sums = a
            .get(&sums_url)
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let want = sum_for(&sums, &name).ok_or("the file is not in SHA256SUMS")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(&name);
        let part = dir.join(format!("{name}.part"));
        let mut resp = a.get(&url).call().map_err(|e| e.to_string())?;
        let mut reader = resp
            .body_mut()
            .with_config()
            .limit(400 * 1024 * 1024)
            .reader();
        let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        if hash.hex() != want {
            let _ = std::fs::remove_file(&part);
            return Err("the download does not match SHA256SUMS".into());
        }
        std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

#[cfg(feature = "update")]
pub use net::{check, download};

/// What `install` started.
#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    /// The MSI runs; the caller quits now (Clock comes back after it).
    Msi,
    /// pkexec runs the package manager; the answer comes on `done`.
    Package,
}

/// Install a checked download. MSI: closes Calc and Memo (`memo_state`:
/// Memo's instance folder) when they run, runs the MSI, then starts Clock,
/// and Calc and Memo if they ran, again whatever the MSI did. deb, rpm: `pkexec` with the package manager on
/// a thread; `done` gets the result. Never in a test run.
///
/// # Errors
///
/// When this is not a test run or development build, or the installer cannot be started.
pub fn install(
    format: Format,
    file: &Path,
    memo_state: Option<&Path>,
    done: impl FnOnce(Result<(), String>) + Send + 'static,
) -> Result<Started, String> {
    if !allowed() {
        return Err("not in a test run or a development build".into());
    }
    match format {
        Format::Msi => install_msi(file, memo_state).map(|()| Started::Msi),
        Format::Deb | Format::Rpm => {
            let file = file.to_path_buf();
            let mut cmd = std::process::Command::new("pkexec");
            if format == Format::Deb {
                cmd.args(["apt-get", "install", "-y"]).arg(&file);
            } else if Path::new("/usr/bin/zypper").exists() && !Path::new("/usr/bin/dnf").exists() {
                cmd.args([
                    "zypper",
                    "--non-interactive",
                    "install",
                    "--allow-unsigned-rpm",
                ])
                .arg(&file);
            } else {
                cmd.args(["dnf", "install", "-y"]).arg(&file);
            }
            std::thread::spawn(move || {
                let r = match cmd.status() {
                    Ok(s) if s.success() => Ok(()),
                    Ok(s) => Err(format!("the package manager stopped ({s})")),
                    Err(e) => Err(e.to_string()),
                };
                done(r);
            });
            Ok(Started::Package)
        }
        _ => Err("this kind of install updates by hand".into()),
    }
}

#[cfg(windows)]
fn install_msi(file: &Path, memo_state: Option<&Path>) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Alone: with DETACHED_PROCESS it would be ignored and consoles flash.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let at = |name: &str| exe.with_file_name(name).display().to_string();
    // Memo leaves through its inbox (it saves first); only when it runs, or
    // a left-over quit would close the next Memo that starts.
    let memo = memo_state.is_some_and(crate::instance::running);
    if memo && let Some(d) = memo_state {
        let msg = serde_json::json!({ "v": 1, "cmd": "quit", "at": crate::time::now_ms() });
        let _ = crate::instance::send(d, &msg.to_string());
    }
    let calc = std::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq glasslet-calc.exe", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_ascii_lowercase()
                .contains("glasslet-calc.exe")
        });
    // taskkill without /F asks Calc's window to close (it saves as it goes).
    // `&` (not `&&`): the apps start again even when the MSI fails or the
    // person says no at the UAC prompt.
    let mut script = String::new();
    if calc {
        script.push_str("taskkill /IM glasslet-calc.exe >nul 2>&1 & ");
    }
    let _ = write!(
        script,
        "ping -n 4 127.0.0.1 >nul & start \"\" /wait msiexec /i \"{}\" /passive /norestart",
        file.display()
    );
    let _ = write!(
        script,
        " & start \"\" \"{}\" --background",
        at("glasslet-clock.exe")
    );
    if memo {
        let _ = write!(
            script,
            " & start \"\" \"{}\" --autostart",
            at("glasslet-memo.exe")
        );
    }
    if calc {
        let _ = write!(script, " & start \"\" \"{}\"", at("glasslet-calc.exe"));
    }
    std::process::Command::new("cmd")
        .arg("/C")
        .raw_arg(&script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn install_msi(_file: &Path, _memo_state: Option<&Path>) -> Result<(), String> {
    Err("an MSI installs only on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // A million 'a's, fed in uneven pieces.
        let mut s = Sha256::new();
        let piece = [b'a'; 997];
        let mut left = 1_000_000;
        while left > 0 {
            let n = left.min(piece.len());
            s.update(&piece[..n]);
            left -= n;
        }
        assert_eq!(
            s.hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn versions() {
        assert!(newer("0.3.0", "0.3.1"));
        assert!(newer("0.3.0", "v0.10.0"));
        assert!(newer("0.3.9", "1.0"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.3.1", "0.3.0"));
        assert!(!newer("0.3.0", "latest"));
        assert!(!newer("0.3.0", "0.3.0.1"));
    }

    #[test]
    fn release_json() {
        let json = r#"{"tag_name":"v0.3.1","draft":false,"prerelease":false,
          "html_url":"https://github.com/from104/glasslet/releases/tag/v0.3.1",
          "body":"The first Glasslet Suite release.\n\n### Added\n- Memo",
          "assets":[
            {"name":"GlassletSuite-0.3.1-x86_64.msi","browser_download_url":"https://github.com/from104/glasslet/releases/download/v0.3.1/GlassletSuite-0.3.1-x86_64.msi"},
            {"name":"glasslet-suite_0.3.1_amd64.deb","browser_download_url":"https://evil.example/glasslet-suite_0.3.1_amd64.deb"},
            {"name":"SHA256SUMS","browser_download_url":"https://github.com/from104/glasslet/releases/download/v0.3.1/SHA256SUMS"}]}"#;
        let r = parse_release(json, Format::Msi).unwrap();
        assert_eq!(r.version, "0.3.1");
        assert_eq!(r.notes, "The first Glasslet Suite release.\n- Memo");
        assert_eq!(r.asset.unwrap().0, "GlassletSuite-0.3.1-x86_64.msi");
        assert!(r.sums.is_some());
        // A file outside the repository's downloads is never taken.
        assert_eq!(parse_release(json, Format::Deb).unwrap().asset, None);
        assert_eq!(parse_release(json, Format::Other).unwrap().asset, None);
        assert!(
            parse_release(
                &json.replace("\"prerelease\":false", "\"prerelease\":true"),
                Format::Msi
            )
            .is_none()
        );
    }

    #[test]
    fn sums_file() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  glasslet-suite_0.3.1_amd64.deb\n{}  *GlassletSuite-0.3.1-x86_64.msi\n",
            "B".repeat(64)
        );
        assert_eq!(sum_for(&sums, "glasslet-suite_0.3.1_amd64.deb"), Some(h));
        assert_eq!(
            sum_for(&sums, "GlassletSuite-0.3.1-x86_64.msi"),
            Some("b".repeat(64))
        );
        assert_eq!(sum_for(&sums, "other"), None);
    }

    #[test]
    fn markers() {
        let dir = std::env::temp_dir().join(format!("glasslet-update-test-{}", std::process::id()));
        let bin = dir.join("usr/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("glasslet-clock");
        assert_eq!(format_for(&exe), Format::Other);
        if cfg!(target_os = "linux") {
            std::fs::create_dir_all(dir.join("usr/share/glasslet")).unwrap();
            std::fs::write(dir.join("usr/share/glasslet/package"), "deb\n").unwrap();
            assert_eq!(format_for(&exe), Format::Deb);
            std::fs::write(dir.join("usr/share/glasslet/package"), "msi\n").unwrap();
            assert_eq!(format_for(&exe), Format::Other);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn daily() {
        let dir = std::env::temp_dir().join(format!("glasslet-update-due-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(due(&dir, 1_000));
        mark_checked(&dir, 1_000);
        assert!(!due(&dir, 1_000 + EVERY_MS - 1));
        assert!(due(&dir, 1_000 + EVERY_MS));
        assert!(due(&dir, 10), "a clock set back checks again");
        skip(&dir, "0.3.1");
        assert_eq!(skipped(&dir).as_deref(), Some("0.3.1"));
        assert!(!due(&dir, 1_000), "skipping keeps the check time");
        let _ = std::fs::remove_dir_all(dir);
    }
}
