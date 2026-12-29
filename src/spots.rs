//! Reports to PSK Reporter: which stations are heard here, for the map that everybody can look at.
//!
//! Off until the user switches it on, because it leaves the house. Only what was really heard, live, is
//! reported: never a recording and never a test. Written from the description at pskreporter.info/pskdev.html.

use std::collections::HashMap;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

use anyhow::{Context, Result};

use crate::contact::Heard;
use crate::message::{Message, Says, is_call};
use crate::mode::Mode;
use crate::time::Ms;

pub const SERVER: &str = "report.pskreporter.info:4739";
/// So long between two packets, plus a little that is different for everybody.
const BETWEEN_MS: Ms = 5 * 60_000;
/// The same station on the same band is news again after this.
const AGAIN_MS: Ms = 3_600_000;
/// The first packets explain what is in them, and then one every hour.
const EXPLAIN_FIRST: u32 = 3;
const LARGEST: usize = 1300;

/// Which fields the receiver has: call sign, locator, program, antenna.
const RECEIVER: [u8; 44] = [
    0x00, 0x03, 0x00, 0x2C, 0x99, 0x92, 0x00, 0x04, 0x00, 0x01, //
    0x80, 0x02, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x04, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x08, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x09, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x00, 0x00,
];
/// Which fields a station has: call sign, frequency, strength, distortion, mode, how it is known, locator, time.
const SENDER: [u8; 68] = [
    0x00, 0x02, 0x00, 0x44, 0x99, 0x93, 0x00, 0x08, //
    0x80, 0x01, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x05, 0x00, 0x04, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x07, 0x00, 0x01, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x0A, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x0B, 0x00, 0x01, 0x00, 0x00, 0x76, 0x8F, //
    0x80, 0x03, 0xFF, 0xFF, 0x00, 0x00, 0x76, 0x8F, //
    0x00, 0x96, 0x00, 0x04,
];

#[derive(Clone, Debug, PartialEq)]
struct Spot {
    call: String,
    hz: u32,
    snr: i8,
    mode: Mode,
    grid: String,
    at: Ms,
}

/// Who hears them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Receiver {
    pub call: String,
    pub grid: String,
    pub antenna: String,
}

pub struct Spots {
    waiting: Vec<Spot>,
    /// For a test: the first report goes out at once.
    pub quick: bool,
    /// When each station was last reported, by call sign and band.
    told: HashMap<(String, &'static str), Ms>,
    /// Kept while the program runs: the server knows this station by the port that it comes from.
    udp: Option<UdpSocket>,
    session: u32,
    packets: u32,
    explained: Option<Ms>,
    due: Option<Ms>,
    receiver: Receiver,
}

impl Default for Spots {
    fn default() -> Self {
        let session = u32::from_be_bytes(shackpatch::secure::random_bytes());
        Spots { waiting: vec![], quick: false, told: HashMap::new(), udp: None, session, packets: 0, explained: None, due: None, receiver: Receiver::default() }
    }
}

fn text(out: &mut Vec<u8>, s: &str) {
    let mut n = s.len().min(254);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    out.push(n as u8);
    out.extend(&s.as_bytes()[..n]);
}

/// A block of data: which kind, how long, and filled up to a multiple of four.
fn block(kind: u16, data: Vec<u8>) -> Vec<u8> {
    let size = (data.len() + 4).next_multiple_of(4);
    let mut out: Vec<u8> = kind.to_be_bytes().into();
    out.extend((size as u16).to_be_bytes());
    out.extend(data);
    out.resize(size, 0);
    out
}

fn packet(now: Ms, number: u32, session: u32, explain: bool, me: &Receiver, spots: &[Spot]) -> Vec<u8> {
    let mut body = vec![];
    if explain {
        body.extend(RECEIVER);
        body.extend(SENDER);
    }
    let mut r = vec![];
    for t in [&me.call, &me.grid, concat!("Armchair Copy ", env!("CARGO_PKG_VERSION")), &me.antenna] {
        text(&mut r, t);
    }
    body.extend(block(0x9992, r));
    let mut all = vec![];
    for s in spots {
        text(&mut all, &s.call);
        all.extend(s.hz.to_be_bytes());
        // The distortion is not measured, so it is 0.
        all.extend([s.snr as u8, 0]);
        text(&mut all, s.mode.family());
        // 1: read from the signal by a program.
        all.push(1);
        text(&mut all, &s.grid);
        all.extend(((s.at / 1000) as u32).to_be_bytes());
    }
    body.extend(block(0x9993, all));
    let mut out = vec![0x00, 0x0A];
    out.extend(((body.len() + 16) as u16).to_be_bytes());
    for n in [(now / 1000) as u32, number, session] {
        out.extend(n.to_be_bytes());
    }
    out.extend(body);
    out
}

impl Spots {
    /// Takes the stations of a period that say clearly who they are. A call sign that was only guessed from a
    /// number is not enough.
    pub fn heard(&mut self, period: Ms, mode: Mode, dial: u64, heard: &[Heard], me: &str) {
        let Some(band) = crate::places::band_of(dial) else { return };
        for h in heard.iter().filter(|h| !h.text.contains('<')) {
            let (from, grid) = match &h.message {
                Message::Cq { from, grid, .. } => (from, grid.clone()),
                Message::To { from, says: Says::Grid(g) | Says::RGrid(g), .. } => (from, Some(g.clone())),
                _ => continue,
            };
            let key = (from.clone(), band);
            let news = self.told.get(&key).is_none_or(|at| period - at >= AGAIN_MS);
            if !is_call(from) || from == me || !news {
                continue;
            }
            self.told.insert(key, period);
            self.waiting.push(Spot {
                call: from.clone(),
                hz: (dial + h.hz as u64) as u32,
                snr: h.snr.round().clamp(-99.0, 99.0) as i8,
                mode,
                grid: grid.unwrap_or_default(),
                at: period,
            });
        }
        self.told.retain(|_, at| period - *at < AGAIN_MS);
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.told.clear();
        self.due = None;
    }

