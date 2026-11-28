fn main() {
    // The shared glass UI: `import … from "@glasslet-ui/…"`.
    let ui = std::env::var("DEP_GLASSLET_UI_UI_DIR").expect("glasslet-ui exports its ui folder");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("glasslet-ui".to_string(), std::path::PathBuf::from(ui))].into());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
    // Windows: put the app icon and version info into glasslet-calc.exe.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/glasslet.ico");
        res.set("ProductName", "Glasslet Calc");
        res.set("FileDescription", "Glasslet Calc");
        res.compile().expect("windows resource");
    }
}
