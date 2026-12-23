//! Editing: the source's margin, live lines and the edit commands.

use crate::app::{App, Shared};
use crate::list::show_list;
use crate::look::look_next;
use crate::memo::ops::delete_memo;
use crate::memo::window::with_win;
use crate::memo_ui::MemoUi;
use crate::pages::show_page;
use crate::{sync, view};
use glasslet_memo_core::md;
use glasslet_num::{to_index, to_int};
use slint::{ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;
use std::time::Instant;

/// The source view's lines for its margin (kept with the text).
pub fn sync_src_lines(ui: &MemoUi) {
    let src = ui.get_source();
    let lines: Vec<SharedString> = md::source_lines(&src)
        .into_iter()
        .map(SharedString::from)
        .collect();
    ui.set_src_lines(ModelRc::new(VecModel::from(lines)));
}

/// A press or drag in the margin at `y`: whole lines selected, from the
/// line the press was on to the one under the pointer.
pub fn gutter(app: &Shared, id: i32, kind: &str, y: f32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let (ui, row) = {
        let a = app.borrow();
        let w = &a.wins[i];
        let count = w.rows.len();
        let row = w
            .rows
            .iter()
            .position(|(ry, rh)| y < ry + rh)
            .unwrap_or(count.saturating_sub(1));
        (w.ui.clone_strong(), row)
    };
    if kind == "down" {
        app.borrow_mut().wins[i].gutter_from = row;
    }
    let from = app.borrow().wins[i].gutter_from;
    let (first, last) = (from.min(row), from.max(row));
    // Byte offsets of each line's start.
    let src = ui.get_source();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(k, _)| k + 1))
        .collect();
    let start = starts.get(first).copied().unwrap_or(src.len());
    let end = starts.get(last + 1).copied().unwrap_or(src.len());
    ui.invoke_focus_editor();
    // Dragging up keeps the cursor at the top, as a selection does.
    if row < from {
        ui.invoke_select(to_int::<i32>(end), to_int::<i32>(start));
    } else {
        ui.invoke_select(to_int::<i32>(start), to_int::<i32>(end));
    }
}

/// The live view's lines: rendered, with a row for the line being edited.
pub fn live_relines(ui: &MemoUi) {
    let l = ui.get_edit_line();
    let edit = (l >= 0 && ui.get_view_mode() == "live").then_some(to_index(l));
    ui.set_lines(view::md_lines_with(
        &ui.get_source(),
        ui.get_tint().accent,
        400,
        edit,
    ));
    sync_src_lines(ui);
}

/// The offset in the memo's source of a place in a rendered line: `off`
/// counts in the line's words as shown (no md signs); -1 = the line's start,
/// past the words = its end.
pub fn source_offset(ui: &MemoUi, line: i32, off: i32) -> usize {
    use slint::Model;
    let src = ui.get_source().to_string();
    let (start, end) = md::source_line_span(&src, to_int::<usize>(line.max(0)));
    let row = ui.get_lines().iter().find(|l| l.line == line);
    let (words, raw) = row
        .map(|l| (l.plain.to_string(), l.text.raw_text()))
        .unwrap_or_default();
    start + md::source_offset_of(&src[start..end], &words, &raw, i64::from(off))
}

/// Start editing source line `line` (-1: the last) with the cursor at
/// `cursor` (-1: its end).
pub fn line_start(ui: &MemoUi, line: i32, cursor: i32) {
    let src = ui.get_source().to_string();
    let lines = md::source_lines(&src);
    let l = if line < 0 {
        lines.len() - 1
    } else {
        to_index(line).min(lines.len() - 1)
    };
    let text = lines[l];
    let mut c = if cursor < 0 {
        text.len()
    } else {
        to_index(cursor).min(text.len())
    };
    while !text.is_char_boundary(c) {
        c -= 1;
    }
    ui.set_edit_text(text.into());
    ui.set_edit_cursor(to_int::<i32>(c));
    // Another row becomes the editor: the rows are made again so the new
    // one takes the focus where the cursor goes.
    ui.set_edit_line(-1);
    live_relines(ui);
    ui.set_edit_line(to_int::<i32>(l));
    live_relines(ui);
}

