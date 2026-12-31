//! Reads a message that is too weak for the ordinary way, by following the phase through the whole message.
//!
//! The ordinary way adds up at most three tones as one, because it does not know how the ionosphere turns the phase in
//! between. Here that path is estimated from all 79 tones together: every tone gives a hint about it, and the path
//! then helps to judge the tones. The error correction joins in, a few times back and forth. (The method is known as
//! expectation propagation.)
//!
//! Only for FT8.

use std::f64::consts::{PI, TAU};

use rustfft::num_complex::Complex32;

use super::listen::{Noise, as_expected, exp};
use super::repair::{BITS, Repair, Sure, Word, ln, search, search_with_check};
use super::shape::{Ft8, Shape, symbol_of, sync_of};
use super::signal::{Symbols, Tones, turn};

const SYMBOLS: usize = Ft8::SYMBOLS;
/// The first so many symbols of the message carry both call signs, and nothing else.
const CALLS: usize = 19;
/// And these the call sign of the sender, and nothing else.
const SENDER: std::ops::Range<usize> = 10..19;
/// Ways to line up the phase at each exact place.
pub const LINE_UPS: usize = 3;
const SYMBOL_S: f64 = 0.16;
/// The symbols, rounded up to a multiple of eight: the processor does that many at once.
const ROOM: usize = 80;
type Row = [f32; ROOM];
const ZERO: Complex32 = Complex32::new(0.0, 0.0);

/// How fast a path may move, in Hz: from hardly at all to a disturbed ionosphere.
const SPREADS: [f64; 4] = [0.03, 0.15, 0.5, 1.2];
/// Times back and forth with the error correction.
const TURNS: usize = 4;
/// The deeper error correction only looks at messages that fit so much better than chance, as a natural logarithm.
pub const WORTH_A_LOOK: f32 = 12.0;
/// Less than this and there is no signal at all here.
const SIGNAL: f32 = 40.0;
/// Less than this on the usual speeds, and the others need not be tried.
const SOME_SIGNAL: f32 = 20.0;
/// Never quite certain about a bit.
const DOUBT: f32 = 1e-3;

/// How likely each tone is at each symbol, as a natural logarithm.
pub type PerTone = [[f32; 8]; SYMBOLS];

/// The received tones, scaled so that the noise in each has a power of 1.
#[derive(Clone)]
pub struct Cells {
    tones: Symbols,
    /// How strong the signal would be in each, on average.
    strength: PerTone,
    there: [bool; SYMBOLS],
}

impl Cells {
    pub fn new(symbols: &Symbols, noise: &Noise) -> Cells {
        let mut out = Cells { tones: *symbols, strength: [[0.0; 8]; SYMBOLS], there: [false; SYMBOLS] };
        for (k, tones) in out.tones[..SYMBOLS].iter_mut().enumerate() {
            out.there[k] = tones[0].norm_sqr() > 0.0;
            for (t, tone) in tones.iter_mut().enumerate() {
                let scale = 1.0 / noise.at(k, t).sqrt();
                *tone *= scale;
                out.strength[k][t] = if out.there[k] { scale * noise.signal.sqrt() } else { 0.0 };
            }
        }
        out
    }

    /// Leaves these symbols out, as if they were not heard.
    fn without(&mut self, symbols: impl Iterator<Item = usize>) {
        for k in symbols {
            self.there[k] = false;
            self.tones[k] = [ZERO; 8];
            self.strength[k] = [0.0; 8];
        }
    }

    /// Only what comes after both call signs, and the check.
    fn without_calls(&mut self) {
        self.without((0..CALLS).map(symbol_of::<Ft8>));
    }

    /// Only the symbols that carry both call signs.
    pub fn only_calls(&mut self) {
        self.without((CALLS..Ft8::DATA).map(symbol_of::<Ft8>));
    }

    /// Turns everything back by a small error in the frequency and the time.
    pub fn turned(&self, hz: f64, seconds: f64) -> Cells {
        let mut out = self.clone();
        let tones: [Complex32; 8] = std::array::from_fn(|t| late(t, seconds));
        for (k, row) in out.tones[..SYMBOLS].iter_mut().enumerate() {
            let by = turn(-TAU * hz * (k as f64 - 39.0) * SYMBOL_S);
            row.iter_mut().zip(&tones).for_each(|(c, t)| *c *= by * t);
        }
        out
    }

