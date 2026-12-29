//! What an FT8 signal looks like, and how one signal is cut out of the band.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::repair::{Word, bit};
use crate::mode::Mode;

const PERIOD: usize = Mode::Ft8.samples();

/// The tones that are the same in every message, at the start, in the middle and at the end.
pub const SYNC: [usize; 7] = [3, 1, 4, 0, 6, 5, 2];
pub const SYNC_AT: [usize; 3] = [0, 36, 72];
/// The tone for each group of three bits.
pub const GRAY: [usize; 8] = [0, 1, 3, 2, 5, 6, 4, 7];
pub const SYMBOLS: usize = 79;
/// Symbols that carry the message.
pub const DATA: usize = 58;

/// The whole band goes through one transform of 16 seconds. This is the width of one of its steps.
pub const BIN_HZ: f32 = 0.0625;
const BAND: usize = 192_000;
/// One signal is cut out at 200 samples per second: 32 for each symbol.
pub const CUT_RATE: f32 = 200.0;
pub const CUT: usize = 3200;
pub const SPS: usize = 32;
/// Samples of a cut before the period is over.
const CUT_PERIOD: usize = 3000;

pub type Tones = [usize; SYMBOLS];
/// How strongly each symbol sounds on each of the 8 tones.
pub type Symbols = [[Complex32; 8]; SYMBOLS];

const ZERO: Complex32 = Complex32::new(0.0, 0.0);

pub fn turn(angle: f64) -> Complex32 {
    Complex32::new(angle.cos() as f32, angle.sin() as f32)
}

/// Which symbol carries this group of three bits.
pub fn symbol_of(group: usize) -> usize {
    if group < DATA / 2 { 7 + group } else { 14 + group }
}

pub fn tones_of(word: &Word) -> Tones {
    let mut out = [0; SYMBOLS];
    for at in SYNC_AT {
        out[at..at + 7].copy_from_slice(&SYNC);
    }
    for group in 0..DATA {
        let bits = (0..3).fold(0, |all, i| all << 1 | usize::from(bit(word, group * 3 + i)));
        out[symbol_of(group)] = GRAY[bits];
    }
    out
}

pub struct Transforms {
    band: Arc<dyn Fft<f32>>,
    band_back: Arc<dyn Fft<f32>>,
    cut: Arc<dyn Fft<f32>>,
    cut_back: Arc<dyn Fft<f32>>,
    /// How the frequency glides from tone to tone: three symbols long, the middle one is its own.
    glide: Vec<f32>,
}

fn erf(x: f64) -> f64 {
    let f = |t: f64| (-t * t).exp();
    let h = x / 200.0;
    let inner: f64 = (1..200).map(|i| f(h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 }).sum();
    (f(0.0) + f(x) + inner) * h / 3.0 * 2.0 / PI.sqrt()
}

impl Transforms {
    pub fn new() -> Transforms {
        let k = PI * (2.0 / 2f64.ln()).sqrt() * 2.0;
        let glide = (0..3 * SPS).map(|i| {
            let t = (i as f64 + 0.5) / SPS as f64 - 1.5;
            (0.5 * (erf(k * (t + 0.5)) - erf(k * (t - 0.5)))) as f32
        });
        let mut plan = FftPlanner::new();
        Transforms {
            band: plan.plan_fft_forward(BAND),
            band_back: plan.plan_fft_inverse(BAND),
            cut: plan.plan_fft_forward(CUT),
            cut_back: plan.plan_fft_inverse(CUT),
            glide: glide.collect(),
        }
    }

    /// The spectrum of a whole period.
    pub fn spectrum(&self, sound: &[f32]) -> Vec<Complex32> {
        let mut out: Vec<Complex32> = sound.iter().map(|s| Complex32::new(*s, 0.0)).collect();
        out.resize(BAND, ZERO);
        self.band.process(&mut out);
        out.truncate(BAND / 2 + 1);
        out
    }

    /// Back from the spectrum to the sound.
    pub fn sound(&self, spectrum: &[Complex32]) -> Vec<f32> {
        let mut all = vec![ZERO; BAND];
        for (a, s) in all[1..BAND / 2].iter_mut().zip(&spectrum[1..]) {
            *a = s * (2.0 / BAND as f32);
        }
        self.band_back.process(&mut all);
        all[..PERIOD].iter().map(|s| s.re).collect()
    }

    /// The part of the band around this frequency, moved down so that the lowest tone is at 0 Hz. `wide` takes
    /// as much as fits, otherwise only what this signal can use.
    pub fn cut(&self, spectrum: &[Complex32], hz: f32, wide: bool) -> Vec<Complex32> {
        let first = (hz / BIN_HZ).round() as i64;
        let (low, high, edge) = if wide { WIDE } else { (-150, 850, 100) };
        let mut out = vec![ZERO; CUT];
        for k in low..=high {
            let Some(s) = usize::try_from(first + k).ok().filter(|i| *i >= 1).and_then(|i| spectrum.get(i)) else { continue };
            let inside = (k - low).min(high - k);
            let soft = if inside < edge { 0.5 - 0.5 * (PI as f32 * inside as f32 / edge as f32).cos() } else { 1.0 };
            out[k.rem_euclid(CUT as i64) as usize] = s * (soft / CUT as f32);
        }
        self.cut_back.process(&mut out);
        out
    }

