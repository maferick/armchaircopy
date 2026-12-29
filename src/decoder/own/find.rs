//! Finds the places where there could be a message: first roughly in the whole band, then one place exactly.
//! Both look for the tones that are the same in every message.

use std::marker::PhantomData;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::shape::{SPS, Shape};
use super::signal::{Place, turn};
use super::Team;

/// Nothing is looked for above this.
const HIGHEST_HZ: f32 = 5900.0;
/// In the rough picture there is a row for every quarter of a symbol, and a step for every half tone.
const PER_SYMBOL: usize = 4;
const PER_TONE: usize = 2;
/// The exact search goes over frequencies in steps of this part of a tone.
const FINE: f32 = 0.008;
const FINE_STEPS: i32 = 120;
/// Added to how loud it is during a sync tone, as a part of the average: silence is not to count for everything.
const QUIET: f32 = 0.1;

/// First all real parts, then the others.
type Wave = ([f32; SPS], [f32; SPS]);

pub struct Finder<S> {
    fft: Arc<dyn Fft<f32>>,
    /// The sync tones, backwards, for each step of frequency: all groups that differ, one after the other.
    tones: Vec<Vec<Wave>>,
    shape: PhantomData<S>,
}

impl<S: Shape> Finder<S> {
    /// Steps in one row of the rough picture.
    const BINS: usize = S::SYMBOL * PER_TONE / 2;
    const BIN_HZ: f32 = S::TONE_HZ / PER_TONE as f32;

    pub fn new() -> Finder<S> {
        let tone = |step: i32, (n, tone): (usize, &usize)| -> Wave {
            let off = (step as f32 * FINE * S::TONE_HZ / S::CUT_RATE) as f64;
            let by = *tone as f64 / SPS as f64 + off;
            // Each tone goes on where the one before it stopped.
            let at = |i: usize| turn(-std::f64::consts::TAU * (i as f64 * by + (n * SPS) as f64 * off));
            (std::array::from_fn(|i| at(i).re), std::array::from_fn(|i| at(i).im))
        };
        let all = |step: i32| S::SYNC.iter().flat_map(|group| group.iter().enumerate()).map(|t| tone(step, t)).collect();
        let tones = (-FINE_STEPS..=FINE_STEPS).map(all).collect();
        Finder { fft: FftPlanner::new().plan_fft_forward(2 * Self::BINS), tones, shape: PhantomData }
    }

    /// How strong each frequency is at each moment, one row for each moment.
    pub fn picture(&self, sound: &[f32]) -> Vec<f32> {
        let (step, bins, window) = (S::SYMBOL / PER_SYMBOL, Self::BINS, 2 * Self::BINS);
        let rows = (sound.len() - S::SYMBOL) / step + 1;
        let mut out = vec![0f32; rows * bins];
        let mut work = vec![Complex32::default(); window];
        // Two moments in one go: one as the real part, one as the other.
        for (pair, two) in out.chunks_mut(2 * bins).enumerate() {
            let at = |row: usize| sound.get(row * step..row * step + S::SYMBOL);
            work.fill(Complex32::default());
            for (w, s) in work.iter_mut().zip(at(2 * pair).unwrap_or(&[])) {
                w.re = *s;
            }
            for (w, s) in work.iter_mut().zip(at(2 * pair + 1).unwrap_or(&[])) {
                w.im = *s;
            }
            self.fft.process(&mut work);
            let (a, b) = two.split_at_mut(bins);
            for k in 1..bins {
                let (u, v) = (work[k], work[window - k].conj());
                a[k] = (u + v).norm_sqr();
                if let Some(b) = b.get_mut(k) {
                    *b = (u - v).norm_sqr();
                }
            }
        }
        out
    }

    /// The best places in the band, the best one first.
    pub fn places(&self, sound: &[f32], from_hz: f32, to_hz: f32, most: usize, team: Team) -> Vec<Place> {
        self.places_in(&self.picture(sound), from_hz, to_hz, most, team)
    }

