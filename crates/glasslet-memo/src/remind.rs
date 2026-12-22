//! A memo's reminder (CLOCK-DESIGN §6.2): Memo writes `reminders/memo.json`
//! (only Memo writes it) and Glasslet Clock rings it. One reminder per memo;
//! its id and target are the memo's path, kept in step when the memo moves,
//! is renamed, goes to the trash or comes back.

use glasslet_shell::reminders::{self, Item, Open};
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
