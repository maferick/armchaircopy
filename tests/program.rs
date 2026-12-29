//! The whole program without its window. Nothing here leaves this PC: other programs and PSK Reporter are
//! pretend ones on 127.0.0.1.

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use armchaircopy::config::{Config, Telling};
use armchaircopy::engine::{Engine, Fetch, Options, begin_copy, is_copy_name, settings_of};
use armchaircopy::log::Entry;
use armchaircopy::message::Message;
use armchaircopy::mode::Mode;
use armchaircopy::sound::{Outlet, Said, Source, wav};
use armchaircopy::time::{Ms, now};

const SAMPLE: &str = "test-material/wsjtx-samples/210703_133430.wav";
const WSPR: &str = "test-material/wsjtx-samples/150426_0918.wav";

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
        Run::with(name, None, change)
    }

    fn with(name: &str, wspr_server: Option<String>, change: impl FnOnce(&mut Config)) -> Run {
        let folder = std::env::temp_dir().join(format!("armchaircopy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (others, map) = (listener(), listener());
        let mut c = Config { call: "PA0BWL".into(), locator: "AA00".into(), dial: 14_074_000, ..Config::default() };
        c.telling = Telling { port: others.local_addr().unwrap().port(), ..Telling::default() };
        change(&mut c);
        let config = folder.join("armchaircopy.json");
        c.save(&config).unwrap();
        let spot_server = Some(map.local_addr().unwrap().to_string());
        let engine = Engine::new(Options { config, test: true, test_port: 47_000, exe: None, spot_server, wspr_server });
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
        self.engine.listen_live(Box::new(Radio(period, SAMPLE)));
        self.until("the messages", || self.engine.lock().periods.iter().any(|p| p.at == period && !p.heard.is_empty()));
    }

    fn end(self) {
        self.engine.shut_down();
        std::fs::remove_dir_all(&self.folder).unwrap();
    }
}

struct Radio(Ms, &'static str);

impl Source for Radio {
    fn run(self: Box<Self>, out: Outlet) {
        let (sound, rate) = wav::read(Path::new(self.1)).unwrap();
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

    // On, but nobody filled in a call sign.
    let r = Run::new("map-nobody", |c| (c.spots, c.call) = (true, String::new()));
    r.live(Mode::Ft8.period_of(now()) - 15_000);
    assert!(all_from(&r.map, 2500).is_empty(), "nothing goes out without a call sign");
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

/// The same for WSPR and its own website. Here that is a pretend one on this PC.
#[test]
fn wspr_reports_only_when_the_user_wants_it() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://{}/post", l.local_addr().unwrap());
    let (to, asked) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut b = [0; 4000];
            let n = c.read(&mut b).unwrap_or(0);
            let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or_default().to_string();
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 24\r\nConnection: close\r\n\r\n1 out of 1 spot(s) added");
            let _ = to.send(line);
        }
    });
    let site = &site;
    assert!(!Config::default().beacon.report);
    // The last one turned it on, and filled in no call sign.
    for (wanted, call) in [(false, "PA0BWL"), (true, "PA0BWL"), (true, "")] {
        let r = Run::with(&format!("wspr-{wanted}{call}"), Some(site.clone()), |c| {
            c.set_mode(Mode::Wspr);
            // PSK Reporter is for another kind of message.
            (c.spots, c.beacon.report, c.call) = (true, wanted, call.into());
        });
        let wanted = wanted && !call.is_empty();
        let period = Mode::Wspr.period_of(now()) - Mode::Wspr.period_ms();
        r.engine.listen_live(Box::new(Radio(period, WSPR)));
        r.until("the messages", || r.engine.lock().periods.iter().any(|p| p.at == period && !p.heard.is_empty()));
        let mut got = vec![];
        while let Ok(line) = asked.recv_timeout(Duration::from_secs(if wanted && got.len() < 6 { 15 } else { 3 })) {
            got.push(line);
        }
        assert_eq!(got.len(), if wanted { 6 } else { 0 }, "{got:?}");
        if wanted {
            let dj6ol = got.iter().find(|l| l.contains("tcall=DJ6OL")).unwrap();
            for word in ["GET /post?function=wspr&", "tgrid=JO52&dbm=37&", "rcall=PA0BWL&rgrid=AA00"] {
                assert!(dj6ol.contains(word), "{dj6ol}");
            }
        }
        assert!(r.engine.lock().periods.iter().all(|p| p.sent.is_empty()));
        r.end();
    }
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

/// A web server on this PC that gives this file to everybody who asks.
fn web(file: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let _ = c.read(&mut [0; 2000]);
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", file.len());
            let _ = c.write_all(&file);
        }
    });
    url
}

