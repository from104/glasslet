//! The picker: its lists, favourites and choices.

use super::PickItem;
use super::app::{App, MODES, Pick};
use super::keymap::{APP_KEYS, key_name};
use super::settings::{setting, settings_rows};
use super::words::{TINT_NAMES, cat_name, cur_name, unit_desc};
use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{formula, keys, units};
use glasslet_num::to_int;

/// The picker's title, matching items and the current choice.
pub fn picker_items(app: &App) -> (String, Vec<PickItem>, String) {
    let Some(pick) = app.picker else {
        return Default::default();
    };
    let (title, mut items, current) = picker_list(app, pick);
    if let Some(favs) = favorites(app, pick) {
        for it in &mut items {
            it.fav = i32::from(favs.iter().any(|f| f.as_str() == it.id.as_str()));
        }
        items.sort_by_key(|it| -it.fav); // stable: favorites first, table order kept
    }
    (title, items, current)
}

/// The favorites list a picker uses, if any.
fn favorites(app: &App, pick: Pick) -> Option<&Vec<String>> {
    let p = &app.prefs;
    match pick {
        Pick::Category => Some(&p.unit.favorite_categories),
        Pick::UnitFrom | Pick::UnitTo => p.unit.favorite_units.get(p.unit.category().id),
        Pick::CurFrom | Pick::CurTo => Some(&p.currency.favorites),
        Pick::Help | Pick::Settings | Pick::Tint | Pick::Keys | Pick::Menu => None,
    }
    .or(match pick {
        Pick::UnitFrom | Pick::UnitTo => Some(&EMPTY),
        _ => None,
    })
}

static EMPTY: Vec<String> = Vec::new();

/// ★ on a picker item.
pub fn star(app: &mut App, id: &str) {
    use glasslet_calc_core::format::toggle_favorite;
    let p = &mut app.prefs;
    match app.picker {
        Some(Pick::Category) => toggle_favorite(&mut p.unit.favorite_categories, id),
        Some(Pick::UnitFrom | Pick::UnitTo) => {
            let c = p.unit.category().id.to_string();
            toggle_favorite(p.unit.favorite_units.entry(c).or_default(), id);
        }
        Some(Pick::CurFrom | Pick::CurTo) => toggle_favorite(&mut p.currency.favorites, id),
        _ => {}
    }
}

