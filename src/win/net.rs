//! Loads a text from GitHub, where the AutoEq project's corrections are. Only when they're looked for.

use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0).ok() };
    }
}

pub fn get(path: &str) -> Option<String> {
    let made = |h: *mut c_void| (!h.is_null()).then_some(Handle(h));
    unsafe {
        let s = made(WinHttpOpen(w!("Amplura"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 8000, 8000, 8000, 15_000).ok()?;
        let c = made(WinHttpConnect(s.0, w!("raw.githubusercontent.com"), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let r = made(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).ok()?;
        let (mut status, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut status as *mut u32 as *mut c_void), &mut n, std::ptr::null_mut()).ok()?;
        let mut out = vec![];
        let mut b = vec![0u8; 1 << 16];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut n).ok()?;
            if n == 0 || out.len() > 20_000_000 {
                break;
            }
            out.extend(&b[..n as usize]);
        }
        (status == 200).then(|| String::from_utf8_lossy(&out).into_owned())
    }
}
