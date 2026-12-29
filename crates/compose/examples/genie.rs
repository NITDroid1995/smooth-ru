//! Pours the window with the given title into a spot at the bottom of a square around it, and back.
//! `cargo run -p smooth-compose --example genie -- "Title" [slow [shrink|swirl|fade]]`
use smooth_compose::genie::{Genie, Way};
use smooth_shapes::rect;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let slow = args.get(2).is_some();
    let way = match args.get(3).map(|s| s.as_str()) {
        Some("shrink") => Way::Shrink,
        Some("swirl") => Way::Swirl,
        Some("fade") => Way::Fade,
        _ => Way::Genie,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let src = FindWindowW(None, &HSTRING::from(&args[1]))?;
        let (mut r, mut q) = (RECT::default(), RECT::default());
        GetWindowRect(src, &mut r)?;
        DwmGetWindowAttribute(src, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, 16)?;
        let (x, y, w, h) = (q.left - 60, q.top - 60, q.right - q.left + 120, q.bottom - q.top + 400);
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let win = CreateWindowExW(ex, w!("STATIC"), w!("genie-stage"), WS_POPUP, x, y, w, h, None, None, None, None)?;
        SetLayeredWindowAttributes(win, COLORREF(0), 255, LWA_ALPHA)?;
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        let t0 = Instant::now();
        let g = Genie::new(win.0 as _, src.0 as _, |(w, h)| smooth_shapes::rect((q.left - r.left) as f32, (q.top - r.top) as f32, w, h)).expect("no picture");
        println!("ready in {:?}; picture {:?}, window {}x{}, frame {}x{}", t0.elapsed(), g.size(), r.right - r.left, r.bottom - r.top, q.right - q.left, q.bottom - q.top);
        let window = rect(60.0, 60.0, (q.right - q.left) as f32, (q.bottom - q.top) as f32);
        let icon = rect(w as f32 * 0.7, h as f32 - 50.0, 44.0, 44.0);
        let on = BOOL(1);
        println!("quiet: {:?}", DwmSetWindowAttribute(src, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, 4));
        assert!(g.at(way, window, icon, 0.0));
        let _ = DwmFlush();
        let _ = ShowWindowAsync(src, SW_SHOWMINNOACTIVE);
        if slow {
            for t in [0.0, 0.15, 0.3, 0.45, 0.6, 0.75, 0.9] {
                g.at(way, window, icon, t);
                println!("t={t}");
                std::thread::sleep(Duration::from_millis(400));
            }
        } else {
            for back in [false, true] {
                let (t0, mut n, mut most) = (Instant::now(), 0, Duration::ZERO);
                loop {
                    let t = t0.elapsed().as_secs_f32() / 0.4;
                    let a = Instant::now();
                    g.at(way, window, icon, if back { 1.0 - t.min(1.0) } else { t.min(1.0) });
                    most = most.max(a.elapsed());
                    let _ = DwmFlush();
                    n += 1;
                    if t >= 1.0 {
                        break;
                    }
                }
                println!("{n} pictures in 0.4 s, the slowest took us {most:?}");
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let _ = ShowWindowAsync(src, SW_SHOWNOACTIVATE);
        std::thread::sleep(Duration::from_millis(60));
        let off = BOOL(0);
        let _ = DwmSetWindowAttribute(src, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4);
        drop(g);
        DestroyWindow(win)
    }
}
