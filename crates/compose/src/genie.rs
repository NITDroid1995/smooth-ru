//! A window that is poured into its icon, and out of it again. The live picture of it is cut into strips, and every
//! strip is bent into a trapezoid, so its sides follow one smooth curve down to the icon.
use crate::thumbs::{shared, Tree};
use smooth_shapes::{rect, Rect};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows_numerics::Matrix4x4;

/// Enough for a curve without corners, and few enough to move them all in every picture.
const STRIPS: usize = 28;

/// A strip on the screen: its upper and its lower edge as `(y, left, right)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub top: (f32, f32, f32),
    pub bottom: (f32, f32, f32),
}

/// Slow, fast, slow.
fn soft(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
/// Where a cut `v` (0 at the top of the window, 1 at its bottom) is when the window is `t` of its way into the icon.
fn cut(window: Rect, icon: Rect, t: f32, v: f32) -> (f32, f32, f32) {
    let below = icon.cy() >= window.cy();
    // The side that is nearer to the icon goes first and pulls the other one along.
    let far = if below { v } else { 1.0 - v };
    let end = icon.cy();
    let near_at = soft(t / 0.55);
    let far_at = soft((t - 0.18) / 0.82);
    let (near, away) = if below { (window.bottom(), window.y) } else { (window.y, window.bottom()) };
    let y = mix(mix(away, end, far_at), mix(near, end, near_at), far);
    // How deep in the funnel that is. The funnel closes in the first part of the way.
    let depth = if (end - away).abs() < 1.0 { 1.0 } else { ((y - away) / (end - away)).clamp(0.0, 1.0) };
    let closed = soft(t / 0.45);
    let k = soft(depth) * closed;
    (y, mix(window.x, icon.x, k), mix(window.right(), icon.right(), k))
}
pub fn bends(window: Rect, icon: Rect, t: f32, n: usize) -> Vec<Bend> {
    let at = |i: usize| cut(window, icon, t, i as f32 / n as f32);
    (0..n).map(|i| Bend { top: at(i), bottom: at(i + 1) }).collect()
}
/// How a window gets into its icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Poured into it.
    #[default]
    Genie,
    /// Shrinking on a straight line.
    Shrink,
    /// Sucked in, turning.
    Swirl,
    /// Not at all: it fades where it is, for one that is closed.
    Fade,
}
/// A window that is closed fades in Windows too. Ours covers that at first, or both would be seen.
fn late(t: f32) -> f32 {
    ((t - 0.3) / 0.7).max(0.0)
}
/// The whole picture as one rectangle at `t`, and how far it is turned, in radians.
fn whole(way: Way, window: Rect, icon: Rect, t: f32) -> (Rect, f32) {
    let between = |k: f32| rect(mix(window.x, icon.x, k), mix(window.y, icon.y, k), mix(window.w, icon.w, k), mix(window.h, icon.h, k));
    match way {
        Way::Fade => {
            let k = 1.0 - 0.22 * soft(late(t));
            (window.center(window.w * k, window.h * k), 0.0)
        }
        // It turns the faster the smaller it is, as water does in a drain.
        Way::Swirl => (between(1.0 - (1.0 - soft(t)).powf(1.6)), t * t * 1.5 * std::f32::consts::TAU),
        _ => (between(soft(t)), 0.0),
    }
}
fn even(r: Rect, n: usize) -> Vec<Bend> {
    let at = |i: usize| (r.y + r.h * i as f32 / n as f32, r.x, r.right());
    (0..n).map(|i| Bend { top: at(i), bottom: at(i + 1) }).collect()
}
/// Turned around a point, after everything else has happened to it.
fn turned(m: Matrix4x4, by: f32, (x, y): (f32, f32)) -> Matrix4x4 {
    if by == 0.0 {
        return m;
    }
    let (s, c) = by.sin_cos();
    // Where the middle has to go so that it stays; it counts as often as the last column says.
    let (dx, dy) = (x - x * c + y * s, y - x * s - y * c);
    let row = |a: f32, b: f32, w: f32| (a * c - b * s + w * dx, a * s + b * c + w * dy);
    let (r1, r2, r4) = (row(m.M11, m.M12, m.M14), row(m.M21, m.M22, m.M24), row(m.M41, m.M42, m.M44));
    Matrix4x4 { M11: r1.0, M12: r1.1, M21: r2.0, M22: r2.1, M41: r4.0, M42: r4.1, ..m }
}
/// It thins out only when it is almost in.
pub fn opacity(t: f32) -> f32 {
    1.0 - soft((t - 0.86) / 0.14)
}

