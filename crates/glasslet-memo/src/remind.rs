//! A memo's reminder (CLOCK-DESIGN §6.2): Memo writes `reminders/memo.json`
//! (only Memo writes it) and Glasslet Clock rings it. One reminder per memo;
//! its id and target are the memo's path, kept in step when the memo moves,
//! is renamed, goes to the trash or comes back.

use crate::MenuEntry;
use crate::app::Shared;
use crate::memo::ops::memo_label;
use glasslet_memo_core::i18n::{t, tf};
use glasslet_shell::reminders::{self, Item, Open};
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

thread_local! {
    /// Reminders of memos in the trash, for Undo (this run only).
    static TRASHED: RefCell<HashMap<String, Item>> = RefCell::new(HashMap::new());
}

fn dir() -> Option<PathBuf> {
    glasslet_shell::paths::data_root().map(|d| reminders::dir(&d))
}

fn load() -> Vec<Item> {
    dir()
        .and_then(|d| reminders::load(&d, "memo").ok())
        .unwrap_or_default()
}

fn save(items: &[Item]) {
    if let Some(d) = dir() {
        let _ = reminders::save(&d, "memo", items);
    }
}

/// When this memo's reminder rings next: Memo's own, or a Clock alarm
/// with this memo attached (Clock writes each alarm's next time in `at`).
pub fn next_of(path: &str) -> Option<i64> {
    let now = glasslet_shell::time::now_ms();
    let d = dir()?;
    let own = load()
        .into_iter()
        .filter(|i| i.id == path)
        .filter_map(|i| i.at_ms())
        .filter(|t| *t > now - 60_000);
    let clock = reminders::read(&d, "clock")
        .unwrap_or_default()
        .into_iter()
        .filter(|i| {
            i.open
                .as_ref()
                .is_some_and(|o| o.app == "memo" && o.id == path)
        })
        .filter(|i| {
            i.extra
                .get("on")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true)
        })
        .filter_map(|i| i.at_ms())
        .filter(|t| *t > now);
    own.chain(clock).min()
}

/// Set (or replace) this memo's reminder.
pub fn set(path: &str, title: &str, at: i64) {
    let mut items = load();
    items.retain(|i| i.id != path);
    items.push(Item {
        id: path.into(),
        at: reminders::rfc3339_local(at),
        title: title.into(),
        open: Some(Open {
            app: "memo".into(),
            id: path.into(),
        }),
        ..Default::default()
    });
    save(&items);
}

pub fn remove(path: &str) -> bool {
    let mut items = load();
    let n = items.len();
    items.retain(|i| i.id != path);
    if items.len() != n {
        save(&items);
        return true;
    }
    false
}

/// The memo (or a whole board folder) moved from `old` to `new`.
pub fn moved(old: &str, new: &str) {
    let mut items = load();
    let mut changed = false;
    let prefix = format!("{old}/");
    for it in &mut items {
        let to = if it.id == old {
            Some(new.to_string())
        } else {
            it.id
                .strip_prefix(&prefix)
                .map(|rest| format!("{new}/{rest}"))
        };
        if let Some(to) = to {
            it.id.clone_from(&to);
            it.open = Some(Open {
                app: "memo".into(),
                id: to,
            });
            changed = true;
        }
    }
    if changed {
        save(&items);
    }
}

/// The memo went to the trash: its reminder goes too, kept for Undo.
pub fn trashed(path: &str) {
    let mut items = load();
    if let Some(i) = items.iter().position(|i| i.id == path) {
        let it = items.remove(i);
        TRASHED.with(|t| t.borrow_mut().insert(path.into(), it));
        save(&items);
    }
}

/// The memo came back from the trash (at `new`): so does its reminder.
pub fn untrashed(old: &str, new: &str) {
    let Some(mut it) = TRASHED.with(|t| t.borrow_mut().remove(old)) else {
        return;
    };
    it.id = new.into();
    it.open = Some(Open {
        app: "memo".into(),
        id: new.into(),
    });
    let mut items = load();
    items.retain(|i| i.id != new);
    items.push(it);
    save(&items);
}

/// The quick choices of "Remind me" as (id, label): in 10 or 30 minutes,
/// in an hour, this evening at 6, tomorrow at 9.
pub fn choices(now: i64) -> Vec<(String, i64)> {
    let off = glasslet_shell::time::local_offset_secs(now / 1000) * 1000;
    let day = (now + off).div_euclid(86_400_000) * 86_400_000 - off;
    let evening = day + 18 * 3_600_000;
    let morning = day + 86_400_000 + 9 * 3_600_000;
    let mut v = vec![
        ("in10".into(), now + 600_000),
        ("in30".into(), now + 1_800_000),
        ("in60".into(), now + 3_600_000),
    ];
    if evening > now + 600_000 {
        v.push(("evening".into(), evening));
    }
    v.push(("tomorrow".into(), morning));
    v
}