    /// The same in a picture that is there already. The frequencies are shared out over the threads, and come back in order.
    pub fn places_in(&self, picture: &[f32], from_hz: f32, to_hz: f32, most: usize, team: Team) -> Vec<Place> {
        let first = (from_hz.max(Self::BIN_HZ) / Self::BIN_HZ) as usize;
        let last = ((to_hz.min(HIGHEST_HZ) - S::TONES as f32 * S::TONE_HZ) / Self::BIN_HZ) as usize;
        let rows: Vec<&[f32]> = picture.chunks(Self::BINS).collect();
        let bins: Vec<usize> = (first..last.max(first + 1)).collect();
        // The best score at each frequency, and the best starts.
        let look = |bins: &&[usize]| {
            let mut found: Vec<(f32, usize, i32)> = Vec::with_capacity(4 * bins.len());
            let mut bests = Vec::with_capacity(bins.len());
            let mut scores = vec![0f32; S::STARTS];
            for k in bins.iter().copied() {
                for (l, score) in scores.iter_mut().enumerate() {
                    *score = score_at::<S>(&rows, k, S::FIRST_START + l as i32);
                }
                let top = |l: &usize| scores[*l] >= scores[l.saturating_sub(1)] && scores[*l] >= scores[(l + 1).min(S::STARTS - 1)];
                let mut tops: Vec<usize> = (0..S::STARTS).filter(top).collect();
                tops.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]));
                bests.push(scores[tops[0]]);
                found.extend(tops.iter().take(4).map(|l| (scores[*l], k, S::FIRST_START + *l as i32)));
            }
            Some((bests, found))
        };
        let shares: Vec<&[usize]> = bins.chunks(bins.len().div_ceil(team.threads.max(1))).collect();
        let (bests, found): (Vec<Vec<f32>>, Vec<Vec<_>>) = team.all(&shares, || false, look).into_iter().unzip();
        let (mut bests, mut found) = (bests.concat(), found.concat());
        // Only the one at two fifths is needed, so they need not all be in order.
        let at = bests.len() * 2 / 5;
        let usual = *bests.select_nth_unstable_by(at, f32::total_cmp).1;
        found.retain(|f| f.0 > S::BETTER * usual);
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
        kept.into_iter().map(|(k, start)| Place { start: start * (SPS / PER_SYMBOL) as i32, hz: k as f32 * Self::BIN_HZ }).collect()
    }

    /// The rough place that is closest to an exact one.
    pub fn roughly(place: &Place) -> Place {
        let step = (SPS / PER_SYMBOL) as f32;
        Place { start: ((place.start as f32 / step).round() * step) as i32, hz: (place.hz / Self::BIN_HZ).round() * Self::BIN_HZ }
    }

    /// The exact places near a rough one, as start and how much higher in Hz: at most `most`, and clearly
    /// different. The best one is not always the right one.
    pub fn exactly(&self, cut: &[Complex32], start: i32, most: usize) -> Vec<(i32, f32)> {
        // Real and other parts apart, which is quicker to add up.
        let cut = parts(cut);
        let mut grid = Vec::with_capacity(13 * 9);
        for i in -6..=6 {
            for j in -4..=4 {
                let (s, hz) = (start + i * 2, j as f32 * 0.112 * S::TONE_HZ);
                grid.push((s, hz, self.sync(&cut, s, hz)));
            }
        }
        grid.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut out: Vec<(i32, f32)> = vec![];
        for (s, hz, power) in &grid {
            if out.len() >= most || *power < 0.6 * grid[0].2 {
                break;
            }
            if out.iter().any(|o| (o.0 - s).abs() <= 4 && (o.1 - hz).abs() <= 0.176 * S::TONE_HZ) {
                continue;
            }
            let mut best = (*s, *hz, *power);
            for i in -1..=1 {
                for j in -2..=2 {
                    let (s, hz) = (s + i, hz + j as f32 * 0.04 * S::TONE_HZ);
                    let power = self.sync(&cut, s, hz);
                    if power > best.2 {
                        best = (s, hz, power);
                    }
                }
            }
            if !out.iter().any(|o| o.0 == best.0 && (o.1 - best.1).abs() < 0.048 * S::TONE_HZ) {
                out.push((best.0, best.1));
            }
        }
        out
    }

    /// The exact places near a rough one that several periods agree on, each with a little freedom for every period.
    pub fn exactly_in_all(&self, cuts: &[Vec<Complex32>], start: i32, most: usize) -> Vec<Vec<(i32, f32)>> {
        let cuts: Vec<Parts> = cuts.iter().map(|c| parts(c)).collect();
        let mut grid = Vec::with_capacity(13 * 9);
        for i in -6..=6 {
            for j in -4..=4 {
                let (s, hz) = (start + i * 2, j as f32 * 0.112 * S::TONE_HZ);
                grid.push((s, hz, cuts.iter().map(|c| self.sync(c, s, hz)).sum::<f32>()));
            }
        }
        grid.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut out: Vec<(i32, f32)> = vec![];
        for (s, hz, power) in grid.iter().take(12) {
            if out.len() >= most || *power < 0.6 * grid[0].2 {
                break;
            }
            if !out.iter().any(|o| (o.0 - s).abs() <= 4 && (o.1 - hz).abs() <= 0.176 * S::TONE_HZ) {
                out.push((*s, *hz));
            }
        }
        let near = |(s, hz): (i32, f32), cut: &Parts| {
            let mut best = (s, hz, 0f32);
            for i in -1..=1 {
                for j in -1..=1 {
                    let (s, hz) = (s + i, hz + j as f32 * 0.04 * S::TONE_HZ);
                    let power = self.sync(cut, s, hz);
                    if power > best.2 {
                        best = (s, hz, power);
                    }
                }
            }
            (best.0, best.1)
        };
        out.into_iter().map(|at| cuts.iter().map(|c| near(at, c)).collect()).collect()
    }

    /// How strong the sync tones are if the signal is here.
    fn sync(&self, cut: &Parts, start: i32, hz: f32) -> f32 {
        let step = ((hz / (FINE * S::TONE_HZ)).round() as i32).clamp(-FINE_STEPS, FINE_STEPS) + FINE_STEPS;
        let mut total = 0.0;
        let tones = &self.tones[step as usize];
        let many = S::SYNC[0].len();
        for (g, at) in S::SYNC_AT.iter().enumerate() {
            let mut group = (0f32, 0f32);
            for (n, (re, im)) in tones[g % S::SYNC.len() * many..][..many].iter().enumerate() {
                let Ok(from) = usize::try_from(start + ((at + n) * SPS) as i32) else { continue };
                let (Some(x), Some(y)) = (cut.re.get(from..from + SPS), cut.im.get(from..from + SPS)) else { continue };
                let (mut a, mut b) = ([0f32; 8], [0f32; 8]);
                for k in (0..SPS).step_by(8) {
                    let (x, y, re, im) = (&x[k..k + 8], &y[k..k + 8], &re[k..k + 8], &im[k..k + 8]);
                    for i in 0..8 {
                        a[i] += x[i] * re[i] - y[i] * im[i];
                        b[i] += x[i] * im[i] + y[i] * re[i];
                    }
                }
                let (a, b) = (a.iter().sum::<f32>(), b.iter().sum::<f32>());
                if S::TOGETHER {
                    group = (group.0 + a, group.1 + b);
                } else {
                    // Else one short loud burst counts as heavily as all the rest together.
                    let loud = (cut.before[from + SPS] - cut.before[from]) * cut.part;
                    total += (a.powi(2) + b.powi(2)) / (loud + QUIET);
                }
            }
            total += group.0.powi(2) + group.1.powi(2);
        }
        total
    }
}

