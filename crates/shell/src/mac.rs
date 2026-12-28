//! The style of a Mac: a typeface for Smooth and pointers for Windows. Nothing in the program comes from Apple. The pointers
//! are a free set drawn after theirs, the typeface is Inter. San Francisco may not be handed on, so who wants it fetches it
//! from Apple, with one button here, and is shown the terms before it is used. See `res/mac/README.md`.
use crate::jobs::{Link, Msg};
use crate::state::Sf;
use smooth_compose::painter::Shared;
use smooth_core::dmg::{plain, whole, Package};
use smooth_platform::cursors::Set;
use smooth_platform::util::{data_dir, thread};
use std::path::{Path, PathBuf};

/// Where Apple hands out its typeface, and how big that file may get.
const APPLE: &str = "https://devimages-cdn.apple.com/design/resources/download/SF-Pro.dmg";
const LARGEST: usize = 512 << 20;
const PAYLOAD: &[&str] = &["SFProFontsPackage.pkg", "Payload"];
/// The weights that are used here.
const WANTED: &[&str] = &["SF-Pro-Text-Regular.otf", "SF-Pro-Text-Semibold.otf", "SF-Pro-Display-Regular.otf", "SF-Pro-Display-Semibold.otf"];
/// The families of San Francisco: for texts and for titles.
const PAIR: (&str, &str) = ("SF Pro Text", "SF Pro Display");
const APPLES: &[(&str, &str)] = &[PAIR, ("SF Pro", "SF Pro")];

const INTER: &[u8] = include_bytes!("../res/mac/InterVariable.ttf");

macro_rules! pointers {
    ($($name:literal $file:literal),* $(,)?) => {
        const FILES: &[(&str, &str)] = &[$(($name, $file)),*];
        const BYTES: &[&[u8]] = &[$(include_bytes!(concat!("../res/mac/cursors/", $file))),*];
    };
}
pointers! {
    "Arrow" "Pointer.cur", "Help" "Help.cur", "AppStarting" "Work.ani", "Wait" "Busy.ani", "Crosshair" "Cross.cur", "IBeam" "Text.cur",
    "NWPen" "Handwriting.cur", "No" "Unavailiable.cur", "SizeNS" "Vert.cur", "SizeWE" "Horz.cur", "SizeNWSE" "Dng1.cur", "SizeNESW" "Dng2.cur",
    "SizeAll" "Move.cur", "UpArrow" "Alternate.cur", "Hand" "Link.cur", "Pin" "Pin.cur", "Person" "Person.cur",
}

fn home() -> PathBuf {
    data_dir().join("mac")
}
/// Written only when it is not there yet or was another one: it may be in use. Says whether it was written.
fn unpack(file: &Path, bytes: &[u8]) -> std::io::Result<bool> {
    if std::fs::read(file).is_ok_and(|b| b == bytes) {
        return Ok(false);
    }
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
    std::fs::write(file, bytes).map(|_| true)
}
fn with_set<T>(f: impl FnOnce(&Set) -> T) -> T {
    f(&Set { name: "macOS (Smooth RU)", dir: &home().join("cursors"), files: FILES, note: data_dir().join("cursors.txt") })
}

/// The pointers for all of Windows, until `take_off`.
pub fn put_on() -> windows::core::Result<()> {
    with_set(|s| {
        for ((_, file), bytes) in FILES.iter().zip(BYTES) {
            unpack(&s.dir.join(file), bytes)?;
        }
        s.put_on()
    })
}
/// After an update there may be better pictures. Which pointers Windows uses is not touched.
pub fn refresh() {
    let new = with_set(|s| s.note.exists() && FILES.iter().zip(BYTES).filter(|(f, b)| unpack(&s.dir.join(f.1), b).unwrap_or(false)).count() > 0);
    if new {
        let _ = smooth_platform::cursors::show();
    }
}
pub fn take_off() {
    with_set(|s| {
        s.take_off();
        let _ = std::fs::remove_dir_all(s.dir);
    });
}
/// San Francisco if it is there, or else Inter from our own file. Says how far San Francisco has come.
pub fn typeface(to: &Shared) -> Sf {
    let ours: Vec<_> = WANTED.iter().map(|f| home().join("sf").join(f)).collect();
    if to.set_installed(APPLES) || ours.iter().all(|f| f.is_file()) && to.set_files(&ours, Some(PAIR)) {
        return Sf::In;
    }
    let file = home().join("InterVariable.ttf");
    let _ = unpack(&file, INTER);
    if !to.set_files(&[file], None) {
        to.set_family("");
    }
    if licence().is_file() {
        Sf::Ready
    } else {
        Sf::No
    }
}

/// The same typeface for what Windows writes itself, until `leave_windows`.
pub fn for_windows() -> windows::core::Result<()> {
    let sf = home().join("sf");
    let (name, files) = if WANTED.iter().all(|f| sf.join(f).is_file()) {
        (PAIR.0, vec![(sf.join(WANTED[0]), "SF Pro Text Regular (OpenType)"), (sf.join(WANTED[1]), "SF Pro Text Semibold (OpenType)")])
    } else {
        let file = home().join("InterVariable.ttf");
        unpack(&file, INTER)?;
        ("Inter Variable", vec![(file, "Inter Variable (TrueType)")])
    };
    smooth_platform::fonts::put_on(name, &files, &data_dir().join("fonts.txt"))
}
pub fn leave_windows() {
    smooth_platform::fonts::take_off(&data_dir().join("fonts.txt"));
}

