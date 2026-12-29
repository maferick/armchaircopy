//! Pages on the internet that the user can open with a click. This program only makes the address and gives it to the
//! browser of the user. It fetches nothing from these websites itself.

use serde::{Deserialize, Serialize};

use crate::message::base;

/// Where the page of a station is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    /// Shows a page without an account. Seen on 29 December 2026, and so is QRZCQ.
    #[default]
    HamQth,
    Qrz,
    Qrzcq,
    None,
}

impl Site {
    pub const ALL: [(Site, &str); 4] = [(Site::HamQth, "HamQTH.com"), (Site::Qrz, "QRZ.com"), (Site::Qrzcq, "QRZCQ.com"), (Site::None, "No website")];

    pub fn name(self) -> &'static str {
        Site::ALL.iter().find(|(s, _)| *s == self).map_or("", |(_, n)| n)
    }

    /// The page of the station itself, also when it is on a journey.
    pub fn page_of(self, call: &str) -> Option<String> {
        let start = match self {
            Site::HamQth => "https://www.hamqth.com/",
            Site::Qrz => "https://www.qrz.com/db/",
            Site::Qrzcq => "https://www.qrzcq.com/call/",
            Site::None => return None,
        };
        let call = base(call);
        fits(call).then(|| format!("{start}{call}"))
    }
}

/// Nothing that a radio brought in can become another address than that of a call sign.
fn fits(call: &str) -> bool {
    (3..=11).contains(&call.len()) && call.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The map of PSK Reporter with everybody who heard this station in the last hour. The words are those of the link that
/// the map itself gives under "Permalink".
pub fn who_hears(me: &str) -> Option<String> {
    let right = me.split('/').count() <= 3 && me.split('/').all(|p| p.len() <= 11 && !p.is_empty() && p.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()));
    (right && me.len() >= 3).then(|| format!("https://pskreporter.info/pskmap.html#preset&callsign={me}&txrx=tx&timerange=3600"))
}

/// Gives an address to the browser of the user. Gives the reason if Windows does not do it.
pub fn open(address: &str) -> Result<(), String> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, PCWSTR, w};

    if !address.starts_with("https://") {
        return Err("this is no address of a website".into());
    }
    let text = HSTRING::from(address);
    // SAFETY: both texts end with a zero and live until the call is done. What was begun here is ended here.
    let answer = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let answer = ShellExecuteW(None, w!("open"), &text, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        if com.is_ok() {
            CoUninitialize();
        }
        answer.0 as isize
    };
    if answer > 32 { Ok(()) } else { Err(format!("Windows says {answer}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_address() {
        let page = |s: Site, call: &str| s.page_of(call);
        assert_eq!(page(Site::HamQth, "K1ABC").as_deref(), Some("https://www.hamqth.com/K1ABC"));
        assert_eq!(page(Site::Qrz, "PJ4/K1ABC").as_deref(), Some("https://www.qrz.com/db/K1ABC"));
        assert_eq!(page(Site::Qrzcq, "G4ABC/P").as_deref(), Some("https://www.qrzcq.com/call/G4ABC"));
        assert_eq!(page(Site::None, "K1ABC"), None);
        for call in ["", "..", "<...>", "K1ABC?x=1", "K1 ABC", "K1ABC#", "K1ABC%2F", "k1abc", "AVERYLONGCALLSIGN"] {
            assert_eq!(page(Site::HamQth, call), None, "{call}");
            assert_eq!(who_hears(call), None, "{call}");
        }
        assert_eq!(who_hears("PA0BWL").as_deref(), Some("https://pskreporter.info/pskmap.html#preset&callsign=PA0BWL&txrx=tx&timerange=3600"));
        assert!(who_hears("PJ4/PA0BWL").unwrap().contains("=PJ4/PA0BWL&") && who_hears("PA0BWL/").is_none() && who_hears("PA0BWL&what=all").is_none());
        // Only websites, whatever the reason.
        assert!(open("calc.exe").is_err() && open("file:///C:/").is_err() && open("http://127.0.0.1/").is_err());
    }
}
