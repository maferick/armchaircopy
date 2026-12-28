use armchaircopy::decoder::{Ask, Decode, Decoder, Depth, Ft8Lib, RATE};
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
    let mut total = 0.0;
    let found = Ft8Lib::new().decode(&period(Mode::Ft8, &sent, 1234567), &ask(Mode::Ft8, Depth::Normal));
    show(&found);
    for (text, dt, hz, snr) in sent {
        let d = found.iter().find(|d| d.text == text).unwrap_or_else(|| panic!("{text} not found"));
        assert!((d.dt - dt).abs() < 0.03 && (d.hz - hz).abs() < 1.0 && (d.snr - snr).abs() < 2.0, "{d:?}");
        total += d.snr - snr;
    }
    assert_eq!(found.len(), sent.len());
    assert!((total / sent.len() as f32).abs() < 1.0, "strength is off by {total} dB in all");
}

#[test]
fn noise_and_silence_give_nothing() {
    let mut d = Ft8Lib::new();
    for (seed, mode) in (1..20).flat_map(|s| Mode::ALL.map(|m| (s, m))) {
        assert_eq!(d.decode(&period(mode, &[], seed * 7919), &ask(mode, Depth::Deep)), []);
    }
    assert_eq!(d.decode(&vec![0.0; PERIOD], &ask(Mode::Ft8, Depth::Deep)), []);
}

#[test]
fn hears_ft4_too() {
    let sent = [
        ("CQ PA0BWL AA00", 0.0, 400.0, 0.0),
        ("K1ABC PA0BWL -12", 0.5, 753.0, -8.0),
        ("PA0BWL K1ABC R-07", -0.2, 1202.4, -12.0),
        ("K1ABC PA0BWL RR73", 0.3, 1650.0, 10.0),
    ];
    let found = Ft8Lib::new().decode(&period(Mode::Ft4, &sent, 1234567), &ask(Mode::Ft4, Depth::Deep));
    show(&found);
    for (text, dt, hz, snr) in sent {
        let d = found.iter().find(|d| d.text == text).unwrap_or_else(|| panic!("{text} not found"));
        // Counted from half a second, and from the first real symbol.
        let dt = dt + 0.3 + 0.048 - 0.5;
        assert!((d.dt - dt).abs() < 0.03 && (d.hz - hz).abs() < 3.0 && (d.snr - snr).abs() < 2.5, "{d:?}");
    }
    assert_eq!(found.len(), sent.len());
}

/// A message that begins in the middle, because the user was late.
#[test]
fn the_end_of_a_message_can_be_enough() {
    for mode in Mode::ALL {
        let whole = period(mode, &[("K1ABC PA0BWL RR73", 0.0, 1500.0, -4.0)], 99);
        let none = period(mode, &[], 99);
        let missing = mode.latest_start() as usize * RATE as usize / 1000;
        let sound: Vec<f32> = none[..missing].iter().chain(&whole[missing..]).copied().collect();
        let found = Ft8Lib::new().decode(&sound, &ask(mode, Depth::Deep));
        assert!(found.iter().any(|d| d.text == "K1ABC PA0BWL RR73"), "{mode:?}: {found:?}");
    }
}

fn recording(name: &str, mode: Mode, depth: Depth) -> Vec<String> {
    let mut wav = hound::WavReader::open(format!("test-material/wsjtx-samples/{name}.wav")).unwrap();
    assert_eq!((wav.spec().sample_rate, wav.spec().channels), (RATE, 1));
    let mut sound: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    sound.resize(mode.samples(), 0.0);
    let start = std::time::Instant::now();
    let found = Ft8Lib::new().decode(&sound, &ask(mode, depth));
    println!("{name} {depth:?}: {} messages in {:.0?}", found.len(), start.elapsed());
    show(&found);
    found.into_iter().map(|d| d.text).collect()
}

/// WSJT-X's own FT8 sample recording. These are all messages that ft8_lib finds in it at its first look.
#[test]
fn finds_these_messages_in_the_recording_of_wsjtx() {
    let fast = recording("210703_133430", Mode::Ft8, Depth::Fast);
    let texts = recording("210703_133430", Mode::Ft8, Depth::Normal);
    let deep = recording("210703_133430", Mode::Ft8, Depth::Deep);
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
    let normal = recording("000000_000002", Mode::Ft4, Depth::Normal);
    let deep = recording("000000_000002", Mode::Ft4, Depth::Deep);
    assert!(deep.len() >= normal.len() && normal.len() >= 5, "{} {}", normal.len(), deep.len());
}
