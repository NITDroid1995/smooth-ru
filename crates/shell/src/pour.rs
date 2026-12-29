//! Windows of other programs are poured into their icons when they are minimised, and out of them when they come back.
//!
//! Windows has a movement of its own for that. It can be switched off for a window, but only before it begins, so this
//! happens at the last moment: when the button to minimise is pressed (it acts when it is let go), or when Smooth itself
//! is about to minimise a window. Whatever goes another way moves as it always has.
use crate::win;
use smooth_compose::genie::{mouth, Genie};
use smooth_core::{rect, Rect};
use smooth_platform::util::{hwnd, id};
use smooth_platform::wins;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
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
/// How long one takes in milliseconds; 0 when it is switched off.
static TIME: AtomicU32 = AtomicU32::new(0);
/// The windows with their icons, in pixels of the desktop: left, top, right, bottom.
static ICONS: Mutex<Vec<(isize, [i16; 4])>> = Mutex::new(Vec::new());

const PRESSED: u32 = WM_APP + 1;
const LET_GO: u32 = WM_APP + 2;
const MINIMISED: u32 = WM_APP + 3;
const AWAY: u32 = WM_APP + 4;
const BACK: u32 = WM_APP + 5;

pub fn icons(all: &[(isize, [i16; 4])]) {
    if let Ok(mut i) = ICONS.lock() {
        i.clear();
        i.extend_from_slice(all);
    }
}
/// No time at all switches it off.
pub fn set(time: Duration) {
    TIME.store(time.as_millis() as u32, Relaxed);
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !time.is_zero() {
        ONCE.call_once(|| smooth_platform::util::thread("pour", run));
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
    if icon(h).is_none() || !tell(AWAY, h) {
        wins::minimize(h);
    }
}
/// Bring a window to the front, out of its icon if it is there.
pub fn activate(h: isize) {
    let minimised = unsafe { IsIconic(hwnd(h)).as_bool() };
    if !minimised || icon(h).is_none() || !tell(BACK, h) {
        wins::activate(h);
    }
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
    /// The window itself has been told to come back, and a still picture lies over it until it is there.
    Landing(Instant),
    /// It is there since then.
    Settling(Instant),
}

struct Play {
    h: isize,
    // Before the stage: it takes its pictures off it.
    genie: Genie,
    _stage: Stage,
    still: Option<Stage>,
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
        let icon = icon(h)?;
        let open = if back { None } else { Some(seen(h)?) };
        let (m, _) = monitor(h)?;
        // All of the screen, and the icon when that is on another one.
        let (l, t) = (m.x.min(icon.x), m.y.min(icon.y));
        let all = rect(l, t, m.right().max(icon.right()) - l, m.bottom().max(icon.bottom()) - t);
        let stage = Stage(win::stage(all.x as i32, all.y as i32, all.w as i32, all.h as i32)?);
        let genie = Genie::new(stage.0, h, |size| edges(h, size))?;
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
        let p = Play { h, genie, _stage: stage, still: None, corner: (all.x, all.y), window: here(window), icon: mouth(here(icon)), t: back as u8 as f32, step, last: now };
        p.genie.at(p.window, p.icon, p.t).then_some(p)
    }
    /// Put a still picture over the window, just as it is on the screen now.
    fn hold(&mut self) {
        self.genie.at(self.window, self.icon, 0.0);
        let r = self.window.offset(self.corner.0, self.corner.1);
        unsafe {
            // What was drawn last is surely on the screen after the second one.
            let _ = DwmFlush().and_then(|_| DwmFlush());
            self.still = win::still(r.x as i32, r.y as i32, r.w as i32, r.h as i32).map(Stage);
            let _ = DwmFlush();
        }
    }
    /// One picture further. `false` when it is over.
    fn go(&mut self, now: Instant) -> bool {
        let time = TIME.load(Relaxed).max(1) as f32 / 1000.0;
        // A hiccup of the computer must not make it jump.
        let by = (now - self.last).as_secs_f32().min(0.034) / time;
        self.last = now;
        let iconic = unsafe { IsIconic(hwnd(self.h)).as_bool() };
        match self.step {
            _ if !wins::exists(self.h) => return false,
            Step::Ready(until) => return now < until,
            Step::Away => {
                self.t = (self.t + by).min(1.0);
                if self.t >= 1.0 {
                    return false;
                }
            }
            Step::Back => {
                self.t = (self.t - by).max(0.0);
                if self.t <= 0.0 {
                    self.hold();
                    wins::activate(self.h);
                    self.step = Step::Landing(now + Duration::from_millis(700));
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
        self.genie.at(self.window, self.icon, self.t)
    }
}
impl Drop for Play {
    fn drop(&mut self) {
        // From here on it moves as it always has: when it is closed, or brought back by somebody else.
        moves(self.h, true);
    }
}

fn hear(all: &mut Vec<Play>, what: u32, h: isize) {
    // One that is as good as back starts from the beginning.
    if what != MINIMISED && what != LET_GO {
        all.retain(|p| p.h != h || !matches!(p.step, Step::Settling(_)));
    }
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
        Some(Title { window: seen(id(root))?, scale, hit, min: of(t.rgrect[2]), max: of(t.rgrect[3]) })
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
}
/// The button to minimise is under the pointer.
fn on_button(root: HWND) -> bool {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.is_ok() && Title::ask(root, p).is_some_and(|t| t.minimises(p.x as f32, p.y as f32))
}
unsafe extern "system" fn heard(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if h.is_invalid() || ev == EVENT_SYSTEM_MINIMIZESTART && (obj != OBJID_WINDOW.0 || child != 0) || TIME.load(Relaxed) == 0 {
        return;
    }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    match ev {
        EVENT_SYSTEM_CAPTURESTART if icon(id(root)).is_some() && on_button(root) => tell(PRESSED, id(root)),
        EVENT_SYSTEM_CAPTUREEND => tell(LET_GO, id(root)),
        EVENT_SYSTEM_MINIMIZESTART => tell(MINIMISED, id(h)),
        _ => false,
    };
}

fn run() {
    unsafe {
        for (a, b) in [(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART)] {
            SetWinEventHook(a, b, None, Some(heard), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        let mut all: Vec<Play> = vec![];
        let mut m = MSG::default();
        // Makes the queue, so nothing sent from now on gets lost.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        loop {
            // With nothing to show it sleeps.
            if all.is_empty() && !GetMessageW(&mut m, None, 0, 0).as_bool() {
                return;
            }
            let mut got = all.is_empty() || PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool();
            while got {
                if m.hwnd.is_invalid() && (PRESSED..=BACK).contains(&m.message) {
                    hear(&mut all, m.message, m.lParam.0);
                } else {
                    DispatchMessageW(&m);
                }
                got = PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool();
            }
            let now = Instant::now();
            all.retain_mut(|p| p.go(now));
            if !all.is_empty() && DwmFlush().is_err() {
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
    fn finds_the_button_to_minimise() {
        let window = rect(300.0, 200.0, 709.0, 482.0);
        let (min, max) = (rect(862.0, 201.0, 47.0, 29.0), rect(909.0, 201.0, 46.0, 29.0));
        let at = |hit, x: f32| Title { window, scale: 1.0, hit, min, max }.minimises(x, 215.0);
        assert!(at(HTCAPTION, 885.0), "what Windows 11 says about its own button");
        assert!(!at(HTMINBUTTON, 930.0), "and about the one beside it");
        assert!(!at(HTCAPTION, 600.0), "to drag the window");
        let own = |hit, x: f32| Title { window, scale: 1.0, hit, min: Rect::default(), max: Rect::default() }.minimises(x, 215.0);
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
            set(Duration::from_millis(380));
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
    /// Minimises the window named in `SMOOTH_WINDOW` and brings it back, three times, for somebody who watches the screen.
    #[test]
    #[ignore]
    fn there_and_back() {
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let h = id(FindWindowW(None, &HSTRING::from(std::env::var("SMOOTH_WINDOW").unwrap())).unwrap());
            icons(&[(h, [900, 1390, 944, 1434])]);
            set(Duration::from_millis(380));
            std::thread::sleep(Duration::from_millis(300));
            let was = seen(h);
            for _ in 0..3 {
                minimize(h);
                std::thread::sleep(Duration::from_millis(900));
                let g = Genie::new(win::stage(0, 0, 10, 10).unwrap(), h, |_| (0.0, 0.0)).unwrap();
                println!("picture {:?}\nwill {:?}\nwas  {was:?}\nmonitor {:?}", g.size(), will_be_seen(h, g.size()), monitor(h));
                drop(g);
                activate(h);
                std::thread::sleep(Duration::from_millis(1300));
            }
        }
    }
}
