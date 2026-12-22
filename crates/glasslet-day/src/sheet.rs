//! The event sheet (DAY-DESIGN §5): saves as you go, asks "this one / all"
//! for a repeat, and keeps what was typed when a write fails.

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::{Freq, LeapMode, LunarRule, Rule};
use glasslet_day_core::event::{Event, Moment, Remind};
use glasslet_day_core::expand;
use glasslet_day_core::store::{Change, Scope, WriteError};
use glasslet_day_core::time::{Wall, Zone};
use glasslet_num::to_int;

use slint::ComponentHandle;

use crate::app::{Shared, Undo};
use crate::i18n::{lang, t, tf};
use crate::view::{self, day_text_y, hm, model};
use crate::{DayWindow, PickChip};

/// How the event being edited repeats.
#[derive(Clone, Debug, Default)]
pub struct Repeat {
    pub on: bool,
    pub rule: Option<Rule>,
    pub lunar: Option<LunarRule>,
    /// The rule is kept as another app wrote it.
    pub read_only: bool,
}

/// The event being edited.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub open: bool,
    /// The series (None: not made yet).
    pub uid: Option<String>,
    /// The occurrence opened (a repeat).
    pub rid: Option<String>,
    pub repeat: Repeat,
    pub cal: String,
    pub title: String,
    pub start: Option<Moment>,
    pub end: Option<Moment>,
    pub zone: Option<Zone>,
    pub reminders: Vec<Remind>,
    pub place: String,
    pub note: String,
    pub tags: String,
    pub links: Vec<String>,
    /// Waiting for "this one / all".
    pub pending: Option<Change>,
    /// Chosen once per opening.
    pub scope: Option<Scope>,
    /// The last write failed (kept, retried).
    pub unsaved: Option<Change>,
    pub conflict: bool,
    pub state: String,
    /// The file as this sheet last saw it (a change outside is noticed even
    /// after the window reloaded, CONTRACT §10.1).
    pub base_seen: Option<glasslet_day_core::store::Seen>,
}

fn start_of(d: &Draft) -> Moment {
    d.start.unwrap_or(Moment::Day(view::today()))
}

fn end_of(d: &Draft) -> Moment {
    d.end.unwrap_or(match start_of(d) {
        Moment::Day(x) => Moment::Day(x.add_days(1)),
        Moment::At(w) => Moment::At(w.add_secs(3600)),
    })
}

/// Opens a new event's sheet with the given start and title (made on the
/// first change).
pub fn open_new(
    app: &Shared,
    start: Moment,
    end: Option<Moment>,
    title: &str,
    cal: Option<String>,
) {
    new_draft(app, start, end, title, cal, true);
    // Made on the first change, Enter in the title, or "Create" (§5, §19).
    show(app);
}

/// Makes a new event at once without opening the sheet (the quick-create
/// card's Save): the sheet's own path, so the default reminder, the zone
/// and the calendar fallback are the same.
/// The open sheet (if any) is left as it is; a write error comes back (the
/// card stays open and says so).
pub fn create_from(
    app: &Shared,
    start: Moment,
    end: Moment,
    title: &str,
    cal: Option<String>,
) -> Result<String, WriteError> {
    let d = draft_for(&app.borrow(), start, Some(end), title, cal, false);
    let uid = store_new(app, &d)?;
    app.borrow_mut()
        .push_undo(Undo::Created { uid: uid.clone() });
    Ok(uid)
}

fn new_draft(
    app: &Shared,
    start: Moment,
    end: Option<Moment>,
    title: &str,
    cal: Option<String>,
    open: bool,
) {
    let d = draft_for(&app.borrow(), start, end, title, cal, open);
    app.borrow_mut().draft = d;
}

/// A new event's draft: the default calendar, length, zone and reminder.
fn draft_for(
    a: &crate::app::App,
    start: Moment,
    end: Option<Moment>,
    title: &str,
    cal: Option<String>,
    open: bool,
) -> Draft {
    let cal = cal
        .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
        .unwrap_or_default();
    let mins = a.settings.minutes;
    let end = end.unwrap_or(match start {
        Moment::Day(d) => Moment::Day(d.add_days(1)),
        Moment::At(w) => Moment::At(w.add_secs(mins * 60)),
    });
    let remind = Remind::parse(&a.settings.remind).filter(|_| !a.settings.remind.is_empty());
    Draft {
        open,
        cal,
        title: title.to_string(),
        start: Some(start),
        end: Some(end),
        zone: Some(if matches!(start, Moment::Day(_)) {
            Zone::Floating
        } else {
            Zone::system()
        }),
        reminders: remind.into_iter().collect(),
        ..Draft::default()
    }
}

