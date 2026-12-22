//! The calendar list's actions.

use crate::app::{Shared, werr};
use crate::i18n;
use crate::i18n::{t, tf};
use crate::menu::popup;
use crate::quick_line::start_rename;
use crate::view;

pub fn cal_act(app: &Shared, act: &str, id: &str) {
    match act {
        "toggle" => {
            let mut a = app.borrow_mut();
            match id {
                "!holidays" => a.settings.show.holidays = !a.settings.show.holidays,
                "!todos" => a.settings.show.todos = !a.settings.show.todos,
                _ => {
                    if let Some(p) = a.settings.hidden.iter().position(|h| h == id) {
                        a.settings.hidden.remove(p);
                    } else {
                        a.settings.hidden.push(id.to_string());
                    }
                }
            }
            a.save_settings();
        }
        "add" => {
            let n = app.borrow().store.cals.len() + 1;
            let tint = glasslet_shell::tint::TINTS[n % 6];
            let r = app
                .borrow_mut()
                .store
                .cal_add(&tf("Calendar {}", &[&n.to_string()]), tint);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        a if a.starts_with("menu:") => {
            let mut p = a.split(':').skip(1);
            let x = p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let y = p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let mut items: Vec<(&str, &str)> = glasslet_shell::tint::TINTS
                .iter()
                .map(|t0| (*t0, i18n::t(tint_word(t0))))
                .collect();
            items.push(("", ""));
            items.push(("rename", t("Rename (F2)")));
            items.push(("default", t("Make default")));
            items.push(("delete", t("To the trash (with its events)")));
            popup(app, "cal-menu", id, &items, Some((x, y)));
            return;
        }
        _ => {}
    }
    view::refresh_all(app);
}

pub fn tint_word(t0: &str) -> &'static str {
    match t0 {
        "autumn" => "Autumn",
        "forest" => "Forest",
        "azalea" => "Azalea",
        "amethyst" => "Amethyst",
        "ocean" => "Ocean",
        _ => "Grey",
    }
}

pub fn cal_menu_chose(app: &Shared, cal: &str, c: &str) {
    match c {
        "rename" => {
            let name = app
                .borrow()
                .store
                .cal(cal)
                .map(|x| x.name.clone())
                .unwrap_or_default();
            start_rename(app, cal, &name);
            return;
        }
        "default" => {
            let r = app.borrow_mut().store.set_default(cal);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        "delete" => {
            let mut a = app.borrow_mut();
            let n = a.store.items.iter().filter(|i| i.cal == cal).count();
            let name = a.store.cal(cal).map(|x| x.name.clone()).unwrap_or_default();
            a.confirm = format!("cal-rm:{cal}");
            a.ui.set_confirm_title(tf("Move \"{}\" to the trash?", &[&name]).into());
            a.ui.set_confirm_text(tf("Its {} events go with it.", &[&n.to_string()]).into());
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
            return;
        }
        tint if glasslet_shell::tint::canonical(tint).is_some() => {
            let r = app.borrow_mut().store.cal_tint(cal, tint);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        _ => {}
    }
    view::refresh_all(app);
}
