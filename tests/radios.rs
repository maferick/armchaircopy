//! The guard of the radio and the real rigctld, against pretend radios of four makers that can go wrong. Each
//! test runs with the extra checks on and off. No serial port is opened. Without Hamlib in this folder
//! these tests fail, unless ARMCHAIR_NO_HAMLIB=1 says that they are left out on purpose.

mod hamlib_here;
mod pretend;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use armchaircopy::radio::guard::Work;
use armchaircopy::radio::{KeyBy, RadioMode, RadioSettings, Split};
use hamlib_here::rigctld;
use pretend::{Kind, Pretend};

const S: Duration = Duration::from_secs(1);

struct Guard {
    child: Child,
    to: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Guard {
    fn start(settings: RadioSettings, rigctld: PathBuf) -> Guard {
        let work = serde_json::to_string(&Work { settings, rigctld }).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_armchaircopy"))
            .args(["--radio-guard", &work])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (say, lines) = channel();
        std::thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|l| say.send(l)));
        Guard { to: child.stdin.take(), child, lines }
    }

    fn tell(&mut self, line: &str) {
        writeln!(self.to.as_mut().unwrap(), "{line}").unwrap();
    }

    /// How long until the guard says this, and what it said exactly.
    fn hears(&self, wanted: &str, within: Duration) -> (Duration, String) {
        let start = Instant::now();
        let mut others = vec![];
        while let Ok(line) = self.lines.recv_timeout(within.saturating_sub(start.elapsed())) {
            if line.starts_with(wanted) {
                return (start.elapsed(), line);
            }
            others.push(line);
        }
        panic!("no \"{wanted}\" within {within:?}, but {others:?}");
    }

    /// The program is gone, as when it crashed.
    fn leave(&mut self) {
        self.to = None;
    }

    fn ends(&mut self) {
        self.leave();
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn until(what: &str, within: Duration, done: impl Fn() -> bool) -> Duration {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < within, "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
    start.elapsed()
}

/// Every radio, with and without the extra checks, at the same time.
fn with_all(change: impl Fn(&mut RadioSettings), test: impl Fn(&str, &Pretend, Guard, bool) + Sync) {
    let Some(rigctld) = rigctld() else { return };
    std::thread::scope(|s| {
        for kind in Kind::ALL {
            for plain in [false, true] {
                let radio = Pretend::start(kind);
                let mut settings = RadioSettings { model: kind.model(), port: radio.at.to_string(), key_by: KeyBy::Command, mode: RadioMode::Data, plain, ..RadioSettings::default() };
                change(&mut settings);
                let guard = Guard::start(settings, rigctld.clone());
                let test = &test;
                s.spawn(move || {
                    let name = format!("{kind:?}, extra checks {}", if plain { "off" } else { "on" });
                    guard.hears("good", 25 * S);
                    test(&name, &radio, guard, !plain);
                    let st = radio.state();
                    assert_eq!((st.moved_while_sending, st.mode_while_sending), (0, 0), "{name}");
                });
            }
        }
    });
}

#[test]
fn a_message_and_the_filter_stays() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        let filter = radio.state().filter;
        guard.tell("tune 7074000");
        guard.hears("tuned", 10 * S);
        assert_eq!(radio.state().a, 7_074_000, "{name}");
        let begin = Instant::now();
        guard.tell("transmit 100 1600 0");
        guard.hears("transmitting", 3 * S);
        assert!(radio.state().sends, "{name}");
        until(name, 3 * S, || !radio.state().sends);
        let lasted = begin.elapsed().as_millis();
        assert!(lasted.abs_diff(1600) < 150, "{name}: stopped after {lasted} ms");
        guard.hears("receiving", 5 * S);
        {
            let st = radio.state();
            assert!(!st.sends && st.began == 1, "{name}: {} times", st.began);
            assert_eq!((st.filter, &st.filter_commands), (filter, &vec![]), "{name}");
        }
        guard.ends();
    });
}

#[test]
fn a_stop_that_the_radio_missed() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S);
        radio.state().misses_stops = 1;
        guard.tell("receive");
        let (after, _) = guard.hears("receiving", 8 * S);
        assert!(!radio.state().sends, "{name} says that it receives, and it sends");
        println!("{name}: receives {after:.1?} after a stop that got lost");
        // Now the program is gone at the same moment.
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        radio.state().misses_stops = 1;
        guard.leave();
        let after = until(name, 8 * S, || !radio.state().sends);
        println!("{name}: receives {after:.1?} after the program was gone, with a stop that got lost");
        guard.ends();
    });
}

