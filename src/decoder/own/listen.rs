//! Turns the tones that were received at one place into bits, each with how sure it is, and says how well a
//! message fits them.

use std::marker::PhantomData;

use rustfft::num_complex::Complex32;

use super::memory::Groups;
use super::repair::{BITS, Sure, bit};
use super::shape::{MOST_SYMBOLS, STRETCH, Shape, symbol_of, sync_of};
use super::signal::{Symbols, Tones};

/// An idea of how the strength moves during a message: how much the average counts, in symbols, and how many
/// symbols to both sides are looked at.
#[derive(Clone, Copy)]
pub struct Fading(pub f32, pub usize);

/// The symbols, measured against the noise around them.
pub struct Heard<S> {
    /// Each tone times how strong it should be, divided by the noise.
    tones: Symbols,
    /// How strong it should be, as power, divided by the noise.
    expected: [[f32; 8]; MOST_SYMBOLS],
    pub right: usize,
    shape: PhantomData<S>,
}

/// The natural logarithm of the Bessel function I0: how likely a strength is when the phase is not known.
pub struct Bessel(Vec<f32>);

impl Bessel {
    pub fn new() -> Bessel {
        let value = |x: f64| {
            if x >= 12.0 {
                return x - 0.5 * (std::f64::consts::TAU * x).ln() + 1.0 / (8.0 * x);
            }
            let next = |(term, sum): (f64, f64), k: i32| {
                let term = term * x * x / 4.0 / (k * k) as f64;
                (term, sum + term)
            };
            (1..60).fold((1.0, 1.0), next).1.ln()
        };
        Bessel((0..=1601).map(|i| value(i as f64 / 16.0) as f32).collect())
    }

    #[inline(always)]
    fn ln(&self, x: f32) -> f32 {
        let at = x * 16.0;
        let i = at as usize;
        if i >= 1600 {
            return x - 0.5 * (std::f32::consts::TAU * x).ln();
        }
        let part = at - i as f32;
        self.0[i] * (1.0 - part) + self.0[i + 1] * part
    }
}

/// A quick e to the power x, for x of at most 0. Exact to about one in ten thousand. Below -16 it is nothing.
#[inline(always)]
pub fn exp(x: f32) -> f32 {
    let two = x.max(-16.0) * std::f32::consts::LOG2_E;
    let whole = (two - 0.5).trunc();
    let part = (two - whole) * std::f32::consts::LN_2;
    let power = 1.0 + part * (1.0 + part * (0.5 + part * (1.0 / 6.0 + part * (1.0 / 24.0 + part / 120.0))));
    let out = power * f32::from_bits(((whole as i32 + 127) << 23) as u32);
    if x < -16.0 { 0.0 } else { out }
}

fn mean_of_lowest(values: &mut [f32], n: usize) -> f32 {
    values.select_nth_unstable_by(n, f32::total_cmp);
    values[..n].iter().sum::<f32>() / n as f32
}

/// What there is besides the message, for each tone and for each moment: on a busy band it is other stations.
pub struct Noise {
    power: [[f32; 8]; MOST_SYMBOLS],
    by_tone: [f32; 8],
    by_moment: [f32; MOST_SYMBOLS],
    mean: f32,
    /// How strong the message is, on average, going by its sync tones.
    pub signal: f32,
    /// How many of the sync tones are the strongest at their moment.
    pub right: usize,
}

/// For noise, the average of the lowest `n` of all tones at one moment, against the average of all.
fn lowest(n: usize, all: usize) -> f32 {
    let one = |i: usize| (0..=i).map(|k| 1.0 / (all - k) as f32).sum::<f32>();
    (0..n).map(one).sum::<f32>() / n as f32
}