/// Opens an event or occurrence (`uid[@rid]`).
pub fn open_id(app: &Shared, id: &str) -> bool {
    let draft = {
        let a = app.borrow();
        let Ok((it, rid)) = a.store.resolve(id) else {
            return false;
        };
        let ev = &it.event;
        let occ = rid.as_deref().and_then(|r| expand::find(ev, r));
        let (start, end, title, place, note) = match &occ {
            Some(o) if o.changed => {
                let x = ev
                    .overrides
                    .iter()
                    .find(|x| x.rid.rid() == *rid.as_ref().unwrap_or(&String::new()));
                (
                    o.start,
                    o.end,
                    o.title.clone(),
                    o.location.clone(),
                    x.map(|x| x.note.clone()).unwrap_or_default(),
                )
            }
            Some(o) => (
                o.start,
                o.end,
                o.title.clone(),
                o.location.clone(),
                ev.note.clone(),
            ),
            None => (
                ev.start,
                ev.end,
                ev.title.clone(),
                ev.location.clone(),
                ev.note.clone(),
            ),
        };
        Draft {
            open: true,
            uid: Some(glasslet_day_core::store::key(&it.cal, &ev.uid)),
            rid: if ev.recurring() {
                rid.or_else(|| occ.as_ref().and_then(|o| o.rid.clone()))
            } else {
                None
            },
            repeat: Repeat {
                on: ev.recurring(),
                rule: ev.rule.clone(),
                lunar: ev.lunar.clone(),
                read_only: ev.read_only(),
            },
            cal: it.cal.clone(),
            title,
            start: Some(start),
            end: Some(end),
            zone: Some(ev.zone.clone()),
            reminders: ev.reminders.clone(),
            place,
            note,
            tags: ev.tags.join(", "),
            links: ev.links.clone(),
            base_seen: Some(it.seen),
            ..Draft::default()
        }
    };
    app.borrow_mut().draft = draft;
    show(app);
    true
}

/// Writes the sheet's fields into the window.
pub fn show(app: &Shared) {
    let a = app.borrow();
    let ui = &a.ui;
    let d = &a.draft;
    let h24 = a.shared.h24;
    let start = start_of(d);
    let end = end_of(d);
    ui.set_sheet_heading(if d.uid.is_none() {
        t("New event").into()
    } else if d.repeat.on && d.rid.is_some() {
        t("Event (repeats)").into()
    } else {
        t("Event").into()
    });
    if ui.get_s_title() != d.title.as_str() {
        ui.set_s_title(d.title.clone().into());
    }
    ui.set_s_all_day(matches!(start, Moment::Day(_)));
    ui.set_s_start_date(day_text_y(start.date()).into());
    let last_day = match end {
        Moment::Day(x) => x.add_days(-1).max(start.date()),
        Moment::At(w) => w.date,
    };
    ui.set_s_end_date(day_text_y(last_day).into());
    show_times(ui, start, end, h24);
    let cals: Vec<PickChip> = a
        .store
        .cals
        .iter()
        .map(|c| PickChip {
            id: c.id.clone().into(),
            label: c.name.clone().into(),
            on: c.id == d.cal,
            accent: view::accent(ui, &c.tint),
        })
        .collect();
    ui.set_s_cals(model(cals));
    ui.set_s_repeat(repeat_text(d).into());
    ui.set_s_repeat_locked(d.repeat.read_only || (d.repeat.on && d.scope == Some(Scope::This)));
    ui.set_s_reminds(model(remind_chips(d, matches!(start, Moment::Day(_)))));
    // A phone posts its own reminders: no Clock to ask about.
    let clock_off = !crate::platform::MOBILE
        && !d.reminders.is_empty()
        && !a.scratch_clock_ok
        && !glasslet_shell::instance::running(&a.clock_state);
    ui.set_s_remind_note(if clock_off {
        t("Clock is not running, so it will not ring").into()
    } else {
        slint::SharedString::default()
    });
    show_texts(ui, d);
    ui.set_s_scope(d.pending.is_some());
    ui.set_s_conflict(d.conflict);
    ui.set_s_unsaved(d.unsaved.is_some());
    ui.set_s_state(d.state.clone().into());
    ui.set_s_is_new(d.uid.is_none());
    ui.set_s_can_todo(a.todo.available() && d.uid.is_some());
    if d.open && !ui.get_sheet_open() {
        ui.set_sheet_open(true);
        ui.set_day_open(false);
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
            if let Some(ui) = w.upgrade() {
                ui.invoke_focus_sheet();
            }
        });
    }
}

