//! From the tones at one place to how sure each bit is.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::band::{Band, Cut, Place};
use super::shape::{Kind, Shape};
use super::{blocks, chain};

/// The logarithm of the Bessel function I0: how much a tone of a known strength explains (Abramowitz and Stegun).
fn bessel(x: f32) -> f32 {
    if x < 3.75 {
        let t = (x / 3.75) * (x / 3.75);
        (1.0 + t * (3.5156229 + t * (3.0899424 + t * (1.2067492 + t * (0.2659732 + t * (0.0360768 + t * 0.0045813)))))).ln()
    } else {
        let t = 3.75 / x;
        x - 0.5 * x.ln() + (0.398_942_3 + t * (0.01328592 + t * 0.00225319)).ln()
    }
}

/// What was heard of a message.
#[derive(Clone)]
pub enum Heard {
    /// For each bit, the logarithm of how much more likely a one is than a zero.
    Bits(Vec<f32>),
    /// For each number, the logarithm of how much more likely each value is than a blind guess.
    Numbers(Box<blocks::Heard>),
}

/// The tones of all symbols at a place, against the noise.
pub struct Tones {
    /// Half of the samples per symbol: how many steps there are.
    steps: usize,
    all: Vec<Complex32>,
    /// The power of the message in one symbol, against that of the noise in one step.
    pub strength: f32,
}

/// Cuts out a signal and measures it.
pub struct Ear {
    cut: Cut,
    fft: Arc<dyn Fft<f32>>,
    noise: f32,
}

impl Ear {
    pub fn new(band: &Band, shape: &Shape, hz: f64, noise: f32) -> Ear {
        let above = shape.tones * shape.apart;
        let sps = (above + 6).next_power_of_two().max(32);
        let cut = band.cut(hz + above as f64 / 2.0 * shape.step_hz(), sps);
        Ear { cut, fft: FftPlanner::new().plan_fft_forward(sps), noise }
    }

    /// How clear the known tones are here.
    fn clear(&self, place: &Place, shape: &Shape, spread: usize) -> f32 {
        let sps = self.cut.sps;
        let power = |tones: &[Complex32], t: usize| (0..=2 * spread).map(|i| tones[(t * shape.apart + i + sps - spread) % sps].norm_sqr()).sum::<f32>();
        match shape.kind {
            Kind::Pairs => {
                let all = self.cut.tones(place, shape, 0..shape.known.len(), &*self.fft);
                all.chunks_exact(sps).zip(&shape.known).map(|(t, k)| (power(t, 1) + power(t, 3) - power(t, 0) - power(t, 2)) * if *k { 1.0 } else { -1.0 }).sum()
            }
            _ => {
                let known = shape.known.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i);
                self.cut.tones(place, shape, known, &*self.fft).chunks_exact(sps).map(|t| power(t, 0)).sum()
            }
        }
    }

    /// The exact place, close to this one.
    pub fn exactly(&self, place: Place, shape: &Shape, drifts: bool, spread: usize) -> Place {
        let mut best = (self.clear(&place, shape, spread), place);
        let (mut hz, mut start) = (shape.step_hz() / 4.0 * (1 + spread) as f64, 0.125 / shape.step_hz());
        for _ in 0..4 {
            for _ in 0..3 {
                let here = best.1;
                let mut near = vec![Place { hz: here.hz + hz, ..here }, Place { hz: here.hz - hz, ..here }, Place { start: here.start + start, ..here }, Place { start: here.start - start, ..here }];
                if drifts {
                    near.extend([Place { drift: here.drift + 2.0 * hz, ..here }, Place { drift: here.drift - 2.0 * hz, ..here }]);
                }
                for p in near {
                    let clear = self.clear(&p, shape, spread);
                    if clear > best.0 {
                        best = (clear, p);
                    }
                }
                if best.1 == here {
                    break;
                }
            }
            hz /= 2.0;
            start /= 2.0;
        }
        best.1
    }

    /// The exact place, by how well the whole message sounds like one, whatever it says. It is sharper than the
    /// known tones alone, because the symbols are taken together.
    pub fn sharper(&self, place: Place, shape: &Shape, drifts: bool, together: usize) -> Place {
        let clear = |p: &Place| self.tones(p, shape).heard(shape, together, 0).1;
        let mut best = (clear(&place), place);
        let (mut hz, mut start) = (shape.step_hz() / 8.0, 1.0 / 16.0 / shape.step_hz());
        if shape.kind == Kind::SixtyFour {
            // The tones are so far apart that a very small step in time makes a difference.
            let step = 0.25 / (shape.tones * shape.apart) as f64 / shape.step_hz();
            for i in -24..=24 {
                let p = Place { start: place.start + i as f64 * step, ..place };
                let clear = clear(&p);
                if clear > best.0 {
                    best = (clear, p);
                }
            }
            (hz, start) = (hz / 4.0, step / 2.0);
        }
        for _ in 0..3 {
            for _ in 0..3 {
                let here = best.1;
                let mut near = vec![Place { hz: here.hz + hz, ..here }, Place { hz: here.hz - hz, ..here }, Place { start: here.start + start, ..here }, Place { start: here.start - start, ..here }];
                if drifts {
                    near.extend([Place { drift: here.drift + 2.0 * hz, ..here }, Place { drift: here.drift - 2.0 * hz, ..here }]);
                }
                for p in near {
                    let clear = clear(&p);
                    if clear > best.0 {
                        best = (clear, p);
                    }
                }
                if best.1 == here {
                    break;
                }
            }
            hz /= 2.0;
            start /= 2.0;
        }
        best.1
    }

    pub fn tones(&self, place: &Place, shape: &Shape) -> Tones {
        let sps = self.cut.sps;
        let mut all = self.cut.tones(place, shape, 0..shape.known.len(), &*self.fft);
        let scale = 1.0 / (sps as f32 * self.noise.sqrt());
        all.iter_mut().for_each(|z| *z *= scale);
        let mut t = Tones { steps: sps, all, strength: 0.0 };
        t.strength = t.strength_with(shape, 0).max(0.5);
        t
    }
}