    /// The packets that have to go out now, if any.
    fn ready(&mut self, now: Ms, me: &Receiver) -> Vec<Vec<u8>> {
        // Everybody at another moment, so that the server does not get all of them at once.
        let some = u16::from_be_bytes(shackpatch::secure::random_bytes()) as Ms;
        let due = *self.due.get_or_insert(if self.quick { now } else { now + BETWEEN_MS / 5 + some });
        if now < due || self.waiting.is_empty() {
            return vec![];
        }
        self.due = Some(now + BETWEEN_MS + some / 2);
        let mut out = vec![];
        let mut rest = std::mem::take(&mut self.waiting);
        while !rest.is_empty() {
            let explain = self.packets < EXPLAIN_FIRST || self.explained.is_none_or(|at| now - at >= AGAIN_MS) || self.receiver != *me;
            // As many as fit in one packet.
            let mut n = rest.len().min(90);
            let mut bytes = packet(now, self.packets + 1, self.session, explain, me, &rest[..n]);
            while bytes.len() > LARGEST && n > 1 {
                n -= 1;
                bytes = packet(now, self.packets + 1, self.session, explain, me, &rest[..n]);
            }
            if explain {
                (self.explained, self.receiver) = (Some(now), me.clone());
            }
            self.packets += 1;
            out.push(bytes);
            rest.drain(..n);
        }
        out
    }