/// The start and end times and the length chips (nothing for an all-day event).
fn show_times(ui: &DayWindow, start: Moment, end: Moment, h24: bool) {
    let (Moment::At(from), Moment::At(to)) = (start, end) else {
        return;
    };
    ui.set_s_start_time(hm(from.h, from.m, h24).into());
    ui.set_s_end_time(hm(to.h, to.m, h24).into());
    let len = (to.secs() - from.secs()) / 60;
    let lens = [("30", "30m"), ("60", "1h"), ("120", "2h")];
    let chips: Vec<PickChip> = lens
        .iter()
        .map(|(id, label)| PickChip {
            id: (*id).into(),
            label: if lang() == "ko" {
                label.replace('m', "분").replace('h', "시간").into()
            } else {
                (*label).into()
            },
            on: len.to_string() == *id,
            accent: slint::Color::default(),
        })
        .collect();
    ui.set_s_lengths(model(chips));
}

/// The reminder choices, with any other reminder the event has.
fn remind_chips(d: &Draft, all_day: bool) -> Vec<PickChip> {
    let opts: Vec<(Remind, &str)> = if all_day {
        vec![
            (
                Remind::DayAt {
                    days: 0,
                    h: 9,
                    m: 0,
                },
                "That day 9am",
            ),
            (
                Remind::DayAt {
                    days: 1,
                    h: 9,
                    m: 0,
                },
                "Day before 9am",
            ),
        ]
    } else {
        vec![
            (Remind::Before(0), "At start"),
            (Remind::Before(10), "10 min before"),
            (Remind::Before(60), "1 hour before"),
            (
                Remind::DayAt {
                    days: 1,
                    h: 9,
                    m: 0,
                },
                "Day before 9am",
            ),
        ]
    };
    let mut chips: Vec<PickChip> = vec![PickChip {
        id: "none".into(),
        label: t("None").into(),
        on: d.reminders.is_empty(),
        accent: slint::Color::default(),
    }];
    chips.extend(opts.iter().map(|(r, l)| PickChip {
        id: r.text().into(),
        label: t(l).into(),
        on: d.reminders.contains(r),
        accent: slint::Color::default(),
    }));
    for r in d
        .reminders
        .iter()
        .filter(|r| !opts.iter().any(|(o, _)| o == *r))
    {
        chips.push(PickChip {
            id: r.text().into(),
            label: r.text().into(),
            on: true,
            accent: slint::Color::default(),
        });
    }
    chips
}

/// The place, note, tags and links; a field that is the same keeps its cursor.
fn show_texts(ui: &DayWindow, d: &Draft) {
    if ui.get_s_place() != d.place.as_str() {
        ui.set_s_place(d.place.clone().into());
    }
    if ui.get_s_note() != d.note.as_str() {
        ui.set_s_note(d.note.clone().into());
    }
    if ui.get_s_tags() != d.tags.as_str() {
        ui.set_s_tags(d.tags.clone().into());
    }
    ui.set_s_links(if d.links.is_empty() {
        slint::SharedString::default()
    } else {
        format!("{}: {}", t("Links"), d.links.join(", ")).into()
    });
}

/// "매주 목" / "음력 매년 3.15" / "반복 안 함".
pub fn repeat_text(d: &Draft) -> String {
    if let Some(l) = &d.repeat.lunar {
        let lp = if l.leap == LeapMode::Both {
            t(" (leap months too)")
        } else {
            ""
        };
        return match l.month {
            Some(m) => {
                tf(
                    "Lunar, every year {}.{}",
                    &[&m.to_string(), &l.day.to_string()],
                ) + lp
            }
            None => tf("Lunar, every month on {}", &[&l.day.to_string()]) + lp,
        };
    }
    match &d.repeat.rule {
        Some(r) => r.describe(lang()),
        None if d.repeat.read_only => t("Repeats (rule kept as imported)").into(),
        None => t("Does not repeat").into(),
    }
}