impl Noise {
    /// None if too much of the message was before or after the sound.
    pub fn new<S: Shape>(symbols: &Symbols) -> Option<Noise> {
                let power: [[f32; 8]; MOST_SYMBOLS] = symbols.map(|s| s.map(|t| t.norm_sqr()));
        let there: Vec<&[f32; 8]> = power[..S::SYMBOLS].iter().filter(|p| p[0] > 0.0).collect();
        if there.len() < S::LEAST_SYMBOLS {
            return None;
        }
        // For noise, the average of the lowest 70% is 0.484 times that of all.
        let mut by_tone = [1f32; 8];
        for (t, noise) in by_tone[..S::TONES].iter_mut().enumerate() {
            let mut all: Vec<f32> = there.iter().map(|p| p[t]).collect();
            *noise = mean_of_lowest(&mut all, there.len() * 7 / 10) / 0.484;
        }
        let mean = by_tone[..S::TONES].iter().sum::<f32>() / S::TONES as f32;
        by_tone[..S::TONES].iter_mut().for_each(|n| *n = 0.85 * *n + 0.15 * mean);
        let half = S::TONES * 5 / 8;
        let usual = lowest(half, S::TONES);
        let at_moment: [f32; MOST_SYMBOLS] = std::array::from_fn(|k| {
            let mut all: [f32; 8] = std::array::from_fn(|t| power[k][t] / by_tone[t]);
            mean_of_lowest(&mut all[..S::TONES], half) / usual
        });
        let by_moment: [f32; MOST_SYMBOLS] = std::array::from_fn(|k| {
            let (mut sum, mut weights) = (S::NOISE_ALL, S::NOISE_ALL);
            let far = S::NOISE_NEAR.len() - 1;
            for i in k.saturating_sub(far)..=k + far {
                let w = S::NOISE_NEAR[i.abs_diff(k)];
                if i < S::SYMBOLS && power[i][0] > 0.0 {
                    sum += w * at_moment[i];
                    weights += w;
                }
            }
            sum / weights
        });
        let (mut sum, mut weights, mut right) = (0.0, 0.0, 0);
        for (k, tone) in sync_of::<S>() {
            if power[k][0] > 0.0 {
                let n = by_moment[k] * by_tone[tone];
                right += usize::from(power[k].iter().all(|p| *p <= power[k][tone]));
                sum += (power[k][tone] / n).min(60.0) - 1.0;
                weights += 1.0 / n;
            }
        }
        Some(Noise { power, by_tone, by_moment, mean, signal: (sum / weights).max(1.5 * mean), right })
    }

    /// The noise in one tone at one moment.
    pub fn at(&self, symbol: usize, tone: usize) -> f32 {
        self.by_moment[symbol] * self.by_tone[tone]
    }
}

impl<S: Shape> Heard<S> {
    pub fn new(symbols: &Symbols, noise: &Noise, fading: Fading) -> Heard<S> {
        let Noise { power, by_tone, by_moment, mean, signal, right } = noise;
        // The strength at each moment, from the strongest tone. Noise alone would give this much.
        let usual: f32 = (1..=S::TONES).map(|n| 1.0 / n as f32).sum();
        let above: [f32; MOST_SYMBOLS] = std::array::from_fn(|k| {
            let top = (0..S::TONES).map(|t| power[k][t] / (by_moment[k] * by_tone[t])).fold(0.0, f32::max);
            (top * by_moment[k] - usual).min(30.0 * signal / mean)
        });
        let Fading(steady, reach) = fading;
        let mut out = Heard { tones: [[Complex32::default(); 8]; MOST_SYMBOLS], expected: [[0.0; 8]; MOST_SYMBOLS], right: *right, shape: PhantomData };
        let is_there = |k: &usize| power[*k][0] > 0.0;
        for k in (0..S::SYMBOLS).filter(is_there) {
            let near = k.saturating_sub(reach)..=(k + reach).min(S::SYMBOLS - 1);
            let (sum, n) = near.filter(is_there).fold((0.0, 0.0), |(s, n), i| (s + above[i], n + 1.0));
            let strength = ((steady * signal / mean + sum) / (steady + n) * mean).max(0.02 * signal);
            for t in 0..S::TONES {
                let one = 1.0 / (by_moment[k] * by_tone[t]);
                out.tones[k][t] = symbols[k][t] * (strength.sqrt() * one);
                out.expected[k][t] = strength * one;
            }
        }
        out
    }

