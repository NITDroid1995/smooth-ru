//! Windows of other programs are poured into their icons when they are minimised, and out of them when they come back.
//!
//! Windows has a movement of its own for that. It can be switched off for a window, but only before it begins, so this
//! happens at the last moment: when the button to minimise is pressed (it acts when it is let go), or when Smooth itself
//! is about to minimise a window. Whatever goes another way moves as it always has.
//!
//! A new window cannot be kept from being seen, so what was behind it is held still over it until it has come out of its
//! icon. One that is closed leaves nothing to draw, so it is photographed when its button is pressed. In both cases the
//! movement of Windows stays on: it begins and ends with next to nothing to see, which hides that we are a little late.
use crate::win;
use smooth_compose::dust::{room, Dust, Photo, Wind};
use smooth_compose::genie::{mouth, Genie, Way};
use smooth_core::config::Closing;
use smooth_core::{rect, Rect};
use smooth_platform::util::{hwnd, id};
use smooth_platform::wins;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The thread that does it, once it is there.
static THREAD: AtomicU32 = AtomicU32::new(0);
/// How long one takes in milliseconds; 0 when nothing in Windows is to move.
static TIME: AtomicU32 = AtomicU32::new(0);
/// How they are minimised; `None` leaves it to Windows.
static WAY: Mutex<Option<Way>> = Mutex::new(None);
/// Also those that are opened.
static OPENS: AtomicBool = AtomicBool::new(false);
/// And how those go that are closed.
static CLOSES: Mutex<Closing> = Mutex::new(Closing::Windows);
/// The windows with their icons, in pixels of the desktop: left, top, right, bottom.
static ICONS: Mutex<Vec<(isize, [i16; 4])>> = Mutex::new(Vec::new());

/// The apps on the bar: id, program, and icon.
static HOMES: Mutex<Vec<(String, String, [i16; 4])>> = Mutex::new(Vec::new());

const PRESSED: u32 = WM_APP + 1;
const LET_GO: u32 = WM_APP + 2;
const MINIMISED: u32 = WM_APP + 3;
const AWAY: u32 = WM_APP + 4;
const BACK: u32 = WM_APP + 5;
/// All of them, or all of them back.
const DESK: u32 = WM_APP + 6;
const SHOWN: u32 = WM_APP + 7;
const GONE: u32 = WM_APP + 8;
/// The button to close is down.
const CLOSING: u32 = WM_APP + 9;
const CLOSE: u32 = WM_APP + 10;
/// The settings are others.
const CHANGED: u32 = WM_APP + 11;
/// Another window came to the front.
const FRONT: u32 = WM_APP + 12;
/// A minimised window is open again, whoever has seen to it.
const RESTORED: u32 = WM_APP + 13;

/// Programs made with the newer kits of Microsoft, Files among them, and those in Java, such as IDEA. Their buttons belong to a window inside, and Windows
/// tells nobody when one is pressed. While one of them can be seen, we look at the mouse ourselves.
const SILENT: [&str; 6] = ["WinUIDesktopWin32WindowClass", "ApplicationFrameWindow", "CASCADIA_HOSTING_WINDOW_CLASS", "Notepad", "CabinetWClass", "SunAwtFrame"];
const LOOK: u32 = 15;

pub fn icons(all: &[(isize, [i16; 4])]) {
    if let Ok(mut i) = ICONS.lock() {
        i.clear();
        i.extend_from_slice(all);
    }
}
pub fn homes(all: Vec<(String, String, [i16; 4])>) {
    if let Ok(mut h) = HOMES.lock() {
        *h = all;
    }
}
fn way() -> Option<Way> {
    WAY.lock().ok().and_then(|w| *w).filter(|_| TIME.load(Relaxed) != 0)
}
/// No time at all switches everything off.
pub fn set(time: Duration, way: Option<Way>, opens: bool, closing: Closing) {
    let time = if way.is_some() || opens || closing != Closing::Windows { time } else { Duration::ZERO };
    if let Ok(mut w) = WAY.lock() {
        *w = way;
    }
    if let Ok(mut c) = CLOSES.lock() {
        *c = closing;
    }
    OPENS.store(opens, Relaxed);
    TIME.store(time.as_millis() as u32, Relaxed);
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !time.is_zero() {
        ONCE.call_once(|| {
            smooth_platform::util::thread("pour", run);
            let _ = smooth_platform::keys::CLOSING.set(alt_f4);
        });
    }
    tell(CHANGED, 0);
}
fn closing() -> Closing {
    CLOSES.lock().map_or(Closing::Windows, |c| *c)
}
fn alt_f4() {
    if closing() != Closing::Windows {
        tell(CLOSING, wins::root_owner(wins::foreground()));
    }
}
fn tell(what: u32, h: isize) -> bool {
    let t = THREAD.load(Relaxed);
    t != 0 && TIME.load(Relaxed) != 0 && unsafe { PostThreadMessageW(t, what, WPARAM(0), LPARAM(h)) }.is_ok()
}
fn icon(h: isize) -> Option<Rect> {
    let [l, t, r, b] = ICONS.lock().ok()?.iter().find(|i| i.0 == h)?.1.map(f32::from);
    (r > l && b > t).then(|| rect(l, t, r - l, b - t))
}
pub fn minimize(h: isize) {
    if way().is_none() || icon(h).is_none() || !tell(AWAY, h) {
        wins::minimize(h);
    }
}
/// Bring a window to the front, out of its icon if it is there.
pub fn activate(h: isize) {
    let minimised = unsafe { IsIconic(hwnd(h)).as_bool() };
    if !minimised || way().is_none() || icon(h).is_none() || !tell(BACK, h) {
        wins::activate(h);
    }
}
pub fn close(h: isize) {
    // Only of the one in front it is certain that nothing lies over it.
    if closing() == Closing::Windows || wins::root_owner(wins::foreground()) != h || !tell(CLOSE, h) {
        wins::close(h);
    }
}
/// Minimise all windows, or bring those back. `false` if somebody else has to.
pub fn desktop() -> bool {
    way().is_some() && tell(DESK, 0)
}

