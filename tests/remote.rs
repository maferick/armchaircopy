//! Two whole programs without their windows: a station and the PC that steers it. They only meet on 127.0.0.1, over a
//! line that can be slow, lose packets, or break. Nothing here has a radio or makes a sound.
//!
//! The numbers of the rules are those of docs/radio-control.md.

mod hamlib_here;

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use armchaircopy::config::{Config, Telling};
use armchaircopy::contact::Heard;
use armchaircopy::decoder::Decode;
use armchaircopy::engine::{Engine, Options};
use armchaircopy::log::Entry;
use armchaircopy::mode::Mode;
use armchaircopy::radio::{KeyBy, Keyed, PRETEND, Radio, RadioSettings};
use armchaircopy::remote::act::Act;
use armchaircopy::remote::guest::Line;
use armchaircopy::remote::host;
use armchaircopy::sending::Output;
use armchaircopy::sound::bell::Speaker;
use armchaircopy::time::{Ms, now};
use shackpatch::pairing::Join;
use shackpatch::wire::Kind;

/// What would go to the radio: every message, and every time that it had to stop.
#[derive(Clone, Default)]
struct Air(Arc<Mutex<Vec<(Ms, String)>>>);

impl Output for Air {
    fn name(&self) -> String {
        "Goes to a pretend radio.".into()
    }
    fn on_air(&self) -> bool {
        true
    }
    fn send(&mut self, _: Ms, text: &str, _: Vec<f32>) -> anyhow::Result<()> {
        self.0.lock().unwrap().push((now(), text.into()));
        Ok(())
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().push((now(), "stop".into()));
    }
}

struct Pc {
    folder: PathBuf,
    engine: Arc<Engine>,
}

static COUNT: AtomicU32 = AtomicU32::new(0);

