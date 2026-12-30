//! Hamlib with its own pretend radio. No serial port is opened. Without Hamlib in this folder
//! these tests fail, unless ARMCHAIR_NO_HAMLIB=1 says that they are left out on purpose.

mod hamlib_here;

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use armchaircopy::config::Config;
use armchaircopy::engine::{Engine, Options};
use armchaircopy::mode::Mode;
use armchaircopy::radio::guard::{LONGEST, LONGEST_OF_ALL, Work};
use armchaircopy::time::now;
use armchaircopy::radio::{KeyBy, PRETEND, RadioMode, RadioSettings, Split, hamlib};
use hamlib_here::rigctld;

const EXE: &str = env!("CARGO_BIN_EXE_armchaircopy");

/// The guard tells the radio to receive at once, and says so when it has asked twice.
const SURE: Duration = Duration::from_millis(1000);

fn pretend() -> RadioSettings {
    RadioSettings { model: PRETEND, key_by: KeyBy::Command, ..RadioSettings::default() }
}

fn wait_for(lines: &mut impl Iterator<Item = String>, wanted: &str) -> Instant {
    let line = lines.find(|l| l.starts_with(wanted));
    assert!(line.is_some(), "the guard ended without \"{wanted}\"");
    Instant::now()
}

#[test]
fn the_guard_ends_every_transmission() {
    let Some(rigctld) = rigctld() else { return };
    let work = serde_json::to_string(&Work { settings: pretend(), rigctld }).unwrap();
    let start = || Command::new(EXE).args(["--radio-guard", &work]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();

    let mut guard = start();
    let mut to = guard.stdin.take().unwrap();
    let mut lines = BufReader::new(guard.stdout.take().unwrap()).lines().map_while(Result::ok);
    // The first thing that it does is to make sure.
    wait_for(&mut lines, "receiving");
    wait_for(&mut lines, "good");
    writeln!(to, "transmit 300 1300 0").unwrap();
    let asked = Instant::now();
    let on = wait_for(&mut lines, "transmitting") - asked;
    let off = wait_for(&mut lines, "receiving") - asked;
    println!("asked for 300 to 1300 ms, got {on:.0?} to {off:.0?}");
    assert!(on.as_millis().abs_diff(300) < 100 && (1300..2300).contains(&off.as_millis()));
    // Stopped halfway.
    writeln!(to, "transmit 0 9000 0").unwrap();
    wait_for(&mut lines, "transmitting");
    writeln!(to, "receive").unwrap();
    let asked = Instant::now();
    assert!(wait_for(&mut lines, "receiving") - asked < SURE);
    // Nobody gets more than the longest time.
    writeln!(to, "transmit 0 100000 0").unwrap();
    let on = wait_for(&mut lines, "transmitting");
    let lasted = wait_for(&mut lines, "receiving") - on;
    assert!(lasted < LONGEST + SURE, "{lasted:?}");
    // The slow modes have longer messages, and then the limit is another one.
    writeln!(to, "longest 14800").unwrap();
    writeln!(to, "transmit 0 100000 0").unwrap();
    let on = wait_for(&mut lines, "transmitting");
    let lasted = wait_for(&mut lines, "receiving") - on;
    assert!(lasted > Duration::from_millis(14_600) && lasted < Duration::from_millis(14_800) + SURE, "{lasted:?}");
    for mode in Mode::ALL {
        assert!(Duration::from_secs_f64(mode.lasts_s() + 0.9) < LONGEST_OF_ALL);
    }
    // The program is gone, in the middle of a message.
    writeln!(to, "transmit 0 9000 0").unwrap();
    wait_for(&mut lines, "transmitting");
    let gone = Instant::now();
    drop(to);
    let off = wait_for(&mut lines, "receiving") - gone;
    println!("after the program was gone, the radio received again within {off:.0?}");
    assert!(off < SURE && guard.wait().unwrap().success());
}

/// The radio goes up for the time of a message, and always comes back.
#[test]
fn a_message_with_split() {
    let Some(rigctld) = rigctld() else { return };
    for split in [Split::Fake, Split::Radio] {
        let settings = RadioSettings { split, mode: RadioMode::Usb, ..pretend() };
        let work = serde_json::to_string(&Work { settings, rigctld: rigctld.clone() }).unwrap();
        let mut guard = Command::new(EXE).args(["--radio-guard", &work]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut to = guard.stdin.take().unwrap();
        let mut lines = BufReader::new(guard.stdout.take().unwrap()).lines().map_while(Result::ok);
        writeln!(to, "tune 14074000").unwrap();
        wait_for(&mut lines, "frequency 14074000");
        for shift in [500, -1000] {
            writeln!(to, "transmit 0 400 {shift}").unwrap();
            wait_for(&mut lines, &format!("moved {}", 14_074_000 + shift));
            wait_for(&mut lines, "transmitting");
            wait_for(&mut lines, "receiving");
            let next = lines.find(|l| l.starts_with("frequency") || l.starts_with("trouble")).unwrap();
            assert_eq!(next, "frequency 14074000", "{split:?}");
        }
        // The program is gone halfway. The radio comes back too.
        writeln!(to, "transmit 0 9000 500").unwrap();
        wait_for(&mut lines, "transmitting");
        drop(to);
        wait_for(&mut lines, "receiving");
        assert!(guard.wait().unwrap().success());
    }
}

#[test]
fn the_band_goes_both_ways() {
    let Some(rigctld) = rigctld() else { return };
    let all = hamlib::models(&rigctld).unwrap();
    assert!(all.len() > 250 && all.iter().any(|m| m.name == "Icom IC-7300"), "{}", all.len());

    let folder = std::env::temp_dir().join(format!("armchaircopy-radio-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // The engine looks for Hamlib next to its settings.
    let bin = folder.join("hamlib").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for f in std::fs::read_dir(rigctld.parent().unwrap()).unwrap().flatten() {
        std::fs::copy(f.path(), bin.join(f.file_name())).unwrap();
    }
    let path = folder.join("armchaircopy.json");
    Config { radio: pretend(), band: "40m".into(), ..Config::default() }.save(&path).unwrap();
    let engine = Engine::new(Options { config: path, test: true, test_port: 47_000, exe: Some(EXE.into()), spot_server: None, wspr_server: None, update_server: None });
    engine.run();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(15), "waited too long for {what}: {:?}", engine.radio().unwrap().view());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // The pretend radio starts on 145 MHz, and the program follows it.
    until("the first frequency", &|| engine.config().band == "2m");
    engine.choose_frequency(14_074_000);
    until("the band that was chosen", &|| engine.radio().unwrap().view().frequency == Some(14_074_000));
    assert_eq!(engine.config().band, "20m");
    engine.radio().unwrap().tune(21_074_000).unwrap();
    until("the program to follow the knob", &|| engine.config().band == "15m");
    assert!(engine.radio().unwrap().view().trouble.is_none() && !engine.lock().switch.is_on());
    // WSPR on another band in every period, but not before the period is over.
    engine.choose_mode(Mode::Wspr);
    engine.change(|c| (c.beacon.hop, c.beacon.bands) = (true, vec!["40m".into(), "30m".into()]));
    // The program does that by itself too, by the real clock, in the last seconds of a period. Two clocks would each choose
    // a band of their own, so this waits until that is over.
    while now() - Mode::Wspr.period_of(now()) > 100_000 {
        std::thread::sleep(Duration::from_millis(100));
    }
    let begin = Mode::Wspr.period_of(now());
    for i in 0..3 {
        let period = begin + i * Mode::Wspr.period_ms();
        let was = engine.config().dial;
        engine.hop(period + 60_000);
        assert_eq!(engine.config().dial, was);
        engine.hop(period + 118_000);
        let wanted = if Mode::Wspr.is_even(period) { ("30m", 10_138_700) } else { ("40m", 7_038_600) };
        let c = engine.config();
        assert_eq!((c.band.as_str(), c.dial), wanted);
        until("the band of the next period", &|| engine.radio().unwrap().view().frequency == Some(wanted.1));
    }
    engine.shut_down();
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A radio that is off, or has another cable. Hamlib's own network radio stands in for it, with nobody there.
#[test]
fn a_radio_that_does_not_answer_is_told() {
    let Some(rigctld) = rigctld() else { return };
    let settings = RadioSettings { model: 2, port: "127.0.0.1:9".into(), ..pretend() };
    let work = serde_json::to_string(&Work { settings, rigctld }).unwrap();
    let mut guard = Command::new(EXE).args(["--radio-guard", &work]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut lines = BufReader::new(guard.stdout.take().unwrap()).lines().map_while(Result::ok);
    let line = lines.next().unwrap();
    println!("{line}");
    assert!(line.starts_with("trouble No link to the radio: "));
    drop(guard.stdin.take());
    assert!(guard.wait().unwrap().success());
}