/// Windows' own movement of this window. `false` when it is not ours to decide.
fn moves(h: isize, on: bool) -> bool {
    let off = BOOL::from(!on);
    unsafe { DwmSetWindowAttribute(hwnd(h), DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4).is_ok() }
}
fn of(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}
fn monitor(h: isize) -> Option<(Rect, Rect)> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST), &mut i) }.as_bool().then(|| (of(i.rcMonitor), of(i.rcWork)))
}
/// What is seen of a window that is open.
fn seen(h: isize) -> Option<Rect> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.ok()?;
    let r = of(r);
    // A game or a film in full screen changes how the screen is used when it goes; better leave it alone. A maximised
    // window may be as large: with our bar, nothing of the screen has to be kept free.
    let full = monitor(h)?.0 == r && !unsafe { IsZoomed(hwnd(h)).as_bool() };
    (r.w > 1.0 && r.h > 1.0 && !full).then_some(r)
}
/// What will be seen of a minimised one when it is back, if its picture is that large.
fn will_be_seen(h: isize, picture: (f32, f32)) -> Option<Rect> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd(h), &mut p) }.ok()?;
    let (whole, work) = monitor(h)?;
    if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
        return Some(work);
    }
    // Counted from the corner of the part that the taskbar leaves.
    Some(inside(of(p.rcNormalPosition).offset(work.x - whole.x, work.y - whole.y), picture))
}
/// What to show of the picture of a window.
fn part(h: isize, picture: (f32, f32)) -> Rect {
    static ELEVEN: LazyLock<bool> = LazyLock::new(smooth_platform::util::win11);
    let w = hwnd(h);
    let shown = if !unsafe { IsIconic(w).as_bool() } {
        seen(h)
    } else {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let large = unsafe { GetWindowPlacement(w, &mut p) }.is_ok() && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if large {
            monitor(h).map(|m| m.1)
        } else {
            None
        }
    };
    cut(picture, edges(h, picture), shown.map(|r| (r.w, r.h)), *ELEVEN)
}
/// Windows 11 tells the size of a picture without the edges, and yet the picture begins with them. In Windows 10 it begins
/// with what can be seen. Should the size be told with the edges, they are there to be cut off, whatever the Windows.
fn cut(picture: (f32, f32), edges: (f32, f32), shown: Option<(f32, f32)>, eleven: bool) -> Rect {
    if let Some(s) = shown {
        let more = (picture.0 - s.0 - 2.0 * edges.0, picture.1 - s.1 - edges.1);
        // Below there is an edge as wide as the one at the side, or as the one above.
        if edges.0 > 2.0 && more.0.abs() <= 2.0 && (-2.0..=edges.0 + 2.0).contains(&more.1) {
            return rect(edges.0, edges.1, s.0, s.1);
        }
    }
    let (x, y) = if eleven { edges } else { (0.0, 0.0) };
    rect(x, y, picture.0, picture.1)
}
/// How wide the edges are at the left and at the top that belong to a window and cannot be seen.
fn edges(h: isize, picture: (f32, f32)) -> (f32, f32) {
    thread_local! {
        /// Of maximised windows. Once such a window is minimised, nobody tells.
        static KNOWN: RefCell<HashMap<isize, (f32, f32)>> = RefCell::default();
    }
    let w = hwnd(h);
    unsafe {
        if !IsIconic(w).as_bool() {
            let mut r = RECT::default();
            let Some(s) = seen(h).filter(|_| GetWindowRect(w, &mut r).is_ok()) else { return (0.0, 0.0) };
            let e = ((s.x - r.left as f32).max(0.0), (s.y - r.top as f32).max(0.0));
            if IsZoomed(w).as_bool() {
                KNOWN.with_borrow_mut(|k| {
                    k.retain(|h, _| wins::exists(*h));
                    k.insert(h, e);
                });
            }
            return e;
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(w, &mut p).is_err() {
            return (0.0, 0.0);
        }
        if !p.flags.contains(WPF_RESTORETOMAXIMIZED) {
            let outer = of(p.rcNormalPosition);
            let s = inside(outer, picture);
            return (s.x - outer.x, s.y - outer.y);
        }
        KNOWN.with_borrow(|k| k.get(&h).copied()).unwrap_or_else(|| {
            let grabs = GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0;
            let dpi = GetDpiForWindow(w);
            let e = if grabs { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) } else { 0 };
            (e as f32, e as f32)
        })
    }
}
/// A window has edges to grab that cannot be seen: on both sides and below. Its picture is without them.
fn inside(outer: Rect, picture: (f32, f32)) -> Rect {
    let (dx, dy) = ((outer.w - picture.0) / 2.0, outer.h - picture.1);
    if (0.0..=24.0).contains(&dx) && (0.0..=24.0).contains(&dy) {
        rect(outer.x + dx.round(), outer.y, picture.0, picture.1)
    } else {
        outer
    }
}

/// When a window comes back, Windows shows it as its little title for a moment, and browsers are black until they have
/// painted. The live picture shows all of that too. So a still one covers it for so long, and then thins out.
const COVERED: Duration = Duration::from_millis(130);
const THINS: Duration = Duration::from_millis(90);
/// How long a program may take to answer when it is told to come back. IDEA thinks about it for a while when it is busy.
const PATIENCE: Duration = Duration::from_secs(2);

