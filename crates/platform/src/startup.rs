//! What starts together with Windows, and the switch Task Manager has for each of them.
use crate::apps::link_target;
use crate::util::{reg_bytes, reg_keys, reg_set_bytes, reg_set_u32, reg_text, reg_u32, reg_values, text};
use smooth_core::procs::{allowed, verdict};
use smooth_core::removal::split;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
/// Where the switches are.
const NOTES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
/// Those of apps from the Store.
const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const FOLDER: &str = r"Microsoft\Windows\Start Menu\Programs\Startup";

/// Where a program is listed, which is also where its switch is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The list of the user or of the whole computer, the part of the notes about it and its name there.
    Note { machine: bool, part: &'static str, name: String },
    /// A package and its task.
    Package(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub place: Place,
    pub name: String,
    /// The program, or the family of the package.
    pub exe: String,
    pub on: bool,
}
impl Entry {
    /// For everybody on this computer; only an administrator may change it.
    pub fn for_all(&self) -> bool {
        matches!(self.place, Place::Note { machine: true, .. })
    }
}

fn root(machine: bool) -> HKEY {
    if machine {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    }
}
fn folder(machine: bool) -> PathBuf {
    Path::new(&std::env::var_os(if machine { "ProgramData" } else { "APPDATA" }).unwrap_or_default()).join(FOLDER)
}
fn expand(s: &str) -> String {
    let mut b = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut b)) };
    text(&b)
}
fn note(machine: bool, part: &'static str, name: String, title: String, exe: String) -> Entry {
    let on = allowed(reg_bytes(root(machine), &format!("{NOTES}\\{part}"), &name).as_deref());
    Entry { place: Place::Note { machine, part, name }, name: title, exe, on }
}

/// All of them, in no particular order.
pub fn list() -> Vec<Entry> {
    let mut out = vec![];
    for (machine, key, part) in [(false, RUN, "Run"), (true, RUN, "Run"), (true, RUN32, "Run32")] {
        for name in reg_values(root(machine), key) {
            let command = expand(&reg_text(root(machine), key, &name).unwrap_or_default());
            if !name.is_empty() && !command.is_empty() {
                let exe = split(&command, |p| Path::new(p).is_file()).0;
                out.push(note(machine, part, name.clone(), name, exe));
            }
        }
    }
    for machine in [false, true] {
        for f in std::fs::read_dir(folder(machine)).into_iter().flatten().flatten() {
            let (name, path) = (f.file_name().to_string_lossy().into_owned(), f.path().to_string_lossy().into_owned());
            if name.eq_ignore_ascii_case("desktop.ini") || !f.path().is_file() {
                continue;
            }
            let title = f.path().file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned());
            let exe = Some(&path).filter(|p| p.to_lowercase().ends_with(".lnk")).and_then(|p| link_target(p)).unwrap_or(path);
            out.push(note(machine, "StartupFolder", name, title, exe));
        }
    }
    for family in reg_keys(HKEY_CURRENT_USER, PACKAGES) {
        for task in reg_keys(HKEY_CURRENT_USER, &format!("{PACKAGES}\\{family}")) {
            // Other keys of a package have no such value.
            if let Some(state) = reg_u32(HKEY_CURRENT_USER, &format!("{PACKAGES}\\{family}\\{task}"), "State") {
                let name = family.split('_').next().unwrap_or_default().rsplit('.').next().unwrap_or_default().to_string();
                // 0 and 1 are off, 2 is on; 3 and 4 are the same by order of an administrator.
                out.push(Entry { place: Place::Package(family.clone(), task), name, exe: family.clone(), on: matches!(state, 2 | 4) });
            }
        }
    }
    out
}

/// Turn one on or off. For what is there for everybody Windows asks the user first; `false` when nothing came of it.
pub fn set(place: &Place, on: bool) -> bool {
    match place {
        Place::Package(family, task) => reg_set_u32(HKEY_CURRENT_USER, &format!("{PACKAGES}\\{family}\\{task}"), "State", if on { 2 } else { 1 }).is_ok(),
        Place::Note { machine, part, name } => {
            let key = format!("{NOTES}\\{part}");
            let value = verdict(on, crate::util::filetime());
            if reg_set_bytes(root(*machine), &key, name, &value).is_ok() {
                return true;
            }
            let Some(args) = machine.then(|| order(&key, name, &value)).flatten() else { return false };
            let tool = std::env::var("SystemRoot").unwrap_or_default() + r"\System32\reg.exe";
            crate::util::run_hidden(&tool, &args, true)
        }
    }
}
/// The same for `reg.exe`. A name that could end its argument is not passed on to something with the rights of an administrator.
fn order(key: &str, name: &str, value: &[u8]) -> Option<String> {
    let safe = !name.contains('"') && !name.ends_with('\\') && !name.chars().any(char::is_control);
    let hex: String = value.iter().map(|b| format!("{b:02X}")).collect();
    safe.then(|| format!("add \"HKLM\\{key}\" /v \"{name}\" /t REG_BINARY /d {hex} /f"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_order_for_an_administrator_cannot_be_bent() {
        let v = verdict(true, 0);
        assert_eq!(order(r"Software\X\Run", "My App", &v).unwrap(), r#"add "HKLM\Software\X\Run" /v "My App" /t REG_BINARY /d 020000000000000000000000 /f"#);
        for bad in [r#"a" /f & calc ""#, r"ends\", "two\nlines"] {
            assert!(order("K", bad, &v).is_none(), "{bad}");
        }
    }
    #[test]
    fn switches_of_the_user_go_back_and_forth() {
        // A name of its own: the switches of real programs stay as they are.
        let place = Place::Note { machine: false, part: "Run", name: format!("smooth-test-{}", std::process::id()) };
        let Place::Note { part, name, .. } = &place else { unreachable!() };
        let read = || allowed(reg_bytes(HKEY_CURRENT_USER, &format!("{NOTES}\\{part}"), name).as_deref());
        assert!(read());
        assert!(set(&place, false) && !read());
        assert!(set(&place, true) && read());
        crate::util::reg_delete(HKEY_CURRENT_USER, &format!("{NOTES}\\{part}"), name);
    }
    #[test]
    fn the_list_can_be_read() {
        for e in list() {
            assert!(!e.name.is_empty() && !e.exe.is_empty(), "{e:?}");
        }
    }
}
