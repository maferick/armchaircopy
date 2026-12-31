mod samples_here;

use std::time::{Duration, Instant};

use armchaircopy::decoder::{Ask, Decode, Decoder, Deeper, Depth, Ft8Lib, LookAgain, Own, RATE, Slow};
use armchaircopy::mode::Mode;
use armchaircopy::tones::sound_of;

/// Noise that is the same in every run, with an average power of 1.
struct Noise(u64);

impl Noise {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn next(&mut self) -> f32 {
        ((-2.0 * self.uniform().max(1e-300).ln()).sqrt() * (std::f64::consts::TAU * self.uniform()).cos()) as f32
    }
}

const PERIOD: usize = Mode::Ft8.samples();

fn both() -> [Box<dyn Decoder>; 2] {
    [Box::new(Own::patient()), Box::new(Ft8Lib::new())]
}

fn ask(mode: Mode, depth: Depth) -> Ask {
    Ask { mode, depth, ..Ask::default() }
}

/// A period with these messages: text, seconds late, frequency, dB.
fn period(mode: Mode, messages: &[(&str, f32, f32, f32)], seed: u64) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut out: Vec<f32> = (0..mode.samples()).map(|_| noise.next()).collect();
    for (text, dt, hz, snr) in messages {
        let power = 10f32.powf(snr / 10.0) * 2500.0 / 6000.0;
        let start = ((mode.starts_ms() as f32 / 1000.0 + dt) * RATE as f32) as isize;
        for (i, s) in sound_of(mode, text, *hz as f64, RATE).unwrap().iter().enumerate() {
            if let Some(o) = usize::try_from(start + i as isize).ok().and_then(|i| out.get_mut(i)) {
                *o += s * (2.0 * power).sqrt();
            }
        }
    }
    out.iter_mut().for_each(|s| *s *= 0.02);
    out
}

fn show(found: &[Decode]) {
    for d in found {
        println!("{:>4.0} dB {:>+5.2} s {:>5.0} Hz  {}", d.snr, d.dt, d.hz, d.text);
    }
}

#[test]
fn hears_what_the_program_sends() {
    let sent = [
        ("CQ PA0BWL AA00", 0.0, 400.0, 0.0),
        ("K1ABC PA0BWL -12", 1.3, 753.0, -10.0),
        ("PA0BWL K1ABC R-07", -1.0, 1202.4, -15.0),
        ("K1ABC PA0BWL RR73", 0.4, 1650.0, 15.0),
        ("PA0BWL K1ABC 73", 0.1, 2201.7, -5.0),
        ("CQ DX G4ABC/P IO91", 0.0, 2600.0, -5.0),
    ];
    for mut decoder in both() {
        let mut total = 0.0;
        let found = decoder.decode(&period(Mode::Ft8, &sent, 1234567), &ask(Mode::Ft8, Depth::Normal));
        show(&found);
        for (text, dt, hz, snr) in sent {
            let d = found.iter().find(|d| d.text == text).unwrap_or_else(|| panic!("{text} not found"));
            assert!((d.dt - dt).abs() < 0.03 && (d.hz - hz).abs() < 1.0 && (d.snr - snr).abs() < 2.0, "{d:?}");
            total += d.snr - snr;
        }
        assert_eq!(found.len(), sent.len());
        assert!((total / sent.len() as f32).abs() < 1.0, "strength is off by {total} dB in all");
    }
}

#[test]
fn noise_and_silence_give_nothing() {
    for mut d in both() {
        for (seed, mode) in (1..20).flat_map(|s| Mode::QUICK.map(|m| (s, m))) {
            assert_eq!(d.decode(&period(mode, &[], seed * 7919), &ask(mode, Depth::Deep)), []);
        }
        for level in [0.0, 1.0] {
            assert_eq!(d.decode(&vec![level; PERIOD], &ask(Mode::Ft8, Depth::Deep)), []);
        }
    }
}

