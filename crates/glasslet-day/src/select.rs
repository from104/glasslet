//! The picked row or event.

use glasslet_day_core::time::{Wall, Zone};
use glasslet_num::{to_f32, to_index, to_int};
use slint::ComponentHandle;

use crate::app::Shared;
use crate::platform;
use crate::pointer;
use crate::sheet;
use crate::view;

/// The ids shown where the keys work: the day pop-up's, else the list's.
fn current_ids(app: &Shared) -> Vec<String> {
    let a = app.borrow();
    let ids = if a.ui.get_day_open() {
        &a.day_ids
    } else {
        &a.list_ids
    };
    ids.iter()
        .filter(|x| !x.is_empty() && *x != "earlier")
        .cloned()
        .collect()
}

/// The event under the grid's slot cursor becomes the picked one.
pub fn select_at_slot(app: &Shared) {
    let (d, m) = {
        let a = app.borrow();
        (a.cursor, a.slot_min)
    };
    let at = glasslet_day_core::time::to_ms(
        Wall::new(d, to_int::<u8>(m / 60), to_int::<u8>(m % 60)),
        &Zone::Floating,
    );
    let hit = {
        let a = app.borrow();
        view::occs(&a, d, d.add_days(1))
            .into_iter()
            .find(|(o, _)| !o.all_day() && o.start_ms <= at && at < o.end_ms.max(o.start_ms + 1))
            .map(|(o, _)| o.id())
    };
    app.borrow_mut().sel = hit;
}

/// Scrolls the grid so the slot cursor is in view.
pub fn keep_slot_in_view(app: &Shared) {
    let a = app.borrow();
    let hh = to_f32(a.settings.hour_h);
    let y = to_f32(a.slot_min) / 60.0 * hh;
    let top = -a.ui.get_grid_scroll();
    let size =
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor());
    let view_h = (size.height - 260.0).max(120.0);
    if y < top {
        a.ui.set_grid_scroll(-(y - 24.0).max(0.0));
    } else if y + 24.0 > top + view_h {
        a.ui.set_grid_scroll(-(y + hh - view_h).max(0.0));
    }
}

pub fn select_step(app: &Shared, n: i32) -> bool {
    let ids = current_ids(app);
    if ids.is_empty() {
        return false;
    }
    let cur = app.borrow().sel.clone();
    let i = cur.and_then(|c| ids.iter().position(|x| *x == c)).map_or(
        if n > 0 {
            0
        } else {
            to_int::<i32>(ids.len()) - 1
        },
        |i| (to_int::<i32>(i) + n).clamp(0, to_int::<i32>(ids.len()) - 1),
    );
    app.borrow_mut().sel = Some(ids[to_index(i)].clone());
    refresh_rows(app);
    true
}

pub fn refresh_rows(app: &Shared) {
    if app.borrow().ui.get_day_open() {
        view::refresh_day(app);
    }
    let list = {
        let a = app.borrow();
        view::list_on(&a)
    };
    if list {
        view::refresh_list(app);
    }
}

/// The selected event's id (`uid[@rid]`), not a task.
pub fn selected_event(app: &Shared) -> Option<String> {
    app.borrow().sel.clone().filter(|s| !s.starts_with("todo:"))
}

pub fn open_selected(app: &Shared) -> bool {
    let Some(sel) = app.borrow().sel.clone() else {
        return false;
    };
    if let Some(tid) = sel.strip_prefix("todo:") {
        let _ = glasslet_shell::reminders::open(&glasslet_shell::reminders::Open {
            app: "todo".into(),
            id: tid.into(),
        });
        return true;
    }
    // Phone: an event's details page first (edit is a button on it).
    if platform::phone() && pointer::open_event_card_centred(app, &sel) {
        return true;
    }
    sheet::open_id(app, &sel)
}
