//! The whole program without its window. Nothing here leaves this PC: other programs and PSK Reporter are
//! pretend ones on 127.0.0.1.

mod made;

use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use armchaircopy::config::{Config, Telling, Texts};
use armchaircopy::engine::{Engine, Fetch, Getting, Options, begin_copy, is_copy_name, settings_of};
use armchaircopy::history::Attempt;
use armchaircopy::log::Entry;
use armchaircopy::message::Message;
use armchaircopy::decoder::{Decode, Late, LookAgain, Rest};
use armchaircopy::mode::Mode;
use armchaircopy::radio::fetched::{Hamlib, URL};
use armchaircopy::sound::bell::Speaker;
use armchaircopy::sound::{Outlet, Said, Source, wav};
use armchaircopy::time::{Ms, now};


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
        let engine = Engine::new(Options { config, test: true, test_port: 47_000, exe: None, spot_server, wspr_server, update_server: None });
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
        self.engine.listen_live(Box::new(Radio(period, made::ft8())));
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
    r.engine.play(vec![made::ft8().into()]);
    r.until("the messages", || !r.engine.lock().periods.is_empty());
    {
        let s = r.engine.lock();
        let p = &s.periods[0];
        assert_eq!(armchaircopy::time::hms(p.at), "12:00:15");
        let cq: Vec<_> = p.heard.iter().filter(|h| matches!(h.message, Message::Cq { .. })).map(|h| h.text.as_str()).collect();
        assert!(p.heard.len() >= 8 && cq.contains(&"CQ PA3XYZ AA11"), "{cq:?}");
        assert!(s.waterfall.rows.len() > 70 && s.level_db.is_some() && !s.switch.is_on());
    }
    // Other programs hear of it, marked as a recording. The map never does.
    let told = all_from(&r.others, 1500);
    assert!(told.iter().any(|(kind, b, _)| *kind == 2 && has(b, "CQ PA3XYZ AA11") && b.last() == Some(&1)));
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
    assert!(got.len() == 1 && has(&got[0].1, "PA0BWL") && has(&got[0].1, "PA3XYZ"), "{}", got.len());
    // After a change of band, sound from before it says nothing about the new band.
    r.engine.choose_frequency(7_074_000);
    r.live(first + 15_000);
    assert!(all_from(&r.map, 2500).is_empty());
    r.end();
}

/// Writes down what it would play, and makes no sound.
struct Silent {
    outputs: Vec<String>,
    played: Arc<Mutex<Vec<(String, usize)>>>,
}

impl Speaker for Silent {
    fn outputs(&mut self) -> (Vec<String>, Option<String>) {
        (self.outputs.clone(), self.outputs.first().cloned())
    }

    fn play(&mut self, device: &str, sound: Vec<f32>) -> anyhow::Result<()> {
        self.played.lock().unwrap().push((device.into(), sound.len()));
        Ok(())
    }
}

