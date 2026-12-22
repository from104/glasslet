//! The side bar, the heading and the detail panel.

use std::fmt::Write as _;

use glasslet_num::to_int;
use glasslet_todo_core::{Due, View};
use slint::SharedString;

use super::text::{due_text, hm, remind_text};
use super::{accent, model, today};
use crate::SideItem;
use crate::app::{App, Shared, Where};
use crate::i18n::{lang, t, tf};

/// The views above the LISTS heading in the sidebar (rows of 32 px).
pub const SIDE_VIEWS: usize = 7;
/// The Create button above them (Google Tasks' "만들기").
pub const SIDE_TOP: f32 = 56.0;
/// A view's or list's row: taller for a finger (parts.slint `SideItemView`).
pub const SIDE_ROW: f32 = if crate::platform::MOBILE { 40.0 } else { 32.0 };

/// The Create button, the views and search, and the lists' heading.
fn view_items(a: &App, starred_n: usize, today_n: usize, overdue_n: usize) -> Vec<SideItem> {
    let items = vec![
        SideItem {
            id: "create".into(),
            kind: 3,
            label: t("Create").into(),
            ..SideItem::default()
        },
        // The views and search under one heading (기현님: "필터").
        SideItem {
            id: "h:filters".into(),
            kind: 2,
            label: t("FILTERS").into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:all".into(),
            kind: 0,
            label: t("All tasks").into(),
            icon: crate::app::icon(a, "all"),
            key: "5".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:starred".into(),
            kind: 0,
            label: t("Starred tasks").into(),
            icon: crate::app::icon(a, "starred"),
            count: to_int::<i32>(starred_n),
            key: "6".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:today".into(),
            kind: 0,
            label: t("Today").into(),
            icon: crate::app::icon(a, "today"),
            count: to_int::<i32>(today_n),
            key: "1".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:upcoming".into(),
            kind: 0,
            label: t("Upcoming").into(),
            icon: crate::app::icon(a, "upcoming"),
            key: "2".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:overdue".into(),
            kind: 0,
            label: t("Overdue").into(),
            icon: crate::app::icon(a, "overdue"),
            count: to_int::<i32>(overdue_n),
            danger: overdue_n > 0,
            key: "3".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:done".into(),
            kind: 0,
            label: t("Finished").into(),
            icon: crate::app::icon(a, "done"),
            key: "4".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "search".into(),
            kind: 0,
            label: t("Search").into(),
            key: "/".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "h:lists".into(),
            kind: 2,
            label: t("LISTS").into(),
            ..SideItem::default()
        },
    ];
    debug_assert_eq!(
        items.iter().filter(|x| x.kind == 0).count(),
        SIDE_VIEWS,
        "start_list_edit places its field by this"
    );
    items
}

/// The lists, with their open counts and boxes.
fn list_items(a: &App) -> Vec<SideItem> {
    let counts = glasslet_todo_core::due::open_counts(&a.store);
    let mut items = Vec::new();
    for e in &a.store.lists {
        let l = &e.list;
        items.push(SideItem {
            id: format!("l:{}", l.id).into(),
            kind: 1,
            label: l.name.clone().into(),
            count: to_int::<i32>(counts.get(&l.id).copied().unwrap_or(0)),
            accent: accent(a, &l.tint),
            mark: a
                .store
                .conflicts
                .iter()
                .any(|c| c.list.as_deref() == Some(l.id.as_str())),
            // In All tasks or not (Google Tasks' boxes).
            boxed: true,
            checked: !a.hidden.contains(&l.id),
            ..SideItem::default()
        });
    }
    items
}

/// The side bar: five views, then the lists.
pub fn side(app: &Shared) {
    let a = app.borrow();
    let now = crate::app::now_ms();
    // The views count the ticked lists only (what their filter shows).
    // A narrow window shows one list: its panel counts that list (§25.4).
    let one = match &a.at {
        Where::List(l) if !a.ui.get_board_fits() => Some(l.clone()),
        _ => None,
    };
    let n_of = |v: View| -> usize {
        a.store
            .view(v, now, a.shared.week_start)
            .iter()
            .flat_map(|g| g.rows.iter())
            .filter(|r| {
                let id = &a.store.lists[r.list].list.id;
                match &one {
                    Some(l) => id == l,
                    None => !a.hidden.contains(id),
                }
            })
            .count()
    };
    let (today_n, overdue_n) = (n_of(View::Today), n_of(View::Overdue));
    let mut items = view_items(&a, n_of(View::Starred), today_n, overdue_n);
    items.extend(list_items(&a));
    // Two picks at once (§25.3): the filter has the band, the list with
    // the focus its own mark.
    let cur = match &a.search {
        Some(_) => "search".to_string(),
        None => format!("v:{}", crate::app::view_word(a.filter)),
    };
    let list_cur = match &a.at {
        Where::List(l) => format!("l:{l}"),
        Where::View(_) => String::new(),
    };
    a.ui.set_side_list(list_cur.into());
    let mut y = 0.0f32;
    let mut band = -1.0f32;
    for it in &items {
        let h = match it.kind {
            2 => 26.0,
            3 => SIDE_TOP,
            _ => SIDE_ROW,
        };
        if it.id == cur.as_str() {
            band = y;
        }
        y += h;
    }
    a.ui.set_side_band_y(band);
    a.ui.set_side_current(cur.into());
    a.ui.set_side_items(model(items));
}