impl Tones {
    fn at(&self, symbol: usize, step: usize) -> Complex32 {
        self.all[symbol * self.steps + step % self.steps]
    }

    /// The power in a tone, with that of its neighbours if the signal is smeared out.
    fn power(&self, shape: &Shape, symbol: usize, tone: usize, spread: usize) -> f32 {
        (0..=2 * spread).map(|i| self.at(symbol, tone * shape.apart + i + self.steps - spread).norm_sqr()).sum()
    }

    fn strength_with(&self, shape: &Shape, spread: usize) -> f32 {
        let noise = (2 * spread + 1) as f32;
        let known = shape.known.iter().enumerate();
        let (sum, n) = match shape.kind {
            Kind::Pairs => known.map(|(s, k)| self.power(shape, s, usize::from(*k), spread) + self.power(shape, s, usize::from(*k) + 2, spread) - 2.0 * noise).fold((0.0, 0), |a, p| (a.0 + p, a.1 + 1)),
            _ => known.filter(|(_, k)| **k).map(|(s, _)| self.power(shape, s, 0, spread) - noise).fold((0.0, 0), |a, p| (a.0 + p, a.1 + 1)),
        };
        sum / n as f32
    }

    /// The strength when it is known what was sent.
    pub fn strength_of(&self, shape: &Shape, sent: &[usize], spread: usize) -> f32 {
        let sum: f32 = sent.iter().enumerate().map(|(s, t)| self.power(shape, s, *t, spread) - (2 * spread + 1) as f32).sum();
        sum / sent.len() as f32
    }

