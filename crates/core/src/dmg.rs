//! What is inside a disk image of a Mac, as far as it takes to get the typefaces of Apple out of the file Apple hands out.
//!
//! There are four layers: the image itself, in pieces that are packed with LZFSE or not at all; on it a package (`xar`), whose
//! table of contents says where everything lies; in that the `Payload`, packed with gzip; and in that the files, one after
//! the other (`cpio`). The file system in between is not read: an image is written in one go, so the package lies in one piece.
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::inflate::{decompress_to_vec_zlib_with_limit, TINFLStatus};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};

/// Nothing Apple hands out here is bigger, once unpacked.
const LARGEST: u64 = 1 << 30;
const SECTOR: u64 = 512;

fn wrong<T>() -> Result<T> {
    Err(Error::new(ErrorKind::InvalidData, "not an image with a package"))
}
fn bytes(b: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    at.checked_add(n).and_then(|end| b.get(at..end)).map_or_else(wrong, Ok)
}
fn number(b: &[u8], at: usize, n: usize) -> Result<u64> {
    Ok(bytes(b, at, n)?.iter().fold(0, |a, x| a << 8 | *x as u64))
}
fn read_at(f: &mut (impl Read + Seek), at: u64, n: u64) -> Result<Vec<u8>> {
    if n > LARGEST {
        return wrong();
    }
    f.seek(SeekFrom::Start(at))?;
    let mut v = vec![];
    f.take(n).read_to_end(&mut v)?;
    if v.len() as u64 == n {
        Ok(v)
    } else {
        wrong()
    }
}
fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut all, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        (all, bits) = (all << 6 | v as u32, bits + 6);
        if bits >= 8 {
            bits -= 8;
            out.push((all >> bits) as u8);
            all &= (1 << bits) - 1;
        }
    }
    out
}

/// The last sector says where the list of pieces is.
fn trailer(f: &mut (impl Read + Seek)) -> Result<(u64, u64)> {
    let len = f.seek(SeekFrom::End(0))?;
    let Some(at) = len.checked_sub(SECTOR) else { return wrong() };
    let t = read_at(f, at, SECTOR)?;
    let (list, n) = (number(&t, 216, 8)?, number(&t, 224, 8)?);
    if t.starts_with(b"koly") && list.checked_add(n).is_some_and(|end| end <= at) {
        Ok((list, n))
    } else {
        wrong()
    }
}
/// Whether all of it is there: a browser that is still loading has not written the end.
pub fn whole(f: &mut (impl Read + Seek)) -> bool {
    trailer(f).is_ok()
}

pub struct Package {
    image: Vec<u8>,
    /// The table of contents, in XML.
    toc: String,
    /// Where the places in it are counted from.
    heap: usize,
}
impl Package {
    pub fn open(f: &mut (impl Read + Seek)) -> Result<Package> {
        let (at, n) = trailer(f)?;
        let list = read_at(f, at, n)?;
        let list = String::from_utf8_lossy(&list);
        let mut image = vec![];
        for part in list.split("<data>").skip(1).filter_map(|d| d.split("</data>").next()).map(base64).filter(|p| p.starts_with(b"mish")) {
            unpack(f, &part, &mut image)?;
        }
        let mut from = 0;
        while let Some(i) = image[from..].windows(4).position(|w| w == b"xar!") {
            let at = from + i;
            if let Ok((toc, heap)) = contents(&image, at) {
                return Ok(Package { image, toc, heap });
            }
            from = at + 4;
        }
        wrong()
    }
    /// A file by the folders it is in and its own name.
    pub fn file(&self, path: &[&str]) -> Result<Vec<u8>> {
        let (b, packed) = self.raw(path)?;
        if packed {
            decompress_to_vec_zlib_with_limit(b, 1 << 24).or_else(|_| wrong())
        } else {
            Ok(b.into())
        }
    }
    fn raw(&self, path: &[&str]) -> Result<(&[u8], bool)> {
        let mut rest = self.toc.as_str();
        for name in path {
            let Some((_, after)) = rest.split_once(&format!("<name>{name}</name>")) else { return wrong() };
            rest = after;
        }
        let Some(data) = rest.split_once("<data>").and_then(|d| d.1.split("</data>").next()) else { return wrong() };
        let value = |tag: &str| data.split_once(&format!("<{tag}>")).and_then(|d| d.1.split('<').next()?.trim().parse::<usize>().ok()).map_or_else(wrong, Ok);
        let at = self.heap.checked_add(value("offset")?).map_or_else(wrong, Ok)?;
        Ok((bytes(&self.image, at, value("length")?)?, data.contains("gzip")))
    }
    /// The files of these names out of a `Payload`, in the order they are found. All of them, or an error.
    pub fn installs(&self, payload: &[&str], wanted: &[&str]) -> Result<Vec<(String, Vec<u8>)>> {
        let mut r = Gunzip::new(self.raw(payload)?.0)?;
        let mut out: Vec<(String, Vec<u8>)> = vec![];
        while out.len() < wanted.len() {
            let mut head = [0; 76];
            r.read_exact(&mut head)?;
            let octal = |a: usize, b: usize| std::str::from_utf8(&head[a..b]).ok().and_then(|s| u64::from_str_radix(s, 8).ok()).map_or_else(wrong, Ok);
            let (named, size) = (octal(59, 65)?, octal(65, 76)?);
            if !head.starts_with(b"070707") || named > 4096 {
                return wrong();
            }
            let mut name = vec![];
            (&mut r).take(named).read_to_end(&mut name)?;
            let name = String::from_utf8_lossy(&name).trim_end_matches('\0').to_string();
            let last = name.rsplit('/').next().unwrap_or("");
            if name == "TRAILER!!!" {
                return wrong();
            }
            if wanted.contains(&last) && !out.iter().any(|o| o.0 == last) {
                let mut b = vec![];
                (&mut r).take(size.min(1 << 26)).read_to_end(&mut b)?;
                if b.len() as u64 != size {
                    return wrong();
                }
                out.push((last.into(), b));
            } else if std::io::copy(&mut (&mut r).take(size), &mut std::io::sink())? != size {
                return wrong();
            }
        }
        Ok(out)
    }
}

