//! The quick-create card and the details card (docs/GCAL-PARITY.md M1-M4).

use glasslet_day_core::drag;
use glasslet_day_core::event::Moment;
use glasslet_day_core::time::Wall;
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, SharedString};

use super::{
    QuickCard, default_accent, hm_range, occurrence, set_ghost, settle_ghost, shown, when_text,
};
use crate::app::Shared;
use crate::i18n::{t, tf};
use crate::view::{self, model};
use crate::{GridGhost, PickChip};

fn qc_chips(app: &Shared) -> Vec<PickChip> {
    let a = app.borrow();
    let cal =
        a.qc.as_ref()
            .and_then(|q| q.cal.clone())
            .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
            .unwrap_or_default();
    a.store
        .cals
        .iter()
        .filter(|c| !a.settings.hidden.contains(&c.id))
        .map(|c| PickChip {
            id: c.id.clone().into(),
            label: c.name.clone().into(),
            on: c.id == cal,
            accent: view::accent(&a.ui, &view::cal_tint(&a, &c.id)),
        })
        .collect()
}

/// The quick-create card (M1, M2, `C`) for this time, by the pointer.
pub fn open_quick_card(app: &Shared, start: Moment, end: Moment, x: f32, y: f32) {
    close_event_card(app);
    let when = when_text(app, start, end);
    app.borrow_mut().qc = Some(QuickCard {
        start,
        end,
        cal: None,
    });
    let chips = qc_chips(app);
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(false);
    ui.set_qc_when(when.into());
    ui.set_qc_title(SharedString::new());
    ui.set_qc_cals(model(chips));
    ui.set_qc_x(x);
    ui.set_qc_y(y);
    ui.set_qc_open(true);
    // At once (the card is visible from its first frame): a title typed
    // right after `C` all goes in, none to the calendar (agy #4).
    ui.invoke_focus_qc();
}

/// The phone's + (and a tap on empty hours): the full editor at once, at
/// the picked slot, else the next whole hour of the picked day (Google
/// Calendar's new event).
pub fn new_event_sheet(app: &Shared) {
    let (day, slot, grid, minutes) = {
        let a = app.borrow();
        (
            a.cursor,
            a.slot_shown.then_some(a.slot_min),
            view::is_grid(&a.settings.view),
            a.settings.minutes,
        )
    };
    let m = match (grid, slot) {
        (true, Some(m)) => m,
        _ if day == view::today() => (i64::from(crate::app::civil_now().h) + 1).min(23) * 60,
        _ => 9 * 60,
    };
    let s = Wall::new(day, to_int::<u8>(m / 60), to_int::<u8>(m % 60));
    crate::sheet::open_new(
        app,
        Moment::At(s),
        Some(Moment::At(s.add_secs(minutes * 60))),
        "",
        None,
    );
}

/// `C`: the card at the picked day and slot (all-day without a slot).
pub fn quick_card_on_cursor(app: &Shared) {
    let (day, slot, grid, minutes, size) = {
        let a = app.borrow();
        let grid = view::grid_on(&a);
        let size =
            a.ui.window()
                .size()
                .to_logical(a.ui.window().scale_factor());
        (
            a.cursor,
            a.slot_shown.then_some(a.slot_min),
            grid,
            a.settings.minutes,
            (size.width, size.height),
        )
    };
    let (x, y) = (size.0 / 2.0 - 160.0, size.1 / 3.0);
    match (grid, slot) {
        (true, Some(m)) => {
            let s = Wall::new(day, to_int::<u8>(m / 60), to_int::<u8>(m % 60));
            let (from_day, _) = view::grid_range(&app.borrow());
            let col = day.days() - from_day.days();
            let accent = default_accent(app, None);
            set_ghost(
                app,
                GridGhost {
                    shown: true,
                    band: false,
                    col: to_int::<i32>(col),
                    span: 1,
                    top: to_f32(m),
                    len: to_f32(minutes),
                    title: t("(No title)").into(),
                    time: hm_range(app, m, m + minutes).into(),
                    accent,
                    settle: false,
                },
            );
            open_quick_card(
                app,
                Moment::At(s),
                Moment::At(s.add_secs(minutes * 60)),
                x,
                y,
            );
        }
        _ => open_quick_card(app, Moment::Day(day), Moment::Day(day.add_days(1)), x, y),
    }
}

