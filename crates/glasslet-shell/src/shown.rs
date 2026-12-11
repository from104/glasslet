//! How the app shows itself now (its language, light or dark, less motion,
//! its animation setting),
//! for a page it makes outside its windows: the browser page after Google
//! sign-in (glasslet-google `page`). The app sets these; anything reads
//! them. Nothing set (the CLI) means "ask the browser".

use std::sync::atomic::{AtomicU8, Ordering};

// 0 not set, 1 English, 2 Korean.
static LANG: AtomicU8 = AtomicU8::new(0);
// 0 not set, 1 light, 2 dark.
static LIGHT: AtomicU8 = AtomicU8::new(0);
// 0 not set, 1 full motion, 2 less motion.
static MOTION: AtomicU8 = AtomicU8::new(0);
// 0 not set, 1 on, 2 off (the app's own "Animation" setting).
static ANIM: AtomicU8 = AtomicU8::new(0);

/// The app's language now ("ko…" is Korean, anything else English).
pub fn set_lang(code: &str) {
    LANG.store(
        if code.starts_with("ko") { 2 } else { 1 },
        Ordering::Relaxed,
    );
}

/// "ko" or "en", if the app said.
pub fn lang() -> Option<&'static str> {
    match LANG.load(Ordering::Relaxed) {
        1 => Some("en"),
        2 => Some("ko"),
        _ => None,
    }
}

/// The app's glass is light (true) or dark (false) now.
pub fn set_light(light: bool) {
    LIGHT.store(if light { 1 } else { 2 }, Ordering::Relaxed);
}

/// Light or dark, if the app said.
pub fn light() -> Option<bool> {
    match LIGHT.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// The desktop asks for less motion (as the app last knew it).
pub fn set_reduce_motion(on: bool) {
    MOTION.store(if on { 2 } else { 1 }, Ordering::Relaxed);
}

/// Less motion, if the app said.
pub fn reduce_motion() -> Option<bool> {
    match MOTION.load(Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// The app's "Animation" setting (off stops everything, UX-GUIDELINES §9).
pub fn set_animations(on: bool) {
    ANIM.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}

/// The app's "Animation" setting, if the app said.
pub fn animations() -> Option<bool> {
    match ANIM.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_then_read() {
        set_lang("ko-KR");
        assert_eq!(lang(), Some("ko"));
        set_lang("en");
        assert_eq!(lang(), Some("en"));
        set_light(true);
        assert_eq!(light(), Some(true));
        set_reduce_motion(true);
        assert_eq!(reduce_motion(), Some(true));
        set_animations(false);
        assert_eq!(animations(), Some(false));
    }
}