/// A window of ours that goes with its owner: the invisible one over the place where it happens, or the still picture.
struct Stage(isize);
impl Drop for Stage {
    fn drop(&mut self) {
        win::destroy(self.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// The button is down. The picture lies on the window, exactly where it is, until it is let go or this moment comes.
    Ready(Instant),
    Away,
    Back,
    /// Back, but the others are not yet.
    There,
    /// New, on its way out of its icon.
    Opening,
    Closing,
    /// The window itself has been told to come back, and a still picture lies over it until it is there.
    Landing(Instant),
    /// It is there since then.
    Settling(Instant),
}

struct Play {
    h: isize,
    way: Way,
    // Before the stage: it takes its pictures off it.
    genie: Genie,
    _stage: Stage,
    /// Over the window; what was behind it while it opens; the photograph of one that is closed.
    still: Option<Stage>,
    /// It waits until then.
    from: Instant,
    /// One of many that come back together.
    party: bool,
    /// The corner of the stage on the desktop.
    corner: (f32, f32),
    window: Rect,
    icon: Rect,
    /// 0 is the window, 1 the icon.
    t: f32,
    step: Step,
    last: Instant,
}

impl Play {
    fn new(h: isize, back: bool) -> Option<Play> {
        let way = way()?;
        let icon = icon(h)?;
        let open = if back { None } else { Some(seen(h)?) };
        let (m, _) = monitor(h)?;
        // All of the screen, and the icon when that is on another one.
        let (l, t) = (m.x.min(icon.x), m.y.min(icon.y));
        let all = rect(l, t, m.right().max(icon.right()) - l, m.bottom().max(icon.bottom()) - t);
        let stage = Stage(win::stage(all.x as i32, all.y as i32, all.w as i32, all.h as i32)?);
        let genie = Genie::new(stage.0, h, |size| part(h, size))?;
        let size = genie.size();
        // What Windows keeps of some minimised windows is only their little title.
        if back && (size.0 < 100.0 || size.1 < 60.0) {
            return None;
        }
        let window = match open {
            Some(r) => r,
            None => will_be_seen(h, size)?,
        };
        if !moves(h, false) {
            return None;
        }
        let here = |r: Rect| r.offset(-all.x, -all.y);
        let now = Instant::now();
        let step = if back { Step::Back } else { Step::Ready(now + Duration::from_secs(4)) };
        let p =
            Play { h, way, genie, _stage: stage, still: None, from: now, party: false, corner: (all.x, all.y), window: here(window), icon: mouth(here(icon)), t: back as u8 as f32, step, last: now };
        p.genie.at(way, p.window, p.icon, p.t).then_some(p)
    }
    /// A window that has just been shown. `news` says whether it is one that has to come out of its icon.
    fn opens(h: isize, news: impl FnOnce(String) -> bool) -> Option<Play> {
        let w = hwnd(h);
        let (style, ex) = unsafe { (GetWindowLongW(w, GWL_STYLE) as u32, GetWindowLongW(w, GWL_EXSTYLE) as u32) };
        if style & (WS_THICKFRAME | WS_MINIMIZEBOX).0 == 0 || ex & WS_EX_TOPMOST.0 != 0 || unsafe { IsIconic(w).as_bool() } {
            return None;
        }
        let window = seen(h).filter(|r| r.w >= 200.0 && r.h >= 120.0)?;
        let (aumid, exe) = wins::who(h)?;
        let icon = icon(h).or_else(|| home(&aumid, &exe))?;
        if !news(app(&aumid, &exe)) {
            return None;
        }
        let (m, _) = monitor(h)?;
        // With the room for its shadow, which would be seen around nothing.
        let around = 48.0;
        let (l, t) = ((window.x - around).max(m.x), (window.y - around).max(m.y));
        let (r, b) = ((window.right() + around).min(m.right()), (window.bottom() + around).min(m.bottom()));
        let behind = Stage(win::still(l as i32, t as i32, (r - l) as i32, (b - t) as i32, false)?);
        let (l, t) = (m.x.min(icon.x), m.y.min(icon.y));
        let all = rect(l, t, m.right().max(icon.right()) - l, m.bottom().max(icon.bottom()) - t);
        let stage = Stage(win::stage(all.x as i32, all.y as i32, all.w as i32, all.h as i32)?);
        // Windows may not have drawn it yet.
        let genie = (0..6).find_map(|_| {
            let g = Genie::new(stage.0, h, |size| part(h, size)).filter(|g| (g.size().0 - window.w).abs() < 3.0 && (g.size().1 - window.h).abs() < 3.0);
            if g.is_none() {
                let _ = unsafe { DwmFlush() };
            }
            g
        })?;
        let now = Instant::now();
        let here = |r: Rect| r.offset(-all.x, -all.y);
        let way = way().unwrap_or(Way::Shrink);
        let p = Play {
            h,
            way,
            genie,
            _stage: stage,
            still: Some(behind),
            from: now,
            party: false,
            corner: (all.x, all.y),
            window: here(window),
            icon: mouth(here(icon)),
            t: 1.0,
            step: Step::Opening,
            last: now,
        };
        p.genie.at(way, p.window, p.icon, 1.0).then_some(p)
    }
    /// Let the photograph of a window that is gone fade.
    fn closes(h: isize, r: Rect, picture: Stage) -> Option<Play> {
        let stage = Stage(win::stage(r.x as i32, r.y as i32, r.w as i32, r.h as i32)?);
        let genie = Genie::new(stage.0, picture.0, |(w, h)| rect(0.0, 0.0, w, h))?;
        let now = Instant::now();
        let window = rect(0.0, 0.0, r.w, r.h);
        let p = Play { h, way: Way::Fade, genie, _stage: stage, still: Some(picture), from: now, party: false, corner: (r.x, r.y), window, icon: window, t: 0.0, step: Step::Closing, last: now };
        p.genie.at(p.way, window, window, 0.0).then_some(p)
    }
    fn draw(&self) -> bool {
        self.genie.at(self.way, self.window, self.icon, self.t)
    }
    /// Put a still picture over the window, just as it is on the screen now.
    fn hold(&mut self) {
        self.t = 0.0;
        self.draw();
        let r = self.window.offset(self.corner.0, self.corner.1);
        unsafe {
            // What was drawn last is surely on the screen after the second one.
            let _ = DwmFlush().and_then(|_| DwmFlush());
            self.still = win::still(r.x as i32, r.y as i32, r.w as i32, r.h as i32, false).map(Stage);
            let _ = DwmFlush();
        }
    }
    /// One picture further. `false` when it is over.
    fn go(&mut self, now: Instant) -> bool {
        let time = TIME.load(Relaxed).max(1) as f32 / 1000.0;
        // A hiccup of the computer must not make it jump.
        let by = (now - self.last).as_secs_f32().min(0.034) / time;
        self.last = now;
        if now < self.from {
            return true;
        }
        let iconic = unsafe { IsIconic(hwnd(self.h)).as_bool() };
        match self.step {
            Step::Closing => {
                self.t = (self.t + by * 1.35).min(1.0);
                if self.t >= 1.0 {
                    return false;
                }
            }
            _ if !wins::exists(self.h) => return false,
            Step::Opening => {
                self.t = (self.t - by).max(0.0);
                // It is there, or it has gone somewhere else on its own.
                let place = self.window.offset(self.corner.0, self.corner.1);
                if self.t <= 0.0 || iconic || seen(self.h) != Some(place) {
                    return false;
                }
            }
            Step::There => return true,
            Step::Ready(until) => return now < until,
            Step::Away => {
                self.t = (self.t + by).min(1.0);
                if self.t >= 1.0 {
                    return false;
                }
            }
            Step::Back => {
                self.t = (self.t - by).max(0.0);
                if self.t <= 0.0 && self.party {
                    self.step = Step::There;
                } else if self.t <= 0.0 {
                    self.hold();
                    wins::activate(self.h);
                    self.step = Step::Landing(now + PATIENCE);
                }
            }
            Step::Landing(until) => {
                // One that is always on top comes back above everything.
                if let Some(s) = &self.still {
                    win::under_bar(s.0);
                }
                if !iconic {
                    self.step = Step::Settling(now);
                } else if now >= until {
                    return false;
                }
            }
            Step::Settling(since) => {
                let gone = now - since;
                if gone >= COVERED + THINS {
                    return false;
                }
                if let Some(s) = &self.still {
                    // The live picture is not needed any more.
                    self.t = 1.0;
                    if gone > COVERED {
                        win::thin(s.0, 1.0 - (gone - COVERED).as_secs_f32() / THINS.as_secs_f32());
                    }
                }
            }
        }
        self.draw()
    }
}
impl Drop for Play {
    fn drop(&mut self) {
        // From here on it moves as it always has: when it is closed, or brought back by somebody else.
        moves(self.h, true);
    }
}

fn silent(w: HWND) -> bool {
    let mut name = [0; 40];
    let n = unsafe { GetClassNameW(w, &mut name) }.max(0) as usize;
    SILENT.contains(&String::from_utf16_lossy(&name[..n]).as_str())
}
fn silent_ones() -> bool {
    let shown = |w: HWND| unsafe {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() && cloaked == 0
    };
    SILENT.iter().any(|class| {
        let (class, mut at) = (HSTRING::from(*class), None);
        while let Ok(w) = unsafe { FindWindowExW(None, at, &class, None) } {
            if shown(w) {
                return true;
            }
            at = Some(w);
        }
        false
    })
}
/// Which of the apps on the bar it is. Steam and its helper are the same one.
fn which(aumid: &str, exe: &str, all: &[(String, String, [i16; 4])]) -> Option<usize> {
    let apps: Vec<(&str, &str)> = all.iter().map(|a| (a.0.as_str(), a.1.as_str())).collect();
    smooth_core::tasks::match_app(aumid, exe, &apps).or_else(|| apps.iter().position(|a| a.0.eq_ignore_ascii_case(exe)))
}
/// A name for the app of a window, the same for all of its windows.
fn app(aumid: &str, exe: &str) -> String {
    let known = HOMES.lock().ok().and_then(|all| Some(all[which(aumid, exe, &all)?].0.clone()));
    known.unwrap_or_else(|| if aumid.is_empty() { exe } else { aumid }.to_lowercase())
}
/// The icon of the app a new window belongs to. One that is not on the bar yet gets its icon after the last.
fn home(aumid: &str, exe: &str) -> Option<Rect> {
    let all = HOMES.lock().ok()?;
    let i = which(aumid, exe, &all);
    let r = of4(all[i.unwrap_or(all.len().checked_sub(1)?)].2);
    (r.w > 0.0 && r.h > 0.0).then(|| if i.is_some() { r } else { r.offset(r.w / 2.0, 0.0) })
}
fn of4(p: [i16; 4]) -> Rect {
    let [l, t, r, b] = p.map(f32::from);
    rect(l, t, r - l, b - t)
}

/// A program that starts shows one window after the other: that it is loading, who is there, and at last itself. Only the
/// first one comes out of the icon, or the same program would be opened three times.
#[derive(Default)]
struct Starts(HashMap<isize, Shown>);
struct Shown {
    app: String,
    since: Instant,
    gone: Option<Instant>,
}
impl Starts {
    /// So long after one window the next still belongs to the start.
    const START: Duration = Duration::from_secs(20);
    /// One that comes so soon after another has gone takes its place.
    const INSTEAD: Duration = Duration::from_secs(5);
    /// A window has been shown. Is it news? `back`: it was minimised until now.
    fn comes(&mut self, h: isize, app: String, back: bool, now: Instant) -> bool {
        let near = |t: Instant, d: Duration| now.saturating_duration_since(t) < d;
        self.0.retain(|_, s| near(s.since, Self::START) || s.gone.is_none_or(|g| near(g, Self::INSTEAD)));
        // It never went away.
        let again = !back && self.0.get(&h).is_some_and(|s| s.gone.is_none());
        // Folders are often opened one after the other, and each of them is meant.
        let folder = app.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) || app.to_lowercase().ends_with("\\explorer.exe");
        let starting = !folder && self.0.values().any(|s| s.app == app && (near(s.since, Self::START) || s.gone.is_some_and(|g| near(g, Self::INSTEAD))));
        if !back {
            self.0.insert(h, Shown { app, since: now, gone: None });
        }
        !again && !starting
    }
    fn goes(&mut self, h: isize, now: Instant) {
        if let Some(s) = self.0.get_mut(&h) {
            s.gone.get_or_insert(now);
        }
    }
    /// The user has closed it, so whatever this app shows next was asked for.
    fn closed(&mut self, h: isize) {
        if let Some(app) = self.0.get(&h).map(|s| s.app.clone()) {
            self.0.retain(|_, s| s.app != app);
        }
    }
}

/// A window whose button to close is down, as it looked then.
enum Picture {
    Fades(Stage),
    Dust(Photo),
}
struct Snap {
    h: isize,
    window: Rect,
    picture: Picture,
    until: Instant,
}
impl Snap {
    fn take(h: isize, wind: Option<&Wind>) -> Option<Snap> {
        let r = seen(h)?;
        // Little ones and dialogs would only make a mess.
        let worth = r.w >= 200.0 && r.h >= 120.0 && wins::who(h).is_some();
        let dust = wind.filter(|_| worth).and_then(|w| w.photo(&win::pixels(r.x as i32, r.y as i32, r.w as i32, r.h as i32)?, r.w as u32, r.h as u32));
        let picture = match dust {
            Some(p) => Picture::Dust(p),
            None => Picture::Fades(Stage(win::still(r.x as i32, r.y as i32, r.w as i32, r.h as i32, true)?)),
        };
        Some(Snap { h, window: r, picture, until: Instant::now() + Duration::from_secs(4) })
    }
}

/// A closed window on its way with the wind.
struct Cloud {
    // Before the stage it is on.
    dust: Dust,
    _stage: Stage,
    t: f32,
    last: Instant,
}
impl Cloud {
    fn new(wind: &Wind, r: Rect, photo: Photo) -> Option<Cloud> {
        let middle = POINT { x: r.cx() as i32, y: r.cy() as i32 };
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = unsafe { MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST) };
        unsafe { GetMonitorInfoW(m, &mut i) }.ok().ok()?;
        let (mut dpi, mut same) = (96, 96);
        let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
        let (m, scale) = (of(i.rcMonitor), dpi as f32 / 96.0);
        // The wind does not blow onto another screen, but a window may lie on two of them.
        let all = room(r, scale);
        let (l, t) = (all.x.max(m.x.min(r.x)), all.y.max(m.y.min(r.y)));
        let (w, h) = (all.right().min(m.right().max(r.right())) - l, all.bottom().min(m.bottom().max(r.bottom())) - t);
        let stage = Stage(win::stage(l as i32, t as i32, w as i32, h as i32)?);
        let dust = Dust::new(wind, photo, stage.0, (w as u32, h as u32), (r.x - l, r.y - t), scale)?;
        Some(Cloud { dust, _stage: stage, t: 0.0, last: Instant::now() })
    }
    fn go(&mut self, wind: &Wind, now: Instant) -> bool {
        let time = TIME.load(Relaxed).max(1) as f32 / 1000.0 * 2.5;
        self.t += (now - self.last).as_secs_f32().min(0.034) / time;
        self.last = now;
        self.t < 1.0 && self.dust.at(wind, self.t).is_ok()
    }
}

