//! JT65, JT9, JT4 and WSPR: what the program makes is what it reads, and the messages in real recordings.

use std::path::Path;

use armchaircopy::decoder::{Ask, Decode, Decoder, Depth, RATE, Slow, tones_of};
use armchaircopy::mode::{Mode, Wide};
use armchaircopy::sound::{ToRate, wav};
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

/// A period with these messages: text, seconds late, frequency, dB.
fn period(mode: Mode, messages: &[(&str, f32, f32, f32)], seed: u64) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut out: Vec<f32> = (0..mode.samples()).map(|_| noise.next()).collect();
    for (text, dt, hz, snr) in messages {
        let power = 10f32.powf(snr / 10.0) * 2500.0 / 6000.0;
        let start = ((mode.starts_ms() as f32 / 1000.0 + dt) * RATE as f32) as usize;
        for (o, s) in out[start..].iter_mut().zip(sound_of(mode, text, *hz as f64, RATE).unwrap()) {
            *o += s * (2.0 * power).sqrt();
        }
    }
    out.iter_mut().for_each(|s| *s *= 0.02);
    out
}

fn ask(mode: Mode) -> Ask {
    let (from_hz, to_hz) = if mode == Mode::Wspr { (1400.0, 1600.0) } else { (100.0, 3100.0) };
    Ask { mode, depth: Depth::Normal, from_hz, to_hz, ..Ask::default() }
}

fn recording(name: &str, mode: Mode) -> Vec<f32> {
    let (sound, rate) = wav::read(&Path::new("test-material/wsjtx-samples").join(name)).unwrap();
    let mut sound = ToRate::new(rate).convert(sound);
    sound.resize(mode.samples(), 0.0);
    sound
}

fn texts(found: &[Decode]) -> Vec<&str> {
    for d in found {
        println!("{:>4.0} dB {:>+5.2} s {:>5.0} Hz  {}", d.snr, d.dt, d.hz, d.text);
    }
    let mut all: Vec<&str> = found.iter().map(|d| d.text.as_str()).collect();
    all.sort();
    all
}

/// Every message that is read here is one that WSJT-X's makers, or others, found in it too.
#[test]
fn real_recordings() {
    let read = |name: &str, mode: Mode| Slow::patient().decode(&recording(name, mode), &Ask { depth: Depth::Deep, ..ask(mode) });
    let found = read("150426_0918.wav", Mode::Wspr);
    assert_eq!(texts(&found), ["DJ6OL JO52 37", "KI7CI DM09 37", "ND6P DM04 30", "W3HH EL89 30", "W5BIT EL09 17", "WD4LHT EL89 30"]);
    let found = read("130418_1742.wav", Mode::Jt9(Wide::A));
    let all = texts(&found);
    for text in ["CQ M0WAY IO82", "G7CNF N4HFA EL89", "JA1KAU PD0JAC -23", "K1JT KF4RWA 73"] {
        assert!(all.contains(&text), "{text}");
    }
    assert!(all.len() <= 5);
    let found = read("130610_2343.wav", Mode::Jt65(Wide::A));
    let all = ["BG THX JOE 73", "CQ DL7ACA JO40", "K2OI AJ4UU R-20", "KK4DSD W7VP -16", "N2SU W0JMW R-14", "RA3Y VE3NLS 73", "VA3UG F1HMR 73", "YV6BFE F6GUU R-08"];
    assert_eq!(texts(&found), all);
    // By the moon, with the signal smeared out. Both call signs were read, says the OOO.
    let found = read("DF2ZC_070926_040700.wav", Mode::Jt4(Wide::A));
    assert_eq!(texts(&found), ["K1JT DF2ZC JO30 OOO"]);
}

#[test]
fn reads_what_it_makes_in_every_width() {
    for mode in Mode::ALL.into_iter().filter(|m| m.is_slow()).flat_map(Mode::widths) {
        let sent: &[(&str, f32, f32, f32)] = match mode {
            Mode::Wspr => &[("K1ABC FN42 37", 0.4, 1420.0, -24.0), ("PJ4/K1ABC 37", 1.0, 1530.0, -20.0)],
            _ => &[("K1ABC PA0BWL R-12", 0.5, 300.0, -15.0)],
        };
        let found = Slow::patient().decode(&period(mode, sent, 77), &ask(mode));
        for (text, dt, hz, snr) in sent {
            let d = found.iter().find(|d| d.text == *text).unwrap_or_else(|| panic!("{text} in {}: {found:?}", mode.name()));
            assert!((d.dt - dt).abs() < 0.15 && (d.hz - hz).abs() < 1.5 && (d.snr - snr).abs() < 2.0, "{} {d:?}", mode.name());
        }
        assert_eq!(found.len(), sent.len(), "{}: {found:?}", mode.name());
    }
}

/// Both say something else with the known tones: that the call signs were read.
#[test]
fn the_call_signs_were_read() {
    for mode in [Mode::Jt65(Wide::B), Mode::Jt4(Wide::B)] {
        let found = Slow::patient().decode(&period(mode, &[("K1ABC PA0BWL AA00 OOO", 0.2, 900.0, -18.0)], 5), &ask(mode));
        assert_eq!(texts(&found), ["K1ABC PA0BWL AA00 OOO"]);
        assert!(tones_of(Mode::Jt9(Wide::A), "K1ABC PA0BWL AA00 OOO").is_none());
    }
}

/// A message that begins in the middle, because the user was late.
#[test]
fn the_end_of_a_message_can_be_enough() {
    for mode in Mode::ALL.into_iter().filter(|m| m.is_slow()) {
        let text = if mode == Mode::Wspr { "K1ABC FN42 37" } else { "K1ABC PA0BWL RRR" };
        let mut sound = period(mode, &[], 99);
        let missing = mode.latest_start() as usize * RATE as usize / 1000;
        sound[missing..].copy_from_slice(&period(mode, &[(text, 0.0, 1500.0, -15.0)], 99)[missing..]);
        let found = Slow::patient().decode(&sound, &ask(mode));
        assert_eq!(texts(&found), [text], "{}", mode.name());
    }
}

/// Too weak to read in one period, but the same message comes back. And after "forget" that is gone.
#[test]
fn periods_add_up() {
    let mode = Mode::Jt65(Wide::A);
    let mut first = vec![];
    for forget in [false, true] {
        let mut d = Slow::patient();
        let when = |n: i64| Ask { when: Some(n * mode.period_ms()), ..ask(mode) };
        let read = (0..8).find(|n| {
            if forget {
                d.forget();
            }
            let found = d.decode(&period(mode, &[("CQ PA0BWL AA00", 0.3, 1200.0, -28.0)], 1000 + *n as u64), &when(2 * n));
            assert!(found.iter().all(|f| f.text == "CQ PA0BWL AA00"), "{found:?}");
            !found.is_empty()
        });
        println!("{forget}: {read:?}");
        first.push(read.unwrap_or(99));
    }
    assert!((1..8).contains(&first[0]) && first[1] > first[0], "{first:?}");
}

#[test]
fn noise_and_silence_give_nothing() {
    for mode in [Mode::Jt65(Wide::A), Mode::Jt65(Wide::C), Mode::Jt9(Wide::A), Mode::Jt4(Wide::A), Mode::Jt4(Wide::G), Mode::Wspr] {
        for seed in 1..=2 {
            assert_eq!(Slow::patient().decode(&period(mode, &[], seed * 7919), &ask(mode)), [], "{}", mode.name());
        }
        for level in [0.0, 1.0] {
            assert_eq!(Slow::patient().decode(&vec![level; mode.samples()], &ask(mode)), [], "{}", mode.name());
        }
    }
}