/// A window lost the keys to another one, or got them back (`back`).
/// Leaving closes the line being edited, so the memo shows rendered; its
/// place is kept, and coming back opens it there: typing just goes on.
/// `wins`: the memos in that window.
pub fn keys_moved(
    app: &Weak<RefCell<App>>,
    back: bool,
    wins: impl Fn(&App) -> Vec<usize> + 'static,
) {
    // A phone's keyboard would come up by itself.
    if crate::platform::MOBILE {
        return;
    }
    // Read at the event: `on_memo_focus_changed` closes the line soon after,
    // and the keys may go again at once. Only a borrowed app makes it wait.
    let told = app.upgrade().is_some_and(|app| {
        let Ok(mut a) = app.try_borrow_mut() else {
            return false;
        };
        keep_places(&mut a, back, &wins);
        true
    });
    if told && !back {
        return;
    }
    // Coming back waits a little more: the press that did it, and what a
    // board's memo tells of itself, arrive after the event.
    let wait = Duration::from_millis(if back { 20 } else { 0 });
    let weak = app.clone();
    slint::Timer::single_shot(wait, move || {
        let Some(app) = weak.upgrade() else { return };
        if !told {
            keep_places(&mut app.borrow_mut(), back, &wins);
        }
        if !back {
            return;
        }
        let ids: Vec<i32> = {
            let a = app.borrow();
            wins(&a).into_iter().map(|i| a.wins[i].id).collect()
        };
        for id in ids {
            resume(&app, id, 40);
        }
    });
}

/// Marks each of `wins` as left or come back (`back`). Leaving keeps where
/// the cursor is in a line that is open; a second loss in a row finds none
/// open and changes nothing.
fn keep_places(a: &mut App, back: bool, wins: &impl Fn(&App) -> Vec<usize>) {
    let wins = wins(a);
    for &i in &wins {
        a.wins[i].left.away = !back;
    }
    if back {
        return;
    }
    let open = wins.iter().find_map(|&i| {
        let ui = &a.wins[i].ui;
        let l = ui.get_edit_line();
        let live = ui.get_view_mode() == "live" && !ui.get_source_shown();
        (live && l >= 0).then(|| (i, line_place(ui, l)))
    });
    if let Some((open, at)) = open {
        for i in wins {
            a.wins[i].left.at = (i == open).then_some(at);
        }
    }
}

/// Opens the line the memo `id` was left in, unless the keys went to
/// another place in the window meanwhile. `tries`: how often a press still
/// down is waited for.
fn resume(app: &Shared, id: i32, tries: u32) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let Some(at) = app.borrow().wins[i].left.at else {
        return;
    };
    // The press that brought the window forward ends first: it may choose
    // another line, and new rows would lose it.
    if ui.get_pressing() && tries > 0 {
        let weak = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(50), move || {
            if let Some(app) = weak.upgrade() {
                resume(&app, id, tries - 1);
            }
        });
        return;
    }
    // Left again meanwhile: the next coming back does it.
    if app.borrow().wins[i].left.away {
        return;
    }
    app.borrow_mut().wins[i].left.at = None;
    if ui.get_view_mode() == "live"
        && ui.get_edit_line() < 0
        && !ui.keys_taken()
        && !ui.get_pressing()
        && !ui.get_read_only()
        && ui.get_lock_stage() == 0
    {
        open_at(&ui, at);
    }
}

/// Where the cursor of the edited line `l` is in the whole text.
fn line_place(ui: &MemoUi, l: i32) -> usize {
    md::source_line_span(&ui.get_source(), to_index(l)).0 + to_index(ui.get_line_cursor().max(0))
}

/// Edits the line that holds the place `at` of the text, the cursor there.
fn open_at(ui: &MemoUi, at: usize) {
    let src = ui.get_source();
    let at = md::follow(&src, &src, at);
    let row = src[..at].matches('\n').count();
    let c = at - md::source_line_span(&src, row).0;
    line_start(ui, to_int::<i32>(row), to_int::<i32>(c));
}

