//! Pretend radios on 127.0.0.1, for the real rigctld to talk to. Written from the makers' manuals. Faults can be
//! switched on while one runs. No real radio, and no serial port.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ic7300,
    Ft991a,
    Ts590sg,
    K3,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Ic7300, Kind::Ft991a, Kind::Ts590sg, Kind::K3];

    /// Its number in Hamlib.
    pub fn model(self) -> u32 {
        match self {
            Kind::Ic7300 => 3073,
            Kind::Ft991a => 1035,
            Kind::Ts590sg => 2037,
            Kind::K3 => 2029,
        }
    }
}

#[derive(Default)]
pub struct State {
    pub a: u64,
    pub b: u64,
    /// As in the manual of the radio.
    pub mode: u8,
    pub data: bool,
    pub filter: u32,
    pub split: bool,
    pub sends: bool,
    /// Hears nothing and says nothing. It keeps on doing what it did.
    pub silent: bool,
    /// Refuses to say whether it sends.
    pub refuses: bool,
    /// So many commands to receive get lost.
    pub misses_stops: u32,
    /// So many frequencies get lost.
    pub misses_tunes: u32,
    /// How often it was given another frequency, or another mode, while sending.
    pub moved_while_sending: u32,
    pub mode_while_sending: u32,
    pub began: u32,
    /// Whether it ever heard a command about its filter.
    pub filter_commands: Vec<String>,
}

impl State {
    fn tune(&mut self, b: bool, hz: u64) {
        if self.misses_tunes > 0 {
            self.misses_tunes -= 1;
            return;
        }
        self.moved_while_sending += self.sends as u32;
        *(if b { &mut self.b } else { &mut self.a }) = hz;
    }

    fn send(&mut self, on: bool) {
        if !on && self.misses_stops > 0 {
            self.misses_stops -= 1;
            return;
        }
        self.began += (on && !self.sends) as u32;
        self.sends = on;
    }
}

#[derive(Clone)]
pub struct Pretend {
    pub kind: Kind,
    pub at: SocketAddr,
    state: Arc<Mutex<State>>,
}

