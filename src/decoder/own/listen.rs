//! Turns the tones that were received at one place into bits, each with how sure it is, and says how well a
//! message fits them.

use rustfft::num_complex::Complex32;

use super::memory::Groups;
use super::repair::{BITS, Sure};
use super::signal::{DATA, GRAY, SYMBOLS, SYNC, SYNC_AT, Symbols, Tones, symbol_of};

/// Fewer symbols than this are not enough to try.
const LEAST_SYMBOLS: usize = 45;

/// An idea of how the strength moves during a message: how much the average counts, in symbols, and how many
/// symbols to both sides are looked at.
#[derive(Clone, Copy)]
pub struct Fading(f32, usize);

/// Slowly changing, always the same, and fast.
pub const FADINGS: [Fading; 3] = [Fading(4.0, 4), Fading(1000.0, 4), Fading(1.0, 2)];

/// The symbols, measured against the noise around them.
pub struct Heard {
    /// Each tone times how strong it should be, divided by the noise.
    tones: Symbols,
    /// How strong it should be, as power, divided by the noise.
    expected: [[f32; 8]; SYMBOLS],
    pub right: usize,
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
fn exp(x: f32) -> f32 {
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
    power: [[f32; 8]; SYMBOLS],
    by_tone: [f32; 8],
    by_moment: [f32; SYMBOLS],
    mean: f32,
    /// How strong the message is, on average, going by its sync tones.
    signal: f32,
    /// How many of the 21 sync tones are the strongest at their moment.
    pub right: usize,
}

impl Noise {
    /// None if too much of the message was before or after the sound.
    pub fn new(symbols: &Symbols) -> Option<Noise> {
        let power: [[f32; 8]; SYMBOLS] = symbols.map(|s| s.map(|t| t.norm_sqr()));
        let there: Vec<&[f32; 8]> = power.iter().filter(|p| p[0] > 0.0).collect();
        if there.len() < LEAST_SYMBOLS {
            return None;
        }
        // For noise, the mean of the lowest 70% is 0.484 times the mean of all, and that of the lowest five of
        // eight is 0.469 times.
        let mut by_tone: [f32; 8] = std::array::from_fn(|t| {
            let mut all: Vec<f32> = there.iter().map(|p| p[t]).collect();
            mean_of_lowest(&mut all, there.len() * 7 / 10) / 0.484
        });
        let mean = by_tone.iter().sum::<f32>() / 8.0;
        by_tone.iter_mut().for_each(|n| *n = 0.85 * *n + 0.15 * mean);
        let at_moment: [f32; SYMBOLS] = std::array::from_fn(|k| {
            let mut all: [f32; 8] = std::array::from_fn(|t| power[k][t] / by_tone[t]);
            mean_of_lowest(&mut all, 5) / 0.469
        });
        let by_moment: [f32; SYMBOLS] = std::array::from_fn(|k| {
            let (mut sum, mut weights) = (6.0, 6.0);
            for (i, w) in [(k.wrapping_sub(1), 2.0), (k, 5.0), (k + 1, 2.0)] {
                if i < SYMBOLS && power[i][0] > 0.0 {
                    sum += w * at_moment[i];
                    weights += w;
                }
            }
            sum / weights
        });
        let (mut sum, mut weights, mut right) = (0.0, 0.0, 0);
        for (k, tone) in SYNC_AT.iter().flat_map(|at| SYNC.iter().enumerate().map(move |(n, t)| (at + n, *t))) {
            if power[k][0] > 0.0 {
                let n = by_moment[k] * by_tone[tone];
                right += usize::from(power[k].iter().all(|p| *p <= power[k][tone]));
                sum += (power[k][tone] / n).min(60.0) - 1.0;
                weights += 1.0 / n;
            }
        }
        Some(Noise { power, by_tone, by_moment, mean, signal: (sum / weights).max(1.5 * mean), right })
    }
}

impl Heard {
    pub fn new(symbols: &Symbols, noise: &Noise, fading: Fading) -> Heard {
        let Noise { power, by_tone, by_moment, mean, signal, right } = noise;
        // The strength at each moment, from the strongest tone: noise alone would give 2.72.
        let above: [f32; SYMBOLS] = std::array::from_fn(|k| {
            let top = (0..8).map(|t| power[k][t] / (by_moment[k] * by_tone[t])).fold(0.0, f32::max);
            (top * by_moment[k] - 2.72).min(30.0 * signal / mean)
        });
        let Fading(steady, reach) = fading;
        let mut out = Heard { tones: [[Complex32::default(); 8]; SYMBOLS], expected: [[0.0; 8]; SYMBOLS], right: *right };
        let is_there = |k: &usize| power[*k][0] > 0.0;
        for k in (0..SYMBOLS).filter(is_there) {
            let near = k.saturating_sub(reach)..=(k + reach).min(SYMBOLS - 1);
            let (sum, n) = near.filter(is_there).fold((0.0, 0.0), |(s, n), i| (s + above[i], n + 1.0));
            let strength = ((steady * signal / mean + sum) / (steady + n) * mean).max(0.02 * signal);
            for t in 0..8 {
                let one = 1.0 / (by_moment[k] * by_tone[t]);
                out.tones[k][t] = symbols[k][t] * (strength.sqrt() * one);
                out.expected[k][t] = strength * one;
            }
        }
        out
    }

    /// Goes through the message in blocks of `n` symbols: for each its first group of three bits, how many
    /// groups, and for every pattern of those bits how well it fits.
    #[inline(always)]
    fn blocks(&self, n: usize, bessel: &Bessel, mut each: impl FnMut(usize, usize, &mut [f32])) {
        let mut fits = [0f32; 512];
        for half in [0, DATA / 2] {
            for first in (0..DATA / 2).step_by(n) {
                let (from, n) = (half + first, n.min(DATA / 2 - first));
                // Pattern by pattern, one more symbol at a time.
                let mut sums = [(Complex32::default(), 0f32); 512];
                let mut count = 1;
                for group in from..from + n {
                    let k = symbol_of(group);
                    for h in (0..count).rev() {
                        let (sum, expected) = sums[h];
                        for (bits, tone) in GRAY.iter().enumerate() {
                            sums[h * 8 + bits] = (sum + self.tones[k][*tone], expected + self.expected[k][*tone]);
                        }
                    }
                    count *= 8;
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
            for b in (from * 3..(from + n) * 3).rev() {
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
        out
    }

    /// Tables to score many messages quickly.
    #[inline(always)]
    pub fn scores(&self, n: usize, bessel: &Bessel) -> Vec<Score> {
        let mut out = vec![];
        self.blocks(n, bessel, |from, n, fits| {
            evidence(fits);
            out.push(Score { first: from, n, values: fits.to_vec() });
        });
        out
    }

    /// How much better this message explains what was received than chance does, as a natural logarithm.
    pub fn evidence(&self, tones: &Tones, bessel: &Bessel) -> f32 {
        (0..DATA)
            .map(symbol_of)
            .map(|k| {
                let mut fits: [f32; 8] = std::array::from_fn(|t| bessel.ln(2.0 * self.tones[k][t].norm()) - self.expected[k][t]);
                evidence(&mut fits);
                fits[tones[k]]
            })
            .sum()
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
    values: Vec<f32>,
}

impl Score {
    /// What this block says about a message, given as its 58 groups of three bits.
    #[inline(always)]
    pub fn of(&self, groups: &Groups) -> f32 {
        let pattern = groups[self.first..self.first + self.n].iter().fold(0, |h, g| h << 3 | *g as usize);
        self.values[pattern]
    }
}