/// One partition: a list of pieces, each with its kind, its size and where it is in the file.
fn unpack(f: &mut (impl Read + Seek), part: &[u8], image: &mut Vec<u8>) -> Result<()> {
    for c in part.get(204..).unwrap_or(&[]).as_chunks::<40>().0 {
        let (kind, sectors, at, n) = (number(c, 0, 4)?, number(c, 16, 8)?, number(c, 24, 8)?, number(c, 32, 8)?);
        let size = sectors.checked_mul(SECTOR).filter(|s| image.len() as u64 + s <= LARGEST).map_or_else(wrong, Ok)?;
        let end = image.len() + size as usize;
        match kind {
            0 | 2 => {}
            1 if n <= size => image.extend(read_at(f, at, n)?),
            0x8000_0007 => {
                lzfse_rust::decode_bytes(&read_at(f, at, n)?, image).or_else(|_| wrong())?;
            }
            // Notes, and the end of the list.
            0x7fff_fffe | 0xffff_ffff => continue,
            _ => return wrong(),
        }
        if image.len() > end {
            return wrong();
        }
        image.resize(end, 0);
    }
    Ok(())
}
/// The table of contents of a package that begins here, and where its files begin.
fn contents(image: &[u8], at: usize) -> Result<(String, usize)> {
    let (head, packed) = (number(image, at + 4, 2)? as usize, number(image, at + 8, 8)?);
    if packed > 1 << 24 {
        return wrong();
    }
    let toc = bytes(image, at + head, packed as usize)?;
    let toc = decompress_to_vec_zlib_with_limit(toc, 1 << 26).ok().and_then(|t| String::from_utf8(t).ok()).map_or_else(wrong, Ok)?;
    Ok((toc, at + head + packed as usize))
}

/// Unpacks a little at a time: all of the typefaces together are 300 MB, and only a few are wanted.
struct Gunzip<'a> {
    from: &'a [u8],
    state: Box<InflateState>,
    done: bool,
}
impl<'a> Gunzip<'a> {
    fn new(b: &'a [u8]) -> Result<Gunzip<'a>> {
        // Without a name or a comment, as `Payload` is written.
        if !b.starts_with(&[0x1f, 0x8b, 8, 0]) || b.len() < 10 {
            return wrong();
        }
        Ok(Gunzip { from: &b[10..], state: InflateState::new_boxed(DataFormat::Raw), done: false })
    }
}
impl Read for Gunzip<'_> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        while !self.done && !out.is_empty() {
            let r = inflate(&mut self.state, self.from, out, MZFlush::None);
            self.from = &self.from[r.bytes_consumed..];
            match r.status {
                Ok(MZStatus::StreamEnd) => self.done = true,
                Ok(_) if r.bytes_written > 0 || r.bytes_consumed > 0 => {}
                _ => return wrong(),
            }
            debug_assert_ne!(self.state.last_status(), TINFLStatus::BadParam);
            if r.bytes_written > 0 {
                return Ok(r.bytes_written);
            }
        }
        Ok(0)
    }
}

