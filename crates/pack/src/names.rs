//! Names of files that come from somebody else: they can be in any alphabet, and mean harm.
use std::path::Path;
use windows::Win32::Globalization::{GetOEMCP, MultiByteToWideChar, NormalizationC, NormalizeString, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};

/// `/` between the folders and none at the end, and every letter in one piece: a Mac writes `й` as `и` and a sign above it.
pub fn tidy(path: &str) -> String {
    let s = path.replace('\\', "/");
    let s = s.trim_end_matches('/');
    if s.is_ascii() {
        return s.into();
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut b = vec![0u16; w.len() * 2 + 16];
    let n = unsafe { NormalizeString(NormalizationC, &w, Some(&mut b)) };
    if n > 0 {
        String::from_utf16_lossy(&b[..n as usize])
    } else {
        s.into()
    }
}

/// Folders and name of an entry as they may be on this computer, below the folder everything goes to. `None` for one that has no name left.
pub fn safe(path: &str) -> Option<Vec<String>> {
    // `..` goes away instead of up; so do disks and the root.
    let v: Vec<String> = path.split(['/', '\\']).filter(|p| !p.is_empty() && !p.chars().all(|c| c == '.' || c == ' ')).map(part).collect();
    let v = if v.first().is_some_and(|p| p.len() == 2 && p.ends_with('_') && path.as_bytes().get(1) == Some(&b':')) { v[1..].to_vec() } else { v };
    (!v.is_empty()).then_some(v)
}
fn part(p: &str) -> String {
    // A colon would write into a hidden stream of another file.
    let mut s: String = p.chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control() { '_' } else { c }).collect();
    // Windows drops these at the end without a word, and then it is another file.
    while s.ends_with(['.', ' ']) {
        s.pop();
        s.push('_');
        if !s[..s.len() - 1].ends_with(['.', ' ']) {
            break;
        }
        s.pop();
    }
    // `con.txt` is the console.
    let stem = s.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4 && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c));
    if device {
        s.insert(0, '_');
    }
    // 255 is all a name can have. The ending says what it is, so it stays.
    if s.encode_utf16().count() > 240 {
        let end = s.rfind('.').filter(|i| s.len() - i < 20).map_or(String::new(), |i| s[i..].to_string());
        let mut short: String = s.chars().take(200).collect();
        while short.encode_utf16().count() > 220 {
            short.pop();
        }
        s = short + &end;
    }
    s
}

/// The name of an archive without what says that it is one: `a.tar.gz` → `a`, `film.part1.rar` → `film`.
pub fn stem(at: &Path) -> String {
    let name = at.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let low = name.to_lowercase();
    let cut = |n: usize| name[..name.len() - n].to_string();
    if let Some(i) = low.rfind(".part").filter(|i| low.ends_with(".rar") && low[i + 5..low.len() - 4].bytes().all(|b| b.is_ascii_digit())) {
        return name[..i].to_string();
    }
    for two in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz4", ".tar.lzma", ".tar.z"] {
        if low.ends_with(two) && low.len() == name.len() {
            return cut(two.len());
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name + "_",
    }
}

