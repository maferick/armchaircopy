//! Tells other programs what happens here, and hears what they ask, in the format of the network messages of
//! WSJT-X. So GridTracker, JTAlert, Log4OM and the like work with this program as they are.
//!
//! Written from the description in WSJT-X's `Network/NetworkMessage.hpp`. Every message is one UDP packet:
//! a fixed number, the version of the format, the kind of message, the name of the program, and then the
//! fields of that kind. Numbers are big-endian, and a text is its length and then UTF-8.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::Duration;

use anyhow::{Context, Result, ensure};

use crate::log::{Entry, HEAD};
use crate::mode::Mode;
use crate::time::{Ms, from_date};

const MAGIC: u32 = 0xADBC_CBDA;
/// The newest version of the format, and the oldest that is still in use.
const SCHEMA: u32 = 3;
const OLDEST: u32 = 2;
pub const HEARTBEAT: Duration = Duration::from_secs(15);
/// "Not known" for a number, and "no change" in a request.
const NONE: u32 = u32::MAX;

/// Writes the fields of a message.
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v.into())
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn f64(&mut self, v: f64) -> &mut Self {
        self.0.extend(v.to_be_bytes());
        self
    }
    fn text(&mut self, v: &str) -> &mut Self {
        self.u32(v.len() as u32);
        self.0.extend(v.as_bytes());
        self
    }
    /// The day by the count of astronomers, the time of day, and "this is UTC".
    fn moment(&mut self, at: Ms) -> &mut Self {
        self.0.extend((at.div_euclid(DAY) + EPOCH_DAY).to_be_bytes());
        self.u32(at.rem_euclid(DAY) as u32).u8(1)
    }
}

const DAY: Ms = 86_400_000;
/// 1 January 1970 as a Julian day.
const EPOCH_DAY: i64 = 2_440_588;

/// Reads them. What is missing at the end is None: an older program sends less.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    fn bool(&mut self) -> Option<bool> {
        self.u8().map(|b| b != 0)
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_be_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }
    fn i32(&mut self) -> Option<i32> {
        self.take().map(i32::from_be_bytes)
    }
    fn f64(&mut self) -> Option<f64> {
        self.take().map(f64::from_be_bytes)
    }
    /// No text at all counts as an empty one.
    fn text(&mut self) -> Option<String> {
        let n = self.u32()?;
        if n == NONE {
            return Some(String::new());
        }
        let (text, rest) = self.0.split_at_checked(n as usize)?;
        self.0 = rest;
        Some(String::from_utf8_lossy(text).into_owned())
    }
    /// A colour. None in it: take the colour away.
    fn color(&mut self) -> Option<Option<[u8; 3]>> {
        let kind = self.u8()?;
        let [_alpha, red, green, blue, _] = [self.u16()?, self.u16()?, self.u16()?, self.u16()?, self.u16()?];
        Some((kind != 0).then_some([red, green, blue].map(|c| (c >> 8) as u8)))
    }
}

/// How things are at this moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub dial: u64,
    pub mode: Mode,
    pub dx_call: String,
    pub report: String,
    pub sending: bool,
    pub on_air: bool,
    pub decoding: bool,
    pub listen_hz: u32,
    pub send_hz: u32,
    pub call: String,
    pub grid: String,
    pub dx_grid: String,
    /// Sending went off because nobody was there.
    pub left_alone: bool,
    /// 0 for normal contacts, and otherwise the number of what goes on, such as a contest.
    pub special: u8,
    pub configuration: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub new: bool,
    pub at: Ms,
    pub snr: i32,
    pub dt: f64,
    pub hz: u32,
    pub mode: Mode,
    pub text: String,
    pub recording: bool,
}

/// What this program says.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Heartbeat,
    Status(Status),
    Decode(Line),
    Clear,
    Logged { entry: Box<Entry>, call: String, grid: String },
    Close,
    Adif { entry: Box<Entry>, call: String, grid: String },
}

