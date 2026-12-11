//! Glasslet Calc for Android: the desktop app (crates/glasslet-calc) with
//! its platform.rs Android side.
#[path = "../../../../crates/glasslet-calc/src/main.rs"]
#[allow(dead_code)]
mod calc;

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    glasslet_mobile_shell::init(&app);
    // logcat and the log file (glasslet_shell::logfile), once init has set the folders.
    let cat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-calc"),
    );
    glasslet_shell::logfile::init_with("calc", Some(Box::new(cat)));
    glasslet_mobile_shell::keep_font_size("Glasslet LCD");
    // 0.1.0 kept its history in the files folder itself; the app keeps it
    // in calc/ now, as the desktop does.
    if let Some(dir) = app.internal_data_path() {
        let (old, new) = (
            dir.join("history.csv"),
            dir.join("calc").join("history.csv"),
        );
        if old.is_file() && !new.exists() && std::fs::create_dir_all(dir.join("calc")).is_ok() {
            let _ = std::fs::rename(&old, &new);
        }
    }
    slint::android::init(app).expect("slint android init");
    glasslet_mobile_shell::hangul_font::ensure();
    if let Err(e) = calc::android_run() {
        log::error!("calc: {e}");
    }
}
