//! Bakes the Suite's own Google OAuth client ("Desktop app" type) into the
//! build, so a person signs in in the browser with no client file of their
//! own (docs/GOOGLE-SIGN-IN.md). The file is never in git: it comes from
//! `$GLASSLET_GOOGLE_CLIENT` (a path), else `<repo>/.secrets/google-client.json`.
//! Without either the build still works and asks for a client file as before.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=GLASSLET_GOOGLE_CLIENT");
    let repo = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let default = repo.join(".secrets/google-client.json");
    println!("cargo:rerun-if-changed={}", default.display());
    let path = std::env::var_os("GLASSLET_GOOGLE_CLIENT")
        .map(PathBuf::from)
        .unwrap_or(default);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("builtin-client.json");
    std::fs::write(out, text).unwrap();
}
