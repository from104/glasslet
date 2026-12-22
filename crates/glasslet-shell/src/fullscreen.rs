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
    /// Maximized: the work area, the monitor less a panel.
    const WORK: Geometry = ((1920, 1040), Some((0, 40)));
    const BIGS: &[(u32, u32)] = &[(1920, 1080), (1920, 1040)];

    #[test]
    fn the_window_managers_change_keeps_the_seed() {
        for big in [SCREEN, WORK] {
            let mut t = Track::default();
            t.seed(NORMAL);
            // The size comes before the state.
            assert_eq!(t.sync(false, big, BIGS, 0), None);
            assert_eq!(t.normal, Some(NORMAL));
            assert_eq!(t.sync(true, big, BIGS, 300), Some(true));
            assert_eq!(t.normal_geometry(true, big, BIGS, 400), NORMAL);
        }
    }

    #[test]
    fn our_request_keeps_the_normal_until_it_settles() {
        for big in [SCREEN, WORK] {
            let mut t = Track::default();
            t.ask(true, false, NORMAL, BIGS, 0);
            // The state is still on its way: no flip back.
            assert_eq!(t.sync(false, NORMAL, BIGS, 30), None);
            assert!(t.on);
            assert_eq!(t.sync(true, big, BIGS, 60), None);
            assert_eq!(t.normal_geometry(true, big, BIGS, 900), NORMAL);
            // Leaving, and quitting before the size comes back.
            t.ask(false, true, big, BIGS, 1000);
            assert_eq!(t.normal_geometry(false, big, BIGS, 1010), NORMAL);
            assert_eq!(t.sync(false, big, BIGS, 1040), None);
            assert_eq!(t.normal_geometry(false, big, BIGS, 9000), NORMAL);
            // Settled: the window's resizes are followed again.
            let back = ((800, 600), Some((10, 10)));
            assert_eq!(t.sync(false, back, BIGS, 9100), None);
            assert_eq!(t.normal_geometry(false, back, BIGS, 9200), back);
        }
    }

    /// agy 2차 #10: a resize at the screen less a panel, no known size, comes
    /// before the normal one.
    #[test]
    fn an_odd_size_while_leaving_is_not_the_normal() {
        let mons = &BIGS[..1];
        let mut t = Track::default();
        t.ask(true, false, NORMAL, mons, 0);
        t.sync(true, SCREEN, mons, 50);
        t.ask(false, true, SCREEN, mons, 1000);
        assert_eq!(t.sync(false, WORK, mons, 1200), None);
        assert_eq!(t.normal_geometry(false, WORK, mons, 1300), NORMAL);
    }

    /// agy 2차 #10: F11 then quit before the state reaches the window;
    /// Wayland gives no screen size, so the size alone cannot tell.
    #[test]
    fn quit_while_entering_saves_the_normal_size() {
        let mut t = Track::default();
        t.ask(true, false, NORMAL, &[], 0);
        assert_eq!(t.normal_geometry(false, SCREEN, &[], 9000), NORMAL);
    }

    /// agy 2차 #10: full screen asked before the window exists (0 × 0).
    #[test]
    fn a_window_not_made_yet_keeps_the_seed() {
        let none = ((0, 0), None);
        let mut t = Track::default();
        t.seed(NORMAL);
        t.ask(true, false, none, BIGS, 0);
        assert_eq!(t.sync(false, none, BIGS, 3000), Some(false));
        assert_eq!(t.normal_geometry(false, none, BIGS, 3000), NORMAL);
    }
}
