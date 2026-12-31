//! Is the clock of this PC right? FT8 only works if it is, and nothing on the screen shows it otherwise:
//! the sound is there, and no message ever appears.
//!
//! Three things can tell. A time server on the internet says it exactly. Without internet, the stations on
//! the band do: if all of them seem to be a second late, this PC is a second fast. And when nothing is
//! decoded at all, the sound is searched for messages at other times than they should be.

use std::collections::HashMap;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::decoder::{Ask, Decoder};
use crate::message::Message;
use crate::recorder::Recorder;
use crate::time::Ms;

/// Windows itself asks this one by default, so nobody learns anything new from the question.
pub const TIME_SERVER: &str = "time.windows.com:123";
/// More than this deserves a warning. Decoding still works up to about two seconds, but another station
/// may do worse.
const TOO_FAR_S: f32 = 0.7;
const LISTEN_MS: Ms = 4 * 60_000;
const STATIONS: usize = 4;
/// What a normal station seems to be late by, because of its own and our sound cards.
const USUAL_S: f32 = 0.15;
/// How long an answer of the time server counts.
const FRESH_MS: Ms = 2 * 3_600_000;

/// How far this PC is ahead of the real time, and who says so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// Nothing to go by yet.
    Unknown,
    Good,
    /// Seconds that the clock is fast. Negative: slow.
    Off(f32),
}

#[derive(Default)]
pub struct ClockCheck {
    /// When the time server was asked, and what it said.
    server: Option<(Ms, f32)>,
    /// How late each station seemed, and when.
    stations: HashMap<String, (Ms, f32)>,
    /// What the search found.
    searched: Option<f32>,
}

impl ClockCheck {
    pub fn server_says(&mut self, now: Ms, fast: f32) {
        self.server = Some((now, fast));
    }

    /// On the screen of a remote, the station tells what it knows about its own clock.
    pub fn station_says(&mut self, fast: Option<f32>) {
        *self = ClockCheck { searched: fast, ..ClockCheck::default() };
    }

    /// The messages of a period, by text and lateness.
    pub fn heard<'a>(&mut self, period: Ms, messages: impl Iterator<Item = (&'a Message, f32)>) {
        for (m, dt) in messages {
            self.searched = None;
            if let Some(from) = m.from() {
                self.stations.insert(from.into(), (period, dt));
            }
        }
        self.stations.retain(|_, (at, _)| period - *at < LISTEN_MS);
    }

    pub fn search_says(&mut self, fast: Option<f32>) {
        self.searched = fast;
    }

    /// Forgets everything, because somebody may have set the clock.
    pub fn clear(&mut self) {
        *self = ClockCheck::default();
    }

    fn by_the_stations(&self) -> Option<f32> {
        let mut all: Vec<f32> = self.stations.values().map(|(_, dt)| *dt).collect();
        all.sort_by(f32::total_cmp);
        (all.len() >= STATIONS).then(|| all[all.len() / 2] - USUAL_S)
    }

    /// How many seconds this PC is fast, as far as anybody can say. Negative: slow.
    pub fn fast(&self, now: Ms) -> Option<f32> {
        let server = self.server.filter(|(at, _)| (0..FRESH_MS).contains(&(now - at))).map(|(_, fast)| fast);
        server.or(self.searched).or_else(|| self.by_the_stations())
    }

    pub fn verdict(&self, now: Ms) -> Verdict {
        match self.fast(now) {
            None => Verdict::Unknown,
            Some(fast) if fast.abs() < TOO_FAR_S => Verdict::Good,
            Some(fast) => Verdict::Off(fast),
        }
    }
}

impl Verdict {
    /// For the bar across the window: what is wrong, and what to do.
    pub fn warning(&self) -> Option<[String; 2]> {
        let Verdict::Off(fast) = self else { return None };
        let much = if fast.abs() < 10.0 { format!("{:.1} seconds", fast.abs()) } else { "much".into() };
        let way = if *fast > 0.0 { "fast" } else { "slow" };
        let what = if fast.abs() < 2.0 { "Others may not hear you well." } else { "Nothing can be decoded like this." };
        Some([
            format!("The clock of this PC is {much} too {way}. {what}"),
            "These modes need a clock that is right within a second. In Windows, open Settings, Time & language, Date & time, and click \"Sync now\".".into(),
        ])
    }
}

/// Decodes the last periods as if the clock were wrong. Gives how much it is fast, at most half a period to
/// either side: nobody can tell more than that from the sound.
pub fn search(recorder: &Recorder, decoder: &mut dyn Decoder, ask: &Ask) -> Option<f32> {
    let period = ask.mode.period_ms();
    let half = period as f32 / 2000.0;
    // The start of a period, with room for the four steps and a whole period behind it.
    let from = ask.mode.period_of(recorder.end()? - period * 7 / 4);
    let mut found: Vec<f32> = vec![];
    // The decoder looks two seconds around where it should be, so four steps cover a period.
    for step in 0..4 {
        let shift = step * period / 4;
        let sound = recorder.cut(from + shift, ask.mode.samples());
        for d in decoder.decode(&sound.samples, ask) {
            let late = shift as f32 / 1000.0 + d.dt;
            found.push(if late > half { late - 2.0 * half } else { late });
        }
    }
    found.sort_by(f32::total_cmp);
    let middle = *found.get(found.len() / 2)?;
    // One message can be a mistake. Two that agree are not.
    let agree = found.iter().filter(|f| (*f - middle).abs() < 1.0).count();
    (agree >= 2).then_some(middle - USUAL_S)
}

