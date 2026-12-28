//! Minimal HTTPS client built on WinHTTP (no extra crates).
//! Used for AutoEq lookups (on demand), GitHub Releases update checks, and opt-in anonymous telemetry.

use amplura::update::parse_https_url;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0).ok() };
    }
}

fn user_agent() -> HSTRING {
    HSTRING::from(format!("Amplura/{}", env!("CARGO_PKG_VERSION")))
}

fn request_https(
    method: PCWSTR,
    url: &str,
    headers: Option<&str>,
    body: Option<&[u8]>,
    max_bytes: usize,
    timeout_ms: i32,
) -> Option<(u32, Vec<u8>)> {
    let (host, port, path) = parse_https_url(url)?;
    let made = |h: *mut c_void| (!h.is_null()).then_some(Handle(h));
    unsafe {
        let s = made(WinHttpOpen(&user_agent(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms.max(15_000)).ok()?;
        let c = made(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?;
        let r = made(WinHttpOpenRequest(
            c.0,
            method,
            &HSTRING::from(path),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let header_buf: Option<Vec<u16>> = headers.map(|h| h.encode_utf16().collect());
        let (body_ptr, body_len) = match body {
            Some(b) if !b.is_empty() => (Some(b.as_ptr() as *const c_void), b.len() as u32),
            _ => (None, 0),
        };
        WinHttpSendRequest(r.0, header_buf.as_deref(), body_ptr, body_len, body_len, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(&mut status as *mut u32 as *mut c_void),
            &mut n,
            std::ptr::null_mut(),
        )
        .ok()?;
        let mut out = vec![];
        let mut b = vec![0u8; 1 << 16];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut n).ok()?;
            if n == 0 {
                break;
            }
            if out.len().saturating_add(n as usize) > max_bytes {
                return None;
            }
            out.extend(&b[..n as usize]);
        }
        Some((status, out))
    }
}

/// Fetches a text file from `raw.githubusercontent.com` (for AutoEq corrections).
pub fn get(path: &str) -> Option<String> {
    get_url_text(&format!("https://raw.githubusercontent.com{path}"), None, 20_000_000)
}

pub fn get_url_bytes(url: &str, accept: Option<&str>, max_bytes: usize) -> Option<Vec<u8>> {
    let hdr = accept.map(|a| format!("Accept: {a}\r\n"));
    let (status, bytes) = request_https(w!("GET"), url, hdr.as_deref(), None, max_bytes, 10_000)?;
    (status == 200).then_some(bytes)
}

pub fn get_url_text(url: &str, accept: Option<&str>, max_bytes: usize) -> Option<String> {
    get_url_bytes(url, accept, max_bytes).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn post_json(url: &str, body: &str) -> bool {
    request_https(
        w!("POST"),
        url,
        Some("Content-Type: application/json\r\n"),
        Some(body.as_bytes()),
        64 * 1024,
        8_000,
    )
    .is_some_and(|(status, _)| (200..300).contains(&status))
}
