//! Phase-0 spike: one Slint screen of glasslet-ui parts on Android.
slint::include_modules!();

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-spike0"),
    );
    log::info!("android_main enter");
    slint::android::init(app).expect("slint android init");
    glasslet_mobile_shell::hangul_font::ensure();
    let w = AppWindow::new().expect("window");
    w.run().expect("run");
    log::info!("android_main exit");
}
