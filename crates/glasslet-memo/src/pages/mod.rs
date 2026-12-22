//! The list window's pages.

pub mod settings;
pub mod tips;
pub mod trash;

use crate::DocRow;
use crate::app::Shared;
use crate::list::show_list;
use crate::pages::settings::refresh_settings;
use crate::pages::tips::help_text;
use crate::pages::trash::refresh_trash;
use glasslet_memo_core::i18n::t;
use slint::{ModelRc, VecModel};

/// The suite's About page (`glasslet_shell::about`).
fn about_rows() -> ModelRc<DocRow> {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Memo",
        env!("CARGO_PKG_VERSION"),
        "Glass sticky notes: memos as Markdown files, boards, and Google Drive sync.",
        "Rust · Slint",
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
    ModelRc::new(VecModel::from(rows))
}

pub fn show_page(app: &Shared, page: &str) {
    show_list(app, false);
    match page {
        "settings" => refresh_settings(app),
        "trash" => refresh_trash(app),
        "help" => app.borrow().list.set_help_text(help_text().into()),
        "about" => app.borrow().list.set_about_rows(about_rows()),
        _ => {}
    }
    app.borrow().list.set_page(page.into());
}

/// New rows for a list the user may be stepping through with the keys:
/// same length, the rows change in place (the focused one stays); else a
/// new model.
pub fn keep_rows<T: Clone + PartialEq + 'static>(
    cur: &ModelRc<T>,
    new: Vec<T>,
) -> Option<ModelRc<T>> {
    use slint::Model;
    if cur.row_count() == new.len() && !new.is_empty() {
        for (i, r) in new.into_iter().enumerate() {
            if cur.row_data(i).as_ref() != Some(&r) {
                cur.set_row_data(i, r);
            }
        }
        None
    } else {
        Some(ModelRc::new(VecModel::from(new)))
    }
}