/// The repeat choices for the start day (a pop-up menu).
pub fn repeat_choices(app: &Shared) -> Vec<(String, String)> {
    let a = app.borrow();
    let s = start_of(&a.draft).date();
    let wd = view::wd_name(s.weekday());
    let mut v = vec![
        ("none".to_string(), t("Does not repeat").to_string()),
        ("daily".into(), t("Every day").into()),
        ("weekdays".into(), t("Every weekday (Mon–Fri)").into()),
        ("weekly".into(), tf("Every week on {}", &[wd])),
        (
            "monthly".into(),
            tf("Every month on the {}", &[&s.d.to_string()]),
        ),
        (
            "yearly".into(),
            tf("Every year on {}", &[&format!("{}/{}", s.m, s.d)]),
        ),
    ];
    if let Some(l) = glasslet_cal_core::lunar::to_lunar(s).filter(|l| !l.leap) {
        v.push((
            "lunar".into(),
            tf(
                "Lunar, every year {}.{}",
                &[&l.month.to_string(), &l.day.to_string()],
            ),
        ));
    }
    v
}

pub fn set_repeat(app: &Shared, id: &str) {
    let s = start_of(&app.borrow().draft).date();
    let mut ch = Change::default();
    match id {
        "none" => {
            ch.rule = Some(None);
            ch.lunar = Some(None);
        }
        "daily" => ch.rule = Some(Some(Rule::daily())),
        "weekdays" => ch.rule = Some(Some(Rule::weekly(&[0, 1, 2, 3, 4]))),
        "weekly" => ch.rule = Some(Some(Rule::weekly(&[s.weekday()]))),
        "monthly" => {
            let mut r = Rule::daily();
            r.freq = Freq::Monthly;
            r.by_month_day = vec![to_int::<i8>(s.d)];
            ch.rule = Some(Some(r));
        }
        "yearly" => {
            let mut r = Rule::daily();
            r.freq = Freq::Yearly;
            r.by_month = vec![s.m];
            r.by_month_day = vec![to_int::<i8>(s.d)];
            ch.rule = Some(Some(r));
        }
        "lunar" => {
            let Some(l) = glasslet_cal_core::lunar::to_lunar(s) else {
                return;
            };
            ch.lunar = Some(Some(LunarRule {
                month: Some(l.month),
                day: l.day,
                leap: LeapMode::Normal,
            }));
            ch.rule = Some(None);
        }
        _ => return,
    }
    {
        let mut a = app.borrow_mut();
        if let Some(r) = &ch.rule {
            a.draft.repeat.rule.clone_from(r);
        }
        if let Some(l) = &ch.lunar {
            a.draft.repeat.lunar.clone_from(l);
            if l.is_some() {
                a.draft.repeat.rule = None;
            }
        }
        a.draft.repeat.on = a.draft.repeat.rule.is_some() || a.draft.repeat.lunar.is_some();
    }
    // The repeat belongs to the series.
    commit_scoped(app, ch, Some(Scope::All));
}

/// One change from the sheet: made, asked about, or written.
pub fn commit(app: &Shared, ch: Change) {
    commit_scoped(app, ch, None);
}

fn commit_scoped(app: &Shared, ch: Change, force: Option<Scope>) {
    let (uid, rid, recurring, scope) = {
        let a = app.borrow();
        (
            a.draft.uid.clone(),
            a.draft.rid.clone(),
            a.draft.repeat.on,
            a.draft.scope,
        )
    };
    let Some(uid) = uid else {
        create(app);
        return;
    };
    let scope = force.or(scope);
    let scope = match (recurring && rid.is_some(), scope) {
        (false, _) => Scope::All,
        (true, Some(s)) => s,
        (true, None) => {
            // Ask first; keep the change (§5: the sheet stays until answered).
            let mut a = app.borrow_mut();
            let merged = merge(a.draft.pending.take().unwrap_or_default(), ch);
            a.draft.pending = Some(merged);
            a.draft.state = t("Choose which ones, then it is saved").into();
            drop(a);
            show(app);
            let w = app.borrow().ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(20), move || {
                if let Some(ui) = w.upgrade() {
                    ui.invoke_focus_scope();
                }
            });
            return;
        }
    };
    let id = match (&rid, scope) {
        (Some(r), Scope::This) => format!("{uid}@{r}"),
        _ => uid.clone(),
    };
    write(app, &id, scope, ch);
}