/// Takes the part of a picture from `y0` to `y1`, `w` wide, to the bend. The edges of a strip stay straight and evenly
/// spread, so it meets the next one without a seam.
fn matrix(b: Bend, w: f32, y0: f32, y1: f32) -> Matrix4x4 {
    let h = (y1 - y0).max(0.01);
    let (a, c) = ((b.top.2 - b.top.1).max(0.5), (b.bottom.2 - b.bottom.1).max(0.5));
    // At `s` from 0 to 1 down the strip: (l0 + a·u + s·q, y + s·e) / (1 + s·k)
    let k = a / c - 1.0;
    let q = b.bottom.1 * (1.0 + k) - b.top.1;
    let e = b.bottom.0 * (1.0 + k) - b.top.0;
    let s = y0 / h;
    Matrix4x4 { M11: a / w, M21: q / h, M22: e / h, M24: k / h, M33: 1.0, M41: b.top.1 - q * s, M42: b.top.0 - e * s, M44: 1.0 - k * s, ..Default::default() }
}

struct Strip {
    page: IDCompositionVisual2,
    bend: IDCompositionMatrixTransform3D,
    id: isize,
    from: f32,
    to: f32,
}

pub struct Genie {
    tree: Tree,
    fade: IDCompositionEffectGroup,
    strips: Vec<Strip>,
    size: (f32, f32),
}

impl Genie {
    /// `win` is a window of ours that covers where it happens; `source` is the one to pour. Nothing is seen before `at`.
    ///
    /// `part`: what to show of the picture. A window has edges that can be grabbed, but not seen, and they may be in it.
    /// It is a question, because the answer needs the size that Windows tells.
    pub fn new(win: isize, source: isize, part: impl FnOnce((f32, f32)) -> Rect) -> Option<Genie> {
        let (win, source) = (HWND(win as _), HWND(source as _));
        let tree = Tree::new(win)?;
        let make = shared()?;
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            let _ = DwmUnregisterThumbnail(plain);
            if size.cx <= 0 || size.cy <= 0 {
                return None;
            }
            let fade = tree.dev.CreateEffectGroup().ok()?;
            fade.SetOpacity2(0.0).ok()?;
            tree.host.SetEffect(&fade).ok()?;
            let part = part((size.cx as f32, size.cy as f32));
            let (x, y, w, h) = (part.x.round() as i32, part.y.round() as i32, part.w.round() as i32, part.h.round() as i32);
            if w <= 0 || h <= 0 {
                return None;
            }
            let mut g = Genie { tree, fade, strips: vec![], size: (w as f32, h as f32) };
            let whole = RECT { left: 0, top: 0, right: w, bottom: h };
            let seen = RECT { left: x, top: y, right: x + w, bottom: y + h };
            for i in 0..STRIPS {
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: seen,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                if make(win, source, 2, &p, g.tree.dev.as_raw(), &mut v, &mut id).is_err() || v.is_null() {
                    return None;
                }
                let v = IUnknown::from_raw(v);
                let edge = |i: usize| (g.size.1 * i as f32 / STRIPS as f32).round();
                let (from, to) = (edge(i), edge(i + 1));
                match g.strip(&v, from, to) {
                    Ok((page, bend)) => g.strips.push(Strip { page, bend, id, from, to }),
                    Err(_) => {
                        let _ = DwmUnregisterThumbnail(id);
                        return None;
                    }
                }
            }
            Some(g)
        }
    }
    unsafe fn strip(&self, v: &IUnknown, from: f32, to: f32) -> Result<(IDCompositionVisual2, IDCompositionMatrixTransform3D)> {
        unsafe {
            let dev = &self.tree.dev;
            let clip = dev.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(from)?;
            clip.SetRight2(self.size.0)?;
            clip.SetBottom2(to)?;
            let inner = dev.CreateVisual()?;
            inner.SetClip(&clip)?;
            inner.AddVisual(&v.cast::<IDCompositionVisual2>()?, false, None)?;
            let page = dev.CreateVisual()?;
            page.AddVisual(&inner, false, None)?;
            let bend = dev.CreateMatrixTransform3D()?;
            page.SetEffect(&bend)?;
            self.tree.host.AddVisual(&page, false, None)?;
            Ok((page, bend))
        }
    }
    /// The size of the picture. A window has edges that cannot be seen, and they may or may not be part of it.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }
    /// Show it `t` of its way from the window into the icon; both in pixels of our window.
    pub fn at(&self, way: Way, window: Rect, icon: Rect, t: f32) -> bool {
        let n = self.strips.len();
        let (all, by) = whole(way, window, icon, t);
        let bends = if way == Way::Genie { bends(window, icon, t, n) } else { even(all, n) };
        let thin = if way == Way::Fade { 1.0 - soft(late(t)) } else { opacity(t) };
        let set = || -> Result<()> {
            for (s, b) in self.strips.iter().zip(&bends) {
                let m = turned(matrix(*b, self.size.0, s.from, s.to), by, (all.cx(), all.cy()));
                unsafe { s.bend.SetMatrix(&m)? };
            }
            unsafe {
                self.fade.SetOpacity2(thin)?;
                self.tree.dev.Commit()
            }
        };
        set().is_ok()
    }
}
impl Drop for Genie {
    fn drop(&mut self) {
        unsafe {
            for s in &self.strips {
                let _ = self.tree.host.RemoveVisual(&s.page);
                let _ = DwmUnregisterThumbnail(s.id);
            }
            let _ = self.tree.dev.Commit();
        }
    }
}

