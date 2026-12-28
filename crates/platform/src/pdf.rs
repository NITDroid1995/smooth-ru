//! Pages of a PDF as pictures. Windows can do that by itself.
use crate::image::{decode, Pixels};
use std::sync::Mutex;
use windows::core::*;
use windows::Data::Pdf::*;
use windows::Storage::StorageFile;
use windows::Storage::Streams::*;

/// The one that is being looked at, so that it is not read anew for every page.
static OPEN: Mutex<Option<(String, PdfDocument)>> = Mutex::new(None);
/// More than anybody scrolls through.
const MOST: u32 = 400;

fn with<T>(path: &str, f: impl FnOnce(&PdfDocument) -> Result<T>) -> Result<T> {
    let mut g = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|o| o.0 != path) {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        *g = Some((path.into(), PdfDocument::LoadFromFileAsync(&file)?.join()?));
    }
    f(&g.as_ref().unwrap().1)
}
/// How many pages it has, and the sizes of those to show.
pub fn pages(path: &str) -> Result<(u32, Vec<(f32, f32)>)> {
    with(path, |d| {
        let n = d.PageCount()?;
        let sizes = (0..n.min(MOST)).map(|i| d.GetPage(i)?.Size().map(|s| (s.Width.max(1.0), s.Height.max(1.0)))).collect::<Result<_>>()?;
        Ok((n, sizes))
    })
}
/// One of them, so many pixels wide.
pub fn page(path: &str, n: u32, width: u32) -> Result<Pixels> {
    let bytes = with(path, |d| {
        let (o, s) = (PdfPageRenderOptions::new()?, InMemoryRandomAccessStream::new()?);
        o.SetDestinationWidth(width)?;
        d.GetPage(n)?.RenderWithOptionsToStreamAsync(&s, &o)?.join()?;
        let size = s.Size()? as u32;
        let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
        r.LoadAsync(size)?.join()?;
        let mut b = vec![0; size as usize];
        r.ReadBytes(&mut b)?;
        Ok(b)
    })?;
    decode(&bytes, 0)
}
pub fn forget() {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