pub fn merge(mut a: Change, b: Change) -> Change {
    macro_rules! m {
        ($($f:ident),*) => { $( if b.$f.is_some() { a.$f = b.$f; } )* };
    }
    m!(
        title, start, end, zone, location, note, rule, lunar, reminders, tags, links
    );
    a
}

/// Writes with undo; a failed write stays in the sheet.
fn write(app: &Shared, id: &str, scope: Scope, ch: Change) {
    let now = glasslet_shell::time::now_ms();
    let uid = glasslet_shell::id::split(id).0.to_string();
    let before = app.borrow().store.text_of(&uid);
    let expect = app.borrow().draft.base_seen;
    let r = app
        .borrow_mut()
        .store
        .edit_expect(id, scope, &ch, expect, now);
    match r {
        Ok(_) => {
            let mut a = app.borrow_mut();
            let after = a.store.seen_of(&uid);
            if let Some(text) = before {
                a.push_undo(Undo::Text {
                    uid: uid.clone(),
                    text,
                    after,
                });
            }
            a.draft.base_seen = after;
            a.draft.unsaved = None;
            a.draft.state = t("Saved").into();
        }
        Err(WriteError::Changed(_)) => {
            let mut a = app.borrow_mut();
            a.draft.conflict = true;
            let prev = a.draft.unsaved.take().unwrap_or_default();
            a.draft.unsaved = Some(merge(prev, ch));
            a.draft.state = t("Not saved").into();
        }
        Err(e) => {
            let mut a = app.borrow_mut();
            let prev = a.draft.unsaved.take().unwrap_or_default();
            a.draft.unsaved = Some(merge(prev, ch));
            a.draft.state = format!("{} ({e})", t("Not saved"));
        }
    }
    show(app);
    view::refresh_all(app);
}

/// Writes a new event from a draft (its calendar, else "My events").
fn store_new(app: &Shared, d: &Draft) -> Result<String, WriteError> {
    let now = glasslet_shell::time::now_ms();
    let mut a = app.borrow_mut();
    let mut ev = Event::new(
        "",
        if d.title.trim().is_empty() {
            t("(No title)")
        } else {
            d.title.trim()
        },
        start_of(d),
        end_of(d),
        d.zone.clone().unwrap_or(Zone::Floating),
    );
    ev.rule.clone_from(&d.repeat.rule);
    ev.lunar.clone_from(&d.repeat.lunar);
    ev.reminders.clone_from(&d.reminders);
    ev.location.clone_from(&d.place);
    ev.note.clone_from(&d.note);
    ev.tags = split_tags(&d.tags);
    ev.links.clone_from(&d.links);
    let cal = if a.store.cal(&d.cal).is_some() {
        d.cal.clone()
    } else {
        a.store.ensure_calendar(t("My events"))?
    };
    a.store.create(&cal, ev, now)
}

/// Makes the event from the draft (its first change).
fn create(app: &Shared) {
    let d = app.borrow().draft.clone();
    // The store's borrow ends before `fail` (it shows the sheet).
    let r = store_new(app, &d);
    match r {
        Ok(uid) => {
            let mut a = app.borrow_mut();
            let uid = crate::app::key_of(&a, &uid);
            a.draft.uid = Some(uid.clone());
            a.draft.base_seen = a.store.seen_of(&uid);
            a.draft.cal = a
                .store
                .item(&uid)
                .map(|i| i.cal.clone())
                .unwrap_or_default();
            a.draft.state = t("Saved").into();
            a.draft.unsaved = None;
            a.push_undo(Undo::Created { uid });
        }
        Err(e) => return fail(app, &e),
    }
    show(app);
    view::refresh_all(app);
}

fn fail(app: &Shared, e: &WriteError) {
    {
        let mut a = app.borrow_mut();
        a.draft.unsaved = Some(Change::default());
        a.draft.state = format!("{} ({e})", t("Not saved"));
    }
    show(app);
}

pub fn split_tags(s: &str) -> Vec<String> {
    s.split([',', '#'])
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// A text field changed: written after a pause (500 ms, §5).
pub fn edited(app: &Shared, field: &str, value: &str) {
    {
        let mut a = app.borrow_mut();
        match field {
            "title" => a.draft.title = value.to_string(),
            "place" => a.draft.place = value.to_string(),
            "note" => a.draft.note = value.to_string(),
            "tags" => a.draft.tags = value.to_string(),
            _ => return,
        }
        a.draft.state = t("Editing…").into();
        a.sheet_dirty.insert(field.to_string());
    }
    let weak = std::rc::Rc::downgrade(app);
    let timer = app.borrow().sheet_timer.clone();
    timer.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(500),
        move || {
            if let Some(app) = weak.upgrade() {
                flush(&app);
            }
        },
    );
    app.borrow().ui.set_s_state(t("Editing…").into());
}

