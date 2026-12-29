//! Finds the places where there could be a message: first roughly in the whole band, then one place exactly.
//! Both look for the tones that are the same in every message.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::signal::{CUT_RATE, Place, SPS, SYNC, SYNC_AT, turn};

/// Nothing is looked for above this.
const HIGHEST_HZ: f32 = 5900.0;
/// How wide a message is.
const WIDE_HZ: f32 = 50.0;
/// The rough picture: 25 pictures a second, one for every 3.125 Hz.
const STEP: usize = 480;
const SYMBOL: usize = 1920;
const WINDOW: usize = 3840;
const BIN_HZ: f32 = 3.125;
const BINS: usize = WINDOW / 2;
/// Messages start between 2.1 seconds before and 3.6 seconds after the start of the period.
const FIRST_START: i32 = -52;
const STARTS: usize = 144;
/// A place must be this much better than most frequencies are at their best.
const BETTER: f32 = 1.0;
/// One group of sync tones alone counts for less than two or three.
const ALONE: f32 = 0.8;
/// The exact search goes over frequencies in steps of this.
const FINE_HZ: f32 = 0.05;
const FINE_STEPS: i32 = 120;

pub struct Finder {
    fft: Arc<dyn Fft<f32>>,
    /// The seven sync tones, backwards, for each step of frequency: first all real parts, then the others.
    tones: Vec<[([f32; SPS], [f32; SPS]); 7]>,
}

impl Finder {
    pub fn new() -> Finder {
        let tone = |step: i32, n: usize| {
            let by = SYNC[n] as f64 / SPS as f64 + (step as f32 * FINE_HZ / CUT_RATE) as f64;
            let at = |i: usize| turn(-std::f64::consts::TAU * i as f64 * by);
            (std::array::from_fn(|i| at(i).re), std::array::from_fn(|i| at(i).im))
        };
        let tones = (-FINE_STEPS..=FINE_STEPS).map(|step| std::array::from_fn(|n| tone(step, n))).collect();
        Finder { fft: FftPlanner::new().plan_fft_forward(WINDOW), tones }
    }

    /// How strong each frequency is at each moment, one row for each moment.
    fn picture(&self, sound: &[f32]) -> Vec<f32> {
        let rows = (sound.len() - SYMBOL) / STEP + 1;
        let mut out = vec![0f32; rows * BINS];
        let mut work = vec![Complex32::default(); WINDOW];
        // Two moments in one go: one as the real part, one as the other.
        for (pair, two) in out.chunks_mut(2 * BINS).enumerate() {
            let at = |row: usize| sound.get(row * STEP..row * STEP + SYMBOL);
            work.fill(Complex32::default());
            for (w, s) in work.iter_mut().zip(at(2 * pair).unwrap_or(&[])) {
                w.re = *s;
            }
            for (w, s) in work.iter_mut().zip(at(2 * pair + 1).unwrap_or(&[])) {
                w.im = *s;
            }
            self.fft.process(&mut work);
            let (a, b) = two.split_at_mut(BINS);
            for k in 1..BINS {
                let (u, v) = (work[k], work[WINDOW - k].conj());
                a[k] = (u + v).norm_sqr();
                if let Some(b) = b.get_mut(k) {
                    *b = (u - v).norm_sqr();
                }
            }
        }
        out
    }

    /// The best places in the band, the best one first.
    pub fn places(&self, sound: &[f32], from_hz: f32, to_hz: f32, most: usize) -> Vec<Place> {
        let first = (from_hz.max(BIN_HZ) / BIN_HZ) as usize;
        let last = ((to_hz.min(HIGHEST_HZ) - WIDE_HZ) / BIN_HZ) as usize;
        let picture = self.picture(sound);
        let rows: Vec<&[f32]> = picture.as_chunks::<BINS>().0.iter().map(|row| row.as_slice()).collect();
        let mut found: Vec<(f32, usize, i32)> = vec![];
        let mut bests = vec![];
        let mut scores = [0f32; STARTS];
        for k in first..last.max(first + 1) {
            for (l, score) in scores.iter_mut().enumerate() {
                *score = score_at(&rows, k, FIRST_START + l as i32);
            }
            let top = |l: &usize| scores[*l] >= scores[l.saturating_sub(1)] && scores[*l] >= scores[(l + 1).min(STARTS - 1)];
            let mut tops: Vec<usize> = (0..STARTS).filter(top).collect();
            tops.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
            bests.push(scores[tops[0]]);
            found.extend(tops.iter().take(4).map(|l| (scores[*l], k, FIRST_START + *l as i32)));
        }
        bests.sort_by(f32::total_cmp);
        let usual = bests[bests.len() * 2 / 5];
        found.retain(|f| f.0 > BETTER * usual);
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut kept: Vec<(usize, i32)> = vec![];
        for (_, k, start) in found {
            if !kept.iter().any(|o| o.0.abs_diff(k) <= 1 && (o.1 - start).abs() <= 1) {
                kept.push((k, start));
                if kept.len() == most {
                    break;
                }
            }
        }
        kept.into_iter().map(|(k, start)| Place { start: start * (SPS as i32 / 4), hz: k as f32 * BIN_HZ }).collect()
    }

