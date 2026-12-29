//! Decodes recordings (WAV, 12000 Hz, mono) as periods that follow each other, and prints what is in them:
//! cargo run --release --example decode -- [--ft8lib] [--fast | --normal] [--patient] file.wav ...

use armchaircopy::decoder::{Ask, Decoder, Depth, Ft8Lib, Own, RATE};
use armchaircopy::mode::Mode;

fn main() {
    let (options, files): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let is = |name: &str| options.iter().any(|o| o == name);
    let mut decoder: Box<dyn Decoder> = match () {
        _ if is("--ft8lib") => Box::new(Ft8Lib::new()),
        _ if is("--patient") => Box::new(Own::patient()),
        _ => Box::new(Own::new()),
    };
    let depth = if is("--fast") { Depth::Fast } else if is("--normal") { Depth::Normal } else { Depth::Deep };
    for (file, n) in files.iter().zip(1..) {
        let mut wav = hound::WavReader::open(file).expect("a WAV file");
        assert_eq!((wav.spec().sample_rate, wav.spec().channels), (RATE, 1), "{file}");
        let mut sound: Vec<f32> = wav.samples::<i16>().map(|s| s.expect("sound") as f32 / 32768.0).collect();
        sound.resize(Mode::Ft8.samples(), 0.0);
        let start = std::time::Instant::now();
        for d in decoder.decode(&sound, &Ask { depth, when: Some(n * Mode::Ft8.period_ms()), ..Ask::default() }) {
            println!("000000 {:3.0} {:4.1} {:4.0} ~  {}", d.snr, d.dt, d.hz, d.text);
        }
        println!("# {file}: {:.3} s", start.elapsed().as_secs_f32());
    }
}