/// Writes the text fields typed since the last write.
pub fn flush(app: &Shared) {
    let ch = {
        let mut a = app.borrow_mut();
        a.sheet_timer.stop();
        let dirty: Vec<String> = a.sheet_dirty.drain().collect();
        if dirty.is_empty() {
            return;
        }
        let d = &a.draft;
        let mut ch = Change::default();
        for f in dirty {
            match f.as_str() {
                "title" => {
                    ch.title = Some(if d.title.trim().is_empty() {
                        t("(No title)").into()
                    } else {
                        d.title.trim().to_string()
                    });
                }
                "place" => ch.location = Some(d.place.clone()),
                "note" => ch.note = Some(d.note.clone()),
                "tags" => ch.tags = Some(split_tags(&d.tags)),
                _ => {}
            }
        }
        ch
    };
    commit(app, ch);
}

/// The end that keeps the length when the start goes from `start` to `to`.
fn end_after(start: Moment, end: Moment, to: Moment) -> Moment {
    let len = match (start, end) {
        (Moment::At(x), Moment::At(y)) => y.secs() - x.secs(),
        (Moment::Day(x), Moment::Day(y)) => (y.days() - x.days()) * 86_400,
        _ => 3600,
    };
    match to {
        Moment::Day(d) => Moment::Day(d.add_days((len / 86_400).max(1))),
        Moment::At(w) => Moment::At(w.add_secs(len.max(0))),
    }
}

/// The end for a picked one: a day is shown inclusive, a time not after the
/// start is the next day's.
fn end_from(start: Moment, picked: Moment) -> Moment {
    match (picked, start) {
        (Moment::Day(d), Moment::Day(x)) => Moment::Day(d.max(x).add_days(1)),
        (Moment::At(w), Moment::At(x)) if w <= x => Moment::At(Wall {
            date: w.date.add_days(1),
            ..w
        }),
        (m, _) => m,
    }
}

/// Sets the start (keeping the length) or the end.
pub fn set_time(app: &Shared, which: &str, m: Moment) {
    let ch = {
        let mut a = app.borrow_mut();
        let start = start_of(&a.draft);
        let end = end_of(&a.draft);
        let mut ch = Change::default();
        let new_end = if which == "start" {
            a.draft.start = Some(m);
            ch.start = Some(m);
            end_after(start, end, m)
        } else {
            end_from(start, m)
        };
        a.draft.end = Some(new_end);
        ch.end = Some(new_end);
        ch
    };
    commit(app, ch);
}

pub fn toggle_all_day(app: &Shared) {
    let (s, mins) = {
        let a = app.borrow();
        (start_of(&a.draft), a.settings.minutes)
    };
    let (ns, ne, z) = match s {
        Moment::At(w) => (
            Moment::Day(w.date),
            Moment::Day(w.date.add_days(1)),
            Zone::Floating,
        ),
        Moment::Day(d) => {
            let w = Wall::new(d, 9, 0);
            (
                Moment::At(w),
                Moment::At(w.add_secs(mins * 60)),
                Zone::system(),
            )
        }
    };
    {
        let mut a = app.borrow_mut();
        a.draft.start = Some(ns);
        a.draft.end = Some(ne);
        a.draft.zone = Some(z.clone());
        // Reminders of the other kind do not fit.
        a.draft.reminders.clear();
    }
    // Zone and reminders belong to the series: all of it (§16).
    commit_scoped(
        app,
        Change {
            start: Some(ns),
            end: Some(ne),
            zone: Some(z),
            reminders: Some(Vec::new()),
            ..Change::default()
        },
        Some(Scope::All),
    );
}

pub fn set_length(app: &Shared, mins: i64) {
    let s = start_of(&app.borrow().draft);
    if let Moment::At(w) = s {
        let e = Moment::At(w.add_secs(mins * 60));
        app.borrow_mut().draft.end = Some(e);
        commit(
            app,
            Change {
                end: Some(e),
                ..Change::default()
            },
        );
    }
}

