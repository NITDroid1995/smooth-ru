//! When to say that the language has changed: when somebody has changed it, and not when another window has its own.
use std::time::{Duration, Instant};

/// A window that has just come forward may take its language a moment later.
const SETTLES: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Typing {
    /// The window in front, since when, and its layout.
    last: Option<(isize, Instant, isize)>,
}

impl Typing {
    /// This window is in front and has this layout. `true` when that is worth telling.
    pub fn look(&mut self, window: isize, layout: isize, now: Instant) -> bool {
        let (since, before) = match self.last {
            Some((w, since, before)) if w == window => (since, before),
            _ => (now, layout),
        };
        self.last = Some((window, since, layout));
        layout != before && now.duration_since(since) >= SETTLES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RU: isize = 1;
    const EN: isize = 2;
    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    #[test]
    fn a_change_in_the_same_window_is_told_once() {
        let (mut l, t) = (Typing::default(), Instant::now());
        assert!(!l.look(7, RU, t), "nothing to compare with yet");
        assert!(l.look(7, EN, at(t, 1000)));
        assert!(!l.look(7, EN, at(t, 1180)));
        assert!(l.look(7, RU, at(t, 1300)));
    }
    #[test]
    fn another_window_with_its_own_language_is_not() {
        let (mut l, t) = (Typing::default(), Instant::now());
        l.look(7, RU, t);
        assert!(!l.look(8, EN, at(t, 1000)));
        assert!(!l.look(7, RU, at(t, 2000)));
    }
    #[test]
    fn a_window_that_takes_its_language_late_is_not() {
        let (mut l, t) = (Typing::default(), Instant::now());
        l.look(7, RU, t);
        assert!(!l.look(8, RU, at(t, 1000)) && !l.look(8, EN, at(t, 1180)));
        assert!(l.look(8, RU, at(t, 1600)));
    }
}
