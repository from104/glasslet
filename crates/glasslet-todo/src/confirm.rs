//! The answer to the yes/no question.

use glasslet_todo_core::Store;
use slint::SharedString;

use crate::app::{Shared, now_ms, werr};
use crate::detail::flush_detail;
use crate::i18n::{t, tf};
use crate::ops::{Op, Step};
use crate::pickers::refocus;
use crate::window::quit_now;
use crate::{pages, sync, view};

pub fn confirm_chose(app: &Shared, yes: bool) {
    let c = std::mem::take(&mut app.borrow_mut().confirm);
    app.borrow().ui.set_confirm_id(SharedString::new());
    if c.starts_with("detail:") {
        // Read the new text first: then the write of what was typed goes over it.
        app.borrow_mut().store.reload();
        if yes {
            flush_detail(app);
        } else {
            app.borrow_mut().detail_dirty.clear();
        }
        view::refresh(app);
        view::fill_detail(app);
        refocus(app);
        return;
    }
    if !yes {
        refocus(app);
        return;
    }
    if c == "quit" {
        quit_now(app);
        return;
    }
    if let Some(l) = c.strip_prefix("clear:") {
        // Undo puts each back (they are in the trash).
        let ids: Vec<String> = {
            let mut a = app.borrow_mut();
            a.store.load_done();
            // Subtasks first: the redo's deletes never meet one a parent
            // took along; the undo puts parents back first (agy 2차 #7).
            a.store
                .list_index(l)
                .map(|li| Store::finished_in(&a.store, li))
                .unwrap_or_default()
        };
        let r = app.borrow_mut().store.clear_finished(l, now_ms());
        match r {
            Ok(0) => app.borrow_mut().toast(t("No finished tasks"), 0, ""),
            Ok(n) => {
                let mut a = app.borrow_mut();
                a.push_step(Step {
                    undo: ids.iter().rev().map(|i| Op::Restore(i.clone())).collect(),
                    redo: ids.iter().map(|i| Op::Delete(i.clone())).collect(),
                });
                a.toast(
                    &tf("{} finished tasks went to the trash", &[&n.to_string()]),
                    2,
                    "undo",
                );
            }
            Err(e) => {
                let m = werr(&e);
                app.borrow_mut().toast(&m, 1, "");
            }
        }
        view::refresh(app);
    } else if !sync::confirmed(app, &c) {
        pages::confirmed(app, &c);
    }
    refocus(app);
}
