//! Adds up repeats. A station that calls CQ says the same thing again 30 seconds later, at the same place. Each time may be
//! too weak to read, and together they can be enough. This works on what was left of the periods after everything that
//! could be read was taken out.

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, Hints, PerTone, Spread, TURNS};
use super::later::{EARLIER, EXTRA, SURE_ENOUGH, Way};
use super::listen::{Fading, Heard, Noise};
use super::memory::Memory;
use super::repair::{Sure, Word, search};
use super::shape::{Ft8, Shape};
use super::signal::{Place, Symbols, symbols, tones_of};
use super::{Found, Team, Tools, cost, texts};

/// The message has to be in the period of now too, at least with this much evidence. Otherwise an old message would
/// be shown as a new one. With 5 that still happened, once in 1500 made-up periods.
const NOW: f32 = 9.0;
/// In each period on average, so many of the sync tones have to be the strongest at their moment.
const RIGHT: usize = 5;
/// Exact places to try.
const EXACT: usize = 2;

/// What was left of a period.
pub struct Left {
    pub period: i64,
    pub spectrum: Vec<Complex32>,
    /// How loud each frequency was at each moment, against what is usual.
    pub picture: Vec<f32>,
}

/// One place in one of the periods.
struct Here {
    symbols: Box<Symbols>,
    noise: Noise,
}

impl Tools<Ft8> {
    /// The picture of [`super::find`], scaled so that periods can be added.
    pub fn level_picture(&self, spectrum: &[Complex32]) -> Vec<f32> {
        let mut picture = self.finder.picture(&self.transforms.sound(spectrum));
        let mut some: Vec<f32> = picture.iter().copied().step_by(37).collect();
        let middle = some.len() / 2;
        let usual = some.select_nth_unstable_by(middle, f32::total_cmp).1.max(1e-9);
        picture.iter_mut().for_each(|p| *p /= usual);
        picture
    }

    /// Reads what can only be read by adding up periods.
    #[expect(clippy::too_many_arguments)]
    pub fn repeats(&self, now: &Left, left: &[Left], band: (f32, f32), memory: &Memory, spreads: &[Spread], way: Way, team: Team, stop: &(dyn Fn() -> bool + Sync)) -> Vec<Found> {
        let back = |n: i64| left.iter().find(|l| l.period + 2 * n == now.period);
        let earlier: Vec<&Left> = (1..=EARLIER).filter_map(back).collect();
        // Each with the period of now, and all of them together.
        let mut sets: Vec<Vec<&Left>> = earlier.iter().map(|l| vec![*l]).collect();
        if earlier.len() > 1 {
            sets.push(earlier);
        }
        let mut jobs: Vec<(Vec<&Left>, Place)> = vec![];
        for set in sets {
            if stop() {
                return vec![];
            }
            let mut sum = now.picture.clone();
            for l in &set {
                sum.iter_mut().zip(&l.picture).for_each(|(s, p)| *s += p);
            }
            jobs.extend(self.finder.places_in(&sum, band.0, band.1, way.repeat_places()).into_iter().map(|p| (set.clone(), p)));
        }
        team.all(&jobs, stop, |(set, place)| {
            let spectra: Vec<&[Complex32]> = std::iter::once(now).chain(set.iter().copied()).map(|l| &l.spectrum[..]).collect();
            self.read_together(&spectra, place, memory, spreads)
        })
    }

    /// Tries to read one place in several periods at once. The first one is the period of now.
    fn read_together(&self, spectra: &[&[Complex32]], place: &Place, memory: &Memory, spreads: &[Spread]) -> Option<Found> {
        let cut = |s: &&[Complex32]| {
            let mut cut = self.transforms.cut(s, place.hz, false);
            let power = cut.iter().map(|c| c.norm_sqr()).sum::<f32>() / cut.len() as f32;
            cut.iter_mut().for_each(|c| *c /= power.max(1e-20).sqrt());
            cut
        };
        let cuts: Vec<Vec<Complex32>> = spectra.iter().map(cut).collect();
        for at in self.finder.exactly_in_all(&cuts, place.start, EXACT) {
            let here = |(cut, (start, off)): (&Vec<Complex32>, &(i32, f32))| {
                let symbols = symbols::<Ft8>(cut, *start, *off);
                Noise::new::<Ft8>(&symbols).map(|noise| Here { symbols, noise })
            };
            let Some(periods) = cuts.iter().zip(&at).map(here).collect::<Option<Vec<Here>>>() else { continue };
            if periods.iter().map(|p| p.noise.right).sum::<usize>() < RIGHT * periods.len() {
                continue;
            }
            let at = Place { start: at[0].0, hz: place.hz + at[0].1 };
            if let Some(found) = self.read_periods(&periods, at, memory, spreads) {
                return Some(found);
            }
        }
        None
    }