/// Many windows have been told to come back at once, and one still picture lies over all of them.
struct Cover {
    still: Stage,
    /// From the front to the back.
    all: Vec<isize>,
    _plays: Vec<Play>,
    until: Instant,
    since: Option<Instant>,
}
impl Cover {
    fn lift(plays: Vec<Play>, all: Vec<isize>) -> Option<Cover> {
        let mut r: Option<Rect> = None;
        for p in &plays {
            let w = p.window.offset(p.corner.0, p.corner.1);
            r = Some(r.map_or(w, |r| {
                let (l, t) = (r.x.min(w.x), r.y.min(w.y));
                rect(l, t, r.right().max(w.right()) - l, r.bottom().max(w.bottom()) - t)
            }));
        }
        let r = r?;
        unsafe {
            let _ = DwmFlush().and_then(|_| DwmFlush());
            let still = Stage(win::still(r.x as i32, r.y as i32, r.w as i32, r.h as i32, false)?);
            let _ = DwmFlush();
            let mut c = Cover { still, all, _plays: plays, until: Instant::now() + Duration::from_millis(900), since: None };
            for p in &mut c._plays {
                p.t = 1.0;
                p.draw();
            }
            for h in c.all.iter().rev() {
                wins::activate(*h);
            }
            Some(c)
        }
    }
    /// `false` when it is over.
    fn go(&mut self, now: Instant) -> bool {
        let Some(since) = self.since else {
            let away = self.all.iter().any(|h| wins::exists(*h) && unsafe { IsIconic(hwnd(*h)).as_bool() });
            win::under_bar(self.still.0);
            if !away || now >= self.until {
                // Every program has answered in its own time, so the order may not be the one it was.
                for h in self.all.iter().rev() {
                    let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                    let _ = unsafe { SetWindowPos(hwnd(*h), Some(HWND_TOP), 0, 0, 0, 0, how) };
                }
                if let Some(h) = self.all.first() {
                    wins::front(*h);
                }
                self.since = Some(now);
            }
            return true;
        };
        let gone = now - since;
        if gone > COVERED {
            win::thin(self.still.0, 1.0 - (gone - COVERED).as_secs_f32() / THINS.as_secs_f32());
        }
        gone < COVERED + THINS
    }
}

