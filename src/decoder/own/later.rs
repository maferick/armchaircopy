//! A second look at a period, when the ordinary messages are on the screen already. It takes seconds instead of a part of
//! one, so it runs beside everything else, and stops when it has to.
//!
//! It has a memory of its own. So the ordinary messages are the same with it and without it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, Look, Spread};
use super::listen::{Fading, Heard, Noise};
use super::memory::Memory;
use super::repair::Word;
use super::repeat::{self, Left};
use super::shape::{Ft8, Shape};
use super::signal::{Place, symbols};
use super::{Changed, Found, HAS_CHANGED, Looked, Team, Tools, cost, texts};
use crate::decoder::{Ask, Decode, LookAgain};

/// What it takes to believe a message here: more than in the ordinary look, because so many places are tried.
pub const SURE_ENOUGH: f32 = 10.0;
/// What a message costs extra for being read this way.
pub const EXTRA: f32 = 2.0;
/// Exact places to try in the end, for every place where nothing was read.
const EXACT: usize = 6;
/// A signal is taken out again when another one was read this near, in Hz.
const NEXT_TO: f32 = 56.0;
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
        let period = ask.when.map(|w| w.div_euclid(Ft8::MODE.period_ms()));
        self.left.retain(|l| period.is_some_and(|p| (1..=2 * EARLIER).contains(&(p - l.period))));
        let band = (ask.from_hz, ask.to_hz);
        let (team, spreads) = (self.team, &self.spreads);

        // Always the first of these steps that has something to do. What it finds is taken out of the sound at once, and then it
        // begins again with the places that changed. So the likeliest messages come first, whenever it has to stop.
        let mut spots: Vec<Mutex<Spot>> = vec![];
        // The places that were tried, and those of which all exact places were tried too. The same in the sums of periods.
        let mut tried: BTreeMap<(i32, u32), (Place, bool)> = BTreeMap::new();
        let mut tried_together: BTreeSet<(usize, i64, (i32, u32))> = BTreeSet::new();
        let mut before = vec![Complex32::default(); spectrum.len()];
        let (mut new_sound, mut together, mut recalled) = (true, !self.left.is_empty(), 0);
        let mut picture: Vec<f32> = vec![];
        while !stop() {
            let step = spots.iter().map(|s| s.lock().unwrap().step).min().unwrap_or(STEPS);
            let memory = &self.memory;
            // What was read in this step. Its neighbours are only worth a look when it is out of the sound.
            let read: Mutex<Vec<Place>> = Mutex::new(vec![]);
            let is_read = |p: &Place| read.lock().unwrap().iter().any(|r| (r.hz - p.hz).abs() < 4.0 && (r.start - p.start).abs() < 20);
            let keep = |f: Found| {
                (!have.contains(&f.word)).then(|| {
                    read.lock().unwrap().push(f.place);
                    f
                })
            };
            let go_on = |s: &mut Spot| tools.go_on(&spectrum, s, memory, ask.special, spreads).and_then(keep);
            let mut new: Vec<Found> = vec![];
            let mut add = |results: Vec<(Spot, Option<Found>)>, spots: &mut Vec<Mutex<Spot>>| {
                for (spot, f) in results {
                    match f {
                        Some(f) => new.push(f),
                        None => spots.push(Mutex::new(spot)),
                    }
                }
                // The clearest first.
                spots.sort_by(|a, b| b.lock().unwrap().signal().total_cmp(&a.lock().unwrap().signal()));
            };
            let more_exact = step == STEPS && !together && exact < EXACT && tried.values().any(|t| !t.1);
            if new_sound || more_exact {
                let (places, exacts) = if new_sound {
                    new_sound = false;
                    let changed = Changed::between::<Ft8>(&before, &spectrum);
                    before.copy_from_slice(&spectrum);
                    let is_new = |hz: f32| changed.at::<Ft8>(hz) >= HAS_CHANGED;
                    tried.retain(|_, (p, _)| !is_new(p.hz));
                    tried_together.retain(|(_, _, (_, hz))| !is_new(f32::from_bits(*hz)));
                    spots.retain(|s| !is_new(s.lock().unwrap().rough.hz));
                    together = !self.left.is_empty();
                    picture = tools.level_picture(&spectrum);
                    let mut places = tools.finder.places_in(&picture, band.0, band.1, most);
                    places.retain(|p| !tried.contains_key(&key(p)));
                    tried.extend(places.iter().map(|p| (key(p), (*p, false))));
                    (places, 0..exact)
                } else {
                    let rest = tried.values().filter(|t| !t.1).map(|t| t.0).collect();
                    tried.values_mut().for_each(|t| t.1 = true);
                    (rest, exact..EXACT)
                };
                let look = |p: &Place| {
                    if is_read(p) {
                        return None;
                    }
                    let mut spot = tools.first_look(&spectrum, p, exacts.clone(), line_ups, spreads)?;
                    let found = go_on(&mut spot);
                    Some((spot, found))
                };
                add(team.all(&places, stop, look), &mut spots);
            } else if (recalled == 0 && step >= 2) || (recalled == 1 && step == STEPS && !together) {
                recalled += 1;
                new = team.all(&memory.expected(found.iter()), stop, |e| tools.recall(&spectrum, e, memory).and_then(keep));
            } else if together && step >= 3 {
                together = false;
                let period = period.unwrap_or(0);
                let mut jobs = tools.repeat_places(&picture, &self.left, period, band, way.repeat_places(), team);
                jobs.retain(|(set, p)| tried_together.insert((set.len(), period - set[0].period, key(p))));
                let look = |(set, p): &(Vec<&Left>, Place)| {
                    if is_read(p) {
                        return None;
                    }
                    let spectra: Vec<&[Complex32]> = std::iter::once(&spectrum[..]).chain(set.iter().map(|l| &l.spectrum[..])).collect();
                    let mut spot = tools.first_look_together(&spectra, p, spreads)?;
                    let found = go_on(&mut spot);
                    Some((spot, found))
                };
                add(team.all(&jobs, stop, look), &mut spots);
            } else if step < STEPS {
                let next: Vec<&Mutex<Spot>> = spots.iter().filter(|s| s.lock().unwrap().step == step).collect();
                new = team.all(&next, stop, |s| {
                    let mut s = s.lock().unwrap();
                    if is_read(&s.exact[0]) { None } else { go_on(&mut s) }
                });
            } else {
                break;
            }
            new.sort_by(|a, b| b.quality.total_cmp(&a.quality));
            let had = found.len();
            for mut f in new {
                if have.insert(f.word) {
                    self.memory.learn(&f);
                    let received = tools.transforms.received(&spectrum, &f.tones, &mut f.place, true);
                    received.take_out::<Ft8>(&mut spectrum);
                    taken.push(received);
                    found.push(f);
                }
            }
            if found.len() == had {
                continue;
            }
            new_sound = true;
            let fresh: Vec<f32> = found[had..].iter().map(|f| f.place.hz).collect();
            for (f, r) in found.iter_mut().zip(&mut taken).filter(|(f, _)| fresh.iter().any(|hz| (hz - f.place.hz).abs() < NEXT_TO)) {
                tools.take_out_again(&mut spectrum, std::slice::from_mut(f), std::slice::from_mut(r));
            }
            let mut new = found[had..].to_vec();
            tools.measure(&mut spectrum.clone(), &mut new, &taken[had..], seconds);
            let (later, now): (Vec<Found>, _) = new.into_iter().partition(|f| f.text.contains("<...>"));
            unnamed.extend(later);
            give(&now, say);
        }
        if let Some(period) = period {
            let picture = if new_sound { tools.level_picture(&spectrum) } else { picture };
            self.left.push(Left { period, spectrum, picture });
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

/// To find a place again.
fn key(p: &Place) -> (i32, u32) {
    (p.start, p.hz.to_bits())
}

/// A place with a signal that could not be read yet.
pub struct Spot {
    rough: Place,
    exact: Vec<Place>,
    /// The clearest first, each with which exact place it is of.
    looks: Vec<(usize, Look)>,
    /// What is next: the quick error correction, back and forth, the thorough one, the ordinary way.
    step: usize,
    /// In several periods at once.
    together: bool,
}

const STEPS: usize = 4;

impl Spot {
    pub fn new(rough: Place, together: bool) -> Spot {
        Spot { rough, exact: vec![], looks: vec![], step: 0, together }
    }

    pub fn add(&mut self, exact: Place, looks: Vec<Look>) {
        self.looks.extend(looks.into_iter().map(|l| (self.exact.len(), l)));
        self.exact.push(exact);
    }

    pub fn with_a_signal(mut self) -> Option<Spot> {
        self.looks.sort_by(|a, b| b.1.signal.total_cmp(&a.1.signal));
        // The exact place that is the clearest is the first.
        let clearest = self.looks.first()?.0;
        self.exact.swap(0, clearest);
        for (at, _) in &mut self.looks {
            *at = if *at == clearest { 0 } else if *at == 0 { clearest } else { *at };
        }
        Some(self)
    }

    fn signal(&self) -> f32 {
        self.looks[0].1.signal
    }
}

impl Tools<Ft8> {
    /// Follows the phase at a place, just enough to see whether there is a signal.
    fn first_look(&self, spectrum: &[Complex32], place: &Place, exact: Range<usize>, line_ups: usize, spreads: &[Spread]) -> Option<Spot> {
        let cut = self.transforms.cut(spectrum, place.hz, false);
        let mut spot = Spot::new(*place, false);
        for (start, off) in self.finder.exactly(&cut, place.start, exact.end).into_iter().skip(exact.start) {
            let symbols = symbols::<Ft8>(&cut, start, off);
            let Some(noise) = Noise::new::<Ft8>(&symbols).filter(|n| n.right >= Ft8::LEAST_RIGHT) else { continue };
            let sure = Heard::<Ft8>::new(&symbols, &noise, Fading(1000.0, 4)).bits(2, &self.bessel);
            let cells = Cells::new(&symbols, &noise);
            let looks = cells.line_up(&deep::likely(Some(&sure)), line_ups).into_iter();
            spot.add(Place { start, hz: place.hz + off }, looks.flat_map(|(hz, seconds)| Look::first(&[cells.turned(hz, seconds)], spreads)).collect());
        }
        spot.with_a_signal()
    }

    /// The next step for a place, each more expensive than the one before.
    fn go_on(&self, spectrum: &[Complex32], spot: &mut Spot, memory: &Memory, in_contest: bool, spreads: &[Spread]) -> Option<Found> {
        let Spot { rough, exact, looks, step, together } = spot;
        *step += 1;
        let believe = |at: usize, look: &Look, word: Word| {
            let evidence = look.evidence(spreads, &word);
            if *together && !repeat::in_all(&evidence) {
                return None;
            }
            let m = texts::read(word.0, &memory.calls)?;
            let quality = evidence.iter().sum::<f32>() - cost(&m, memory, in_contest && !*together) - EXTRA;
            (quality >= SURE_ENOUGH).then(|| Found::new::<Ft8>(word, m, quality, exact[at]))
        };
        match *step {
            1 => looks.iter_mut().take(2).find_map(|(at, look)| look.quick(&self.repair).and_then(|w| believe(*at, look, w))),
            2 => looks.iter_mut().find_map(|(at, look)| {
                while !look.over {
                    if look.began() {
                        look.follow_on(spreads);
                    }
                    if let Some(f) = look.quick(&self.repair).and_then(|w| believe(*at, look, w)) {
                        return Some(f);
                    }
                }
                None
            }),
            3 => looks.iter_mut().find_map(|(at, look)| look.thorough().find_map(|w| believe(*at, look, w))),
            _ if *together => None,
            _ => self.read(spectrum, rough, memory, in_contest, SURE_ENOUGH).ok(),
        }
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
