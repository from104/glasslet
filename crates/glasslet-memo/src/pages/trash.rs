//! The trash page.

use crate::app::Shared;
use crate::memo::ops::memo_label;
use crate::memo::window::open_memo;
use crate::{SettingRow, TrashRow};
use crate::{remind, view};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::{t, tf};
use slint::{ModelRc, VecModel};

pub fn refresh_trash(app: &Shared) {
    let a = app.borrow();
    let fallback = t("Untitled");
    let rows: Vec<TrashRow> = a
        .store
        .trash_list()
        .into_iter()
        .map(|it| {
            let title = glasslet_memo_core::names::title_of(&it.text);
            let locked = glasslet_memo_core::lock::is_locked(&it.text);
            let snippet: String = if locked {
                t("Locked").to_string()
            } else {
                it.text
                    .lines()
                    .skip(1)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .collect()
            };
            TrashRow {
                path: it.path.into(),
                title: if title.is_empty() {
                    fallback.into()
                } else {
                    title.into()
                },
                snippet: snippet.into(),
                date: view::when(it.modified).into(),
            }
        })
        .collect();
    a.list.set_trash(ModelRc::new(VecModel::from(rows)));
}

pub fn row(
    id: &str,
    label: &str,
    kind: i32,
    on: bool,
    value: &str,
    options: &[&str],
    index: i32,
) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: view::strings(&options.iter().map(|o| t(o)).collect::<Vec<_>>()),
        index,
        enabled: true,
    }
}

pub fn trash_action(app: &Shared, action: &str, path: &str) {
    match action {
        "restore" => {
            let r = app.borrow_mut().store.restore(path);
            match r {
                Ok(p) => {
                    let label = memo_label(&app.borrow(), &p);
                    app.borrow_mut()
                        .toast(&tf("Restored \u{201c}{}\u{201d}", &[&label]), 0, "");
                    // Back on the desktop if that is where it was.
                    let floating = app
                        .borrow()
                        .prefs
                        .memos
                        .get(path)
                        .is_some_and(|m| m.state == WinState::Float);
                    app.borrow_mut().prefs.rename(path, &p);
                    remind::untrashed(path, &p);
                    if floating {
                        open_memo(app, &p, false);
                    }
                }
                Err(_) => app
                    .borrow_mut()
                    .toast(t("Could not restore the memo."), 1, ""),
            }
            app.borrow_mut().list_stale = true;
        }
        "purge" | "empty" => {
            let mut a = app.borrow_mut();
            a.confirm_arg = path.into();
            let (title, text) = if action == "purge" {
                (
                    "Delete for good?",
                    "This memo will be gone for good. This cannot be undone.",
                )
            } else {
                (
                    "Empty the trash?",
                    "Every memo in the trash will be gone for good. This cannot be undone.",
                )
            };
            a.list.set_confirm_title(t(title).into());
            a.list.set_confirm_text(t(text).into());
            a.list.set_confirm_yes(false);
            a.list.set_confirm_id(action.into());
            return;
        }
        _ => {}
    }
    refresh_trash(app);
}
