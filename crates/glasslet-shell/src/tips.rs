//! Short tips (`QCalc` `ShowTips`) for every app: a Markdown file per language,
//! tips split by a `%%` line, each with a `#### ` title. glasslet-ui's
//! `TipsDialog` shows one at a time.

use glasslet_num::to_int;
/// The tips of `src`: (title, body Markdown). Slint's `StyledText` has no
/// headings, so a second `#### ` heading becomes an underlined line.
#[must_use]
pub fn parse(src: &str) -> Vec<(String, String)> {
    // A Windows checkout may turn the files' line ends into CRLF.
    src.replace("\r\n", "\n")
        .split("\n%%\n")
        .map(|tip| {
            let mut title = String::new();
            let mut body = Vec::new();
            for line in tip.trim().lines() {
                match line.strip_prefix("#### ") {
                    Some(h) if title.is_empty() => title = h.to_string(),
                    Some(h) => body.push(format!("<u>{h}</u>")),
                    None => body.push(line.to_string()),
                }
            }
            (title, body.join("\n").trim().to_string())
        })
        .filter(|(t, b)| !t.is_empty() || !b.is_empty())
        .collect()
}

/// `src` for a window of this width: a line that starts with `[narrow] ` or
/// `[wide] ` is kept only for that layout (a tablet's or an open foldable's
/// buttons are not where a phone's are).
#[must_use]
pub fn for_width(src: &str, wide: bool) -> String {
    let (keep, drop) = if wide {
        ("[wide] ", "[narrow] ")
    } else {
        ("[narrow] ", "[wide] ")
    };
    src.lines()
        .filter(|l| !l.starts_with(drop))
        .map(|l| l.strip_prefix(keep).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The source for `lang` from (language, source) pairs; English otherwise.
#[must_use]
pub fn pick<'a>(all: &[(&str, &'a str)], lang: &str) -> &'a str {
    all.iter()
        .find(|(l, _)| *l == lang)
        .or_else(|| all.iter().find(|(l, _)| *l == "en"))
        .map_or("", |(_, s)| s)
}

/// The source for `lang` on this device: on a phone, `{lang}-phone` (tips
/// that name taps, not keys), else `en-phone`, else the desktop's.
#[must_use]
pub fn pick_here<'a>(all: &[(&str, &'a str)], lang: &str) -> &'a str {
    pick_for(all, lang, cfg!(target_os = "android"))
}

fn pick_for<'a>(all: &[(&str, &'a str)], lang: &str, phone: bool) -> &'a str {
    if phone {
        let want = format!("{lang}-phone");
        if let Some((_, s)) = all
            .iter()
            .find(|(l, _)| *l == want)
            .or_else(|| all.iter().find(|(l, _)| *l == "en-phone"))
        {
            return s;
        }
    }
    pick(all, lang)
}

/// Whether the tips open at start. `show` is the app's `show_tips` setting:
/// `None` before the first run (they open once), then the checkbox.
#[must_use]
pub fn open_at_start(show: Option<bool>) -> bool {
    show.unwrap_or(true)
}

/// `index` moved by `step` (±1) round `len` tips.
#[must_use]
pub fn step(index: usize, step: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let len = to_int::<i64>(len);
    to_int::<usize>((to_int::<i64>(index) + i64::from(step)).rem_euclid(len))
}

/// The dialog's state in an app: open or not, and which tip.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tips {
    pub open: bool,
    pub index: usize,
}

impl Tips {
    /// At start: open them on the first run (then `show` becomes
    /// `Some(false)`) or when the checkbox says so. True when `show`
    /// changed and the settings need saving.
    pub fn start(&mut self, show: &mut Option<bool>) -> bool {
        self.open = open_at_start(*show);
        if show.is_none() {
            *show = Some(false);
            return true;
        }
        false
    }

    /// A press from the dialog or the menu: "tips" (open or close),
    /// "tips-close", "tip-prev", "tip-next", "tips-on-start". Returns
    /// (handled, settings changed).
    pub fn press(&mut self, id: &str, show: &mut Option<bool>, len: usize) -> (bool, bool) {
        match id {
            "tips" => self.open = !self.open,
            "tips-close" => self.open = false,
            "tip-prev" => self.index = step(self.index, -1, len),
            "tip-next" => self.index = step(self.index, 1, len),
            "tips-on-start" => {
                *show = Some(!show.unwrap_or(false));
                return (true, true);
            }
            _ => return (false, false),
        }
        (true, false)
    }

    /// The tip to show from `tips`: (title, body Markdown, "3/8").
    #[must_use]
    pub fn view(&self, tips: &[(String, String)]) -> (String, String, String) {
        let n = tips.len();
        let i = if n == 0 { 0 } else { self.index % n };
        let (t, b) = tips.get(i).cloned().unwrap_or_default();
        (t, b, format!("{}/{}", i + 1, n.max(1)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_for_one_layout() {
        let src = "both\n[narrow] - a\n[wide] - b";
        assert_eq!(super::for_width(src, false), "both\n- a");
        assert_eq!(super::for_width(src, true), "both\n- b");
    }
}