pub fn heading(app: &Shared) {
    let a = app.borrow();
    // The board is named by its filter; one list by its name, and the
    // filter on it (§25.4: "장보기 · 오늘").
    let h = match (&a.search, &a.at) {
        // A narrow window searches the list shown: its name says where.
        (Some(_), Where::List(l)) if !a.board.on => format!(
            "{} · {}",
            a.store.list(l).map_or("", |l| l.name.as_str()),
            t("Search")
        ),
        (Some(_), _) => t("Search").to_string(),
        (None, Where::View(v)) => crate::app::view_name(*v).to_string(),
        (None, Where::List(_)) if a.board.on => crate::app::view_name(a.filter).to_string(),
        (None, Where::List(l)) => {
            let name = a.store.list(l).map(|l| l.name.clone()).unwrap_or_default();
            if a.filter == View::All {
                name
            } else {
                format!("{name} · {}", crate::app::view_name(a.filter))
            }
        }
    };
    a.ui.set_heading(h.into());
}

/// The detail panel from the task it shows.
pub fn fill_detail(app: &Shared) {
    let a = app.borrow();
    let Some(id) = a.detail.clone() else { return };
    let Some((li, at)) = a.store.find(&id) else {
        return;
    };
    let Some(t0) = a.store.task(li, at) else {
        return;
    };
    let now = crate::app::now_ms();
    let today = today(&a);
    let list = &a.store.lists[li].list;
    let ui = &a.ui;
    if !a.detail_dirty.contains("title") {
        ui.set_d_title(t0.title.clone().into());
    }
    if !a.detail_dirty.contains("note") {
        ui.set_d_note(t0.note.clone().into());
    }
    if !a.detail_dirty.contains("tags") {
        ui.set_d_tags(t0.tags.join(" ").into());
    }
    if let Some(d) = t0.due {
        ui.set_d_due(due_text(&a, &Due::day(d.date), today).into());
        ui.set_d_due_on(true);
        ui.set_d_overdue(!t0.done && d.overdue(now, &a.store.zone));
        ui.set_d_time(
            d.time
                .map_or_else(|| t("Any time").into(), |(h, m)| hm(h, m, a.shared.h24))
                .into(),
        );
        ui.set_d_time_on(d.time.is_some());
    } else {
        ui.set_d_due(t("No due").into());
        ui.set_d_due_on(false);
        ui.set_d_overdue(false);
        ui.set_d_time_on(false);
    }
    ui.set_d_remind(
        t0.remind
            .as_ref()
            .map_or_else(|| t("No reminder").into(), |r| remind_text(&a, r.text()))
            .into(),
    );
    ui.set_d_remind_on(t0.remind.is_some());
    ui.set_d_list(list.name.clone().into());
    ui.set_d_list_accent(accent(&a, &list.tint));
    ui.set_d_star(t0.star);
    ui.set_d_done(t0.done);
    let (ticked, all) = glasslet_todo_core::extra::steps(&t0.note);
    ui.set_d_steps(if all > 0 {
        tf(
            "Steps {} of {} done",
            &[&ticked.to_string(), &all.to_string()],
        )
        .into()
    } else {
        SharedString::new()
    });
    let when = |s: &str| {
        glasslet_todo_core::model::ms_of(Some(s))
            .map(|ms| glasslet_shell::time::when(ms, lang(), true))
            .unwrap_or_default()
    };
    let mut meta = tf("Made {}", &[&when(&t0.created)]);
    if let Some(d) = &t0.done_at
        && t0.done
    {
        let _ = write!(meta, " · {}", tf("Finished {}", &[&when(d)]));
    }
    ui.set_d_meta(meta.into());
}
