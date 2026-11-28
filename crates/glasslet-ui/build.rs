fn main() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir")).join("ui");
    println!("cargo::metadata=ui_dir={}", dir.display());
}