/// Loud and weak ones, next to each other, and a receiver that turned itself up before they began.
#[test]
fn the_strength_is_right() {
    let sent = [
        ("CQ PA0BWL AA00", 0.8, 400.0, 20.0), ("K1ABC G4XYZ -12", 0.9, 500.0, -14.0), ("PA3XYZ W9ABC EN37", 0.8, 600.0, 20.0),
        ("CQ JA1XYZ PM95", 0.7, 1200.0, 0.0), ("DL1ABC F5XYZ RR73", 0.9, 1700.0, -10.0), ("VK3ABC OZ1XYZ 73", 0.8, 2300.0, 28.0),
    ];
    for loud in [1.0, 10.0, 30.0] {
        let mut sound = period(Mode::Ft8, &sent, 4242);
        sound[1000..14_000].iter_mut().for_each(|s| *s *= loud);
        let found = Own::patient().decode(&sound, &ask(Mode::Ft8, Depth::Deep));
        show(&found);
        for (text, _, _, snr) in sent {
            let d = found.iter().find(|d| d.text == text).unwrap_or_else(|| panic!("{text} not found"));
            assert!((d.snr - snr).abs() < 3.0, "{loud} times as loud before it: {d:?}");
        }
    }
    // Nothing is shown as weaker than what can be read.
    assert!((0..6).all(|n| Own::patient().decode(&period(Mode::Ft8, &[("CQ PA0BWL AA00", 0.0, 900.0, -21.0)], n), &ask(Mode::Ft8, Depth::Deep)).iter().all(|d| d.snr >= -28.0)));
}

/// A sound card or a cable can give anything. That costs a sample, and never the period or the program.
#[test]
fn broken_sound_is_no_disaster() {
    let text = "CQ PA0BWL AA00";
    for mode in ["FT8", "FT4", "JT9A"].map(|name| Mode::from_name(name).unwrap()) {
        let sound = period(mode, &[(text, 0.0, 1200.0, 0.0)], 99);
        let decoders = if mode.is_slow() { vec![Box::new(Slow::patient()) as Box<dyn Decoder>] } else { both().into_iter().collect() };
        for mut d in decoders {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30] {
                let mut sound = sound.clone();
                sound.iter_mut().step_by(9973).for_each(|s| *s = bad);
                let found = d.decode(&sound, &Ask { deeper: true, ..ask(mode, Depth::Deep) });
                assert!(found.iter().any(|f| f.text == text && f.snr.abs() < 3.0), "{mode:?} with {bad}: {found:?}");
            }
            for len in [0, 1, 1920, sound.len() - 1] {
                assert_eq!(d.decode(&sound[..len], &ask(mode, Depth::Deep)), []);
            }
            let too_long = [&sound[..], &[0.0]].concat();
            assert_eq!(d.decode(&too_long, &ask(mode, Depth::Deep)), []);
            for (from_hz, to_hz) in [(5850.0, 6000.0), (5990.0, 9000.0), (1e9, 2e9), (2000.0, 1000.0), (f32::NAN, f32::NAN)] {
                assert_eq!(d.decode(&sound, &Ask { from_hz, to_hz, ..ask(mode, Depth::Deep) }), [], "{from_hz}");
            }
            let found = d.decode(&sound, &Ask { from_hz: -1e9, to_hz: 1e9, ..ask(mode, Depth::Fast) });
            assert!(found.iter().any(|f| f.text == text), "it goes on after that");
        }
    }
}

#[test]
fn hears_ft4_too() {
    let sent = [
        ("CQ PA0BWL AA00", 0.0, 400.0, 0.0),
        ("K1ABC PA0BWL -12", 0.5, 753.0, -8.0),
        ("PA0BWL K1ABC R-07", -0.2, 1202.4, -12.0),
        ("K1ABC PA0BWL RR73", 0.3, 1650.0, 10.0),
    ];
    for mut decoder in both() {
        let found = decoder.decode(&period(Mode::Ft4, &sent, 1234567), &ask(Mode::Ft4, Depth::Deep));
        show(&found);
        for (text, dt, hz, snr) in sent {
            let d = found.iter().find(|d| d.text == text).unwrap_or_else(|| panic!("{text} not found"));
            // Counted from half a second, and from the first real symbol.
            let dt = dt + 0.3 + 0.048 - 0.5;
            assert!((d.dt - dt).abs() < 0.03 && (d.hz - hz).abs() < 3.0 && (d.snr - snr).abs() < 2.5, "{d:?}");
        }
        assert_eq!(found.len(), sent.len());
    }
}

