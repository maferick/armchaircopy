//! Keeps the last sound, long enough for a period of the mode, and cuts it into periods by the clock.
//!
//! Sound arrives in pieces that say when their last sample was made. A single piece can be late, because the PC
//! was busy, but never early. So the piece that came soonest in the last two seconds decides, and the sound
//! card may run a little fast or slow without the periods running away from the clock.

use std::collections::VecDeque;

use crate::decoder::RATE;
use crate::time::Ms;

const PER_MS: f64 = RATE as f64 / 1000.0;
/// What the search for a clock that is off needs: up to 41 seconds. A period of WSPR is longer.
const KEEP: usize = 125 * RATE as usize;
const LOOK_S: usize = 2;
/// A difference of more than this is not a sound card that is a little fast.
const JUMP_MS: f64 = 100.0;

#[derive(Clone, Default)]
pub struct Recorder {
    samples: VecDeque<f32>,
    /// How many samples ever came before the first one that is kept.
    gone: u64,
    /// When the very first sample was made.
    zero_ms: Option<f64>,
    /// The soonest piece since the last look, and how many samples ago that look was.
    soonest_ms: f64,
    since: usize,
}

pub struct Cut {
    pub samples: Vec<f32>,
    /// Which part of it there was sound for, from 0 to 1.
    pub there: f32,
}

impl Recorder {
    /// Samples at [`RATE`], of which the last was made at `end`.
    pub fn push(&mut self, samples: &[f32], end: f64) {
        let after = self.gone + (self.samples.len() + samples.len()) as u64;
        let zero = *self.zero_ms.get_or_insert(end - after as f64 / PER_MS);
        self.samples.extend(samples);
        let late = end - (zero + after as f64 / PER_MS);
        self.soonest_ms = if self.since == 0 { late } else { self.soonest_ms.min(late) };
        self.since += samples.len().max(1);
        if self.since >= LOOK_S * RATE as usize {
            self.since = 0;
            if self.soonest_ms.abs() > JUMP_MS {
                // Sound is missing, or somebody set the clock. What was there before is no longer in the
                // right place, and half a period with wrong times is worse than none.
                self.gone = after;
                self.samples.clear();
                self.zero_ms = Some(zero + self.soonest_ms);
            } else {
                self.zero_ms = Some(zero + self.soonest_ms * 0.3);
            }
        }
        while self.samples.len() > KEEP {
            self.samples.pop_front();
            self.gone += 1;
        }
    }

    /// Until when there is sound.
    pub fn end(&self) -> Option<Ms> {
        Some((self.zero_ms? + (self.gone + self.samples.len() as u64) as f64 / PER_MS) as Ms)
    }

    /// `n` samples from this moment on. What is not there is silent.
    pub fn cut(&self, from: Ms, n: usize) -> Cut {
        let first = ((from as f64 - self.zero_ms.unwrap_or(0.0)) * PER_MS).round() as i64 - self.gone as i64;
        let mut there = 0;
        let samples = (first..first + n as i64)
            .map(|i| {
                let s = usize::try_from(i).ok().and_then(|i| self.samples.get(i));
                there += usize::from(s.is_some());
                s.copied().unwrap_or(0.0)
            })
            .collect();
        Cut { samples, there: there as f32 / n.max(1) as f32 }
    }

    pub fn clear(&mut self) {
        *self = Recorder::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Ms = 1_800_000_000_000;

    /// Pushes 100 ms pieces of a ramp: each sample is the number of milliseconds since `T` that it was made.
    fn run(r: &mut Recorder, from: Ms, to: Ms, speed: f64, late: impl Fn(Ms) -> f64) {
        for t in (from..to).step_by(100) {
            let piece: Vec<f32> = (0..1200).map(|i| ((t - T) as f64 + i as f64 / 12.0) as f32).collect();
            let end = t as f64 + 100.0;
            r.push(&piece, T as f64 + (end - T as f64) * speed + late(t));
        }
    }

    #[test]
    fn a_period_starts_where_the_clock_says() {
        let mut r = Recorder::default();
        // Every tenth piece is on time, the others up to 80 ms late.
        run(&mut r, T, T + 30_000, 1.0, |t| (t / 100 % 10) as f64 * 9.0);
        let c = r.cut(T + 15_000, 12_000);
        assert_eq!(c.there, 1.0);
        assert!((c.samples[0] - 15_000.0).abs() < 1.0, "{}", c.samples[0]);
        assert_eq!(r.end(), Some(T + 30_000));
        // Before the sound began, and after it.
        let c = r.cut(T + 29_000, 24_000);
        assert!((c.there - 0.5).abs() < 0.001 && c.samples[23_999] == 0.0);
        assert_eq!(r.cut(T - 5000, 12_000).there, 0.0);
    }

    #[test]
    fn follows_a_sound_card_that_runs_slow() {
        let mut r = Recorder::default();
        // 200 millionths for an hour makes 0.72 s.
        run(&mut r, T, T + 3_600_000, 1.0002, |_| 0.0);
        let at = r.cut(T + 3_600_000 + 720 - 10_000, 12).samples[0];
        assert!((at - 3_590_000.0).abs() < 6.0, "{at}");
    }

    #[test]
    fn starts_again_after_a_hole_or_when_the_clock_is_set() {
        for step in [3000.0, -3000.0] {
            let mut r = Recorder::default();
            run(&mut r, T, T + 20_000, 1.0, |_| 0.0);
            run(&mut r, T + 20_000, T + 40_000, 1.0, |_| step);
            let c = r.cut(T + 30_000 + step as Ms, 12);
            assert!((c.samples[0] - 30_000.0).abs() < 1.0 && c.there == 1.0, "{}", c.samples[0]);
            assert!(r.samples.len() <= KEEP);
        }
    }

    #[test]
    fn one_late_piece_changes_nothing() {
        let mut r = Recorder::default();
        run(&mut r, T, T + 20_000, 1.0, |t| if t == T + 10_000 { 900.0 } else { 0.0 });
        let c = r.cut(T + 5000, 12 * 14_000);
        assert!((c.samples[0] - 5000.0).abs() < 1.0 && c.there == 1.0);
    }
}
