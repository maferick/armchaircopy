use own_ft8::decoder::{Decode, Decoder, Ft8Lib, PERIOD, RATE, STARTS_AT};
use own_ft8::tones::sound_of;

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
fn period(messages: &[(&str, f32, f32, f32)], seed: u64) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut out: Vec<f32> = (0..PERIOD).map(|_| noise.next()).collect();
    for (text, dt, hz, snr) in messages {
        let power = 10f32.powf(snr / 10.0) * 2500.0 / 6000.0;
        let start = ((STARTS_AT + dt) * RATE as f32) as isize;
        for (i, s) in sound_of(text, *hz as f64, RATE).unwrap().iter().enumerate() {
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
    let found = Ft8Lib::new().decode(&period(&sent, 1234567));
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
    for seed in 1..20 {
        assert_eq!(d.decode(&period(&[], seed * 7919)), []);
    }
    assert_eq!(d.decode(&vec![0.0; PERIOD]), []);
}

/// WSJT-X's own FT8 sample recording. These are all messages that ft8_lib finds in it.
#[test]
fn finds_these_messages_in_the_recording_of_wsjtx() {
    let mut wav = hound::WavReader::open("test-material/wsjtx-samples/210703_133430.wav").unwrap();
    assert_eq!((wav.spec().sample_rate, wav.spec().channels), (RATE, 1));
    let mut sound: Vec<f32> = wav.samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
    sound.resize(PERIOD, 0.0);
    let found = Ft8Lib::new().decode(&sound);
    show(&found);
    let texts: Vec<&str> = found.iter().map(|d| d.text.as_str()).collect();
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
        assert!(texts.contains(&must), "{must} is missing from {texts:?}");
    }
}
