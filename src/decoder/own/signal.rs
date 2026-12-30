//! What a signal looks like, and how one signal is cut out of the band.

use std::f64::consts::{PI, TAU};
use std::marker::PhantomData;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::repair::{Word, bit};
use super::shape::{MOST_SYMBOLS, SPS, Shape, symbol_of, sync_of};

pub type Tones = [usize; MOST_SYMBOLS];
/// How strongly each symbol sounds on each of the tones.
pub type Symbols = [[Complex32; 8]; MOST_SYMBOLS];

const ZERO: Complex32 = Complex32::new(0.0, 0.0);

pub fn turn(angle: f64) -> Complex32 {
    Complex32::new(angle.cos() as f32, angle.sin() as f32)
}

pub fn tones_of<S: Shape>(word: &Word) -> Tones {
    let scramble = S::scramble();
    let word = (word.0 ^ scramble.0, word.1 ^ scramble.1);
    let mut out = [0; MOST_SYMBOLS];
    sync_of::<S>().for_each(|(k, tone)| out[k] = tone);
    for group in 0..S::DATA {
        let bits = (0..S::BITS).fold(0, |all, i| all << 1 | usize::from(bit(&word, group * S::BITS + i)));
        out[symbol_of::<S>(group)] = S::GRAY[bits];
    }
    out
}

pub struct Transforms<S> {
    band: Arc<dyn Fft<f32>>,
    band_back: Arc<dyn Fft<f32>>,
    cut: Arc<dyn Fft<f32>>,
    cut_back: Arc<dyn Fft<f32>>,
    /// How the frequency glides from tone to tone: three symbols long, the middle one is its own.
    glide: Vec<f32>,
    shape: PhantomData<S>,
}

fn erf(x: f64) -> f64 {
    let f = |t: f64| (-t * t).exp();
    let h = x / 200.0;
    let inner: f64 = (1..200).map(|i| f(h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 }).sum();
    (f(0.0) + f(x) + inner) * h / 3.0 * 2.0 / PI.sqrt()
}

impl<S: Shape> Transforms<S> {
    pub fn new() -> Transforms<S> {
        let k = PI * (2.0 / 2f64.ln()).sqrt() * S::SMOOTHING;
        let glide = (0..3 * SPS).map(|i| {
            let t = (i as f64 + 0.5) / SPS as f64 - 1.5;
            (0.5 * (erf(k * (t + 0.5)) - erf(k * (t - 0.5)))) as f32
        });
        let mut plan = FftPlanner::new();
        Transforms {
            band: plan.plan_fft_forward(S::BAND),
            band_back: plan.plan_fft_inverse(S::BAND),
            cut: plan.plan_fft_forward(S::CUT),
            cut_back: plan.plan_fft_inverse(S::CUT),
            glide: glide.collect(),
            shape: PhantomData,
        }
    }

    /// The spectrum of a whole period.
    pub fn spectrum(&self, sound: &[f32]) -> Vec<Complex32> {
        let mut out: Vec<Complex32> = sound.iter().map(|s| Complex32::new(*s, 0.0)).collect();
        out.resize(S::BAND, ZERO);
        self.band.process(&mut out);
        out.truncate(S::BAND / 2 + 1);
        out
    }

    /// Back from the spectrum to the sound.
    pub fn sound(&self, spectrum: &[Complex32]) -> Vec<f32> {
        let mut all = vec![ZERO; S::BAND];
        for (a, s) in all[1..S::BAND / 2].iter_mut().zip(&spectrum[1..]) {
            *a = s * (2.0 / S::BAND as f32);
        }
        self.band_back.process(&mut all);
        all[..S::MODE.samples()].iter().map(|s| s.re).collect()
    }