/// What others ask.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// To clear the list.
    Clear,
    /// To answer the station in this message, that this program sent before.
    Reply { time_ms: u32, text: String, hz: u32 },
    Close,
    /// To hear everything once more.
    Replay,
    /// To stop sending, at once or after the message of now.
    Halt { later: bool },
    Free { text: String, send: bool },
    Location(String),
    Highlight { call: String, back: Option<[u8; 3]>, front: Option<[u8; 3]> },
    HighlightNothing,
    Configuration(String),
    Configure { mode: Option<Mode>, listen_hz: Option<u32>, call: String, grid: String, generate: bool },
}

/// The way that WSJT-X writes a mode in a decode: a sign.
fn sign(mode: Mode) -> &'static str {
    match mode {
        Mode::Ft8 => "~",
        Mode::Ft4 => "+",
        Mode::Jt65(_) => "#",
        Mode::Jt9(_) => "@",
        Mode::Jt4(_) => "$",
        Mode::Wspr => "",
    }
}

pub fn adif(entry: &Entry, call: &str, grid: &str) -> String {
    format!("\n{HEAD}{}", entry.adif(call, grid))
}

impl Out {
    pub fn bytes(&self, name: &str, schema: u32) -> Vec<u8> {
        let kind = match self {
            Out::Heartbeat => 0,
            Out::Status(_) => 1,
            Out::Decode(_) => 2,
            Out::Clear => 3,
            Out::Logged { .. } => 5,
            Out::Close => 6,
            Out::Adif { .. } => 12,
        };
        let mut w = Writer(vec![]);
        w.u32(MAGIC).u32(schema).u32(kind).text(name);
        match self {
            Out::Heartbeat => {
                w.u32(SCHEMA).text(env!("CARGO_PKG_VERSION")).text("");
            }
            Out::Status(s) => {
                let mode = s.mode.family();
                let wide = if s.mode.widths().len() > 1 { &s.mode.name()[mode.len()..] } else { "" };
                w.u64(s.dial).text(mode).text(&s.dx_call).text(&s.report).text(mode);
                w.bool(s.sending).bool(s.on_air).bool(s.decoding).u32(s.listen_hz).u32(s.send_hz);
                w.text(&s.call).text(&s.grid).text(&s.dx_grid).bool(s.left_alone).text(wide).bool(false).u8(s.special);
                w.u32(NONE).u32(NONE).text(&s.configuration).text(&s.message);
            }
            Out::Decode(l) => {
                w.bool(l.new).u32(l.at.rem_euclid(DAY) as u32).i32(l.snr).f64(l.dt).u32(l.hz);
                w.text(sign(l.mode)).text(&l.text).bool(false).bool(l.recording);
            }
            Out::Clear | Out::Close => {}
            Out::Logged { entry: e, call, grid } => {
                w.moment(e.ended).text(&e.call).text(e.grid.as_deref().unwrap_or("")).u64(e.hz).text(Mode::from_name(&e.mode).map_or(e.mode.as_str(), |m| m.family()));
                w.text(&e.sent).text(&e.received).text(&e.power).text(&e.comment).text(&e.name).moment(e.began);
                w.text(&e.operator).text(call).text(grid).text(&e.exchange_sent).text(&e.exchange_received).text(&e.propagation);
            }
            Out::Adif { entry, call, grid } => {
                w.text(&adif(entry, call, grid));
            }
        }
        w.0
    }
}

/// Reads a request to the program with this name. None if it is something else, or damaged. Also gives the
/// newest version of the format that the other one knows, if it says so.
fn read(bytes: &[u8], name: &str) -> Option<(Option<Request>, Option<u32>)> {
    let mut r = Reader(bytes);
    if r.u32()? != MAGIC || r.u32()? < OLDEST {
        return None;
    }
    let kind = r.u32()?;
    let to = r.text()?;
    if kind == 0 {
        return Some((None, r.u32()));
    }
    if to != name {
        return None;
    }
    let some = |n: Option<u32>| n.filter(|n| *n != NONE);
    let request = match kind {
        3 => Request::Clear,
        4 => {
            let (time_ms, _snr, _dt, hz, _mode) = (r.u32()?, r.i32()?, r.f64()?, r.u32()?, r.text()?);
            Request::Reply { time_ms, hz, text: r.text()? }
        }
        6 => Request::Close,
        7 => Request::Replay,
        8 => Request::Halt { later: r.bool()? },
        9 => Request::Free { text: r.text()?, send: r.bool()? },
        11 => Request::Location(r.text()?),
        13 => match r.text()? {
            all if all == "CLEARALL!" => Request::HighlightNothing,
            call => Request::Highlight { call, back: r.color()?, front: r.color()? },
        },
        14 => Request::Configuration(r.text()?),
        15 => {
            let mode = r.text()?;
            let (_tolerance, wide, _fast, _period) = (r.u32()?, r.text()?, r.bool()?, r.u32()?);
            let mode = Mode::from_name(&format!("{mode}{wide}")).or(Mode::from_name(&mode));
            Request::Configure { mode, listen_hz: some(r.u32()), call: r.text()?, grid: r.text()?, generate: r.bool()? }
        }
        _ => return None,
    };
    Some((Some(request), None))
}