#[test]
fn a_caller_is_heard_but_never_on_the_radio() {
    let (radio, own) = ("Speakers (Rig 7000)", "Speakers (Realtek(R) Audio)");
    // How often the sound is there, and where, when these stations call one after the other.
    let ring = |name: &str, outputs: &[&str], change: &dyn Fn(&mut Config), after: &dyn Fn(&Run)| {
        let r = Run::new(name, |c| {
            c.bell.on = true;
            change(c);
        });
        let played = Arc::new(Mutex::new(vec![]));
        *r.engine.speaker.lock().unwrap() = Box::new(Silent { outputs: outputs.iter().map(|o| o.to_string()).collect(), played: played.clone() });
        after(&r);
        let at = Mode::Ft8.period_of(now()) - 60_000;
        for (i, text) in ["CQ K1ABC FN42", "PA0BWL K1ABC FN42", "PA0BWL K1ABC FN42", "PA0BWL W9XYZ EN37"].into_iter().enumerate() {
            let heard = armchaircopy::contact::Heard::new(Decode { text: text.into(), dt: 0.0, hz: 1000.0, snr: -5.0 });
            r.engine.lock().heard(at + i as Ms * 15_000, vec![heard], now());
            r.until("the events", || r.engine.lock().events.is_empty());
            std::thread::sleep(Duration::from_millis(150));
        }
        r.end();
        let all: Vec<(String, usize)> = played.lock().unwrap().drain(..).collect();
        assert!(all.iter().all(|(_, n)| *n > 10_000));
        all.into_iter().map(|(d, _)| d).collect::<Vec<_>>()
    };
    let nothing = |_: &Run| ();
    // Two stations call, one of them twice.
    assert_eq!(ring("bell", &[radio, own], &|c| c.play_device = radio.into(), &nothing), [own, own]);
    assert_eq!(ring("bell-off", &[radio, own], &|c| c.bell.on = false, &nothing), [""; 0]);
    assert_eq!(ring("bell-radio", &[radio], &|c| c.play_device = radio.into(), &nothing), [""; 0]);
    // The user chose the speakers, and later made them the way to the radio.
    let chosen = |c: &mut Config| c.bell.device = own.into();
    assert_eq!(ring("bell-chosen", &[radio, own], &chosen, &nothing), [own, own]);
    assert_eq!(ring("bell-later", &[radio, own], &chosen, &|r| r.engine.change(|c| c.play_device = own.into())), [""; 0]);
    // The radio belongs to the second copy of the program, or to a set of settings that is not in use.
    let second = |r: &Run| Config { play_device: own.into(), ..Config::default() }.save(&settings_of(&r.folder, "Hall")).unwrap();
    assert_eq!(ring("bell-copy", &[own], &chosen, &second), [""; 0]);
    let set = |r: &Run| {
        r.engine.change(|c| {
            c.play_device = own.into();
            c.copy_as("Portable");
            c.play_device.clear();
        })
    };
    assert_eq!(ring("bell-set", &[own], &chosen, &set), [""; 0]);
    // A test run has nothing to play it on.
    let r = Run::new("bell-test", |_| ());
    assert_eq!(r.engine.speaker.lock().unwrap().outputs(), (vec![], None));
    r.end();
}

/// What the deep decode finds is for the user only. The list and the text file have it, and nobody else.
#[test]
fn late_messages_stay_here() {
    let r = Run::new("late", |c| (c.spots, c.deeper, c.texts, c.telling.accept) = (true, true, Texts::One, true));
    let file = made::ft8_with_weak_ones(&r.folder.join("weak"));
    let at = Mode::Ft8.period_of(now()) - 15_000;
    r.engine.listen_live(Box::new(Radio(at, file)));
    r.until("the second look", || r.engine.lock().second.is_some());
    let (late, others): (Vec<String>, Vec<String>) = {
        let s = r.engine.lock();
        let all = &s.periods.iter().find(|p| p.at == at).unwrap().heard;
        println!("{:?}", s.second);
        assert_eq!(s.second.as_ref().unwrap().new, all.iter().filter(|h| h.late).count());
        let texts = |late: bool| all.iter().filter(|h| h.late == late).map(|h| h.text.clone()).collect();
        (texts(true), texts(false))
    };
    println!("{late:?}");
    assert!(!late.is_empty() && others.len() >= 8, "{others:?}");
    let mut told = all_from(&r.others, 1500);
    // Somebody who asks for everything once more gets the same.
    let (_, _, here) = told.iter().find(|(kind, ..)| *kind == 1).unwrap().clone();
    let mut replay = 0xadbc_cbda_u32.to_be_bytes().to_vec();
    replay.extend([0, 0, 0, 2, 0, 0, 0, 7, 0, 0, 0, 13]);
    replay.extend(b"Armchair Copy");
    r.others.send_to(&replay, here).unwrap();
    let again = all_from(&r.others, 1500);
    assert!(again.iter().any(|(kind, b, _)| *kind == 2 && has(b, &others[0])), "the replay came");
    told.extend(again);
    let map = all_from(&r.map, 1500);
    assert!(!map.is_empty());
    for text in &late {
        assert!(!told.iter().any(|(_, b, _)| has(b, text)), "{text} went to another program");
        let call = text.split(' ').nth(1).unwrap();
        assert!(!map.iter().any(|(_, b, _)| has(b, call)), "{call} went on the map");
    }
    let path = r.engine.texts_path(at).unwrap();
    let written = std::fs::read_to_string(path).unwrap();
    for text in late.iter().chain(&others) {
        assert_eq!(written.lines().filter(|l| l.ends_with(&format!(" {text}"))).count(), 1, "{text}\n{written}");
    }
    r.end();
}