fn picker_list(app: &App, pick: Pick) -> (String, Vec<PickItem>, String) {
    let q = app.pick_query.trim().to_lowercase();
    let hit = |a: &str, b: &str| {
        q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q)
    };
    let item = |id: &str, label: &str, detail: &str| PickItem {
        id: id.into(),
        label: label.into(),
        detail: detail.into(),
        fav: -1,
    };
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
    match pick {
        Pick::Help => (
            t("Functions").into(),
            formula::FUNCTIONS
                .iter()
                .map(|(n, _, _, d)| (format!("{n}("), t(d)))
                .chain(
                    formula::CONSTANTS
                        .iter()
                        .map(|(n, d)| (n.to_string(), t(d))),
                )
                .filter(|(n, d)| hit(n, d))
                .map(|(n, d)| item(&n, &n, d))
                .collect(),
            String::new(),
        ),
        Pick::Menu => {
            let mut rows: Vec<PickItem> = MODES
                .iter()
                .map(|(m, l)| item(&format!("mode:{}", m.name()), t(l), ""))
                .collect();
            for (id, l) in [
                ("page:record", "History"),
                ("page:settings", "Settings"),
                ("page:help", "Help"),
                ("page:about", "About"),
            ] {
                rows.push(item(id, t(l), ""));
            }
            (
                t("Menu").into(),
                rows.into_iter().filter(|r| hit(&r.label, "")).collect(),
                format!("mode:{}", app.mode().name()),
            )
        }
        Pick::Settings => (
            t("Settings").into(),
            settings_rows(app)
                .into_iter()
                .filter(|(_, l, v)| hit(t(l), v))
                .map(|(id, l, v)| item(id, t(l), &v))
                .collect(),
            String::new(),
        ),
        Pick::Keys => {
            let mut rows: Vec<(String, String)> = Vec::new();
            for layer in [false, true] {
                for k in keys::layout(app.mode(), layer) {
                    let keys: Vec<&str> = k
                        .keys
                        .iter()
                        .map(|x| key_name(x))
                        .filter(|x| !x.is_empty())
                        .collect();
                    if !keys.is_empty() {
                        rows.push((keys.join(" "), format!("{} · {}", k.label, t(k.spoken))));
                    }
                }
            }
            for (k, what) in APP_KEYS {
                rows.push(((*k).into(), t(what).into()));
            }
            (
                t("Keyboard shortcuts").into(),
                rows.iter()
                    .filter(|(k, v)| hit(k, v))
                    .enumerate()
                    .map(|(i, (k, v))| item(&i.to_string(), k, v))
                    .collect(),
                String::new(),
            )
        }
        Pick::Tint => (
            t("Tint").into(),
            glasslet_calc_core::format::TINTS
                .iter()
                .enumerate()
                .filter(|(_, n)| hit(n, ""))
                .map(|(i, n)| item(&i.to_string(), n, t(TINT_NAMES[i])))
                .collect(),
            app.prefs
                .tint
                .rem_euclid(to_int::<i32>(glasslet_calc_core::format::TINTS.len()))
                .to_string(),
        ),
        Pick::CurFrom | Pick::CurTo => (
            t(if pick == Pick::CurFrom { "From" } else { "To" }).into(),
            app.rates
                .available()
                .filter(|c| hit(c.0, cur_name(c.0)) || hit(c.1, ""))
                .map(|c| {
                    item(
                        c.0,
                        c.0,
                        &format!("{} {}", cur_name(c.0), if c.2 == c.0 { "" } else { c.2 }),
                    )
                })
                .collect(),
            if pick == Pick::CurFrom {
                app.prefs.currency.source.clone()
            } else {
                app.prefs.currency.target.clone()
            },
        ),
        Pick::Category => (
            t("Category").into(),
            units::CATEGORIES
                .iter()
                .filter(|c| hit(cat_name(c), c.id))
                .map(|c| {
                    item(
                        c.id,
                        cat_name(c),
                        &tf("{} units", &[&c.units.len().to_string()]),
                    )
                })
                .collect(),
            up.category().id.into(),
        ),
        Pick::UnitFrom | Pick::UnitTo => (
            t(if pick == Pick::UnitFrom { "From" } else { "To" }).into(),
            {
                let c = up.category();
                c.units
                    .iter()
                    .filter(|u| hit(u.id, unit_desc(c, u)) || hit(u.desc, ""))
                    .map(|u| item(u.id, u.id, unit_desc(c, u)))
                    .collect()
            },
            if pick == Pick::UnitFrom { from } else { to }.into(),
        ),
    }
}

/// A picker choice; empty id = closed without choosing.
pub fn chose(app: &mut App, id: &str) -> Option<String> {
    let pick = app.picker.take();
    app.pick_query.clear();
    if id.is_empty() {
        return None;
    }
    if pick == Some(Pick::Menu) {
        if let Some(p) = id.strip_prefix("page:") {
            app.open_page(p);
        } else if let Some(m) = id.strip_prefix("mode:").and_then(Mode::from_name) {
            app.prefs.mode = m;
            app.apply_mode();
            if !app.page.is_empty() && app.page != "record" {
                app.open_page("");
            }
        }
        return None;
    }
    if pick == Some(Pick::Settings) {
        app.picker = Some(Pick::Settings);
        return setting(app, id);
    }
    if matches!(pick, Some(Pick::Keys)) {
        return None;
    }
    if pick == Some(Pick::Tint) {
        app.prefs.tint = id.parse().unwrap_or(0);
        return None;
    }
    let up = &mut app.prefs.unit;
    let (from, to) = up.pair();
    match pick {
        Some(Pick::Help) => {
            let f = &mut app.formula;
            formula::append(&mut f.expr, id);
        }
        Some(Pick::CurFrom) => app.prefs.currency.source = id.into(),
        Some(Pick::CurTo) => app.prefs.currency.target = id.into(),
        Some(Pick::Category) => up.category = id.into(),
        Some(Pick::UnitFrom) => up.set_pair(id, to),
        Some(Pick::UnitTo) => up.set_pair(from, id),
        _ => {}
    }
    None
}
