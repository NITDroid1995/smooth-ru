//! The mouse pointers of Windows, and always being able to bring the old ones back.
//!
//! It goes the way of the taskbar: what was there is written to a file before anything changes, and as long as the file
//! exists there is something to give back. Pointers somebody has chosen in Windows since then are theirs and stay.
use smooth_core::store::write_atomic;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY: &str = r"Control Panel\Cursors";
/// The value without a name says what the set is called, this one whose it is: 1 for the user's own.
const SOURCE: &str = "Scheme Source";

/// A value as it is, with its kind: the ones of Windows have variables such as `%SystemRoot%` in them.
type Raw = (u32, Vec<u8>);

fn read(key: &str, name: &str) -> Option<Raw> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let how = RRF_RT_ANY | RRF_NOEXPAND;
    unsafe {
        let (mut kind, mut n) = (REG_VALUE_TYPE(0), 0u32);
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, how, None, None, Some(&mut n)).ok().ok()?;
        let mut v = vec![0u8; n as usize];
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, how, Some(&mut kind), Some(v.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        v.truncate(n as usize);
        Some((kind.0, v))
    }
}
fn write(key: &str, name: &str, value: Option<&Raw>) -> Result<()> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe {
        match value {
            Some((kind, v)) => RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, *kind, Some(v.as_ptr() as _), v.len() as u32).ok(),
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) {
                ERROR_FILE_NOT_FOUND => Ok(()),
                r => r.ok(),
            },
        }
    }
}
fn string(s: &str) -> Raw {
    (REG_SZ.0, s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect())
}
fn text(raw: &Raw) -> String {
    let wide: Vec<u16> = raw.1.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&wide)
}

/// One line for each value: its name, its kind and its bytes. No kind means that there was none.
fn line(name: &str, raw: Option<Raw>) -> String {
    let (kind, v) = raw.map_or((String::new(), vec![]), |r| (r.0.to_string(), r.1));
    format!("{name}\t{kind}\t{}\n", v.iter().map(|b| format!("{b:02x}")).collect::<String>())
}
fn parse(line: &str) -> Option<(&str, Option<Raw>)> {
    let mut part = line.split('\t');
    let (name, kind, hex) = (part.next()?, part.next()?, part.next()?);
    if kind.is_empty() {
        return Some((name, None));
    }
    let v = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()?;
    Some((name, Some((kind.parse().ok()?, v))))
}