pub fn toggle_remind(app: &Shared, id: &str) {
    let list = {
        let mut a = app.borrow_mut();
        if id == "none" {
            a.draft.reminders.clear();
        } else if let Some(r) = Remind::parse(id) {
            if let Some(p) = a.draft.reminders.iter().position(|x| *x == r) {
                a.draft.reminders.remove(p);
            } else {
                a.draft.reminders.push(r);
                a.draft.reminders.sort();
            }
        }
        a.draft.reminders.clone()
    };
    commit_scoped(
        app,
        Change {
            reminders: Some(list),
            ..Change::default()
        },
        Some(Scope::All),
    );
}

pub fn set_cal(app: &Shared, cal: &str) {
    let uid = {
        let mut a = app.borrow_mut();
        a.draft.cal = cal.to_string();
        a.draft.uid.clone()
    };
    if let Some(uid) = uid {
        let now = glasslet_shell::time::now_ms();
        let from = app
            .borrow()
            .store
            .item(&uid)
            .map(|i| i.cal.clone())
            .unwrap_or_default();
        let r = app.borrow_mut().store.move_to_cal(&uid, cal, now);
        match r {
            Ok(()) => {
                let mut a = app.borrow_mut();
                // Its key names the new calendar now.
                let uid = a.store.in_cal(&uid, cal);
                // The sheet's view of the file is the moved one now.
                a.draft.base_seen = a.store.seen_of(&uid);
                a.draft.uid = Some(uid.clone());
                a.push_undo(Undo::Moved { uid, cal: from });
            }
            Err(e) => {
                // Back to the calendar it is in.
                let mut a = app.borrow_mut();
                a.draft.cal = from;
                a.toast(&crate::app::werr(&e), 1, "");
            }
        }
    }
    show(app);
    view::refresh_all(app);
}

/// The sheet's event or occurrence (`uid[@rid]`), once it is made.
pub fn draft_id(app: &Shared) -> Option<String> {
    let a = app.borrow();
    match (&a.draft.uid, &a.draft.rid) {
        (Some(u), Some(r)) => Some(format!("{u}@{r}")),
        (Some(u), None) => Some(u.clone()),
        _ => None,
    }
}

/// The scope row's answer.
pub fn scope(app: &Shared, s: Option<Scope>) {
    let pending = {
        let mut a = app.borrow_mut();
        let p = a.draft.pending.take();
        if s.is_some() {
            a.draft.scope = s;
        }
        p
    };
    match (s, pending) {
        (Some(_), Some(ch)) => commit(app, ch),
        (None, Some(_)) => {
            // Cancel: the sheet shows the saved values again.
            if let Some(id) = draft_id(app) {
                open_id(app, &id);
            }
        }
        _ => show(app),
    }
}

/// Makes a new event now ("Create", Enter in its title).
pub fn create_now(app: &Shared) {
    let new = app.borrow().draft.uid.is_none();
    if new {
        app.borrow_mut().sheet_dirty.clear();
        commit(app, Change::default());
    }
}

/// Closes the sheet (everything is already written, §5).
pub fn close(app: &Shared) {
    flush(app);
    let waiting = app.borrow().draft.pending.is_some();
    if waiting {
        // The repeat's question first: the sheet stays (§5).
        app.borrow().ui.set_s_scope(true);
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.draft.open = false;
        a.ui.set_sheet_open(false);
        let saved = a.draft.uid.clone();
        if let Some(uid) = saved {
            a.sel = Some(match &a.draft.rid {
                Some(r) => format!("{uid}@{r}"),
                None => uid,
            });
        }
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

/// The date the sheet's start shows (for the date picker).
pub fn start_date(app: &Shared) -> Date {
    start_of(&app.borrow().draft).date()
}

pub fn end_date(app: &Shared) -> Date {
    let a = app.borrow();
    match end_of(&a.draft) {
        Moment::Day(d) => d.add_days(-1),
        Moment::At(w) => w.date,
    }
}

pub fn start_moment(app: &Shared) -> Moment {
    start_of(&app.borrow().draft)
}

pub fn end_moment(app: &Shared) -> Moment {
    end_of(&app.borrow().draft)
}

/// The draft's start day (the date picker's mark).
pub fn start_moment_of(d: &Draft) -> Date {
    start_of(d).date()
}

/// The draft's last day (an all-day end is exclusive).
pub fn end_day_of(d: &Draft) -> Date {
    match end_of(d) {
        Moment::Day(x) => x.add_days(-1).max(start_of(d).date()),
        Moment::At(w) => w.date,
    }
}
