//! The typeface Windows itself writes with: titles of windows, menus, messages, the names on the desktop. Always possible to undo.
//!
//! This is the setting Windows has for it, for the current user alone. What programs draw with a typeface of their own stays
//! as it is, and so do the new parts of Windows. Replacing Segoe UI for them would take administrator rights and a change that
//! can leave a computer without readable letters, so that is not done.
//!
//! As with the taskbar, what was there is written to a file first.
use crate::util::{reg_delete, reg_set_text, reg_text};
use smooth_core::store::write_atomic;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The typefaces somebody has installed without an administrator.
const KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Fonts";
/// What Windows comes with, in case the file does not say.
const USUAL: &str = "Segoe UI";

struct Metrics(NONCLIENTMETRICSW, LOGFONTW);
impl Metrics {
    fn read() -> Result<Metrics> {
        let mut m = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        let mut i = LOGFONTW::default();
        unsafe {
            SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, m.cbSize, Some(&mut m as *mut _ as _), Default::default())?;
            SystemParametersInfoW(SPI_GETICONTITLELOGFONT, size_of::<LOGFONTW>() as u32, Some(&mut i as *mut _ as _), Default::default())?;
        }
        Ok(Metrics(m, i))
    }
    /// Every window hears of it, so this may take a moment.
    fn write(&mut self) -> Result<()> {
        let how = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
        unsafe {
            SystemParametersInfoW(SPI_SETNONCLIENTMETRICS, self.0.cbSize, Some(&mut self.0 as *mut _ as _), how)?;
            SystemParametersInfoW(SPI_SETICONTITLELOGFONT, size_of::<LOGFONTW>() as u32, Some(&mut self.1 as *mut _ as _), how)
        }
    }
    fn fonts(&mut self) -> [&mut LOGFONTW; 6] {
        let m = &mut self.0;
        [&mut m.lfCaptionFont, &mut m.lfSmCaptionFont, &mut m.lfMenuFont, &mut m.lfStatusFont, &mut m.lfMessageFont, &mut self.1]
    }
    fn names(&mut self) -> Vec<String> {
        self.fonts().iter().map(|f| name(f)).collect()
    }
}
fn name(f: &LOGFONTW) -> String {
    let n = f.lfFaceName.iter().position(|c| *c == 0).unwrap_or(f.lfFaceName.len());
    String::from_utf16_lossy(&f.lfFaceName[..n])
}
/// Sizes and weights stay.
fn rename(f: &mut LOGFONTW, to: &str) {
    f.lfFaceName = [0; 32];
    // The last one has to stay a zero.
    for (a, b) in f.lfFaceName[..31].iter_mut().zip(to.encode_utf16()) {
        *a = b;
    }
}

/// What the file remembers: our typeface, the six before it, and the files that were installed for it.
#[derive(Debug, Default, PartialEq)]
struct Note {
    ours: String,
    before: Vec<String>,
    files: Vec<(String, String)>,
}
impl Note {
    fn write(&self) -> String {
        let mut s = format!("ours\t{}\n", self.ours);
        self.before.iter().for_each(|b| s += &format!("before\t{b}\n"));
        self.files.iter().for_each(|(title, path)| s += &format!("file\t{title}\t{path}\n"));
        s
    }
    fn read(s: &str) -> Note {
        let mut n = Note::default();
        for l in s.lines() {
            match l.split('\t').collect::<Vec<_>>()[..] {
                ["ours", x] => n.ours = x.into(),
                ["before", x] => n.before.push(x.into()),
                ["file", title, path] => n.files.push((title.into(), path.into())),
                _ => {}
            }
        }
        n
    }
    /// What a name goes back to. `None`: somebody has chosen another one since then.
    fn old(&self, i: usize, now: &str) -> Option<&str> {
        (now == self.ours).then(|| self.before.get(i).map_or(USUAL, |b| b.as_str())).map(|b| if b.is_empty() || b == self.ours { USUAL } else { b })
    }
}