/// Shows `text`, changed outside, in the memo window `i`. A cursor in the text stays where it was,
/// so what is typed next still goes in.
pub fn take_text(app: &Shared, i: usize, text: &str) {
    let ui = &app.borrow().wins[i].ui.clone_strong();
    let old = ui.get_source();
    let resume = app.borrow().wins[i].left.at;
    app.borrow_mut().wins[i].left.at = resume.map(|at| md::follow(&old, text, at));
    let l = ui.get_edit_line();
    let live = l >= 0 && ui.get_view_mode() == "live";
    let at = if live {
        line_place(ui, l)
    } else {
        to_index(ui.invoke_cursor().max(0))
    };
    // Not while a menu or a button has the keys: they stay there.
    let typing = ui.get_typing();
    ui.set_source(text.into());
    ui.set_edit_line(-1);
    live_relines(ui);
    if !typing || ui.get_read_only() {
        return;
    }
    let at = md::follow(&old, text, at);
    if live {
        open_at(ui, at);
    } else {
        ui.invoke_select(to_int::<i32>(at), to_int::<i32>(at));
    }
}

/// Put `new` (one or more lines, joined by \n) in place of source lines
/// `at..at + count` and edit the line holding byte `cursor` of `new`.
pub fn line_replace(
    app: &Shared,
    id: i32,
    ui: &MemoUi,
    at: usize,
    count: usize,
    new: &str,
    cursor: usize,
) {
    let parts: Vec<&str> = new.split('\n').collect();
    let src = md::replace_lines(&ui.get_source(), at, count, &parts);
    ui.set_source(src.into());
    // Which of the new lines the cursor is on, and where in it.
    let (mut k, mut c) = (0usize, cursor.min(new.len()));
    for p in &parts {
        if c <= p.len() {
            break;
        }
        c -= p.len() + 1;
        k += 1;
    }
    let k = k.min(parts.len() - 1);
    with_win(&Rc::downgrade(app), id, |a, i| {
        a.wins[i].dirty = true;
        a.wins[i].edited_at = Instant::now();
    });
    line_start(ui, to_int::<i32>(at + k), to_int::<i32>(c));
}

pub fn live_key(app: &Shared, id: i32, key: &str, anchor: usize, cursor: usize) -> bool {
    let i = app.borrow().win(id);
    let Some(i) = i else { return false };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let l = ui.get_edit_line();
    if l < 0 {
        return false;
    }
    let l = to_index(l);
    let src = ui.get_source().to_string();
    let lines = md::source_lines(&src);
    let Some(&cur) = lines.get(l) else {
        return false;
    };
    match key {
        "enter" => {
            // A list goes on (or ends on an empty item); else the line splits.
            // With the next line, so a table row knows whether it is the last.
            let (with, count) = match lines.get(l + 1) {
                Some(next) => (format!("{cur}\n{next}"), 2),
                None => (cur.to_string(), 1),
            };
            let e = md::enter(&with, cursor).unwrap_or_else(|| {
                let c = cursor.min(cur.len());
                md::Edit {
                    text: format!("{}\n{}", &with[..c], &with[c..]),
                    anchor: c + 1,
                    cursor: c + 1,
                }
            });
            line_replace(app, id, &ui, l, count, &e.text, e.cursor);
        }
        "join-up" => {
            if l == 0 {
                return false;
            }
            let prev = lines[l - 1];
            let joined = format!("{prev}{cur}");
            line_replace(app, id, &ui, l - 1, 2, &joined, prev.len());
        }
        "join-down" => {
            if cursor < cur.len() || l + 1 >= lines.len() {
                return false;
            }
            let joined = format!("{cur}{}", lines[l + 1]);
            line_replace(app, id, &ui, l, 2, &joined, cur.len());
        }
        "up" | "down" => {
            let to = if key == "up" {
                l.checked_sub(1)
            } else {
                Some(l + 1).filter(|n| *n < lines.len())
            };
            let Some(to) = to else { return true };
            // The same column, by letters.
            let col = cur[..cursor.min(cur.len())].chars().count();
            let target = lines[to];
            let c = target
                .char_indices()
                .nth(col)
                .map_or(target.len(), |(b, _)| b);
            line_start(&ui, to_int::<i32>(to), to_int::<i32>(c));
        }
        "done" => {
            ui.set_edit_line(-1);
            live_relines(&ui);
            // The window keeps the keys (Ctrl+E…) once no line is edited.
            ui.invoke_focus_keys();
        }
        cmd => {
            let e = match cmd {
                "bold" => md::wrap(cur, anchor, cursor, "**"),
                "italic" => md::wrap(cur, anchor, cursor, "*"),
                "code" => md::wrap(cur, anchor, cursor, "`"),
                "strike" => md::wrap(cur, anchor, cursor, "~~"),
                "link" => md::link(cur, anchor, cursor),
                "check" => md::toggle_checkbox(cur, anchor, cursor),
                "h1" | "h2" | "h3" => md::heading(cur, cursor, cmd.as_bytes()[1] - b'0'),
                _ => return false,
            };
            line_replace(app, id, &ui, l, 1, &e.text, e.cursor);
        }
    }
    true
}