/// Another decoder in the place of the second look. It never comes to an end by itself.
struct Another;

impl LookAgain for Another {
    fn look(&mut self, rest: Rest, stop: &(dyn Fn() -> bool + Sync), say: &mut dyn FnMut(Vec<Late>)) -> bool {
        assert_eq!(rest.sound.len(), Mode::Ft8.samples());
        let late = |text: &str| Late { decode: Decode { text: text.into(), dt: 0.1, hz: 700.0, snr: -23.0 }, sure: 20.0 };
        // What is in the list already does not come twice.
        say(vec![late("CQ N0ABC EN34"), late(&rest.heard[0].text)]);
        say(vec![late("CQ N0ABC EN34"), late("CQ N9XYZ EN37")]);
        while !stop() {
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    fn forget(&mut self) {}
}

/// One period, and the next one when somebody says so.
struct OneByOne(Ms, Receiver<()>);

impl Source for OneByOne {
    fn run(self: Box<Self>, out: Outlet) {
        let (mut sound, rate) = wav::read(Path::new(made::ft8())).unwrap();
        sound.resize(rate as usize * 15, 0.0);
        for n in 0.. {
            for (i, s) in sound.chunks(rate as usize / 10).enumerate() {
                if !out.say(Said::Sound { samples: s.to_vec(), rate, end: self.0 + n * 15_000 + (i as Ms + 1) * 100 }) {
                    return;
                }
            }
            if self.1.recv().is_err() {
                return;
            }
        }
    }
}

/// Late messages show as soon as they are found, and what was found stays when it has to stop.
#[test]
fn late_messages_come_one_by_one() {
    let r = Run::new("one-by-one", |c| (c.deeper, c.texts) = (true, Texts::One));
    *r.engine.looks_again.lock().unwrap() = Some(Box::new(Another));
    let first = Mode::Ft8.period_of(now()) - 60_000;
    let (next, wait) = channel();
    r.engine.listen_live(Box::new(OneByOne(first, wait)));
    let heard = |at: Ms, late: bool| -> Vec<String> {
        let s = r.engine.lock();
        s.periods.iter().filter(|p| p.at == at).flat_map(|p| &p.heard).filter(|h| h.late == late).map(|h| h.text.clone()).collect()
    };
    r.until("both", || heard(first, true).len() == 2);
    assert_eq!(heard(first, true), ["CQ N0ABC EN34", "CQ N9XYZ EN37"]);
    assert!(r.engine.lock().second.is_none() && r.engine.is_busy(), "it is still looking");
    let written = || std::fs::read_to_string(r.engine.texts_path(first).unwrap()).unwrap_or_default();
    r.until("the text file", || written().contains("CQ N9XYZ EN37"));
    assert_eq!(written().matches("CQ N0ABC EN34").count(), 1, "{}", written());
    let start = Instant::now();
    next.send(()).unwrap();
    r.until("the next period", || heard(first + 15_000, false).len() >= 8);
    println!("the next period was there after {:?}", start.elapsed());
    let second = r.engine.lock().second.clone().expect("it says that it stopped");
    assert_eq!((second.at, second.new, second.whole), (first, 2, false));
    assert_eq!(heard(first, true).len(), 2, "what was found stays");
    assert_eq!(heard(first, false), heard(first + 15_000, false));
    drop(next);
    r.end();
}

/// The tick on the main screen can change at any moment. The messages that always come are the same, and
/// it counts for each period that is not being read yet.
#[test]
fn the_deep_decode_goes_on_and_off_while_listening() {
    let r = Run::new("on-and-off", |_| ());
    *r.engine.looks_again.lock().unwrap() = Some(Box::new(Another));
    let first = Mode::Ft8.period_of(now()) - 120_000;
    let (next, wait) = channel();
    r.engine.listen_live(Box::new(OneByOne(first, wait)));
    let heard = |n: i64, late: bool| {
        let s = r.engine.lock();
        s.periods.iter().filter(|p| p.at == first + n * 15_000).flat_map(|p| &p.heard).filter(|h| h.late == late).count()
    };
    r.until("the first period", || heard(0, false) >= 8);
    let usual = heard(0, false);
    // On after a period was read: that one stays as it was, and the next one gets it.
    r.engine.change(|c| c.deeper = true);
    next.send(()).unwrap();
    r.until("the late ones", || heard(1, true) == 2);
    assert_eq!((heard(0, true), heard(1, false)), (0, usual));
    // Off while it is looking: it ends at once, and what it found stays.
    assert!(r.engine.is_busy());
    let start = Instant::now();
    r.engine.change(|c| c.deeper = false);
    r.until("the end", || !r.engine.is_busy());
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    assert!(heard(1, true) == 2 && r.engine.lock().second.is_none());
    next.send(()).unwrap();
    r.until("the third period", || heard(2, false) >= 8);
    r.until("rest", || !r.engine.is_busy());
    assert_eq!((heard(2, false), heard(2, true)), (usual, 0));
    // On and off and on again, faster than anything can follow.
    (0..5).for_each(|n| r.engine.change(|c| c.deeper = n % 2 == 0));
    next.send(()).unwrap();
    r.until("late ones again", || heard(3, true) == 2);
    assert_eq!(heard(3, false), usual);
    drop(next);
    r.end();
}

/// While this station sends, the waterfall stands still, unless the user wants otherwise. The messages are read as always.
#[test]
fn the_waterfall_stands_still_while_sending() {
    let r = Run::new("stands-still", |_| ());
    let first = Mode::Ft8.period_of(now()) - 120_000;
    let (next, wait) = channel();
    r.engine.listen_live(Box::new(OneByOne(first, wait)));
    let heard = |n: i64| r.engine.lock().periods.iter().filter(|p| p.at == first + n * 15_000).map(|p| p.heard.len()).sum::<usize>();
    let rows = || r.engine.lock().waterfall.made;
    r.until("the first period", || heard(0) >= 8);
    let usual = (heard(0), rows());
    assert!(usual.1 > 80);
    // Without a radio: what goes out goes nowhere.
    let send = |on: bool| {
        let mut s = r.engine.lock();
        assert!(!s.output.on_air());
        s.set_sending(on, now());
        s.tune(on, now());
        assert_eq!(s.on_air.is_some(), on);
    };
    send(true);
    next.send(()).unwrap();
    r.until("the second period", || heard(1) >= 8);
    assert_eq!((heard(1), rows()), usual, "nothing new in the picture, and every message");
    send(false);
    next.send(()).unwrap();
    r.until("the third period", || heard(2) >= 8);
    let two = rows();
    assert!((2 * usual.1 - 6..=2 * usual.1 + 6).contains(&two), "{two}");
    r.engine.change(|c| c.fall_goes_on = true);
    send(true);
    next.send(()).unwrap();
    r.until("the fourth period", || heard(3) >= 8);
    assert!(rows() > two + 80);
    send(false);
    drop(next);
    r.end();
}

/// On a slow PC the second look ends by itself, and what it found stays.
#[test]
fn the_second_look_ends_after_a_while() {
    let r = Run::new("ends", |c| c.deeper = true);
    *r.engine.looks_again.lock().unwrap() = Some(Box::new(Another));
    let first = Mode::Ft8.period_of(now()) - 60_000;
    let (next, wait) = channel();
    r.engine.listen_live(Box::new(OneByOne(first, wait)));
    r.until("the end", || r.engine.lock().second.is_some());
    let second = r.engine.lock().second.clone().unwrap();
    assert!(second.out_of_time && !second.whole && second.new == 2, "{second:?}");
    assert!((Duration::from_secs(8)..Duration::from_secs(10)).contains(&second.took), "{second:?}");
    drop(next);
    r.end();
}

/// The next period comes first. The second look stops for it, and says so.
#[test]
fn the_second_look_never_keeps_the_next_period_waiting() {
    let run = |deeper: bool| {
        let r = Run::new(if deeper { "stops" } else { "alone" }, |c| c.deeper = deeper);
        let first = Mode::Ft8.period_of(now()) - 120_000;
        // Much faster than real: the periods come as fast as the sound can be read.
        let start = Instant::now();
        r.engine.listen_live(Box::new(Fast(first, 6)));
        r.until("the last period", || r.engine.lock().periods.iter().any(|p| p.at == first + 5 * 15_000));
        let took = start.elapsed();
        if deeper {
            let before = r.engine.lock().second.clone().expect("it says that it stopped");
            assert!(!before.whole && before.at < first + 5 * 15_000, "{before:?}");
            r.until("the second look at the last one", || r.engine.lock().second.as_ref().is_some_and(|s| s.at == first + 5 * 15_000 && s.whole));
        }
        let s = r.engine.lock();
        let all: Vec<Vec<String>> = s.periods.iter().map(|p| p.heard.iter().filter(|h| !h.late).map(|h| h.text.clone()).collect()).collect();
        assert_eq!(s.second.is_some(), deeper);
        drop(s);
        r.end();
        (all, took)
    };
    let (without, a) = run(false);
    let (with, b) = run(true);
    println!("six periods took {a:?} alone, and {b:?} with the second look");
    assert_eq!(without, with);
    assert!(with.len() == 6 && b < a + Duration::from_secs(3));
}

/// The same recording again and again, without waiting.
struct Fast(Ms, i64);

impl Source for Fast {
    fn run(self: Box<Self>, out: Outlet) {
        let (mut sound, rate) = wav::read(Path::new(made::ft8())).unwrap();
        sound.resize(rate as usize * 15, 0.0);
        for n in 0..self.1 {
            for (i, s) in sound.chunks(rate as usize / 10).enumerate() {
                if !out.say(Said::Sound { samples: s.to_vec(), rate, end: self.0 + n * 15_000 + (i as Ms + 1) * 100 }) {
                    return;
                }
            }
        }
        while !out.stopped() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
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
        r.engine.listen_live(Box::new(Radio(period, made::wspr())));
        r.until("the messages", || r.engine.lock().periods.iter().any(|p| p.at == period && !p.heard.is_empty()));
        let mut got = vec![];
        while let Ok(line) = asked.recv_timeout(Duration::from_secs(if wanted && got.len() < 6 { 15 } else { 3 })) {
            got.push(line);
        }
        assert_eq!(got.len(), if wanted { 6 } else { 0 }, "{got:?}");
        if wanted {
            let one = got.iter().find(|l| l.contains("tcall=K1ABC")).unwrap();
            for word in ["GET /post?function=wspr&", "tgrid=FN42&dbm=37&", "rcall=PA0BWL&rgrid=AA00"] {
                assert!(one.contains(word), "{one}");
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
    let (_, line, from) = told.iter().find(|(k, b, _)| *k == 2 && has(b, "CQ PA3XYZ AA11")).unwrap();
    // A click in GridTracker sends back the same line, without what comes before the time and after the text.
    let start = 12 + 4 + "Armchair Copy".len() + 1;
    let end = line.windows(14).position(|w| w == b"CQ PA3XYZ AA11").unwrap() + 14;
    let reply = Bytes::new(4, "Armchair Copy").add(&line[start..end]).add(&[0, 0]);
    let ask = |b: &Bytes| _ = r.others.send_to(&b.0, from).unwrap();
    let with = || r.engine.lock().sequence.with().map(|w| w.call.clone());
    ask(&reply);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(with(), None, "nobody may ask before the user allows it");
    r.engine.change(|c| c.telling.accept = true);
    ask(&reply);
    r.until("the answer", || with().as_deref() == Some("PA3XYZ"));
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

    r.engine.fetch(Fetch::Sample(Mode::Ft8), web(std::fs::read(made::ft8()).unwrap()));
    r.until("the messages", || r.engine.lock().periods.iter().any(|p| p.heard.len() >= 8));
    assert!(r.engine.config().mode == Mode::Ft8 && note().contains("makers of that mode"), "{}", note());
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
    let two = Engine::new(Options { config: config.clone(), test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server: None });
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
    // Whom one called, the other knows too. That is in a file of its own, and the log stays as it was.
    let log = std::fs::read(folder.join("armchaircopy-log.adi")).unwrap();
    assert!(!folder.join("armchaircopy-contacts.db").exists());
    one.engine.lock().history.add(Attempt { times: 6, ..Attempt::new("JA1XYZ", "20m", "FT8", now()) }).unwrap();
    one.until("the list", || two.lock().history.all.iter().any(|a| a.call == "JA1XYZ" && a.times == 6));
    assert!(folder.join("armchaircopy-contacts.db").exists());
    assert_eq!(std::fs::read(folder.join("armchaircopy-log.adi")).unwrap(), log);
    assert_eq!(one.engine.other_copies(), ["Hall"]);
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

/// A server on this PC that gives these bytes to everyone.
fn server(bytes: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/hamlib.zip", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let _ = s.read(&mut [0; 2000]);
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).as_bytes());
            let _ = s.write_all(&bytes);
        }
    });
    url
}

#[test]
fn another_file_than_hamlib_is_not_kept() {
    let run = Run::new("not-hamlib", |_| {});
    let before = std::fs::read_dir(&run.folder).unwrap().count();
    run.engine.get_hamlib(server(b"<html>Sign in first</html>".to_vec()));
    run.until("the file", || run.engine.getting() != Getting::Busy);
    assert_eq!(run.engine.getting(), Getting::Failed("this is not the file that it should be".into()));
    assert_eq!((run.engine.hamlib(), run.engine.hamlibs.load(Relaxed)), (Hamlib::Missing, 0));
    assert_eq!(std::fs::read_dir(&run.folder).unwrap().count(), before);
}

/// ARMCHAIR_HAMLIB_ZIP is the zip file on this PC, or the word "real" for the one on the internet.
#[test]
#[ignore = "needs the zip file of Hamlib"]
fn hamlib_is_fetched_checked_and_mended() {
    let from = std::env::var("ARMCHAIR_HAMLIB_ZIP").expect("ARMCHAIR_HAMLIB_ZIP is not set");
    let url = if from == "real" { URL.into() } else { server(std::fs::read(from).unwrap()) };
    let run = Run::new("hamlib", |_| {});
    let get = |n| {
        run.engine.get_hamlib(url.clone());
        run.until("Hamlib", || run.engine.getting() != Getting::Busy && run.engine.hamlibs.load(Relaxed) == n || matches!(run.engine.getting(), Getting::Failed(_)));
        assert_eq!(run.engine.getting(), Getting::No);
        let Hamlib::Whole(rigctld) = run.engine.hamlib() else { panic!("not whole") };
        assert!(armchaircopy::radio::hamlib::models(&rigctld).unwrap().len() > 200);
        rigctld
    };
    let rigctld = get(1);
    // Half a file, as after a full disk. Then one that is gone.
    let library = rigctld.with_file_name("libhamlib-4.dll");
    let bytes = std::fs::read(&library).unwrap();
    std::fs::write(&library, &bytes[..bytes.len() / 2]).unwrap();
    assert_eq!(run.engine.hamlib(), Hamlib::Damaged);
    get(2);
    std::fs::remove_file(rigctld.with_file_name("libusb-1.0.dll")).unwrap();
    assert_eq!(run.engine.hamlib(), Hamlib::Damaged);
    get(3);
    assert!(!std::fs::read_dir(&run.folder).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains(".part") || f.file_name().to_string_lossy().contains("unpacking")));
}

/// Newer versions come from GitHub and nowhere else. Only a trial build can be told another place.
#[test]
fn the_real_program_cannot_be_sent_elsewhere_for_updates() {
    let exe = env!("CARGO_BIN_EXE_armchaircopy");
    let run = |args: &[&str]| std::process::Command::new(exe).args(args).output().unwrap();
    let version = String::from_utf8(run(&["--version"]).stdout).unwrap();
    // With --version it never opens a window, whatever it thinks of the rest.
    let told = run(&["--update-server", "http://127.0.0.1:9", "--version"]);
    let trial = cfg!(feature = "trial");
    assert_eq!(told.status.success(), trial, "{told:?}");
    assert_eq!(version.trim().ends_with(" trial"), trial);
    assert!(trial || String::from_utf8_lossy(&told.stderr).contains("--update-server"));
}
