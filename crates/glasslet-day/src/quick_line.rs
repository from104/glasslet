//! The quick line: new events, search, a calendar's name, a CalDAV account.

use std::time::Duration;

use glasslet_day_core::event::{Event, Moment};
use glasslet_day_core::quick;
use glasslet_day_core::quick::Defaults;
use glasslet_day_core::store::WriteError;
use glasslet_day_core::time::Zone;
use glasslet_num::{to_index, to_int};

use slint::{ComponentHandle, Model, SharedString};

use crate::QuickChip;
use crate::app::{Shared, Undo, civil_now, key_of, now_ms, werr};
use crate::i18n::{t, tf};
use crate::navigate::{set_cursor, show_view};
use crate::platform;
use crate::sheet;
use crate::sync;
use crate::view;
use crate::view::model;

pub fn new_on_cursor(app: &Shared, text: Option<&str>) {
    open_quick(app, "add");
    if let Some(t) = text {
        app.borrow().ui.set_quick_text(t.into());
        quick_edited(app, t);
    }
}

pub fn open_quick(app: &Shared, mode: &str) {
    {
        let mut a = app.borrow_mut();
        a.quick_mode = mode.into();
        a.ui.set_quick_kind(mode.split(':').next().unwrap_or(mode).into());
        a.ui.set_day_open(false);
        // The side panel would cover the line (rename from its menu, agy Day #11).
        if a.ui.get_panel_mode() {
            a.ui.set_cals_open(false);
        }
        a.ui.set_quick_open(true);
        if mode == "search" {
            a.ui.set_quick_text(a.search.clone().into());
        }
    }
    let w = app.borrow().ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(20), move || {
        if let Some(ui) = w.upgrade() {
            ui.invoke_focus_quick();
        }
    });
    let t0 = app.borrow().ui.get_quick_text().to_string();
    quick_edited(app, &t0);
}

/// Renaming a calendar uses the quick line (F2, the calendar's menu).
pub fn start_rename(app: &Shared, id: &str, name: &str) {
    app.borrow().ui.set_quick_text(name.into());
    open_quick(app, &format!("rename:{id}"));
}

fn quick_defaults(app: &Shared) -> Defaults {
    let a = app.borrow();
    let time = (view::grid_on(&a) && a.slot_shown)
        .then(|| (to_int::<u8>(a.slot_min / 60), to_int::<u8>(a.slot_min % 60)));
    Defaults {
        date: a.cursor,
        time,
        minutes: to_int::<u32>(a.settings.minutes),
    }
}

/// Adding a CalDAV account asks in the quick line: the address (unless
/// known), the user, then the app password (hidden).
pub fn ask_caldav(app: &Shared, url: &str) {
    if platform::MOBILE {
        return;
    }
    // The quick line is on the main page.
    app.borrow().ui.set_page(SharedString::new());
    app.borrow().ui.set_quick_text(SharedString::new());
    app.borrow().ui.set_quick_secret(false);
    if url.is_empty() {
        open_quick(app, "dav-url");
    } else {
        open_quick(app, &format!("dav-user:{url}"));
    }
}

pub fn quick_edited(app: &Shared, text: &str) {
    let mode = app.borrow().quick_mode.clone();
    app.borrow().ui.set_quick_plain(mode == "add");
    if mode.starts_with("dav-") {
        dav_hint(app, &mode);
        return;
    }
    if app.borrow().quick_mode.starts_with("rename:") {
        let a = app.borrow();
        a.ui.set_quick_chips(model(vec![]));
        a.ui.set_quick_hint(t("Calendar name · Enter keeps · Esc cancels").into());
        return;
    }
    if app.borrow().quick_mode == "search" {
        search_edited(app, text);
        return;
    }
    if text.trim().is_empty() {
        let a = app.borrow();
        a.ui.set_quick_chips(model(vec![]));
        // Touch: no Ctrl key to name.
        let hint = if platform::MOBILE {
            "On {} · Enter adds"
        } else {
            "On {} · Enter adds · Ctrl+E: more"
        };
        a.ui.set_quick_hint(tf(hint, &[&view::day_text(a.cursor)]).into());
        return;
    }
    show_reading(app, text);
}

/// What the line asks for while a CalDAV account is added.
fn dav_hint(app: &Shared, mode: &str) {
    let a = app.borrow();
    a.ui.set_quick_chips(model(vec![]));
    let hint = if mode == "dav-url" {
        t("CalDAV address (https://…) · Enter: next · Esc cancels").to_string()
    } else if let Some(url) = mode.strip_prefix("dav-user:") {
        tf("User name for {} · Enter: next", &[url])
    } else {
        t("App password (hidden; kept in the system keychain) · Enter signs in").to_string()
    };
    a.ui.set_quick_hint(hint.into());
}

fn search_edited(app: &Shared, text: &str) {
    app.borrow_mut().search = text.trim().to_string();
    if app.borrow().settings.view != "list" {
        let prev = app.borrow().settings.view.clone();
        app.borrow_mut().search_prev_view = Some(prev);
        show_view(app, "list");
    }
    view::refresh_header(app);
    view::refresh_list(app);
    app.borrow().ui.set_quick_chips(model(vec![]));
    app.borrow()
        .ui
        .set_quick_hint(t("Search: titles and places · Esc clears").into());
}

