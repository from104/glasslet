//! The toasts and the screen reader's live region.

use super::{AppWindow, Toast};
use slint::Model;
use slint::VecModel;
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    /// The toasts on screen (QCalc's Notify at the top).
    pub static TOASTS: Rc<VecModel<Toast>> = Rc::new(VecModel::default());
    static TOAST_ID: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// `QCalc`'s notifications (NotificationUtils): kind 0 done and 1 error for
/// 2 s, 2 a warning with an action (Undo) for 8 s. `\n` breaks the line.
pub fn toast(kind: i32, text: &str, action: &str) {
    toast_for(kind, text, action, if kind == 2 { 8000 } else { 2000 });
}

/// [`toast`] for `ms` (`QCalc`'s `$q.notify` without a timeout: 5 s).
pub fn toast_for(kind: i32, text: &str, action: &str, ms: u64) {
    if text.is_empty() {
        return;
    }
    // The strings table writes a line break as a backslash and `n`.
    let text = text.replace("\\n", "\n");
    let id = TOAST_ID.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    TOASTS.with(|m| {
        m.push(Toast {
            id,
            text: text.as_str().into(),
            kind,
            action: action.into(),
            leaving: false,
        });
        // On the desktop one toast at a time (기현님): a new one takes the
        // place of the last. A phone keeps three.
        while m.row_count() > if cfg!(target_os = "android") { 3 } else { 1 } {
            m.remove(0);
        }
        let m = m.clone();
        slint::Timer::single_shot(Duration::from_millis(ms), move || drop_toast(&m, id));
    });
}

/// Fade the toast out, then take it away.
pub fn drop_toast(m: &Rc<VecModel<Toast>>, id: i32) {
    let find = move |m: &VecModel<Toast>| {
        (0..m.row_count()).find(|&i| m.row_data(i).is_some_and(|t| t.id == id))
    };
    let Some(i) = find(m) else { return };
    if let Some(mut t) = m.row_data(i) {
        t.leaving = true;
        m.set_row_data(i, t);
    }
    let m = m.clone();
    slint::Timer::single_shot(Duration::from_millis(160), move || {
        if let Some(i) = find(&m) {
            m.remove(i);
        }
    });
}

/// Say `text` through the live region. A zero-width space alternates at the
/// end, so the same result twice is still a change (`QCalc` re-keys its node).
pub fn announce(ui: &AppWindow, text: &str) {
    thread_local!(static FLIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    let flip = FLIP.with(|f| {
        f.set(!f.get());
        f.get()
    });
    ui.set_announce(format!("{text}{}", if flip { "\u{200b}" } else { "" }).into());
}