    /// The signal itself for these tones, as it would be in a cut, with strength 1.
    fn wave(&self, tones: &Tones) -> Vec<Complex32> {
        let n = SYMBOLS * SPS;
        let mut speed = vec![0f32; n + 2 * SPS];
        for (s, tone) in tones.iter().enumerate() {
            for (v, g) in speed[s * SPS..].iter_mut().zip(&self.glide) {
                *v += g * *tone as f32;
            }
        }
        // Before the first and after the last symbol the tone stays as it is.
        for i in 0..SPS {
            speed[i + SPS] += self.glide[i + 2 * SPS] * tones[0] as f32;
            speed[n + i] += self.glide[i] * tones[SYMBOLS - 1] as f32;
        }
        let step = TAU / SPS as f64;
        let mut angle = 0f64;
        let one = |v: &f32| {
            let out = turn(angle + step * 0.5 * *v as f64);
            angle += step * *v as f64;
            out
        };
        speed[SPS..SPS + n].iter().map(one).collect()
    }
}

/// Steps of the band that a wide cut takes: from, to, and how many at each side fade in.
const WIDE: (i64, i64, i64) = (-1300, 1899, 0);

/// How strongly the symbols sound on each tone, when the signal starts at this sample of the cut and is
/// `off_hz` higher than the cut was made for.
pub fn symbols(cut: &[Complex32], start: i32, off_hz: f32) -> Box<Symbols> {
    let by = -TAU * off_hz as f64 / CUT_RATE as f64;
    let circle: [Complex32; SPS] = std::array::from_fn(|i| turn(-TAU * i as f64 / SPS as f64));
    let slow: [Complex32; SPS] = std::array::from_fn(|i| turn(by * i as f64));
    let turns: [[Complex32; SPS]; 8] = std::array::from_fn(|tone| std::array::from_fn(|i| circle[(i * tone) % SPS] * slow[i]));
    let mut out = Box::new([[ZERO; 8]; SYMBOLS]);
    for (s, tones) in out.iter_mut().enumerate() {
        let from = start + (s * SPS) as i32;
        let Some(part) = usize::try_from(from).ok().and_then(|f| cut.get(f..f + SPS)) else { continue };
        // Counted from the start of the signal, so that symbols can be added to each other.
        let since = turn(by * (s * SPS) as f64);
        for (o, row) in tones.iter_mut().zip(&turns) {
            *o = part.iter().zip(row).fold(ZERO, |sum, (a, b)| sum + a * b) * since;
        }
    }
    out
}

/// A signal as it was received, with its fading, to take it out of the band or put it back.
pub struct Received {
    first: i64,
    bins: Vec<Complex32>,
}

impl Received {
    pub fn take_out(&self, spectrum: &mut [Complex32]) {
        self.add(spectrum, -1.0);
    }

    pub fn put_back(&self, spectrum: &mut [Complex32]) {
        self.add(spectrum, 1.0);
    }

    fn add(&self, spectrum: &mut [Complex32], times: f32) {
        for k in WIDE.0..=WIDE.1 {
            if let Some(s) = usize::try_from(self.first + k).ok().filter(|i| *i >= 1).and_then(|i| spectrum.get_mut(i)) {
                *s += self.bins[k.rem_euclid(CUT as i64) as usize] * times;
            }
        }
    }
}

/// Where a signal is: the sample of the cut at which it starts, and its lowest tone.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub start: i32,
    pub hz: f32,
}

