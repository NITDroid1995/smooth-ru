//! Pages of a PDF as pictures. Windows can draw them, but keeps a hundred megabytes for itself ever after. So another copy of us does
//! it, which is gone together with the window. A PDF from anywhere that brings it down takes nothing else along.
use crate::image::{decode, Pixels};
use std::io::{BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use windows::core::*;
use windows::Data::Pdf::*;
use windows::Storage::StorageFile;
use windows::Storage::Streams::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// What the other copy is started with, followed by the path.
pub const ARGUMENT: &str = "--pdf";
/// More than anybody scrolls through.
const MOST: u32 = 400;
/// No page gets that large. The other copy may have gone mad.
const LARGEST: u32 = 8192;

struct Helper {
    path: String,
    ask: ChildStdin,
    answer: BufReader<ChildStdout>,
    pages: u32,
    sizes: Vec<(f32, f32)>,
}
static HELPER: Mutex<Option<Helper>> = Mutex::new(None);
/// By itself, so that it can be ended while somebody still waits for an answer.
static CHILD: Mutex<Option<Child>> = Mutex::new(None);

type Io<T> = std::io::Result<T>;
fn number(r: &mut impl Read) -> Io<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn odd<T>() -> Io<T> {
    Err(std::io::ErrorKind::InvalidData.into())
}
fn start(path: &str) -> Io<Helper> {
    let mut c = Command::new(std::env::current_exe()?).arg(ARGUMENT).arg(path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    let (Some(ask), Some(answer)) = (c.stdin.take(), c.stdout.take()) else { return odd() };
    if let Some(mut old) = CHILD.lock().unwrap_or_else(|e| e.into_inner()).replace(c) {
        let _ = old.kill();
    }
    let mut answer = BufReader::with_capacity(1 << 20, answer);
    let (pages, n) = (number(&mut answer)?, number(&mut answer)?);
    if n > MOST {
        return odd();
    }
    let sizes = (0..n).map(|_| Ok((f32::from_bits(number(&mut answer)?), f32::from_bits(number(&mut answer)?)))).collect::<Io<Vec<_>>>()?;
    if sizes.iter().any(|s| !(s.0 >= 1.0 && s.1 >= 1.0 && s.0 < 1e5 && s.1 < 1e5)) {
        return odd();
    }
    Ok(Helper { path: path.into(), ask, answer, pages, sizes })
}
fn with<T>(path: &str, f: impl FnOnce(&mut Helper) -> Io<T>) -> Io<T> {
    let mut g = HELPER.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|h| h.path != path) {
        *g = None;
        *g = Some(start(path)?);
    }
    let r = f(g.as_mut().unwrap());
    if r.is_err() {
        *g = None;
    }
    r
}
/// How many pages it has, and the sizes of those to show.
pub fn pages(path: &str) -> Io<(u32, Vec<(f32, f32)>)> {
    with(path, |h| Ok((h.pages, h.sizes.clone())))
}
/// One of them, so many pixels wide.
pub fn page(path: &str, n: u32, width: u32) -> Io<Pixels> {
    with(path, |h| {
        h.ask.write_all(&n.to_le_bytes())?;
        h.ask.write_all(&width.to_le_bytes())?;
        h.ask.flush()?;
        let (w, h_) = (number(&mut h.answer)?, number(&mut h.answer)?);
        if w == 0 || h_ == 0 || w > LARGEST || h_ > LARGEST {
            return odd();
        }
        let mut bgra = vec![0; w as usize * h_ as usize * 4];
        h.answer.read_exact(&mut bgra)?;
        Ok(Pixels { w, h: h_, bgra })
    })
}
/// Nobody looks at it any more.
pub fn forget() {
    // First of all this: whoever is waiting for an answer has the other one.
    if let Some(mut c) = CHILD.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    *HELPER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The other copy: says what there is, then draws what it is asked for until nobody asks any more.
pub fn serve(path: &str) -> Io<()> {
    crate::util::keep_objects();
    let d = open(path).map_err(std::io::Error::other)?;
    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    let pages = d.PageCount().map_err(std::io::Error::other)?;
    let sizes = (0..pages.min(MOST)).map(|i| d.GetPage(i)?.Size().map(|s| (s.Width.max(1.0), s.Height.max(1.0)))).collect::<Result<Vec<_>>>().map_err(std::io::Error::other)?;
    let mut head = vec![];
    head.extend(pages.to_le_bytes());
    head.extend((sizes.len() as u32).to_le_bytes());
    for (w, h) in &sizes {
        head.extend(w.to_bits().to_le_bytes());
        head.extend(h.to_bits().to_le_bytes());
    }
    to.write_all(&head)?;
    to.flush()?;
    loop {
        // Its end is ours: whoever has started us is gone, or done.
        let Ok(n) = number(&mut from) else { return Ok(()) };
        let width = number(&mut from)?;
        match draw(&d, n, width) {
            Ok(p) => {
                to.write_all(&p.w.to_le_bytes())?;
                to.write_all(&p.h.to_le_bytes())?;
                to.write_all(&p.bgra)?;
            }
            Err(_) => to.write_all(&[0; 8])?,
        }
        to.flush()?;
    }
}
fn open(path: &str) -> Result<PdfDocument> {
    PdfDocument::LoadFromFileAsync(&StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?)?.join()
}
fn draw(d: &PdfDocument, n: u32, width: u32) -> Result<Pixels> {
    let (o, s) = (PdfPageRenderOptions::new()?, InMemoryRandomAccessStream::new()?);
    o.SetDestinationWidth(width.clamp(1, 4000))?;
    d.GetPage(n)?.RenderWithOptionsToStreamAsync(&s, &o)?.join()?;
    let size = s.Size()? as u32;
    let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
    r.LoadAsync(size)?.join()?;
    let mut b = vec![0; size as usize];
    r.ReadBytes(&mut b)?;
    decode(&b, LARGEST)
}
