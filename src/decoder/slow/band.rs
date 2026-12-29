//! The sound of a period, and small pieces of the band cut out of it.

use std::f64::consts::TAU;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;

use super::shape::Shape;
use crate::decoder::RATE;

pub const ZERO: Complex32 = Complex32::new(0.0, 0.0);

/// The whole sound as frequencies.
pub struct Band {
    bins: Vec<Complex32>,
    /// Width of one of them.
    bin_hz: f64,
    /// Symbols that fit in the sound.
    symbols: usize,
}

/// A piece of the band, with just enough samples for it.
pub struct Cut {
    data: Vec<Complex32>,
    /// Samples in a symbol.
    pub sps: usize,
    /// This frequency is at zero.
    pub hz: f64,
}

/// Where a signal is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Of the known tone, or the lowest one, in the middle of the message.
    pub hz: f64,
    /// Start of the message in seconds.
    pub start: f64,
    /// How much the frequency moves from the start to the end of the message, in hertz.
    pub drift: f64,
}

impl Band {
    pub fn new(sound: &[f32], shape: &Shape) -> Band {
        let mut bins: Vec<Complex32> = sound.iter().take(shape.samples).map(|s| Complex32::new(*s, 0.0)).collect();
        bins.resize(shape.samples, ZERO);
        FftPlanner::new().plan_fft_forward(shape.samples).process(&mut bins);
        bins.truncate(shape.samples / 2);
        Band { bins, bin_hz: RATE as f64 / shape.samples as f64, symbols: shape.per }
    }

    /// The part around `hz` that `sps` samples per symbol have room for.
    pub fn cut(&self, hz: f64, sps: usize) -> Cut {
        let n = self.symbols * sps;
        let middle = (hz / self.bin_hz).round() as isize;
        let mut data = vec![ZERO; n];
        for i in 0..n as isize {
            let from = i - n as isize / 2;
            if let Some(b) = usize::try_from(middle + from).ok().and_then(|b| self.bins.get(b)) {
                data[from.rem_euclid(n as isize) as usize] = *b / (2 * self.bins.len()) as f32;
            }
        }
        FftPlanner::new().plan_fft_inverse(n).process(&mut data);
        Cut { data, sps, hz: middle as f64 * self.bin_hz }
    }
}

impl Cut {
    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn sample(&self, i: isize) -> Complex32 {
        usize::try_from(i).ok().and_then(|i| self.data.get(i)).copied().unwrap_or(ZERO)
    }

    /// The tones in each of these symbols of a message, as steps above the frequency of the place.
    pub fn tones(&self, place: &Place, shape: &Shape, which: impl Iterator<Item = usize>, fft: &dyn rustfft::Fft<f32>) -> Vec<Complex32> {
        let n = shape.known.len() * self.sps;
        let rate = self.sps as f64 * shape.step_hz();
        let start = (place.start * rate).round() as isize;
        let mut out = Vec::with_capacity(n);
        for s in which {
            let at = s * self.sps;
            // How far through the message this is, from its middle: -0.5 to 0.5.
            let along = at as f64 / n as f64 - 0.5;
            let turns = ((place.hz - self.hz) * at as f64 + place.drift * (along * along - 0.25) / 2.0 * n as f64) / rate;
            let turn = (place.hz - self.hz + place.drift * (along + 0.5 / shape.known.len() as f64)) / rate;
            let mut now = Complex32::from_polar(1.0, -(turns.fract() * TAU) as f32);
            let step = Complex32::from_polar(1.0, -(turn.fract() * TAU) as f32);
            for i in 0..self.sps {
                out.push(self.sample(start + (at + i) as isize) * now);
                now *= step;
            }
        }
        fft.process(&mut out);
        // The start is hardly ever right on a sample. That turns the high tones, as seen from the low ones.
        let rest = (place.start * rate - start as f64) / self.sps as f64;
        let turns: Vec<Complex32> = (0..self.sps).map(|k| Complex32::from_polar(1.0, (k as f64 * rest * TAU) as f32)).collect();
        for tones in out.chunks_exact_mut(self.sps) {
            tones.iter_mut().zip(&turns).for_each(|(z, t)| *z *= t);
        }
        out
    }
}
