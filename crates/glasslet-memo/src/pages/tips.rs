//! The tips dialog and the help page.

use crate::app::Shared;
use glasslet_memo_core::i18n::{self, t};

const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../../docs/tips-ko.md")),
    ("en", include_str!("../../docs/tips-en.md")),
    ("ko-phone", include_str!("../../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../../docs/tips-phone-en.md")),
];

/// `two`: a phone's memo is beside the list.
fn tips_list(two: bool) -> Vec<(String, String)> {
    use glasslet_shell::tips;
    tips::parse(&tips::for_width(tips::pick_here(&TIPS, i18n::lang()), two))
}

/// A press in the tips dialog or the menu's "Short tips".
pub fn tips_act(app: &Shared, id: &str) {
    let mut a = app.borrow_mut();
    let n = tips_list(a.list.get_two()).len();
    let mut show = a.prefs.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.prefs.show_tips = show;
        a.save_prefs();
    }
    drop(a);
    show_tips(app);
}

/// The short tips on the first start (or when asked for at start).
pub fn tips_start(app: &Shared) {
    let mut a = app.borrow_mut();
    let mut show = a.prefs.show_tips;
    if a.tips.start(&mut show) {
        a.prefs.show_tips = show;
        a.save_prefs();
    }
    drop(a);
    show_tips(app);
}

pub fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list(a.list.get_two()));
    let ui = &a.list;
    ui.set_tip_title(title.into());
    ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    ui.set_tip_page(page.into());
    ui.set_tips_on_start(a.prefs.show_tips == Some(true));
    ui.set_tips_open(a.tips.open);
    if a.tips.open {
        ui.invoke_focus_keys();
    }
}

pub fn help_text() -> String {
    [
        t("Each memo is a small glass window on the desktop. It stays where you left it, also after a restart."),
        "",
        t("A memo is a plain .md file, a board is a folder: open them with any editor."),
        "",
        t("To delete a board, use its menu: a right press on the bare board or on its name in the list (a long press on a phone). Its memos go to the trash."),
        "",
        t("Keys in a memo"),
        "",
    ]
    .join("\n")
        + &[
            ("Ctrl+N", "New memo"),
            ("Ctrl+E", "Source ↔ rendered"),
            ("Ctrl+B / Ctrl+I", "Bold / italic"),
            ("Ctrl+K", "Link"),
            ("Ctrl+L", "Checkbox"),
            ("Ctrl+1 … 3", "Heading"),
            ("Ctrl+W", "Hide memo"),
            ("Ctrl+T", "Strikethrough"),
            ("Ctrl+D", "Delete memo"),
            ("Ctrl+F", "Search memos"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("Esc", "Close a pop-up"),
            ("F1", "Help"),
        ]
        .iter()
        .map(|(k, v)| format!("{k}  —  {}", t(v)))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n\n"
        + t("Keys in the list")
        + "\n"
        + &[
            ("/ · Ctrl+F", "Search"),
            ("↑ ↓ · Enter", "Choose, open"),
            ("Home End PgUp PgDn", "Jump in the list"),
            ("Ctrl+click · Shift+click", "Pick several"),
            ("Ctrl+A", "Pick all"),
            ("Delete", "Delete memo"),
            ("Ctrl+Z", "Undo delete"),
            ("Ctrl+N", "New memo"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("F6", "Short tips"),
            ("? · F1", "Help"),
            ("Esc", "Back"),
        ]
        .iter()
        .map(|(k, v)| format!("{k}  —  {}", t(v)))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n\n"
        + t("Keys on a board")
        + "\n"
        + &[
            ("Ctrl+N", "New memo"),
            ("Ctrl+F", "Search"),
            ("F2", "Rename board"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("Esc", "Close a pop-up"),
            ("? · F1", "Help"),
        ]
            .iter()
            .map(|(k, v)| format!("{k}  —  {}", t(v)))
            .collect::<Vec<_>>()
            .join("\n")
        + "\n\n"
        + &[
            t("Sync"),
            "",
            t("Google Drive: Settings → Google Drive sync. Memos go to a hidden app folder in your Drive; every PC signed in to the same account gets them."),
            t("Once, in Google Cloud Console (the same project as Glasslet Day): turn on the Google Drive API, add the drive.appdata scope to the consent screen, make a Desktop OAuth client and download its JSON to Downloads. Put the consent screen in production, or Google ends the sign-in after 7 days."),
            t("Nothing is lost: a memo edited on two PCs keeps both (a conflict copy), a memo deleted on one PC goes to the trash on the others, and an edit wins over a delete."),
            t("A synced folder instead: Settings → Change the data folder… (Dropbox, OneDrive, Syncthing). That program does the syncing; its conflict copies show apart."),
            t("Command line: glasslet-cli memo sync, memo sync status."),
        ]
        .join("\n")
}
