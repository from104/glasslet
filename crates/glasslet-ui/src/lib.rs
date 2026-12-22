//! The glass UI every Glasslet Suite app shares, as Slint files in `ui/`.
//!
//! An app lists this crate under `[build-dependencies]` and, in its build
//! script, maps the library name `glasslet-ui` to [`ui_dir`]:
//!
//! ```ignore
//! let config = slint_build::CompilerConfiguration::new()
//!     .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into());
//! ```
//!
//! Then `import { TitleBar } from "@glasslet-ui/shell.slint";`.

use std::path::PathBuf;

/// The folder of the shared `.slint` files, for a build script's library path.
/// (A build-dependency the build script calls, not a `links` variable: Cargo
/// cannot see a `DEP_*` read, so it reported the dependency as unused.)
#[must_use]
pub fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui")
}
