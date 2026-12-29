//! How weak a message may be: makes messages in noise, and counts how many are read.
//! cargo run --release --example weak -- MODE from_db to_db [messages] [--fast | --normal] [--patient]
//! With 0 messages it counts what is read in noise alone, in as many periods as a number after that says.

use armchaircopy::decoder::{Ask, Decoder, Depth, Own, RATE, Slow, tones_of};
use armchaircopy::mode::Mode;
use armchaircopy::tones::sound_of;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn noise(&mut self) -> f32 {
        ((-2.0 * (1.0 - self.next()).ln()).sqrt() * (std::f64::consts::TAU * self.next()).cos()) as f32
    }

    fn call(&mut self) -> String {
        let mut c = |n: f64, from: u8| (from + (self.next() * n) as u8) as char;
        [c(16.0, b'A'), c(26.0, b'A'), c(10.0, b'0'), c(26.0, b'A'), c(26.0, b'A'), c(26.0, b'A')].iter().collect()
    }
}

fn main() {
    let (options, words): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    let is = |name: &str| options.iter().any(|o| o == name);
    let mode = Mode::from_name(&words[0]).expect("a mode");
    let db: Vec<i32> = words[1..].iter().map(|w| w.parse().expect("a number")).collect();
    let messages = db.get(2).copied().unwrap_or(40);
    let periods = db.get(3).copied().unwrap_or(messages.max(20));
    let depth = if is("--fast") { Depth::Fast } else if is("--normal") { Depth::Normal } else { Depth::Deep };
    let mut dice = Dice(0x1234_5678_9abc_def1);
    let sigma = 0.05f32;
    for snr in db[0]..=db[1] {
        let (mut read, mut wrong, mut off, mut time) = (0, 0, 0.0, 0.0);
        for _ in 0..periods {
            let mut decoder: Box<dyn Decoder> = match () {
                _ if !mode.is_slow() => Box::new(Own::new()),
                _ if is("--patient") => Box::new(Slow::patient()),
                _ => Box::new(Slow::new()),
            };
            let mut sound: Vec<f32> = (0..mode.samples()).map(|_| dice.noise() * sigma).collect();
            let square: String = [(dice.next() * 18.0) as u8 + b'A', (dice.next() * 18.0) as u8 + b'A', (dice.next() * 10.0) as u8 + b'0', (dice.next() * 10.0) as u8 + b'0'].iter().map(|b| *b as char).collect();
            let mut words = || if mode == Mode::Wspr { format!("{} {square} 37", dice.call()) } else { format!("{} {} {square}", dice.call(), dice.call()) };
            // Some call signs do not exist, and some squares are at the pole.
            let text = std::iter::repeat_with(&mut words).take(50).find(|t| tones_of(mode, t).is_some()).unwrap_or("CQ K1ABC FN42".into());
            let (from_hz, to_hz) = if mode == Mode::Wspr { (1400.0, 1600.0) } else { (200.0, 2800.0) };
            let hz = from_hz as f64 + 20.0 + dice.next() * (to_hz - from_hz - 40.0) as f64;
            let late = dice.next() * 2.0 - 0.5;
            if messages > 0 {
                // The noise in 2500 Hz is 2500/6000 of all of it.
                let power = sigma as f64 * sigma as f64 * 2500.0 / 6000.0 * 10f64.powf(snr as f64 / 10.0);
                let from = ((mode.starts_ms() as f64 / 1000.0 + late) * RATE as f64) as usize;
                for (x, s) in sound[from..].iter_mut().zip(sound_of(mode, &text, hz, RATE).expect("fits")) {
                    *x += s * (2.0 * power).sqrt() as f32;
                }
            }
            let start = std::time::Instant::now();
            for d in decoder.decode(&sound, &Ask { mode, depth, from_hz, to_hz, ..Ask::default() }) {
                if d.text == text && messages > 0 {
                    read += 1;
                    off += d.snr - snr as f32;
                } else {
                    wrong += 1;
                    println!("   not sent: {} at {:.0} Hz, {:.0} dB", d.text, d.hz, d.snr);
                }
            }
            time += start.elapsed().as_secs_f32();
        }
        println!("{:6} {snr:4} dB: {:3} %, {wrong} wrong, strength off by {:4.1}, {:.2} s", mode.name(), 100 * read / periods, off / (read as f32).max(1.0), time / periods as f32);
    }
}
