//! Decodes recordings (WAV, 12000 Hz, mono) as periods that follow each other, and prints what is in them:
//! cargo run --release --example decode -- [--ft8lib] [--fast | --normal] [--patient] [--mode=JT65B] file.wav ...

use armchaircopy::decoder::{Ask, Decoder, Depth, Ft8Lib, Own, RATE, Slow};
use armchaircopy::mode::Mode;

fn main() {
    let (options, files): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let is = |name: &str| options.iter().any(|o| o == name);
    let mode = options.iter().find_map(|o| o.strip_prefix("--mode=")).map_or(Mode::Ft8, |m| Mode::from_name(m).expect("a mode"));
    let mut decoder: Box<dyn Decoder> = match () {
        _ if mode.is_slow() && is("--patient") => Box::new(Slow::patient()),
        _ if mode.is_slow() => Box::new(Slow::new()),
        _ if is("--ft8lib") => Box::new(Ft8Lib::new()),
        _ if is("--patient") => Box::new(Own::patient()),
        _ => Box::new(Own::new()),
    };
    let depth = if is("--fast") { Depth::Fast } else if is("--normal") { Depth::Normal } else { Depth::Deep };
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
        let (from_hz, to_hz) = if mode == Mode::Wspr { (1400.0, 1600.0) } else { (100.0, 3100.0) };
        // Every second period, as if the same stations send.
        for d in decoder.decode(&sound, &Ask { mode, depth, when: Some(2 * n * mode.period_ms()), from_hz, to_hz, ..Ask::default() }) {
            println!("000000 {:3.0} {:4.1} {:4.0} ~  {}", d.snr, d.dt, d.hz, d.text);
        }
        println!("# {file}: {:.3} s", start.elapsed().as_secs_f32());
    }
}