/// Another message while the stop of the last one is still being checked, as when the user changes a message that has
/// just begun: the radio transmits it, and the stop after that is proven like any other.
#[test]
fn a_message_right_after_a_stop() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        for (n, wait) in [0, 30, 300, 700].into_iter().enumerate() {
            guard.tell("transmit 0 9000 0");
            guard.hears("transmitting", 3 * S);
            std::thread::sleep(S * 7 / 10);
            let before = radio.state().began;
            guard.tell("receive");
            std::thread::sleep(Duration::from_millis(wait));
            guard.tell("transmit 0 9000 0");
            let after = until(name, S, || radio.state().began > before);
            println!("{name}: transmits again {after:.1?} after it was asked, {wait} ms after the stop");
            guard.hears("transmitting", S);
            // It goes on, with the old stop out of the way.
            let start = Instant::now();
            while start.elapsed() < S * 3 / 2 {
                assert!(radio.state().sends, "{name}: it stopped after {:?}, round {n}", start.elapsed());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(guard.lines.try_iter().all(|l| !l.starts_with("careful")), "{name}");
            // Now the stop gets lost.
            radio.state().misses_stops = 1;
            guard.tell("receive");
            guard.hears("receiving", 8 * S);
            assert!(!radio.state().sends, "{name} says that it receives, and it sends");
        }
        guard.ends();
    });
}

/// The same when the radio moves for each message. For the same place it goes on, and for another one it receives first.
#[test]
fn a_moved_message_right_after_a_stop() {
    with_all(|r| r.split = Split::Fake, |name, radio, mut guard, _| {
        for shift in [500, -1000] {
            guard.tell("transmit 0 9000 500");
            guard.hears("transmitting", 5 * S);
            std::thread::sleep(S * 7 / 10);
            guard.tell("receive");
            guard.tell(&format!("transmit 0 9000 {shift}"));
            guard.hears("transmitting", 8 * S);
            let there = 14_074_000u64.saturating_add_signed(shift);
            until(name, S, || radio.now() == (there, true));
            guard.tell("receive");
            guard.hears("receiving", 8 * S);
            assert_eq!(radio.now(), (14_074_000, false), "{name}");
        }
        guard.ends();
    });
}

/// The radio misses the stop, and then refuses to say whether it transmits. Before that it did say so.
#[test]
fn a_radio_that_refuses_to_say() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        let miss = || {
            let mut st = radio.state();
            (st.misses_stops, st.refuses) = (1, true);
        };
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S / 2);
        miss();
        guard.tell("receive");
        until(name, 8 * S, || !radio.state().sends);
        std::thread::sleep(S);
        assert!(guard.lines.try_iter().all(|l| l != "receiving"), "{name}: nobody said that it receives");
        radio.state().refuses = false;
        guard.hears("receiving", 8 * S);
        // The same with the program gone.
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S / 2);
        miss();
        guard.leave();
        let after = until(name, 8 * S, || !radio.state().sends);
        println!("{name}: receives {after:.1?} after the program was gone, with a stop that got lost and no answer");
        radio.state().refuses = false;
        guard.ends();
    });
}

/// The program is gone in the middle of a message, and nothing else goes wrong.
#[test]
fn a_crash_during_a_message() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S);
        guard.leave();
        let after = until(name, 3 * S, || !radio.state().sends);
        let (more, _) = guard.hears("receiving", 3 * S);
        println!("{name}: receives {after:.1?} after a crash, and the guard is sure after {:.1?}", after + more);
        guard.ends();
    });
}

/// It goes on, says so, and says when it is over.
#[test]
fn a_radio_that_does_not_stop() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S / 2);
        radio.state().misses_stops = u32::MAX;
        guard.tell("receive");
        let (_, line) = guard.hears("careful", 12 * S);
        assert!(line.contains("may still be transmitting"), "{name}: {line}");
        assert!(guard.lines.try_iter().all(|l| l != "receiving"), "{name}");
        radio.state().misses_stops = 0;
        guard.hears("receiving", 8 * S);
        guard.hears("calm", S);
        assert!(!radio.state().sends, "{name}");
        guard.ends();
    });
}