/// The icon as the end of the funnel: a little narrower than it is, so the window goes into it and not over it.
pub fn mouth(icon: Rect) -> Rect {
    rect(icon.x + icon.w * 0.2, icon.y, icon.w * 0.6, icon.h)
}

#[cfg(test)]
mod tests {
    use super::*;
    const WINDOW: Rect = Rect { x: 200.0, y: 100.0, w: 1000.0, h: 700.0 };
    const ICON: Rect = Rect { x: 900.0, y: 1030.0, w: 40.0, h: 40.0 };

    #[test]
    fn it_starts_as_the_window_and_ends_in_the_icon() {
        for icon in [ICON, Rect { y: 5.0, ..ICON }] {
            let b = bends(WINDOW, icon, 0.0, 10);
            assert_eq!((b[0].top, b[9].bottom), ((100.0, 200.0, 1200.0), (800.0, 200.0, 1200.0)));
            for b in bends(WINDOW, icon, 1.0, 10) {
                assert!((b.top.0 - icon.cy()).abs() < 0.1 && (b.top.1 - 900.0).abs() < 0.1 && (b.top.2 - 940.0).abs() < 0.1, "{b:?}");
            }
        }
    }
    #[test]
    fn strips_stay_in_order_and_together() {
        for icon in [ICON, Rect { y: 5.0, ..ICON }] {
            for i in 0..=50 {
                let all = bends(WINDOW, icon, i as f32 / 50.0, 28);
                assert!(all.windows(2).all(|p| p[0].bottom == p[1].top));
                assert!(all.iter().all(|b| b.bottom.0 >= b.top.0 - 0.01 && b.top.2 > b.top.1), "{i}");
            }
        }
    }
    #[test]
    fn every_way_leads_from_the_window_into_the_icon() {
        for way in [Way::Shrink, Way::Swirl] {
            assert_eq!(whole(way, WINDOW, ICON, 0.0), (WINDOW, 0.0));
            assert_eq!(whole(way, WINDOW, ICON, 1.0).0, ICON);
        }
        let (r, by) = whole(Way::Fade, WINDOW, ICON, 1.0);
        assert!(by == 0.0 && (r.cx() - WINDOW.cx()).abs() < 0.1 && r.w < WINDOW.w);
    }
    #[test]
    fn turning_keeps_the_middle_and_the_distances() {
        let m = matrix(Bend { top: (100.0, 200.0, 1200.0), bottom: (125.0, 200.0, 1200.0) }, 1000.0, 0.0, 25.0);
        let to = |m: &Matrix4x4, x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M41, x * m.M12 + y * m.M22 + m.M42);
        let c = (700.0, 450.0);
        let q = turned(m, std::f32::consts::FRAC_PI_2, c);
        let (a, b) = (to(&m, 300.0, 10.0), to(&q, 300.0, 10.0));
        assert!((b.0 - (c.0 - (a.1 - c.1))).abs() < 0.01 && (b.1 - (c.1 + (a.0 - c.0))).abs() < 0.01, "{a:?} {b:?}");
    }
    #[test]
    fn a_strip_lands_on_its_corners() {
        let b = Bend { top: (300.0, 220.0, 1100.0), bottom: (340.0, 260.0, 1000.0) };
        let m = matrix(b, 1000.0, 75.0, 100.0);
        let to = |x: f32, y: f32| {
            let w = y * m.M24 + m.M44;
            ((x * m.M11 + y * m.M21 + m.M41) / w, (y * m.M22 + m.M42) / w)
        };
        for ((x, y), (px, py)) in
            [((0.0, 75.0), (220.0, 300.0)), ((1000.0, 75.0), (1100.0, 300.0)), ((0.0, 100.0), (260.0, 340.0)), ((1000.0, 100.0), (1000.0, 340.0)), ((500.0, 100.0), (630.0, 340.0))]
        {
            let q = to(x, y);
            assert!((q.0 - px).abs() < 0.05 && (q.1 - py).abs() < 0.05, "{q:?} {px} {py}");
        }
    }
}
