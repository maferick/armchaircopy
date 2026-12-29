//! Looks for places where a message could be, by the tones that are the same in every message.

use rustfft::FftPlanner;

use super::band::{Band, Place, ZERO};
use super::shape::{Kind, Shape};

/// Steps in time for each symbol.
const TIMES: usize = 4;

/// The band as a picture: how loud each frequency is at each moment, against the noise there.
pub struct Picture {
    /// Loudness, one row for each moment.
    loud: Vec<f32>,
    wide: usize,
    /// The frequency of the first column, and the distance between two.
    from_hz: f64,
    step_hz: f64,
    /// The power of the noise in one tone, for each column.
    noise: Vec<f32>,
}

/// The value that this part of the numbers is below.
fn part(values: &mut [f32], part: f32) -> f32 {
    let i = ((values.len() - 1) as f32 * part) as usize;
    *values.select_nth_unstable_by(i, f32::total_cmp).1
}

impl Picture {
    pub fn new(band: &Band, shape: &Shape, from_hz: f64, to_hz: f64) -> Picture {
        let step = shape.step_hz();
        let above = (shape.tones * shape.apart) as f64 * step;
        let sps = (((to_hz + above - from_hz) / step + 16.0) as usize).next_power_of_two().max(64);
        let cut = band.cut((from_hz + to_hz + above) / 2.0, sps);
        // Twice as fine as the tones, so that none falls between two columns.
        let fft = FftPlanner::new().plan_fft_forward(2 * sps);
        let first = ((from_hz - cut.hz) / step * 2.0).round() as isize;
        let wide = ((to_hz + above - from_hz) / step * 2.0).ceil() as usize + 1;
        let rows = (cut.len() / sps - 1) * TIMES;
        let mut loud = Vec::with_capacity(rows * wide);
        let mut buffer = vec![ZERO; 2 * sps];
        let mut scratch = vec![ZERO; fft.get_inplace_scratch_len()];
        for row in 0..rows {
            for (i, b) in buffer.iter_mut().enumerate() {
                *b = if i < sps { cut.sample((row * sps / TIMES + i) as isize) / sps as f32 } else { ZERO };
            }
            fft.process_with_scratch(&mut buffer, &mut scratch);
            loud.extend((0..wide).map(|c| buffer[(first + c as isize).rem_euclid(2 * sps as isize) as usize].norm_sqr()));
        }
        // The noise is what is there most of the time, in this piece of the band. Of plain noise, 40 percent is
        // below half of the average power.
        let mut noise = vec![0f32; wide];
        let piece = (100.0 / step) as usize;
        let mut some = Vec::new();
        for c in (0..wide).step_by(piece) {
            some.clear();
            let near = c.saturating_sub(piece / 2)..(c + piece + piece / 2).min(wide);
            some.extend((0..rows).step_by(TIMES).flat_map(|r| near.clone().step_by(2).map(move |c| r * wide + c)).map(|i| loud[i]).filter(|p| *p > 0.0));
            let level = if some.is_empty() { 0.0 } else { part(&mut some, 0.4) / 0.511 };
            noise[c..(c + piece).min(wide)].fill(level);
        }
        // Where a filter lets nothing through there is no noise, but no signal either.
        let least = part(&mut noise.clone(), 0.8) / 100.0;
        noise.iter_mut().for_each(|n| *n = n.max(least).max(1e-20));
        for row in loud.chunks_exact_mut(wide) {
            for (p, n) in row.iter_mut().zip(&noise) {
                // As loudness instead of power, one bang does not count for much.
                *p = (*p / n).sqrt();
            }
        }
        Picture { loud, wide, from_hz: cut.hz + first as f64 * step / 2.0, step_hz: step / 2.0, noise }
    }

    pub fn noise_at(&self, hz: f64) -> f32 {
        self.noise[(((hz - self.from_hz) / self.step_hz).round() as usize).min(self.wide - 1)]
    }