    /// Sends what is due to this server. Call it often.
    pub fn send(&mut self, now: Ms, me: &Receiver, server: &str, tcp: bool) -> Result<()> {
        let all = self.ready(now, me);
        if all.is_empty() {
            return Ok(());
        }
        let to = server.to_socket_addrs().context("PSK Reporter cannot be found")?.find(|a| a.is_ipv4()).context("PSK Reporter cannot be found")?;
        if tcp {
            let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(10)).context("PSK Reporter does not answer")?;
            s.set_write_timeout(Some(Duration::from_secs(10)))?;
            return all.iter().try_for_each(|b| s.write_all(b)).context("PSK Reporter does not answer");
        }
        if self.udp.is_none() {
            self.udp = Some(UdpSocket::bind(if to.ip().is_loopback() { "127.0.0.1:0" } else { "0.0.0.0:0" })?);
        }
        for (b, s) in all.iter().flat_map(|b| self.udp.as_ref().map(|s| (b, s))) {
            s.send_to(b, to).context("the report cannot be sent")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::Decode;

    const T: Ms = 1_800_000_000_000;

    fn heard(text: &str) -> Heard {
        Heard::new(Decode { text: text.into(), dt: 0.1, hz: 1000.4, snr: -9.2 })
    }

    #[test]
    fn the_receiver_of_the_description() {
        // The example on the page: N1DQ in FN42hn with Homebrew v5.6.
        let mut r = vec![];
        ["N1DQ", "FN42hn", "Homebrew v5.6"].iter().for_each(|t| text(&mut r, t));
        let want = [
            0x99, 0x92, 0x00, 0x20, 0x04, 0x4E, 0x31, 0x44, 0x51, 0x06, 0x46, 0x4E, 0x34, 0x32, 0x68, 0x6E, 0x0D, 0x48, 0x6F, 0x6D, 0x65, 0x62, 0x72, 0x65,
            0x77, 0x20, 0x76, 0x35, 0x2E, 0x36, 0x00, 0x00,
        ];
        assert_eq!(block(0x9992, r), want);
        assert_eq!((RECEIVER[3] as usize, SENDER[3] as usize), (RECEIVER.len(), SENDER.len()));
    }

    #[test]
    fn a_pretend_receiver_gets_the_right_report() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        server.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let address = server.local_addr().unwrap().to_string();
        let mut s = Spots::default();
        let all = ["CQ K1ABC FN42", "PA0BWL G4ABC IO91", "K1ABC <PJ4/W9XYZ> -10", "W9XYZ KA1ABC R-10", "CQ PA0BWL AA00", "TNX 73 GL"].map(heard);
        s.heard(T, Mode::Ft8, 14_074_000, &all, "PA0BWL");
        // The same again is no news, but on another band it is.
        s.heard(T + 30_000, Mode::Ft8, 14_074_000, &all[..1], "PA0BWL");
        s.heard(T + 60_000, Mode::Ft4, 7_047_500, &all[..1], "PA0BWL");
        assert_eq!(s.waiting.len(), 3);
        let me = Receiver { call: "PA0BWL".into(), grid: "AA00".into(), antenna: "Wire".into() };
        assert!(s.ready(T, &me).is_empty(), "not at once");
        assert!(s.waiting.len() == 3 && s.due.unwrap() >= T + 60_000);
        s.send(T + 400_000, &me, &address, false).unwrap();
        let mut b = [0; 2000];
        let (n, _) = server.recv_from(&mut b).unwrap();
        let b = &b[..n];
        assert_eq!((&b[..2], u16::from_be_bytes([b[2], b[3]]) as usize), (&[0u8, 10][..], n));
        assert_eq!(u32::from_be_bytes(b[4..8].try_into().unwrap()) as Ms, (T + 400_000) / 1000);
        assert_eq!(b[8..12], [0, 0, 0, 1]);
        assert_eq!((&b[16..60], &b[60..128]), (&RECEIVER[..], &SENDER[..]));
        let r = 128 + u16::from_be_bytes([b[130], b[131]]) as usize;
        assert_eq!(b[r..r + 2], [0x99, 0x93]);
        // The first station: call, frequency, strength, mode, how, locator, time.
        let mut want = vec![5];
        want.extend(b"K1ABC");
        want.extend(14_075_000u32.to_be_bytes());
        want.extend([-9i8 as u8, 0, 3]);
        want.extend(b"FT8");
        want.extend([1, 4]);
        want.extend(b"FN42");
        want.extend(((T / 1000) as u32).to_be_bytes());
        assert_eq!(b[r + 4..r + 4 + want.len()], want);
        assert_eq!(n % 4, 0);
        // Nothing more for five minutes, and then the numbers go on.
        s.heard(T + 410_000, Mode::Ft8, 14_074_000, &[heard("CQ W9XYZ EN37")], "PA0BWL");
        assert!(s.ready(T + 690_000, &me).is_empty());
        assert_eq!(s.ready(T + 800_000, &me)[0][8..12], [0, 0, 0, 2]);
    }

    #[test]
    fn many_stations_go_in_several_packets() {
        let mut s = Spots::default();
        let all: Vec<Heard> = (0..200).map(|i| heard(&format!("CQ K{}A{}{} FN42", i % 10, (b'A' + (i / 10) as u8) as char, 'B'))).collect();
        s.heard(T, Mode::Ft8, 14_074_000, &all, "PA0BWL");
        let me = Receiver { call: "PA0BWL".into(), ..Receiver::default() };
        assert!(s.ready(T, &me).is_empty());
        let out = s.ready(T + 400_000, &me);
        assert!(out.len() > 3 && out.iter().all(|b| b.len() <= LARGEST), "{}", out.len());
        // From the fourth on they do not explain themselves any more.
        assert_eq!((out[2][16..20].to_vec(), out[3][16..18].to_vec()), (RECEIVER[..4].to_vec(), vec![0x99, 0x92]));
        assert!(s.waiting.is_empty());
    }
}
