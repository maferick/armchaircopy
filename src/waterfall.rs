//! The picture of the sound: frequency from left to right, time from top to bottom.

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::decoder::RATE;
use crate::time::Ms;

const WINDOW: usize = 4096;
/// Samples from one row to the next, six rows a second.
const STEP: usize = RATE as usize / PER_SECOND;
pub const PER_SECOND: usize = 6;
/// Distance between two frequencies in it.
pub const BIN_HZ: f32 = RATE as f32 / WINDOW as f32;
/// Up to 5000 Hz.
pub const BINS: usize = 1707;
/// Four minutes.
pub const ROWS: usize = 240 * PER_SECOND;
/// With `flatten`, the noise is looked at in so many parts.
const PARTS: usize = 24;

pub struct Row {
    pub at: Ms,
    /// How far above the noise each frequency is: 0 is 6 dB below it, 255 is 30 dB above it.
    pub levels: Vec<u8>,
}

pub struct Waterfall {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    waiting: VecDeque<f32>,
    /// The noise in every part of the sound, in dB, slowly followed.
    floor: Option<[f32; PARTS]>,
    /// Takes the shape of the noise away, that the filter of the radio gives it.
    pub flatten: bool,
    pub rows: VecDeque<Row>,
    /// Counts all rows ever made, so that a window knows what is new.
    pub made: u64,
}

impl Default for Waterfall {
    fn default() -> Self {
        let turn = std::f32::consts::PI / WINDOW as f32;
        Waterfall {
            fft: FftPlanner::new().plan_fft_forward(WINDOW),
            window: (0..WINDOW).map(|i| (i as f32 * turn).sin().powi(2)).collect(),
            waiting: VecDeque::new(),
            floor: None,
            flatten: false,
            rows: VecDeque::new(),
            made: 0,
        }
    }
}

impl Waterfall {
    /// Samples at [`RATE`], of which the last was made at `end`.
    pub fn push(&mut self, samples: &[f32], end: Ms) {
        self.waiting.extend(samples);
        while self.waiting.len() >= WINDOW {
            let mut work: Vec<_> = self.waiting.iter().zip(&self.window).map(|(s, w)| Complex32::new(s * w, 0.0)).collect();
            self.fft.process(&mut work);
            let db: Vec<f32> = work[..BINS].iter().map(|c| 10.0 * (c.norm_sqr() + 1e-9).log10()).collect();
            // Below the quietest third there is hardly any signal, whatever is on the band.
            let third = |part: &[f32]| {
                let mut sorted = part.to_vec();
                *sorted.select_nth_unstable_by(part.len() / 3, f32::total_cmp).1
            };
            // The radio lets little through above 3000 Hz, so that does not count for the whole.
            let whole = third(&db[..(3000.0 / BIN_HZ) as usize]);
            let size = BINS as f32 / PARTS as f32;
            let now: [f32; PARTS] = std::array::from_fn(|i| {
                let part = &db[(i as f32 * size) as usize..((i + 1) as f32 * size) as usize];
                if self.flatten { third(part) } else { whole }
            });
            let floor = self.floor.map_or(now, |f| std::array::from_fn(|i| f[i] + (now[i] - f[i]) * 0.1));
            self.floor = Some(floor);
            let floor_at = |i: usize| {
                // From the middle of one part to the middle of the next in a straight line.
                let x = (i as f32 / size - 0.5).clamp(0.0, (PARTS - 1) as f32);
                let (a, b) = (x as usize, (x as usize + 1).min(PARTS - 1));
                floor[a] + (floor[b] - floor[a]) * x.fract()
            };
            let levels = db.iter().enumerate().map(|(i, d)| ((d - floor_at(i) + 6.0) / 36.0 * 255.0) as u8).collect();
            let at = end - (self.waiting.len() - WINDOW) as Ms * 1000 / RATE as Ms;
            self.rows.push_back(Row { at, levels });
            self.made += 1;
            if self.rows.len() > ROWS {
                self.rows.pop_front();
            }
            self.waiting.drain(..STEP);
        }
    }

    /// It stands still. What comes after it does not belong to the last sound.
    pub fn pause(&mut self) {
        self.waiting.clear();
    }

    pub fn clear(&mut self) {
        (self.floor, self.waiting, self.rows) = (None, VecDeque::new(), VecDeque::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_pause_it_goes_on_with_the_new_sound() {
        let mut w = Waterfall::default();
        let second = vec![0.01; RATE as usize];
        w.push(&second, 1000);
        let was = w.rows.len();
        w.pause();
        w.push(&second, 14_000);
        assert_eq!(w.rows.len(), 2 * was);
        // Not one row of both.
        assert!(w.rows[was - 1].at <= 1000 && w.rows[was].at >= 13_000 + (WINDOW as Ms * 1000 / RATE as Ms));
    }

    #[test]
    fn a_tone_is_bright_at_its_own_place() {
        let mut w = Waterfall::default();
        let mut seed = 1u32;
        let sound: Vec<f32> = (0..RATE * 5)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 8) as f32 / (1 << 24) as f32 - 0.5;
                noise * 0.1 + (std::f32::consts::TAU * 1500.0 * i as f32 / RATE as f32).sin() * 0.01
            })
            .collect();
        sound.chunks(1200).enumerate().for_each(|(i, s)| w.push(s, (i as Ms + 1) * 100));
        let row = w.rows.back().unwrap();
        let brightest = (0..BINS).max_by_key(|i| row.levels[*i]).unwrap();
        assert!((brightest as f32 * BIN_HZ - 1500.0).abs() < 4.0);
        let dark = row.levels.iter().filter(|l| **l < 120).count();
        assert!(dark > BINS * 9 / 10, "{dark}");
        assert!((26..=30).contains(&w.rows.len()) && row.at <= 5000 && row.at > 4800);
    }

    #[test]
    fn a_filter_can_be_taken_out_of_the_picture() {
        let mut spread = [false, true].map(|flatten| {
            let mut w = Waterfall { flatten, ..Waterfall::default() };
            let (mut seed, mut low) = (1u32, 0.0);
            let sound: Vec<f32> = (0..RATE * 8)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    // High tones are weaker.
                    low += (((seed >> 8) as f32 / (1 << 24) as f32 - 0.5) - low) * 0.15;
                    low
                })
                .collect();
            sound.chunks(1200).enumerate().for_each(|(i, s)| w.push(s, (i as Ms + 1) * 100));
            let middle = |r: std::ops::Range<usize>| {
                let n = w.rows.len() * r.len();
                w.rows.iter().flat_map(|row| &row.levels[r.clone()]).map(|l| *l as f32).sum::<f32>() / n as f32
            };
            middle(50..150) - middle(850..950)
        });
        spread.iter_mut().for_each(|s| *s = s.abs());
        assert!(spread[0] > 40.0 && spread[1] < 8.0, "{spread:?}");
    }
}