    /// The part of the band around this frequency, moved down so that the lowest tone is at 0 Hz. `wide` takes
    /// as much as fits, otherwise only what this signal can use.
    pub fn cut(&self, spectrum: &[Complex32], hz: f32, wide: bool) -> Vec<Complex32> {
        let first = (hz / S::BIN_HZ).round() as i64;
        let tone = S::TONE_BINS as i64;
        let (low, high, edge) = if wide { wide_of::<S>() } else { (-tone * 3 / 2, tone * S::TONES as i64 + tone / 2, tone) };
        let mut out = vec![ZERO; S::CUT];
        for k in low..=high {
            let Some(s) = usize::try_from(first + k).ok().filter(|i| *i >= 1).and_then(|i| spectrum.get(i)) else { continue };
            let inside = (k - low).min(high - k);
            let soft = if inside < edge { 0.5 - 0.5 * (PI as f32 * inside as f32 / edge as f32).cos() } else { 1.0 };
            out[k.rem_euclid(S::CUT as i64) as usize] = s * (soft / S::CUT as f32);
        }
        self.cut_back.process(&mut out);
        out
    }

    /// The signal itself for these tones, as it would be in a cut, with strength 1. The soft start and end are
    /// in it.
    fn wave(&self, tones: &Tones) -> Vec<Complex32> {
        let symbols = S::SYMBOLS + 2 * S::RAMP;
        let n = symbols * SPS;
        let tone = |s: usize| tones[s.saturating_sub(S::RAMP).min(S::SYMBOLS - 1)] as f32;
        let mut speed = vec![0f32; n + 2 * SPS];
        for s in 0..symbols {
            for (v, g) in speed[s * SPS..].iter_mut().zip(&self.glide) {
                *v += g * tone(s);
            }
        }
        // Before the first and after the last symbol the tone stays as it is.
        for i in 0..SPS {
            speed[i + SPS] += self.glide[i + 2 * SPS] * tone(0);
            speed[n + i] += self.glide[i] * tone(symbols - 1);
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
fn wide_of<S: Shape>() -> (i64, i64, i64) {
    let from = -13 * S::TONE_BINS as i64;
    (from, from + S::CUT as i64 - 1, 0)
}

/// How strongly the symbols sound on each tone, when the signal starts at this sample of the cut and is
/// `off_hz` higher than the cut was made for.
pub fn symbols<S: Shape>(cut: &[Complex32], start: i32, off_hz: f32) -> Box<Symbols> {
    let by = -TAU * off_hz as f64 / S::CUT_RATE as f64;
    let circle: [Complex32; SPS] = std::array::from_fn(|i| turn(-TAU * i as f64 / SPS as f64));
    let slow: [Complex32; SPS] = std::array::from_fn(|i| turn(by * i as f64));
    let turns: [[Complex32; SPS]; 8] = std::array::from_fn(|tone| std::array::from_fn(|i| circle[(i * tone) % SPS] * slow[i]));
    let mut out = Box::new([[ZERO; 8]; MOST_SYMBOLS]);
    for (s, tones) in out[..S::SYMBOLS].iter_mut().enumerate() {
        let from = start + (s * SPS) as i32;
        let Some(part) = usize::try_from(from).ok().and_then(|f| cut.get(f..f + SPS)) else { continue };
        // Counted from the start of the signal, so that symbols can be added to each other.
        let since = turn(by * (s * SPS) as f64);
        for (o, row) in tones[..S::TONES].iter_mut().zip(&turns) {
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
    pub fn take_out<S: Shape>(&self, spectrum: &mut [Complex32]) {
        self.add::<S>(spectrum, -1.0);
    }

    pub fn put_back<S: Shape>(&self, spectrum: &mut [Complex32]) {
        self.add::<S>(spectrum, 1.0);
    }

    fn add<S: Shape>(&self, spectrum: &mut [Complex32], times: f32) {
        let (low, high, _) = wide_of::<S>();
        for k in low..=high {
            if let Some(s) = usize::try_from(self.first + k).ok().filter(|i| *i >= 1).and_then(|i| spectrum.get_mut(i)) {
                *s += self.bins[k.rem_euclid(S::CUT as i64) as usize] * times;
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

impl<S: Shape> Transforms<S> {
    /// Rebuilds a signal of which the message is known. `tune` first finds its place more exactly.
    pub fn received(&self, spectrum: &[Complex32], tones: &Tones, place: &mut Place, tune: bool) -> Received {
        let wave = self.wave(tones);
        let cut = self.cut(spectrum, place.hz, true);
        let first = (place.hz / S::BIN_HZ).round() as i64;
        let before = (S::RAMP * SPS) as i32;
        // What was received, seen from the signal: only the fading and the noise are left.
        let seen = |start: i32| -> Vec<Complex32> {
            let at = |i: usize| usize::try_from(start - before + i as i32).ok().filter(|k| *k < S::CUT_PERIOD);
            wave.iter().enumerate().map(|(i, w)| at(i).map_or(ZERO, |k| cut[k] * w.conj())).collect()
        };
        let mut left = seen(place.start);
        let mut off_hz = 0f32;
        if tune {
            let mut best = (steadiness::<S>(&left, 0.0), 0);
            for by in -3..=3 {
                let shifted = seen(place.start + by);
                for j in -4..=4 {
                    let hz = j as f32 * 0.032 * S::TONE_HZ;
                    let s = steadiness::<S>(&shifted, hz);
                    if s > best.0 {
                        best = (s, by);
                        off_hz = hz;
                    }
                }
            }
            place.start += best.1;
            place.hz = first as f32 * S::BIN_HZ + off_hz;
            left = seen(place.start);
        }
        let turned = |i: usize| turn(TAU * off_hz as f64 * i as f64 / S::CUT_RATE as f64);
        left.iter_mut().enumerate().for_each(|(i, l)| *l *= turned(i).conj());
        let fading = smooth(&left, S::SMOOTH);
        let mut bins = vec![ZERO; S::CUT];
        for (i, f) in fading.iter().enumerate() {
            if let Some(k) = usize::try_from(place.start - before + i as i32).ok().filter(|k| *k < S::CUT_PERIOD) {
                bins[k] = f * wave[i] * turned(i);
            }
        }
        self.cut.process(&mut bins);
        Received { first, bins }
    }
}

/// In the rough picture that `find.rs` makes there is a row for every quarter of a symbol, and a step for every half tone.
pub const PER_SYMBOL: usize = 4;
pub const PER_TONE: usize = 2;
/// Nothing can be read that is weaker than this, in dB, also not from three periods together. What comes out lower is the measurement.
pub const WEAKEST: f32 = -28.0;

/// For each row of a picture: whether there was sound then. A part that has not come yet, or got lost, is all zeros.
pub fn heard_when<S: Shape>(sound: &[f32]) -> Vec<bool> {
    let quarters: Vec<bool> = sound.chunks(S::SYMBOL / PER_SYMBOL).map(|c| c.iter().any(|s| *s != 0.0)).collect();
    quarters.windows(PER_SYMBOL).map(|w| w.iter().all(|q| *q)).collect()
}

/// What is left of the band when all messages are taken out, as a picture.
pub struct Background<'a> {
    pub picture: Vec<f32>,
    pub heard: &'a [bool],
}

impl Background<'_> {
    /// The noise near this frequency at the moment of this row, as strong as it is in one of the [`symbols`]. Taken as the
    /// level that a third stays below, so that signals that nobody could read hardly count.
    fn at<S: Shape>(&self, hz: f32, row: usize) -> f32 {
        let bins = S::SYMBOL * PER_TONE / 2;
        let bin = |hz: f32| ((hz / S::TONE_HZ * PER_TONE as f32).max(1.0) as usize).min(bins - 1);
        let mut near = self.picture[row * bins..][bin(hz - 125.0)..bin(hz + 175.0)].to_vec();
        let third = near.len() / 3;
        // For noise, a third lies below 0.405 times the average. The picture is made of both halves of the spectrum.
        *near.select_nth_unstable_by(third, f32::total_cmp).1 / 0.405 / 4.0
    }

    /// The same for each symbol of a message that starts here, over the length of two symbols. None where there was no sound.
    fn during<S: Shape>(&self, place: &Place) -> Vec<Option<f32>> {
        let first = (place.start as f32 * PER_SYMBOL as f32 / SPS as f32).round() as i32;
        let there = |row: i32| usize::try_from(row).ok().filter(|r| self.heard.get(*r) == Some(&true));
        let half = PER_SYMBOL as i32 / 2;
        let rows: Vec<Option<f32>> = (first - half..=first + (S::SYMBOLS * PER_SYMBOL) as i32).map(|r| there(r).map(|r| self.at::<S>(place.hz, r))).collect();
        let around = |k: usize| rows[k * PER_SYMBOL..].iter().take(PER_SYMBOL + 1).flatten();
        (0..S::SYMBOLS).map(|k| rows[k * PER_SYMBOL + half as usize].map(|_| around(k).sum::<f32>() / around(k).count() as f32)).collect()
    }
}

impl<S: Shape> Transforms<S> {
    /// How strong a signal is in dB, against the noise in a band of 2500 Hz.
    ///
    /// Each symbol is compared with the noise of its own moment. A receiver that turns itself up while the band is quiet gives a
    /// second of noise that is a thousand times as strong as the rest, and that says nothing about a signal.
    pub fn strength(&self, spectrum: &[Complex32], tones: &Tones, place: &Place, background: &Background) -> f32 {
        let cut = self.cut(spectrum, place.hz, false);
        let off = place.hz - (place.hz / S::BIN_HZ).round() * S::BIN_HZ;
        let symbols = symbols::<S>(&cut, place.start, off);
        let noise = background.during::<S>(place);
        let ratios = symbols.iter().zip(tones).zip(noise).filter_map(|((s, tone), noise)| Some(s[*tone].norm_sqr() / noise.filter(|n| *n > 0.0)?));
        let (sum, n) = ratios.fold((0.0, 0.0), |(sum, n), r| (sum + r, n + 1.0));
        let snr = 10.0 * ((sum / n - 1.0).max(1e-3) * S::TONE_HZ / 2500.0).log10();
        snr.max(WEAKEST)
    }
}

/// How well a signal stands still when it is turned back by this frequency.
fn steadiness<S: Shape>(left: &[Complex32], hz: f32) -> f32 {
    let step = turn(-TAU * hz as f64 / S::CUT_RATE as f64);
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
fn smooth(left: &[Complex32], halves: [usize; 5]) -> Vec<Complex32> {
    let n = left.len();
    let mut best = (f32::MAX, vec![]);
    for half in halves {
        // The weights are half a wave high in the middle: 1 + cos. A cosine of a difference is a sum of products, so running
        // sums over the whole signal give the sum over any window at once.
        let whole = half as f32 + 1.0;
        let turns: Vec<(f64, f64)> = (0..n).map(|i| (PI * i as f64 / (half + 1) as f64).sin_cos()).collect();
        let mut sums = vec![[0f64; 9]; n + 1];
        for i in 0..n {
            let (re, im, (sin, cos)) = (left[i].re as f64, left[i].im as f64, turns[i]);
            let new = [re, im, re * cos, im * cos, re * sin, im * sin, 1.0, cos, sin];
            sums[i + 1] = std::array::from_fn(|k| sums[i][k] + new[k]);
        }
        let mut miss = 0f32;
        let smoothed: Vec<Complex32> = (0..n)
            .map(|i| {
                let (from, to) = (&sums[i.saturating_sub(half)], &sums[(i + half).min(n - 1) + 1]);
                let d: [f64; 9] = std::array::from_fn(|k| to[k] - from[k]);
                let (sin, cos) = turns[i];
                let weight = d[6] + cos * d[7] + sin * d[8];
                let sum = |k: usize| ((d[k] + cos * d[k + 2] + sin * d[k + 4]) / weight) as f32;
                let out = Complex32::new(sum(0), sum(1));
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
