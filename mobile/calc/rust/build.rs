fn main() {
    // The desktop Calc's own view, with the shared glass parts.
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into());
    slint_build::compile_with_config("../../../crates/glasslet-calc/ui/app.slint", config)
        .expect("slint compile");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-calc/src");
}