    /// Goes through the message in blocks of `n` symbols: for each its first group of bits, how many
    /// groups, and for every pattern of those bits how well it fits.
    #[inline(always)]
    fn blocks(&self, n: usize, bessel: &Bessel, mut each: impl FnMut(usize, usize, &mut [f32])) {
        let mut fits = [0f32; 512];
        for stretch in (0..S::DATA).step_by(STRETCH) {
            for first in (0..STRETCH).step_by(n) {
                let (from, n) = (stretch + first, n.min(STRETCH - first));
                // Pattern by pattern, one more symbol at a time.
                let mut sums = [(Complex32::default(), 0f32); 512];
                let mut count = 1;
                for group in from..from + n {
                    let k = symbol_of::<S>(group);
                    for h in (0..count).rev() {
                        let (sum, expected) = sums[h];
                        for (bits, tone) in S::GRAY.iter().enumerate() {
                            sums[h * S::TONES + bits] = (sum + self.tones[k][*tone], expected + self.expected[k][*tone]);
                        }
                    }
                    count *= S::TONES;
                }
                for (fit, (sum, expected)) in fits.iter_mut().zip(&sums[..count]) {
                    *fit = bessel.ln(2.0 * sum.norm_sqr().sqrt()) - expected;
                }
                each(from, n, &mut fits[..count]);
            }
        }
    }

    /// How sure each bit is, when `n` symbols at a time are heard as one.
    #[inline(always)]
    pub fn bits(&self, n: usize, bessel: &Bessel) -> Sure {
        /// So that no bit is ever quite certain.
        const DOUBT: f32 = 1e-3;
        let mut out = [0f32; BITS];
        self.blocks(n, bessel, |from, n, fits| {
            let top = fits.iter().fold(f32::MIN, |m, f| m.max(*f));
            fits.iter_mut().for_each(|f| *f = exp(*f - top));
            // From the last bit to the first: add up those with a 1, then put both kinds together.
            let mut count = fits.len();
            for b in (from * S::BITS..(from + n) * S::BITS).rev() {
                count /= 2;
                let (mut zeros, mut ones) = ([0f32; 4], [0f32; 4]);
                for i in 0..count {
                    let (zero, one) = (fits[2 * i], fits[2 * i + 1]);
                    zeros[i % 4] += zero;
                    ones[i % 4] += one;
                    fits[i] = zero + one;
                }
                let (zeros, ones) = (zeros.iter().sum::<f32>(), ones.iter().sum::<f32>());
                let doubt = (zeros + ones) * DOUBT;
                out[b] = ((ones + doubt) / (zeros + doubt)).ln();
            }
        });
        let scramble = S::scramble();
        if scramble.0 != 0 {
            // The bits as they were before they were turned over.
            out.iter_mut().enumerate().filter(|(b, _)| bit(&scramble, *b)).for_each(|(_, s)| *s = -*s);
        }
        out
    }

    /// Tables to score many messages quickly.
    #[inline(always)]
    pub fn scores(&self, n: usize, bessel: &Bessel) -> Vec<Score> {
        let mut out = vec![];
        let scramble = S::scramble();
        self.blocks(n, bessel, |from, n, fits| {
            evidence(fits);
            let turned = (from * S::BITS..(from + n) * S::BITS).fold(0, |h, b| h << 1 | usize::from(bit(&scramble, b)));
            let values = (0..fits.len()).map(|h| fits[h ^ turned]).collect();
            out.push(Score { first: from, n, bits: S::BITS, values });
        });
        out
    }

