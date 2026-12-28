//! The whole program without its window. Nothing here leaves this PC: other programs and PSK Reporter are
//! pretend ones on 127.0.0.1.

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use armchaircopy::config::{Config, Telling};
use armchaircopy::engine::{Engine, Options};
use armchaircopy::message::Message;
use armchaircopy::mode::Mode;
use armchaircopy::sound::{Outlet, Said, Source, wav};
use armchaircopy::time::{Ms, now};

const SAMPLE: &str = "test-material/wsjtx-samples/210703_133430.wav";

struct Run {
    folder: PathBuf,
    engine: Arc<Engine>,
    /// Pretend GridTracker and pretend PSK Reporter.
    others: UdpSocket,
    map: UdpSocket,
}

fn listener() -> UdpSocket {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    s
}

impl Run {
    fn new(name: &str, change: impl FnOnce(&mut Config)) -> Run {
        let folder = std::env::temp_dir().join(format!("armchaircopy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (others, map) = (listener(), listener());
        let mut c = Config { locator: "AA00".into(), dial: 14_074_000, ..Config::default() };
        c.telling = Telling { port: others.local_addr().unwrap().port(), ..Telling::default() };
        change(&mut c);
        let config = folder.join("armchaircopy.json");
        c.save(&config).unwrap();
        let spot_server = Some(map.local_addr().unwrap().to_string());
        let engine = Engine::new(Options { config, test: true, test_port: 47_000, exe: None, spot_server });
        engine.run();
        Run { folder, engine, others, map }
    }

    fn until(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(25), "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Hears the recording as if the radio gave it, in this period.
    fn live(&self, period: Ms) {
        self.engine.listen_live(Box::new(Radio(period)));
        self.until("the messages", || self.engine.lock().periods.iter().any(|p| p.at == period && !p.heard.is_empty()));
    }

    fn end(self) {
        self.engine.shut_down();
        std::fs::remove_dir_all(&self.folder).unwrap();
    }
}

struct Radio(Ms);

impl Source for Radio {
    fn run(self: Box<Self>, out: Outlet) {
        let (sound, rate) = wav::read(Path::new(SAMPLE)).unwrap();
        let piece = rate as usize / 10;
        for (i, s) in sound.chunks(piece).enumerate() {
            if !out.say(Said::Sound { samples: s.to_vec(), rate, end: self.0 + (i as Ms + 1) * 100 }) {
                return;
            }
        }
        while !out.stopped() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Everything that came in for a while: the kind of each message, its bytes, and who sent it.
fn all_from(s: &UdpSocket, for_ms: u64) -> Vec<(u32, Vec<u8>, SocketAddr)> {
    let start = Instant::now();
    let mut all = vec![];
    let mut b = [0; 4000];
    while start.elapsed() < Duration::from_millis(for_ms) {
        if let Ok((n, from)) = s.recv_from(&mut b) {
            all.push((u32::from_be_bytes(b[8..12].try_into().unwrap()), b[..n].to_vec(), from));
        }
    }
    all
}

fn has(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

#[test]
fn a_recording_goes_all_the_way_to_the_list() {
    let r = Run::new("program", |c| c.spots = true);
    r.engine.play(vec![SAMPLE.into()]);
    r.until("the messages", || !r.engine.lock().periods.is_empty());
    {
        let s = r.engine.lock();
        let p = &s.periods[0];
        assert_eq!(armchaircopy::time::hms(p.at), "13:34:30");
        let cq: Vec<_> = p.heard.iter().filter(|h| matches!(h.message, Message::Cq { .. })).map(|h| h.text.as_str()).collect();
        assert!(p.heard.len() >= 8 && cq.contains(&"CQ F5RXL IN94"), "{cq:?}");
        assert!(s.waterfall.rows.len() > 70 && s.level_db.is_some() && !s.switch.is_on());
    }
    // Other programs hear of it, marked as a recording. The map never does.
    let told = all_from(&r.others, 1500);
    assert!(told.iter().any(|(kind, b, _)| *kind == 2 && has(b, "CQ F5RXL IN94") && b.last() == Some(&1)));
    assert!(told.iter().any(|(kind, ..)| *kind == 0) && told.iter().any(|(kind, b, _)| *kind == 1 && has(b, "PA0BWL")));
    assert!(all_from(&r.map, 1500).is_empty(), "a recording is never reported");
    r.end();
}

#[test]
fn only_what_is_live_and_wanted_goes_on_the_map() {
    // Off, as it is at the first start.
    let r = Run::new("map-off", |_| ());
    assert!(!Config::default().spots);
    r.live(Mode::Ft8.period_of(now()) - 15_000);
    assert!(all_from(&r.map, 2500).is_empty(), "it is off until the user turns it on");
    r.end();

    let r = Run::new("map-on", |c| c.spots = true);
    let first = Mode::Ft8.period_of(now()) - 15_000;
    r.live(first);
    let got = all_from(&r.map, 2500);
    assert!(got.len() == 1 && has(&got[0].1, "PA0BWL") && has(&got[0].1, "F5RXL"), "{}", got.len());
    // After a change of band, sound from before it says nothing about the new band.
    r.engine.choose_frequency(7_074_000);
    r.live(first + 15_000);
    assert!(all_from(&r.map, 2500).is_empty());
    r.end();
}

/// The bytes of a message to WSJT-X, as its source describes them.
struct Bytes(Vec<u8>);

impl Bytes {
    fn new(kind: u32, to: &str) -> Bytes {
        let mut b = Bytes(0xadbc_cbda_u32.to_be_bytes().into());
        b.0.extend(2u32.to_be_bytes());
        b.0.extend(kind.to_be_bytes());
        b.text(to)
    }

    fn text(mut self, t: &str) -> Bytes {
        self.0.extend((t.len() as u32).to_be_bytes());
        self.0.extend(t.as_bytes());
        self
    }

    fn add(mut self, b: &[u8]) -> Bytes {
        self.0.extend(b);
        self
    }
}

#[test]
fn another_program_can_ask_but_never_switch_sending_on() {
    let r = Run::new("ask", |_| ());
    let period = Mode::Ft8.period_of(now()) - 15_000;
    r.live(period);
    let told = all_from(&r.others, 800);
    let (_, line, from) = told.iter().find(|(k, b, _)| *k == 2 && has(b, "CQ F5RXL IN94")).unwrap();
    // A click in GridTracker sends back the same line, without what comes before the time and after the text.
    let start = 12 + 4 + "Armchair Copy".len() + 1;
    let end = line.windows(13).position(|w| w == b"CQ F5RXL IN94").unwrap() + 13;
    let reply = Bytes::new(4, "Armchair Copy").add(&line[start..end]).add(&[0, 0]);
    let ask = |b: &Bytes| _ = r.others.send_to(&b.0, from).unwrap();
    let with = || r.engine.lock().sequence.with().map(|w| w.call.clone());
    ask(&reply);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(with(), None, "nobody may ask before the user allows it");
    r.engine.change(|c| c.telling.accept = true);
    ask(&reply);
    r.until("the answer", || with().as_deref() == Some("F5RXL"));
    assert!(!r.engine.lock().switch.is_on());
    // A text that has to go out now does not switch it on either.
    ask(&Bytes::new(9, "Armchair Copy").text("TNX 73 GL").add(&[1]));
    r.until("the text", || r.engine.lock().free.is_some());
    assert!(!r.engine.lock().switch.is_on() && r.engine.lock().on_air.is_none());
    // But another program can stop it.
    r.engine.lock().set_sending(true, now());
    assert!(r.engine.lock().switch.is_on());
    ask(&Bytes::new(8, "Armchair Copy").add(&[0]));
    r.until("the stop", || !r.engine.lock().switch.is_on());
    r.end();
}