    /// How sure each bit is. `together`: this many symbols are taken as one, which works if the signal is steady.
    /// `spread`: a tone takes up this many steps on both sides. Also says how clear the message is, whatever it says.
    pub fn heard(&self, shape: &Shape, together: usize, spread: usize) -> (Heard, f32) {
        let steps = (2 * spread + 1) as f32;
        let mut strength = self.strength_with(shape, spread).max(0.5);
        if shape.kind == Kind::SixtyFour {
            // Parts of other signals in a few of the known tones do not make this one strong. And more than this is not
            // needed to be sure; to count on it would be wrong for a signal that fades.
            let mut all: Vec<f32> = (0..shape.known.len()).filter(|s| shape.known[*s]).map(|s| self.power(shape, s, 0, spread)).collect();
            let half = all.len() / 2;
            strength = strength.min(1.2 * (*all.select_nth_unstable_by(half, f32::total_cmp).1 - steps + 0.5)).clamp(0.5, 5.0 * steps);
        }
        // For a steady tone, and for one that is smeared out and comes and goes.
        let gain = strength / steps / (1.0 + strength / steps);
        let one = |s: usize, tone: usize| if spread == 0 { bessel(2.0 * (strength * self.at(s, tone * shape.apart).norm_sqr()).sqrt()) } else { gain * self.power(shape, s, tone, spread) };
        if shape.kind == Kind::SixtyFour {
            // The noise in each tone and at each moment, because neither is the same everywhere. A whistle in the band
            // sounds in one tone all the time; the message uses a tone once or twice, so what is there half of the
            // time is not the message.
            let middle = |mut p: Vec<f32>| {
                let half = p.len() / 2;
                *p.select_nth_unstable_by(half, f32::total_cmp).1 / if spread == 0 { 0.693 } else { steps }
            };
            let in_tone: Vec<f32> = (0..64).map(|v| middle((0..shape.known.len()).map(|s| self.power(shape, s, v + 2, spread)).collect()).max(0.2)).collect();
            let mut out = Box::new([[0f32; 64]; blocks::N]);
            let mut clear = 0.0;
            for (row, s) in out.iter_mut().zip((0..shape.known.len()).filter(|s| !shape.known[*s])) {
                let now = middle((0..64).map(|v| self.power(shape, s, v + 2, spread) / in_tone[v]).collect()).max(1.0);
                // The known tones close by say in which phase the tone has to be.
                let near = s.saturating_sub(together - 1)..(s + together).min(shape.known.len());
                let known: Complex32 = near.filter(|n| shape.known[*n]).map(|n| self.at(n, 0)).sum();
                for (v, l) in row.iter_mut().enumerate() {
                    let noise = in_tone[v] * now;
                    *l = match (spread, together) {
                        (0, 1) => bessel(2.0 * (strength * self.at(s, (v + 2) * shape.apart).norm_sqr()).sqrt() / noise) - strength / noise,
                        (0, _) => bessel(2.0 * strength.sqrt() * (known + self.at(s, (v + 2) * shape.apart) / noise).norm()) - strength / noise,
                        _ => {
                            let gain = strength / steps / noise;
                            gain / (1.0 + gain) * self.power(shape, s, v + 2, spread) / noise - steps * (1.0 + gain).ln()
                        }
                    };
                }
                let most = row.iter().copied().fold(f32::MIN, f32::max);
                let sum: f32 = row.iter().map(|l| (l - most).exp()).sum();
                let average = most + (sum / 64.0).ln();
                row.iter_mut().for_each(|l| *l -= average);
                clear += average;
            }
            return (Heard::Numbers(out), clear);
        }
        let (mut out, mut clear) = (vec![], 0.0);
        let symbols: Vec<usize> = (0..shape.known.len()).collect();
        for block in symbols.chunks(together) {
            // The tones that each symbol can have, with the bits they stand for.
            let choices: Vec<Vec<(usize, usize)>> = block
                .iter()
                .map(|s| match (shape.kind, shape.known[*s]) {
                    (Kind::Pairs, k) => (0..2).map(|b| (usize::from(k) + 2 * b, b)).collect(),
                    (_, true) => vec![(0, 0)],
                    _ => (0..8).map(|b| (1 + (b ^ b >> 1), b)).collect(),
                })
                .collect();
            let bits_of = |c: &Vec<(usize, usize)>| c.len().trailing_zeros() as usize;
            let bits: usize = choices.iter().map(bits_of).sum();
            let mut level = vec![0f32; 1 << bits];
            for (all, l) in level.iter_mut().enumerate() {
                let (mut left, mut sum, mut apart) = (all, Complex32::new(0.0, 0.0), 0.0);
                for (s, c) in block.iter().zip(&choices).rev() {
                    let (tone, _) = c[left & (c.len() - 1)];
                    left >>= bits_of(c);
                    if together == 1 {
                        apart += one(*s, tone);
                    } else {
                        sum += self.at(*s, tone * shape.apart);
                    }
                }
                *l = if together == 1 { apart } else { bessel(2.0 * (strength * sum.norm_sqr()).sqrt()) };
            }
            let most = level.iter().copied().fold(f32::MIN, f32::max);
            clear += most + (level.iter().map(|l| (l - most).exp()).sum::<f32>() / level.len() as f32).ln();
            for b in (0..bits).rev() {
                let mut sums = [1e-30f32; 2];
                for (all, l) in level.iter().enumerate() {
                    sums[all >> b & 1] += (l - most).exp();
                }
                out.push((sums[1] / sums[0]).ln().clamp(-20.0, 20.0));
            }
        }
        // The empty bit: at the start of JT4, at the end of JT9.
        match (shape.kind, out.len() % 2) {
            (Kind::Pairs, 1) => drop(out.remove(0)),
            (_, 1) => drop(out.pop()),
            _ => {}
        }
        (Heard::Bits(out), clear)
    }
}

impl Heard {
    /// The same message once more: the evidence adds up.
    pub fn add(&mut self, other: &Heard) {
        match (self, other) {
            (Heard::Bits(a), Heard::Bits(b)) => a.iter_mut().zip(b).for_each(|(a, b)| *a += b),
            (Heard::Numbers(a), Heard::Numbers(b)) => a.iter_mut().flatten().zip(b.iter().flatten()).for_each(|(a, b)| *a += b),
            _ => {}
        }
    }

    /// The message that fits best, and the evidence for it.
    pub fn read(&self, shape: &Shape, keep: usize, tries: usize) -> (u128, f32) {
        match self {
            Heard::Bits(b) => {
                let (m, _) = chain::read(b, shape.bits, keep);
                (m, chain::evidence(b, &chain::protect(m, shape.bits)))
            }
            Heard::Numbers(n) => blocks::read(n, tries),
        }
    }

    pub fn evidence(&self, sent: &Sent) -> f32 {
        match (self, sent) {
            (Heard::Bits(b), Sent::Bits(s)) => chain::evidence(b, s),
            (Heard::Numbers(n), Sent::Numbers(s)) => blocks::fit(n, s),
            _ => 0.0,
        }
    }
}

/// A message as it is sent, to compare with.
pub enum Sent {
    Bits(Vec<u8>),
    Numbers(Box<blocks::Word>),
}

impl Sent {
    pub fn new(shape: &Shape, message: u128) -> Sent {
        if shape.kind == Kind::SixtyFour { Sent::Numbers(Box::new(blocks::protect(message))) } else { Sent::Bits(chain::protect(message, shape.bits)) }
    }
}
