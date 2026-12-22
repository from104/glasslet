//! Requests from the command line, a second start and other apps.

use glasslet_todo_core::{Due, NewTask, View};
use slint::SharedString;

use crate::app::{Shared, Where};
use crate::detail::open_detail;
use crate::i18n::t;
use crate::order::end_move;
use crate::pick::{go, search_end, set_cursor, toggle_done_group};
use crate::platform::native::Big;
use crate::quick_add::{add_task, quick_edited};
use crate::window::{quit, set_fullscreen, show};

/// Another app's request comes first: pages, search, move mode and
/// pop-ups are put away.
pub fn to_front(app: &Shared) {
    if app.borrow().ui.get_page() != "" {
        app.borrow().ui.set_page(SharedString::new());
    }
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    if app.borrow().search.is_some() {
        search_end(app);
    }
    let _ = app.borrow().ui.invoke_close_popups();
}

pub fn open_task(app: &Shared, occ: &str) {
    // The last `@` only, and only before a date (CONTRACT §2).
    let (id, due) = match glasslet_shell::id::split(occ) {
        (i, Some(d)) => (i.to_string(), Due::parse(d)),
        (i, None) => (i.to_string(), None),
    };
    let found = {
        let mut a = app.borrow_mut();
        a.store
            .resolve_loading(&id)
            .ok()
            .and_then(|i| a.store.list_of(&i).map(|l| (i.clone(), l.id.clone())))
    };
    let Some((id, list)) = found else {
        app.borrow_mut().toast(t("That task was not found"), 1, "");
        return;
    };
    go(app, Where::List(list));
    let fold = {
        let a = app.borrow();
        let l = a
            .store
            .list_of(&id)
            .map(|l| l.id.clone())
            .unwrap_or_default();
        (a.store.get(&id).is_some_and(|t0| t0.done) && !a.done_open.contains(&l)).then_some(l)
    };
    if let Some(l) = fold {
        toggle_done_group(app, &l);
    }
    set_cursor(app, &id, false);
    open_detail(app, &id);
    if due.is_some() && app.borrow().store.get(&id).is_some_and(|t0| t0.due != due) {
        app.borrow_mut()
            .toast(t("That occurrence is already finished"), 0, "");
    }
}

/// Screen work from a second start or other apps (§9.5).
pub fn inbox(app: &Shared) {
    let dir = app.borrow().roots.state.clone();
    for text in glasslet_shell::instance::take(&dir) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        match s("cmd").as_str() {
            "show" => show(app),
            "quit" => quit(app),
            w @ ("fullscreen" | "maximize") => {
                show(app);
                let kind = if w == "maximize" { Big::Max } else { Big::Full };
                set_fullscreen(app, v.get("on").and_then(serde_json::Value::as_bool), kind);
            }
            "open" => {
                show(app);
                to_front(app);
                open_task(app, &s("id"));
            }
            // Shared in (Android's share and text-selection menus, `--add`):
            // a task at once, as Memo makes a memo (MEMO-SHARE-PLAN).
            "new" if v.get("text").is_some() => {
                show(app);
                to_front(app);
                let title = Some(s("title")).filter(|t| !t.trim().is_empty());
                take_in(app, title.as_deref(), &s("text"));
            }
            "refused" => {
                show(app);
                let why = glasslet_memo_core::share::Incoming::from_json(&v)
                    .and_then(|i| match i {
                        glasslet_memo_core::share::Incoming::Refused(r) => Some(r),
                        glasslet_memo_core::share::Incoming::New { .. } => None,
                    })
                    .unwrap_or(glasslet_memo_core::share::Refused::NotText);
                app.borrow_mut().toast(refused(why), 1, "");
            }
            "new" => {
                show(app);
                to_front(app);
                let mut text = s("title");
                let due = s("due");
                if !due.is_empty() {
                    text = format!("{text} {due}");
                }
                let list = s("list");
                if !list.is_empty() {
                    // The list by id or name is shown (a name may hold spaces,
                    // which `@name` cannot); an unknown one becomes `@name`.
                    let known = app
                        .borrow()
                        .store
                        .lists
                        .iter()
                        .find(|e| e.list.id == list || e.list.name == list)
                        .map(|e| e.list.id.clone());
                    match known {
                        Some(l) => go(app, Where::List(l)),
                        None => {
                            text = format!(
                                "{text} @{}",
                                list.split_whitespace().collect::<Vec<_>>().join("_")
                            );
                        }
                    }
                }
                app.borrow().ui.set_quick_text(text.trim().into());
                quick_edited(app, text.trim());
                app.borrow().ui.invoke_focus_quick();
            }
            other => log::warn!("unknown command {other}"),
        }
    }
}