fn close_quick_card(app: &Shared) {
    let had = app.borrow_mut().qc.take().is_some();
    let ui = app.borrow().ui.clone_strong();
    ui.set_qc_open(false);
    ui.set_month_ghost_a(-1);
    ui.set_month_ghost_b(-1);
    if had {
        settle_ghost(app);
    }
}

fn close_event_card(app: &Shared) {
    app.borrow_mut().ev_card = None;
    app.borrow().ui.set_ev_open(false);
}

/// The click that opens an event's details card, kept for a double click.
pub(super) fn card_clicked(app: &Shared, id: &str, wx: f32, wy: f32) {
    app.borrow_mut().card_click = Some((id.to_string(), std::time::Instant::now(), wx, wy));
}

/// A press on the cards' backdrop (window coordinates). A double click on
/// an event (M4): the first click opened its details card, whose backdrop
/// takes the second, and Slint starts counting again on a new item, so it
/// is counted here: the card goes and the event's sheet opens. True then.
pub fn card_press(app: &Shared, wx: f32, wy: f32) -> bool {
    let Some((id, at, x0, y0)) = app.borrow_mut().card_click.take() else {
        return false;
    };
    if !drag::is_double(at.elapsed().as_millis(), wx - x0, wy - y0)
        || app.borrow().ev_card.as_deref() != Some(id.as_str())
    {
        return false;
    }
    close_event_card(app);
    crate::sheet::open_id(app, &id)
}

/// The cards show only over the calendar itself, for an event that is
/// still there: not over a page or the sheet, not while `V` moves, and not
/// after their event went (deleted, undone, changed outside). Checked on
/// every redraw, so no path that changes these can leave one behind.
pub fn check_cards(app: &Shared) {
    let (blocked, gone) = {
        let a = app.borrow();
        let blocked = a.draft.open || a.moving.is_some() || !a.ui.get_page().is_empty();
        (
            blocked,
            a.ev_card
                .as_ref()
                .is_some_and(|id| a.store.resolve(id).is_err()),
        )
    };
    if blocked {
        close_cards(app);
    } else if gone {
        close_event_card(app);
    }
}

/// Both cards away (another press, a new period or view, the sheet).
pub fn close_cards(app: &Shared) {
    if app.borrow().qc.is_some() || app.borrow().ui.get_qc_open() {
        close_quick_card(app);
    }
    if app.borrow().ui.get_ev_open() {
        close_event_card(app);
    }
}

pub fn qc_act(app: &Shared, act: &str) {
    let Some((start, end, cal)) = app
        .borrow()
        .qc
        .as_ref()
        .map(|q| (q.start, q.end, q.cal.clone()))
    else {
        app.borrow().ui.set_qc_open(false);
        return;
    };
    let title = app.borrow().ui.get_qc_title().to_string();
    match act {
        "save" => match crate::sheet::create_from(app, start, end, &title, cal) {
            Ok(uid) => {
                close_quick_card(app);
                let note = tf("Saved: {}", &[&when_text_plain(&app.borrow(), start)]);
                {
                    let mut a = app.borrow_mut();
                    a.sel = Some(crate::app::key_of(&a, &uid));
                    a.toast(&note, 0, "undo");
                }
                view::refresh_all(app);
                app.borrow().ui.invoke_focus_keys();
            }
            // Not written: the card stays with what was typed, and says why.
            Err(e) => app.borrow_mut().toast(&crate::app::werr(&e), 1, ""),
        },
        "more" => {
            close_quick_card(app);
            crate::sheet::open_new(app, start, Some(end), &title, cal);
        }
        "close" => {
            close_quick_card(app);
            app.borrow().ui.invoke_focus_keys();
        }
        c if c.starts_with("cal:") => {
            if let Some(q) = app.borrow_mut().qc.as_mut() {
                q.cal = Some(c[4..].to_string());
            }
            let chips = qc_chips(app);
            app.borrow().ui.set_qc_cals(model(chips));
        }
        _ => {}
    }
}

