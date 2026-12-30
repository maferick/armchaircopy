//! Fetches one file with Windows' own means for http. So Windows checks whether it speaks with the real GitHub, and it
//! goes the way that the PC goes for a browser. It sends the name and the version of the program, and nothing else.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::Networking::WinHttp::*;
use windows::core::{HSTRING, PCWSTR, w};

use super::release::{Address, Feed};

const TIMES_SENT_ON: usize = 5;
const WAIT_MS: i32 = 15_000;

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Handle> {
        ensure!(!h.is_null(), windows::core::Error::from_thread());
        Ok(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Windows gave this handle, and it is closed only here.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Gives what is at `url` to `take`, piece by piece, and returns the code of the answer. Goes on to another address only
/// where `feed` allows it. More than `most` bytes, or longer than `limit`, is a fault.
pub fn get(feed: Feed, url: &str, most: u64, limit: Duration, mut take: impl FnMut(&[u8]) -> Result<()>) -> Result<u32> {
    let end = Instant::now() + limit;
    let name = HSTRING::from(concat!("ArmchairCopy/", env!("CARGO_PKG_VERSION")));
    let way = if feed == Feed::GitHub { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY };
    // SAFETY: the text lives through the call.
    let session = Handle::new(unsafe { WinHttpOpen(&name, way, PCWSTR::null(), PCWSTR::null(), 0) })?;
    // SAFETY: the handle is open.
    unsafe { WinHttpSetTimeouts(session.0, WAIT_MS, WAIT_MS, WAIT_MS, WAIT_MS)? };
    let mut url = url.to_string();
    for _ in 0..=TIMES_SENT_ON {
        let to = feed.allowed(&url).context("an address that is not of GitHub")?;
        // SAFETY: the handle is open, and the text lives through the call.
        let connection = Handle::new(unsafe { WinHttpConnect(session.0, &HSTRING::from(&to.host), to.port, 0) })?;
        let request = ask(&connection, &to)?;
        let code = code(&request)?;
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            url = location(&request)?;
            continue;
        }
        let (mut buffer, mut sum) = (vec![0u8; 64 * 1024], 0);
        loop {
            ensure!(Instant::now() < end, "it took too long");
            let mut n = 0;
            // SAFETY: Windows is told how large the buffer is.
            unsafe { WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut n)? };
            if n == 0 {
                return Ok(code);
            }
            sum += u64::from(n);
            ensure!(sum <= most, "that is too much");
            take(&buffer[..n as usize])?;
        }
    }
    bail!("it was sent on too often")
}

fn ask(connection: &Handle, to: &Address) -> Result<Handle> {
    let flags = if to.https { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
    let path = HSTRING::from(&to.path);
    // SAFETY: the handle is open, and the texts live through the call.
    let request = Handle::new(unsafe { WinHttpOpenRequest(connection.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags) })?;
    // SAFETY: the handle is open.
    let set = |option, value: u32| unsafe { WinHttpSetOption(Some(request.0), option, Some(&value.to_ne_bytes())) };
    // Each address is looked at here before we go there.
    set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?;
    // Without this, Windows might offer the name of the user, or keep a cookie.
    set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION)?;
    // SAFETY: the handle is open.
    unsafe {
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
    }
    Ok(request)
}

fn code(request: &Handle) -> Result<u32> {
    let (mut code, mut size) = (0u32, 4);
    let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    // SAFETY: Windows is told how large the number is.
    unsafe { WinHttpQueryHeaders(request.0, what, PCWSTR::null(), Some((&raw mut code).cast()), &mut size, std::ptr::null_mut())? };
    Ok(code)
}

fn location(request: &Handle) -> Result<String> {
    let mut text = vec![0u16; 8192];
    let mut size = size_of_val(&text[..]) as u32;
    // SAFETY: Windows is told how large the text may be.
    unsafe { WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, PCWSTR::null(), Some(text.as_mut_ptr().cast()), &mut size, std::ptr::null_mut())? };
    Ok(String::from_utf16_lossy(&text[..size as usize / 2]))
}