impl Transforms {
    /// Rebuilds a signal of which the message is known. `tune` first finds its place more exactly.
    pub fn received(&self, spectrum: &[Complex32], tones: &Tones, place: &mut Place, tune: bool) -> Received {
        let wave = self.wave(tones);
        let cut = self.cut(spectrum, place.hz, true);
        let first = (place.hz / BIN_HZ).round() as i64;
        // What was received, seen from the signal: only the fading and the noise are left.
        let seen = |start: i32| -> Vec<Complex32> {
            let at = |i: usize| usize::try_from(start + i as i32).ok().filter(|k| *k < CUT_PERIOD);
            wave.iter().enumerate().map(|(i, w)| at(i).map_or(ZERO, |k| cut[k] * w.conj())).collect()
        };
        let mut left = seen(place.start);
        let mut off_hz = 0f32;
        if tune {
            let mut best = (steadiness(&left, 0.0), 0);
            for by in -3..=3 {
                let shifted = seen(place.start + by);
                for j in -4..=4 {
                    let hz = j as f32 * 0.2;
                    let s = steadiness(&shifted, hz);
                    if s > best.0 {
                        best = (s, by);
                        off_hz = hz;
                    }
                }
            }
            place.start += best.1;
            place.hz = first as f32 * BIN_HZ + off_hz;
            left = seen(place.start);
        }
        let turned = |i: usize| turn(TAU * off_hz as f64 * i as f64 / CUT_RATE as f64);
        left.iter_mut().enumerate().for_each(|(i, l)| *l *= turned(i).conj());
        let fading = smooth(&left);
        let mut bins = vec![ZERO; CUT];
        for (i, f) in fading.iter().enumerate() {
            if let Some(k) = usize::try_from(place.start + i as i32).ok().filter(|k| *k < CUT_PERIOD) {
                bins[k] = f * wave[i] * turned(i);
            }
        }
        self.cut.process(&mut bins);
        Received { first, bins }
    }
}

/// How much of this sound there is: a part that has not come yet, or got lost, is zero.
pub fn seconds_of(sound: &[f32]) -> f32 {
    sound.chunks(1200).filter(|c| c.iter().any(|s| *s != 0.0)).count() as f32 * 0.1
}

/// The noise near this frequency, as strong as it is in one of the [`symbols`]. Taken as the level that a third
/// of the spectrum stays below, so that signals that nobody could read hardly count.
pub fn noise_near(spectrum: &[Complex32], hz: f32, seconds: f32) -> f32 {
    let at = |hz: f32| ((hz / BIN_HZ).max(1.0) as usize).min(spectrum.len() - 1);
    let mut near: Vec<f32> = spectrum[at(hz - 125.0)..at(hz + 175.0)].iter().map(|s| s.norm_sqr()).collect();
    let third = near.len() / 3;
    let level = *near.select_nth_unstable_by(third, f32::total_cmp).1;
    // For noise, a third lies below 0.405 times the average. One tone is as wide as 100 steps of the spectrum.
    level / 0.405 * (SPS as f32 / CUT as f32).powi(2) * 100.0 * (BAND as f32 / 12_000.0 / seconds)
}

impl Transforms {
    /// How strong a signal is in dB, against the noise in a band of 2500 Hz.
    pub fn strength(&self, spectrum: &[Complex32], tones: &Tones, place: &Place, noise: f32) -> f32 {
        let cut = self.cut(spectrum, place.hz, false);
        let off = place.hz - (place.hz / BIN_HZ).round() * BIN_HZ;
        let symbols = symbols(&cut, place.start, off);
        let powers = symbols.iter().zip(tones).map(|(s, tone)| s[*tone].norm_sqr()).filter(|p| *p > 0.0);
        let (sum, n) = powers.fold((0.0, 0.0), |(sum, n), p| (sum + p, n + 1.0));
        // A tone is as wide as 6.25 Hz, 26 dB less than 2500.
        10.0 * (sum / n / noise - 1.0).max(0.05).log10() - 26.0
    }
}

/// How well a signal stands still when it is turned back by this frequency.
fn steadiness(left: &[Complex32], hz: f32) -> f32 {
    let step = turn(-TAU * hz as f64 / CUT_RATE as f64);
    let mut at = Complex32::new(1.0, 0.0);
    let mut total = 0.0;
    for part in left.chunks(64) {
        let mut sum = ZERO;
        for v in part {
            sum += v * at;
            at *= step;
        }
        total += sum.norm_sqr();
        at /= at.norm();
    }
    total
}

/// The fading without the noise. How far to smooth is chosen by which width predicts the samples best.
fn smooth(left: &[Complex32]) -> Vec<Complex32> {
    let n = left.len();
    let mut best = (f32::MAX, vec![]);
    for half in [14usize, 24, 40, 70, 120] {
        let shape = |i: usize| (PI as f32 * (i as f32 - half as f32) / (2 * half + 2) as f32).cos().powi(2);
        let weights: Vec<f32> = (0..=2 * half).map(shape).collect();
        let whole: f32 = weights.iter().sum();
        let mut miss = 0f32;
        let smoothed: Vec<Complex32> = (0..n)
            .map(|i| {
                let from = i.saturating_sub(half);
                let to = (i + half).min(n - 1);
                let weights = &weights[from + half - i..=to + half - i];
                let sum = left[from..=to].iter().zip(weights).fold(ZERO, |s, (v, w)| s + v * w);
                let out = sum / if weights.len() == 2 * half + 1 { whole } else { weights.iter().sum() };
                miss += (left[i] - out).norm_sqr();
                out
            })
            .collect();
        let error = miss / (1.0 - 1.0 / whole).powi(2);
        if error < best.0 {
            best = (error, smoothed);
        }
    }
    best.1
}
