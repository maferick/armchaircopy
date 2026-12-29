//! Decodes recordings (WAV, 12000 Hz, mono) as periods that follow each other, and prints what is in them:
//! cargo run --release --example decode -- [--mode=FT4] [--ft8lib] [--fast | --normal] [--patient] [--contest] [--deeper [--limit=0.5]] [--high=4000] file.wav ...

use armchaircopy::decoder::{Ask, Decoder, Deeper, Depth, Ft8Lib, LookAgain, Own, RATE, Slow};
use armchaircopy::mode::Mode;

/// Which period of the day a recording is of, if its name ends like 260829_233853.wav. Half seconds are left out
/// of such names, or rounded up.
fn period_in(file: &str, mode: Mode) -> Option<i64> {
    let digits = file.strip_suffix(".wav")?.rsplit_once('_')?.1;
    let n: i64 = Some(digits).filter(|d| d.len() == 6)?.parse().ok()?;
    let seconds = n / 10_000 * 3600 + n / 100 % 100 * 60 + n % 100;
    Some((seconds * 1000 + 600) / mode.period_ms())
}

fn main() {
    let (options, files): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let is = |name: &str| options.iter().any(|o| o == name);
    let value = |name: &str| options.iter().find_map(|o| o.strip_prefix(name));
    let mode = value("--mode=").map_or(Mode::Ft8, |m| Mode::from_name(m).expect("a mode"));
    let high = value("--high=").map(|h| h.parse().expect("a frequency"));
    let mut decoder: Box<dyn Decoder> = match () {
        _ if mode.is_slow() && is("--patient") => Box::new(Slow::patient()),
        _ if mode.is_slow() => Box::new(Slow::new()),
        _ if is("--ft8lib") => Box::new(Ft8Lib::new()),
        _ if is("--patient") => Box::new(Own::patient()),
        _ => Box::new(Own::new()),
    };
    let depth = if is("--fast") { Depth::Fast } else if is("--normal") { Depth::Normal } else { Depth::Deep };
    // What the second look adds is marked with "late", and with how sure it is.
    // With a limit it stops after so many seconds.
    let limit = value("--limit=").map_or(f32::MAX, |t| t.parse().expect("seconds"));
    let threads = value("--threads=").map_or(6, |t| t.parse().expect("a number"));
    let mut deeper = Deeper::with(threads);
    for (file, n) in files.iter().zip(1..) {
        let mut wav = hound::WavReader::open(file).expect("a WAV file");
        let spec = wav.spec();
        assert_eq!(spec.channels, 1, "{file}");
        let sound: Vec<f32> = wav.samples::<i32>().map(|s| s.expect("sound") as f32 / (1u32 << (spec.bits_per_sample - 1)) as f32).collect();
        // Old recordings have 11025 samples per second.
        let step = spec.sample_rate as f64 / RATE as f64;
        let at = |i: usize| sound.get(i).copied().unwrap_or(0.0);
        let sound: Vec<f32> = (0..mode.samples()).map(|i| i as f64 * step).map(|x| at(x as usize) + (at(x as usize + 1) - at(x as usize)) * x.fract() as f32).collect();
        let start = std::time::Instant::now();
        let (from_hz, to_hz) = if mode == Mode::Wspr { (1400.0, 1600.0) } else { (100.0, high.unwrap_or(3100.0)) };
        // Without a time in its name: the next period, or in a slow mode every second one, as if the same stations send.
        let next = if mode.is_slow() { 2 * n } else { n };
        let when = Some(period_in(file, mode).unwrap_or(next) * mode.period_ms());
        for d in decoder.decode(&sound, &Ask { mode, depth, when, from_hz, to_hz, special: is("--contest"), deeper: is("--deeper"), ..Ask::default() }) {
            println!("000000 {:3.0} {:4.1} {:4.0} ~  {}", d.snr, d.dt, d.hz, d.text);
        }
        let ordinary = start.elapsed().as_secs_f32();
        if let Some(rest) = decoder.rest() {
            let start = std::time::Instant::now();
            for l in deeper.all(rest, &|| start.elapsed().as_secs_f32() >= limit).0 {
                let d = l.decode;
                println!("000000 {:3.0} {:4.1} {:4.0} ~  {}  | late {:.2}", d.snr, d.dt, d.hz, d.text, l.sure);
            }
        }
        println!("# {file}: {ordinary:.3} s, and {:.3} s", start.elapsed().as_secs_f32() - ordinary);
    }
}
