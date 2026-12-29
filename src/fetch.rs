//! Fetches a file from the internet with Windows' own means. Only when the user clicks for it.

use std::path::Path;

use anyhow::{Context, Result, ensure};

/// `url` begins with https, or with http for a test on this PC.
pub fn to_file(url: &str, to: &Path) -> Result<()> {
    use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;
    use windows::core::HSTRING;
    let here = url.starts_with("http://127.0.0.1:");
    ensure!(url.starts_with("https://") || here, "the address has to begin with https://");
    let _ = std::fs::remove_file(to);
    // Windows keeps old copies. With something new behind the address it asks again. A question is new already.
    let fresh = if url.contains('?') { url.to_string() } else { format!("{url}?{}", crate::time::now()) };
    // SAFETY: both texts live through the call, and there is nobody to call back.
    unsafe { URLDownloadToFileW(None, &HSTRING::from(fresh), &HSTRING::from(to), 0, None) }.context("the file does not come")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn a_file_from_a_server_on_this_pc() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.txt", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in server.incoming().flatten() {
                let mut s = s;
                let mut asked = [0; 2000];
                let _ = s.read(&mut asked);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            }
        });
        let to = std::env::temp_dir().join(format!("armchaircopy-fetch-{}", std::process::id()));
        to_file(&url, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"hello");
        std::fs::remove_file(&to).unwrap();
        assert!(to_file("http://192.0.2.1/x", &to).is_err() && to_file("ftp://x", &to).is_err());
    }
}