/// The line to the others: one socket, and one place to send to.
pub struct Link {
    /// One for every network that it goes to.
    sockets: Vec<UdpSocket>,
    to: SocketAddr,
    pub name: String,
    schema: u32,
}

/// The first address with four numbers that a name stands for. In a test run, only this PC.
pub fn find(host: &str, port: u16, only_here: bool) -> Result<SocketAddr> {
    let to = (host.trim(), port).to_socket_addrs().ok().and_then(|mut a| a.find(SocketAddr::is_ipv4));
    let to = to.with_context(|| format!("\"{host}\" is not on the network"))?;
    ensure!(!only_here || to.ip().is_loopback(), "a test stays on this PC");
    Ok(to)
}

/// The networks of this PC, with the address that it has there.
pub fn networks() -> Vec<(String, Ipv4Addr)> {
    let v4 = |i: if_addrs::Interface| if let IpAddr::V4(ip) = i.ip() { Some((i.name, ip)) } else { None };
    let mut all: Vec<_> = if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter_map(v4).collect();
    all.sort();
    all.dedup_by(|a, b| a.0 == b.0);
    all
}

/// Whether a message to this address goes to a group.
pub fn is_group(host: &str) -> bool {
    host.trim().parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_multicast())
}

/// Messages to a group leave by the network where this PC has this address.
fn leave_by(socket: &UdpSocket, ip: Ipv4Addr) -> Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{IP_MULTICAST_IF, IPPROTO_IP, SOCKET, setsockopt};
    // SAFETY: the socket is open, and Windows wants the four bytes of the address as they are on the network.
    let done = unsafe { setsockopt(SOCKET(socket.as_raw_socket() as usize), IPPROTO_IP.0, IP_MULTICAST_IF, Some(&ip.octets())) };
    ensure!(done == 0, "Windows does not send to that network");
    Ok(())
}

/// A socket for sending to this place, and for hearing what comes back.
fn socket_for(to: SocketAddr, hops: u32, by: Option<Ipv4Addr>) -> Result<UdpSocket> {
    let on = if to.ip().is_loopback() { Ipv4Addr::LOCALHOST } else { by.unwrap_or(Ipv4Addr::UNSPECIFIED) };
    let socket = UdpSocket::bind((on, 0)).context("Windows gives no network port")?;
    if let IpAddr::V4(ip) = to.ip()
        && ip.is_multicast()
    {
        socket.set_multicast_ttl_v4(hops.clamp(1, 255))?;
        socket.set_multicast_loop_v4(true)?;
        by.map_or(Ok(()), |ip| leave_by(&socket, ip))?;
    }
    socket.set_nonblocking(true)?;
    Ok(socket)
}

impl Link {
    /// `by` are the networks for a message to a group. None: Windows chooses.
    pub fn open(host: &str, port: u16, hops: u32, by: &[Ipv4Addr], name: &str, only_here: bool) -> Result<Link> {
        let to = find(host, port, only_here)?;
        let sockets = if to.ip().is_multicast() && !by.is_empty() {
            by.iter().map(|ip| socket_for(to, hops, Some(*ip))).collect::<Result<_>>()?
        } else {
            vec![socket_for(to, hops, None)?]
        };
        Ok(Link { sockets, to, name: name.into(), schema: SCHEMA })
    }

    /// Nobody may be listening, and that is no trouble.
    pub fn say(&self, out: &Out) {
        let bytes = out.bytes(&self.name, self.schema);
        for s in &self.sockets {
            let _ = s.send_to(&bytes, self.to);
        }
    }

