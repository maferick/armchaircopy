//! A second look at a period, when the ordinary messages are on the screen already. It takes seconds instead of a part of
//! one, so it runs beside everything else, and stops when it has to.
//!
//! It has a memory of its own. So the ordinary messages are the same with it and without it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, Look, Spread};
use super::listen::{Fading, Heard, Noise};
use super::memory::Memory;
use super::exists::doubt_when_deep;
use super::repair::Word;
use super::repeat::{self, Left};
use super::shape::{Ft8, Shape};
use super::signal::{Place, symbols};
use super::{Changed, Finder, Found, HAS_CHANGED, Looked, Team, Tools, cost, texts};
use crate::decoder::{Ask, Decode, LookAgain};

/// What it takes to believe a message here: more than in the ordinary look, because so many places are tried.
pub const SURE_ENOUGH: f32 = 10.0;
/// What a message costs extra for being read this way.
pub const EXTRA: f32 = 2.0;
/// Places to try in the band, and in each sum of periods.
const PLACES: usize = 1200;
const PLACES_TOGETHER: usize = 400;
/// Exact places to try for each of them: at first, and in the end where nothing was read.
const EXACT: usize = 2;
const MORE_EXACT: usize = 6;
/// Ways to line up the phase at each exact place.
const LINE_UPS: usize = 3;
/// A signal is taken out again when another one was read this near, in Hz.
const NEXT_TO: f32 = 56.0;
/// Nothing can be read that is weaker than this, in dB, also not from three periods together.
const WEAKEST: f32 = -28.0;
/// Repeats from so many turns of the same station ago.
pub const EARLIER: i64 = 2;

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

/// An answer of [`in_turn`], and where it read a message.
trait Read {
    fn place(&self) -> Option<Place>;
}

impl<S> Read for (S, Option<Found>) {
    fn place(&self) -> Option<Place> {
        self.1.as_ref().map(|f| f.place)
    }
}

/// Looks at all these places, with an answer for each that was looked at. A place next to one before it where a message was
/// read is left alone: that is mostly the same station. It comes out as if one thread had done them one after the other, or
/// it would depend on who is first where a station is taken out, and so what can be read under it.
fn in_turn<T: Sync, R: Read + Send>(team: Team, items: &[T], stop: &(dyn Fn() -> bool + Sync), at: impl Fn(&T) -> Place + Sync, look: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next_to = |a: &Place, b: &Place| (a.hz - b.hz).abs() < 4.0 && (a.start - b.start).abs() < 20;
    let read: Mutex<Vec<(usize, Place)>> = Mutex::new(vec![]);
    let numbered: Vec<(usize, &T)> = items.iter().enumerate().collect();
    let all = team.all(&numbered, stop, |(i, item)| {
        let place = at(item);
        if read.lock().unwrap().iter().any(|(r, p)| r < i && next_to(p, &place)) {
            return Some((*i, None));
        }
        let answer = look(item);
        if let Some(p) = answer.place() {
            read.lock().unwrap().push((*i, p));
        }
        Some((*i, Some(answer)))
    });
    let (mut before, mut out): (Vec<Place>, _) = (vec![], vec![]);
    for (i, answer) in all {
        let place = at(&items[i]);
        if before.iter().any(|p| next_to(p, &place)) {
            continue;
        }
        // It was left alone for one that was itself next to another.
        let Some(answer) = answer.or_else(|| (!stop()).then(|| look(&items[i]))) else { continue };
        before.extend(answer.place());
        out.push(answer);
    }
    out
}

impl LookAgain for Deeper {
    fn forget(&mut self) {
        (self.memory, self.left) = (Memory::default(), vec![]);
    }

