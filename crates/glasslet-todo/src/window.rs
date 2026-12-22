//! The window: showing it, its size and place, full screen, quitting.

use slint::ComponentHandle;

use crate::app::Shared;
use crate::detail::flush_detail;
use crate::i18n::{t, tf};
use crate::platform::native::Big;
use crate::{sync, tree_ui};

pub fn show(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    if !ui.window().is_visible() {
        let _ = ui.show();
    }
    ui.window().set_minimized(false);
    crate::platform::native::focus(ui.window());
}

pub fn remember_window(app: &Shared) {
    let mut a = app.borrow_mut();
    if a.ui.window().is_visible() {
        // Never the screen's size (GCAL-PARITY §E.3); full screen is kept apart.
        let (size, pos) = a.fullscreen.normal_geometry(a.ui.window());
        a.win.size = Some(size);
        a.win.pos = pos;
        let big = a.ui.get_fullscreen().then(|| a.fullscreen.kind());
        a.win.fullscreen = big == Some(Big::Full);
        a.win.maximized = big == Some(Big::Max);
    }
    a.win.save(&a.roots.state);
}

/// Maximized (`Big::Max`, the title bar button) or full screen
/// (`Big::Full`, F11) on, off or (None) flipped: the glass goes square first
/// and asks for the window through `fullscreen-go` (GCAL-PARITY §E.5). The
/// button restores from either; F11 over maximized goes full screen.
pub fn set_fullscreen(app: &Shared, want: Option<bool>, kind: Big) {
    let a = app.borrow();
    let shown = a.ui.get_fullscreen();
    let on = want.unwrap_or(!(shown && (kind == Big::Max || a.fullscreen.kind() == kind)));
    if on {
        a.fullscreen.choose(kind);
        a.ui.set_maxed(kind == Big::Max);
        a.ui.set_fullscreen(true);
        if shown {
            a.fullscreen.set(a.ui.window(), true);
        }
    } else {
        // The glass first, so it waits for the resize leaving makes.
        a.ui.set_fullscreen(false);
        a.ui.set_maxed(false);
        a.fullscreen.set(a.ui.window(), false);
    }
}

pub fn quit(app: &Shared) {
    tree_ui::flush_inline(app);
    if !flush_detail(app) {
        return;
    }
    let waiting = !app.borrow().pending.is_empty();
    if waiting {
        let mut a = app.borrow_mut();
        a.confirm = "quit".into();
        a.ui.set_confirm_title(t("Quit without saving?").into());
        a.ui.set_confirm_text(
            tf(
                "{} changes could not be written yet. They are lost if you quit now.",
                &[&a.pending.len().to_string()],
            )
            .into(),
        );
        a.ui.set_confirm_danger(true);
        a.ui.set_confirm_yes(false);
        a.ui.set_confirm_id("quit".into());
        return;
    }
    quit_now(app);
}

pub fn quit_now(app: &Shared) {
    remember_window(app);
    sync::finish_before_quit(app);
    let _ = slint::quit_event_loop();
}

pub fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}