/// The list's sync button and F5 in every window: sign in again when the
/// sign-in is lost, sync now when sync is on, else the settings page.
pub fn sync_key(app: &Shared) {
    let (auth, on) = (app.borrow().sync.auth, app.borrow().sync.on);
    if auth {
        sync::sign_in_again(app);
    } else if on {
        sync::start(app, true, false);
    } else {
        show_page(app, "settings");
    }
}

pub fn memo_command(app: &Shared, id: i32, cmd: &str, anchor: usize, cursor: usize) -> bool {
    let i = app.borrow().win(id);
    let Some(i) = i else { return false };
    let ui = app.borrow().wins[i].ui.clone_strong();
    if ui.get_read_only()
        && !matches!(
            cmd,
            "delete" | "find" | "help" | "sync" | "settings" | "look"
        )
    {
        return false;
    }
    let src = ui.get_source().to_string();
    if cmd == "table" {
        // The source: at the cursor. Rendered: after the edited line, else
        // at the end; then the header's first cell is edited.
        let shown = ui.get_source_shown();
        let at = if shown {
            cursor
        } else if ui.get_edit_line() >= 0 {
            md::source_line_span(&src, to_index(ui.get_edit_line())).1
        } else {
            src.len()
        };
        let e = md::insert_table(&src, at);
        ui.set_source(e.text.clone().into());
        sync_src_lines(&ui);
        {
            let mut a = app.borrow_mut();
            a.wins[i].dirty = true;
            a.wins[i].edited_at = Instant::now();
        }
        if shown {
            ui.invoke_select(to_int::<i32>(e.cursor), to_int::<i32>(e.cursor));
        } else {
            let line = e.text[..e.cursor].matches('\n').count();
            let start = md::source_line_span(&e.text, line).0;
            if ui.get_view_mode() == "live" {
                line_start(&ui, to_int::<i32>(line), to_int::<i32>(e.cursor - start));
            } else {
                live_relines(&ui);
            }
        }
        return true;
    }
    let edit = match cmd {
        "enter" => md::enter(&src, cursor),
        "bold" => Some(md::wrap(&src, anchor, cursor, "**")),
        "italic" => Some(md::wrap(&src, anchor, cursor, "*")),
        "code" => Some(md::wrap(&src, anchor, cursor, "`")),
        "strike" => Some(md::wrap(&src, anchor, cursor, "~~")),
        "link" => Some(md::link(&src, anchor, cursor)),
        "check" => Some(md::toggle_checkbox(&src, anchor, cursor)),
        "h1" | "h2" | "h3" => Some(md::heading(&src, cursor, cmd.as_bytes()[1] - b'0')),
        "delete" => {
            delete_memo(app, id);
            return true;
        }
        "help" => {
            show_page(app, "help");
            return true;
        }
        "settings" => {
            show_page(app, "settings");
            return true;
        }
        "sync" => {
            sync_key(app);
            return true;
        }
        "look" => {
            look_next(app);
            return true;
        }
        "find" => {
            show_list(app, true);
            return true;
        }
        _ => None,
    };
    let Some(e) = edit else { return false };
    ui.set_source(e.text.into());
    sync_src_lines(&ui);
    ui.invoke_select(to_int::<i32>(e.anchor), to_int::<i32>(e.cursor));
    let mut a = app.borrow_mut();
    a.wins[i].dirty = true;
    a.wins[i].edited_at = Instant::now();
    true
}
