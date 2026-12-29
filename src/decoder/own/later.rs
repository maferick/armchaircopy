//! A second look at a period, when the ordinary messages are on the screen already. It takes seconds instead of a part of
//! one, so it runs beside everything else, and stops when it has to.
//!
//! It has a memory of its own. So the ordinary messages are the same with it and without it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, Spread};
use super::listen::{Fading, Heard, Noise};
use super::memory::Memory;
use super::repair::Word;
use super::repeat::Left;
use super::shape::{Ft8, Shape};
use super::signal::{Place, symbols};
use super::{Changed, Found, HAS_CHANGED, Hopeless, Looked, Team, Tools, cost, texts};
use crate::decoder::{Ask, Decode, LookAgain};

/// What it takes to believe a message here: more than in the ordinary look, because so many places are tried.
pub const SURE_ENOUGH: f32 = 10.0;
/// What a message costs extra for being read this way.
pub const EXTRA: f32 = 2.0;
const ROUNDS: usize = 5;
/// Nothing can be read that is weaker than this, in dB, also not from three periods together.
const WEAKEST: f32 = -28.0;
/// Repeats from so many turns of the same station ago.
pub const EARLIER: i64 = 2;

/// How far to go. The light way is for a slow PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Light,
    Full,
}

impl Way {
    /// Places to try in a round, exact places for each, and ways to line up the phase.
    fn effort(self) -> (usize, usize, usize) {
        match self {
            Way::Light => (500, 1, 2),
            Way::Full => (1200, 2, 3),
        }
    }

    /// Places to try in each sum of periods.
    pub fn repeat_places(self) -> usize {
        match self {
            Way::Light => 150,
            Way::Full => 400,
        }
    }
}

/// A period that the ordinary look is ready with.
pub struct Rest {
    pub sound: Vec<f32>,
    pub heard: Vec<Decode>,
    pub ask: Ask,
    /// The sound without what was read, for our own second look.
    pub(super) looked: Looked,
    pub(super) tools: Arc<Tools<Ft8>>,
}

/// A message that the ordinary look did not find.
#[derive(Clone, Debug, PartialEq)]
pub struct Late {
    pub decode: Decode,
    /// How much better than chance, as a natural logarithm, after everything that speaks against it.
    pub sure: f32,
}

pub struct Deeper {
    spreads: Vec<Spread>,
    memory: Memory,
    /// What was left of the last periods, to add up repeats.
    left: Vec<Left>,
    team: Team,
}

impl Deeper {
    pub fn new() -> Deeper {
        Deeper::with(super::threads())
    }

    pub fn with(threads: usize) -> Deeper {
        Deeper { spreads: Spread::all(), memory: Memory::default(), left: vec![], team: Team { threads: threads.max(1), calm: true } }
    }

}

impl LookAgain for Deeper {
    fn forget(&mut self) {
        (self.memory, self.left) = (Memory::default(), vec![]);
    }

    fn look(&mut self, rest: Rest, way: Way, stop: &(dyn Fn() -> bool + Sync), say: &mut dyn FnMut(Vec<Late>)) -> bool {
        let Rest { looked: Looked { mut spectrum, mut found, mut taken, seconds }, ask, tools, .. } = rest;
        let (most, exact, line_ups) = way.effort();
        // Sound from another time has nothing to do with what was heard before, and is not to be remembered.
        let kept = ask.when.is_none().then(|| std::mem::take(&mut self.memory));
        self.memory.begin::<Ft8>(&ask);
        found.iter().for_each(|f| _ = self.memory.learn(f));
        // These wait for the end, because a call sign in them may become known.
        let mut unnamed: Vec<Found> = vec![];
        let mut have: BTreeSet<Word> = found.iter().map(|f| f.word).collect();
        let mut hopeless: Vec<Hopeless> = vec![];
        let mut learned: Vec<u32> = vec![];
        let mut changed = Changed(vec![]);
        let period = ask.when.map(|w| w.div_euclid(Ft8::MODE.period_ms()));
        self.left.retain(|l| period.is_some_and(|p| (1..=2 * EARLIER).contains(&(p - l.period))));
        for _ in 0..ROUNDS {
            let mut places = tools.finder.places(&tools.transforms.sound(&spectrum), ask.from_hz, ask.to_hz, most);
            hopeless.retain(|h| changed.at::<Ft8>(h.place.hz) < HAS_CHANGED && !learned.iter().any(|call| h.could_be(*call)));
            learned.clear();
            places.retain(|p| !hopeless.iter().any(|h| h.place.hz == p.hz && h.place.start == p.start));
            let mut new = vec![];
            let (memory, spreads) = (&self.memory, &self.spreads);
            let read = |p: &Place| {
                let ordinary = tools.read(&spectrum, p, memory, ask.special, SURE_ENOUGH);
                Some(ordinary.or_else(|h| tools.read_deep(&spectrum, p, memory, ask.special, spreads, (exact, line_ups)).ok_or(h)))
            };
            for r in self.team.all(&places, stop, read) {
                match r {
                    Ok(f) => new.push(f),
                    Err(h) => hopeless.push(h),
                }
            }
            new.retain(|f| !have.contains(&f.word));
            if new.is_empty() {
                new = self.team.all(&memory.expected(found.iter()), stop, |e| tools.recall(&spectrum, e, memory));
            }
            if new.is_empty() && !self.left.is_empty() && !stop() {
                let picture = tools.level_picture(&spectrum);
                let now = Left { period: period.unwrap_or(0), spectrum: std::mem::take(&mut spectrum), picture };
                new = tools.repeats(&now, &self.left, (ask.from_hz, ask.to_hz), memory, spreads, way, self.team, stop);
                spectrum = now.spectrum;
                new.retain(|f| !have.contains(&f.word));
            }
            new.sort_by(|a, b| b.quality.total_cmp(&a.quality));
            let before = (found.len(), spectrum.clone());
            for mut f in new {
                if have.insert(f.word) {
                    learned.extend(self.memory.learn(&f));
                    let received = tools.transforms.received(&spectrum, &f.tones, &mut f.place, true);
                    received.take_out::<Ft8>(&mut spectrum);
                    taken.push(received);
                    found.push(f);
                }
            }
            if found.len() > before.0 {
                let ready = stop();
                if !ready {
                    tools.take_out_again(&mut spectrum, &mut found, &mut taken);
                }
                let mut new = found[before.0..].to_vec();
                tools.measure(&mut spectrum.clone(), &mut new, &taken[before.0..], seconds);
                let (later, now): (Vec<Found>, _) = new.into_iter().partition(|f| f.text.contains("<...>"));
                unnamed.extend(later);
                give(&now, say);
                if ready {
                    break;
                }
            } else {
                break;
            }
            changed = Changed::between::<Ft8>(&before.1, &spectrum);
        }
        if let Some(period) = period {
            let picture = tools.level_picture(&spectrum);
            self.left.push(Left { period, spectrum: spectrum.clone(), picture });
        }
        self.memory.name(&mut unnamed);
        give(&unnamed, say);
        self.memory.name(&mut found);
        self.memory.remember(&found);
        if let Some(memory) = kept {
            self.memory = memory;
        }
        !stop()
    }
}