/// The chips: what the line was read as.
fn show_reading(app: &Shared, text: &str) {
    let d = quick_defaults(app);
    let q = quick::parse(text, civil_now(), &d);
    let h24 = app.borrow().shared.h24;
    let when = match (q.start, q.end) {
        (Moment::Day(a), Moment::Day(b)) if b.days() - a.days() > 1 => {
            format!("{} – {}", view::day_text(a), view::day_text(b.add_days(-1)))
        }
        (Moment::Day(a), _) => format!("{} · {}", view::day_text(a), t("All day")),
        (Moment::At(a), Moment::At(b)) => format!(
            "{} {}–{}",
            view::day_text(a.date),
            view::hm(a.h, a.m, h24),
            view::hm(b.h, b.m, h24)
        ),
        _ => String::new(),
    };
    let mut chips = vec![QuickChip {
        kind: "when".into(),
        text: when.into(),
        alt: false,
    }];
    for alt in &q.alts {
        if let Moment::At(w) = alt {
            chips.push(QuickChip {
                kind: "alt".into(),
                text: format!("↓ {}", view::hm(w.h, w.m, h24)).into(),
                alt: true,
            });
        }
    }
    if let Some(c) = &q.cal {
        let known = app.borrow().store.find_cal(c).map(|x| x.name.clone());
        let label = match known {
            Some(n) => format!("@{n}"),
            None => tf("@{} (new calendar)", &[c]),
        };
        chips.push(QuickChip {
            kind: "cal".into(),
            text: label.into(),
            alt: false,
        });
    }
    for tg in &q.tags {
        chips.push(QuickChip {
            kind: "tag".into(),
            text: format!("#{tg}").into(),
            alt: false,
        });
    }
    let a = app.borrow();
    a.ui.set_quick_chips(model(chips));
    a.ui.set_quick_hint(if q.title.is_empty() {
        t("Then a title").into()
    } else {
        format!("“{}”", q.title).into()
    });
}

/// Removes what a chip read: its words become title text in quotes.
pub fn quick_chip(app: &Shared, i: i32) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let kind = app
        .borrow()
        .ui
        .get_quick_chips()
        .row_data(to_index(i))
        .map(|c| c.kind.to_string())
        .unwrap_or_default();
    if kind == "alt" {
        // The other reading: write the hour as 24-hour time.
        if let Some(Moment::At(w)) = q.alts.first() {
            let spans: Vec<_> = q
                .chips
                .iter()
                .filter(|(c, _)| *c == quick::Chip::When)
                .flat_map(|(_, r)| r.clone())
                .collect();
            let new = replace_spans(&text, &spans, &format!("{} {:02}:{:02}", w.date, w.h, w.m));
            app.borrow().ui.set_quick_text(new.clone().into());
            quick_edited(app, &new);
        }
        return;
    }
    let want = match kind.as_str() {
        "when" => vec![quick::Chip::When, quick::Chip::Span],
        "cal" => q
            .chips
            .iter()
            .filter(|(c, _)| matches!(c, quick::Chip::Cal(_)))
            .map(|(c, _)| c.clone())
            .collect(),
        "tag" => {
            let label = app
                .borrow()
                .ui
                .get_quick_chips()
                .row_data(to_index(i))
                .map(|c| c.text.trim_start_matches('#').to_string())
                .unwrap_or_default();
            q.chips
                .iter()
                .filter(|(c, _)| matches!(c, quick::Chip::Tag(n) if *n == label))
                .map(|(c, _)| c.clone())
                .take(1)
                .collect()
        }
        _ => vec![],
    };
    let spans: Vec<std::ops::Range<usize>> = q
        .chips
        .iter()
        .filter(|(c, _)| want.contains(c))
        .flat_map(|(_, r)| r.clone())
        .collect();
    let mut out = text.clone();
    let mut sorted = spans.clone();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in sorted {
        let piece = text[r.clone()].trim_start_matches(['@', '#']).to_string();
        out.replace_range(r, &format!("\"{piece}\""));
    }
    app.borrow().ui.set_quick_text(out.clone().into());
    quick_edited(app, &out);
}

fn replace_spans(text: &str, spans: &[std::ops::Range<usize>], with: &str) -> String {
    let rest = glasslet_cal_core::when::cut(text, spans);
    format!("{with} {rest}").trim().to_string()
}

