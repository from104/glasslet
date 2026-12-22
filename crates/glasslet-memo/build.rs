fn main() {
    // The shared glass UI: `import … from "@glasslet-ui/…"`.
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into())
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations(glasslet_ui::translations(
            "../glasslet-memo-core/src/strings.tsv".as_ref(),
        ));
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
    // Windows: put the app icon and version info into glasslet-memo.exe.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/glasslet-memo.ico");
        res.set("ProductName", "Glasslet Memo");
        res.set("FileDescription", "Glasslet Memo");
        res.compile().expect("windows resource");
    }
}