    /// The same picture for signals that are smeared out: a tone takes up this many steps on both sides.
    pub fn smeared(&self, spread: usize) -> Picture {
        let mut loud = Vec::with_capacity(self.loud.len());
        for row in self.loud.chunks_exact(self.wide) {
            let mut sums = vec![0f32];
            row.iter().for_each(|p| sums.push(sums.last().unwrap() + p));
            let n = (4 * spread + 1) as f32;
            loud.extend((0..self.wide).map(|c| (sums[(c + 2 * spread + 1).min(self.wide)] - sums[c.saturating_sub(2 * spread)]) / n.sqrt()));
        }
        Picture { loud, noise: self.noise.clone(), ..*self }
    }

    /// The best places, the clearest first. `drift`: how far a signal may move, in hertz.
    pub fn places(&self, shape: &Shape, from_hz: f64, to_hz: f64, late: (f64, f64), drift: f64, most: usize) -> Vec<(f32, Place)> {
        let rows = self.loud.len() / self.wide;
        let n = shape.known.len();
        let ones = shape.known.iter().filter(|k| **k).count() as f32;
        // Each known tone counts for as much as all the others together, against it.
        let weights: Vec<f32> = shape.known.iter().map(|k| if *k { 1.0 / ones } else { -1.0 / (n as f32 - ones) }).collect();
        let tones: &[(usize, f32)] = match shape.kind {
            Kind::Pairs => &[(0, -1.0), (1, 1.0), (2, -1.0), (3, 1.0)],
            _ => &[(0, 1.0)],
        };
        let second = shape.step_hz() * TIMES as f64;
        let (first, last) = ((late.0 * second).round() as isize, (late.1 * second).round() as isize);
        let columns = |hz: f64| ((hz - self.from_hz) / self.step_hz).round().max(0.0) as usize;
        let most_drift = (drift / self.step_hz).round() as isize;
        // In noise the sum varies about this much.
        let usual = (0.215 * tones.len() as f32 * (1.0 / ones + 1.0 / (n as f32 - ones))).sqrt();
        let top = |c: usize| {
            let mut best = (f32::MIN, 0, 0);
            for drift in -most_drift..=most_drift {
                for start in first..=last {
                    let mut sum = 0.0;
                    for (s, w) in weights.iter().enumerate() {
                        let row = start + (s * TIMES) as isize;
                        if row < 0 || row >= rows as isize {
                            continue;
                        }
                        let moved = (drift as f32 * (s as f32 / n as f32 - 0.5)).round() as isize;
                        let line = row as usize * self.wide;
                        for (t, side) in tones {
                            let c = c as isize + moved + (t * shape.apart * 2) as isize;
                            if (0..self.wide as isize).contains(&c) {
                                sum += w * side * self.loud[line + c as usize];
                            }
                        }
                    }
                    if sum > best.0 {
                        best = (sum, start, drift);
                    }
                }
            }
            best
        };
        let columns: Vec<usize> = (columns(from_hz)..=columns(to_hz).min(self.wide - 1)).collect();
        let mut tops: Vec<(f32, isize, isize)> = vec![];
        std::thread::scope(|s| {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
            let work: Vec<_> = columns.chunks(columns.len().div_ceil(threads).max(1)).map(|part| s.spawn(move || part.iter().map(|c| top(*c)).collect::<Vec<_>>())).collect();
            for w in work {
                tops.extend(w.join().unwrap());
            }
        });
        let mut out: Vec<(f32, Place)> = tops
            .iter()
            .enumerate()
            .filter(|(i, t)| t.0 > 2.5 * usual && tops[i.saturating_sub(1)..(i + 2).min(tops.len())].iter().all(|o| o.0 <= t.0))
            .map(|(i, t)| {
                let hz = self.from_hz + columns[i] as f64 * self.step_hz;
                (t.0 / usual, Place { hz, start: t.1 as f64 / second, drift: t.2 as f64 * self.step_hz })
            })
            .collect();
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.truncate(most);
        out
    }
}