/// `files` are what the typeface consists of, with the names Windows lists them under.
pub fn put_on(ours: &str, files: &[(PathBuf, &str)], note: &Path) -> Result<()> {
    take_off(note);
    let mut m = Metrics::read()?;
    let mut n = Note { ours: ours.into(), before: m.names(), files: vec![] };
    let to = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Fonts");
    let new: Vec<_> = files.iter().filter(|f| reg_text(HKEY_CURRENT_USER, KEY, f.1).is_none()).collect();
    n.files = new.iter().map(|(f, title)| (title.to_string(), to.join(f.file_name().unwrap_or_default()).to_string_lossy().into())).collect();
    write_atomic(note, n.write().as_bytes())?;
    let mut all = || {
        std::fs::create_dir_all(&to)?;
        for ((from, _), (title, path)) in new.iter().zip(&n.files) {
            if !Path::new(path).exists() {
                std::fs::copy(from, path)?;
            }
            reg_set_text(HKEY_CURRENT_USER, KEY, title, path)?;
            unsafe { AddFontResourceW(&HSTRING::from(path)) };
        }
        tell();
        m.fonts().into_iter().for_each(|f| rename(f, ours));
        m.write()
    };
    all().inspect_err(|_| {
        take_off(note);
    })
}
/// Whether there was anything to give back.
pub fn take_off(note: &Path) -> bool {
    let Ok(n) = std::fs::read_to_string(note).map(|s| Note::read(&s)) else { return false };
    if let Ok(mut m) = Metrics::read() {
        let names = m.names();
        for (i, f) in m.fonts().into_iter().enumerate() {
            if let Some(old) = n.old(i, &names[i]) {
                rename(f, old);
            }
        }
        if m.names() != names && m.write().is_err() {
            // The file stays, so it can be tried again.
            return true;
        }
    }
    for (title, path) in &n.files {
        reg_delete(HKEY_CURRENT_USER, KEY, title);
        let _ = unsafe { RemoveFontResourceW(&HSTRING::from(path)) };
        // A program may still have it open. Then it stays there, unused.
        let _ = std::fs::remove_file(path);
    }
    tell();
    let _ = std::fs::remove_file(note);
    true
}
/// Everybody should look at the list of typefaces again. Posted, so that nobody can hold it up.
fn tell() {
    let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), WM_FONTCHANGE, WPARAM(0), LPARAM(0)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_remembers() {
        let n = Note { ours: "Inter".into(), before: vec!["Segoe UI".into(), "Tahoma".into()], files: vec![("Inter (TrueType)".into(), r"C:\a b\Inter.ttf".into())] };
        assert_eq!(Note::read(&n.write()), n);
        assert_eq!([n.old(0, "Inter"), n.old(1, "Inter"), n.old(5, "Inter"), n.old(1, "Arial")], [Some("Segoe UI"), Some("Tahoma"), Some(USUAL), None]);
        let odd = Note::read("before\tInter\nnonsense\nours\tInter\nfile\tx");
        assert_eq!((odd.old(0, "Inter"), odd.files.len()), (Some(USUAL), 0));
    }
    #[test]
    fn names_fit() {
        let mut f = LOGFONTW { lfHeight: -12, ..Default::default() };
        rename(&mut f, "A typeface with a name that is much too long");
        assert_eq!((name(&f).len(), f.lfHeight), (31, -12));
        rename(&mut f, "Inter");
        assert_eq!(name(&f), "Inter");
    }
    /// Changes the typeface of Windows for a moment and takes it back.
    #[test]
    #[ignore = "changes the real desktop"]
    fn there_and_back() {
        let note = std::env::temp_dir().join(format!("smooth-fonts-{}.txt", std::process::id()));
        let before = Metrics::read().unwrap().names();
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../shell/res/mac/InterVariable.ttf");
        put_on("Inter Variable", &[(file, "Smooth test (TrueType)")], &note).unwrap();
        let now = Metrics::read().unwrap().names();
        // What Windows really draws with when it is asked for that name.
        let drawn = unsafe {
            let dc = CreateCompatibleDC(None);
            let mut f = LOGFONTW { lfHeight: -16, ..Default::default() };
            rename(&mut f, "Inter Variable");
            let font = CreateFontIndirectW(&f);
            let old = SelectObject(dc, font.into());
            let mut b = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut b)) as usize;
            SelectObject(dc, old);
            let _ = (DeleteObject(font.into()), DeleteDC(dc));
            String::from_utf16_lossy(&b[..n.saturating_sub(1)])
        };
        assert!(take_off(&note));
        let after = Metrics::read().unwrap().names();
        println!("было {before:?}\nстало {now:?}, рисует {drawn}\nвернулось {after:?}");
        assert!(now.iter().all(|n| n == "Inter Variable") && drawn == "Inter Variable");
        assert_eq!(before, after);
        assert!(reg_text(HKEY_CURRENT_USER, KEY, "Smooth test (TrueType)").is_none() && !note.exists());
    }
}
