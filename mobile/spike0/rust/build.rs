fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into());
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
}