/// Asks a time server how much this PC is fast, in seconds.
pub fn ask_server(server: &str) -> Result<f32> {
    let to = server.to_socket_addrs()?.find(|a| a.is_ipv4()).context("no such time server")?;
    let socket = UdpSocket::bind(if to.ip().is_loopback() { "127.0.0.1:0" } else { "0.0.0.0:0" })?;
    socket.connect(to)?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut ask = [0u8; 48];
    // Version 4, from a client. The only other thing in it is a number to know the answer by, where the
    // time of this PC could be: the server does not need that.
    ask[0] = 0x23;
    let number = shackpatch::secure::random_bytes::<8>();
    ask[40..].copy_from_slice(&number);
    let (sent, clock) = (Instant::now(), std::time::SystemTime::now());
    socket.send(&ask)?;
    let mut answer = [0u8; 48];
    let n = socket.recv(&mut answer)?;
    let took = sent.elapsed();
    // From a server, that knows the time itself, to this question.
    if n < 48 || answer[0] & 7 != 4 || answer[0] >> 6 == 3 || !(1..16).contains(&answer[1]) || answer[24..32] != number {
        bail!("the time server gave no usable answer");
    }
    let seconds = |b: &[u8]| {
        let part = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        // Seconds since 1900. In 2036 they start again at 0.
        let whole = part(0) as u64 + if part(0) < 1 << 31 { 1 << 32 } else { 0 };
        whole as f64 - 2_208_988_800.0 + part(4) as f64 / 4_294_967_296.0
    };
    let theirs = (seconds(&answer[32..40]) + seconds(&answer[40..48])) / 2.0;
    let ours = clock.duration_since(std::time::UNIX_EPOCH)?.as_secs_f64() + took.as_secs_f64() / 2.0;
    Ok((ours - theirs) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::{Ft8Lib, RATE};
    use crate::mode::Mode;
    use crate::tones::sound_of;

    const T: Ms = 1_800_000_000_000;

    #[test]
    fn stations_together_tell_the_time() {
        let mut c = ClockCheck::default();
        let hear = |c: &mut ClockCheck, call: &str, dt| {
            let m = Message::read(&format!("CQ {call} AA00"));
            c.heard(T, [(&m, dt)].into_iter());
        };
        for (call, dt) in [("K1ABC", 1.65), ("G4ABC", 1.7), ("PA3XYZ", 0.1)] {
            hear(&mut c, call, dt);
        }
        // Three are not enough, and one that is off itself does not matter.
        assert_eq!(c.verdict(T), Verdict::Unknown);
        hear(&mut c, "W9XYZ", 1.65);
        let Verdict::Off(fast) = c.verdict(T) else { panic!() };
        assert!((fast - 1.5).abs() < 0.01);
        assert!(c.verdict(T).warning().unwrap()[0].contains("1.5 seconds too fast"));
        // The time server knows better, but not for ever.
        c.server_says(T, -0.02);
        assert_eq!(c.verdict(T + 1000), Verdict::Good);
        assert_ne!(c.verdict(T + FRESH_MS), Verdict::Good);
        assert_eq!(Verdict::Good.warning(), None);
    }

    #[test]
    fn the_search_finds_a_clock_that_is_seconds_off() {
        for fast in [5.0f32, -4.0, 2.6] {
            let mut r = Recorder::default();
            let mut sound = vec![0f32; 50 * RATE as usize];
            let mut seed = 7u32;
            for s in &mut sound {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *s = ((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.01;
            }
            // By this clock everything seems that much late. T is the start of a period.
            for (i, text) in ["CQ K1ABC FN42", "CQ G4ABC IO91", "K1ABC W9XYZ -10"].iter().enumerate() {
                for period in -1..4 {
                    let start = ((period as f32 * 15.0 + 0.5 + fast) * RATE as f32) as isize;
                    for (j, s) in sound_of(Mode::Ft8, text, 600.0 + 500.0 * i as f64, RATE).unwrap().iter().enumerate() {
                        if let Some(o) = usize::try_from(start + j as isize).ok().and_then(|i| sound.get_mut(i)) {
                            *o += s * 0.01;
                        }
                    }
                }
            }
            for (i, piece) in sound.chunks(1200).enumerate() {
                r.push(piece, (T + (i as Ms + 1) * 100) as f64);
            }
            let found = search(&r, &mut Ft8Lib::new(), &Ask::default()).unwrap();
            assert!((found + USUAL_S - fast).abs() < 0.1, "{fast}: {found}");
        }
    }

    #[test]
    fn a_time_server_is_asked_and_understood() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap().to_string();
        let answer = move |ahead: f64, kind: u8| {
            let mut b = [0u8; 48];
            let (_, from) = server.recv_from(&mut b).unwrap();
            let number = b[40..].to_vec();
            let t = crate::time::now() as f64 / 1000.0 + 2_208_988_800.0 + ahead;
            let time = ((t * 4_294_967_296.0) as u128 as u64).to_be_bytes();
            (b[0], b[1]) = (kind, 2);
            b[24..32].copy_from_slice(&number);
            b[32..40].copy_from_slice(&time);
            b[40..].copy_from_slice(&time);
            server.send_to(&b, from).unwrap();
        };
        let t = std::thread::spawn(move || {
            answer(3.0, 0x24);
            answer(-0.5, 0x24);
            // One that says it does not know the time.
            answer(0.0, 0xE4);
        });
        assert!((ask_server(&addr).unwrap() + 3.0).abs() < 0.05);
        assert!((ask_server(&addr).unwrap() - 0.5).abs() < 0.05);
        assert!(ask_server(&addr).is_err());
        t.join().unwrap();
    }
}
