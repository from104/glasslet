//! The pages over the calendar (help, About, the trash), the short tips and the confirm question.

use slint::SharedString;

use crate::app::{Shared, now_ms, werr};
use crate::i18n;
use crate::i18n::{t, tf};
use crate::settings_page::settings_rows;
use crate::sync;
use crate::view;
use crate::view::model;
use crate::window::quit_now;
use crate::{DayRow, DocRow};

pub fn show_page(app: &Shared, page: &str) {
    match page {
        "settings" => settings_rows(app),
        "help" => help_rows(app),
        "about" => about_rows(app),
        "trash" => trash_rows(app),
        _ => {}
    }
    let a = app.borrow();
    a.ui.set_day_open(false);
    if a.ui.get_panel_mode() {
        a.ui.set_cals_open(false);
    }
    a.ui.set_page(page.into());
}

/// The help's key table (F1, `?`); `help_keys_are_wired` checks each key.
const HELP_KEYS: [(&str, &str); 28] = [
    ("1·D 2·W 3·M 4·X 5·A", "Day · week · month · 4 days · list"),
    ("T", "Today"),
    ("K P · J N", "Previous · next period (also , .  PgUp PgDn)"),
    (
        "← → ↑ ↓",
        "Move the picked day (list: rows; week, 4 days, day: ↑ ↓ a 30-minute slot)",
    ),
    ("Enter", "Open: the day's list, then the event"),
    (
        "C · Ctrl+N",
        "New event: a small card at the picked day and slot",
    ),
    ("Q", "Quick add line: 내일 3시 회의 1시간"),
    (
        "E · Ctrl+E",
        "Open the event's sheet (Ctrl+S saves and closes)",
    ),
    ("O · Menu key", "The picked event's menu"),
    ("V", "Move mode: arrows move, Enter keeps, Esc back"),
    ("Alt+arrows", "Move the picked event a day or a week"),
    ("[  ]", "30 min shorter · longer (all-day: a day)"),
    ("Space", "Task done / not done"),
    ("Delete · Backspace", "To the trash (a repeat asks which)"),
    ("Z · U · Ctrl+Z · Ctrl+Y", "Undo · redo"),
    (
        "G",
        "Go to a date (picker: T today, M next month, W next week)",
    ),
    ("/ · Ctrl+F", "Search"),
    (
        "B · L · H · I",
        "Calendar list (narrow: the side panel) · lunar dates · holidays · task due dates",
    ),
    ("+", "Add a calendar"),
    ("-  =", "Hours lower · taller (week, 4 days, day)"),
    ("F5 · R", "Sync now"),
    ("F6", "Short tips"),
    ("Ctrl+C · Ctrl+V", "Copy an event · paste on the picked day"),
    (
        "F1 · ? · Ctrl+, · S · Alt+D",
        "Help · settings · light or dark",
    ),
    ("F11", "Full screen"),
    ("Esc", "Closes the top thing first (and stops a drag)"),
    (
        "Mouse",
        "Click: a card; drag: make, move, or the bottom edge for length (no drag: V, E, [ ])",
    ),
    (
        "Quick add",
        "내일 3시 회의 1시간 @업무 #주간 · 12/24~12/26 여행 · \"quoted\" stays text",
    ),
];

fn help_rows(app: &Shared) {
    let keys = HELP_KEYS;
    let mut rows: Vec<DocRow> = keys
        .iter()
        .map(|(k, d)| DocRow {
            kind: 7,
            text: t(d).into(),
            value: (*k).into(),
            icon: SharedString::new(),
            id: SharedString::new(),
            open: false,
        })
        .collect();
    // Cloud calendars (DAY-DESIGN §31.6): Google uses the built-in client, so a browser sign-in is all.
    let doc = |kind: i32, text: &str| DocRow {
        kind,
        text: text.into(),
        value: SharedString::new(),
        icon: SharedString::new(),
        id: SharedString::new(),
        open: false,
    };
    rows.push(doc(3, t("Google Calendar")));
    rows.push(doc(
        4,
        t("Press Settings › Google and sign in in your browser. Nothing to download or set up."),
    ));
    rows.push(doc(3, t("iCloud, Naver, other CalDAV")));
    rows.push(doc(4, t("Make an app password at the service (iCloud: appleid.apple.com; Naver: the security settings), then Settings › iCloud or Naver.")));
    rows.push(doc(
        4,
        t("Passwords and Google sign-ins stay in the system keychain, never in Day's files."),
    ));
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(t("Every action has one key (two at most). Sticky keys work: press Alt or Ctrl, then the key.").into());
}