#[derive(Default)]
struct Scene {
    all: Vec<Play>,
    /// What Win+D has put away, from the front to the back.
    away: Vec<isize>,
    lister: wins::Lister,
    snap: Option<Snap>,
    /// Only there while windows are to fall to dust.
    wind: Option<Wind>,
    clouds: Vec<Cloud>,
    /// Runs while one of the silent ones can be seen.
    timer: usize,
    /// The mouse button was down at the last look, and on which window it went down.
    down: Option<isize>,
    cover: Option<Cover>,
    starts: Starts,
    /// They have been poured out already, but their programs were too busy to come back in time. Minecraft is while it loads.
    late: Vec<isize>,
}
/// One after the other, but all of them soon.
fn queue(n: usize) -> impl Fn(usize) -> Duration {
    let step = if n > 1 { (260 / (n as u64 - 1)).min(55) } else { 0 };
    move |i| Duration::from_millis(step * i as u64)
}
impl Scene {
    fn quiet(&self) -> bool {
        self.all.is_empty() && self.snap.is_none() && self.cover.is_none() && self.clouds.is_empty()
    }
    fn hear(&mut self, what: u32, h: isize) {
        match what {
            DESK => return self.desk(),
            SHOWN => {
                // It may be one of those that are on their way.
                if !self.all.iter().any(|p| p.h == h) && self.cover.is_none() {
                    let starts = &mut self.starts;
                    self.all.extend(Play::opens(h, |app| starts.comes(h, app, false, Instant::now())));
                }
                return;
            }
            RESTORED => {
                if let Some(i) = self.late.iter().position(|l| *l == h) {
                    self.late.swap_remove(i);
                    return;
                }
                // Not brought back by us: the program did it itself, or Windows had kept no picture of it to pour out. Then it
                // comes out of its icon like a new one. Several at once would photograph each other.
                let busy = self.cover.is_some() || self.all.iter().any(|p| p.h == h || p.step == Step::Opening);
                if !busy {
                    let starts = &mut self.starts;
                    self.all.extend(Play::opens(h, |app| starts.comes(h, app, true, Instant::now())));
                }
                return;
            }
            CHANGED => {
                self.prepare();
                return self.front(id(unsafe { GetForegroundWindow() }));
            }
            FRONT => return self.front(h),
            CLOSING => return self.photograph(h),
            CLOSE => {
                self.photograph(h);
                return wins::close(h);
            }
            GONE => {
                self.starts.goes(h, Instant::now());
                if let Some(s) = self.snap.take_if(|s| s.h == h) {
                    self.starts.closed(h);
                    self.all.retain(|p| p.h != h);
                    match (s.picture, &self.wind) {
                        (Picture::Fades(p), _) => self.all.extend(Play::closes(h, s.window, p)),
                        (Picture::Dust(p), Some(w)) => self.clouds.extend(Cloud::new(w, s.window, p)),
                        _ => {}
                    }
                }
                return;
            }
            AWAY | PRESSED => self.cover = None,
            MINIMISED => self.late.retain(|l| *l != h),
            _ => {}
        }
        hear(&mut self.all, what, h)
    }
    fn prepare(&mut self) {
        let wanted = closing() == Closing::Dust && TIME.load(Relaxed) != 0;
        if !wanted || self.wind.as_ref().is_some_and(|w| !w.valid()) {
            self.clouds.clear();
            self.snap = None;
            self.wind = None;
        }
        if wanted && self.wind.is_none() {
            self.wind = Wind::new();
        }
    }
    /// Every time the front changes: is there a silent one to be clicked at? Not in a game or a film.
    fn front(&mut self, h: isize) {
        let wanted = TIME.load(Relaxed) != 0 && (seen(h).is_some() || unsafe { IsIconic(hwnd(h)).as_bool() } || wins::is_shell(wins::pid(hwnd(h)))) && silent_ones();
        unsafe {
            if wanted && self.timer == 0 {
                self.timer = SetTimer(None, 0, LOOK, None);
                // It may be here because its button was pressed just now.
                self.down = None;
                self.look();
            } else if !wanted && self.timer != 0 {
                let _ = KillTimer(None, std::mem::take(&mut self.timer));
                if let Some(h) = self.down.take() {
                    self.hear(LET_GO, h);
                }
            }
        }
    }
    /// What Windows would have told us about the mouse.
    fn look(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let main = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
        match (unsafe { GetAsyncKeyState(main.0 as i32) } < 0, self.down) {
            (true, None) => {
                let mut p = POINT::default();
                let root = unsafe {
                    let _ = GetCursorPos(&mut p);
                    GetAncestor(WindowFromPoint(p), GA_ROOT)
                };
                self.down = Some(id(root));
                if silent(root) {
                    if let Some(b) = on_button(root) {
                        self.hear(b, id(root));
                    }
                }
            }
            (false, Some(h)) => {
                self.down = None;
                self.hear(LET_GO, h);
            }
            _ => {}
        }
    }
    fn photograph(&mut self, h: isize) {
        // The graphics card may have been replaced, or its driver.
        self.prepare();
        self.snap = Snap::take(h, self.wind.as_ref());
    }
    fn desk(&mut self) {
        self.cover = None;
        self.all.retain(|p| matches!(p.step, Step::Away | Step::Back | Step::There));
        let now = Instant::now();
        // Changed their mind before the windows were there.
        let back: Vec<isize> = self.all.iter().filter(|p| p.party).map(|p| p.h).collect();
        if !back.is_empty() {
            self.away.retain(|h| wins::exists(*h));
            for p in self.all.iter_mut().filter(|p| p.party) {
                (p.step, p.party, p.from) = (Step::Away, false, now);
            }
            return;
        }
        let open: Vec<isize> = self.lister.list().into_iter().filter(|w| !w.minimized && (cfg!(not(test)) || w.title.starts_with("genie-test"))).map(|w| w.hwnd).collect();
        if open.is_empty() {
            // From the back to the front, so that they lie over each other as they will.
            self.away.retain(|h| wins::exists(*h) && unsafe { IsIconic(hwnd(*h)).as_bool() });
            let wait = queue(self.away.len());
            for (i, h) in self.away.iter().rev().enumerate() {
                let at = self.all.iter().position(|p| p.h == *h);
                let mut p = match at.map(|i| self.all.remove(i)) {
                    Some(p) => p,
                    None => match Play::new(*h, true) {
                        Some(p) => p,
                        None => continue,
                    },
                };
                (p.step, p.party, p.from) = (Step::Back, true, now + wait(i));
                self.all.push(p);
            }
            if !self.all.iter().any(|p| p.party) {
                self.away.iter().rev().for_each(|h| wins::activate(*h));
            }
            return;
        }
        let wait = queue(open.len());
        for (i, h) in open.iter().enumerate().rev() {
            self.all.retain(|p| p.h != *h);
            if let Some(mut p) = Play::new(*h, false) {
                (p.step, p.from) = (Step::Away, now + wait(i));
                self.all.push(p);
            }
        }
        // All pictures have to be there before the windows go.
        let _ = unsafe { DwmFlush() };
        // The one in front last: each time it goes, Windows would bring the next one to the front.
        open.iter().rev().for_each(|h| wins::minimize(*h));
        if cfg!(not(test)) {
            smooth_platform::util::foreground(unsafe { GetShellWindow() });
        }
        self.away = open;
    }
    fn go(&mut self, now: Instant) {
        let late = &mut self.late;
        let asleep = |h: isize| wins::exists(h) && unsafe { IsIconic(hwnd(h)).as_bool() };
        self.all.retain_mut(|p| {
            let on = p.go(now);
            if !on && matches!(p.step, Step::Landing(_)) && asleep(p.h) {
                late.push(p.h);
            }
            on
        });
        let party = || self.all.iter().filter(|p| p.party);
        if party().next().is_some() && party().all(|p| p.step == Step::There) {
            let (plays, rest) = std::mem::take(&mut self.all).into_iter().partition(|p| p.party);
            self.all = rest;
            let away = std::mem::take(&mut self.away);
            self.cover = Cover::lift(plays, away.clone());
            if self.cover.is_none() {
                away.iter().rev().for_each(|h| wins::activate(*h));
            }
        }
        if let Some(c) = self.cover.take_if(|c| !c.go(now)) {
            self.late.extend(c.all.iter().copied().filter(|h| asleep(*h)));
        }
        self.late.retain(|h| wins::exists(*h));
        // Not when the window is gone: that news may still be on its way to us.
        self.snap.take_if(|s| now >= s.until);
        if let Some(w) = &self.wind {
            self.clouds.retain_mut(|c| c.go(w, now));
        }
    }
}

