//! The short tips dialog.

use crate::app::Shared;
use crate::i18n;

const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
    ("ko-phone", include_str!("../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../docs/tips-phone-en.md")),
];

fn tips_list(wide: bool) -> Vec<(String, String)> {
    use glasslet_shell::tips;
    tips::parse(&tips::for_width(tips::pick_here(&TIPS, i18n::lang()), wide))
}

/// A press in the tips dialog or the menu's "Short tips".
pub fn tips_act(app: &Shared, id: &str) {
    let mut a = app.borrow_mut();
    let n = tips_list(!a.ui.get_mobile()).len();
    let mut show = a.settings.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

/// The short tips on the first start (or when asked for at start).
pub fn tips_start(app: &Shared) {
    let mut a = app.borrow_mut();
    let mut show = a.settings.show_tips;
    if a.tips.start(&mut show) {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

pub fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list(!a.ui.get_mobile()));
    let ui = &a.ui;
    ui.set_tip_title(title.into());
    ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    ui.set_tip_page(page.into());
    ui.set_tips_on_start(a.settings.show_tips == Some(true));
    ui.set_tips_open(a.tips.open);
    if a.tips.open {
        ui.invoke_focus_keys();
    }
}