/// The suite's About page (`glasslet_shell::about`).
fn about_rows(app: &Shared) {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Day",
        env!("CARGO_PKG_VERSION"),
        "A glass calendar: month, week and day, with Google Calendar and CalDAV.",
        "Rust · Slint · jiff",
        &[],
    )
    .iter()
    .map(|l| DocRow {
        kind: l.kind,
        text: if l.translate {
            t(&l.text).into()
        } else {
            l.text.as_str().into()
        },
        value: l.value.as_str().into(),
        icon: l.icon.as_str().into(),
        id: l.id.as_str().into(),
        open: false,
    })
    .collect();
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(SharedString::new());
}

pub fn trash_rows(app: &Shared) {
    let a = app.borrow();
    let mut rows: Vec<DayRow> = a
        .store
        .trash
        .iter()
        .map(|it| DayRow {
            kind: 1,
            id: glasslet_day_core::store::key(&it.cal, &it.event.uid).into(),
            title: it.event.title.clone().into(),
            time: view::day_text_y(it.event.start.date()).into(),
            sub: a
                .store
                .cal(&it.cal)
                .map(|c| c.name.clone())
                .unwrap_or_default()
                .into(),
            accent: view::accent(
                &a.ui,
                &a.store
                    .cal(&it.cal)
                    .map(|c| c.tint.clone())
                    .unwrap_or_default(),
            ),
            ..DayRow::default()
        })
        .collect();
    if !rows.is_empty() {
        rows.insert(
            0,
            DayRow {
                kind: 4,
                title: t("Kept for 30 days, then deleted.").into(),
                ..DayRow::default()
            },
        );
    }
    a.ui.set_trash_rows(model(rows));
}

pub fn trash_act(app: &Shared, act: &str, uid: &str) {
    match act {
        "restore" => {
            let r = app.borrow_mut().store.restore(uid, now_ms());
            match r {
                Ok(()) => app.borrow_mut().toast(t("Restored"), 0, ""),
                Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
            }
        }
        "purge" => {
            let mut a = app.borrow_mut();
            a.confirm = format!("purge:{uid}");
            let title = a
                .store
                .trash
                .iter()
                .find(|x| glasslet_day_core::store::key(&x.cal, &x.event.uid) == uid)
                .map(|x| x.event.title.clone())
                .unwrap_or_default();
            a.ui.set_confirm_title(t("Delete for good?").into());
            a.ui.set_confirm_text(tf("\"{}\" cannot be brought back.", &[&title]).into());
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
            return;
        }
        _ => {}
    }
    trash_rows(app);
    view::refresh_all(app);
}

pub fn confirm_chose(app: &Shared, yes: bool) {
    let c = std::mem::take(&mut app.borrow_mut().confirm);
    app.borrow().ui.set_confirm_id(SharedString::new());
    if !yes {
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    if c == "quit" {
        quit_now(app);
        return;
    }
    if let Some(uid) = c.strip_prefix("purge:") {
        let r = app.borrow_mut().store.purge(uid, now_ms());
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
        trash_rows(app);
    } else if let Some(acc) = c.strip_prefix("acct-rm:") {
        sync::remove(app, acc);
        settings_rows(app);
    } else if let Some(cal) = c.strip_prefix("cal-rm:") {
        let r = app.borrow_mut().store.cal_remove(cal, now_ms());
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
    ("ko-phone", include_str!("../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../docs/tips-phone-en.md")),
];

fn tips_list(wide: bool) -> Vec<(String, String)> {
    use glasslet_shell::tips;
    tips::parse(&tips::for_width(tips::pick_here(&TIPS, i18n::lang()), wide))
}

/// A press in the tips dialog or the menu's "Short tips".
pub fn tips_act(app: &Shared, id: &str) {
    let mut a = app.borrow_mut();
    let n = tips_list(!a.ui.get_mobile()).len();
    let mut show = a.settings.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

pub fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list(!a.ui.get_mobile()));
    a.ui.set_tip_title(title.into());
    a.ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    a.ui.set_tip_page(page.into());
    a.ui.set_tips_on_start(a.settings.show_tips == Some(true));
    a.ui.set_tips_open(a.tips.open);
    if a.tips.open {
        a.ui.invoke_focus_keys();
    }
}

#[cfg(test)]
#[path = "../../glasslet-ui/word_tests.rs"]
mod word_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn every_word_has_korean() {
        let help = super::HELP_KEYS.map(|(_, words)| words);
        super::word_tests::check(crate::i18n::all(), &["date"], &[], &help);
    }
}