    fn look(&mut self, rest: Rest, stop: &(dyn Fn() -> bool + Sync), say: &mut dyn FnMut(Vec<Late>)) -> bool {
        let Rest { looked: Looked { mut spectrum, mut found, mut taken, seconds }, ask, tools, .. } = rest;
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
        let mut spots: Vec<Spot> = vec![];
        // The places that were tried, and those of which all exact places were tried too. The same in the sums of periods.
        let mut tried: BTreeMap<(i32, u32), (Place, bool)> = BTreeMap::new();
        let mut tried_together: BTreeSet<(usize, i64, (i32, u32))> = BTreeSet::new();
        let mut before = vec![Complex32::default(); spectrum.len()];
        let (mut new_sound, mut together, mut recalled) = (true, !self.left.is_empty(), 0);
        let mut picture: Vec<f32> = vec![];
        while !stop() {
            let step = spots.iter().map(|s| s.step).min().unwrap_or(STEPS);
            let memory = &self.memory;
            let unread = |f: &Found| !have.contains(&f.word);
            let go_on = |s: &mut Spot| tools.go_on(&spectrum, s, memory, ask.special, spreads).filter(unread);
            let begin = |spot: Option<Spot>| {
                let Some(mut spot) = spot else { return (None, None) };
                let found = go_on(&mut spot);
                (Some(spot), found)
            };
            let mut new: Vec<Found> = vec![];
            let mut add = |results: Vec<(Option<Spot>, Option<Found>)>, spots: &mut Vec<Spot>| {
                for (spot, f) in results {
                    match f {
                        Some(f) => new.push(f),
                        None => spots.extend(spot),
                    }
                }
                // The clearest first.
                spots.sort_by(|a, b| b.signal().total_cmp(&a.signal()));
            };
            let more_exact = step == STEPS && !together && tried.values().any(|t| !t.1);
            if new_sound || more_exact {
                let (places, exacts) = if new_sound {
                    new_sound = false;
                    let changed = Changed::between::<Ft8>(&before, &spectrum);
                    before.copy_from_slice(&spectrum);
                    let is_new = |hz: f32| changed.at::<Ft8>(hz) >= HAS_CHANGED;
                    tried.retain(|_, (p, _)| !is_new(p.hz));
                    tried_together.retain(|(_, _, (_, hz))| !is_new(f32::from_bits(*hz)));
                    spots.retain(|s| !is_new(s.rough.hz));
                    together = !self.left.is_empty();
                    picture = tools.level_picture(&spectrum);
                    let mut places = tools.finder.places_in(&picture, band.0, band.1, PLACES, team);
                    // Where a station was taken out, another one may have been underneath.
                    for p in found.iter().filter(|f| is_new(f.place.hz)).map(|f| Finder::<Ft8>::roughly(&f.place)) {
                        if !places.iter().any(|q| key(q) == key(&p)) {
                            places.push(p);
                        }
                    }
                    places.retain(|p| !tried.contains_key(&key(p)));
                    tried.extend(places.iter().map(|p| (key(p), (*p, false))));
                    (places, 0..EXACT)
                } else {
                    let rest = tried.values().filter(|t| !t.1).map(|t| t.0).collect();
                    tried.values_mut().for_each(|t| t.1 = true);
                    (rest, EXACT..MORE_EXACT)
                };
                let look = |p: &Place| begin(tools.first_look(&spectrum, p, exacts.clone(), spreads));
                add(in_turn(team, &places, stop, |p| *p, look), &mut spots);
            } else if (recalled == 0 && step >= 2) || (recalled == 1 && step == STEPS && !together) {
                recalled += 1;
                new = team.all(&memory.expected(found.iter()), stop, |e| tools.recall(&spectrum, e, memory).filter(unread));
            } else if together && step >= 3 {
                together = false;
                let period = period.unwrap_or(0);
                let mut jobs = tools.repeat_places(&picture, &self.left, period, band, PLACES_TOGETHER, team);
                jobs.retain(|(set, p)| tried_together.insert((set.len(), period - set[0].period, key(p))));
                let look = |(set, p): &(Vec<&Left>, Place)| {
                    let spectra: Vec<&[Complex32]> = std::iter::once(&spectrum[..]).chain(set.iter().map(|l| &l.spectrum[..])).collect();
                    begin(tools.first_look_together(&spectra, p, spreads))
                };
                add(in_turn(team, &jobs, stop, |j| j.1, look), &mut spots);
            } else if step < STEPS {
                let next: Vec<usize> = (0..spots.len()).filter(|i| spots[*i].step == step).collect();
                let look = |i: &usize| {
                    let mut spot = spots[*i].clone();
                    let found = go_on(&mut spot);
                    ((*i, spot), found)
                };
                for ((i, spot), f) in in_turn(team, &next, stop, |i| spots[*i].exact[0], look) {
                    spots[i] = spot;
                    new.extend(f);
                }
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

/// To find a place again.
fn key(p: &Place) -> (i32, u32) {
    (p.start, p.hz.to_bits())
}

/// A place with a signal that could not be read yet.
#[derive(Clone)]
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
    fn first_look(&self, spectrum: &[Complex32], place: &Place, exact: Range<usize>, spreads: &[Spread]) -> Option<Spot> {
        let cut = self.transforms.cut(spectrum, place.hz, false);
        let mut spot = Spot::new(*place, false);
        for (start, off) in self.finder.exactly(&cut, place.start, exact.end).into_iter().skip(exact.start) {
            let symbols = symbols::<Ft8>(&cut, start, off);
            let Some(noise) = Noise::new::<Ft8>(&symbols).filter(|n| n.right >= Ft8::LEAST_RIGHT) else { continue };
            let sure = Heard::<Ft8>::new(&symbols, &noise, Fading(1000.0, 4)).bits(2, &self.bessel);
            let cells = Cells::new(&symbols, &noise);
            let looks = cells.line_up(&deep::likely(Some(&sure)), LINE_UPS).into_iter();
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
            let quality = evidence.iter().sum::<f32>() - cost(&m, memory, in_contest && !*together) - doubt_when_deep(&m, memory) - EXTRA;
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
            _ => self.read(spectrum, rough, memory, in_contest, SURE_ENOUGH).ok().and_then(|f| {
                let quality = f.quality - doubt_when_deep(&texts::read(f.word.0, &memory.calls)?, memory);
                (quality >= SURE_ENOUGH).then_some(Found { quality, ..f })
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    impl Read for (usize, Place) {
        fn place(&self) -> Option<Place> {
            (!self.0.is_multiple_of(7)).then_some(self.1)
        }
    }

    #[test]
    fn it_does_not_matter_who_is_first() {
        // Each place is next to the one after it, and not to the one after that.
        let places: Vec<usize> = (0..60).collect();
        let at = |i: &usize| Place { start: 0, hz: 500.0 + 2.5 * *i as f32 };
        let with = |threads: usize, slow: usize| -> Vec<usize> {
            let look = |i: &usize| {
                std::thread::sleep(Duration::from_micros(if threads > 1 { (i * slow % 11 * 300) as u64 } else { 0 }));
                (*i, at(i))
            };
            in_turn(Team { threads, calm: false }, &places, &|| false, at, look).iter().map(|r| r.0).collect()
        };
        let alone = with(1, 0);
        // At 0 and 7 nothing is read, so the ones after those are looked at as well.
        assert_eq!(alone[..9], [0, 1, 3, 5, 7, 8, 10, 12, 14]);
        for slow in 1..30 {
            assert_eq!(with(8, slow), alone, "{slow}");
        }
        assert!(in_turn(Team { threads: 8, calm: false }, &places, &|| true, at, |i| (*i, at(i))).is_empty());
    }
}
