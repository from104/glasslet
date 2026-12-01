fn main() {
    // The shared glass UI: `import … from "@glasslet-ui/…"`.
    let ui = std::env::var("DEP_GLASSLET_UI_UI_DIR").expect("glasslet-ui exports its ui folder");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("glasslet-ui".to_string(), std::path::PathBuf::from(ui))].into())
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations(translations());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
    // Windows: put the app icon and version info into glasslet-clock.exe.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/glasslet-clock.ico");
        res.set("ProductName", "Glasslet Clock");
        res.set("FileDescription", "Glasslet Clock");
        res.compile().expect("windows resource");
    }
}

/// The Slint side's Korean, made from clock-core's strings.tsv (one table
/// for Rust and Slint): `<out>/lang/ko/LC_MESSAGES/glasslet-clock.po`.
fn translations() -> std::path::PathBuf {
    let tsv = std::path::Path::new("../glasslet-clock-core/src/strings.tsv");
    println!("cargo::rerun-if-changed={}", tsv.display());
    let text = std::fs::read_to_string(tsv).expect("strings.tsv");
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut po = String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
    for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with("##")) {
        let mut c = line.split('\t');
        if let (Some(en), Some(ko)) = (c.next(), c.next())
            && !ko.is_empty()
        {
            po.push_str(&format!("msgid \"{}\"\nmsgstr \"{}\"\n\n", esc(en), esc(ko)));
        }
    }
    let root = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("lang");
    let dir = root.join("ko").join("LC_MESSAGES");
    std::fs::create_dir_all(&dir).expect("lang dir");
    std::fs::write(dir.join("glasslet-clock.po"), po).expect("po");
    root
}