    fn read_periods(&self, periods: &[Here], place: Place, memory: &Memory, spreads: &[Spread]) -> Option<Found> {
        let believe = |word: Word, evidence: Vec<f32>| {
            if evidence[0] < NOW || evidence[1..].iter().any(|e| *e < 0.0) {
                return None;
            }
            let m = texts::read(word.0, &memory.calls)?;
            let quality = evidence.iter().sum::<f32>() - cost(&m, memory, false) - EXTRA;
            (quality >= SURE_ENOUGH).then(|| Found::new::<Ft8>(word, m, quality, place))
        };
        let heard: Vec<Heard<Ft8>> = periods.iter().map(|p| Heard::new(&p.symbols, &p.noise, Fading(1000.0, 4))).collect();
        let sum = |n: usize| {
            let each: Vec<Sure> = heard.iter().map(|h| h.bits(n, &self.bessel)).collect();
            std::array::from_fn(|b| each.iter().map(|s| s[b]).sum()) as Sure
        };
        let three = sum(3);
        let likely = deep::likely(Some(&three));
        let cells: Vec<Cells> = periods
            .iter()
            .map(|p| {
                let cells = Cells::new(&p.symbols, &p.noise);
                let (hz, seconds) = cells.line_up(&likely, 1)[0];
                cells.turned(hz, seconds)
            })
            .collect();
        let nothing = deep::likely(None);
        let first: Vec<(Vec<Hints>, Vec<PerTone>)> = spreads
            .iter()
            .map(|spread| {
                let mut hints = vec![Hints::new(); cells.len()];
                let tones = cells.iter().zip(&mut hints).map(|(c, h)| deep::follow(c, spread, &nothing, h, 6)).collect();
                (hints, tones)
            })
            .collect();
        let best = first.iter().map(|(_, tones)| tones.iter().map(deep::signal).sum::<f32>()).fold(f32::MIN, f32::max);
        if best < deep::SIGNAL {
            return None;
        }
        let words = |bits: &Sure, thorough: bool| {
            let (word, first) = self.repair.talk(bits, 30);
            let searched = if word.is_none() && thorough { [search(bits, false), search(&first, false)] } else { [None, None] };
            (word.is_some(), word.into_iter().chain(searched.into_iter().flatten()).collect::<Vec<Word>>())
        };
        for bits in [sum(1), three] {
            for word in words(&bits, true).1 {
                let tones = tones_of::<Ft8>(&word);
                if let Some(found) = believe(word, heard.iter().map(|h| h.evidence(&tones, 0, 1, &self.bessel)).collect()) {
                    return Some(found);
                }
            }
        }
        // The same with the phase followed in each period. What is known about the message they share.
        for (spread, (mut hints, tones)) in spreads.iter().zip(first) {
            let mut known: Option<Sure> = None;
            for turn in 0..TURNS {
                let mut sum = [[0f32; 8]; Ft8::SYMBOLS];
                let likely = deep::likely(known.as_ref());
                for (i, (c, h)) in cells.iter().zip(&mut hints).enumerate() {
                    let each = if turn == 0 { tones[i] } else { deep::follow(c, spread, &likely, h, 3) };
                    sum.iter_mut().zip(&each).for_each(|(s, e)| s.iter_mut().zip(e).for_each(|(s, e)| *s += e));
                }
                let bits = deep::bits_of(&sum, known.as_ref());
                let (fits, all) = words(&bits, turn != 1);
                for word in all {
                    let tones = tones_of::<Ft8>(&word);
                    if let Some(found) = believe(word, cells.iter().map(|c| deep::evidence(c, spread, &tones)).collect()) {
                        return Some(found);
                    }
                }
                if fits {
                    break;
                }
                known = Some(deep::opinion(&self.repair, &bits));
            }
        }
        None
    }
}