    /// Everything that came in since the last time. From this place only: who listens may also ask.
    pub fn asked(&mut self) -> Vec<Request> {
        let mut all = vec![];
        let mut buffer = [0u8; 2048];
        for socket in &self.sockets {
            // Not for ever, whatever somebody sends.
            for _ in 0..200 {
                let (n, from) = match socket.recv_from(&mut buffer) {
                    Ok(x) => x,
                    // Windows says so when nobody listened to the last message.
                    Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
                    Err(_) => break,
                };
                if !self.to.ip().is_multicast() && from.ip() != self.to.ip() {
                    continue;
                }
                match read(&buffer[..n], &self.name) {
                    Some((Some(r), _)) => all.push(r),
                    Some((None, Some(newest))) => self.schema = newest.clamp(OLDEST, SCHEMA),
                    _ => {}
                }
            }
        }
        all
    }
}

/// One ADIF line to a program that keeps a log, as N1MM Logger+ and others take it.
pub fn send_line(host: &str, port: u16, text: &str, only_here: bool) -> Result<()> {
    let to = find(host, port, only_here)?;
    socket_for(to, 1, None)?.send_to(text.as_bytes(), to)?;
    Ok(())
}

/// The moment of today that a time of day belongs to, seen from `near`.
pub fn time_near(time_ms: u32, near: Ms) -> Option<Ms> {
    let (y, m, d) = crate::time::date(near);
    let at = from_date(y, m, d)? + time_ms as Ms;
    Some(if at > near + DAY / 2 { at - DAY } else { at })
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Ms = 1_800_000_000_000;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn the_bytes_are_as_described() {
        // Worked out by hand from the description.
        let beat = Out::Heartbeat.bytes("WSJT-X", 2);
        let version = env!("CARGO_PKG_VERSION");
        let want = format!("adbccbda00000002000000000000000657534a542d5800000003{:08x}{}00000000", version.len(), hex(version.as_bytes()));
        assert_eq!(hex(&beat), want);
        let line = Line { new: true, at: T + 1500, snr: -9, dt: 0.5, hz: 1234, mode: Mode::Ft8, text: "CQ K1ABC FN42".into(), recording: false };
        let want = "adbccbda00000003000000020000000141\
                    01001ba6dc fffffff7 3fe0000000000000 000004d2 000000017e 0000000d4351204b3141424320464e3432 0000";
        let at = (T + 1500).rem_euclid(DAY) as u32;
        assert_eq!(hex(&Out::Decode(line).bytes("A", 3)), want.replace(' ', "").replace("001ba6dc", &format!("{at:08x}")));
        // 1 January 2000 is day 2451545, which is 0x256859.
        let mut w = Writer(vec![]);
        w.moment(from_date(2000, 1, 1).unwrap() + 1000);
        assert_eq!(hex(&w.0), "0000000000256859000003e801");
        let status = Out::Status(Status { dial: 14_074_000, ..Status::default() }).bytes("A", 3);
        // Everything with a fixed size, and the texts "FT8" twice.
        assert_eq!(status.len(), 12 + 5 + 8 + 7 + 4 + 4 + 7 + 3 + 8 + 12 + 1 + 4 + 1 + 1 + 8 + 4 + 4);
    }

    fn ask(kind: u32, to: &str, f: impl FnOnce(&mut Writer)) -> Vec<u8> {
        let mut w = Writer(vec![]);
        w.u32(MAGIC).u32(2).u32(kind).text(to);
        f(&mut w);
        w.0
    }

    #[test]
    fn a_group_on_the_network_that_was_chosen() {
        // Only on the network inside this PC, so nothing leaves it.
        assert!(is_group("224.0.0.1") && !is_group("127.0.0.1") && !is_group("example"));
        assert!(networks().iter().any(|(_, ip)| ip.is_loopback()));
        let group = Ipv4Addr::new(239, 255, 83, 19);
        let ear = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        ear.join_multicast_v4(&group, &Ipv4Addr::LOCALHOST).unwrap();
        ear.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let to = SocketAddr::from((group, ear.local_addr().unwrap().port()));
        let link = Link { sockets: vec![socket_for(to, 1, Some(Ipv4Addr::LOCALHOST)).unwrap()], to, name: "Me".into(), schema: SCHEMA };
        link.say(&Out::Heartbeat);
        let mut b = [0; 200];
        let (n, from) = ear.recv_from(&mut b).unwrap();
        assert!(n > 20 && from.ip().is_loopback());
    }

    #[test]
    fn requests_are_understood_and_nonsense_is_not() {
        let get = |b: &[u8]| read(b, "Me").and_then(|(r, _)| r);
        let reply = ask(4, "Me", |w| {
            w.u32(3_600_000).i32(-9).f64(0.1).u32(900).text("~").text("CQ K1ABC FN42").bool(false).u8(0);
        });
        assert_eq!(get(&reply), Some(Request::Reply { time_ms: 3_600_000, text: "CQ K1ABC FN42".into(), hz: 900 }));
        assert_eq!(get(&ask(8, "Me", |w| _ = w.bool(true))), Some(Request::Halt { later: true }));
        assert_eq!(get(&ask(8, "Somebody else", |w| _ = w.bool(true))), None);
        let color = |w: &mut Writer, c: Option<[u8; 3]>| {
            let [r, g, b] = c.unwrap_or_default().map(|c| c as u32 * 257);
            w.u8(c.is_some().into()).0.extend([0xFFFF, r, g, b, 0].iter().flat_map(|v| (*v as u16).to_be_bytes()));
        };
        let paint = ask(13, "Me", |w| {
            w.text("K1ABC");
            color(w, Some([255, 0, 16]));
            color(w, None);
            w.bool(true);
        });
        assert_eq!(get(&paint), Some(Request::Highlight { call: "K1ABC".into(), back: Some([255, 0, 16]), front: None }));
        let configure = ask(15, "Me", |w| {
            w.text("FT4").u32(NONE).text("").bool(false).u32(NONE).u32(NONE).text("K1ABC").text("").bool(true);
        });
        let want = Request::Configure { mode: Some(Mode::Ft4), listen_hz: None, call: "K1ABC".into(), grid: String::new(), generate: true };
        assert_eq!(get(&configure), Some(want));
        assert_eq!(read(&ask(0, "x", |w| _ = w.u32(3)), "Me"), Some((None, Some(3))));
        // Every possible way to cut it off, and a text that says it is longer than the packet.
        for all in [&reply, &paint, &configure] {
            for n in 0..all.len() - 2 {
                assert_eq!(get(&all[..n]).filter(|r| !matches!(r, Request::Highlight { .. })), None, "{n}");
            }
        }
        assert_eq!(get(&ask(9, "Me", |w| _ = w.u32(0x7FFF_FFFF))), None);
        assert_eq!(get(b"hello"), None);
    }

    #[test]
    fn both_ways_over_the_network_of_this_pc() {
        let other = UdpSocket::bind("127.0.0.1:0").unwrap();
        other.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut link = Link::open("127.0.0.1", other.local_addr().unwrap().port(), 1, &[], "Me", true).unwrap();
        link.say(&Out::Heartbeat);
        let mut b = [0; 500];
        let (n, from) = other.recv_from(&mut b).unwrap();
        assert_eq!(b[..n], Out::Heartbeat.bytes("Me", 3));
        // It is older than this program, and asks something.
        other.send_to(&ask(0, "Other", |w| _ = w.u32(2)), from).unwrap();
        other.send_to(&ask(7, "Me", |_| ()), from).unwrap();
        let mut got = vec![];
        for _ in 0..200 {
            got.extend(link.asked());
            std::thread::sleep(Duration::from_millis(5));
            if !got.is_empty() {
                break;
            }
        }
        assert_eq!((got, link.schema), (vec![Request::Replay], 2));
        assert!(Link::open("192.0.2.1", 2237, 1, &[], "Me", true).is_err(), "a test may not leave this PC");
    }

    #[test]
    fn a_time_of_day_is_the_nearest_one() {
        let midnight = from_date(2026, 12, 28).unwrap();
        assert_eq!(time_near(86_385_000, midnight + 5_000), Some(midnight - 15_000));
        assert_eq!(time_near(15_000, midnight + 40_000), Some(midnight + 15_000));
    }
}
