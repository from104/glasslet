fn main() {
    // The desktop Memo's own windows, with the shared glass parts.
    let memo_ui =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glasslet-memo/ui");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(
            [
                ("glasslet-ui".to_string(), glasslet_ui::ui_dir()),
                ("memo-ui".to_string(), memo_ui),
            ]
            .into(),
        )
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations(translations());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-memo/src");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-memo/ui");
}

/// The Slint side's Korean, as the desktop build makes it (crates/glasslet-memo
/// build.rs) from memo-core's strings.tsv; the domain is this package's name.
fn translations() -> std::path::PathBuf {
    let tsv = std::path::Path::new("../../../crates/glasslet-memo-core/src/strings.tsv");
    println!("cargo::rerun-if-changed={}", tsv.display());
    let text = std::fs::read_to_string(tsv).expect("strings.tsv");
    // The phone's own words (a board is "메모 묶음" here) win over the table's.
    let and_tsv =
        std::path::Path::new("../../../crates/glasslet-memo-core/src/strings-android.tsv");
    println!("cargo::rerun-if-changed={}", and_tsv.display());
    let and_text = std::fs::read_to_string(and_tsv).expect("strings-android.tsv");
    let phone: std::collections::HashMap<&str, &str> = and_text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("##"))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, ko)| !ko.is_empty())
        .collect();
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
            let ko = phone.get(en).copied().unwrap_or(ko);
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
