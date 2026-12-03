//! Glasslet Todo: a glass task list (docs/TODO-DESIGN.md).
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    TodoWindow::new()?.run()
}
