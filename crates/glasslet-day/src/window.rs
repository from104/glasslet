//! The window: shown, full screen, its place, closing.

use slint::ComponentHandle;

use crate::app::Shared;
use crate::i18n::t;
use crate::platform;
use crate::platform::native::Big;
use crate::settings;
use crate::sheet;
use crate::sync;
use crate::view;

pub fn show(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    if !ui.window().is_visible() {
        let _ = ui.show();
    }
    ui.window().set_minimized(false);
    crate::platform::native::focus(ui.window());
}

fn remember_geometry(app: &Shared) {
    let a = app.borrow();
    if !a.ui.window().is_visible() {
        return;
    }
    // Never the screen's size (GCAL-PARITY §E.3); full screen is kept apart.
    let (size, pos) = a.fullscreen.normal_geometry(a.ui.window());
    let big = a.ui.get_fullscreen().then(|| a.fullscreen.kind());
    settings::save_window(&a.roots.state, size, pos, big);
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
    sheet::flush(app);
    let waiting = {
        let a = app.borrow();
        a.draft.open && (a.draft.pending.is_some() || a.draft.unsaved.is_some())
    };
    if waiting {
        let mut a = app.borrow_mut();
        a.confirm = "quit".into();
        a.ui.set_confirm_title(t("Quit without saving?").into());
        a.ui.set_confirm_text(t("A change in the open event is not saved yet.").into());
        a.ui.set_confirm_danger(true);
        a.ui.set_confirm_yes(false);
        a.ui.set_confirm_id("quit".into());
        return;
    }
    quit_now(app);
}

pub fn quit_now(app: &Shared) {
    remember_geometry(app);
    let _ = app.borrow().ui.hide();
    sync::finish_before_quit(app);
    let _ = slint::quit_event_loop();
}

pub fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

/// The window crossed 600 dp (a fold, a turn, a split window) or just got
/// its size: the views follow `DayWindow`'s `mobile` (the phone's layout or
/// the desktop's). Only Android ever changes it.
pub fn layout_sync(app: &Shared) {
    let phone = app.borrow().ui.get_mobile();
    if phone == platform::phone() {
        return;
    }
    platform::set_phone(phone);
    // Until the user picks a view: a wide window opens on the month, as the
    // desktop does; a phone on the list.
    let first = if phone { "list" } else { "month" };
    let show = {
        let a = app.borrow();
        !a.settings.view_picked && a.search_prev_view.is_none() && a.settings.view != first
    };
    if show {
        crate::navigate::show_view(app, first);
    } else {
        view::refresh_all(app);
    }
    // The tips name buttons, which are elsewhere now.
    if app.borrow().tips.open {
        crate::pages::show_tips(app);
    }
}