struct Parts {
    re: Vec<f32>,
    im: Vec<f32>,
    /// How much sound there is before each sample.
    before: Vec<f32>,
    /// Makes of the sound during a symbol how loud that is, with 1 for the average.
    part: f32,
}

fn parts(cut: &[Complex32]) -> Parts {
    let mut before = vec![0f32; cut.len() + 1];
    let mut sum = 0f32;
    for (b, c) in before[1..].iter_mut().zip(cut) {
        sum += c.norm_sqr();
        *b = sum;
    }
    let part = cut.len() as f32 / (SPS as f32 * sum.max(1e-30));
    Parts { re: cut.iter().map(|c| c.re).collect(), im: cut.iter().map(|c| c.im).collect(), before, part }
}

/// How much stronger the sync tones are than the other tones at the same moments, if a message with this lowest
/// tone starts at this row. All groups, or all but the first or the last, or one alone: the rest may be lost.
fn score_at<S: Shape>(rows: &[&[f32]], bin: usize, start: i32) -> f32 {
    let (mut own, mut others) = ([0f32; 4], [0f32; 4]);
    for (g, at) in S::SYNC_AT.iter().enumerate() {
        for (n, tone) in S::SYNC[g % S::SYNC.len()].iter().enumerate() {
            let row = usize::try_from(start + ((at + n) * PER_SYMBOL) as i32);
            let Some(row) = row.ok().and_then(|t| rows.get(t)) else { continue };
            let row = &row[bin..bin + PER_TONE * S::TONES - 1];
            let all = (0..S::SYNC_TONES).map(|t| row[PER_TONE * t]).sum::<f32>();
            own[g] += row[PER_TONE * tone];
            others[g] += (all - row[PER_TONE * tone]) / (S::SYNC_TONES - 1) as f32;
        }
    }
    let ratio = |a: f32, b: f32| if b > 0.0 { a / b } else { 0.0 };
    let groups = |g: std::ops::Range<usize>| ratio(own[g.clone()].iter().sum(), others[g].iter().sum());
    let n = S::SYNC_AT.len();
    let alone = (0..n).map(|g| groups(g..g + 1)).fold(0.0, f32::max);
    groups(0..n).max(groups(1..n)).max(groups(0..n - 1)).max(S::ALONE * alone)
}