/// A set of pointers in a folder of ours.
pub struct Set<'a> {
    pub name: &'a str,
    pub dir: &'a Path,
    /// What Windows calls a pointer, and its file.
    pub files: &'a [(&'a str, &'a str)],
    /// Where to write down what was there.
    pub note: PathBuf,
}
impl Set<'_> {
    pub fn put_on(&self) -> Result<()> {
        self.put_on_at(KEY)?;
        show()
    }
    /// Whether there was anything to give back.
    pub fn take_off(&self) -> bool {
        let was = self.take_off_at(KEY);
        if was {
            let _ = show();
        }
        was
    }

    fn put_on_at(&self, key: &str) -> Result<()> {
        // A note that is there already knows the pointers from before us.
        if !self.note.exists() {
            let names = self.files.iter().map(|f| f.0).chain(["", SOURCE]);
            let all: String = names.map(|n| line(n, read(key, n))).collect();
            write_atomic(&self.note, all.as_bytes())?;
        }
        let set = || {
            for (name, file) in self.files {
                write(key, name, Some(&string(&self.dir.join(file).to_string_lossy())))?;
            }
            write(key, "", Some(&string(self.name)))?;
            write(key, SOURCE, Some(&(REG_DWORD.0, 1u32.to_le_bytes().into())))
        };
        set().inspect_err(|_| {
            self.take_off_at(key);
        })
    }
    fn take_off_at(&self, key: &str) -> bool {
        let Ok(note) = std::fs::read_to_string(&self.note) else { return false };
        let before: Vec<_> = note.lines().filter_map(parse).collect();
        // A line that cannot be read leaves nothing, and Windows then has a pointer of its own.
        let old = |name: &str| before.iter().find(|b| b.0 == name).and_then(|b| b.1.as_ref());
        let dir = self.dir.to_string_lossy().to_lowercase();
        for (name, _) in self.files {
            if read(key, name).is_some_and(|r| text(&r).to_lowercase().starts_with(&dir)) {
                let _ = write(key, name, old(name));
            }
        }
        if read(key, "").is_some_and(|r| text(&r) == self.name) {
            let _ = write(key, "", old(""));
            let _ = write(key, SOURCE, old(SOURCE));
        }
        let _ = std::fs::remove_file(&self.note);
        true
    }
}
/// Windows reads the pointers again.
pub fn show() -> Result<()> {
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_SENDCHANGE) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[(&str, &str)] = &[("Arrow", "Pointer.cur"), ("Wait", "Busy.ani"), ("Hand", "Link.cur")];
    /// A key and a folder of its own, so the real pointers are never touched.
    struct Place(String, PathBuf);
    impl Place {
        fn new(name: &str) -> Place {
            let id = format!("smooth-cursors-{name}-{}", std::process::id());
            Place(format!(r"Software\{id}"), std::env::temp_dir().join(id))
        }
        fn set(&self) -> Set<'_> {
            Set { name: "Ours", dir: &self.1, files: FILES, note: self.1.join("cursors.txt") }
        }
        fn now(&self, name: &str) -> Option<String> {
            read(&self.0, name).map(|r| text(&r))
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            crate::util::reg_delete_tree(HKEY_CURRENT_USER, &self.0);
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }
    fn expand(s: &str) -> Raw {
        (REG_EXPAND_SZ.0, string(s).1)
    }

    #[test]
    fn everything_comes_back_as_it_was() {
        let p = Place::new("back");
        let (arrow, empty) = (expand(r"%SystemRoot%\cursors\aero_arrow.cur"), expand(""));
        write(&p.0, "Arrow", Some(&arrow)).unwrap();
        write(&p.0, "Hand", Some(&empty)).unwrap();
        write(&p.0, "", Some(&string("Windows Aero"))).unwrap();
        write(&p.0, SOURCE, Some(&(REG_DWORD.0, vec![2, 0, 0, 0]))).unwrap();
        p.set().put_on_at(&p.0).unwrap();
        assert!(p.now("Arrow").unwrap().ends_with(r"\Pointer.cur") && p.now("Wait").is_some());
        assert_eq!((p.now("").as_deref(), read(&p.0, SOURCE).unwrap().1[0]), (Some("Ours"), 1));
        // Once more, as after a crash: the note must not take ours for the old ones.
        p.set().put_on_at(&p.0).unwrap();
        assert!(p.set().take_off_at(&p.0));
        assert_eq!((read(&p.0, "Arrow"), read(&p.0, "Hand"), read(&p.0, "Wait")), (Some(arrow), Some(empty), None));
        assert_eq!((p.now("").as_deref(), read(&p.0, SOURCE).unwrap().1[0]), (Some("Windows Aero"), 2));
        assert!(!p.set().note.exists() && !p.set().take_off_at(&p.0));
    }
    #[test]
    fn what_was_chosen_since_then_stays() {
        let p = Place::new("chosen");
        write(&p.0, "Arrow", Some(&string("old.cur"))).unwrap();
        p.set().put_on_at(&p.0).unwrap();
        write(&p.0, "Arrow", Some(&string(r"C:\mine.cur"))).unwrap();
        write(&p.0, "", Some(&string("Mine"))).unwrap();
        p.set().take_off_at(&p.0);
        assert_eq!([p.now("Arrow"), p.now(""), p.now("Hand")], [Some(r"C:\mine.cur".into()), Some("Mine".into()), None]);
    }
    #[test]
    fn a_broken_note_leaves_nothing_of_ours() {
        let p = Place::new("broken");
        p.set().put_on_at(&p.0).unwrap();
        std::fs::write(p.set().note, "Arrow\t1\tzz\nnonsense\n").unwrap();
        assert!(p.set().take_off_at(&p.0));
        assert_eq!([p.now("Arrow"), p.now("Wait"), p.now("Hand"), p.now("")], [None, None, None, None]);
    }
}
