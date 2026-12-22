//! Full screen's bookkeeping, without a window (GCAL-PARITY §E.3): the
//! words a request takes, and which geometry an app saves. Pure, so the CLI
//! (built without the `window` feature) and the tests use it too;
//! [`crate::native::Fullscreen`] feeds it the window's state.

/// A window's size and place: logical size, physical top left where known
/// (as `crate::window::geometry`).
pub type Geometry = ((u32, u32), Option<(i32, i32)>);

/// `on` / `off` for a full screen request; anything else (`toggle`) flips.
#[must_use]
pub fn on_off(word: &str) -> Option<bool> {
    match word {
        "on" | "true" | "1" => Some(true),
        "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

/// The geometry to save (see [`Track::normal_geometry`]).
#[must_use]
pub fn pick_normal(fullscreen: bool, normal: Option<Geometry>, now: Geometry) -> Geometry {
    match (fullscreen, normal) {
        (true, Some(n)) => n,
        _ => now,
    }
}

/// How long the app's own request may take to reach the window's state (ms):
/// Qt changes its window state some time after the resize.
pub const SETTLE_MS: i64 = 1500;

/// Which big state a request asks for: the window manager's maximize (the
/// work area, panels left alone: the title bar button) or full screen (the
/// whole monitor: F11).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Big {
    #[default]
    Full,
    Max,
}

/// True when `size` covers one of the `big` sizes (logical, ±2 px: the
/// monitor, its work area): the window manager has made it full screen or
/// maximized, or not yet given the normal size back.
#[must_use]
pub fn screen_sized(size: (u32, u32), big: &[(u32, u32)]) -> bool {
    big.iter()
        .any(|&(w, h)| w > 0 && h > 0 && size.0 + 2 >= w && size.1 + 2 >= h)
}

/// What full screen knows (maximized counts as on: both keep the normal
/// geometry apart): the state last seen, the normal geometry, and a
/// request of the app's own still on its way.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Track {
    pub on: bool,
    pub normal: Option<Geometry>,
    asked: Option<(bool, i64)>,
}

impl Track {
    /// The normal geometry saved last time, before the window says anything:
    /// a full screen the window manager starts at once still has one.
    pub fn seed(&mut self, g: Geometry) {
        if self.normal.is_none() {
            self.normal = Some(g);
        }
    }

    /// The app asks for `on`; the window is `was` full screen and `now` this
    /// big; `t` ms.
    pub fn ask(&mut self, on: bool, was: bool, now: Geometry, screen: &[(u32, u32)], t: i64) {
        if on && !was && sized(now) && !screen_sized(now.0, screen) {
            self.normal = Some(now);
        }
        self.on = on;
        self.asked = Some((on, t));
    }

    fn waiting(&self, t: i64) -> Option<bool> {
        self.asked
            .filter(|&(_, t0)| (t - t0).abs() < SETTLE_MS)
            .map(|(on, _)| on)
    }

    /// A moment after a resize or move: `Some(state)` when the window manager
    /// changed it. While the app's own request is on its way nothing changes
    /// (no flip back); a screen-sized window is never the normal geometry.
    pub fn sync(
        &mut self,
        is_full: bool,
        now: Geometry,
        screen: &[(u32, u32)],
        t: i64,
    ) -> Option<bool> {
        // The request stays until it settles: the window manager may give
        // the normal size back after the state (agy 2차 #10).
        let waiting = self.waiting(t);
        match waiting {
            Some(want) if want != is_full => return None,
            Some(_) => {}
            None => self.asked = None,
        }
        if is_full != self.on {
            self.on = is_full;
            return Some(is_full);
        }
        // Not while leaving: a size before the normal one comes back (the
        // screen's, or the screen less a panel) is no normal geometry.
        if !is_full && waiting.is_none() && sized(now) && !screen_sized(now.0, screen) {
            self.normal = Some(now);
        }
        None
    }

