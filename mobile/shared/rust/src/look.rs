//! Light or dark for the Android apps, as `glasslet_shell::look` on the
//! desktop: the app's own mode (a `look` file in its folder) and the
//! phone's dark theme, which the app reports (`set_system_light`, polled
//! from [`crate::system_dark`]).
use glasslet_num::to_int;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

pub const AUTO: i32 = 0;
pub const LIGHT: i32 = 1;

// mode in bits 0-1, the phone is light in bit 2.
static STATE: AtomicU32 = AtomicU32::new(4);

/// What applies a look: the mode and whether the phone is light.
type Apply = Box<dyn Fn(i32, bool)>;

thread_local! {
    // The app's config folder name ("calc", "memo"), from `follow`.
    static APP: RefCell<Option<String>> = const { RefCell::new(None) };
    static APPLY: RefCell<Option<Apply>> = const { RefCell::new(None) };
}

fn file() -> Option<PathBuf> {
    APP.with(|a| a.borrow().clone())
        .and_then(|app| glasslet_shell::paths::config_root().map(|r| r.join(app).join("look")))
}

fn store(mode: Option<i32>, light: Option<bool>) {
    let old = STATE.load(Ordering::SeqCst);
    let m = mode.map_or(old & 3, |m| to_int(m.clamp(0, 2)));
    let l = light.map_or(old & 4, |l| if l { 4 } else { 0 });
    STATE.store(m | l, Ordering::SeqCst);
    // Later, on the UI thread, as glasslet_shell::look does: the caller may
    // be holding the app's state (Memo's settings), which `apply` reads.
    let _ = slint::invoke_from_event_loop(|| {
        let (m, l) = current();
        APPLY.with(|a| {
            if let Some(f) = &*a.borrow() {
                f(m, l);
            }
        });
        // The system bars' icons follow the app's look (the official
        // WindowInsetsController), so they stay readable over it.
        crate::java::set_light_bars(self::light());
    });
}

pub fn set_mode(m: i32) {
    if let Some(f) = file() {
        let word = ["auto", "light", "dark"][to_int::<usize>(m.clamp(0, 2))];
        let _ = glasslet_shell::paths::write_atomic(&f, &format!("{word}\n"));
    }
    store(Some(m), None);
}

#[must_use]
pub fn next(m: i32) -> i32 {
    (m + 1).rem_euclid(3)
}

pub fn current() -> (i32, bool) {
    let s = STATE.load(Ordering::SeqCst);
    (to_int(s & 3), s & 4 != 0)
}

#[must_use]
pub fn light() -> bool {
    let (m, l) = current();
    m == LIGHT || (m == AUTO && l)
}

#[must_use]
pub fn mark() -> &'static str {
    if light() { "#b26a00" } else { "#ffd54f" }
}

/// Android's "remove animations" reaches Slint's own animation
/// switch; the view's motion token stays on.
#[must_use]
pub fn reduce_motion() -> bool {
    false
}

/// Android's high-contrast text is not readable by apps (a hidden setting);
/// the glass stays as set.
#[must_use]
pub fn high_contrast() -> bool {
    false
}

/// The phone's theme changed (from the view).
pub fn set_system_light(light: bool) {
    store(None, Some(light));
}

pub fn follow(app: &str, apply: impl Fn(i32, bool) + 'static) {
    APP.with(|a| *a.borrow_mut() = Some(app.to_string()));
    let saved = file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map_or(AUTO, |s| match s.trim() {
            "light" => 1,
            "dark" => 2,
            _ => AUTO,
        });
    APPLY.with(|a| *a.borrow_mut() = Some(Box::new(apply)));
    store(Some(saved), None);
}

/// Follows the phone's dark theme while the returned timer lives: checked
/// every second, as Slint's Palette would cost 0.5 MB (glasslet-ui base.slint).
#[must_use]
pub fn follow_system() -> slint::Timer {
    let check = || {
        if let Some(dark) = crate::system_dark()
            && current().1 == dark
        {
            set_system_light(!dark);
        }
    };
    check();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(1),
        check,
    );
    timer
}