/// A message that begins in the middle, because the user was late.
#[test]
fn the_end_of_a_message_can_be_enough() {
    for mode in Mode::QUICK {
        let whole = period(mode, &[("K1ABC PA0BWL RR73", 0.0, 1500.0, -4.0)], 99);
        let none = period(mode, &[], 99);
        let missing = mode.latest_start() as usize * RATE as usize / 1000;
        let sound: Vec<f32> = none[..missing].iter().chain(&whole[missing..]).copied().collect();
        for mut decoder in both() {
            let found = decoder.decode(&sound, &ask(mode, Depth::Deep));
            assert!(found.iter().any(|d| d.text == "K1ABC PA0BWL RR73"), "{mode:?}: {found:?}");
        }
    }
}

/// A station that was heard two periods ago is found again when it is too weak to read otherwise. But not when
/// the sound comes from another time, and what is not there is not made up.
#[test]
fn our_decoder_remembers_who_it_heard() {
    remembers(Mode::Ft8, -23.0);
    remembers(Mode::Ft4, -19.5);
}

fn remembers(mode: Mode, snr: f32) {
    let loud = period(mode, &[("K1ABC PA0BWL -12", 0.2, 900.0, -10.0)], 7);
    let when = |n: i64| Ask { when: Some(n * mode.period_ms()), ..ask(mode, Depth::Deep) };
    let mut again = 0;
    for seed in 1..=10 {
        let weak = period(mode, &[("K1ABC PA0BWL RR73", 0.2, 900.3, snr)], seed * 31337);
        let mut d = Own::patient();
        assert_eq!(d.decode(&loud, &when(100)).len(), 1);
        assert_eq!(d.decode(&period(mode, &[], seed * 99), &when(102)), []);
        assert_eq!(d.decode(&weak, &ask(mode, Depth::Deep)), [], "from another time");
        let [first, second] = [(); 2].map(|_| d.decode(&weak, &when(102)));
        assert_eq!(first, second, "the same period again");
        assert!(first.iter().all(|f| f.text == "K1ABC PA0BWL RR73"), "{first:?}");
        again += first.len();
    }
    println!("{again} of 10");
    assert!(again >= 7);
}

/// The operator picks another message while the first one is being sent, as some do. The second one counts.
#[test]
fn our_decoder_reads_a_message_that_was_changed_on_the_way() {
    for mode in [Mode::Ft8, Mode::Ft4] {
        let [first, second] = ["K1ABC PA0BWL AA00", "W9XYZ PA0BWL AA00"].map(|text| period(mode, &[(text, 0.0, 1500.0, 0.0)], 5));
        // After about a quarter of it.
        let change = (mode.starts_ms() as f64 / 1000.0 * RATE as f64 + mode.symbol_s() * RATE as f64 * mode.symbols() as f64 * 0.23) as usize;
        let sound: Vec<f32> = first[..change].iter().chain(&second[change..]).copied().collect();
        let found = Own::patient().decode(&sound, &ask(mode, Depth::Deep));
        assert_eq!(found.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["W9XYZ PA0BWL AA00"], "{mode:?}");
    }
}

/// How many of 24 periods give this message, after something was done to the sound.
fn times(text: &str, messages: &[(&str, f32, f32, f32)], change: impl Fn(&mut [f32])) -> usize {
    let one = |seed: u64| {
        let mut sound = period(Mode::Ft8, messages, seed * 7331);
        change(&mut sound);
        let found = Own::patient().decode(&sound, &ask(Mode::Ft8, Depth::Deep));
        assert!(found.iter().all(|d| messages.iter().any(|m| m.0 == d.text)), "{found:?}");
        found.iter().any(|d| d.text == text)
    };
    (1..=24).filter(|seed| one(*seed)).count()
}

