//! Fetching documents, and new versions of the program.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
/// The server has answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Not more than about `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let mut out = vec![];
    go_on(url, limit, &mut out, so_far).map(|_| out)
}
/// The same for something big: where a connection breaks off, the next one goes on, as long as there is any progress.
pub fn fetch_big(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let mut out = vec![];
    let mut in_vain = 0;
    loop {
        let before = out.len();
        let Err(e) = go_on(url, limit, &mut out, &mut so_far) else { return Ok(out) };
        in_vain = if out.len() > before { 0 } else { in_vain + 1 };
        if in_vain == 5 || missing(&e) || e.code() == E_INVALIDARG {
            return Err(e);
        }
        std::thread::sleep(std::time::Duration::from_secs(in_vain));
    }
}
/// Where a page leads to in the end, and how long what is there says it is. Nothing of it is fetched.
pub fn landing(url: &str) -> Result<(String, Option<u64>)> {
    let a = Asked::new(w!("HEAD"), url, 0)?;
    if a.code != 200 {
        return Err(Error::new(status(a.code), format!("HTTP {}", a.code)));
    }
    let mut to = [0u16; 4096];
    let mut n = size_of_val(&to) as u32;
    unsafe { WinHttpQueryOption(a.request.0, WINHTTP_OPTION_URL, Some(to.as_mut_ptr() as _), &mut n)? };
    let to = String::from_utf16_lossy(&to[..n as usize / 2]);
    Ok((to.trim_end_matches('\0').into(), a.length()))
}

/// A request that has been answered. The handles are closed in this order.
struct Asked {
    request: Handle,
    _connection: Handle,
    _session: Handle,
    code: u32,
}
impl Asked {
    /// `from`: how many bytes are there already.
    fn new(verb: PCWSTR, url: &str, from: usize) -> Result<Asked> {
        unsafe {
            let wide: Vec<u16> = url.encode_utf16().collect();
            // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
            if wide.is_empty() {
                return Err(E_INVALIDARG.into());
            }
            let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
            WinHttpCrackUrl(&wide, 0, &mut u)?;
            // Nothing the shell fetches has a reason to travel unencrypted.
            if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
                return Err(E_INVALIDARG.into());
            }
            let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
            // SAFETY: the host pointer lies inside wide, which outlives this block.
            let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
            let path = HSTRING::from_wide(&request_path(&wide[after..]));
            let agent = HSTRING::from(concat!("SmoothRU/", env!("CARGO_PKG_VERSION")));
            let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
            WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
            // No compression: with it, reading fails on some machines, and the documents are small.
            let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
            let r = Handle::new(WinHttpOpenRequest(c.0, verb, &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
            if from > 0 {
                let range: Vec<u16> = format!("Range: bytes={from}-").encode_utf16().collect();
                WinHttpAddRequestHeaders(r.0, &range, WINHTTP_ADDREQ_FLAG_ADD)?;
            }
            WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
            let (mut code, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
            Ok(Asked { request: r, _connection: c, _session: s, code })
        }
    }
    /// How long what comes should be, if that is told.
    fn length(&self) -> Option<u64> {
        let (mut size, mut n) = ([0u16; 24], 48u32);
        unsafe { WinHttpQueryHeaders(self.request.0, WINHTTP_QUERY_CONTENT_LENGTH, None, Some(size.as_mut_ptr() as _), &mut n, std::ptr::null_mut()) }.ok()?;
        String::from_utf16_lossy(&size[..n as usize / 2]).parse().ok()
    }
}

/// Fetches what comes after the bytes that are there.
fn go_on(url: &str, limit: usize, out: &mut Vec<u8>, mut so_far: impl FnMut(usize)) -> Result<()> {
    let a = Asked::new(w!("GET"), url, out.len())?;
    let (r, code) = (&a.request, a.code);
    unsafe {
        // Without a word about the part it is all of it, from the beginning.
        if code == 200 {
            out.clear();
        } else if code != 206 || out.is_empty() {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        // How long it should be. Some connections end early without a word.
        let size = a.length().map(|s| s as usize + out.len());
        let mut b = [0u8; 65536];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > limit {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        if size.is_some_and(|s| out.len() < s.min(limit)) {
            return Err(Error::new(HRESULT::from_win32(ERROR_WINHTTP_CONNECTION_ERROR), "the connection ended early"));
        }
        Ok(())
    }
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
    }
    #[test]
    #[ignore = "asks a server"]
    fn finds_where_a_page_leads() {
        let (to, _) = landing("https://github.com/by-sonic/smooth-ru/releases/latest").unwrap();
        assert!(to.starts_with("https://github.com/by-sonic/smooth-ru/releases/tag/v"), "{to}");
        assert!(missing(&landing("https://github.com/by-sonic/smooth-ru/no-such-page").unwrap_err()));
    }
    #[test]
    #[ignore = "asks a server"]
    fn goes_on_where_it_broke_off() {
        let url = "https://raw.githubusercontent.com/by-sonic/smooth-ru/russian/LICENSE";
        let whole = fetch(url, LIMIT, |_| {}).unwrap();
        let mut out = whole[..20_000].to_vec();
        go_on(url, LIMIT, &mut out, |_| {}).unwrap();
        assert!(whole.len() > 30_000 && out == whole);
    }
}