impl Pretend {
    pub fn start(kind: Kind) -> Pretend {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let filter = match kind {
            Kind::Ic7300 => 3,
            Kind::K3 => 280,
            _ => 1,
        };
        let mode = match kind {
            Kind::Ic7300 => 0,
            Kind::Ft991a => b'1',
            _ => b'2',
        };
        let state = State { a: 14_074_000, b: 14_074_000, mode, filter, ..State::default() };
        let p = Pretend { kind, at: door.local_addr().unwrap(), state: Arc::new(Mutex::new(state)) };
        let me = p.clone();
        std::thread::spawn(move || {
            for s in door.incoming().map_while(Result::ok) {
                let me = me.clone();
                let _ = s.set_nodelay(true);
                std::thread::spawn(move || me.serve(s));
            }
        });
        p
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Where it is, and whether it sends.
    pub fn now(&self) -> (u64, bool) {
        let st = self.state();
        (st.a, st.sends)
    }

    /// Where it is, and how often it began to send.
    pub fn begins(&self) -> (u64, u32) {
        let st = self.state();
        (st.a, st.began)
    }

    fn serve(&self, mut s: TcpStream) {
        let end = if self.kind == Kind::Ic7300 { 0xFD } else { b';' };
        let (mut line, mut some) = (vec![], [0u8; 256]);
        while let Ok(n @ 1..) = s.read(&mut some) {
            for b in &some[..n] {
                line.push(*b);
                if *b != end {
                    continue;
                }
                let ask = std::mem::take(&mut line);
                let mut st = self.state();
                if st.silent {
                    continue;
                }
                let answer = match self.kind {
                    Kind::Ic7300 => icom(&mut st, &ask),
                    kind => {
                        let text = String::from_utf8_lossy(&ask[..ask.len() - 1]).trim().to_uppercase();
                        let (word, rest) = text.split_at(text.len().min(2));
                        match kind {
                            Kind::Ft991a => yaesu(&mut st, word, rest),
                            Kind::Ts590sg => kenwood(&mut st, word, rest),
                            _ => k3(&mut st, word, rest),
                        }
                        .into_bytes()
                    }
                };
                drop(st);
                if !answer.is_empty() && s.write_all(&answer).is_err() {
                    return;
                }
            }
        }
    }
}

fn icom(st: &mut State, ask: &[u8]) -> Vec<u8> {
    const ME: u8 = 0x94;
    let [0xFE, 0xFE, ME | 0, from, c @ .., 0xFD] = ask else { return vec![] };
    let say = |c: &[u8]| [&[0xFE, 0xFE, *from, ME][..], c, &[0xFD]].concat();
    let (yes, no) = (say(&[0xFB]), say(&[0xFA]));
    match c {
        [0x19, 0x00] => say(&[0x19, 0x00, ME]),
        [0x03] => say(&[&[0x03][..], &bcd(st.a)].concat()),
        [0x05, b @ ..] if b.len() == 5 => {
            st.tune(false, unbcd(b));
            yes
        }
        [0x07, ..] => yes,
        [0x04] => say(&[0x04, st.mode, st.filter as u8]),
        [0x06, m, f @ ..] => {
            st.mode_while_sending += st.sends as u32;
            // "The default filter setting of the operating mode is automatically selected."
            (st.mode, st.data, st.filter) = (*m, false, f.first().copied().unwrap_or(2) as u32);
            yes
        }
        [0x0F] => say(&[0x0F, st.split as u8]),
        [0x0F, on @ (0 | 1)] => {
            st.split = *on == 1;
            yes
        }
        [0x1A, 0x06] => say(&[0x1A, 0x06, st.data as u8, if st.data { st.filter as u8 } else { 0 }]),
        [0x1A, 0x06, on, f @ ..] => {
            st.data = *on == 1;
            st.filter = f.first().copied().filter(|f| *f > 0).map_or(st.filter, u32::from);
            yes
        }
        [0x1C, 0x00] if st.refuses => no,
        [0x1C, 0x00] => say(&[0x1C, 0x00, st.sends as u8]),
        [0x1C, 0x00, on @ (0 | 1)] => {
            st.send(*on == 1);
            yes
        }
        [0x25, x @ (0 | 1)] => say(&[&[0x25, *x][..], &bcd(if *x == 1 { st.b } else { st.a })].concat()),
        [0x25, x @ (0 | 1), b @ ..] if b.len() == 5 => {
            st.tune(*x == 1, unbcd(b));
            yes
        }
        [0x26, 0x00] => say(&[0x26, 0x00, st.mode, st.data as u8, st.filter as u8]),
        [0x26, 0x00, m, rest @ ..] => {
            st.mode_while_sending += st.sends as u32;
            (st.mode, st.data) = (*m, rest.first() == Some(&1));
            st.filter = rest.get(1).copied().unwrap_or(2) as u32;
            yes
        }
        _ => no,
    }
}

fn bcd(hz: u64) -> [u8; 5] {
    let d = format!("{hz:010}");
    let mut b: [u8; 5] = std::array::from_fn(|i| u8::from_str_radix(&d[2 * i..2 * i + 2], 16).unwrap());
    b.reverse();
    b
}

fn unbcd(b: &[u8]) -> u64 {
    b.iter().rev().map(|x| format!("{x:02X}")).collect::<String>().parse().unwrap_or(0)
}

/// Does something, and gives no answer.
macro_rules! silently {
    ($e:expr) => {{
        $e;
        String::new()
    }};
}

fn yaesu(st: &mut State, word: &str, rest: &str) -> String {
    let hz = rest.parse::<u64>().ok().filter(|f| rest.len() == 9 && (30_000..=470_000_000).contains(f));
    match (word, rest, hz) {
        ("ID", "", _) => "ID0670;".into(),
        ("FA", "", _) => format!("FA{:09};", st.a),
        ("FB", "", _) => format!("FB{:09};", st.b),
        ("FA" | "FB", _, Some(f)) => silently!(st.tune(word == "FB", f)),
        ("MD", "0", _) => format!("MD0{};", st.mode as char),
        ("MD", _, _) if rest.len() == 2 && rest.starts_with('0') => {
            st.mode_while_sending += st.sends as u32;
            silently!(st.mode = rest.as_bytes()[1])
        }
        ("TX", "", _) if st.refuses => "?;".into(),
        ("TX", "", _) => format!("TX{};", st.sends as u8),
        ("TX", "0" | "1", _) => silently!(st.send(rest == "1")),
        ("FT", "", _) => format!("FT{};", st.split as u8),
        ("FT", "2" | "3", _) => silently!(st.split = rest == "3"),
        ("IF", "", _) => format!("IF001{:09}+000000{}00000;", st.a, st.mode as char),
        ("AI", "", _) => "AI0;".into(),
        ("AI", _, _) => String::new(),
        ("VS", "", _) => "VS0;".into(),
        ("PS", "", _) => "PS1;".into(),
        // Narrow, and the width.
        ("NA" | "SH", "0", _) => format!("{word}00;"),
        ("NA" | "SH", _, _) => silently!(st.filter_commands.push(format!("{word}{rest}"))),
        _ => "?;".into(),
    }
}

fn kenwood(st: &mut State, word: &str, rest: &str) -> String {
    let hz = rest.parse::<u64>().ok().filter(|_| rest.len() == 11);
    let bit = |b: bool| b as u8;
    match (word, rest, hz) {
        ("ID", "", _) => "ID023;".into(),
        ("FA", "", _) => format!("FA{:011};", st.a),
        ("FB", "", _) => format!("FB{:011};", st.b),
        ("FA" | "FB", _, Some(f)) => silently!(st.tune(word == "FB", f)),
        ("MD", "", _) => format!("MD{};", st.mode as char),
        ("MD", "1" | "2" | "3" | "4" | "5" | "6" | "7" | "9", _) => {
            st.mode_while_sending += st.sends as u32;
            silently!(st.mode = rest.as_bytes()[0])
        }
        ("DA", "", _) => format!("DA{};", bit(st.data)),
        ("DA", "0" | "1", _) => silently!(st.data = rest == "1"),
        // Neither gives an answer.
        ("TX", "" | "0" | "1", _) => silently!(st.send(true)),
        ("RX", "", _) => silently!(st.send(false)),
        ("FR", "", _) => "FR0;".into(),
        ("FR", "0" | "1", _) => silently!(st.split = false),
        ("FT", "", _) => format!("FT{};", bit(st.split)),
        ("FT", "0" | "1", _) => silently!(st.split = rest == "1"),
        ("IF", "", _) if st.refuses => "?;".into(),
        ("IF", "", _) => format!("IF{:011}     +0000000{:02}{}{}00{}0000;", st.a, 0, bit(st.sends), st.mode as char, bit(st.split)),
        ("AI", "", _) => "AI0;".into(),
        ("AI", _, _) => String::new(),
        ("PS", "", _) => "PS1;".into(),
        ("FV", "", _) => "FV1.04;".into(),
        // High cut and low cut.
        ("SH" | "SL", "", _) => format!("{word}03;"),
        ("SH" | "SL", _, _) => silently!(st.filter_commands.push(format!("{word}{rest}"))),
        _ => "?;".into(),
    }
}

/// From Elecraft's programmer's reference, as in the trial of the radio study.
fn k3(st: &mut State, word: &str, rest: &str) -> String {
    let hz = rest.parse::<u64>().ok().filter(|_| rest.len() == 11);
    let bit = |b: bool| b as u8;
    match (word, rest, hz) {
        ("ID", "", _) => "ID017;".into(),
        ("OM", "", _) => "OM AP--F-------;".into(),
        ("RV", "M" | "D" | "A" | "F" | "R", _) => format!("RV{rest}05.67;"),
        ("K2" | "K3" | "AI", "", _) => format!("{word}0;"),
        ("K2" | "K3" | "AI", _, _) => String::new(),
        ("PS", "", _) => "PS1;".into(),
        ("FA", "", _) => format!("FA{:011};", st.a),
        ("FB", "", _) => format!("FB{:011};", st.b),
        ("FA" | "FB", _, Some(f)) => silently!(st.tune(word == "FB", f)),
        ("MD", "", _) => format!("MD{};", st.mode as char),
        // "A K3 refuses to change mode while it sends."
        ("MD", _, _) if st.sends && !rest.starts_with('$') => {
            st.mode_while_sending += 1;
            "?;".into()
        }
        ("MD", "1" | "2" | "3" | "4" | "5" | "6" | "7" | "9", _) => silently!(st.mode = rest.as_bytes()[0]),
        ("DT", "", _) => format!("DT{};", bit(st.data)),
        ("DT", "0" | "1", _) => silently!(st.data = rest == "1"),
        ("BW", "", _) => format!("BW{:04};", st.filter),
        ("BW", _, _) if rest.len() == 4 => {
            st.filter = rest.parse().unwrap_or(0);
            silently!(st.filter_commands.push(format!("BW{rest}")))
        }
        ("TQ" | "IF", "", _) if st.refuses => "?;".into(),
        ("TQ", "", _) => format!("TQ{};", bit(st.sends)),
        ("TX", "", _) => silently!(st.send(true)),
        ("RX", "", _) => silently!(st.send(false)),
        ("FT", "", _) => format!("FT{};", bit(st.split)),
        ("FT", "0" | "1", _) => silently!(st.split = rest == "1"),
        ("FR", "", _) => "FR0;".into(),
        ("FR", _, _) => silently!(st.split = false),
        ("IF", "", _) => format!("IF{:011}     +000000 00{}{}00{}001 ;", st.a, bit(st.sends), st.mode as char, bit(st.split)),
        _ => "?;".into(),
    }
}