/// `14:05` of an instant, local.
pub fn hm(t: i64) -> String {
    let local = t + glasslet_shell::time::local_offset_secs(t / 1000) * 1000;
    let m = local.rem_euclid(86_400_000) / 60_000;
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// Whether `t` is on a later day than now (local).
pub fn later_day(t: i64) -> bool {
    let now = glasslet_shell::time::now_ms();
    let d = |x: i64| {
        (x + glasslet_shell::time::local_offset_secs(x / 1000) * 1000).div_euclid(86_400_000)
    };
    d(t) > d(now)
}

/// A memo window's reminder: the bell's time and the "Remind me" choices.
pub fn refresh_reminds(app: &Shared, i: usize) {
    let a = app.borrow();
    let Some(w) = a.wins.get(i) else { return };
    let next = next_of(&w.path);
    let text = next
        .map(|t| {
            if later_day(t) {
                format!("{} {}", t_day(t), hm(t))
            } else {
                hm(t)
            }
        })
        .unwrap_or_default();
    let now = glasslet_shell::time::now_ms();
    let mut items: Vec<MenuEntry> = choices(now)
        .into_iter()
        .map(|(id, at)| {
            let label = match id.as_str() {
                "in10" => t("In 10 minutes").to_string(),
                "in30" => t("In 30 minutes").to_string(),
                "in60" => t("In an hour").to_string(),
                "evening" => tf("This evening, {}", &[&hm(at)]),
                _ => tf("Tomorrow, {}", &[&hm(at)]),
            };
            MenuEntry {
                id: format!("remind:{id}").into(),
                label: label.into(),
                ..Default::default()
            }
        })
        .collect();
    items.push(MenuEntry {
        id: "remind:other".into(),
        label: t("Other time or repeat…").into(),
        ..Default::default()
    });
    if next.is_some() {
        items.push(MenuEntry {
            id: "remind:off".into(),
            label: t("No reminder").into(),
            danger: true,
            ..Default::default()
        });
    }
    if w.ui.get_remind_text() != text.as_str() {
        w.ui.set_remind_text(text.into());
    }
    w.ui.set_reminds(ModelRc::new(VecModel::from(items)));
}

/// `12/3` of a day that is not today.
fn t_day(t: i64) -> String {
    let d =
        glasslet_shell::time::date_of(t + glasslet_shell::time::local_offset_secs(t / 1000) * 1000);
    let (m, dd) = (
        d.get(5..7).unwrap_or("").trim_start_matches('0'),
        d.get(8..10).unwrap_or("").trim_start_matches('0'),
    );
    format!("{m}/{dd}")
}

/// "Remind me": a quick choice, Clock's sheet for any time or repeat, or off.
pub fn remind_chose(app: &Shared, i: usize, what: &str) {
    let (path, title) = {
        let a = app.borrow();
        let Some(w) = a.wins.get(i) else { return };
        (w.path.clone(), memo_label(&a, &w.path))
    };
    match what {
        "off" => {
            remove(&path);
        }
        "other" => {
            // Clock's own alarm sheet, with this memo attached.
            let exe = glasslet_shell::reminders::app_exe("clock");
            if std::process::Command::new(exe)
                .args(["--remind-memo", &path])
                .spawn()
                .is_err()
            {
                app.borrow_mut()
                    .toast(t("Glasslet Clock is not installed."), 1, "");
            }
        }
        id => {
            let now = glasslet_shell::time::now_ms();
            let Some((_, at)) = choices(now).into_iter().find(|(c, _)| c == id) else {
                return;
            };
            set(&path, &title, at);
            let running = glasslet_shell::paths::state_root()
                .is_some_and(|d| glasslet_shell::instance::running(&d.join("clock")));
            let msg = if running {
                tf("Reminder at {}", &[&hm(at)])
            } else {
                tf(
                    "Reminder at {}. Glasslet Clock rings it; start Clock.",
                    &[&hm(at)],
                )
            };
            app.borrow_mut().toast(&msg, 0, "");
        }
    }
    refresh_reminds(app, i);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_memo_and_the_trash() {
        let d = std::env::temp_dir().join(format!("glasslet-memo-remind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // SAFETY: the only test in this binary that reads the variable.
        unsafe { std::env::set_var("GLASSLET_DATA_DIR", &d) };
        let at = glasslet_shell::time::now_ms() + 3_600_000;
        set("a.md", "A", at);
        set("work/b.md", "B", at);
        assert!(next_of("a.md").is_some());
        // Moved onto a board, then the board renamed.
        moved("a.md", "work/a.md");
        assert!(next_of("a.md").is_none() && next_of("work/a.md").is_some());
        moved("work", "job");
        assert!(next_of("job/a.md").is_some() && next_of("job/b.md").is_some());
        // To the trash and back with Undo (to another name).
        trashed("job/b.md");
        assert!(next_of("job/b.md").is_none());
        untrashed("job/b.md", "job/b 2.md");
        assert!(next_of("job/b 2.md").is_some());
        let items = load();
        assert!(
            items
                .iter()
                .all(|i| i.open.as_ref().is_some_and(|o| o.id == i.id)),
            "open follows the id"
        );
        assert!(remove("job/a.md"));
        assert_eq!(load().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