    /// How much better this message explains what was received than chance does, as a natural logarithm, when `n`
    /// symbols at a time are heard as one. Only from this group of bits on.
    pub fn evidence(&self, tones: &Tones, first: usize, n: usize, bessel: &Bessel) -> f32 {
        let mut out = 0.0;
        self.blocks(n, bessel, |from, n, fits| {
            if from < first {
                return;
            }
            evidence(fits);
            let bits = |k: usize| S::GRAY.iter().position(|t| *t == tones[k]).unwrap_or(0);
            out += fits[(from..from + n).map(symbol_of::<S>).fold(0, |h, k| h << S::BITS | bits(k))];
        });
        out
    }
}

/// Turns how well each pattern fits into how much that speaks for it. One symbol in twenty may be spoiled by
/// something else, so a single bad one does not condemn a message.
fn evidence(fits: &mut [f32]) {
    let top = fits.iter().fold(f32::MIN, |m, f| m.max(*f));
    let sum: f32 = fits.iter().map(|f| (f - top).exp()).sum();
    let n = fits.len() as f32;
    fits.iter_mut().for_each(|f| *f = (0.95 * n * (*f - top).exp() / sum + 0.05).ln());
}

/// How well each pattern fits one block of symbols.
pub struct Score {
    first: usize,
    n: usize,
    /// Bits in each group.
    bits: usize,
    values: Vec<f32>,
}

impl Score {
    #[cfg(test)]
    pub fn new(first: usize, n: usize, bits: usize, values: Vec<f32>) -> Score {
        Score { first, n, bits, values }
    }

    /// The pattern of a message in this block, given as its groups of bits.
    pub fn pattern(&self, groups: &Groups) -> u16 {
        groups[self.first..self.first + self.n].iter().fold(0, |h, g| h << self.bits | u16::from(*g))
    }

    /// What this block says about a message with this pattern.
    #[inline(always)]
    pub fn of(&self, pattern: u16) -> f32 {
        self.values[pattern as usize]
    }

    /// The same number as [`Heard::evidence`] gives, for a message as groups of bits.
    pub fn all_of(scores: &[Score], groups: &Groups) -> f32 {
        scores.iter().map(|s| s.of(s.pattern(groups))).sum()
    }

    /// The same, when these bits of the message are known already: only what the others say. For each block it is held against
    /// all patterns that have those bits.
    pub fn beyond(scores: &[Score], groups: &Groups, known: &Groups) -> f32 {
        let one = |s: &Score| {
            let (mine, known) = (s.pattern(groups), s.pattern(known));
            let (sum, n) = (0..).zip(&s.values).filter(|(p, _)| (p ^ mine) & known == 0).fold((0.0, 0.0), |(sum, n), (_, v)| (sum + v.exp(), n + 1.0));
            s.of(mine) - (sum / n).ln()
        };
        scores.iter().map(one).sum()
    }

    /// Whether the message fits as well as the right one should, see [`as_expected`].
    pub fn as_expected(scores: &[Score], groups: &Groups) -> f32 {
        as_expected(scores.iter().map(|s| (&s.values[..], s.pattern(groups) as usize)))
    }
}

/// How well a message fits next to how well the right one would. For each block what every pattern says, and which one the
/// message has there. How loud the patterns are tells how likely each is, and so what the right message says on average, and
/// how far it can be from that by chance. The answer counts in such steps: 0 is as it should be, -5 is far too little.
pub fn as_expected<'a>(blocks: impl Iterator<Item = (&'a [f32], usize)>) -> f32 {
    let (mut off, mut spread) = (0.0, 1.0);
    for (values, mine) in blocks {
        // The other way round from [`evidence`].
        let likely = |v: f32| (v.exp() - 0.05).max(0.0) / (0.95 * values.len() as f32);
        let mean: f32 = values.iter().map(|v| likely(*v) * v).sum();
        off += values[mine] - mean;
        spread += values.iter().map(|v| likely(*v) * (v - mean).powi(2)).sum::<f32>();
    }
    off / spread.sqrt()
}