    /// The exact places near a rough one, as start and how much higher in Hz: at most `most`, and clearly
    /// different. The best one is not always the right one.
    pub fn exactly(&self, cut: &[Complex32], start: i32, most: usize) -> Vec<(i32, f32)> {
        // Real and other parts apart, which is quicker to add up.
        let cut: Parts = (cut.iter().map(|c| c.re).collect(), cut.iter().map(|c| c.im).collect());
        let mut grid = Vec::with_capacity(13 * 9);
        for i in -6..=6 {
            for j in -4..=4 {
                let (s, hz) = (start + i * 2, j as f32 * 0.7);
                grid.push((s, hz, self.sync(&cut, s, hz)));
            }
        }
        grid.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut out: Vec<(i32, f32)> = vec![];
        for (s, hz, power) in &grid {
            if out.len() >= most || *power < 0.6 * grid[0].2 {
                break;
            }
            if out.iter().any(|o| (o.0 - s).abs() <= 4 && (o.1 - hz).abs() <= 1.1) {
                continue;
            }
            let mut best = (*s, *hz, *power);
            for i in -1..=1 {
                for j in -2..=2 {
                    let (s, hz) = (s + i, hz + j as f32 * 0.25);
                    let power = self.sync(&cut, s, hz);
                    if power > best.2 {
                        best = (s, hz, power);
                    }
                }
            }
            if !out.iter().any(|o| o.0 == best.0 && (o.1 - best.1).abs() < 0.3) {
                out.push((best.0, best.1));
            }
        }
        out
    }

    /// How strong the sync tones are if the signal is here.
    fn sync(&self, cut: &Parts, start: i32, hz: f32) -> f32 {
        let step = ((hz / FINE_HZ).round() as i32).clamp(-FINE_STEPS, FINE_STEPS) + FINE_STEPS;
        let mut total = 0.0;
        for (n, (re, im)) in self.tones[step as usize].iter().enumerate() {
            for at in SYNC_AT {
                let Ok(from) = usize::try_from(start + ((at + n) * SPS) as i32) else { continue };
                let (Some(x), Some(y)) = (cut.0.get(from..from + SPS), cut.1.get(from..from + SPS)) else { continue };
                let (mut a, mut b) = ([0f32; 8], [0f32; 8]);
                for k in (0..SPS).step_by(8) {
                    let (x, y, re, im) = (&x[k..k + 8], &y[k..k + 8], &re[k..k + 8], &im[k..k + 8]);
                    for i in 0..8 {
                        a[i] += x[i] * re[i] - y[i] * im[i];
                        b[i] += x[i] * im[i] + y[i] * re[i];
                    }
                }
                total += a.iter().sum::<f32>().powi(2) + b.iter().sum::<f32>().powi(2);
            }
        }
        total
    }
}

type Parts = (Vec<f32>, Vec<f32>);

/// How much stronger the sync tones are than the other tones at the same moments, if a message with this lowest
/// tone starts at this row. All three groups, or the first or last two, or one alone: the rest may be lost.
fn score_at(rows: &[&[f32]], bin: usize, start: i32) -> f32 {
    let (mut own, mut others) = ([0f32; 3], [0f32; 3]);
    for (g, at) in SYNC_AT.iter().enumerate() {
        for (n, tone) in SYNC.iter().enumerate() {
            let Some(row) = usize::try_from(start + (at + n) as i32 * 4).ok().and_then(|t| rows.get(t)) else { continue };
            let row = &row[bin..bin + 15];
            let all = row[0] + row[2] + row[4] + row[6] + row[8] + row[10] + row[12];
            own[g] += row[2 * tone];
            others[g] += (all - row[2 * tone]) / 6.0;
        }
    }
    let ratio = |a: f32, b: f32| if b > 0.0 { a / b } else { 0.0 };
    let groups = |g: std::ops::Range<usize>| ratio(own[g.clone()].iter().sum(), others[g].iter().sum());
    let alone = groups(0..1).max(groups(1..2)).max(groups(2..3));
    groups(0..3).max(groups(1..3)).max(groups(0..2)).max(ALONE * alone)
}
