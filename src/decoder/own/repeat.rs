//! Adds up repeats. A station that calls CQ says the same thing again 30 seconds later, at the same place. Each time may be
//! too weak to read, and together they can be enough. This works on what was left of the periods after everything that
//! could be read was taken out.

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, Look, Spread};
use super::later::{EARLIER, Spot};
use super::listen::{Fading, Heard, Noise};
use super::repair::{BITS, Sure};
use super::shape::Ft8;
use super::signal::{Place, Symbols, symbols};
use super::{Team, Tools};

/// The message has to be in the period of now too, at least with this much evidence. Otherwise an old message would
/// be shown as a new one. With 5 that still happened, once in 1500 made-up periods.
const NOW: f32 = 9.0;
/// In each period on average, so many of the sync tones have to be the strongest at their moment.
const RIGHT: usize = 5;
/// The bits of both call signs.
const CALL_BITS: usize = 57;
/// Exact places to try.
const EXACT: usize = 2;

/// What was left of a period.
pub struct Left {
    pub period: i64,
    pub spectrum: Vec<Complex32>,
    /// How loud each frequency was at each moment, against what is usual.
    pub picture: Vec<f32>,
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

    /// The places in the sums of this period and earlier ones: each with one of them, and with all together.
    pub fn repeat_places<'a>(&self, now: &[f32], left: &'a [Left], period: i64, band: (f32, f32), most: usize, team: Team) -> Vec<(Vec<&'a Left>, Place)> {
        let back = |n: i64| left.iter().find(|l| l.period + 2 * n == period);
        let earlier: Vec<&Left> = (1..=EARLIER).filter_map(back).collect();
        let mut sets: Vec<Vec<&Left>> = earlier.iter().map(|l| vec![*l]).collect();
        if earlier.len() > 1 {
            sets.push(earlier);
        }
        let places = |set: &Vec<&'a Left>| {
            let mut sum = now.to_vec();
            for l in set {
                sum.iter_mut().zip(&l.picture).for_each(|(s, p)| *s += p);
            }
            let places = self.finder.places_in(&sum, band.0, band.1, most, Team { threads: 1, ..team });
            Some(places.into_iter().map(|p| (set.clone(), p)).collect::<Vec<_>>())
        };
        team.all(&sets, || false, places).into_iter().flatten().collect()
    }

    /// The first look at one place in several periods at once. The first one is the period of now. With `only_calls` just the
    /// call signs are taken from the others: in a conversation the rest changes.
    pub fn first_look_together(&self, spectra: &[&[Complex32]], place: &Place, spreads: &[Spread], only_calls: bool) -> Option<Spot> {
        let cut = |s: &&[Complex32]| {
            let mut cut = self.transforms.cut(s, place.hz, false);
            let power = cut.iter().map(|c| c.norm_sqr()).sum::<f32>() / cut.len() as f32;
            cut.iter_mut().for_each(|c| *c /= power.max(1e-20).sqrt());
            cut
        };
        let cuts: Vec<Vec<Complex32>> = spectra.iter().map(cut).collect();
        let mut spot = Spot::new(*place, true);
        for at in self.finder.exactly_in_all(&cuts, place.start, EXACT) {
            let here = |(cut, (start, off)): (&Vec<Complex32>, &(i32, f32))| {
                let symbols = symbols::<Ft8>(cut, *start, *off);
                Noise::new::<Ft8>(&symbols).map(|noise| (symbols, noise))
            };
            let Some(periods) = cuts.iter().zip(&at).map(here).collect::<Option<Vec<(Box<Symbols>, Noise)>>>() else { continue };
            if periods.iter().map(|(_, noise)| noise.right).sum::<usize>() < RIGHT * periods.len() {
                continue;
            }
            let mut sure: Sure = [0.0; BITS];
            for (n, (symbols, noise)) in periods.iter().enumerate() {
                let one = Heard::<Ft8>::new(symbols, noise, Fading(1000.0, 4)).bits(2, &self.bessel);
                let same = if only_calls && n > 0 { CALL_BITS } else { BITS };
                sure[..same].iter_mut().zip(&one).for_each(|(s, o)| *s += o);
            }
            let likely = deep::likely(Some(&sure));
            let lined_up = |(symbols, noise): &(Box<Symbols>, Noise)| {
                let cells = Cells::new(symbols, noise);
                let (hz, seconds) = cells.line_up(&likely, 1)[0];
                cells.turned(hz, seconds)
            };
            let mut cells: Vec<Cells> = periods.iter().map(lined_up).collect();
            if only_calls {
                cells[1..].iter_mut().for_each(Cells::only_calls);
            }
            spot.add(Place { start: at[0].0, hz: place.hz + at[0].1 }, Look::first(&cells, spreads));
        }
        spot.with_a_signal()
    }
}

/// Whether the message is in each of the periods, and certainly in this one.
pub fn in_all(evidence: &[f32]) -> bool {
    evidence[0] >= NOW && evidence[1..].iter().all(|e| *e >= 0.0)
}
