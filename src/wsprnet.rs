//! Reports to WSPRnet: which stations are heard here in WSPR, for the map and the lists that everybody can look at.
//!
//! Off until the user switches it on, because it leaves the house. Only what was really heard, live, is reported:
//! never a recording and never a test.

use std::collections::VecDeque;
use std::path::Path;

use anyhow::{Result, ensure};

use crate::contact::Heard;
use crate::message::{Message, base, is_call, is_whole_call};
use crate::mode::Mode;
use crate::time::{Ms, clock, date};

pub const SERVER: &str = "https://www.wsprnet.org/post";
/// After a failure, so long until the next try.
const LATER_MS: Ms = 60_000;
/// More than this is not kept while the internet is away.
const MOST: usize = 300;
/// The tones of WSPR lie around the frequency that is reported.
const MIDDLE_HZ: f64 = 1.5 * 12_000.0 / 8192.0;

#[derive(Default)]
pub struct Reports {
    waiting: VecDeque<String>,
    not_before: Ms,
}

/// The question that tells the server about one station. None if the message does not say who and where.
fn report(period: Ms, dial: u64, h: &Heard, me: &str, my_grid: &str) -> Option<String> {
    let Message::Beacon { from: Some(from), grid: Some(grid), dbm } = &h.message else { return None };
    if !is_call(from) || base(from) == base(me) {
        return None;
    }
    let ((y, mo, d), (hour, m, _)) = (date(period), clock(period));
    let mhz = |hz: f64| (dial as f64 + hz) / 1e6;
    Some(format!(
        "function=wspr&date={:02}{mo:02}{d:02}&time={hour:02}{m:02}&sig={:.0}&dt={:.1}&drift=0&tqrg={:.6}&tcall={}&tgrid={grid}&dbm={dbm}&version=Armchair%20Copy%20{}&rcall={}&rgrid={my_grid}&rqrg={:.6}&mode=2",
        y % 100,
        h.snr,
        h.dt,
        mhz(h.hz as f64 + MIDDLE_HZ),
        from.replace('/', "%2F"),
        env!("CARGO_PKG_VERSION"),
        me.replace('/', "%2F"),
        mhz(1500.0),
    ))
}

impl Reports {
    /// Takes the stations of a period.
    pub fn heard(&mut self, period: Ms, mode: Mode, dial: u64, heard: &[Heard], me: &str, my_grid: &str) {
        if mode != Mode::Wspr || !is_whole_call(me) || my_grid.is_empty() {
            return;
        }
        self.waiting.extend(heard.iter().filter_map(|h| report(period, dial, h, me, my_grid)));
        while self.waiting.len() > MOST {
            self.waiting.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
    }

    /// Sends what waits. `part`: where the answer can be kept for a moment.
    pub fn send(&mut self, now: Ms, server: &str, part: &Path) -> Result<()> {
        while now >= self.not_before
            && let Some(first) = self.waiting.front()
        {
            let answer = crate::fetch::to_file(&format!("{server}?{first}"), part).and_then(|()| Ok(std::fs::read_to_string(part)?));
            let _ = std::fs::remove_file(part);
            if answer.is_err() {
                self.not_before = now + LATER_MS;
            }
            let answer = answer.map_err(|_| anyhow::anyhow!("WSPRnet does not answer. The program tries again later"))?;
            self.waiting.pop_front();
            if !answer.contains("spot(s) added") {
                self.waiting.clear();
                ensure!(false, "WSPRnet did not take the reports");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::Decode;
    use std::io::{Read, Write};

    fn heard(text: &str) -> Heard {
        Heard::in_mode(Decode { text: text.into(), hz: 1497.8, snr: -21.4, dt: 0.34 }, Mode::Wspr)
    }

    #[test]
    fn only_to_a_server_on_this_pc() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/post", server.local_addr().unwrap());
        let (tx, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut s in server.incoming().flatten() {
                let mut text = [0; 2000];
                let n = s.read(&mut text).unwrap();
                let line = String::from_utf8_lossy(&text[..n]).lines().next().unwrap_or_default().to_string();
                let answer = if line.contains("W9XYZ") { "no" } else { "1 out of 1 spot(s) added" };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
                tx.send(line).unwrap();
            }
        });
        let part = std::env::temp_dir().join(format!("armchaircopy-wsprnet-{}", std::process::id()));
        let at = crate::time::parse("20261228", "1404").unwrap();
        let mut r = Reports::default();
        // One without a call sign, one without a locator, and our own.
        let all = ["K1ABC FN42 37", "<PJ4/K1ABC> FK52UD 30", "<...> FK52UD 30", "PJ4/K1ABC 30", "PA0BWL AA00 37"].map(heard);
        r.heard(at, Mode::Ft8, 14_095_600, &all, "PA0BWL", "AA00");
        r.heard(at, Mode::Wspr, 14_095_600, &all, "PA0BWL", "");
        assert!(r.waiting.is_empty());
        r.heard(at, Mode::Wspr, 14_095_600, &all, "PA0BWL", "AA00");
        r.send(0, &url, &part).unwrap();
        let got: Vec<String> = asked.try_iter().collect();
        assert_eq!(got.len(), 2, "{got:?}");
        for word in ["GET /post?function=wspr&", "date=261228&time=1404&sig=-21&dt=0.3&", "tqrg=14.097100&tcall=K1ABC&tgrid=FN42&dbm=37&", "rcall=PA0BWL&rgrid=AA00&rqrg=14.097100&mode=2"] {
            assert!(got[0].contains(word), "{word} in {}", got[0]);
        }
        assert!(got[1].contains("tcall=PJ4%2FK1ABC&tgrid=FK52UD&dbm=30"), "{}", got[1]);
        // The server does not want it, and later it is not there.
        r.heard(at, Mode::Wspr, 14_095_600, &[heard("W9XYZ EN37 37")], "PA0BWL", "AA00");
        assert!(r.send(0, &url, &part).is_err() && r.waiting.is_empty());
        r.heard(at, Mode::Wspr, 14_095_600, &all, "PA0BWL", "AA00");
        assert!(r.send(0, "http://127.0.0.1:1/post", &part).is_err() && r.waiting.len() == 2);
        assert!(r.send(1000, &url, &part).is_ok() && r.waiting.len() == 2);
        assert!(r.send(LATER_MS, &url, &part).is_ok() && r.waiting.is_empty());
    }
}