#[test]
fn an_example_is_fetched_once_and_leaves_the_mode_as_it_was() {
    let r = Run::new("example", |c| {
        c.set_mode(Mode::Ft4);
        c.set_dial(14_090_000);
    });
    let note = || r.engine.lock().note.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
    r.engine.fetch(Fetch::Sample(Mode::Ft8), web(b"<html>not a recording</html>".into()));
    r.until("the refusal", || note().contains("not a recording"));
    assert!(!r.folder.join("samples").exists() && r.engine.config().mode == Mode::Ft4);

    r.engine.fetch(Fetch::Sample(Mode::Ft8), web(std::fs::read(SAMPLE).unwrap()));
    r.until("the messages", || r.engine.lock().periods.iter().any(|p| p.heard.len() >= 8));
    assert!(r.engine.config().mode == Mode::Ft8 && note().contains("makers of WSJT-X"), "{}", note());
    // The second time it is there already, so nothing is fetched.
    r.engine.lock().erase();
    r.engine.play_sample(Mode::Ft8);
    r.until("the messages again", || r.engine.lock().periods.iter().any(|p| p.heard.len() >= 8));
    r.engine.back_to_live();
    assert_eq!((r.engine.config().mode, r.engine.config().dial), (Mode::Ft4, 14_090_000));
    r.end();
}

#[test]
fn a_second_copy_has_its_own_settings_and_the_same_log() {
    let one = Run::new("copies", |c| (c.locator, c.radio.port) = ("AA00aa".into(), "COM3".into()));
    let folder = &one.folder;
    begin_copy(folder, "Hall").unwrap();
    let config = settings_of(folder, "Hall");
    let two = Engine::new(Options { config: config.clone(), test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None });
    let c = two.config();
    assert_eq!((c.locator.as_str(), c.radio.port.as_str(), c.telling.name.as_str()), ("AA00aa", "", "Armchair Copy Hall"));
    assert!(c.id != one.engine.config().id, "ShackPatch has to see two programs");
    assert_eq!((one.engine.other_copies(), two.other_copies()), (vec!["Hall".to_string()], vec![]));
    assert!(one.engine.recordings().ends_with("recordings") && two.recordings().ends_with("recordings-Hall"));
    // Making it once more leaves the settings of the copy alone.
    let mut changed = c.clone();
    changed.locator = "BB11".into();
    changed.save(&config).unwrap();
    begin_copy(folder, "Hall").unwrap();
    assert_eq!(Config::load(&config).0.locator, "BB11");
    // What one puts in the log, the other knows.
    two.run();
    one.engine.lock().put_in_log(Entry { call: "K1ABC".into(), band: "20m".into(), mode: "FT8".into(), began: now(), ended: now(), ..Entry::default() }).unwrap();
    one.until("the log", || two.lock().log.has("K1ABC", "20m"));
    two.shut_down();
    for name in ["", "../x", "a-b", "x.y", " x"] {
        assert!(!is_copy_name(name), "{name}");
    }
    one.end();
}

/// A Hound asks a server whether the code of an expedition is right. Here the server is a pretend one.
#[test]
fn the_code_of_an_expedition_is_checked() {
    use armchaircopy::contact::Heard;
    use armchaircopy::contest::Activity;
    use armchaircopy::decoder::Decode;
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    let asked = Arc::new(std::sync::Mutex::new(vec![]));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let mut b = [0; 2000];
            let n = s.read(&mut b).unwrap_or(0);
            let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or_default().to_string();
            let says = if line.contains("/314159.text") { "K8R VERIFIED" } else { "K8R INVALID" };
            seen.lock().unwrap().push(line);
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{says}", says.len()).as_bytes());
        }
    });
    let r = Run::new("proof", |c| {
        c.rules.activity = Activity::Hound;
        c.proof_url = url;
    });
    let hear = |at: Ms, text: &str| {
        let h = Heard::new(Decode { text: text.into(), dt: 0.1, hz: 450.0, snr: -5.0 });
        r.engine.lock().heard(at, vec![h], at + 14_000);
    };
    let at = armchaircopy::time::parse("20261229", "120030").unwrap();
    // Nobody is asked before the user wants it.
    hear(at, "K8R.314159");
    std::thread::sleep(Duration::from_millis(500));
    assert!(asked.lock().unwrap().is_empty());
    r.engine.change(|c| c.proof_ask = true);
    for (i, (code, right)) in [("314159", true), ("271828", false)].into_iter().enumerate() {
        let at = at + (i as Ms + 1) * 30_000;
        hear(at, &format!("K8R.{code}"));
        r.until("the answer", || r.engine.lock().proof.as_ref().is_some_and(|p| p.0 == at));
        assert_eq!(r.engine.lock().proof, Some((at, "K8R".into(), Some(right))));
    }
    let asked = asked.lock().unwrap().clone();
    assert!(asked[0].starts_with("GET /check/K8R/2026-12-29T12:01:00Z/314159.text"), "{asked:?}");
    assert!(!asked.iter().any(|a| a.contains("PA0BWL")), "the server hears nothing about this station");
    r.end();
}
