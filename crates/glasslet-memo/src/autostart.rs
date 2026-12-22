//! Starting at login.

/// Start at login, memo windows where they were (MEMO-DESIGN §2).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn set(on: bool) {
    // In Flatpak XDG_CONFIG_HOME is the sandbox's own; the session
    // reads the host's ~/.config/autostart (the manifest grants
    // --filesystem=xdg-config/autostart:create).
    let flatpak = std::env::var_os("FLATPAK_ID").is_some();
    let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|_| !flatpak)
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
    else {
        return;
    };
    let name = format!("{}.desktop", crate::APP_ID);
    let file = dir.join("autostart").join(name);
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if crate::dev_build(&exe) {
        return;
    }
    // Flatpak starts through its own launcher; an AppImage
    // through its file (current_exe is inside a mount that goes away).
    let exec = if flatpak {
        // One Flatpak holds the whole Suite (io.github.from104.glasslet).
        let id =
            std::env::var("FLATPAK_ID").unwrap_or_else(|_| "io.github.from104.glasslet".into());
        format!("flatpak run --command=glasslet-memo {id} --autostart")
    } else if let Some(img) = std::env::var_os("APPIMAGE") {
        format!("\"{}\" --autostart", std::path::Path::new(&img).display())
    } else {
        format!("\"{}\" --autostart", exe.display())
    };
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Glasslet Memo\nExec={exec}\nIcon={}\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n",
        crate::APP_ID
    );
    let _ = glasslet_memo_core::write_atomic(&file, &text);
}

#[cfg(windows)]
pub fn set(on: bool) {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut cmd = std::process::Command::new("reg");
    if on {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        if crate::dev_build(&exe) {
            return;
        }
        cmd.args([
            "add",
            key,
            "/v",
            "Glasslet Memo",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --autostart", exe.display()),
            "/f",
        ]);
    } else {
        cmd.args(["delete", key, "/v", "Glasslet Memo", "/f"]);
    }
    // reg.exe is a console program: no console window flashing up.
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = cmd.creation_flags(CREATE_NO_WINDOW).output();
}

#[cfg(target_os = "macos")]
pub fn set(_on: bool) {}
