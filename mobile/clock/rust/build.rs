fn main() {
    // The desktop Clock's own windows, with the shared glass parts.
    let memo_ui =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glasslet-clock/ui");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(
            [
                ("glasslet-ui".to_string(), glasslet_ui::ui_dir()),
                ("clock-ui".to_string(), memo_ui),
            ]
            .into(),
        )
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations(translations());
    slint_build::compile_with_config("../../../crates/glasslet-clock/ui/app.slint", config)
        .expect("slint compile");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-clock/src");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-clock/ui");
}

/// The Slint side's Korean, as the desktop build makes it (crates/glasslet-memo
/// build.rs) from memo-core's strings.tsv; the domain is this package's name.
fn translations() -> std::path::PathBuf {
    let tsv = std::path::Path::new("../../../crates/glasslet-clock-core/src/strings.tsv");
    println!("cargo::rerun-if-changed={}", tsv.display());
    let text = std::fs::read_to_string(tsv).expect("strings.tsv");
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut po =
        String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("##"))
    {
        let mut c = line.split('\t');
        if let (Some(en), Some(ko)) = (c.next(), c.next())
            && !ko.is_empty()
        {
            po.push_str(&format!(
                "msgid \"{}\"\nmsgstr \"{}\"\n\n",
                esc(en),
                esc(ko)
            ));
        }
    }
    let root = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("lang");
    let dir = root.join("ko").join("LC_MESSAGES");
    std::fs::create_dir_all(&dir).expect("lang dir");
    std::fs::write(
        dir.join(format!(
            "{}.po",
            std::env::var("CARGO_PKG_NAME").expect("package name")
        )),
        po,
    )
    .expect("po");
    root
}
