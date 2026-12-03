fn main() {
    // The desktop Calc's own view, with the shared glass parts.
    let ui = std::env::var("DEP_GLASSLET_UI_UI_DIR").expect("glasslet-ui exports its ui folder");
    let config = slint_build::CompilerConfiguration::new().with_library_paths([("glasslet-ui".to_string(), std::path::PathBuf::from(ui))].into());
    slint_build::compile_with_config("../../../crates/glasslet-calc/ui/app.slint", config).expect("slint compile");
    println!("cargo::rerun-if-changed=../../../crates/glasslet-calc/src");
}