fn decode(b: &[u8], page: u32) -> String {
    let mut w = vec![0u16; b.len() + 1];
    let n = unsafe { MultiByteToWideChar(page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w)) };
    String::from_utf16_lossy(&w[..n.max(0) as usize])
}
/// How much something looks like what a person would call a file.
fn sense(s: &str) -> i32 {
    #[derive(PartialEq, Clone, Copy)]
    enum Is {
        Latin,
        Cyrillic,
        Other,
    }
    let kind = |c: char| match c {
        _ if !c.is_alphabetic() => Is::Other,
        '\u{400}'..='\u{52f}' => Is::Cyrillic,
        _ => Is::Latin,
    };
    let (mut score, mut before) = (0, ' ');
    for c in s.chars() {
        score += match c {
            _ if c.is_ascii() => 0,
            // Lines and boxes, signs nobody types.
            '\u{2190}'..='\u{27bf}' | '\u{80}'..='\u{bf}' | '\u{fffd}' => -6,
            _ if !c.is_alphabetic() => -3,
            // Letters nobody uses in Russian: a sign of the wrong page.
            '\u{402}'..='\u{40f}' | '\u{452}'..='\u{45f}' | '\u{490}'..='\u{52f}' => -2,
            _ if c.is_lowercase() => 3,
            _ => 1,
        };
        if kind(c) != Is::Other && kind(before) != Is::Other {
            // One word, two alphabets; or a capital in the middle of a small word.
            score -= if kind(c) != kind(before) { 6 } else { 0 };
            score -= if !c.is_ascii() && c.is_uppercase() && before.is_lowercase() { 4 } else { 0 };
        }
        before = c;
    }
    score
}
/// The page the names of an archive are written on, where nobody says so. ZIP and RAR files from Russia are full of them. One for all of
/// them: a folder must not be called one thing in one line and another in the next.
pub fn page<'a>(all: impl Iterator<Item = &'a [u8]>) -> u32 {
    let mut b = vec![];
    for n in all.filter(|n| std::str::from_utf8(n).is_err()) {
        b.extend(n);
        b.push(b'/');
        if b.len() > 1 << 16 {
            break;
        }
    }
    // What this Windows would take it for comes first, and wins when nothing speaks against it.
    let own = unsafe { GetOEMCP() };
    let (mut best, mut most) = (own, sense(&decode(&b, own)));
    for p in [866, 1251, 850, 1252] {
        let n = sense(&decode(&b, p));
        // One letter more or less says nothing.
        if n > most + 2 {
            (best, most) = (p, n);
        }
    }
    best
}
pub fn read(b: &[u8], page: u32) -> String {
    std::str::from_utf8(b).map_or_else(|_| decode(b, page), String::from)
}
/// Whether one reading of names makes a lot more sense than another.
pub fn better(a: &str, b: &str) -> bool {
    sense(a) > sense(b) + 6
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(p: &str) -> String {
        safe(p).map_or("–".into(), |v| v.join("|"))
    }
    #[test]
    fn nothing_gets_out_of_its_folder() {
        assert_eq!(at("a/b.txt"), "a|b.txt");
        for (p, is) in [
            ("../../Windows/System32/evil.dll", "Windows|System32|evil.dll"),
            (r"..\..\evil.exe", "evil.exe"),
            ("/etc/passwd", "etc|passwd"),
            (r"C:\Users\me\startup.bat", "Users|me|startup.bat"),
            ("C:evil.txt", "C_evil.txt"),
            (r"\\server\share\x", "server|share|x"),
            ("a/./b/.. /c", "a|b|c"),
            ("notes.txt:hidden.exe", "notes.txt_hidden.exe"),
        ] {
            assert_eq!(at(p), is, "{p}");
        }
        for p in ["", "/", "..", "../..", " . ", "./"] {
            assert_eq!(at(p), "–", "{p:?}");
        }
    }
    #[test]
    fn letters_in_one_piece() {
        assert_eq!(tidy("и\u{306}е\u{308}ж/a\\b/"), "йёж/a/b");
        assert_eq!(tidy("plain/"), "plain");
    }
    #[test]
    fn names_windows_would_change() {
        for (p, is) in [
            ("con", "_con"),
            ("NUL.txt", "_NUL.txt"),
            ("com1.log", "_com1.log"),
            ("com10.log", "com10.log"),
            ("console.log", "console.log"),
            ("end.", "end_"),
            ("end...", "end_"),
            ("end ", "end_"),
            ("what? \"this\" <is>|*", "what_ _this_ _is___"),
            ("a\u{7}b", "a_b"),
        ] {
            assert_eq!(at(p), is, "{p}");
        }
        let long = at(&("ы".repeat(400) + ".pdf"));
        assert!(long.ends_with(".pdf") && long.encode_utf16().count() < 250);
    }
    #[test]
    fn what_the_folder_is_called() {
        for (p, is) in [("a.zip", "a"), ("Отчёт 2.7.zip", "Отчёт 2.7"), ("src.tar.gz", "src"), ("Film.PART1.rar", "Film"), ("x.partial.rar", "x.partial"), ("noending", "noending_"), (".zip", ".zip_")]
        {
            assert_eq!(stem(Path::new(p)), is, "{p}");
        }
    }
    #[test]
    fn russian_names_without_an_alphabet() {
        let guess = |b: &[u8]| read(b, page([b].into_iter()));
        // «Новая папка/отчёт за май.txt» as Explorer and as other programs write it.
        let dos = [0x8d, 0xae, 0xa2, 0xa0, 0xef, 0x20, 0xaf, 0xa0, 0xaf, 0xaa, 0xa0, 0x2f, 0xae, 0xe2, 0xe7, 0xf1, 0xe2, 0x20, 0xa7, 0xa0, 0x20, 0xac, 0xa0, 0xa9, 0x2e, 0x74, 0x78, 0x74];
        assert_eq!(guess(&dos), "Новая папка/отчёт за май.txt");
        let win = [0xcd, 0xee, 0xe2, 0xe0, 0xff, 0x20, 0xef, 0xe0, 0xef, 0xea, 0xe0, 0x2f, 0xee, 0xf2, 0xf7, 0xb8, 0xf2, 0x2e, 0x74, 0x78, 0x74];
        assert_eq!(guess(&win), "Новая папка/отчёт.txt");
        assert_eq!(guess("уже нормально.txt".as_bytes()), "уже нормально.txt");
        // A short one alone says little, but it is not alone.
        let all: [&[u8]; 2] = [&[0x82, 0x2f], &dos];
        assert_eq!(read(all[0], page(all.into_iter())), "В/");
        // Übung.doc from a German DOS.
        assert_eq!(guess(&[0x9a, 0x62, 0x75, 0x6e, 0x67, 0x2e, 0x64, 0x6f, 0x63]), "Übung.doc");
    }
}