/// Why a share was not taken, in Todo's words.
fn refused(r: glasslet_memo_core::share::Refused) -> &'static str {
    use glasslet_memo_core::share::Refused;
    match r {
        Refused::Empty => t("There was nothing to put in a task."),
        Refused::TooBig => t("Only text up to 1 MB can be taken."),
        Refused::NotText | Refused::TooMany => t("Only text can be taken."),
    }
}

/// A share as a new task: in the list on screen, else the default list;
/// its details open so a date can follow.
fn take_in(app: &Shared, title: Option<&str>, text: &str) {
    let (title, note) = match glasslet_todo_core::share::task_of(title, text) {
        Ok(x) => x,
        Err(r) => {
            app.borrow_mut().toast(refused(r), 1, "");
            return;
        }
    };
    let (list, bottom) = {
        let a = app.borrow();
        let list = match &a.at {
            Where::List(l) => Some(l.clone()),
            Where::View(_) => Some(a.settings.default_list.clone())
                .filter(|l| !l.is_empty() && a.store.list(l).is_some()),
        };
        (list, a.settings.new_bottom)
    };
    let new = NewTask {
        title,
        note,
        ..NewTask::default()
    };
    if let Some(id) = add_task(app, list, new, bottom, Vec::new(), false) {
        // A filter such as Upcoming would not show a task with no date, and
        // it seemed gone once its details closed: drop the filter and show
        // its list. (`at` is a list whenever one exists; the filter is apart.)
        let to = {
            let a = app.borrow();
            (a.filter != View::All)
                .then(|| a.store.list_of(&id).map(|l| l.id.clone()))
                .flatten()
        };
        if let Some(l) = to {
            go(app, Where::View(View::All));
            go(app, Where::List(l));
        }
        open_detail(app, &id);
    }
}

/// `--add [-|TEXT] [--title T]`: the inbox command for a task made at once
/// (standard input for `-`, read and checked here, 1 MiB).
fn add_command(args: &[String]) -> Option<String> {
    use glasslet_memo_core::share::{Incoming, MAX_BYTES, Refused, text_of};
    let i = args.iter().position(|a| a == "--add")?;
    let title = args
        .iter()
        .position(|a| a == "--title")
        .and_then(|j| args.get(j + 1))
        .cloned();
    let text = match args.get(i + 1).map(String::as_str) {
        Some("-") => {
            use std::io::Read;
            let mut b = Vec::new();
            match std::io::stdin()
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut b)
            {
                Ok(_) => text_of(&b),
                // Half a text is not taken.
                Err(e) => {
                    eprintln!("glasslet-todo: standard input: {e}");
                    Err(Refused::NotText)
                }
            }
        }
        Some(t) if !t.starts_with("--") => Ok(t.to_string()),
        _ => Ok(String::new()),
    };
    let cmd = match text {
        Ok(text)
            if text.trim().is_empty() && title.as_deref().is_none_or(|t| t.trim().is_empty()) =>
        {
            Incoming::Refused(Refused::Empty)
        }
        Ok(text) => Incoming::New { title, text },
        Err(r) => Incoming::Refused(r),
    };
    Some(cmd.to_json())
}

pub fn args_command(args: &[String]) -> String {
    if let Some(c) = add_command(args) {
        return c;
    }
    let after = |flag: &str| {
        args.iter().position(|a| a == flag).and_then(|i| {
            let mut j = i + 1;
            if args.get(j).map(String::as_str) == Some("--") {
                j += 1;
            }
            args.get(j).cloned()
        })
    };
    if let Some(id) = after("--open") {
        return serde_json::json!({"v": 1, "cmd": "open", "id": id}).to_string();
    }
    if args.iter().any(|a| a == "--new") {
        return serde_json::json!({"v": 1, "cmd": "new", "title": after("--new").unwrap_or_default()}).to_string();
    }
    for what in ["fullscreen", "maximize"] {
        let flag = format!("--{what}");
        if args.contains(&flag) {
            // A bare `--fullscreen` / `--maximize` means on; `toggle` flips.
            let on = match after(&flag) {
                Some(w) if !w.starts_with("--") => crate::platform::native::on_off(&w),
                _ => Some(true),
            };
            return serde_json::json!({"v": 1, "cmd": what, "on": on}).to_string();
        }
    }
    serde_json::json!({"v": 1, "cmd": "show"}).to_string()
}
