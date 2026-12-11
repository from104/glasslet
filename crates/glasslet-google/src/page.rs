//! The page the browser lands on after Google sign-in (the loopback
//! redirect): Suite glass in the app's language and look, with a short
//! arrival (docs/GOOGLE-SIGN-IN.md). No script, no outside file.

const TEMPLATE: &str = include_str!("page.html");

// The check and the cross, drawn in the mark's 76 × 76 box.
const CHECK: &str = "M24 39.5 34 49 53 28";
const CROSS: &str = "M28 28 48 48M48 28 28 48";

/// How the page shows: from the app (`glasslet_shell::shown`), else the
/// browser decides (`None`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// "ko" or "en".
    pub lang: &'static str,
    pub light: Option<bool>,
    pub reduce_motion: Option<bool>,
    /// The app's "Animation" setting (off: nothing moves or fades).
    pub animations: Option<bool>,
}

impl Style {
    /// The app's language and look now; the browser's `Accept-Language`
    /// when the app set no language (the CLI).
    pub fn now(accept_language: &str) -> Style {
        let shown = glasslet_shell::shown::lang();
        Style {
            lang: shown.unwrap_or_else(|| browser_lang(accept_language)),
            light: glasslet_shell::shown::light(),
            reduce_motion: glasslet_shell::shown::reduce_motion(),
            animations: glasslet_shell::shown::animations(),
        }
    }
}

/// "ko" when the browser puts Korean first, else "en".
fn browser_lang(accept: &str) -> &'static str {
    // The language with the highest q (the first of equals).
    let mut best = ("", 0.0f32);
    for part in accept.split(',') {
        let mut it = part.split(';');
        let tag = it.next().unwrap_or("").trim();
        let q = it
            .find_map(|p| p.trim().strip_prefix("q="))
            .and_then(|q| q.trim().parse().ok())
            .unwrap_or(1.0);
        if !tag.is_empty() && q > best.1 {
            best = (tag, q);
        }
    }
    let tag = best.0.to_ascii_lowercase();
    if tag == "ko" || tag.starts_with("ko-") {
        "ko"
    } else {
        "en"
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// The whole page: signed in (`ok`) or not finished.
pub fn html(app: &str, ok: bool, style: Style) -> String {
    let ko = style.lang == "ko";
    let app = escape(if app.is_empty() { "Glasslet" } else { app });
    let (title, head, body) = match (ko, ok) {
        (true, true) => (
            "로그인 완료",
            "로그인했습니다".to_string(),
            format!("나머지는 {app} 앱이 마무리합니다. 이 탭을 닫고 앱으로 돌아가십시오."),
        ),
        (true, false) => (
            "로그인 실패",
            "로그인을 마치지 못했습니다".to_string(),
            "앱으로 돌아가 다시 시도해 주십시오. 이 탭은 닫아도 됩니다.".to_string(),
        ),
        (false, true) => (
            "Signed in",
            "You're signed in".to_string(),
            format!("{app} finishes the rest. You can close this tab and go back to the app."),
        ),
        (false, false) => (
            "Sign-in did not finish",
            "Sign-in didn't finish".to_string(),
            format!("Go back to {app} and try again. You can close this tab."),
        ),
    };
    let foot = if ko {
        "이 페이지는 이 PC에서 실행 중인 앱이 보여 줍니다."
    } else {
        "This page comes from the app running on this PC."
    };
    let (theme, scheme) = match style.light {
        Some(true) => ("light", "light"),
        Some(false) => ("dark", "dark"),
        None => ("auto", "light dark"),
    };
    // UX-GUIDELINES §9: the app's "Animation" off stops all of it; the
    // desktop's less motion keeps the fades and drops the moves.
    let motion = match (style.animations, style.reduce_motion) {
        (Some(false), _) => "still",
        (_, Some(true)) => "reduce",
        (_, Some(false)) => "motion-full",
        (_, None) => "motion-auto",
    };
    let title = format!("{app} — {title}");
    fill(
        TEMPLATE,
        &[
            ("LANG", if ko { "ko" } else { "en" }),
            ("THEME", theme),
            ("SCHEME", scheme),
            ("MOTION", motion),
            ("KIND", if ok { "ok" } else { "fail" }),
            ("TITLE", &title),
            ("PATH", if ok { CHECK } else { CROSS }),
            ("HEAD", &head),
            ("BODY", &body),
            ("FOOT", foot),
            ("APP", &app),
        ],
    )
}

/// Fills each `{{KEY}}` of `t` in one pass, so a value is never read again
/// as a slot (an app name with `{{BODY}}` in it stays text).
fn fill(t: &str, slots: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(t.len() + 1024);
    let mut rest = t;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("}}").and_then(|j| {
            slots
                .iter()
                .find(|(k, _)| *k == &after[..j])
                .map(|(_, v)| (j, v))
        }) {
            Some((j, v)) => {
                out.push_str(v);
                rest = &after[j + 2..];
            }
            None => {
                out.push_str("{{");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The HTTP answer that carries the page: no cache, and nothing the page
/// may load or run (it needs only its own style).
pub fn response(page: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const KO_DARK: Style = Style {
        lang: "ko",
        light: Some(false),
        reduce_motion: Some(false),
        animations: Some(true),
    };

    #[test]
    fn says_it_in_the_language() {
        let p = html("Glasslet", true, KO_DARK);
        assert!(p.contains("로그인했습니다") && p.contains("lang=\"ko\"") && p.contains(CHECK));
        let p = html(
            "Glasslet",
            false,
            Style {
                lang: "en",
                ..KO_DARK
            },
        );
        assert!(
            p.contains("Sign-in didn't finish")
                && p.contains("class=\"dark motion-full fail\"")
                && p.contains(CROSS)
        );
        assert!(!p.contains("{{"), "every slot filled");
        let p = html(
            "G",
            true,
            Style {
                animations: Some(false),
                reduce_motion: Some(true),
                ..KO_DARK
            },
        );
        assert!(
            p.contains("class=\"dark still ok\""),
            "the app's Animation off wins"
        );
    }

    #[test]
    fn the_browser_decides_what_the_app_did_not_say() {
        let p = html(
            "G",
            true,
            Style {
                lang: "en",
                light: None,
                reduce_motion: None,
                animations: None,
            },
        );
        assert!(
            p.contains("class=\"auto motion-auto ok\"") && p.contains("content=\"light dark\"")
        );
        assert_eq!(browser_lang("ko-KR,ko;q=0.9,en;q=0.8"), "ko");
        assert_eq!(browser_lang("en-US,ko;q=0.5"), "en");
        assert_eq!(browser_lang(""), "en");
        assert_eq!(
            browser_lang("en;q=0.5, ko;q=0.9"),
            "ko",
            "the highest q wins"
        );
        assert_eq!(browser_lang("ko;q=0, en"), "en");
        assert_eq!(browser_lang("kok"), "en", "Konkani is not Korean");
    }

    #[test]
    fn the_app_name_is_text() {
        let p = html("<b>x</b>", true, KO_DARK);
        assert!(p.contains("&lt;b&gt;x&lt;/b&gt;") && !p.contains("<b>x"));
        let p = html("{{BODY}}", true, KO_DARK);
        assert_eq!(
            p.matches("{{BODY}}").count(),
            3,
            "a slot in the name stays text (title, brand, body)"
        );
    }

    #[test]
    fn the_answer_has_the_length_and_no_script() {
        let r = response("héllo");
        assert!(
            r.contains("Content-Length: 6\r\n")
                && r.contains("default-src 'none'")
                && r.ends_with("héllo")
        );
    }
}