    /// Small errors in the frequency and the time that line up the phase best, clearly different ones. Every tone counts
    /// as far as it is known.
    pub fn line_up(&self, known: &PerTone, most: usize) -> Vec<(f64, f64)> {
        const HZ: f64 = 0.03;
        const STEPS: i32 = 20;
        let sure: PerTone = std::array::from_fn(|k| {
            let all = sum_of(&known[k]);
            std::array::from_fn(|t| ((known[k][t] - all).exp() - 0.125).max(0.0) * self.strength[k][t])
        });
        let mut tried = Vec::with_capacity(9 * (2 * STEPS as usize + 1));
        for step in -4..=4 {
            let seconds = step as f64 * 0.00125;
            let tones: [Complex32; 8] = std::array::from_fn(|t| late(t, seconds));
            let one = |k: usize| (0..8).fold(ZERO, |s, t| s + self.tones[k][t] * tones[t] * sure[k][t]);
            let sums: [Complex32; SYMBOLS] = std::array::from_fn(one);
            for j in -STEPS..=STEPS {
                let hz = j as f64 * HZ;
                let by = turn(-TAU * hz * SYMBOL_S);
                let mut at = turn(TAU * hz * SYMBOL_S * 39.0);
                let mut thirds = [ZERO; 3];
                for (k, s) in sums.iter().enumerate() {
                    thirds[k * 3 / SYMBOLS] += s * at;
                    at *= by;
                }
                let all: Complex32 = thirds.iter().sum();
                tried.push((all.norm_sqr() + 0.5 * thirds.iter().map(|t| t.norm_sqr()).sum::<f32>(), hz, seconds));
            }
        }
        tried.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(f64, f64)> = vec![];
        for (_, hz, seconds) in tried {
            if out.iter().all(|o| (o.0 - hz).abs() > 0.07 || (o.1 - seconds).abs() > 0.0026) {
                out.push((hz, seconds));
                if out.len() == most {
                    break;
                }
            }
        }
        out
    }
}

/// How a small error in the time turns a tone: a high one more than a low one.
fn late(tone: usize, seconds: f64) -> Complex32 {
    turn(-TAU * 6.25 * (tone as f64 - 3.5) * seconds)
}

fn sum_of(v: &[f32; 8]) -> f32 {
    let top = v.iter().fold(f32::MIN, |m, x| m.max(*x));
    top + v.iter().map(|x| (x - top).exp()).sum::<f32>().ln()
}

/// How a path of one speed goes on from symbol to symbol.
pub struct Spread {
    /// How much two symbols have in common that are so far apart.
    common: [f64; SYMBOLS],
    /// The same as a few shapes that together make every such path: far fewer numbers than symbols.
    shapes: Vec<Row>,
    /// What those shapes leave out.
    rest: Row,
}

impl Spread {
    pub fn all() -> Vec<Spread> {
        SPREADS.iter().map(|hz| Spread::new(*hz)).collect()
    }

    fn new(hz: f64) -> Spread {
        let common: [f64; SYMBOLS] = std::array::from_fn(|d| (-2.0 * (PI * hz / 2.0 * d as f64 * SYMBOL_S).powi(2)).exp());
        let mut rest = [1f64; SYMBOLS];
        let mut shapes: Vec<[f64; SYMBOLS]> = vec![];
        // Each time the shape that explains the symbol that is explained worst.
        loop {
            let (worst, left) = rest.iter().enumerate().fold((0, 0.0), |m, (i, r)| if *r > m.1 { (i, *r) } else { m });
            if left < 1e-2 {
                break;
            }
            let shape: [f64; SYMBOLS] = std::array::from_fn(|i| {
                (common[i.abs_diff(worst)] - shapes.iter().map(|s| s[i] * s[worst]).sum::<f64>()) / left.sqrt()
            });
            rest.iter_mut().zip(&shape).for_each(|(r, s)| *r = (*r - s * s).max(0.0));
            shapes.push(shape);
        }
        let row = |v: &[f64; SYMBOLS]| std::array::from_fn(|i| if i < SYMBOLS { v[i] as f32 } else { 0.0 });
        Spread { common, shapes: shapes.iter().map(row).collect(), rest: row(&rest) }
    }
}

/// The most shapes that a path needs.
const SHAPES: usize = SYMBOLS;

/// What the tones have said about the path so far: for each symbol how sure, and what.
#[derive(Clone)]
struct Hints {
    sure: Row,
    re: Row,
    im: Row,
}