/// Another band in the middle of a message, with a stop that gets lost: first receiving, and then tuning.
#[test]
fn another_frequency_during_a_message() {
    with_all(|_| {}, |name, radio, mut guard, _| {
        guard.tell("transmit 0 9000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S / 2);
        radio.state().misses_stops = 1;
        guard.tell("tune 21074000");
        guard.hears("receiving", 8 * S);
        guard.hears("tuned", 8 * S);
        assert_eq!(radio.now(), (21_074_000, false), "{name}");
        guard.hears("frequency 21074000", 5 * S);
        guard.ends();
    });
}

#[test]
fn a_frequency_that_the_radio_missed() {
    with_all(|_| {}, |name, radio, mut guard, extra| {
        radio.state().misses_tunes = 1;
        guard.tell("tune 7074000");
        guard.hears("tuned", 10 * S);
        // Without the check nobody tells the radio again. What it says itself is right in both cases.
        let there = if extra { 7_074_000 } else { 14_074_000 };
        assert_eq!(radio.state().a, there, "{name}");
        guard.hears(&format!("frequency {there}"), 5 * S);
        if extra {
            radio.state().misses_tunes = u32::MAX;
            guard.tell("tune 3573000");
            assert_eq!(guard.hears("careful", 15 * S).1, "careful The radio did not go to 3.5730 MHz. Look at its display.");
            guard.hears("tuned", S);
            radio.state().misses_tunes = 0;
            guard.tell("tune 3573000");
            guard.hears("calm", 5 * S);
            assert_eq!(radio.state().a, 3_573_000, "{name}");
        }
        guard.ends();
    });
}

/// When the radio moves for each message, and does not: nothing goes out in the wrong place.
#[test]
fn a_move_that_the_radio_missed() {
    with_all(|r| r.split = Split::Fake, |name, radio, mut guard, extra| {
        guard.tell("transmit 0 800 500");
        guard.hears("moved 14074500", 5 * S);
        guard.hears("receiving", 8 * S);
        assert_eq!(radio.begins(), (14_074_000, 1), "{name}");
        if extra {
            radio.state().misses_tunes = 3;
            guard.tell("transmit 0 2000 500");
            guard.hears("careful", 8 * S);
            guard.hears("receiving", 8 * S);
            assert_eq!(radio.begins(), (14_074_000, 1), "{name}");
        }
        // The program is gone halfway a message. The radio comes back.
        guard.tell("transmit 0 9000 500");
        guard.hears("transmitting", 5 * S);
        assert_eq!(radio.state().a, 14_074_500, "{name}");
        guard.ends();
        assert_eq!(radio.now(), (14_074_000, false), "{name}");
    });
}

/// The cable is out during a message.
#[test]
fn a_radio_that_goes_silent() {
    with_all(|_| {}, |name, radio, mut guard, extra| {
        guard.tell("transmit 0 13000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(S);
        radio.state().silent = true;
        let (after, line) = guard.hears("trouble", 25 * S);
        println!("{name}: told {after:.1?} after the radio went silent");
        assert!(line.ends_with("It may still be transmitting: look at it."), "{name}: {line}");
        assert!(if extra { after < 5 * S } else { after > 8 * S }, "{name}: {after:?}");
        assert!(radio.state().sends);
        radio.state().silent = false;
        let after = until(name, 20 * S, || !radio.state().sends);
        println!("{name}: receives {after:.1?} after it hears again");
        guard.hears("good", 10 * S);
        guard.ends();
    });
}

#[test]
fn a_radio_that_stops_or_begins_by_itself() {
    with_all(|_| {}, |name, radio, mut guard, extra| {
        guard.tell("transmit 0 5000 0");
        guard.hears("transmitting", 3 * S);
        std::thread::sleep(3 * S / 2);
        radio.state().sends = false;
        if extra {
            let (after, line) = guard.hears("careful", 5 * S);
            assert_eq!(line, "careful The radio stopped transmitting by itself.");
            println!("{name}: told {after:.1?} after the radio stopped");
        }
        guard.hears("receiving", 8 * S);
        // Soon after a message it is still ours. Later it is somebody with a microphone, and nobody stops that.
        radio.state().sends = true;
        until(name, 12 * S, || !radio.state().sends);
        guard.hears("receiving", 2 * S);
        std::thread::sleep(16 * S);
        radio.state().sends = true;
        assert_eq!(guard.hears("careful The radio is transmitting", 8 * S).1, "careful The radio is transmitting, and not for this program.");
        assert!(radio.state().sends, "{name}");
        radio.state().sends = false;
        guard.hears("calm", 5 * S);
        guard.ends();
    });
}