fn hear(all: &mut Vec<Play>, what: u32, h: isize) {
    // One that is as good as back starts from the beginning.
    if what != MINIMISED && what != LET_GO {
        all.retain(|p| p.h != h || !matches!(p.step, Step::Settling(_)));
    }
    all.retain(|p| p.h != h || !matches!(p.step, Step::Opening | Step::Closing));
    let at = all.iter().position(|p| p.h == h);
    match (what, at) {
        (PRESSED, None) => all.extend(Play::new(h, false)),
        (LET_GO, Some(i)) if matches!(all[i].step, Step::Ready(_)) => {
            // The window acts on it at once, if it does at all.
            all[i].step = Step::Ready(Instant::now() + Duration::from_millis(250));
        }
        (MINIMISED, Some(i)) if matches!(all[i].step, Step::Ready(_)) => {
            all[i].last = Instant::now();
            all[i].step = Step::Away;
        }
        (AWAY, None) => {
            if let Some(mut p) = Play::new(h, false) {
                // The picture has to be there before the window goes.
                let _ = unsafe { DwmFlush() };
                (p.step, p.last) = (Step::Away, Instant::now());
                all.push(p);
            }
            wins::minimize(h);
        }
        // Changed their mind while it was on its way.
        (AWAY, Some(i)) => {
            all[i].step = Step::Away;
            all[i].still = None;
            wins::minimize(h);
        }
        (BACK, Some(i)) => all[i].step = Step::Back,
        (BACK, None) => match Play::new(h, true) {
            Some(p) => all.push(p),
            None => wins::activate(h),
        },
        _ => {}
    }
}

/// What a window says about its title: what is at the pointer, and where its buttons to minimise and to maximise are.
struct Title {
    window: Rect,
    scale: f32,
    hit: u32,
    min: Rect,
    max: Rect,
    close: Rect,
}
impl Title {
    fn ask(root: HWND, p: POINT) -> Option<Title> {
        let ask = |m: u32, l: LPARAM| {
            let mut a = 0;
            (unsafe { SendMessageTimeoutW(root, m, WPARAM(0), l, SMTO_ABORTIFHUNG | SMTO_BLOCK, 40, Some(&mut a)) }.0 != 0).then_some(a)
        };
        let at = LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as i32 as isize);
        let hit = ask(WM_NCHITTEST, at)? as u32;
        let mut t = TITLEBARINFOEX { cbSize: size_of::<TITLEBARINFOEX>() as u32, ..Default::default() };
        ask(WM_GETTITLEBARINFOEX, LPARAM(&mut t as *mut _ as isize));
        let scale = unsafe { GetDpiForWindow(root) }.max(96) as f32 / 96.0;
        Some(Title { window: seen(id(root))?, scale, hit, min: of(t.rgrect[2]), max: of(t.rgrect[3]), close: of(t.rgrect[5]) })
    }
    /// Windows 11 draws the buttons wider than `WM_NCHITTEST` believes: it calls the one to minimise a piece of the title,
    /// and the one beside it the button to minimise.
    fn minimises(&self, x: f32, y: f32) -> bool {
        let far = (self.window.right() - x) / self.scale;
        match self.hit {
            _ if self.max.contains(x, y) => false,
            HTMINBUTTON => true,
            HTCAPTION => self.min.contains(x, y),
            // Draws its title itself and does not tell. Where everybody has the button it most likely is one. If not, a
            // window moves without Windows' own movement for once.
            HTCLIENT => (0.0..44.0 * self.scale).contains(&(y - self.window.y)) && (76.0..150.0).contains(&far),
            _ => false,
        }
    }
    /// To take one for it by mistake costs a photograph that nobody sees.
    fn closes(&self, x: f32, y: f32) -> bool {
        let far = (self.window.right() - x) / self.scale;
        self.close.contains(x, y) || !self.max.contains(x, y) && self.hit == HTCLOSE || self.hit == HTCLIENT && y - self.window.y < 44.0 * self.scale && (0.0..50.0).contains(&far)
    }
}
/// What the button under the pointer would do.
fn on_button(root: HWND) -> Option<u32> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    let (t, x, y) = (Title::ask(root, p)?, p.x as f32, p.y as f32);
    if t.minimises(x, y) {
        return (way().is_some() && icon(id(root)).is_some()).then_some(PRESSED);
    }
    (closing() != Closing::Windows && t.closes(x, y)).then_some(CLOSING)
}
unsafe extern "system" fn heard(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if h.is_invalid() || matches!(ev, EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND) && (obj != OBJID_WINDOW.0 || child != 0) || TIME.load(Relaxed) == 0 {
        return;
    }
    if (EVENT_OBJECT_DESTROY..=EVENT_OBJECT_HIDE).contains(&ev) {
        if obj == OBJID_WINDOW.0 && child == 0 {
            let closes = closing() != Closing::Windows || OPENS.load(Relaxed);
            // Menus and the like come and go all the time.
            let own = |h: HWND| unsafe { GetWindowLongW(h, GWL_STYLE) } as u32 & WS_CHILD.0 == 0;
            match ev {
                EVENT_OBJECT_SHOW if OPENS.load(Relaxed) && own(h) => tell(SHOWN, id(h)),
                EVENT_OBJECT_HIDE if closes && own(h) => tell(GONE, id(h)),
                EVENT_OBJECT_DESTROY if closes => tell(GONE, id(h)),
                _ => false,
            };
        }
        return;
    }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    match ev {
        EVENT_SYSTEM_FOREGROUND => tell(FRONT, id(root)),
        EVENT_SYSTEM_CAPTURESTART => on_button(root).is_some_and(|b| tell(b, id(root))),
        EVENT_SYSTEM_CAPTUREEND => tell(LET_GO, id(root)),
        EVENT_SYSTEM_MINIMIZESTART => tell(MINIMISED, id(h)),
        EVENT_SYSTEM_MINIMIZEEND => way().is_some() && tell(RESTORED, id(h)),
        _ => false,
    };
}