/// A loud crack during a few tones must not decide where the message is. Without weighing that: 2 of 24.
#[test]
fn a_crack_does_not_spoil_the_place() {
    let crack = |sound: &mut [f32]| {
        let mut noise = Noise(4711);
        let from = (0.5 + 36.0 * 0.16 + 0.4) * RATE as f32;
        sound[from as usize..][..RATE as usize / 5].iter_mut().for_each(|s| *s += noise.next());
    };
    let n = times("K1ABC PA0BWL -12", &[("K1ABC PA0BWL -12", 0.13, 1234.0, -18.5)], crack);
    println!("{n} of 24");
    assert!(n >= 18);
}

/// Two stations at the same moment and nearly the same frequency: the second one is there when the first is gone.
/// Without looking there again: 0 of 24.
#[test]
fn looks_again_where_a_station_was() {
    let sent = [("CQ G4ABC IO91", 0.1, 1500.0, 5.0), ("K1ABC PA0BWL -12", 0.12, 1501.0, -6.0)];
    let n = times(sent[1].0, &sent, |_| ());
    println!("{n} of 24");
    assert!(n >= 20);
}

/// Stations with a clock that is far off, further than WSJT-X looks.
#[test]
fn a_clock_that_is_far_off() {
    let sent = [("CQ G4ABC IO91", -2.55, 600.0, -8.0), ("CQ PA0BWL AA00", 2.8, 1200.0, -8.0), ("CQ K1ABC FN42", 3.1, 1800.0, -5.0)];
    let found = Own::patient().decode(&period(Mode::Ft8, &sent, 31), &ask(Mode::Ft8, Depth::Deep));
    show(&found);
    assert!(found.len() == 3 && sent.iter().all(|s| found.iter().any(|d| d.text == s.0 && (d.dt - s.1).abs() < 0.05)));
}

/// It knows the call signs of the contact of now.
#[test]
fn our_decoder_uses_what_it_knows() {
    let count = |me: &str| {
        let ask = Ask { me: me.into(), them: Some("K1ABC".into()), ..ask(Mode::Ft8, Depth::Deep) };
        let one = |seed: u64| Own::patient().decode(&period(Mode::Ft8, &[("PA0BWL K1ABC R-07", 0.1, 1234.0, -22.5)], seed * 4242), &ask);
        (1..=60).flat_map(one).inspect(|d| assert_eq!(d.text, "PA0BWL K1ABC R-07")).count()
    };
    let (knowing, not) = (count("PA0BWL"), count(""));
    println!("{knowing} and {not} of 60");
    assert!(knowing > not);
}

/// Stations call CQ and are heard well. Half a minute later each answers somebody, much weaker: `to` says whom. Gives how many of
/// those answers were read, and every line that nobody sent. The program knows its own call sign, PA0BWL.
fn answers(mode: Mode, snr: f32, runs: u64, to: impl Fn(&str) -> String) -> (usize, Vec<String>) {
    let mut dice = Noise(20_261_230);
    let mut decoder = Own::patient();
    let (mut right, mut wrong) = (0, vec![]);
    for run in 0..runs {
        let mut call = |first: &str| {
            let letters: String = (0..3).map(|_| (b'A' + (dice.uniform() * 26.0) as u8) as char).collect();
            format!("{first}{}{letters}", (dice.uniform() * 10.0) as u8)
        };
        let stations: Vec<(String, String)> = ["DL", "PA", "OK", "SP", "F", "G", "K", "W", "JA", "VK"].iter().map(|p| (call(p), to(&call("ON")))).collect();
        let hz = |i: usize| 400.0 + 250.0 * i as f32 + run as f32;
        let calling: Vec<String> = stations.iter().map(|(who, _)| format!("CQ {who}")).collect();
        let answer: Vec<String> = stations.iter().enumerate().map(|(i, (who, to))| format!("{to} {who} -{:02}", i + run as usize % 10 + 1)).collect();
        // So long after the ones before that those are forgotten.
        let first = run as i64 * 1000;
        for (n, texts, snr) in [(0, &calling, -5.0), (2, &answer, snr)] {
            let messages: Vec<(&str, f32, f32, f32)> = texts.iter().enumerate().map(|(i, t)| (t.as_str(), 0.1, hz(i), snr)).collect();
            let sound = period(mode, &messages, run * 977 + n as u64 + 1);
            let ask = Ask { me: "PA0BWL".into(), when: Some((first + n) * mode.period_ms()), ..ask(mode, Depth::Deep) };
            for d in decoder.decode(&sound, &ask) {
                match texts.contains(&d.text) {
                    true => right += usize::from(n == 2),
                    false => wrong.push(format!("{} at {:.0} Hz, sent: {texts:?}", d.text, d.hz)),
                }
            }
        }
    }
    (right, wrong)
}

