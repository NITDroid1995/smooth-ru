//! The language somebody is typing in. Windows shows it on its taskbar, which is hidden.
use crate::util::{reg_text, text};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub id: isize,
    /// `РУ`, `EN`.
    pub short: String,
    pub name: String,
}

/// The window that gets the keys right now. In apps from the Store it belongs to another thread than the frame around it.
fn focus() -> HWND {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let known = GetGUIThreadInfo(0, &mut g).is_ok();
        [g.hwndFocus, g.hwndActive].into_iter().find(|w| known && !w.is_invalid()).unwrap_or_else(|| GetForegroundWindow())
    }
}
/// Every program has its own. `None` where Windows does not tell, as for a console.
pub fn current() -> Option<isize> {
    let id = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(focus(), None)) }.0 as isize;
    (id != 0).then_some(id)
}
/// The layouts somebody can choose from, in the order of Windows.
pub fn ids() -> Vec<isize> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all[..n.clamp(0, 32) as usize].iter().map(|k| k.0 as isize).collect()
}
pub fn all() -> Vec<Layout> {
    let mut v: Vec<Layout> =
        ids().into_iter().map(|id| Layout { id, short: short(&ask(id, LOCALE_SISO639LANGNAME)), name: smooth_core::i18n::capital(&ask(id, LOCALE_SNATIVELANGUAGENAME)) }).collect();
    // Two of one language are told apart by what their keyboards are called.
    let names: Vec<String> = v.iter().map(|l| l.name.clone()).collect();
    for l in v.iter_mut().filter(|l| names.iter().filter(|n| **n == l.name).count() > 1) {
        if let Some(k) = keyboard(l.id) {
            l.name = format!("{} · {k}", l.name);
        }
    }
    v
}
fn ask(id: isize, what: u32) -> String {
    let mut b = [0u16; 128];
    unsafe { GetLocaleInfoW(id as u32 & 0xffff, what, Some(&mut b)) };
    text(&b)
}
/// The upper half says which keyboard it is, where it is not a special one.
fn keyboard(id: isize) -> Option<String> {
    let k = id as u32 >> 16;
    (k < 0xf000).then(|| reg_text(HKEY_LOCAL_MACHINE, &format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{k:08x}"), "Layout Text")).flatten()
}
/// What stands on the bar: two letters, of the language's own alphabet where that is Cyrillic.
fn short(code: &str) -> String {
    match code {
        "ru" => "РУ".into(),
        "uk" => "УК".into(),
        "be" => "БЕ".into(),
        "bg" => "БГ".into(),
        "kk" => "ҚЗ".into(),
        c => c.to_uppercase(),
    }
}

/// Ask whoever has the keyboard to change to another layout. A program with the rights of an administrator does not listen.
pub fn choose(id: isize) {
    unsafe {
        let _ = PostMessageW(Some(focus()), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
    }
}
/// The one after this in the list.
pub fn next(all: &[Layout], now: isize) -> Option<isize> {
    let i = all.iter().position(|l| l.id == now);
    all.get(i.map_or(0, |i| (i + 1) % all.len())).map(|l| l.id).filter(|id| *id != now)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_letters_for_a_language() {
        assert_eq!(["ru", "en", "de", "uk"].map(short), ["РУ", "EN", "DE", "УК"]);
        let all = all();
        assert_eq!(all.len(), ids().len());
        assert!(all.iter().all(|l| !l.short.is_empty() && !l.name.is_empty()), "{all:?}");
    }
    #[test]
    fn goes_round() {
        let l = |id| Layout { id, short: String::new(), name: String::new() };
        let v = [l(1), l(2), l(3)];
        assert_eq!([next(&v, 1), next(&v, 3), next(&v, 9)], [Some(2), Some(1), Some(1)]);
        assert_eq!((next(&v[..1], 1), next(&[], 1)), (None, None));
    }
}