impl Hints {
    fn new() -> Hints {
        Hints { sure: [0.0; ROOM], re: [0.0; ROOM], im: [0.0; ROOM] }
    }
}

#[inline(always)]
fn dot(a: &Row, b: &Row) -> f32 {
    let mut sums = [0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum()
}

#[inline(always)]
fn add(to: &mut Row, what: &Row, times: f32) {
    to.iter_mut().zip(what).for_each(|(t, w)| *t += w * times);
}

/// On the fastest path, symbols further apart than this have nothing in common: less than 0.02%.
const NEAR: usize = 6;

/// The path that fits the hints: for each symbol where it is, and how unsure that is.
fn path(spread: &Spread, h: &Hints) -> (Row, Row, Row) {
    if spread.common[NEAR + 1] < 2e-4 { path_of_near_ones(&spread.common, h) } else { path_of_shapes(spread, h) }
}

/// The same for a path so fast that a symbol only says something about the ones near it. Then the table of 79 by 79 is
/// a narrow band, and of what comes out only that band is needed.
fn path_of_near_ones(common: &[f64; SYMBOLS], h: &Hints) -> (Row, Row, Row) {
    type Band = [[f64; NEAR + 1]; SYMBOLS];
    let sure: [f64; SYMBOLS] = std::array::from_fn(|i| (h.sure[i] as f64).max(1e-6));
    let root = sure.map(f64::sqrt);
    // Row i, and how far to the left of the middle.
    let mut lower: Band = [[0.0; NEAR + 1]; SYMBOLS];
    for i in 0..SYMBOLS {
        let first = i.saturating_sub(NEAR);
        for j in first..=i {
            let whole = root[i] * root[j] * common[i - j];
            let left = (first..j).map(|x| lower[i][i - x] * lower[j][j - x]).fold(whole, |all, part| all - part);
            lower[i][i - j] = if i == j { (left + 1.0).max(1e-6).sqrt() } else { left / lower[j][0] };
        }
    }
    let spread_out = |v: &[f64; SYMBOLS]| -> [f64; SYMBOLS] {
        std::array::from_fn(|i| (i.saturating_sub(NEAR)..(i + NEAR + 1).min(SYMBOLS)).map(|j| common[i.abs_diff(j)] * v[j]).sum())
    };
    let given = |hint: &Row| -> Row {
        let hint: [f64; SYMBOLS] = std::array::from_fn(|i| hint[i] as f64);
        let all = spread_out(&hint);
        let mut y: [f64; SYMBOLS] = std::array::from_fn(|i| root[i] * all[i]);
        for i in 0..SYMBOLS {
            y[i] = (1..=NEAR.min(i)).fold(y[i], |s, d| s - lower[i][d] * y[i - d]) / lower[i][0];
        }
        for i in (0..SYMBOLS).rev() {
            y[i] = (1..=NEAR.min(SYMBOLS - 1 - i)).fold(y[i], |s, d| s - lower[i + d][d] * y[i + d]) / lower[i][0];
        }
        let out = spread_out(&std::array::from_fn(|i| hint[i] - root[i] * y[i]));
        std::array::from_fn(|i| if i < SYMBOLS { out[i] as f32 } else { 0.0 })
    };
    // From the last symbol back to the first: what that table is turned around, only near the middle.
    let mut turned: Band = [[0.0; NEAR + 1]; SYMBOLS];
    let mut unsure = [0f32; ROOM];
    for j in (0..SYMBOLS).rev() {
        let most = NEAR.min(SYMBOLS - 1 - j);
        let scale = 1.0 / lower[j][0];
        for i in (1..=most).rev() {
            let at = |k: usize| if k <= i { turned[j + k][i - k] } else { turned[j + i][k - i] };
            turned[j][i] = -scale * (1..=most).map(|k| lower[j + k][k] * at(k)).sum::<f64>();
        }
        turned[j][0] = scale * (scale - (1..=most).map(|k| lower[j + k][k] * turned[j][k]).sum::<f64>());
        unsure[j] = ((1.0 - turned[j][0]) / sure[j]) as f32;
    }
    (given(&h.re), given(&h.im), unsure)
}

fn path_of_shapes(spread: &Spread, h: &Hints) -> (Row, Row, Row) {
    let n = spread.shapes.len();
    let mut below = [[0f32; SHAPES]; SHAPES];
    let mut rows = [[0f32; ROOM]; SHAPES];
    let (mut re, mut im, mut unsure) = ([0f32; ROOM], [0f32; ROOM], spread.rest);
    for j in 0..n {
        let mut row = spread.shapes[j];
        let weighted: Row = std::array::from_fn(|i| row[i] * h.sure[i]);
        for k in 0..j {
            // Every row is a sum of the shapes, so this needs no second table.
            let part = dot(&weighted, &rows[k]);
            below[j][k] = part;
            add(&mut row, &rows[k], -part);
        }
        let whole = 1.0 + dot(&weighted, &spread.shapes[j]) - below[j][..j].iter().map(|b| b * b).sum::<f32>();
        let scale = 1.0 / whole.max(1e-6).sqrt();
        row.iter_mut().for_each(|r| *r *= scale);
        add(&mut re, &row, dot(&row, &h.re));
        add(&mut im, &row, dot(&row, &h.im));
        unsure.iter_mut().zip(&row).for_each(|(u, r)| *u += r * r);
        rows[j] = row;
    }
    (re, im, unsure)
}

/// Follows a path through the message, given how likely each tone is. Gives how much better each tone explains what
/// was heard than noise does, judged by the path that all other symbols agree on.
fn follow(cells: &Cells, spread: &Spread, likely: &PerTone, h: &mut Hints, times: usize) -> PerTone {
    /// Only part of the way each time, so that it does not swing.
    const STEP: f32 = 0.7;
    let mut out = [[0f32; 8]; SYMBOLS];
    // Before the first hint it can be anywhere.
    let nothing = h.sure.iter().all(|s| *s == 0.0);
    for time in 0..=times {
        let (re, im, unsure) = if nothing && time == 0 { ([0.0; ROOM], [0.0; ROOM], [1.0; ROOM]) } else { path(spread, h) };
        for k in (0..SYMBOLS).filter(|k| cells.there[*k]) {
            // The path without what this symbol said itself.
            let whole = 1.0 / unsure[k].max(1e-5);
            let others = (whole - h.sure[k]).max(1.0);
            let spread_out = 1.0 / others;
            let at = Complex32::new((re[k] * whole - h.re[k]) * spread_out, (im[k] * whole - h.im[k]) * spread_out);
            let (tones, strength) = (&cells.tones[k], &cells.strength[k]);
            let mut each = [0f32; 8];
            for t in 0..8 {
                let (g, z) = (strength[t], tones[t]);
                let wide = 1.0 + g * g * spread_out;
                let (a, b) = (z.re - at.re * g, z.im - at.im * g);
                each[t] = z.re * z.re + z.im * z.im - (a * a + b * b) / wide - ln(wide);
            }
            out[k] = each;
            if time == times {
                continue;
            }
            let mut p: [f32; 8] = std::array::from_fn(|t| each[t] + likely[k][t]);
            let top = p.iter().fold(f32::MIN, |m, x| m.max(*x));
            p.iter_mut().for_each(|p| *p = exp(*p - top));
            let all = 1.0 / p.iter().sum::<f32>();
            // Where the path would be with this symbol, over all tones that it can have.
            let (mut a, mut b, mut square, mut narrow) = (0f32, 0f32, 0f32, 0f32);
            for t in 0..8 {
                let (g, z, p) = (strength[t], tones[t], p[t] * all);
                let v = 1.0 / (others + g * g);
                let (x, y) = ((at.re * others + g * z.re) * v, (at.im * others + g * z.im) * v);
                a += p * x;
                b += p * y;
                square += p * (x * x + y * y);
                narrow += p * v;
            }
            let v = (narrow + square - a * a - b * b).max(1e-9);
            let most = strength.iter().fold(0f32, |m, g| m.max(g * g));
            let sure = (1.0 / v - others).clamp(0.0, most);
            let (x, y) = if sure > 0.0 { (a * (sure + others) - at.re * others, b * (sure + others) - at.im * others) } else { (0.0, 0.0) };
            h.sure[k] += STEP * (sure - h.sure[k]);
            h.re[k] += STEP * (x - h.re[k]);
            h.im[k] += STEP * (y - h.im[k]);
        }
    }
    out
}

/// How likely each tone is, from the known tones and what is known about the bits.
pub fn likely(bits: Option<&Sure>) -> PerTone {
    let mut out = [[0f32; 8]; SYMBOLS];
    for (k, tone) in sync_of::<Ft8>() {
        out[k] = [-40.0; 8];
        out[k][tone] = 0.0;
    }
    if let Some(bits) = bits {
        for group in 0..Ft8::DATA {
            out[symbol_of::<Ft8>(group)] = by_tone(|h| pattern(&bits[group * 3..], h));
        }
    }
    out
}

/// What these three bits together say for this pattern.
fn pattern(bits: &[f32], h: usize) -> f32 {
    (0..3).filter(|b| h >> (2 - b) & 1 == 1).map(|b| bits[b]).sum()
}

fn by_tone(value: impl Fn(usize) -> f32) -> [f32; 8] {
    let mut out = [0.0; 8];
    Ft8::GRAY.iter().enumerate().for_each(|(h, tone)| out[*tone] = value(h));
    out
}

/// Back to bits: what the tones say about them, without what was known already.
fn bits_of(heard: &PerTone, known: Option<&Sure>) -> Sure {
    let mut out = [0f32; BITS];
    for group in 0..Ft8::DATA {
        let k = symbol_of::<Ft8>(group);
        let before = known.map(|b| &b[group * 3..]);
        let mut fits: [f32; 8] = std::array::from_fn(|h| heard[k][Ft8::GRAY[h]] + before.map_or(0.0, |b| pattern(b, h)));
        let top = fits.iter().fold(f32::MIN, |m, f| m.max(*f));
        fits.iter_mut().for_each(|f| *f = (*f - top).exp());
        let all: f32 = fits.iter().sum();
        for b in 0..3 {
            let ones: f32 = (0..8).filter(|h| h >> (2 - b) & 1 == 1).map(|h| fits[h]).sum();
            out[group * 3 + b] = ((ones + DOUBT * all) / (all - ones + DOUBT * all)).ln() - before.map_or(0.0, |k| k[b]);
        }
    }
    out
}

/// Whether there is a signal at all, whatever it says.
fn signal(heard: &PerTone) -> f32 {
    let sync: f32 = sync_of::<Ft8>().map(|(k, tone)| heard[k][tone].clamp(-3.0, 6.0)).sum();
    let data = |group: usize| (sum_of(&heard[symbol_of::<Ft8>(group)]) - 8f32.ln()).clamp(-3.0, 6.0);
    sync + (0..Ft8::DATA).map(data).sum::<f32>()
}

/// How much better exactly this message explains what was heard than chance does, the phase included. Symbol by symbol,
/// the known ones first, each judged by a path that only knows the ones before it. For a wrong message the average of
/// e to this power is at most 1, so the chance that it comes above x by luck is at most e to the power -x.
fn evidence(cells: &Cells, spread: &Spread, tones: &Tones) -> f32 {
    luck(&fits_along(cells, spread, tones, &[]), tones)
}

/// For a message of which only the sender is certain: how much speaks for the rest of it, and how much for what comes after
/// both call signs. The phase is lined up by the sender and the sync tones, so the rest has no part in that. Every way to follow
/// it counts as much.
pub fn beyond_the_sender(symbols: &Symbols, noise: &Noise, spreads: &[Spread], tones: &Tones) -> (f32, f32) {
    let sender: Vec<usize> = SENDER.map(symbol_of::<Ft8>).collect();
    let mut known = likely(None);
    for k in &sender {
        known[*k] = [-40.0; 8];
        known[*k][tones[*k]] = 0.0;
    }
    let cells = Cells::new(symbols, noise);
    let (mut rest, mut after_calls) = (vec![], vec![]);
    for (hz, seconds) in cells.line_up(&known, LINE_UPS) {
        let cells = cells.turned(hz, seconds);
        for spread in spreads {
            let mut fits = fits_along(&cells, spread, tones, &sender);
            rest.push(luck(&fits, tones));
            (0..CALLS).for_each(|group| fits[symbol_of::<Ft8>(group)] = [0.0; 8]);
            after_calls.push(luck(&fits, tones));
        }
    }
    (mean_of(&rest), mean_of(&after_calls))
}

/// The average of what these stand for, all being natural logarithms.
fn mean_of(all: &[f32]) -> f32 {
    let top = all.iter().fold(f32::MIN, |m, x| m.max(*x));
    top + (all.iter().map(|x| (x - top).exp()).sum::<f32>() / all.len() as f32).ln()
}

/// How much better than chance these tones are, when the tones fit so well.
fn luck(fits: &PerTone, tones: &Tones) -> f32 {
    let one = |k: usize| says(&fits[k])[tones[k]];
    (0..Ft8::DATA).map(symbol_of::<Ft8>).filter(|k| fits[*k] != [0.0; 8]).map(one).sum()
}

/// How much one symbol speaks for each tone. One symbol in twenty may be spoiled by something else.
fn says(fits: &[f32; 8]) -> [f32; 8] {
    let all = sum_of(fits);
    fits.map(|f| (0.95 * 8.0 * (f - all).exp() + 0.05).ln())
}

/// How well each tone fits at each symbol, along the path of this message. Besides the sync tones these symbols are known.
fn fits_along(cells: &Cells, spread: &Spread, tones: &Tones, also_known: &[usize]) -> PerTone {
    let known: Vec<usize> = sync_of::<Ft8>().map(|(k, _)| k).chain(also_known.iter().copied()).collect();
    let mut order: Vec<usize> = (0..SYMBOLS).filter(|k| cells.there[*k]).collect();
    // The nearest to what is known first.
    order.sort_by_key(|k| known.iter().map(|c| c.abs_diff(*k)).min());
    let mut rows: Vec<Vec<f64>> = vec![];
    let mut seen: Vec<(f64, f64)> = vec![];
    let mut out = [[0f32; 8]; SYMBOLS];
    for (n, k) in order.iter().copied().enumerate() {
        let mut row = vec![0f64; n + 1];
        let (mut a, mut b, mut explained) = (0f64, 0f64, 0f64);
        for i in 0..n {
            let j = order[i];
            let common = spread.common[k.abs_diff(j)] * cells.strength[j][tones[j]] as f64;
            row[i] = (common - (0..i).map(|x| rows[i][x] * row[x]).sum::<f64>()) / rows[i][i];
            a += row[i] * seen[i].0;
            b += row[i] * seen[i].1;
            explained += row[i] * row[i];
        }
        let unsure = (1.0 - explained).max(1e-9);
        if !known.contains(&k) {
            out[k] = std::array::from_fn(|t| {
                let (g, z) = (cells.strength[k][t], cells.tones[k][t]);
                let wide = 1.0 + g * g * unsure as f32;
                z.norm_sqr() - (z - Complex32::new(a as f32, b as f32) * g).norm_sqr() / wide - wide.ln()
            });
        }
        let g = cells.strength[k][tones[k]] as f64;
        row[..n].iter_mut().for_each(|r| *r *= g);
        row[n] = (g * g * unsure + 1.0).sqrt();
        let z = cells.tones[k][tones[k]];
        seen.push(((z.re as f64 - g * a) / row[n], (z.im as f64 - g * b) / row[n]));
        rows.push(row);
    }
    out
}

/// What the error correction learned, for the next time that the path is followed.
fn opinion(repair: &Repair, bits: &Sure) -> Sure {
    let after = repair.after(bits, 4);
    std::array::from_fn(|b| ((after[b] - bits[b]) * 0.8).clamp(-5.0, 5.0))
}

/// One way to follow the phase at one place, and how far that came. With several periods that say the same, each has a
/// path of its own, and they share what is known about the message.
#[derive(Clone)]
pub struct Look {
    spread: usize,
    periods: Vec<Followed>,
    /// How clear the signal is, whatever it says.
    pub signal: f32,
    known: Option<Sure>,
    turn: usize,
    /// It cannot go further back and forth.
    pub over: bool,
    /// For the thorough error correction, later.
    open: Vec<Sure>,
    /// All that the deeper search gave, to choose from in the end.
    pub list: Vec<Word>,
}

#[derive(Clone)]
struct Followed {
    cells: Cells,
    hints: Hints,
    tones: PerTone,
}

impl Look {
    /// The first look at a place, already lined up: the paths that show a signal. This drops most places before
    /// anything takes long.
    pub fn first(cells: &[Cells], spreads: &[Spread]) -> Vec<Look> {
        let nothing = likely(None);
        let mut out = vec![];
        let mut most = f32::MIN;
        // The usual speeds first. If those show nothing at all, the slowest and the fastest will not either.
        for spread in [1, 2, 0, 3] {
            if spread % 3 == 0 && most < SOME_SIGNAL {
                continue;
            }
            let one = |cells: &Cells| {
                let mut hints = Hints::new();
                let tones = follow(cells, &spreads[spread], &nothing, &mut hints, 3);
                Followed { cells: cells.clone(), hints, tones }
            };
            let periods: Vec<Followed> = cells.iter().map(one).collect();
            let signal = periods.iter().map(|p| signal(&p.tones)).sum();
            most = most.max(signal);
            if signal >= SIGNAL {
                out.push(Look { spread, periods, signal, known: None, turn: 0, over: false, open: vec![], list: vec![] });
            }
        }
        out
    }

    /// Follows the phase again, now with what the error correction made of it.
    pub fn follow_on(&mut self, spreads: &[Spread]) {
        let likely = likely(self.known.as_ref());
        for p in &mut self.periods {
            p.tones = follow(&p.cells, &spreads[self.spread], &likely, &mut p.hints, 3);
        }
    }

    /// Whether the quick error correction was tried already.
    pub fn began(&self) -> bool {
        self.turn > 0
    }

    /// The quick error correction on what is heard now.
    pub fn quick(&mut self, repair: &Repair) -> Option<Word> {
        let mut tones = self.periods[0].tones;
        for p in &self.periods[1..] {
            tones.iter_mut().zip(&p.tones).for_each(|(s, e)| s.iter_mut().zip(e).for_each(|(s, e)| *s += e));
        }
        let bits = bits_of(&tones, self.known.as_ref());
        let (word, first) = repair.talk(&bits, 30);
        if word.is_some() {
            self.over = true;
            return word;
        }
        if self.turn != 1 {
            self.open.extend([bits, first]);
        }
        self.known = Some(opinion(repair, &bits));
        self.turn += 1;
        self.over = self.turn == TURNS;
        None
    }

    /// The thorough error correction, on everything that the quick one could not read: each time the next message. With it,
    /// whether only the deeper search gives it: that chose from far more, so it is more often wrong.
    pub fn thorough(&mut self) -> Option<(Word, bool)> {
        while !self.open.is_empty() {
            let bits = self.open.remove(0);
            let near = search(&bits, false);
            let far = search_with_check(&bits, WORTH_A_LOOK);
            let first = far.first().copied().or(near);
            for w in far {
                if !self.list.contains(&w) {
                    self.list.push(w);
                }
            }
            if let Some(word) = first {
                return Some((word, near != Some(word)));
            }
        }
        None
    }

    /// The evidence of all periods together. Who sends the same again also gives the same luck again, so that counts once:
    /// first the periods are added for each tone, and then comes the question how likely these tones are by chance.
    pub fn evidence_together(&self, spreads: &[Spread], word: &Word) -> f32 {
        let tones = super::tones_of::<Ft8>(word);
        luck(&self.fits_together(spreads, &tones), &tones)
    }

    fn fits_together(&self, spreads: &[Spread], tones: &Tones) -> PerTone {
        let mut all = [[0f32; 8]; SYMBOLS];
        for p in &self.periods {
            let fits = fits_along(&p.cells, &spreads[self.spread], tones, &[]);
            all.iter_mut().zip(&fits).for_each(|(a, f)| a.iter_mut().zip(f).for_each(|(a, f)| *a += f));
        }
        all
    }

    /// Nearly the same as the evidence, and much quicker: by the path as it was followed last, whatever the message says.
    pub fn roughly(&self, word: &Word) -> f32 {
        let tones = super::tones_of::<Ft8>(word);
        self.periods.iter().map(|p| luck(&p.tones, &tones)).sum()
    }

    /// Whether the message fits as well as the right one should, see [`as_expected`].
    pub fn as_expected(&self, spreads: &[Spread], word: &Word) -> f32 {
        let tones = super::tones_of::<Ft8>(word);
        let fits = self.fits_together(spreads, &tones);
        let there = (0..Ft8::DATA).map(symbol_of::<Ft8>).filter(|k| fits[*k] != [0.0; 8]);
        let says: Vec<([f32; 8], usize)> = there.map(|k| (says(&fits[k]), tones[k])).collect();
        as_expected(says.iter().map(|(s, tone)| (&s[..], *tone)))
    }

    /// The evidence in this period for what comes after the call signs.
    pub fn evidence_of_rest(&self, spreads: &[Spread], word: &Word) -> f32 {
        let tones = super::tones_of::<Ft8>(word);
        let mut cells = self.periods[0].cells.clone();
        cells.without_calls();
        evidence(&cells, &spreads[self.spread], &tones)
    }

    /// The evidence for a message, in each period.
    pub fn evidence(&self, spreads: &[Spread], word: &Word) -> Vec<f32> {
        let tones = super::tones_of::<Ft8>(word);
        self.periods.iter().map(|p| evidence(&p.cells, &spreads[self.spread], &tones)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that are the same in every run, spread as noise is.
    struct Chance(u64);

    impl Chance {
        fn even(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }

        fn wave(&mut self) -> Complex32 {
            let far = (-self.even().max(1e-300).ln()).sqrt();
            turn(TAU * self.even()) * far as f32
        }
    }

    /// What [`path`] gives, worked out in full: all 79 symbols against each other, with twice the digits.
    fn in_full(spread: &Spread, h: &Hints) -> (Row, Row, Row) {
        let mut rows = [[0f64; SYMBOLS]; SYMBOLS];
        let (mut re, mut im, mut unsure) = ([0f64; SYMBOLS], [0f64; SYMBOLS], [1f64; SYMBOLS]);
        let root = |i: usize| (h.sure[i] as f64).sqrt();
        let given = |hint: &Row, k: usize| (0..SYMBOLS).map(|q| spread.common[k.abs_diff(q)] * hint[q] as f64).sum::<f64>();
        for k in 0..SYMBOLS {
            (re[k], im[k]) = (given(&h.re, k), given(&h.im, k));
        }
        let mut lower = vec![[0f64; SYMBOLS]; SYMBOLS];
        for i in 0..SYMBOLS {
            for j in 0..=i {
                let whole = root(i) * root(j) * spread.common[i - j] + if i == j { 1.0 } else { 0.0 };
                let left = whole - (0..j).map(|x| lower[i][x] * lower[j][x]).sum::<f64>();
                lower[i][j] = if i == j { left.sqrt() } else { left / lower[j][j] };
            }
            let row: [f64; SYMBOLS] = std::array::from_fn(|q| {
                let before: f64 = (0..i).map(|j| lower[i][j] * rows[j][q]).sum();
                (root(i) * spread.common[i.abs_diff(q)] - before) / lower[i][i]
            });
            rows[i] = row;
            let with = |hint: &Row| (0..SYMBOLS).map(|q| row[q] * hint[q] as f64).sum::<f64>();
            let (a, b) = (with(&h.re), with(&h.im));
            for q in 0..SYMBOLS {
                re[q] -= row[q] * a;
                im[q] -= row[q] * b;
                unsure[q] -= row[q] * row[q];
            }
        }
        let row = |v: [f64; SYMBOLS]| std::array::from_fn(|i| if i < SYMBOLS { v[i] as f32 } else { 0.0 });
        (row(re), row(im), row(unsure))
    }

    /// A few shapes in place of a table of 79 by 79 is only there for the speed.
    #[test]
    fn the_short_way_to_the_path_gives_the_same() {
        let mut chance = Chance(20_261_229);
        for (spread, hz) in Spread::all().iter().zip(SPREADS) {
            let mut worst = [0f32; 3];
            for strength in [0.3f32, 1.0, 1.8, 3.0, 10.0, 100.0] {
                for _ in 0..20 {
                    // A path of this speed, tones that nobody knows, and noise.
                    let made: Vec<(Complex32, &Row)> = spread.shapes.iter().map(|s| (chance.wave(), s)).collect();
                    let at = |k: usize| made.iter().fold(ZERO, |sum, (w, s)| sum + w * s[k]);
                    let mut h = Hints::new();
                    for k in 0..SYMBOLS {
                        let sure = strength * chance.even() as f32;
                        let hint = at(k) * sure + chance.wave() * sure.sqrt();
                        (h.sure[k], h.re[k], h.im[k]) = (sure, hint.re, hint.im);
                    }
                    let (a, b) = (path(spread, &h), in_full(spread, &h));
                    for k in 0..SYMBOLS {
                        for (w, (x, y)) in worst.iter_mut().zip([(a.0[k], b.0[k]), (a.1[k], b.1[k]), (a.2[k], b.2[k])]) {
                            *w = w.max((x - y).abs());
                        }
                    }
                }
            }
            println!("{hz} Hz, {} shapes: at most {worst:?} off, of a path of about 1", spread.shapes.len());
            assert!(worst.iter().all(|w| *w < 0.1), "{hz} Hz: {worst:?}");
        }
    }
}
