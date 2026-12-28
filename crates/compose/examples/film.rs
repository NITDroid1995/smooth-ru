//! Does a film play here? `cargo run -p smooth-compose --example film -- C:\a.mp4`
use smooth_compose::film::Film;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;
fn main() -> windows::core::Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx = smooth_compose::Gfx::new()?;
        let f = {
            let path = std::env::args().nth(1).unwrap();
            Film::new(&gfx, &std::thread::spawn(move || smooth_compose::film::source(&path)).join().unwrap()?)?
        };
        for i in 0..12 {
            let until = std::time::Instant::now() + std::time::Duration::from_millis(250);
            while std::time::Instant::now() < until {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            println!("{} ms: plays {} {:?}", (i + 1) * 250, f.plays(), f.time());
        }
    }
    Ok(())
}