    /// The geometry to save: the normal one while full screen, while leaving
    /// it, or while the window still has the screen's size; else the window's.
    #[must_use]
    pub fn normal_geometry(
        &self,
        is_full: bool,
        now: Geometry,
        screen: &[(u32, u32)],
        t: i64,
    ) -> Geometry {
        // Asked for or on its way, leaving, or screen-sized: the normal one
        // (a quit during the switch, or Wayland with no screen size, agy 2차 #10).
        let switching = self.on || self.waiting(t).is_some();
        pick_normal(
            is_full || switching || !sized(now) || screen_sized(now.0, screen),
            self.normal,
            now,
        )
    }
}

/// A real size: a window not made yet reports none (0 × 0).
fn sized(g: Geometry) -> bool {
    g.0.0 > 0 && g.0.1 > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Geometry = ((760, 580), Some((100, 80)));
    const SCREEN: Geometry = ((1920, 1080), Some((0, 0)));
    const MON: &[(u32, u32)] = &[(1920, 1080)];

    #[test]
    fn normal_geometry_is_saved_not_the_screen() {
        assert_eq!(pick_normal(true, Some(NORMAL), SCREEN), NORMAL);
        assert_eq!(pick_normal(false, Some(NORMAL), SCREEN), SCREEN);
        // Full screen from the start with nothing kept: what there is.
        assert_eq!(pick_normal(true, None, SCREEN), SCREEN);
    }

    #[test]
    fn words() {
        assert_eq!(on_off("on"), Some(true));
        assert_eq!(on_off("0"), Some(false));
        assert_eq!(on_off("toggle"), None);
    }

    #[test]
    fn window_manager_full_screen_at_once_keeps_the_seed() {
        // Started at 760×580, sway `fullscreen toggle` before any resize.
        let mut t = Track::default();
        t.seed(NORMAL);
        // Qt's state lags: the first look still says normal, at screen size.
        assert_eq!(t.sync(false, SCREEN, MON, 0), None);
        assert_eq!(t.normal, Some(NORMAL));
        assert_eq!(t.sync(true, SCREEN, MON, 300), Some(true));
        assert_eq!(t.normal_geometry(true, SCREEN, MON, 400), NORMAL);
    }

    #[test]
    fn own_request_does_not_flip_back_while_on_its_way() {
        let mut t = Track::default();
        t.ask(true, false, NORMAL, MON, 0);
        // Qt has not changed its state yet.
        assert_eq!(t.sync(false, NORMAL, MON, 30), None);
        assert!(t.on);
        assert_eq!(t.sync(true, SCREEN, MON, 60), None);
        assert_eq!(t.normal, Some(NORMAL));
        // Long after, a real change by the window manager is followed.
        assert_eq!(t.sync(false, NORMAL, MON, 5000), Some(false));
    }

    #[test]
    fn leaving_then_quitting_before_the_size_comes_back() {
        let mut t = Track::default();
        t.ask(true, false, NORMAL, MON, 0);
        t.sync(true, SCREEN, MON, 50);
        t.ask(false, true, SCREEN, MON, 1000);
        // Not full screen any more, still the screen's size.
        assert_eq!(t.normal_geometry(false, SCREEN, MON, 1010), NORMAL);
        // The state is off but the size has not come back: still the normal.
        assert_eq!(t.sync(false, SCREEN, MON, 1040), None);
        assert_eq!(t.normal_geometry(false, SCREEN, MON, 9000), NORMAL);
        // The normal size is back: that is saved (and kept).
        let moved = ((800, 600), Some((10, 10)));
        assert_eq!(t.sync(false, moved, MON, 9100), None);
        assert_eq!(t.normal_geometry(false, moved, MON, 9200), moved);
    }

    #[test]
    fn a_normal_window_follows_its_resizes() {
        let mut t = Track::default();
        t.seed(NORMAL);
        let g = ((900, 700), Some((5, 5)));
        assert_eq!(t.sync(false, g, MON, 0), None);
        assert_eq!(t.normal_geometry(false, g, MON, 10), g);
        // No monitor known: the window's own.
        assert_eq!(t.normal_geometry(false, SCREEN, &[], 10), SCREEN);
    }

    #[test]
    fn quit_while_entering_saves_the_normal_size() {
        // agy 2차 #10: F11 then quit before the state reaches the window;
        // Wayland gives no screen size, so the size alone cannot tell.
        let mut t = Track::default();
        t.ask(true, false, NORMAL, &[], 0);
        assert_eq!(t.normal_geometry(false, SCREEN, &[], 100), NORMAL);
        assert_eq!(t.normal_geometry(false, SCREEN, &[], 9000), NORMAL);
    }

    #[test]
    fn leaving_keeps_the_normal_until_the_request_settles() {
        // agy 2차 #10: the state is off, then a resize at the screen less a
        // panel comes before the normal size: not the normal one.
        let mut t = Track::default();
        t.ask(true, false, NORMAL, MON, 0);
        t.sync(true, SCREEN, MON, 50);
        t.ask(false, true, SCREEN, MON, 1000);
        assert_eq!(t.sync(false, SCREEN, MON, 1040), None);
        let inset = ((1920, 1040), Some((0, 40)));
        assert_eq!(t.sync(false, inset, MON, 1200), None);
        assert_eq!(t.normal, Some(NORMAL));
        assert_eq!(t.normal_geometry(false, inset, MON, 1300), NORMAL);
        // Settled: a normal window follows its resizes again.
        let back = ((800, 600), Some((10, 10)));
        assert_eq!(t.sync(false, back, MON, 4000), None);
        assert_eq!(t.normal, Some(back));
    }

    #[test]
    fn a_window_not_made_yet_keeps_the_seed() {
        // agy 2차 #10: full screen asked before the window exists (0 × 0).
        let mut t = Track::default();
        t.seed(NORMAL);
        t.ask(true, false, ((0, 0), None), MON, 0);
        assert_eq!(t.normal, Some(NORMAL));
        assert_eq!(t.sync(false, ((0, 0), None), MON, 3000), Some(false));
        assert_eq!(t.normal, Some(NORMAL));
        assert_eq!(t.normal_geometry(false, ((0, 0), None), MON, 3000), NORMAL);
    }

    // Maximize: the window gets the work area (the monitor less the panels),
    // which `big` lists beside the monitor.
    const BIGS: &[(u32, u32)] = &[(1920, 1080), (1920, 1040)];
    const WORK: Geometry = ((1920, 1040), Some((0, 40)));

    #[test]
    fn window_manager_maximize_keeps_the_normal() {
        // Super+Up or an edge drag: the resize comes before the state.
        let mut t = Track::default();
        t.seed(NORMAL);
        assert_eq!(t.sync(false, WORK, BIGS, 0), None);
        assert_eq!(t.normal, Some(NORMAL));
        assert_eq!(t.sync(true, WORK, BIGS, 30), Some(true));
        assert_eq!(t.normal_geometry(true, WORK, BIGS, 60), NORMAL);
    }

    #[test]
    fn own_maximize_then_quit_saves_the_normal() {
        let mut t = Track::default();
        t.ask(true, false, NORMAL, BIGS, 0);
        assert_eq!(t.sync(false, WORK, BIGS, 20), None);
        assert_eq!(t.sync(true, WORK, BIGS, 40), None);
        assert_eq!(t.normal_geometry(true, WORK, BIGS, 9000), NORMAL);
        // Restored: the normal size comes back and is followed again.
        t.ask(false, true, WORK, BIGS, 10_000);
        assert_eq!(t.sync(false, WORK, BIGS, 10_020), None);
        assert_eq!(t.normal_geometry(false, WORK, BIGS, 10_030), NORMAL);
        assert_eq!(t.sync(false, NORMAL, BIGS, 13_000), None);
        assert_eq!(t.normal_geometry(false, NORMAL, BIGS, 13_010), NORMAL);
    }

    #[test]
    fn full_screen_from_maximized_keeps_the_normal() {
        // F11 while maximized: still on, the normal one stays.
        let mut t = Track::default();
        t.ask(true, false, NORMAL, BIGS, 0);
        t.sync(true, WORK, BIGS, 40);
        t.ask(true, true, WORK, BIGS, 5000);
        assert_eq!(t.sync(true, SCREEN, BIGS, 5040), None);
        assert_eq!(t.normal, Some(NORMAL));
    }
}