/// The program knows many call signs, and none of these stations calls one of them. It must not fill one in.
#[test]
fn a_known_call_sign_is_not_filled_in_for_a_stranger() {
    for (mode, snr) in [(Mode::Ft8, -22.5), (Mode::Ft4, -18.5)] {
        let (right, wrong) = answers(mode, snr, 30, |stranger| stranger.into());
        println!("{}: {right} of 300 read", mode.name());
        assert!(right > 10 && wrong.is_empty(), "{right} {wrong:#?}");
    }
}

/// And those who do call the user are read just as weak as that, and weaker.
#[test]
fn an_answer_to_the_user_is_read_when_it_is_weak() {
    for (mode, snr, least) in [(Mode::Ft8, -24.5, 160), (Mode::Ft4, -20.5, 160)] {
        let (right, wrong) = answers(mode, snr, 20, |_| "PA0BWL".into());
        println!("{}: {right} of 200 read", mode.name());
        assert!(right >= least && wrong.is_empty(), "{right} {wrong:#?}");
    }
}

/// What our own decoder finds in the recording of WSJT-X, against the 21 messages of WSJT-X itself.
#[test]
fn our_decoder_finds_as_much_as_wsjtx() {
    let Some(found) = found_in("210703_133430", &mut Own::patient(), &ask(Mode::Ft8, Depth::Deep)) else { return };
    assert_eq!(found.len(), 21);
}

/// The same for FT4: 19 messages, two of them above 3100 Hz.
#[test]
fn our_decoder_finds_as_much_ft4_as_wsjtx() {
    let Some(found) = found_in("000000_000002", &mut Own::patient(), &Ask { to_hz: 4000.0, ..ask(Mode::Ft4, Depth::Deep) }) else { return };
    assert_eq!(found.len(), 19);
}

fn recording(name: &str, mode: Mode, depth: Depth) -> Option<Vec<String>> {
    found_in(name, &mut Ft8Lib::new(), &ask(mode, depth))
}

fn found_in(name: &str, decoder: &mut dyn Decoder, ask: &Ask) -> Option<Vec<String>> {
    let mut wav = hound::WavReader::open(samples_here::sample(&format!("{name}.wav"))?).unwrap();
    assert_eq!((wav.spec().sample_rate, wav.spec().channels), (RATE, 1));
    let mut sound: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    sound.resize(ask.mode.samples(), 0.0);
    let start = std::time::Instant::now();
    let found = decoder.decode(&sound, ask);
    println!("{name} {:?}: {} messages in {:.0?}", ask.depth, found.len(), start.elapsed());
    show(&found);
    Some(found.into_iter().map(|d| d.text).collect())
}

/// WSJT-X's own FT8 sample recording. These are all messages that ft8_lib finds in it at its first look.
#[test]
fn finds_these_messages_in_the_recording_of_wsjtx() {
    let read = |depth| recording("210703_133430", Mode::Ft8, depth);
    let (Some(fast), Some(texts), Some(deep)) = (read(Depth::Fast), read(Depth::Normal), read(Depth::Deep)) else { return };
    for must in [
        "N1PJT HB9CQK -10",
        "K1JT HA0DU KN07",
        "N1JFU EA6EE R-07",
        "A92EE F5PSR -14",
        "CQ F5RXL IN94",
        "WM3PEN EA6VQ -09",
        "W1FC F5BZB -08",
        "XE2X HA2NP RR73",
    ] {
        assert!(texts.contains(&must.into()) && deep.contains(&must.into()), "{must} is missing from {texts:?}");
    }
    assert!(fast.len() >= 6 && deep.len() > texts.len(), "{} {} {}", fast.len(), texts.len(), deep.len());
}