fn when_text_plain(a: &crate::app::App, s: Moment) -> String {
    match s {
        Moment::Day(d) => view::day_text(d),
        Moment::At(w) => format!(
            "{} {}",
            view::day_text(w.date),
            view::hm(w.h, w.m, a.shared.h24)
        ),
    }
}

/// An event's details card (M3) by the pointer.
pub fn open_event_card(app: &Shared, id: &str, x: f32, y: f32) {
    if id.starts_with("todo:") {
        return;
    }
    close_quick_card(app);
    let Some(occ) = occurrence(app, id) else {
        return;
    };
    let (cal_name, accent, people, locked, note) = {
        let a = app.borrow();
        let Ok((it, _)) = a.store.resolve(id) else {
            return;
        };
        let name = a
            .store
            .cal(&it.cal)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        // A file of several events (an exported calendar) is not written.
        (
            name,
            view::accent(&a.ui, &view::cal_tint(&a, &it.cal)),
            it.event.attendees(),
            it.shared_file,
            it.event.note.clone(),
        )
    };
    let (start, end) = shown(&occ);
    let when = when_text(app, start, end);
    {
        let mut a = app.borrow_mut();
        a.sel = Some(id.to_string());
        a.ev_card = Some(id.to_string());
    }
    view::refresh_grid(app);
    view::refresh_month(app);
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(false);
    ui.set_ev_title(occ.title.into());
    ui.set_ev_when(when.into());
    ui.set_ev_cal(cal_name.into());
    ui.set_ev_accent(accent);
    ui.set_ev_place(occ.location.into());
    ui.set_ev_people(people.join(", ").into());
    ui.set_ev_repeat(occ.recurring);
    ui.set_ev_locked(locked);
    ui.set_ev_note(note.into());
    ui.set_ev_x(x);
    ui.set_ev_y(y);
    ui.set_ev_open(true);
    ui.invoke_focus_keys();
}

/// The open details card's event (`E` opens its sheet).
pub fn card_id(app: &Shared) -> Option<String> {
    app.borrow().ev_card.clone()
}

pub fn ev_act(app: &Shared, act: &str, x: f32, y: f32) {
    let Some(id) = app.borrow().ev_card.clone() else {
        app.borrow().ui.set_ev_open(false);
        return;
    };
    match act {
        "edit" => {
            close_event_card(app);
            crate::sheet::open_id(app, &id);
        }
        "delete" => {
            close_event_card(app);
            crate::edit::delete(app, &id, None);
        }
        "menu" => crate::menu::event_menu(app, &id, Some((x, y + 4.0))),
        // The phone's details page: a copy on the same day (as the menu's).
        "duplicate" => {
            close_event_card(app);
            app.borrow_mut().sel = Some(id);
            if crate::edit::copy(app) {
                crate::edit::paste(app);
            }
        }
        _ => {
            close_event_card(app);
            app.borrow().ui.invoke_focus_keys();
        }
    }
}

/// For the CLI and `day ui`: the card of an event by id (centred).
pub fn open_event_card_centred(app: &Shared, id: &str) -> bool {
    let size = {
        let a = app.borrow();
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor())
    };
    let Some(o) = occurrence(app, id) else {
        return false;
    };
    crate::navigate::set_cursor(app, shown(&o).0.date());
    // The occurrence's own id: its trash asks "only this one or all" (agy #22).
    open_event_card(app, &o.id(), size.width / 2.0 - 160.0, size.height / 3.0);
    true
}