/// The words of a document in RTF, a line for each paragraph. The Russian ones of Apple are in the code page 1251.
pub fn plain(rtf: &str) -> String {
    let (mut out, mut depth, mut skip) = (String::new(), 0usize, usize::MAX);
    let mut c = rtf.chars().peekable();
    while let Some(x) = c.next() {
        let mut say = |s: char| {
            if depth < skip {
                out.push(s)
            }
        };
        match x {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth < skip {
                    skip = usize::MAX;
                }
            }
            '\r' | '\n' => {}
            '\\' => match c.next() {
                Some('\'') => {
                    let hex: String = c.by_ref().take(2).collect();
                    if let Ok(b) = u8::from_str_radix(&hex, 16) {
                        say(cyrillic(b));
                    }
                }
                Some('*') => skip = skip.min(depth),
                Some('\n' | '\r') => say('\n'),
                Some('~') => say(' '),
                Some(l) if l.is_ascii_alphabetic() => {
                    let mut word = String::from(l);
                    while let Some(l) = c.next_if(|l| l.is_ascii_alphabetic()) {
                        word.push(l);
                    }
                    let mut n = String::new();
                    while let Some(l) = c.next_if(|l| l.is_ascii_digit() || *l == '-') {
                        n.push(l);
                    }
                    c.next_if_eq(&' ');
                    match word.as_str() {
                        "par" | "line" => say('\n'),
                        "tab" => say(' '),
                        "u" => say(n.parse::<i32>().ok().and_then(|n| char::from_u32(n.rem_euclid(65536) as u32)).unwrap_or(' ')),
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "listtable" | "listoverridetable" => skip = skip.min(depth),
                        _ => {}
                    }
                }
                Some(l) => say(l),
                None => {}
            },
            x => say(x),
        }
    }
    out.trim().into()
}
fn cyrillic(b: u8) -> char {
    match b {
        0..=0x7f => b as char,
        0xc0..=0xff => char::from_u32(0x410 + b as u32 - 0xc0).unwrap_or(' '),
        0xa8 => 'Ё',
        0xb8 => 'ё',
        0xab => '«',
        0xbb => '»',
        0x93 | 0x94 => '"',
        0x91 | 0x92 => '’',
        0x96 => '–',
        0x97 => '—',
        0xb9 => '№',
        0xa9 => '©',
        0xae => '®',
        0x99 => '™',
        0x95 => '•',
        0x85 => '…',
        _ => ' ',
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};
    use std::io::Cursor;

    const INSTALLED: &[&str] = &["Fonts.pkg", "Payload"];

    /// An image like the one of Apple, with other files in it.
    pub fn sample(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cpio = vec![];
        for (name, b) in files.iter().chain(&[("TRAILER!!!", &[][..])]) {
            cpio.extend(format!("070707{:053o}{:06o}{:011o}{name}\0", 0, name.len() + 1, b.len()).bytes());
            cpio.extend(*b);
        }
        let mut payload = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0];
        payload.extend(compress_to_vec(&cpio, 6));
        let licence = compress_to_vec_zlib(br"{\rtf1 Hello}", 6);
        let toc = format!(
            "<xar><file><name>Fonts.pkg</name><file><name>Payload</name><data><length>{0}</length><offset>0</offset><size>{0}</size></data></file></file>\
             <file><name>ru.lproj</name><file><name>License.rtf</name><data><length>{1}</length><offset>{0}</offset><size>13</size><encoding style=\"application/x-gzip\"/></data></file></file></xar>",
            payload.len(),
            licence.len()
        );
        let toc = compress_to_vec_zlib(toc.as_bytes(), 6);
        // A word that only looks like the beginning of a package comes first.
        let mut disk = b"some xar! of a file system".to_vec();
        disk.resize(700, 7);
        disk.extend(b"xar!\0\x1c\0\x01");
        disk.extend((toc.len() as u64).to_be_bytes());
        disk.extend([0; 12]);
        disk.extend(toc);
        disk.extend(payload);
        disk.extend(licence);
        disk.resize(disk.len().next_multiple_of(512), 0);

        // The first two sectors packed, a gap, the rest as it is.
        let (a, b) = disk.split_at(1024);
        let mut packed = vec![];
        lzfse_rust::encode_bytes(a, &mut packed).unwrap();
        let piece = |kind: u32, sectors: usize, at: usize, n: usize| {
            let mut v = kind.to_be_bytes().to_vec();
            v.extend([0; 12]);
            [sectors, at, n].iter().for_each(|x| v.extend((*x as u64).to_be_bytes()));
            v
        };
        let mut part = b"mish".to_vec();
        part.resize(204, 0);
        part.extend(piece(0x8000_0007, 2, 0, packed.len()));
        part.extend(piece(1, b.len() / 512, packed.len(), b.len()));
        part.extend(piece(2, 3, 0, 0));
        part.extend(piece(0xffff_ffff, 0, 0, 0));
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let text: String = part
            .chunks(3)
            .flat_map(|c| {
                let n = c.iter().fold(0u32, |a, x| a << 8 | *x as u32) << (8 * (3 - c.len()));
                (0..4).map(move |i| if i > c.len() { '=' } else { ABC[(n >> (18 - 6 * i) & 63) as usize] as char })
            })
            .collect();
        let list = format!("<plist><data>\n{text}\n</data><data>AAAA</data></plist>");
        let mut out = [&packed[..], b, list.as_bytes()].concat();
        let mut end = b"koly".to_vec();
        end.resize(216, 0);
        end.extend(((packed.len() + b.len()) as u64).to_be_bytes());
        end.extend((list.len() as u64).to_be_bytes());
        end.resize(512, 0);
        out.extend(end);
        out
    }

    #[test]
    fn takes_only_what_is_wanted() {
        let big: Vec<u8> = (0..200_000u32).flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
        let img = sample(&[("./Library/Fonts", b""), ("./Library/Fonts/A.otf", b"first"), ("./Library/Fonts/Big.otf", &big), ("./Library/Fonts/C.otf", b"last")]);
        assert!(whole(&mut Cursor::new(&img)) && !whole(&mut Cursor::new(&img[..img.len() - 1])));
        let p = Package::open(&mut Cursor::new(&img)).unwrap();
        assert_eq!(p.installs(INSTALLED, &["C.otf", "A.otf"]).unwrap(), [("A.otf".to_string(), b"first".to_vec()), ("C.otf".into(), b"last".to_vec())]);
        assert_eq!(p.installs(INSTALLED, &["Big.otf"]).unwrap()[0].1, big);
        assert!(p.installs(INSTALLED, &["A.otf", "missing.otf"]).is_err());
        assert_eq!(p.file(&["ru.lproj", "License.rtf"]).unwrap(), br"{\rtf1 Hello}");
        assert!(p.file(&["de.lproj", "License.rtf"]).is_err());
    }
    /// It comes from the network, so anything may be in it.
    #[test]
    fn damaged_ones_are_refused() {
        let img = sample(&[("A.otf", b"first"), ("B.otf", &[7; 3000])]);
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut dice = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        for _ in 0..3000 {
            let mut b = img.clone();
            for _ in 0..1 + dice(4) {
                let at = dice(b.len());
                b[at] = dice(256) as u8;
            }
            if dice(8) == 0 {
                b.truncate(dice(img.len()));
            }
            if let Ok(p) = Package::open(&mut Cursor::new(&b)) {
                let _ = (p.installs(INSTALLED, &["A.otf", "B.otf"]), p.file(&["ru.lproj", "License.rtf"]));
            }
        }
        for s in ["{", "}}}", "\\", "\\'", "\\'zz", "\\u-", "\\u99999999999 ", "{\\*"] {
            plain(s);
        }
    }
    #[test]
    fn the_words_of_a_document() {
        let rtf = "{\\rtf1\\ansi{\\fonttbl{\\f0 Times;}}{\\*\\secret no}\\f0\\b \\'cb\\'e8\\'f6\\'e5\\'ed\\'e7\\'e8\\'ff \\u8212 ?\\\nApple\\par\n2}";
        assert_eq!(plain(rtf), "Лицензия —?\nApple\n2");
    }
    /// With the real file: `SMOOTH_DMG=…\SF-Pro.dmg cargo test -p smooth-core --release real -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the file of Apple"]
    fn the_real_one() {
        let mut f = std::fs::File::open(std::env::var("SMOOTH_DMG").unwrap()).unwrap();
        let p = Package::open(&mut f).unwrap();
        let wanted = ["SF-Pro-Text-Regular.otf", "SF-Pro-Text-Semibold.otf", "SF-Pro-Display-Regular.otf", "SF-Pro-Display-Semibold.otf"];
        let got = p.installs(&["SFProFontsPackage.pkg", "Payload"], &wanted).unwrap();
        assert!(got.len() == 4 && got.iter().all(|g| g.1.starts_with(b"OTTO")));
        let text = plain(&String::from_utf8_lossy(&p.file(&["ru.lproj", "License.rtf"]).unwrap()));
        println!("{} знаков\n{}", text.chars().count(), text.chars().take(3800).collect::<String>());
        assert!(text.contains("Apple"));
    }
}