#[test]
fn finds_messages_in_the_ft4_recording_of_wsjtx() {
    let read = |depth| recording("000000_000002", Mode::Ft4, depth);
    let (Some(normal), Some(deep)) = (read(Depth::Normal), read(Depth::Deep)) else { return };
    assert!(deep.len() >= normal.len() && normal.len() >= 5, "{} {}", normal.len(), deep.len());
}

/// Stations so weak that the tones alone do not give the message any more, but a short list with the right one in it.
#[test]
fn the_list_reads_weaker_stations() {
    let texts = ["CQ K1ABC FN42", "G4ABC PA3XYZ JO22", "W9XYZ DL1ABC -15", "CQ DX JA1XYZ PM95", "K1ABC F5XYZ R-08", "CQ VK3ABC QF22", "SM5XYZ OK1ABC RR73", "EA3ABC ON4XYZ 73"];
    for (mode, snr, least) in [(Mode::Ft8, -21.0, 44), (Mode::Ft4, -17.8, 38)] {
        let mut read = 0;
        for i in 0..8 {
            let sent: Vec<_> = texts.iter().enumerate().map(|(k, t)| (*t, 0.05 * k as f32, 350.0 + 310.0 * k as f32 + 0.7 * i as f32, snr)).collect();
            // A new decoder each time: nothing is known yet.
            let found = Own::patient().decode(&period(mode, &sent, 90_000 + i), &ask(mode, Depth::Deep));
            assert!(found.iter().all(|d| texts.contains(&&*d.text)), "{found:?}");
            read += found.len();
        }
        println!("{mode:?}: {read} of 64");
        assert!(read >= least, "{mode:?}: {read} of 64");
    }
}

/// Stations that are there every half minute, at the limit of the ordinary look and below it.
fn weak(turn: usize) -> Vec<(&'static str, f32, f32, f32)> {
    let all = [
        ("CQ K1ABC FN42", 0.1, 400.0, -22.5),
        ("CQ G4ABC/P IO91", 0.3, 700.0, -22.0),
        ("CQ DX GM4ABC IO85", -0.2, 1000.0, -23.0),
        ("CQ PA3XYZ AA11", 0.0, 1300.0, -21.0),
        ("CQ W9XYZ EN37", 0.2, 1600.0, -12.0),
        ("CQ KA1ABC FN42", 0.5, 1900.0, -23.5),
        ("CQ JA1XYZ PM95", 0.1, 2200.0, -24.0),
        ("CQ VK3ABC QF22", 0.4, 2500.0, -24.0),
    ];
    if turn.is_multiple_of(2) { all.to_vec() } else { vec![("K1ABC W9XYZ -15", 0.0, 800.0, -10.0)] }
}

const FIRST: i64 = 1_800_000_000_000;

#[test]
fn the_deep_decode_changes_nothing_about_the_others() {
    let (mut off, mut on, mut deeper) = (Own::patient(), Own::patient(), Deeper::new());
    let mut late = vec![];
    for turn in 0..6 {
        let sound = period(Mode::Ft8, &weak(turn), 77 + turn as u64);
        let usual = Ask { when: Some(FIRST + turn as i64 * 15_000), ..ask(Mode::Ft8, Depth::Deep) };
        assert!(!usual.deeper, "it is off unless somebody asks for it");
        let without = off.decode(&sound, &usual);
        assert!(off.rest().is_none(), "nothing is kept when it is off");
        let with = on.decode(&sound, &Ask { deeper: true, ..usual });
        assert_eq!(without, with);
        let (more, whole) = deeper.all(on.rest().unwrap(), &|| false);
        assert!(on.rest().is_none() && whole);
        for l in more {
            assert!(l.sure >= 10.0 && with.iter().all(|d| d.text != l.decode.text), "{l:?}");
            assert!(weak(turn).iter().any(|w| w.0 == l.decode.text && (w.2 - l.decode.hz).abs() < 1.0), "{l:?} was never sent");
            late.push((turn, l.decode.text));
        }
    }
    println!("{late:?}");
    // By adding up repeats, the third time nearly everything can be read.
    assert!(late.len() >= 8 && late.iter().filter(|(t, _)| *t == 4).count() >= 4, "{late:?}");
    // Other modes have no deep decode.
    on.decode(&period(Mode::Ft4, &[], 5), &Ask { deeper: true, ..ask(Mode::Ft4, Depth::Deep) });
    assert!(on.rest().is_none());
}

