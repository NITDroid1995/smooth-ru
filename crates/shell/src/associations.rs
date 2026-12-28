//! What Explorer knows about our archives: that we can open them, and two lines in its menu. All of it belongs to the current user.
use crate::archives::ENDINGS;
use crate::said;
use smooth_core::APP;
use smooth_platform::util;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const CLASSES: &str = r"Software\Classes";
const OURS: &str = "SmoothRU.Archive";
const ABILITIES: &str = r"Software\Smooth RU\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";
const UNPACK: &str = "SmoothRU.Unpack";
const PACK: &str = "SmoothRU.Pack";

fn set(path: &str, name: &str, value: &str) {
    let _ = util::reg_set_text(HKEY_CURRENT_USER, path, name, value);
}
fn tell() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
fn unpack_key(end: &str) -> String {
    format!(r"{CLASSES}\SystemFileAssociations\.{end}\shell\{UNPACK}")
}
fn pack_keys() -> [String; 2] {
    ["*", "Directory"].map(|k| format!(r"{CLASSES}\{k}\shell\{PACK}"))
}

/// Let Windows offer us for archives. It does not make us the one that opens them: only the user can, in the settings of Windows.
pub fn offer(exe: &str) {
    let open = format!(r"{CLASSES}\{OURS}");
    set(&open, "", said("Archive", "Архив"));
    set(&format!(r"{open}\DefaultIcon"), "", &format!("\"{exe}\",0"));
    set(&format!(r"{open}\shell\open\command"), "", &format!("\"{exe}\" \"%1\""));
    set(ABILITIES, "ApplicationName", APP);
    set(ABILITIES, "ApplicationDescription", said("Opens and makes archives", "Открывает и создаёт архивы"));
    set(ABILITIES, "ApplicationIcon", &format!("\"{exe}\",0"));
    for e in ENDINGS {
        set(&format!(r"{ABILITIES}\FileAssociations"), &format!(".{e}"), OURS);
        set(&format!(r"{CLASSES}\.{e}\OpenWithProgids"), OURS, "");
    }
    set(REGISTERED, APP, ABILITIES);
    tell();
}
/// The two lines in the menu of Explorer.
pub fn menu(exe: &str, on: bool) {
    if on {
        for e in ENDINGS.into_iter().chain(["iso"]) {
            verb(&unpack_key(e), exe, "--unpack", said("Extract here", "Распаковать сюда"));
        }
        for k in pack_keys() {
            verb(&k, exe, "--pack", said("Compress…", "Сжать…"));
        }
    } else {
        for k in ENDINGS.into_iter().chain(["iso"]).map(unpack_key).chain(pack_keys()) {
            util::reg_delete_tree(HKEY_CURRENT_USER, &k);
        }
    }
    tell();
}
fn verb(key: &str, exe: &str, arg: &str, label: &str) {
    set(key, "MUIVerb", label);
    set(key, "Icon", &format!("\"{exe}\",0"));
    // Without this Windows drops the line when more than fifteen files are chosen.
    set(key, "MultiSelectModel", "Player");
    set(&format!(r"{key}\command"), "", &format!("\"{exe}\" {arg} \"%1\""));
}
/// Everything of it.
pub fn forget() {
    menu("", false);
    for e in ENDINGS {
        util::reg_delete(HKEY_CURRENT_USER, &format!(r"{CLASSES}\.{e}\OpenWithProgids"), OURS);
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{CLASSES}\{OURS}"));
    util::reg_delete_tree(HKEY_CURRENT_USER, ABILITIES);
    util::reg_delete(HKEY_CURRENT_USER, REGISTERED, APP);
    tell();
}
/// Where Windows lets the user choose.
pub fn settings() -> String {
    format!("ms-settings:defaultapps?registeredAppUser={}", APP.replace(' ', "%20"))
}