/// Hands over what can be shown.
fn give(found: &[Found], say: &mut dyn FnMut(Vec<Late>)) {
    let mut out: Vec<Late> = found.iter().filter(|f| f.helps()).map(|f| Late { decode: f.decode::<Ft8>(), sure: f.quality }).collect();
    // Of a sum of periods, this one alone can be too weak to measure.
    out.iter_mut().for_each(|l| l.decode.snr = l.decode.snr.max(WEAKEST));
    out.sort_by(|a, b| a.decode.hz.total_cmp(&b.decode.hz));
    if !out.is_empty() {
        say(out);
    }
}

impl Default for Deeper {
    fn default() -> Self {
        Self::new()
    }
}

/// A look that takes longer than this comes too late for much use.
const LONG: Duration = Duration::from_secs(8);
/// The full way is only tried when it probably takes less than this.
const FITS: Duration = Duration::from_secs(5);
/// So much longer the full way takes. Measured: a little over two times.
const LONGER: u32 = 3;
/// After the full way was too much, the light way is used for so many periods: five minutes.
const LIGHT_FOR: u32 = 20;

/// Finds out by itself which way fits this PC, from how long it took.
#[derive(Debug, Default)]
pub struct Choice {
    full: bool,
    light_for: u32,
}

impl Choice {
    pub fn way(&self) -> Way {
        if self.full { Way::Full } else { Way::Light }
    }

    /// A look took so long, and came to the end or not.
    pub fn took(&mut self, time: Duration, whole: bool) {
        if self.full {
            if !whole || time > LONG {
                (self.full, self.light_for) = (false, LIGHT_FOR);
            }
        } else {
            self.light_for = self.light_for.saturating_sub(1);
            self.full = whole && self.light_for == 0 && time * LONGER < FITS;
        }
    }
}

impl Tools<Ft8> {
    /// Tries to read a message at this place by following its phase.
    fn read_deep(&self, spectrum: &[Complex32], place: &Place, memory: &Memory, in_contest: bool, spreads: &[Spread], (exact, line_ups): (usize, usize)) -> Option<Found> {
        let cut = self.transforms.cut(spectrum, place.hz, false);
        for (start, off) in self.finder.exactly(&cut, place.start, exact) {
            let symbols = symbols::<Ft8>(&cut, start, off);
            let Some(noise) = Noise::new::<Ft8>(&symbols).filter(|n| n.right >= Ft8::LEAST_RIGHT) else { continue };
            let sure = Heard::<Ft8>::new(&symbols, &noise, Fading(1000.0, 4)).bits(3, &self.bessel);
            let believe = |word: Word, evidence: f32| {
                let m = texts::read(word.0, &memory.calls)?;
                let quality = evidence - cost(&m, memory, in_contest) - EXTRA;
                (quality >= SURE_ENOUGH).then(|| Found::new::<Ft8>(word, m, quality, Place { start, hz: place.hz + off }))
            };
            let found = deep::read(&Cells::new(&symbols, &noise), spreads, &self.repair, &sure, line_ups, believe);
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_that_fits_the_pc() {
        let ms = Duration::from_millis;
        // This PC, and one that is four times slower: the full way from the second period on.
        for (light, full) in [(230, 480), (920, 1920)] {
            let mut c = Choice::default();
            assert_eq!(c.way(), Way::Light);
            c.took(ms(light), true);
            assert_eq!(c.way(), Way::Full);
            c.took(ms(full), true);
            assert_eq!(c.way(), Way::Full);
        }
        // Too slow for it.
        let mut c = Choice::default();
        (0..50).for_each(|_| c.took(ms(4000), true));
        assert_eq!(c.way(), Way::Light);
        // Something else keeps the PC busy: the light way for a while.
        let mut c = Choice::default();
        c.took(ms(300), true);
        c.took(ms(9000), false);
        for _ in 0..20 {
            assert_eq!(c.way(), Way::Light);
            c.took(ms(300), true);
        }
        assert_eq!(c.way(), Way::Full);
    }
}