impl Pc {
    fn new(call: &str, change: impl FnOnce(&mut Config)) -> Pc {
        let folder = std::env::temp_dir().join(format!("armchaircopy-remote-{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed)));
        std::fs::create_dir_all(&folder).unwrap();
        let mut c = Config { call: call.into(), locator: "AA00".into(), dial: 14_074_000, ..Config::default() };
        c.telling = Telling { on: false, ..Telling::default() };
        change(&mut c);
        c.save(&folder.join("armchaircopy.json")).unwrap();
        Pc::start(folder)
    }

    fn start(folder: PathBuf) -> Pc {
        let engine = Engine::new(Options { config: folder.join("armchaircopy.json"), test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server: None });
        engine.run();
        Pc { folder, engine }
    }

    /// A PC that others may steer, with a clock that is right and a pretend radio.
    fn station(change: impl FnOnce(&mut Config)) -> (Pc, Air) {
        let pc = Pc::new("PA0BWL", |c| {
            (c.remote.allow, c.remote.may_send) = (true, true);
            change(c);
        });
        let air = Air::default();
        pc.lock(|s| s.output = Box::new(air.clone()));
        (pc, air)
    }

    fn lock<T>(&self, f: impl FnOnce(&mut armchaircopy::station::Station) -> T) -> T {
        f(&mut self.engine.lock())
    }

    fn is_on(&self) -> bool {
        self.lock(|s| s.switch.is_on())
    }

    fn port(&self) -> u16 {
        until("the station to listen", || self.engine.host.port.load(Relaxed) != 0);
        self.engine.host.port.load(Relaxed)
    }

    /// Looks for the station at this address, and types the code that it shows.
    fn types(&self, at: u16, code: &str) {
        let g = &self.engine.guest;
        g.look_at(&format!("127.0.0.1:{at}"));
        until("the station to be found", || g.view().found.iter().any(|f| f.typed && f.adding));
        let found = g.view().found.into_iter().find(|f| f.typed).unwrap();
        g.join(&found, code);
        until("an answer to the code", || !g.view().joining);
    }

    fn joins(&self, station: &Pc, at: u16) {
        let code = station.code();
        let id = self.engine.config().id;
        self.types(at, &code);
        until("the key", || self.engine.remote_settings().station.is_some() && station.engine.remote_settings().remotes.iter().any(|r| r.id == id));
        assert_eq!(self.engine.guest.view().said, None);
    }

    fn code(&self) -> String {
        self.engine.host.no_add();
        until("no code", || self.engine.host.view().code.is_none());
        self.engine.host.add();
        until("a code", || self.engine.host.view().code.is_some());
        self.engine.host.view().code.unwrap().0
    }

    /// Steers, until the whole screen is there.
    fn steers(&self) -> Arc<Engine> {
        self.engine.guest.start();
        until("the screen of the station", || self.engine.guest.mirror().is_some());
        self.engine.guest.mirror().unwrap()
    }

    fn act(&self, a: Act) {
        self.engine.guest.mirror().unwrap().act(a, now());
    }

    fn line(&self) -> Line {
        self.engine.guest.steer().unwrap().line
    }

    fn said(&self) -> String {
        self.engine.guest.view().said.unwrap_or_default()
    }

    fn end(self) {
        self.engine.shut_down();
        // Windows can hold a file a moment longer than the program.
        until("an empty folder", || std::fs::remove_dir_all(&self.folder).is_ok() || !self.folder.exists());
    }
}

/// How much later than wanted a thread of this test went on, at its worst: so much this PC had to do meanwhile. What the program
/// does in time may be some times that later, because more than one thread has a part in it. On a PC at rest it is next to nothing.
struct Hiccups(Arc<(AtomicU64, AtomicBool)>);

impl Hiccups {
    fn new() -> Hiccups {
        let worst = Arc::new((AtomicU64::new(0), AtomicBool::new(false)));
        let me = worst.clone();
        std::thread::spawn(move || {
            while !me.1.load(Relaxed) {
                let start = Instant::now();
                std::thread::sleep(Duration::from_millis(10));
                me.0.fetch_max((start.elapsed().as_millis() as u64).saturating_sub(30), Relaxed);
            }
        });
        Hiccups(worst)
    }

    /// This many milliseconds, and what this PC needs more.
    fn and(&self, ms: u64) -> u128 {
        (ms + 5 * self.0.0.load(Relaxed)) as u128
    }
}

impl Drop for Hiccups {
    fn drop(&mut self) {
        self.0.1.store(true, Relaxed);
    }
}

/// Whether sending is on at the station, and when the last word of the laptop was said that came there. The silence counts from that one,
/// and not from the moment that the line breaks.
struct Watch<'a>(&'a Pc, std::cell::Cell<Ms>);

impl Watch<'_> {
    fn new(station: &Pc) -> Watch<'_> {
        let w = Watch(station, Default::default());
        assert!(w.is_on() && w.1.get() > 0);
        w
    }

    fn is_on(&self) -> bool {
        self.0.lock(|s| {
            if let Some(r) = &s.steered {
                self.1.set(self.1.get().max(r.heard));
            }
            s.switch.is_on()
        })
    }

    fn silent_ms(&self) -> Ms {
        now() - self.1.get()
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(120), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// The network between the two, on this PC.
struct Between {
    port: u16,
    delay_ms: AtomicU64,
    /// Out of a hundred.
    loses: AtomicU32,
    /// Nothing goes through. `there`: only not from the remote to the station.
    broken: AtomicBool,
    broken_there: AtomicBool,
    /// So many of the next packets from the station get lost.
    loses_next: AtomicU32,
    /// Everything that the remote sent.
    seen: Mutex<Vec<Vec<u8>>>,
    /// To send something to the station once more.
    back: UdpSocket,
    station: AtomicU16,
    stop: AtomicBool,
}

impl Between {
    fn new(station: u16) -> Arc<Between> {
        let front = UdpSocket::bind("127.0.0.1:0").unwrap();
        let back = UdpSocket::bind("127.0.0.1:0").unwrap();
        for s in [&front, &back] {
            // Not waiting in short turns: Windows can lose a packet that comes just when a turn ends.
            s.set_nonblocking(true).unwrap();
        }
        let b = Arc::new(Between {
            port: front.local_addr().unwrap().port(),
            delay_ms: AtomicU64::new(0),
            loses: AtomicU32::new(0),
            broken: AtomicBool::new(false),
            broken_there: AtomicBool::new(false),
            loses_next: AtomicU32::new(0),
            seen: Mutex::default(),
            back,
            station: AtomicU16::new(station),
            stop: AtomicBool::new(false),
        });
        let me = b.clone();
        std::thread::spawn(move || {
            let mut seed = 5u32;
            let mut b = [0; 4000];
            let mut remote: Option<SocketAddr> = None;
            let mut under_way: Vec<(Instant, bool, Vec<u8>)> = vec![];
            while !me.stop.load(Relaxed) {
                for there in [true, false] {
                    while let Ok((n, from)) = if there { front.recv_from(&mut b) } else { me.back.recv_from(&mut b) } {
                        if there {
                            remote = Some(from);
                            me.seen.lock().unwrap().push(b[..n].to_vec());
                        }
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let next = !there && me.loses_next.try_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok();
                        let lost = next || (seed >> 16) % 100 < me.loses.load(Relaxed);
                        if !lost && !me.broken.load(Relaxed) && !(there && me.broken_there.load(Relaxed)) {
                            let late = me.delay_ms.load(Relaxed) + (seed >> 8) as u64 % (me.delay_ms.load(Relaxed) / 10 + 1);
                            under_way.push((Instant::now() + Duration::from_millis(late), there, b[..n].to_vec()));
                        }
                    }
                }
                let t = Instant::now();
                let (come, wait): (Vec<_>, Vec<_>) = under_way.drain(..).partition(|(at, ..)| *at <= t);
                under_way = wait;
                for (_, there, p) in come {
                    if there {
                        let _ = me.back.send_to(&p, ("127.0.0.1", me.station.load(Relaxed)));
                    } else if let Some(r) = remote {
                        let _ = front.send_to(&p, r);
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        b
    }
}

impl Drop for Between {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// A station, a remote that joined it, and the network between them.
fn pair(change: impl FnOnce(&mut Config)) -> (Pc, Air, Pc, Arc<Between>) {
    let (station, air) = Pc::station(change);
    let line = Between::new(station.port());
    let laptop = Pc::new("", |_| ());
    laptop.joins(&station, line.port);
    (station, air, laptop, line)
}

fn end(station: Pc, laptop: Pc, line: Arc<Between>) {
    line.stop.store(true, Relaxed);
    laptop.end();
    station.end();
}

fn heard(text: &str) -> Heard {
    Heard::new(Decode { text: text.into(), dt: 0.1, hz: 900.0, snr: -9.0 })
}

/// A message goes out now, and is not over yet.
fn halfway(station: &Pc, air: &Air) {
    station.lock(|s| {
        s.on_air = Some(armchaircopy::station::OnAir { what: "CQ PA0BWL AA00".into(), since: now(), until: now() + 60_000, tuning: false });
    });
    air.0.lock().unwrap().clear();
}

#[test]
fn the_screen_of_the_station_is_on_the_laptop() {
    let (station, air, laptop, line) = pair(|c| (c.send_hz, c.text_size) = (700.0, 20.0));
    let period = Mode::Ft8.period_of(now()) - 15_000;
    station.lock(|s| {
        s.heard(period, vec![heard("CQ K1ABC FN42"), heard("PA0BWL W9XYZ EN37")], now());
        s.put_in_log(Entry { call: "G4ABC".into(), band: "20m".into(), mode: "FT8".into(), ..Entry::default() }).unwrap();
        s.waterfall.push(&vec![0.01; 12_000 * 5], now());
        s.level_db = Some(-20.0);
    });
    let m = laptop.steers();
    until("everything", || {
        let s = m.lock();
        s.periods.len() == 1 && s.log.entries.len() == 1 && s.waterfall.rows.len() > 20 && s.level_db.is_some()
    });
    {
        let s = m.lock();
        assert_eq!(s.periods[0].heard, station.lock(|s| s.periods[0].heard.clone()));
        assert!(s.output.name().starts_with("Goes to the radio on ") && s.output.on_air());
        // The settings are those of the station, and the look is that of the laptop.
        assert_eq!((s.set.call.as_str(), s.set.send_hz, s.set.text_size), ("PA0BWL", 700.0, 15.0));
    }
    assert!((m.now() - now()).abs() < 300 && laptop.line() == Line::Good);
    assert!(!laptop.engine.is_listening(), "only one of the two works");

    // It does what the station does with a click there.
    laptop.act(Act::answer(period, &heard("CQ K1ABC FN42")));
    until("the contact", || station.lock(|s| s.sequence.with().is_some_and(|w| w.call == "K1ABC")));
    until("the contact on the laptop", || m.lock().sequence.with().is_some_and(|w| w.call == "K1ABC"));
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on() && m.lock().switch.is_on());
    assert!(station.lock(|s| s.sending_by.is_some()), "the station says who it was");
    until("a message", || air.0.lock().unwrap().iter().any(|(_, t)| t == "K1ABC PA0BWL AA00"));
    until("the message on the laptop", || m.lock().on_air.is_some() && m.lock().periods.iter().any(|p| !p.sent.is_empty()));
    laptop.act(Act::Stop);
    until("the end", || station.lock(|s| s.sequence.step().is_none() && s.on_air.is_none()) && m.lock().sequence.step().is_none());
    assert!(station.is_on(), "Stop ends the contact, as always");

    laptop.act(Act::Mode(Mode::Ft4));
    until("the mode", || station.engine.config().mode == Mode::Ft4 && m.config().mode == Mode::Ft4);
    laptop.act(Act::Frequency(7_047_500));
    until("the band", || station.engine.config().band == "40m" && m.config().band == "40m");
    m.change(|c| (c.send_hz, c.text_size) = (1234.0, 17.0));
    assert_eq!((m.config().send_hz, m.config().text_size), (1234.0, 17.0), "at once on the screen");
    until("the place", || station.engine.config().send_hz == 1234.0);
    assert_eq!((station.engine.config().text_size, laptop.engine.config().text_size), (20.0, 17.0));
    m.change(|c| (c.call, c.spots) = ("K1ABC".into(), true));
    assert!(!m.config().spots && m.config().call == "PA0BWL", "that is only at the station");
    laptop.act(Act::Log(Some(Box::new(Entry { call: "JA1XYZ".into(), ..Entry::default() }))));
    until("the log", || station.lock(|s| s.log.entries.len() == 2) && m.lock().log.entries.len() == 2);
    assert!(laptop.lock(|s| s.log.entries.is_empty()), "there is one log");

    // What it turned on goes off when it leaves.
    assert!(station.is_on());
    laptop.engine.guest.end();
    assert!(laptop.engine.guest.mirror().is_none() && laptop.engine.guest.steer().is_none());
    until("the end", || !station.is_on() && station.lock(|s| s.steered.is_none()));
    until("its own sound", || laptop.engine.is_listening());
    // Nobody on the network could read any of it.
    let all = line.seen.lock().unwrap().concat();
    assert!(!["K1ABC", "JA1XYZ", "send_hz", "Frequency"].iter().any(|t| all.windows(t.len()).any(|w| w == t.as_bytes())));
    end(station, laptop, line);
}

/// The station keeps the lines, so they are all there for a laptop that joins later.
#[test]
fn what_is_for_the_user_is_on_the_laptop() {
    let (station, air, laptop, line) = pair(|_| ());
    let period = Mode::Ft8.period_of(now()) / 30_000 * 30_000 - 30_000;
    station.lock(|s| {
        s.heard(period, vec![heard("PA0BWL K1ABC FN42"), heard("PA0BWL JA1XYZ PM95"), heard("CQ G4ABC IO91")], now());
        (0..250).for_each(|i| s.for_you.sent(period - i * 30_000, "CQ PA0BWL AA00", 1500.0));
    });
    let m = laptop.steers();
    let lines = |s: &armchaircopy::station::Station| s.for_you.lines.iter().map(|l| (l.number, l.ours, l.said.text.clone())).collect::<Vec<_>>();
    until("the lines", || m.lock().for_you.lines.len() == 252);
    assert_eq!(lines(&m.lock()), station.lock(|s| lines(s)));
    let said = |call: &str| m.lock().for_you.newest_from(call).cloned();

    // Without a contact it is answered now. With one, it is the next.
    laptop.act(Act::Next(said("K1ABC")));
    until("the contact", || station.lock(|s| s.sequence.with().is_some_and(|w| w.call == "K1ABC")));
    until("the contact on the laptop", || m.lock().sequence.with().is_some());
    let second = said("JA1XYZ");
    laptop.act(Act::Next(second.clone()));
    until("the next one", || station.lock(|s| s.next.is_some()) && m.lock().next == second);
    laptop.act(Act::Next(None));
    until("nobody next", || station.lock(|s| s.next.is_none()) && m.lock().next.is_none());
    assert!(!station.is_on() && air.0.lock().unwrap().is_empty(), "none of this turns sending on");

    laptop.act(Act::Empty);
    until("nothing", || station.lock(|s| s.for_you.lines.is_empty()) && m.lock().for_you.lines.is_empty());
    station.lock(|s| s.for_you.sent(period, "K1ABC PA0BWL -09", 1500.0));
    until("a new line", || lines(&m.lock()) == [(252, true, "K1ABC PA0BWL -09".to_string())]);

    // The loudness is the one of the station, and the height of the waterfall is not.
    m.change(|c| (c.fall_high, _) = (300.0, c.set_level(0.2)));
    until("the loudness", || station.engine.config().level() == 0.2);
    assert_eq!((station.engine.config().fall_high, laptop.engine.config().fall_high), (0.0, 300.0));
    end(station, laptop, line);
}

/// Rules 1 and 9.
#[test]
fn nobody_can_reach_a_pc_that_does_not_allow_it() {
    let free = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let station = Pc::new("PA0BWL", |_| ());
    station.engine.host.port.store(port, Relaxed);
    wait(300);
    // The door is not even there.
    drop(UdpSocket::bind(("127.0.0.1", port)).expect("the program listens without being allowed"));
    station.engine.change(|c| c.remote.allow = true);
    until("the station to listen", || UdpSocket::bind(("127.0.0.1", port)).is_err());
    let laptop = Pc::new("", |_| ());
    laptop.joins(&station, port);
    let m = laptop.steers();
    // What a remote says about that page changes nothing.
    let wish = serde_json::json!({"remote": {"allow": true, "may_send": true, "silence_s": 60}, "call": "K1ABC"});
    laptop.act(Act::Set(wish.as_object().unwrap().clone()));
    laptop.act(Act::Set(serde_json::json!({"depth": "fast"}).as_object().unwrap().clone()));
    until("what it may change", || station.engine.config().depth == armchaircopy::decoder::Depth::Fast);
    let c = station.engine.config();
    assert!(!c.remote.may_send && c.remote.silence_s == 15 && c.call == "PA0BWL");
    m.change(|c| c.remote.may_send = true);
    wait(500);
    assert!(!station.engine.config().remote.may_send);
    // Turned off, it is over at once.
    station.engine.change(|c| c.remote.allow = false);
    until("the end", || laptop.engine.guest.mirror().is_none() && UdpSocket::bind(("127.0.0.1", port)).is_ok());
    assert!(laptop.said().contains("ended the remote control"), "{}", laptop.said());
    laptop.end();
    station.end();
}

/// Rule 2: the code.
#[test]
fn a_code_lets_one_remote_in() {
    let (station, _) = Pc::station(|_| ());
    let (one, two) = (Pc::new("", |_| ()), Pc::new("", |_| ()));
    let port = station.port();
    let code = station.code();
    assert!(code.len() == 6 && (110..=120).contains(&station.engine.host.view().code.unwrap().1));
    let wrong = if code == "123456" { "654321" } else { "123456" };
    one.types(port, wrong);
    assert!(one.said().contains("not the code"), "{}", one.said());
    assert!(one.engine.remote_settings().station.is_none() && station.engine.remote_settings().remotes.is_empty());
    one.types(port, &code);
    until("the key", || one.engine.remote_settings().station.is_some() && station.engine.remote_settings().remotes.len() == 1);
    // It is used up.
    let found = one.engine.guest.view().found[0].clone();
    two.engine.guest.join(&found, &code);
    until("the answer", || two.said().contains("code is over"));
    assert!(station.engine.remote_settings().remotes.len() == 1 && station.engine.host.view().code.is_none());
    // Three wrong ones are enough.
    let code = station.code();
    let wrong = if code == "123456" { "654321" } else { "123456" };
    for _ in 0..3 {
        two.types(port, wrong);
    }
    until("the end of the code", || station.engine.host.view().code.is_none());
    two.engine.guest.join(&found, &code);
    until("the answer", || !two.engine.guest.view().joining);
    assert!(two.engine.remote_settings().station.is_none(), "the right one does not help any more");
    // The key is not in the settings as it is.
    let keys = [&station, &one].map(|p| std::fs::read_to_string(p.folder.join("armchaircopy.json")).unwrap_or_default());
    assert!(!keys.iter().any(|k| k.contains(&code)));
    [one, two].into_iter().for_each(Pc::end);
    station.end();
}

/// Somebody on the network without a program, who sends what he likes.
struct Stranger {
    socket: UdpSocket,
    to: SocketAddr,
}

impl Stranger {
    fn new(port: u16) -> Stranger {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        Stranger { socket, to: ([127, 0, 0, 1], port).into() }
    }

    /// Sends a packet, again and again as the program does, and gives the first answer of this kind.
    fn asks(&self, packet: &[u8], wanted: Kind) -> Vec<u8> {
        let mut b = [0; 2048];
        for _ in 0..60 {
            self.socket.send_to(packet, self.to).unwrap();
            while let Ok((n, _)) = self.socket.recv_from(&mut b) {
                if let Some(armchaircopy::remote::wire::Packet::Open(kind, body)) = armchaircopy::remote::wire::read(&b[..n])
                    && kind == wanted
                {
                    return body.to_vec();
                }
            }
        }
        panic!("no answer");
    }
}

/// Rule 2: only who types the code decides how the new remote is called, whatever others on the network send meanwhile.
#[test]
fn a_stranger_cannot_change_who_joins() {
    let (station, _, laptop, line) = pair(|_| ());
    let old = station.engine.remote_settings().remotes[0].clone();
    let code = station.code();
    let one = Stranger::new(station.port());
    let id = station.engine.config().id;
    let mut join = Join::new(&code, "the new one", "LAPTOP 2", &id, one.to, 0);
    let ask = armchaircopy::remote::wire::wrap(&join.tick(0).unwrap().unwrap());
    let answer = one.asks(&ask, Kind::PairAnswer);
    assert!(join.on_message(Kind::PairAnswer, &answer).is_none());
    // The same exchange, with the id of the remote that was joined before.
    let two = Stranger::new(station.port());
    let same = [&ask[..ask.len() - "the new one".len()], old.id.as_bytes()].concat();
    assert_eq!(two.asks(&same, Kind::PairAnswer), answer, "it gets what was said already");
    // And many others, that are no good.
    let number = ask.len() - "the new one".len() - 33 - 16;
    for i in 0..40u8 {
        let mut other = [&ask[..ask.len() - "the new one".len()], if i % 2 == 0 { &b"other"[..] } else { b"" }].concat();
        other[number..number + 16].fill(i);
        if i % 2 == 0 {
            other[number + 16..number + 49].fill(0xff);
        }
        two.socket.send_to(&other, two.to).unwrap();
    }
    wait(300);
    let prove = armchaircopy::remote::wire::wrap(&join.tick(1).unwrap().unwrap());
    let welcome = one.asks(&prove, Kind::PairWelcome);
    assert!(join.on_message(Kind::PairWelcome, &welcome).unwrap().is_ok());
    until("the new remote", || station.engine.host.view().said.is_some());
    assert_eq!(station.engine.host.view().said.as_deref(), Some("LAPTOP 2 is joined."));
    let all = station.engine.remote_settings().remotes;
    assert!(all.len() == 2 && all[0] == old && all[1].id == "the new one", "{:?}", all.iter().map(|r| &r.id).collect::<Vec<_>>());
    laptop.steers();
    end(station, laptop, line);
}

/// Rule 2: a remote can be taken out.
#[test]
fn a_removed_remote_is_out_at_once() {
    let (station, _, laptop, line) = pair(|_| ());
    laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    // Also when the first word about it gets lost.
    line.loses_next.store(2, Relaxed);
    station.engine.change(|c| c.remote.remotes.clear());
    until("the end", || !station.is_on() && station.lock(|s| s.steered.is_none()));
    until("the laptop to know", || laptop.engine.guest.mirror().is_none());
    assert!(laptop.said().contains("removed this PC"), "{}", laptop.said());
    laptop.engine.guest.start();
    wait(3000);
    assert!(laptop.engine.guest.mirror().is_none() && station.lock(|s| s.steered.is_none()));
    end(station, laptop, line);
}

/// Rule 3.
#[test]
fn a_remote_only_turns_sending_on_with_the_tick() {
    let (station, _, laptop, line) = pair(|c| (c.remote.may_send, c.click_sends) = (false, true));
    let m = laptop.steers();
    assert!(!laptop.engine.guest.steer().unwrap().may_send);
    let note = || m.lock().note.clone().map(|n| n.1).unwrap_or_default();
    laptop.act(Act::Sending(true));
    until("the refusal", || note().contains("only turned on at the station PC"));
    // It can prepare. The click that also turns sending on does not do that here.
    laptop.act(Act::answer(now() - 20_000, &heard("CQ K1ABC FN42")));
    until("the contact", || station.lock(|s| s.sequence.with().is_some()));
    laptop.act(Act::Tune(true));
    wait(300);
    assert!(!station.is_on() && station.lock(|s| s.on_air.is_none()));
    // Somebody at the station turns it on. From then on the remote changes nothing that goes out, but it can stop.
    station.engine.act(Act::Sending(true), now());
    laptop.act(Act::Frequency(7_074_000));
    until("the refusal", || note().contains("only somebody at the station PC"));
    m.change(|c| c.listen_hz = 800.0);
    until("something harmless", || station.engine.config().listen_hz == 800.0);
    m.change(|c| c.send_hz = 800.0);
    wait(500);
    assert!(station.is_on() && station.engine.config().band == "20m" && station.engine.config().send_hz == 1500.0);
    until("the old place back on the screen", || m.config().send_hz == 1500.0);
    // A beacon that hops takes its next frequency from the list.
    let places = station.engine.config().places;
    m.lock().note = None;
    m.change(|c| c.places.iter_mut().for_each(|p| p.hz += 1000));
    until("the refusal", || note().contains("only somebody at the station PC"));
    assert!(station.engine.config().places == places);
    // Nothing goes out while a recording plays, so the end of it is not for the remote either.
    m.lock().note = None;
    laptop.act(Act::Live);
    until("the refusal", || note().contains("only somebody at the station PC"));
    laptop.act(Act::Sending(false));
    until("off", || !station.is_on());
    // With the tick it can. Without it again, what it turned on goes off.
    station.engine.change(|c| c.remote.may_send = true);
    until("the tick", || laptop.engine.guest.steer().unwrap().may_send);
    laptop.act(Act::Sending(true));
    until("on", || station.is_on());
    station.engine.change(|c| c.remote.may_send = false);
    until("off", || !station.is_on());
    end(station, laptop, line);
}

/// Rule 3: the number of the next contact goes out as well.
#[test]
fn without_the_tick_the_number_of_a_contest_stays() {
    use armchaircopy::contest::Activity;
    let (station, _, laptop, line) = pair(|c| (c.remote.may_send, c.rules.activity) = (false, Activity::Roundup));
    let m = laptop.steers();
    let entry = |call: &str| Entry { call: call.into(), activity: Activity::Roundup.name().into(), began: now(), ..Entry::default() };
    let (number, logged) = (|| station.lock(|s| s.sequence.number), || station.lock(|s| s.log.entries.len()));
    let note = || m.lock().note.clone().map(|n| n.1).unwrap_or_default();
    laptop.act(Act::Log(Some(Box::new(entry("K1ABC")))));
    until("the log", || logged() == 1);
    assert_eq!(number(), 2, "with sending off it can");
    station.engine.act(Act::Sending(true), now());
    for act in [Act::Log(Some(Box::new(entry("W9XYZ")))), Act::LogNow] {
        m.lock().note = None;
        laptop.act(act);
        until("the refusal", || note().contains("only somebody at the station PC"));
        assert_eq!((number(), logged()), (2, 1));
    }
    // One that waits for the form has its number already.
    station.lock(|s| s.to_log = Some(entry("G4ABC")));
    laptop.act(Act::Set(serde_json::json!({"deeper": true}).as_object().unwrap().clone()));
    until("the count", || number() == 3);
    m.lock().note = None;
    laptop.act(Act::Log(None));
    until("the refusal", || note().contains("only somebody at the station PC"));
    laptop.act(Act::Log(Some(Box::new(entry("G4ABC")))));
    until("the log", || logged() == 2);
    // One of another day does not count.
    laptop.act(Act::Log(Some(Box::new(Entry { call: "JA1XYZ".into(), ..Entry::default() }))));
    until("the log", || logged() == 3);
    assert!(number() == 3 && station.is_on());
    end(station, laptop, line);
}

/// Rule 3: without the tick a remote does not count as somebody who is at the station.
#[test]
fn without_the_tick_a_remote_does_not_keep_sending_on() {
    let (station, _, laptop, line) = pair(|c| c.remote.may_send = false);
    let m = laptop.steers();
    station.engine.act(Act::Sending(true), now());
    let long_ago = now() - 120_000;
    let since = || station.lock(|s| s.switch.goes_off().unwrap() - s.switch.alone_ms);
    station.lock(|s| s.switch.touched(long_ago));
    m.touched(now());
    laptop.act(Act::Stop);
    until("the stop", || !laptop.engine.guest.steer().unwrap().stopping.contact);
    laptop.act(Act::Tune(false));
    laptop.act(Act::Empty);
    wait(1000);
    assert_eq!((station.is_on(), since()), (true, long_ago));
    // With the tick it does.
    station.engine.change(|c| c.remote.may_send = true);
    until("the tick", || laptop.engine.guest.steer().unwrap().may_send);
    m.touched(now());
    until("somebody to be there", || since() > long_ago + 100_000);
    end(station, laptop, line);
}

/// Rule 4.
#[test]
fn sending_is_off_at_every_start() {
    let (station, _, laptop, line) = pair(|_| ());
    laptop.engine.change(|c| c.remote.at_start = true);
    laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    let Pc { folder, engine } = station;
    engine.shut_down();
    assert!(!engine.lock().switch.is_on());
    // The same station starts again, and the laptop finds it by itself.
    let station = Pc::start(folder);
    line.station.store(station.port(), Relaxed);
    until("the line", || station.lock(|s| s.steered.is_some()));
    // The laptop starts again, too. It steers at once, because it has the tick for that.
    let Pc { folder, engine } = laptop;
    engine.shut_down();
    let laptop = Pc::start(folder);
    until("the screen", || laptop.engine.guest.mirror().is_some());
    wait(1000);
    assert!(!station.is_on() && !laptop.engine.guest.mirror().unwrap().lock().switch.is_on() && !laptop.is_on());
    end(station, laptop, line);
}

/// Rules 3 and 5: a CQ that goes on after a contact is still of whoever began it, and a remote without the tick does not bring one about.
#[test]
fn a_cq_goes_on_only_for_who_began_it() {
    for (may_send, by_laptop, act) in [(true, true, None), (false, false, None), (false, false, Some(Act::Next(None))), (false, false, Some(Act::LogNow))] {
        let (station, _, laptop, line) = pair(|c| c.remote.may_send = may_send);
        let m = laptop.steers();
        station.engine.act(Act::Sending(true), now());
        if by_laptop { laptop.act(Act::CallCq) } else { station.engine.act(Act::CallCq, now()) }
        let at = Mode::Ft8.period_of(now()) - 300_000;
        until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
        // What was heard in their periods, with a message of ours after each.
        let hear = |n: i64, texts: &[&str]| {
            station.lock(|s| {
                s.sequence.set_even(!Mode::Ft8.is_even(at));
                s.sequence.sent();
                s.heard(at + n * 30_000, texts.iter().map(|t| heard(t)).collect(), now());
            })
        };
        hear(0, &["PA0BWL K1ABC FN42", "PA0BWL W9XYZ EN37"]);
        let with = station.lock(|s| s.sequence.with().unwrap().call.clone());
        if let Some(act) = &act {
            // Somebody at the station said who is next, and the laptop takes that back.
            let other = if with == "K1ABC" { "W9XYZ" } else { "K1ABC" };
            if *act == Act::Next(None) {
                station.lock(|s| s.next = s.for_you.newest_from(other).cloned());
            }
            laptop.act(act.clone());
            until("the answer to it", || station.lock(|s| if *act == Act::LogNow { s.to_log.is_some() } else { s.next.is_none() }));
            station.lock(|s| s.to_log = None);
        }
        hear(1, &[&format!("PA0BWL {with} R-07")]);
        hear(2, &[&format!("PA0BWL {with} 73")]);
        let cq = || station.lock(|s| s.sequence.step() == Some(armchaircopy::contact::Step::Cq));
        assert_eq!(cq(), act.is_none(), "{act:?}");
        until("the same on the laptop", || m.lock().sequence.step() == station.lock(|s| s.sequence.step()));
        // The laptop leaves. Its own CQ stops, and that of the station does not.
        laptop.engine.guest.end();
        until("the laptop to leave", || station.lock(|s| s.steered.is_none()));
        assert_eq!(cq(), act.is_none() && !by_laptop);
        end(station, laptop, line);
    }
}

/// Rule 5, and what the laptop shows meanwhile.
#[test]
fn a_silent_remote_turns_sending_off_halfway_a_message() {
    let (station, air, laptop, line) = pair(|c| c.remote.silence_s = 5);
    let m = laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on() && m.lock().switch.is_on());
    wait(6000);
    assert!(station.is_on(), "a remote that is there and does nothing keeps it on");
    halfway(&station, &air);
    let hiccups = Hiccups::new();
    let watch = Watch::new(&station);
    line.broken.store(true, Relaxed);
    let start = Instant::now();
    until("the laptop to see it", || {
        watch.is_on();
        matches!(laptop.line(), Line::Lost(_))
    });
    let (on, seen) = (watch.is_on(), start.elapsed().as_millis());
    assert!(seen < hiccups.and(4000), "{seen} ms, and at most {}", hiccups.and(4000));
    // The laptop sees it first. On a very busy PC the time of the station can be over before this test looks.
    assert!(on || seen >= 4000 && watch.silent_ms() >= 5000, "{seen} ms");
    // It cannot start anything now.
    laptop.act(Act::CallCq);
    m.change(|c| c.send_hz = 333.0);
    until("the end", || !watch.is_on());
    let (took, silent) = (start.elapsed().as_millis(), watch.silent_ms());
    assert!(silent >= 5000 && took < hiccups.and(5300), "{took} ms, and {silent} ms silent");
    let all = air.0.lock().unwrap().clone();
    assert!(all.len() == 1 && all[0].1 == "stop" && station.lock(|s| s.on_air.is_none()), "{all:?}");
    assert!(station.lock(|s| s.note.clone().unwrap().1.contains("was silent for 5 seconds")));
    // The line is back. The laptop steers again by itself, and sending stays off.
    line.broken.store(false, Relaxed);
    until("the line", || station.lock(|s| s.steered.is_some()) && laptop.line() == Line::Good);
    let m = laptop.engine.guest.mirror().unwrap();
    until("the new screen", || !m.lock().switch.is_on());
    wait(500);
    assert!(!station.is_on() && station.lock(|s| s.sequence.step().is_none()) && station.engine.config().send_hz == 1500.0);
    end(station, laptop, line);
}

/// Rule 1, for all other settings: what belongs to the station PC is refused, also from a remote that asks for it anyway.
#[test]
fn the_station_refuses_what_can_only_be_set_there() {
    let (station, _, laptop, line) = pair(|_| ());
    let m = laptop.steers();
    let set = |v: serde_json::Value| laptop.act(Act::Set(v.as_object().unwrap().clone()));
    let was = station.engine.config();
    let all = serde_json::to_value(&was).unwrap();
    let only_there = [
        "call", "locator", "operator", "radio", "device", "play_device", "send_to", "send_pc", "station", "line", "alone_min", "off_after_bye", "click_sends", "telling",
        "spots", "remote", "updates", "morse_after_bye", "morse_every_min", "off_ppm", "proof_ask", "proof_key",
    ];
    for k in only_there {
        // It is a real setting, and this is another value for it.
        let new = match &all[k] {
            serde_json::Value::Bool(b) => (!b).into(),
            serde_json::Value::Number(n) => (n.as_f64().unwrap() + 1.0).into(),
            serde_json::Value::String(t) => format!("{t}1").into(),
            v => v.clone(),
        };
        assert!(all.get(k).is_some(), "{k} is no setting");
        m.lock().note = None;
        set(serde_json::json!({ k: new, "deeper": true }));
        until("the answer", || m.lock().note.is_some());
        assert_eq!(m.lock().note.clone().unwrap().1, "Not done: that can only be changed at the station PC.", "{k}");
    }
    assert!(station.engine.config() == was);
    // What hides in a setting that it may change stays too.
    set(serde_json::json!({"beacon": {"alone_min": 0, "report": true, "percent": 55}, "fox": {"prove": true, "at_once": 3}}));
    until("what it may change", || station.engine.config().beacon.percent == 55);
    let c = station.engine.config();
    assert!(c.beacon.alone_min == was.beacon.alone_min && c.beacon.report == was.beacon.report && c.fox.prove == was.fox.prove && c.fox.at_once == 3);
    // And the ones that the user chose do change.
    set(serde_json::json!({"rules": {"tries": 3}, "contest_since": 5, "deeper": true, "depth": "fast", "send_level": 0.25, "tune_level": 0.2, "levels_by_band": true, "places": []}));
    until("the rest", || station.engine.config().deeper);
    let c = station.engine.config();
    assert!(c.rules.tries == 3 && c.depth == armchaircopy::decoder::Depth::Fast && c.levels_by_band && c.call == was.call);
    end(station, laptop, line);
}

/// Rule 1: a remote cannot put in more than somebody can type at the station.
#[test]
fn the_station_refuses_what_is_too_much() {
    use serde_json::json;
    let (station, _, laptop, line) = pair(|_| ());
    let m = laptop.steers();
    let was = station.engine.config();
    let set = |v: serde_json::Value| Act::Set(v.as_object().unwrap().clone());
    let place = |note: &str| json!({"mode": "FT8", "hz": 14_074_000, "note": note});
    let (long, longer) = ("A".repeat(201), "A".repeat(1001));
    let entry = Box::new(Entry { call: "K1ABC".into(), comment: longer.clone(), ..Entry::default() });
    let said = armchaircopy::for_you::Said { at: Ms::MAX, text: "PA0BWL K1ABC FN42".into(), hz: 900.0, snr: -9.0, dt: 0.1, late: false };
    let cases = [
        set(json!({"macros": vec!["TNX 73 GL"; 51]})),
        set(json!({"macros": ["THIS IS TOO LONG FOR FT8"]})),
        set(json!({"places": vec![place(""); 501]})),
        set(json!({"places": [place(&long)]})),
        set(json!({"paper": {"club": long}})),
        set(json!({"paper": {"club": "one line\nand another"}})),
        set(json!({"rules": {"wanted": "EUROPE"}})),
        set(json!({"fox": {"wanted": "EUROPE"}})),
        set(json!({"fox": {"text": "THIS IS TOO LONG FOR FT8"}})),
        set(json!({"beacon": {"bands": vec!["20m"; 60]}})),
        set(json!({"beacon": {"bands": ["21m"]}})),
        set(json!({"bands": {"21m": {"level": 0.5}}})),
        set(json!({"numbers_more": i64::MAX})),
        // More than one command can be, in all.
        set(json!({"paper": {"club": "A".repeat(200_000)}})),
        Act::Say(long.clone()),
        Act::Call(long.clone()),
        Act::FoxTake { call: long.clone(), first: true },
        Act::Frequency(u64::MAX),
        Act::Log(Some(entry)),
        Act::Next(Some(said)),
    ];
    for (i, act) in cases.into_iter().enumerate() {
        m.lock().note = None;
        laptop.act(act);
        until(&format!("the answer to number {i}"), || m.lock().note.is_some());
        assert_eq!(m.lock().note.clone().unwrap().1, "Not done: that is more than this program can keep.", "number {i}");
    }
    assert!(station.engine.config() == was && station.lock(|s| s.log.entries.is_empty() && s.next.is_none() && s.sequence.step().is_none()));
    // What somebody can type still goes, and so does the list of the station itself.
    m.change(|c| {
        c.macros.push("QSY 14095 KHZ".into());
        c.places[0].note = "A".repeat(200);
        (c.rules.wanted, c.fox.wanted) = ("POTA".into(), "EU".into());
        c.set_level(0.3);
    });
    until("the rest", || station.engine.config().macros.len() == 2);
    let c = station.engine.config();
    assert!(c.places[0].note.len() == 200 && c.rules.wanted == "POTA" && c.fox.wanted == "EU" && c.level() == 0.3);
    end(station, laptop, line);
}

/// Rule 10: the guard is there as always, with Hamlib's own pretend radio. No serial port is opened.
#[test]
fn the_guard_lets_the_radio_receive_when_the_line_is_gone() {
    let Some(rigctld) = hamlib_here::rigctld() else { return };
    let (station, air, laptop, line) = pair(|c| c.remote.silence_s = 5);
    let settings = RadioSettings { model: PRETEND, key_by: KeyBy::Command, ..RadioSettings::default() };
    let start = || Arc::new(Radio::start(&settings, env!("CARGO_BIN_EXE_armchaircopy").into(), rigctld.clone(), Arc::new(|| ())).unwrap());
    let radio = start();
    until("the radio", || radio.view().trouble.is_none());
    station.lock(|s| s.output = Box::new(Keyed::new(Box::new(air.clone()), radio.clone())));
    laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    // A whole message in FT8. The line breaks as soon as the radio transmits.
    let sends = |s: &mut armchaircopy::station::Station| {
        s.output.send(now(), "CQ PA0BWL AA00", vec![0.0; 48_000 * 1264 / 100]).unwrap();
        s.on_air = Some(armchaircopy::station::OnAir { what: "CQ PA0BWL AA00".into(), since: now(), until: now() + 12_640, tuning: false });
    };
    station.lock(sends);
    until("the radio to transmit", || radio.view().transmitting);
    let hiccups = Hiccups::new();
    let watch = Watch::new(&station);
    line.broken.store(true, Relaxed);
    let broke = Instant::now();
    until("the radio to receive", || !watch.is_on() && !radio.view().transmitting);
    let (took, silent) = (broke.elapsed().as_millis(), watch.silent_ms());
    assert!(silent >= 5000 && took < hiccups.and(6300), "{took} ms, and {silent} ms silent");
    // Also when the station program itself hangs meanwhile: then nobody counts the silence, and the guard has its own limit.
    let begins = Instant::now();
    {
        let mut hangs = station.engine.lock();
        hangs.output.send(now(), "CQ PA0BWL AA00", vec![0.0; 48_000 * 30]).unwrap();
        until("the radio to transmit", || radio.view().transmitting);
        until("the guard", || !radio.view().transmitting);
        assert!(begins.elapsed().as_millis() < armchaircopy::radio::guard::LONGEST.as_millis() + hiccups.and(1500));
    }
    drop(radio);
    end(station, laptop, line);
}

/// Rule 5, also after a fault in the program itself: sending goes off at once, and somebody still watches the silence.
#[test]
fn a_fault_halfway_a_change_does_not_stop_the_watch() {
    let (station, _, laptop, line) = pair(|c| c.remote.silence_s = 5);
    laptop.steers();
    station.engine.act(Act::Sending(true), now());
    let engine = &station.engine;
    let broke = std::thread::scope(|s| {
        s.spawn(|| {
            let _halfway = engine.lock();
            panic!("on purpose, for this test");
        })
        .join()
    });
    assert!(broke.is_err() && !station.is_on());
    // It works as before, and the silence still counts.
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    line.broken.store(true, Relaxed);
    until("sending off", || !station.is_on());
    assert!(station.lock(|s| s.steered.is_none()));
    end(station, laptop, line);
}

/// Rule 5: a remote that does not hear the station cannot see what goes on there, so that is silence too.
#[test]
fn it_is_also_off_when_only_one_way_is_broken_or_sending_was_turned_on_at_the_station() {
    let (station, _, laptop, line) = pair(|c| c.remote.silence_s = 5);
    laptop.steers();
    station.engine.act(Act::Sending(true), now());
    let hiccups = Hiccups::new();
    let watch = Watch::new(&station);
    line.broken_there.store(true, Relaxed);
    let start = Instant::now();
    until("the end", || !watch.is_on());
    let (took, silent) = (start.elapsed().as_millis(), watch.silent_ms());
    assert!(silent >= 5000 && took < hiccups.and(5300), "{took} ms, and {silent} ms silent");
    end(station, laptop, line);
}

/// Rule 6: from the laptop, on a line that loses more than half.
#[test]
fn stop_comes_through_a_bad_line() {
    let (station, air, laptop, line) = pair(|c| c.remote.silence_s = 60);
    let m = laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on() && m.lock().switch.is_on());
    halfway(&station, &air);
    line.loses.store(100, Relaxed);
    laptop.act(Act::Sending(false));
    for _ in 0..50 {
        // The station did not hear it, and the laptop does not say that it did.
        let s = laptop.engine.guest.steer().unwrap();
        assert!(station.is_on() && s.stopping.sending && m.lock().switch.is_on());
        wait(20);
    }
    line.loses.store(60, Relaxed);
    line.delay_ms.store(300, Relaxed);
    let hiccups = Hiccups::new();
    let start = Instant::now();
    until("the stop", || !station.is_on());
    let took = start.elapsed().as_millis();
    assert!(took < hiccups.and(3000), "{took} ms");
    assert!(air.0.lock().unwrap().iter().any(|(_, t)| t == "stop"));
    until("the word of the station", || !laptop.engine.guest.steer().unwrap().stopping.sending);
    assert!(!m.lock().switch.is_on(), "only now the laptop says that it is off");
    end(station, laptop, line);
}

/// Rule 6: a stop at the station counts for what is still under way from the laptop.
#[test]
fn a_stop_at_the_station_wins_from_what_is_under_way() {
    let (station, _, laptop, line) = pair(|_| ());
    laptop.steers();
    line.delay_ms.store(700, Relaxed);
    wait(300);
    laptop.act(Act::Sending(true));
    laptop.act(Act::CallCq);
    // It has not come yet, and somebody at the station says no.
    station.engine.act(Act::Sending(false), now());
    wait(4000);
    assert!(!station.is_on() && station.lock(|s| s.sequence.step().is_none()));
    // A click after that is a new one.
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    // And the other way around: a stop on the laptop also stops what it asked before.
    laptop.act(Act::Sending(false));
    until("off", || !station.is_on());
    laptop.act(Act::Sending(true));
    laptop.act(Act::Sending(false));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        wait(10);
    }
    assert!(!station.is_on());
    // Whoever sits at the station can end it with one click.
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    station.engine.stop_remote();
    assert!(!station.is_on() && station.lock(|s| s.steered.is_none()));
    until("the laptop to know", || laptop.engine.guest.mirror().is_none());
    assert!(laptop.said().contains("ended the remote control"));
    wait(2000);
    assert!(station.lock(|s| s.steered.is_none()), "it does not come back by itself");
    laptop.steers();
    assert!(!station.is_on());
    end(station, laptop, line);
}

/// Everything that went to the station goes there once more.
fn replay(line: &Between, station: &Pc) -> usize {
    let seen = line.seen.lock().unwrap().clone();
    for p in &seen {
        line.back.send_to(p, ("127.0.0.1", station.port())).unwrap();
    }
    seen.len()
}

/// Rule 7: everything that was ever said is said again.
#[test]
fn an_old_command_does_nothing() {
    let (station, _, laptop, line) = pair(|c| c.remote.silence_s = 60);
    laptop.steers();
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    laptop.act(Act::CallCq);
    until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
    laptop.act(Act::Stop);
    laptop.act(Act::Sending(false));
    until("off", || !station.is_on() && !laptop.engine.guest.steer().unwrap().stopping.sending);
    let again = |line: &Between| replay(line, &station);
    wait(500);
    assert!(again(&line) > 8, "joining, the clicks and the stops");
    wait(1000);
    assert!(!station.is_on() && station.lock(|s| s.sequence.step().is_none()));
    // Also when nobody steers any more.
    laptop.engine.guest.end();
    until("the end", || station.lock(|s| s.steered.is_none()));
    again(&line);
    wait(1000);
    assert!(!station.is_on() && station.lock(|s| s.steered.is_none()));
    // And when the station is a new program, that never heard any of it: without the laptop, and while that steers again.
    let Pc { folder, engine } = station;
    engine.shut_down();
    let station = Pc::start(folder);
    line.station.store(station.port(), Relaxed);
    let nothing = |station: &Pc| !station.is_on() && station.lock(|s| s.sequence.step().is_none() && s.on_air.is_none());
    assert!(replay(&line, &station) > 8);
    wait(1000);
    assert!(nothing(&station) && station.lock(|s| s.steered.is_none()));
    laptop.steers();
    replay(&line, &station);
    wait(1000);
    assert!(nothing(&station) && station.lock(|s| s.steered.is_some()) && laptop.line() == Line::Good);

    // What hangs about on the way for too long is not done either.
    line.delay_ms.store(10_500, Relaxed);
    laptop.act(Act::Sending(true));
    wait(300);
    line.delay_ms.store(0, Relaxed);
    line.broken_there.store(true, Relaxed);
    wait(12_500);
    line.broken_there.store(false, Relaxed);
    wait(2500);
    assert!(!station.is_on(), "a click of thirteen seconds ago");
    end(station, laptop, line);
}

/// Rule 5: when the remote leaves, what it began stops, however it leaves. Sending was turned on at the station, and stays on.
#[test]
fn what_a_remote_began_stops_when_it_leaves() {
    let (station, air, laptop, line) = pair(|_| ());
    laptop.steers();
    station.engine.act(Act::Sending(true), now());
    let goes_on = |s: &armchaircopy::station::Station| s.sequence.step().is_some();
    let leaves: [(&str, Act, &dyn Fn()); 2] =
        [("the remote", Act::answer(now() - 20_000, &heard("CQ K1ABC FN42")), &|| laptop.engine.guest.end()), ("the station", Act::CallCq, &|| station.engine.stop_remote())];
    for (who, act, leave) in leaves {
        laptop.act(act);
        until("the contact", || station.lock(|s| goes_on(s)));
        until("a message", || station.lock(|s| s.on_air.is_some()));
        air.0.lock().unwrap().clear();
        leave();
        until("the end", || station.lock(|s| s.steered.is_none()));
        assert!(station.lock(|s| !goes_on(s) && s.on_air.is_none()), "ended by {who}");
        assert!(air.0.lock().unwrap().iter().any(|(_, t)| t == "stop") && station.is_on());
        until("the laptop to know", || laptop.engine.guest.mirror().is_none());
        laptop.steers();
    }
    // A text, and who comes after the contact of the station itself.
    station.engine.act(Act::CallCq, now());
    laptop.act(Act::Say("TNX 73 GL".into()));
    until("the text", || station.lock(|s| s.free.is_some() || s.on_air.as_ref().is_some_and(|a| a.what == "TNX 73 GL")));
    laptop.engine.guest.end();
    until("the end", || station.lock(|s| s.steered.is_none()));
    assert!(station.lock(|s| s.free.is_none() && s.on_air.as_ref().is_none_or(|a| a.what != "TNX 73 GL") && goes_on(s)));
    laptop.steers();
    station.engine.act(Act::answer(now() - 20_000, &heard("CQ K1ABC FN42")), now());
    let said = armchaircopy::for_you::Said::new(now() - 20_000, &heard("PA0BWL W9XYZ EN37"));
    laptop.act(Act::Next(Some(said)));
    until("the next one", || station.lock(|s| s.next.is_some()));
    laptop.engine.guest.end();
    until("the end", || station.lock(|s| s.steered.is_none()));
    assert!(station.lock(|s| s.next.is_none() && s.sequence.with().is_some_and(|w| w.call == "K1ABC")));
    end(station, laptop, line);
}

/// The other half of it: what somebody at the station began goes on, also after a contact of the remote.
#[test]
fn what_the_station_began_goes_on_when_a_remote_leaves() {
    let (station, _, laptop, line) = pair(|_| ());
    laptop.steers();
    laptop.act(Act::CallCq);
    until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
    station.engine.act(Act::Stop, now());
    station.engine.act(Act::Sending(true), now());
    station.engine.act(Act::CallCq, now());
    laptop.engine.guest.end();
    until("the end", || station.lock(|s| s.steered.is_none()));
    assert!(station.is_on() && station.lock(|s| s.sequence.step().is_some()));
    end(station, laptop, line);
}

/// After silence nothing of the remote waits for somebody to turn sending on.
#[test]
fn a_silent_remote_leaves_nothing_behind() {
    let (station, _, laptop, line) = pair(|c| c.remote.silence_s = 5);
    laptop.steers();
    laptop.act(Act::CallCq);
    until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
    laptop.engine.guest.end();
    laptop.steers();
    assert!(station.lock(|s| s.sequence.step().is_none()));
    laptop.act(Act::CallCq);
    until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
    line.broken.store(true, Relaxed);
    until("the end", || station.lock(|s| s.steered.is_none()));
    assert!(station.lock(|s| s.sequence.step().is_none()));
    end(station, laptop, line);
}

/// Who steers again right after stopping sees the screen of now, and the first click there counts.
#[test]
fn the_first_click_counts_after_steering_again() {
    let (station, _, laptop, line) = pair(|_| ());
    laptop.steers();
    for round in 0..80 {
        // Something new for the screen, so that a piece of it is on its way at the end.
        station.engine.change(|c| c.set_level(0.1 + round as f32 / 100.0));
        wait(round % 40);
        laptop.engine.guest.end();
        laptop.engine.guest.start();
        let start = Instant::now();
        while laptop.engine.guest.mirror().is_none() {
            assert!(start.elapsed() < Duration::from_secs(120), "round {round}");
            wait(1);
        }
        assert_eq!(laptop.engine.guest.act(Act::Empty), Ok(()), "round {round}");
    }
    laptop.act(Act::CallCq);
    until("the CQ", || station.lock(|s| s.sequence.step().is_some()));
    end(station, laptop, line);
}

/// Rule 8.
#[test]
fn one_remote_steers_at_a_time() {
    let (station, _, one, line) = pair(|_| ());
    let two = Pc::new("", |_| ());
    two.joins(&station, station.port());
    one.steers();
    until("who steers", || station.engine.host.view().lines.iter().any(|l| l.1 == host::Line::Good));
    two.engine.guest.start();
    until("the answer", || two.said().contains("Only one PC can do that at a time"));
    assert!(two.engine.guest.mirror().is_none());
    // The station's own screen always works.
    station.engine.act(Act::Frequency(7_074_000), now());
    station.engine.act(Act::Sending(true), now());
    assert!(station.is_on() && station.engine.config().band == "40m");
    let m = one.engine.guest.mirror().unwrap();
    until("the same on the remote", || m.config().band == "40m" && m.lock().switch.is_on());
    one.engine.guest.end();
    until("the end", || station.lock(|s| s.steered.is_none()));
    assert!(station.is_on(), "it was turned on at the station, and stays on");
    two.steers();
    two.end();
    end(station, one, line);
}

/// Rule 11.
#[test]
fn another_version_does_not_steer() {
    let (station, _, laptop, line) = pair(|_| ());
    for (theirs, update) in [("99.0.0", "Update the program on this PC first"), ("0.1.0", "Update the program on ")] {
        *station.engine.host.version.lock().unwrap() = theirs.into();
        laptop.engine.guest.start();
        until("the answer", || laptop.said().contains(update));
        assert!(laptop.said().contains(theirs) && laptop.engine.guest.mirror().is_none() && station.lock(|s| s.steered.is_none()));
        wait(700);
    }
    *station.engine.host.version.lock().unwrap() = env!("CARGO_PKG_VERSION").into();
    laptop.steers();
    end(station, laptop, line);
}

/// Through a VPN far away: two seconds for every packet, and some get lost.
#[test]
fn a_slow_line_that_loses_packets_still_works() {
    let (station, _, laptop, line) = pair(|_| ());
    line.delay_ms.store(2000, Relaxed);
    line.loses.store(10, Relaxed);
    station.lock(|s| {
        for i in 0..200 {
            let texts: Vec<Heard> = (0..20).map(|k| heard(&format!("CQ K{}{}ABC FN42", k % 10, (b'A' + (i % 26) as u8) as char))).collect();
            s.heard(Mode::Ft8.period_of(now()) - (200 - i) * 15_000, texts, now());
        }
    });
    let start = Instant::now();
    let m = laptop.steers();
    println!("the first screen was there after {:?}", start.elapsed());
    until("all of it", || m.lock().periods.len() == 200);
    let key = |p: &&Vec<u8>| matches!(armchaircopy::remote::wire::read(p), Some(armchaircopy::remote::wire::Packet::Open(Kind::Start, _)));
    let keys = line.seen.lock().unwrap().iter().filter(key).count();
    println!("it asked {keys} times for a key");
    until("the line to be slow", || matches!(laptop.line(), Line::Slow(ms) if (1800..3500).contains(&ms)));
    laptop.act(Act::Sending(true));
    until("sending", || station.is_on());
    laptop.act(Act::CallCq);
    until("the CQ", || m.lock().sequence.step().is_some());
    // Longer than the station allows a remote to be silent, and it is not.
    wait(16_000);
    assert!(station.is_on() && station.lock(|s| s.steered.is_some()));
    until("the time of the station", || (m.now() - now()).abs() < 1000);
    laptop.act(Act::Sending(false));
    until("off", || !station.is_on());
    end(station, laptop, line);
}

#[test]
fn the_sound_for_a_caller_is_on_the_laptop() {
    struct Heard(Arc<AtomicU32>);
    impl Speaker for Heard {
        fn outputs(&mut self) -> (Vec<String>, Option<String>) {
            (vec!["Speakers".into()], Some("Speakers".into()))
        }
        fn play(&mut self, _: &str, _: Vec<f32>) -> anyhow::Result<()> {
            self.0.fetch_add(1, Relaxed);
            Ok(())
        }
    }
    let (station, _, laptop, line) = pair(|_| ());
    let count = Arc::new(AtomicU32::new(0));
    *laptop.engine.speaker.lock().unwrap() = Box::new(Heard(count.clone()));
    laptop.engine.change(|c| c.bell.on = true);
    laptop.steers();
    station.lock(|s| s.heard(Mode::Ft8.period_of(now()) - 15_000, vec![heard("PA0BWL W9XYZ EN37")], now()));
    until("the sound", || count.load(Relaxed) == 1);
    wait(800);
    assert_eq!(count.load(Relaxed), 1);
    end(station, laptop, line);
}