/// In a conversation only the call signs stay the same. They help to read what comes next, and nothing old comes out again.
#[test]
fn the_deep_decode_follows_weak_conversations() {
    let pairs = ["K1ABC G4XYZ", "PA3XYZ W9ABC", "JA1XYZ DL1ABC", "VK3ABC F5XYZ", "OZ1ABC SM5XYZ", "EA3ABC I2XYZ", "ON4ABC SP3XYZ", "OK1ABC YO3XYZ"];
    let sent = |turn: i64| -> Vec<(String, f32, f32, f32)> {
        let says = ["-15", "RR73", "73"];
        // The last time half of them are silent.
        let there = |i: usize| turn % 2 == 0 && (turn < 4 || i.is_multiple_of(2));
        (0..pairs.len()).filter(|i| there(*i)).map(|i| (format!("{} {}", pairs[i], says[turn as usize / 2]), 0.1 * i as f32, 400.0 + 300.0 * i as f32, -23.0)).collect()
    };
    let (mut d, mut deeper) = (Own::patient(), Deeper::new());
    let mut read = [0; 3];
    for turn in 0..5 {
        let now = sent(turn);
        let messages: Vec<(&str, f32, f32, f32)> = now.iter().map(|m| (&*m.0, m.1, m.2, m.3)).collect();
        let sound = period(Mode::Ft8, &messages, 4000 + turn as u64);
        let mut all: Vec<String> = d.decode(&sound, &Ask { deeper: true, when: Some(FIRST + turn * 15_000), ..ask(Mode::Ft8, Depth::Deep) }).into_iter().map(|d| d.text).collect();
        all.extend(deeper.all(d.rest().unwrap(), &|| false).0.into_iter().map(|l| l.decode.text));
        for text in &all {
            assert!(now.iter().any(|m| m.0 == *text), "{text} was not sent in turn {turn}");
        }
        read[turn as usize / 2] += all.len();
    }
    println!("{read:?}");
    assert!(read[1] >= 6 && read[2] == 4, "{read:?}");
}

#[test]
fn the_deep_decode_finds_nothing_in_noise_and_silence() {
    let (mut d, mut deeper) = (Own::patient(), Deeper::new());
    let mut look = |sound: &[f32], i: i64| {
        d.decode(sound, &Ask { deeper: true, when: Some(FIRST + i * 30_000), ..ask(Mode::Ft8, Depth::Deep) });
        deeper.all(d.rest().unwrap(), &|| false).0
    };
    for i in 0..12 {
        assert_eq!(look(&period(Mode::Ft8, &[], 7919 * (i as u64 + 1)), i), []);
    }
    for level in [0.0, 1.0] {
        assert_eq!(look(&vec![level; PERIOD], 20), []);
    }
}

#[test]
fn the_deep_decode_stops_when_it_has_to() {
    let (mut d, mut deeper) = (Own::patient(), Deeper::new());
    let sound = period(Mode::Ft8, &weak(0), 78);
    let asked = Ask { deeper: true, when: Some(FIRST), ..ask(Mode::Ft8, Depth::Deep) };
    for ms in [0, 20, 60] {
        d.decode(&sound, &asked);
        let start = Instant::now();
        let (_, whole) = deeper.all(d.rest().unwrap(), &|| start.elapsed() >= Duration::from_millis(ms));
        let over = start.elapsed().saturating_sub(Duration::from_millis(ms));
        println!("told to stop after {ms} ms, and ready {over:?} later");
        assert!(!whole && over < Duration::from_millis(1500), "{over:?}");
    }
}
