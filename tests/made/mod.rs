//! Recordings of pretend stations, for the tests that only need something to hear.

use std::path::Path;
use std::sync::OnceLock;

use armchaircopy::decoder::RATE;
use armchaircopy::mode::Mode;
use armchaircopy::tones::sound_of;

/// Text, frequency and strength in dB.
type Station = (String, f64, f32);

/// A file with one period of noise and these stations. The name says when it was, as the program itself does it.
fn file(folder: &Path, mode: Mode, stations: &[Station]) -> &'static str {
    let mut state = 4242u64;
    let mut uniform = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut sound: Vec<f32> = (0..mode.samples())
        .map(|_| ((-2.0 * uniform().max(1e-300).ln()).sqrt() * (std::f64::consts::TAU * uniform()).cos()) as f32)
        .collect();
    let start = mode.starts_ms() as usize * RATE as usize / 1000;
    for (text, hz, snr) in stations {
        let volume = (2.0 * 10f32.powf(snr / 10.0) * 2500.0 / (RATE as f32 / 2.0)).sqrt();
        sound[start..].iter_mut().zip(sound_of(mode, text, *hz, RATE).unwrap()).for_each(|(s, t)| *s += t * volume);
    }
    std::fs::create_dir_all(folder).unwrap();
    let path = folder.join("261229_120015.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut wav = hound::WavWriter::create(&path, spec).unwrap();
    sound.iter().for_each(|s| wav.write_sample((s * 0.02 * 32768.0) as i16).unwrap());
    wav.finalize().unwrap();
    path.to_str().unwrap().to_string().leak()
}

fn strong() -> Vec<Station> {
    let all = [
        ("CQ K1ABC FN42", 420.0, -5.0),
        ("K1ABC W9XYZ EN37", 690.0, -10.0),
        ("W9XYZ K1ABC R-07", 905.0, -2.0),
        ("CQ PA3XYZ AA11", 1130.0, -12.0),
        ("PA3XYZ G4ABC IO91", 1345.0, -8.0),
        ("CQ DX JA1XYZ PM95", 1580.0, -14.0),
        ("JA1XYZ VK3ABC RR73", 1810.0, 0.0),
        ("G4ABC GM4ABC 73", 2040.0, -6.0),
        ("CQ VK3ABC QF22", 2275.0, -11.0),
        ("KA1ABC PA3XYZ -15", 2510.0, -9.0),
    ];
    all.map(|(text, hz, snr)| (text.to_string(), hz, snr)).to_vec()
}

/// Ten FT8 stations that are easy to read.
#[allow(dead_code)]
pub fn ft8() -> &'static str {
    static FILE: OnceLock<&str> = OnceLock::new();
    FILE.get_or_init(|| file(&std::env::temp_dir().join(format!("armchaircopy-made-ft8-{}", std::process::id())), Mode::Ft8, &strong()))
}

/// The same, with stations in between that are too weak for the ordinary look.
#[allow(dead_code)]
pub fn ft8_with_weak_ones(folder: &Path) -> &'static str {
    let weak = (0..10).map(|i| (format!("CQ N2{}XY FN{i}0", char::from(b'A' + i as u8)), 540.0 + 230.0 * i as f64, -21.5 - 0.2 * i as f32));
    file(folder, Mode::Ft8, &strong().into_iter().chain(weak).collect::<Vec<_>>())
}

/// Six WSPR stations.
#[allow(dead_code)]
pub fn wspr() -> &'static str {
    static FILE: OnceLock<&str> = OnceLock::new();
    FILE.get_or_init(|| {
        let texts = ["K1ABC FN42 37", "W9XYZ EN37 30", "G4ABC IO91 23", "PA3XYZ AA11 17", "JA1XYZ PM95 37", "VK3ABC QF22 30"];
        let stations: Vec<Station> = texts.iter().enumerate().map(|(i, t)| (t.to_string(), 1420.0 + 28.0 * i as f64, -15.0)).collect();
        file(&std::env::temp_dir().join(format!("armchaircopy-made-wspr-{}", std::process::id())), Mode::Wspr, &stations)
    })
}
