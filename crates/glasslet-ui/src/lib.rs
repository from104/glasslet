//! The glass UI every Glasslet Suite app shares, as Slint files in `ui/`.
//!
//! An app depends on this crate and, in its build script, maps the library
//! name `glasslet-ui` to the folder this crate exports:
//!
//! ```ignore
//! let ui = std::env::var("DEP_GLASSLET_UI_UI_DIR").unwrap();
//! let config = slint_build::CompilerConfiguration::new()
//!     .with_library_paths([("glasslet-ui".to_string(), ui.into())].into());
//! ```
//!
//! Then `import { TitleBar } from "@glasslet-ui/shell.slint";`.