pub fn quick_done(app: &Shared, ok: bool) {
    let mode = app.borrow().quick_mode.clone();
    if mode.starts_with("dav-") {
        dav_done(app, &mode, ok);
        return;
    }
    if let Some(cal) = mode.strip_prefix("rename:") {
        rename_done(app, cal, ok);
        return;
    }
    if mode == "search" {
        search_done(app, ok);
        return;
    }
    if !ok {
        // Esc: closes; the text stays for next time (§4).
        app.borrow().ui.set_quick_open(false);
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    add_event(app);
}

fn dav_done(app: &Shared, mode: &str, ok: bool) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let next = if !ok || text.trim().is_empty() {
        None
    } else if mode == "dav-url" {
        Some(format!("dav-user:{}", text.trim()))
    } else if let Some(url) = mode.strip_prefix("dav-user:") {
        Some(format!("dav-pw:{url}\n{}", text.trim()))
    } else {
        if let Some((url, user)) = mode
            .strip_prefix("dav-pw:")
            .and_then(|r| r.split_once('\n'))
        {
            sync::add_caldav(app, url.to_string(), user.to_string(), text.clone());
        }
        None
    };
    {
        let a = app.borrow();
        a.ui.set_quick_text(SharedString::new());
        a.ui.set_quick_secret(next.as_deref().is_some_and(|n| n.starts_with("dav-pw:")));
    }
    if let Some(n) = next {
        open_quick(app, &n);
    } else {
        let mut a = app.borrow_mut();
        a.quick_mode = "add".into();
        a.ui.set_quick_kind("add".into());
        a.ui.set_quick_open(false);
        a.ui.invoke_focus_keys();
    }
}

fn rename_done(app: &Shared, cal: &str, ok: bool) {
    let name = app.borrow().ui.get_quick_text().trim().to_string();
    if ok && !name.is_empty() {
        let r = app.borrow_mut().store.cal_rename(cal, &name);
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
    }
    {
        let mut a = app.borrow_mut();
        a.quick_mode = "add".into();
        a.ui.set_quick_kind("add".into());
        a.ui.set_quick_text(SharedString::new());
        a.ui.set_quick_open(false);
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

fn search_done(app: &Shared, ok: bool) {
    if ok {
        app.borrow().ui.invoke_focus_keys();
    } else {
        let empty = app.borrow().search.is_empty();
        if empty {
            app.borrow().ui.set_quick_open(false);
            app.borrow().ui.invoke_focus_keys();
            // Back to the view before the search (§11).
            let prev = app.borrow_mut().search_prev_view.take();
            if let Some(v) = prev {
                show_view(app, &v);
            }
            app.borrow_mut().quick_mode = "add".into();
            app.borrow().ui.set_quick_kind("add".into());
        } else {
            app.borrow_mut().search.clear();
            app.borrow().ui.set_quick_text(SharedString::new());
            quick_edited(app, "");
        }
    }
    view::refresh_all(app);
}

/// Enter: the line becomes an event.
fn add_event(app: &Shared) {
    let text = app.borrow().ui.get_quick_text().to_string();
    if text.trim().is_empty() {
        return;
    }
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let now = now_ms();
    let cal = match calendar_for(app, q.cal.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            app.borrow_mut().toast(&werr(&e), 1, "");
            return;
        }
    };
    let ev = event_of(app, &q);
    let r = app.borrow_mut().store.create(&cal, ev, now);
    match r {
        Ok(uid) => {
            {
                let mut a = app.borrow_mut();
                let uid = key_of(&a, &uid);
                a.push_undo(Undo::Created { uid: uid.clone() });
                a.sel = Some(uid);
                a.ui.set_quick_text(SharedString::new());
                a.toast(
                    &tf("Added on {}", &[&view::day_text(q.start.date())]),
                    0,
                    "undo",
                );
            }
            set_cursor(app, q.start.date());
            quick_edited(app, "");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
}

/// The calendar a line names (made when it is new), else the default one.
fn calendar_for(app: &Shared, name: Option<&str>) -> Result<String, WriteError> {
    let found = name.and_then(|c| app.borrow().store.find_cal(c).map(|x| x.id.clone()));
    match (name, found) {
        (_, Some(id)) => Ok(id),
        (Some(name), None) => app.borrow_mut().store.cal_add(name, "azalea"),
        (None, None) => app.borrow_mut().store.ensure_calendar(t("My events")),
    }
}

/// The event a line was read as, with the default reminder.
fn event_of(app: &Shared, q: &quick::Quick) -> Event {
    let zone = if matches!(q.start, Moment::Day(_)) {
        Zone::Floating
    } else {
        Zone::system()
    };
    let mut ev = Event::new(
        "",
        if q.title.is_empty() {
            t("(No title)")
        } else {
            &q.title
        },
        q.start,
        q.end,
        zone,
    );
    ev.tags.clone_from(&q.tags);
    let remind = app.borrow().settings.remind.clone();
    if let Some(r) = glasslet_day_core::Remind::parse(&remind)
        .filter(|_| !remind.is_empty() && matches!(q.start, Moment::At(_)))
    {
        ev.reminders = vec![r];
    }
    ev
}

pub fn quick_to_sheet(app: &Shared) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let cal = q
        .cal
        .as_ref()
        .and_then(|c| app.borrow().store.find_cal(c).map(|x| x.id.clone()));
    {
        let a = app.borrow();
        a.ui.set_quick_open(false);
        a.ui.set_quick_text(SharedString::new());
    }
    sheet::open_new(app, q.start, Some(q.end), &q.title, cal);
}