/// Fetched but not agreed to yet.
fn waiting() -> PathBuf {
    home().join("sf.new")
}
/// The terms of Apple, as they came with the typeface.
pub fn licence() -> PathBuf {
    waiting().join(TERMS)
}
/// From now on it is used.
pub fn agree() -> std::io::Result<()> {
    let to = home().join("sf");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::rename(waiting(), to)
}
/// Get it from Apple, or from the file somebody has got there already. Tells how much is here, 0–1, and with 1 that it waits for an answer.
pub fn fetch(link: &Link) {
    let link = link.clone();
    thread("typeface", move || {
        let told = std::cell::Cell::new(0);
        let part = |n: usize| {
            // About as big as it has been for years; it need not be exact.
            let p = (n * 100 / (210 << 20)).min(99);
            if p > told.replace(p) {
                link.send(Msg::Sf(Ok(p as f32 / 100.0)));
            }
        };
        let done = here().map_or_else(
            || {
                let b = smooth_platform::web::fetch_big(APPLE, LARGEST, part).map_err(|e| e.message())?;
                keep(&mut std::io::Cursor::new(b), &waiting()).map_err(|e| e.to_string())
            },
            |mut f| keep(&mut f, &waiting()).map_err(|e| e.to_string()),
        );
        link.send(Msg::Sf(done.map(|_| 1.0)));
    });
}
/// A file of Apple among the downloads, all of it.
fn here() -> Option<std::fs::File> {
    let all = std::fs::read_dir(smooth_platform::apps::downloads()?).ok()?;
    let ours = all.flatten().map(|f| f.path()).filter(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.starts_with("sf-pro") && name.ends_with(".dmg")
    });
    ours.filter_map(|p| std::fs::File::open(p).ok()).find_map(|mut f| whole(&mut f).then_some(f))
}
const TERMS: &str = "Лицензия Apple.txt";
fn keep(f: &mut (impl std::io::Read + std::io::Seek), to: &Path) -> std::io::Result<()> {
    let p = Package::open(f)?;
    let _ = std::fs::remove_dir_all(to);
    for (name, b) in p.installs(PAYLOAD, WANTED)? {
        unpack(&to.join(name), &b)?;
    }
    // The last one: with it everything is there.
    let terms = plain(&String::from_utf8_lossy(&p.file(&["ru.lproj", "License.rtf"])?));
    unpack(&to.join(TERMS), format!("\u{feff}{}", terms.replace('\n', "\r\n")).as_bytes()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Windows shows nothing at all for a pointer it cannot read.
    #[test]
    fn the_files_are_what_they_should_be() {
        assert_eq!(FILES.len(), BYTES.len());
        for ((_, file), b) in FILES.iter().zip(BYTES) {
            let head: &[u8] = if file.ends_with(".ani") { b"RIFF" } else { &[0, 0, 2, 0] };
            assert!(b.starts_with(head), "{file}");
        }
        // Windows goes by the size in the head of a file. If the picture is another one, the pointer is far too big.
        let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        for ((_, file), b) in FILES.iter().zip(BYTES).filter(|f| f.0 .1.ends_with(".cur")) {
            let entries = b[6..].chunks(16).take(b[4] as usize);
            let sizes: Vec<_> = entries.map(|e| (e[0] as u32, be(&b[u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize + 16..]))).collect();
            assert_eq!(sizes, [32, 48, 64, 96, 128].map(|n| (n, n)), "{file}");
        }
        assert!(INTER.starts_with(&[0, 1, 0, 0]));
    }
    /// From the server of Apple, or from a file: `cargo test -p smooth-shell from_apple -- --ignored`, with `SMOOTH_DMG=…\SF-Pro.dmg` before it.
    #[test]
    #[ignore = "fetches 210 MB from Apple"]
    fn from_apple() {
        let to = std::env::temp_dir().join(format!("smooth-sf-{}", std::process::id()));
        match std::env::var("SMOOTH_DMG") {
            Ok(f) => keep(&mut std::fs::File::open(f).unwrap(), &to).unwrap(),
            Err(_) => {
                let mut parts = 0;
                let b = smooth_platform::web::fetch_big(APPLE, LARGEST, |_| parts += 1).unwrap();
                assert!(parts > 100);
                keep(&mut std::io::Cursor::new(b), &to).unwrap();
            }
        }
        assert!(std::fs::read_to_string(to.join(TERMS)).unwrap().contains("APPLE SF PRO FONT"));
        let files: Vec<_> = WANTED.iter().map(|f| to.join(f)).collect();
        let shared = smooth_compose::Gfx::fonts().unwrap();
        assert!(shared.set_files(&files, Some(PAIR)));
        let width = |w| shared.measure("Настройки", 14.0, w, None).0;
        assert!(width(400) > 0.0 && width(400) < width(600));
        drop(shared);
        let _ = std::fs::remove_dir_all(to);
    }
}
