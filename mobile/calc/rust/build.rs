fn main() {
    let ui = std::env::var("DEP_GLASSLET_UI_UI_DIR").expect("glasslet-ui exports its ui folder");
    // The desktop Calc's keys (GlassKey, KeyDef): the same glass on the phone.
    let calc_ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glasslet-calc/ui");
    let config = slint_build::CompilerConfiguration::new().with_library_paths(
        [("glasslet-ui".to_string(), std::path::PathBuf::from(ui)), ("calc-ui".to_string(), calc_ui)].into(),
    );
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
}