fn run() {
    unsafe {
        for (a, b) in [
            (EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        ] {
            SetWinEventHook(a, b, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        let mut scene = Scene::default();
        let mut m = MSG::default();
        // Makes the queue, so nothing sent from now on gets lost.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        scene.hear(CHANGED, 0);
        loop {
            // With nothing to show it sleeps.
            if scene.quiet() && !GetMessageW(&mut m, None, 0, 0).as_bool() {
                return;
            }
            let mut got = scene.quiet() || PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool();
            while got {
                if m.hwnd.is_invalid() && (PRESSED..=RESTORED).contains(&m.message) {
                    scene.hear(m.message, m.lParam.0);
                } else if m.message == WM_TIMER && m.hwnd.is_invalid() {
                    scene.look();
                } else {
                    DispatchMessageW(&m);
                }
                got = PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool();
            }
            let now = Instant::now();
            scene.go(now);
            if !scene.quiet() && DwmFlush().is_err() {
                std::thread::sleep(Duration::from_millis(8));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_edges_nobody_sees_are_left_out() {
        let outer = rect(100.0, 50.0, 716.0, 489.0);
        assert_eq!(inside(outer, (702.0, 482.0)), rect(107.0, 50.0, 702.0, 482.0));
        assert_eq!(inside(outer, (716.0, 489.0)), outer);
        assert_eq!(inside(outer, (300.0, 200.0)), outer, "a picture of another size says nothing about edges");
    }
    #[test]
    fn each_windows_begins_its_pictures_elsewhere() {
        let (large, e) = ((1920.0, 1080.0), (8.0, 8.0));
        assert_eq!(cut(large, e, Some(large), true), rect(8.0, 8.0, 1920.0, 1080.0));
        assert_eq!(cut(large, e, Some(large), false), rect(0.0, 0.0, 1920.0, 1080.0));
        for eleven in [true, false] {
            assert_eq!(cut((1936.0, 1096.0), e, Some(large), eleven), rect(8.0, 8.0, 1920.0, 1080.0), "told with its edges");
            assert_eq!(cut((716.0, 489.0), (7.0, 0.0), Some((702.0, 482.0)), eleven), rect(7.0, 0.0, 702.0, 482.0));
            assert_eq!(cut(large, (0.0, 0.0), Some(large), eleven), rect(0.0, 0.0, 1920.0, 1080.0), "one without edges");
        }
        assert_eq!(cut((702.0, 482.0), (7.0, 0.0), None, false), rect(0.0, 0.0, 702.0, 482.0));
    }
    #[test]
    fn a_new_window_finds_its_icon() {
        assert_eq!(home("", r"C:\a.exe"), None);
        homes(vec![("App.A".into(), r"C:\a.exe".into(), [100, 10, 140, 50]), (r"C:\b.exe".into(), r"C:\b.exe".into(), [150, 10, 190, 50])]);
        assert_eq!(home("App.A", ""), Some(rect(100.0, 10.0, 40.0, 40.0)));
        assert_eq!(home("", r"c:\B.exe"), Some(rect(150.0, 10.0, 40.0, 40.0)));
        assert_eq!(home("", r"C:\new.exe"), Some(rect(170.0, 10.0, 40.0, 40.0)), "after the last");
        homes(vec![]);
    }
    #[test]
    fn a_program_that_starts_is_opened_once() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let comes = |s: &mut Starts, h: isize, app: &str, now: u64| s.comes(h, app.into(), false, at(now));
        let mut s = Starts::default();
        assert!(comes(&mut s, 1, "steam", 0), "it is loading");
        s.goes(1, at(8));
        assert!(!comes(&mut s, 2, "steam", 9), "who is there");
        assert!(comes(&mut s, 3, "files", 10), "another app");
        s.goes(2, at(60));
        assert!(!comes(&mut s, 4, "steam", 62), "and at last itself, in place of the one before");
        assert!(comes(&mut s, 5, "steam", 200), "a second window much later");
        assert!(!comes(&mut s, 5, "steam", 300), "shown again without having gone");
        s.goes(5, at(400));
        s.goes(5, at(500));
        assert!(comes(&mut s, 5, "steam", 501), "back from the tray, and only the first news of its going counts");
        s.closed(5);
        assert!(comes(&mut s, 6, "steam", 502), "closed and opened again by hand");
        assert!(!s.comes(6, "steam".into(), true, at(505)), "minimised by itself while it starts");
        assert!(s.comes(6, "steam".into(), true, at(600)));
        assert!(comes(&mut s, 7, r"C:\Windows\explorer.exe", 700) && comes(&mut s, 8, r"C:\Windows\explorer.exe", 701), "folders");
    }
    /// Needs a window called `genie-busy` that does not answer for four seconds once it is minimised.
    #[test]
    #[ignore]
    fn a_busy_one_is_poured_once() {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let w = FindWindowW(None, w!("genie-busy")).unwrap();
            let h = id(w);
            icons(&[(h, [900, 1000, 944, 1044])]);
            set(Duration::from_millis(380), Some(Way::Genie), true, Closing::Windows);
            wait(200);
            let stages = || {
                let (mut n, mut at) = (0, None);
                while let Ok(s) = FindWindowExW(None, at, w!("STATIC"), None) {
                    n += (wins::pid(s) == std::process::id() && IsWindowVisible(s).as_bool()) as u32;
                    at = Some(s);
                }
                n
            };
            wins::minimize(h);
            wait(900);
            assert!(IsIconic(w).as_bool());
            activate(h);
            let (mut times, mut was) = (0, 0);
            for _ in 0..700 {
                let n = stages();
                times += (n > 0 && was == 0) as u32;
                was = n;
                wait(10);
            }
            assert!(!IsIconic(w).as_bool(), "it has come back in the end");
            assert_eq!(times, 1);
        }
    }
    #[test]
    fn finds_the_button_to_minimise() {
        let window = rect(300.0, 200.0, 709.0, 482.0);
        let (min, max) = (rect(862.0, 201.0, 47.0, 29.0), rect(909.0, 201.0, 46.0, 29.0));
        let at = |hit, x: f32| Title { window, scale: 1.0, hit, min, max, close: Rect::default() }.minimises(x, 215.0);
        assert!(at(HTCAPTION, 885.0), "what Windows 11 says about its own button");
        assert!(!at(HTMINBUTTON, 930.0), "and about the one beside it");
        assert!(!at(HTCAPTION, 600.0), "to drag the window");
        let own = |hit, x: f32| Title { window, scale: 1.0, hit, min: Rect::default(), max: Rect::default(), close: Rect::default() }.minimises(x, 215.0);
        assert!(own(HTMINBUTTON, 885.0) && own(HTCLIENT, 885.0));
        assert!(!own(HTCLIENT, 990.0) && !own(HTCLIENT, 500.0), "the button to close, and tabs");
    }
    /// Needs a window called `genie-test`: `cargo test -p smooth-shell pours -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pours_a_real_window() {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let w = FindWindowW(None, w!("genie-test")).unwrap();
            let h = id(w);
            icons(&[(h, [900, 1000, 944, 1044])]);
            set(Duration::from_millis(380), Some(Way::Genie), false, Closing::Windows);
            wait(200);
            let iconic = || IsIconic(w).as_bool();
            let stages = || {
                let (mut n, mut at) = (0, None);
                while let Ok(s) = FindWindowExW(None, at, w!("STATIC"), None) {
                    n += (wins::pid(s) == std::process::id() && IsWindowVisible(s).as_bool()) as u32;
                    at = Some(s);
                }
                n
            };
            for maximised in [false, true] {
                if maximised {
                    let _ = ShowWindowAsync(w, SW_MAXIMIZE);
                    wait(500);
                }
                let was = seen(h).unwrap();
                minimize(h);
                wait(150);
                assert!(iconic() && stages() == 1, "on its way");
                wait(600);
                assert!(iconic() && stages() == 0, "in the icon");
                let p = Play::new(h, true).expect("a minimised window has a picture");
                println!("picture {:?}, will be at {:?}, was at {was:?}", p.genie.size(), will_be_seen(h, p.genie.size()));
                drop(p);
                activate(h);
                wait(200);
                assert!(iconic() && stages() == 1, "coming back");
                wait(700);
                assert!(!iconic() && stages() == 0, "back");
                assert_eq!(seen(h).unwrap(), was);
            }
            // The button: pressed, let go, and the window goes.
            tell(PRESSED, h);
            wait(200);
            assert!(!iconic() && stages() == 1, "ready");
            tell(LET_GO, h);
            wins::minimize(h);
            wait(200);
            assert!(iconic() && stages() == 1, "poured");
            // Another mind, half way.
            activate(h);
            wait(900);
            assert!(!iconic() && stages() == 0, "turned round");
            // Pressed, but let go somewhere else.
            tell(PRESSED, h);
            wait(100);
            tell(LET_GO, h);
            wait(500);
            assert!(!iconic() && stages() == 0, "nothing happened");
        }
    }
    /// Needs a window called `genie-test`: it is brought back past us, as a program does it itself.
    #[test]
    #[ignore]
    fn one_that_comes_back_by_itself_is_poured_too() {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let w = FindWindowW(None, w!("genie-test")).unwrap();
            let h = id(w);
            icons(&[(h, [900, 1000, 944, 1044])]);
            set(Duration::from_millis(380), Some(Way::Genie), false, Closing::Windows);
            wait(200);
            let stages = || {
                let (mut n, mut at) = (0, None);
                while let Ok(s) = FindWindowExW(None, at, w!("STATIC"), None) {
                    n += (wins::pid(s) == std::process::id() && IsWindowVisible(s).as_bool()) as u32;
                    at = Some(s);
                }
                n
            };
            for round in 0..3 {
                wins::minimize(h);
                wait(700);
                assert!(IsIconic(w).as_bool() && stages() == 0);
                wins::activate(h);
                let seen = (0..30).map(|_| (wait(10), stages()).1).max().unwrap();
                assert!(seen > 0, "round {round}: nothing was poured");
                wait(900);
                assert!(!IsIconic(w).as_bool() && stages() == 0, "round {round}: something was left behind");
            }
        }
    }
    /// Needs three windows called `genie-test1` to `genie-test3`.
    #[test]
    #[ignore]
    fn shows_the_desktop_and_brings_all_back() {
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let all: Vec<HWND> = (1..=3).map(|i| FindWindowW(None, &HSTRING::from(format!("genie-test{i}"))).unwrap()).collect();
            // The last one has no icon.
            icons(&[(id(all[0]), [900, 1390, 944, 1434]), (id(all[1]), [960, 1390, 1004, 1434])]);
            let way = std::env::var("WAY").map_or(Way::Genie, |w| if w == "swirl" { Way::Swirl } else { Way::Shrink });
            set(Duration::from_millis(380), Some(way), false, Closing::Windows);
            wait(300);
            let order = || -> Vec<isize> { wins::Lister::default().list().iter().filter(|w| w.title.starts_with("genie-test")).map(|w| w.hwnd).collect() };
            let iconic = || all.iter().filter(|w| IsIconic(**w).as_bool()).count();
            let was = (order(), all.iter().map(|w| seen(id(*w))).collect::<Vec<_>>());
            for _ in 0..2 {
                assert!(desktop());
                wait(900);
                assert_eq!(iconic(), 3);
                assert!(desktop());
                wait(1700);
                assert_eq!(iconic(), 0);
                assert_eq!((order(), all.iter().map(|w| seen(id(*w))).collect::<Vec<_>>()), was);
            }
            // Another mind, half way there and half way back.
            desktop();
            wait(150);
            desktop();
            wait(150);
            assert_eq!(iconic(), 3);
            desktop();
            wait(900);
            assert_eq!(iconic(), 3);
            desktop();
            wait(1700);
            assert_eq!((iconic(), order()), (0, was.0));
        }
    }
    /// For somebody who watches the screen: windows of the program in `SMOOTH_EXE` come out of an icon and fade.
    #[test]
    #[ignore]
    fn opens_and_closes() {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            homes(vec![("test".into(), std::env::var("SMOOTH_EXE").unwrap(), [900, 1390, 944, 1434])]);
            set(Duration::from_millis(380), Some(Way::Genie), true, if std::env::var("CLOSING").is_ok() { Closing::Fade } else { Closing::Dust });
            for _ in 0..70 {
                if let Ok(w) = FindWindowW(None, w!("genie-close")) {
                    std::thread::sleep(Duration::from_millis(1500));
                    wins::front(id(w));
                    std::thread::sleep(Duration::from_millis(300));
                    close(id(w));
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            std::thread::sleep(Duration::from_millis(900));
        }
    }
    /// Minimises the window named in `SMOOTH_WINDOW` and brings it back, three times, for somebody who watches the screen.
    #[test]
    #[ignore]
    fn there_and_back() {
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let h = id(FindWindowW(None, &HSTRING::from(std::env::var("SMOOTH_WINDOW").unwrap())).unwrap());
            icons(&[(h, [900, 1390, 944, 1434])]);
            set(Duration::from_millis(380), Some(Way::Genie), false, Closing::Windows);
            std::thread::sleep(Duration::from_millis(300));
            let was = seen(h);
            for _ in 0..3 {
                minimize(h);
                std::thread::sleep(Duration::from_millis(900));
                let g = Genie::new(win::stage(0, 0, 10, 10).unwrap(), h, |size| part(h, size)).unwrap();
                println!("picture {:?}\nwill {:?}\nwas  {was:?}\nmonitor {:?}", g.size(), will_be_seen(h, g.size()), monitor(h));
                drop(g);
                activate(h);
                std::thread::sleep(Duration::from_millis(1300));
            }
        }
    }
}
