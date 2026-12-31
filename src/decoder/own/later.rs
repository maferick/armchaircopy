//! A second look at a period, when the ordinary messages are on the screen already. It takes seconds instead of a part of
//! one, so it runs beside everything else, and stops when it has to.
//!
//! It has a memory of its own. So the ordinary messages are the same with it and without it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use rustfft::num_complex::Complex32;

use super::deep::{self, Cells, LINE_UPS, Look, Spread};
use super::listen::{Fading, Heard, Noise};
use super::memory::Memory;
use super::choose::{choose, dearer};
use super::exists::doubt_when_deep;
use super::repair::Word;
use super::repeat::{self, Left};
use super::shape::{Ft8, Shape};
use super::signal::{Place, Received, symbols};
use super::{Changed, Finder, Found, HAS_CHANGED, Looked, SURE_ENOUGH_FROM_LIST, Team, Tools, cost, texts};
use crate::decoder::{Ask, Decode, LookAgain};

/// What it takes to believe a message here: more than in the ordinary look, because so many places are tried.
pub const SURE_ENOUGH: f32 = 10.0;
/// What a message costs extra for being read this way.
pub const EXTRA: f32 = 2.0;
/// What some kinds of messages cost more, see [`seldom`]: a CQ with a word behind it that nobody uses, or one that is used,
/// a locator of a station that did not send one before, or sent another one, and a call sign that is spelled in full.
const STRANGE_WORD: f32 = 13.0;
const USUAL_WORD: f32 = 3.0;
const NEW_LOCATOR: f32 = 4.0;
const OTHER_LOCATOR: f32 = 14.0;
const IN_FULL: f32 = 8.0;
const USUAL: [&str; 24] = [
    "DX", "NA", "SA", "EU", "AS", "AF", "OC", "JA", "TEST", "POTA", "SOTA", "WWFF", "IOTA", "QRP", "YOTA", "ASIA", "USA", "WW", "RU", "UK", "FD", "UP", "BOTA", "LOTA",
];
/// What it costs that only the deeper error correction gives a message.
const FAR_FETCHED: f32 = 7.0;
/// When periods are added up, this one alone has to say so much for what comes after the call signs. Otherwise an old
/// message would come out again as if it were sent now.
const SAID_NOW: f32 = 4.0;
/// Places to try in the band, and in each sum of periods.
const PLACES: usize = 1200;
const PLACES_TOGETHER: usize = 400;
/// Exact places to try for each of them: at first, and in the end where nothing was read.
const EXACT: usize = 2;
const MORE_EXACT: usize = 6;
/// A signal is taken out again when another one was read this near, in Hz.
const NEXT_TO: f32 = 56.0;
/// So many messages from the lists of a place are weighed with the phase and all.
const FROM_LIST: usize = 5;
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
        Deeper { memory: Memory::default(), left: vec![], team: Team { threads: threads.max(1), calm: true } }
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
        let Rest { looked: Looked { mut spectrum, mut found, mut taken, heard }, ask, tools, .. } = rest;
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
        let (team, spreads) = (self.team, &tools.spreads);

        // Always the first of these steps that has something to do. What it finds is taken out of the sound at once, and then it
        // begins again with the places that changed. So the likeliest messages come first, whenever it has to stop.
        let mut spots: Vec<Spot> = vec![];
        // The places that were tried, and those of which all exact places were tried too. The same in the sums of periods.
        let mut tried: BTreeMap<(i32, u32), (Place, bool)> = BTreeMap::new();
        let mut tried_together: BTreeSet<(bool, usize, i64, (i32, u32))> = BTreeSet::new();
        let mut before = vec![Complex32::default(); spectrum.len()];
        let (mut new_sound, mut together, mut recalled) = (true, !self.left.is_empty(), 0);
        let mut picture: Vec<f32> = vec![];
        while !stop() {
            let next = spots.iter().map(|s| s.step).min().unwrap_or(STEPS + 1);
            let step = next.min(STEPS);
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
                    tried_together.retain(|(_, _, _, (_, hz))| !is_new(f32::from_bits(*hz)));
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
                let places = tools.repeat_places(&picture, &self.left, period, band, PLACES_TOGETHER, team);
                // First as if everything was sent again, then as if only the call signs were.
                let mut jobs: Vec<(Vec<&Left>, Place, bool)> = [false, true].iter().flat_map(|w| places.iter().map(|(s, p)| (s.clone(), *p, *w))).collect();
                jobs.retain(|(set, p, calls)| tried_together.insert((*calls, set.len(), period - set[0].period, key(p))));
                let look = |(set, p, calls): &(Vec<&Left>, Place, bool)| {
                    let spectra: Vec<&[Complex32]> = std::iter::once(&spectrum[..]).chain(set.iter().map(|l| &l.spectrum[..])).collect();
                    begin(tools.first_look_together(&spectra, p, spreads, *calls))
                };
                add(in_turn(team, &jobs, stop, |j| j.1, look), &mut spots);
            } else if next <= STEPS {
                let next: Vec<usize> = (0..spots.len()).filter(|i| spots[*i].step == next).collect();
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
            tools.measure(&mut spectrum.clone(), &mut new, &taken[had..], &heard);
            let (later, now): (Vec<Found>, _) = new.into_iter().partition(|f| f.text.contains("<...>"));
            unnamed.extend(later);
            give(&now, say);
        }
        if let Some(period) = period {
            // What the list gave stays in there, so that the same message from the same station can be added to it.
            let back: Vec<&Received> = found.iter().zip(&taken).filter(|(f, _)| f.from_list).map(|(_, r)| r).collect();
            back.iter().for_each(|r| r.put_back::<Ft8>(&mut spectrum));
            let picture = if new_sound || !back.is_empty() { tools.level_picture(&spectrum) } else { picture };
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

/// What a message costs more than [`cost`] says, for the kinds that come out of noise more often than they are sent.
pub fn seldom(word: &Word, m: &texts::Message, memory: &Memory) -> f32 {
    if m.from == 0 {
        return if m.odd || m.special { 0.0 } else { IN_FULL };
    }
    let words: Vec<&str> = m.text.split(' ').collect();
    let after_cq = match (texts::CQ + 1..texts::FIRST_SHORT).contains(&m.to) {
        true if USUAL.contains(&words[1]) => USUAL_WORD,
        true => STRANGE_WORD,
        false => 0.0,
    };
    let says = texts::get(word.0, 59, 15);
    let is_locator = says < texts::LOCATORS && says != texts::RR73_AS_LOCATOR;
    let moved = match memory.locators.get(&m.from) {
        _ if !is_locator => 0.0,
        None => NEW_LOCATOR,
        Some(before) if *before == says => 0.0,
        Some(_) => OTHER_LOCATOR,
    };
    after_cq + moved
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
    /// What is next: the quick error correction, back and forth, the thorough one, the ordinary way. And when there is nothing
    /// else left to do anywhere, the lists.
    step: usize,
    /// What the list of the ordinary way gave.
    waiting: Option<Found>,
    /// In several periods at once.
    together: bool,
}

const STEPS: usize = 4;

impl Spot {
    pub fn new(rough: Place, together: bool) -> Spot {
        Spot { rough, exact: vec![], looks: vec![], step: 0, waiting: None, together }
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
        let Spot { rough, exact, looks, step, waiting, together } = spot;
        *step += 1;
        let believe = |at: usize, look: &Look, word: Word, far_fetched: bool| {
            let evidence = look.evidence(spreads, &word);
            if *together && (!repeat::in_all(&evidence) || look.evidence_of_rest(spreads, &word) < SAID_NOW) {
                return None;
            }
            let m = texts::read(word.0, &memory.calls)?;
            let evidence = if *together { look.evidence_together(spreads, &word) } else { evidence.iter().sum() };
            let costs = cost(&m, memory, in_contest && !*together) + doubt_when_deep(&m, memory) + seldom(&word, &m, memory) + EXTRA;
            let quality = evidence - costs - if far_fetched { FAR_FETCHED } else { 0.0 };
            (quality >= SURE_ENOUGH).then(|| Found::new::<Ft8>(word, m, quality, exact[at]))
        };
        match *step {
            1 => looks.iter_mut().take(2).find_map(|(at, look)| look.quick(&self.repair).and_then(|w| believe(*at, look, w, false))),
            2 => looks.iter_mut().find_map(|(at, look)| {
                while !look.over {
                    if look.began() {
                        look.follow_on(spreads);
                    }
                    if let Some(f) = look.quick(&self.repair).and_then(|w| believe(*at, look, w, false)) {
                        return Some(f);
                    }
                }
                None
            }),
            3 => looks.iter_mut().find_map(|(at, look)| {
                while let Some((w, far)) = look.thorough() {
                    if let Some(f) = believe(*at, look, w, far) {
                        return Some(f);
                    }
                }
                None
            }),
            4 if *together => None,
            4 => {
                let less = |f: Found, enough: f32| {
                    let quality = f.quality - doubt_when_deep(&texts::read(f.word.0, &memory.calls)?, memory);
                    (quality >= enough).then_some(Found { quality, ..f })
                };
                match self.read(spectrum, rough, memory, in_contest, SURE_ENOUGH) {
                    Ok(f) => less(f, SURE_ENOUGH),
                    Err(hopeless) => {
                        *waiting = self.stands_out(&hopeless, memory, in_contest).and_then(|f| less(f, SURE_ENOUGH_FROM_LIST));
                        None
                    }
                }
            }
            _ => {
                // Each message with the way to follow the phase that speaks most for it. Roughly at first, and then the best few.
                let mut roughly: Vec<(f32, Word, usize)> = vec![];
                for (i, (_, look)) in looks.iter().enumerate() {
                    roughly.extend(look.list.iter().map(|word| (look.roughly(word), *word, i)));
                }
                roughly.sort_by(|a, b| b.0.total_cmp(&a.0));
                let mut few: Vec<(f32, Word, usize)> = vec![];
                for one in roughly {
                    if few.len() < FROM_LIST && !few.iter().any(|f| f.1 == one.1) {
                        few.push(one);
                    }
                }
                let weigh = |(_, word, i): (f32, Word, usize)| {
                    let look = &looks[i].1;
                    let evidence = look.evidence(spreads, &word);
                    if *together && (!repeat::in_all(&evidence) || look.evidence_of_rest(spreads, &word) < SAID_NOW) {
                        return None;
                    }
                    Some((if *together { look.evidence_together(spreads, &word) } else { evidence.iter().sum() }, (word, i)))
                };
                let all = few.into_iter().filter_map(weigh).collect();
                let price = |(word, _): &(Word, usize)| {
                    let m = texts::read(word.0, &memory.calls)?;
                    Some(cost(&m, memory, in_contest && !*together) + doubt_when_deep(&m, memory) + dearer(word, &m, memory)? + EXTRA)
                };
                let chosen = choose(all, SURE_ENOUGH, price, |(word, i)| looks[*i].1.as_expected(spreads, word));
                let found = chosen.and_then(|((word, i), quality)| Some(Found::new::<Ft8>(word, texts::read(word.0, &memory.calls)?, quality, exact[looks[i].0])));
                found.map(|f| Found { from_list: true, ..f }).or(waiting.take())
            }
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
    fn what_is_seldom_sent_costs_more() {
        let mut memory = Memory::default();
        let call = |c: &str| texts::number_of(c).unwrap();
        let fn42 = (0..texts::LOCATORS).find(|n| texts::locator(*n) == "FN42").unwrap();
        // CQ with up to four letters behind it, as a number.
        let cq = |word: &str| texts::CQ + 1001 + word.bytes().fold(0, |n, b| n * 27 + u32::from(b - b'A') + 1);
        let weigh = |bits: u128, memory: &Memory| {
            let m = texts::read(bits, &memory.calls).unwrap();
            (m.text.clone(), seldom(&(bits, 0), &m, memory))
        };
        let normal = |to: u32, rest: u32, memory: &Memory| weigh(texts::normal(to, call("K1ABC"), 0, rest), memory);
        for (to, rest, text, costs) in [
            (texts::CQ, fn42, "CQ K1ABC FN42", 4.0),
            (texts::CQ, texts::NOTHING, "CQ K1ABC", 0.0),
            (cq("DX"), fn42, "CQ DX K1ABC FN42", 7.0),
            (cq("POTA"), texts::NOTHING, "CQ POTA K1ABC", 3.0),
            (cq("QZVX"), fn42, "CQ QZVX K1ABC FN42", 17.0),
            (call("PA0BWL"), fn42, "PA0BWL K1ABC FN42", 4.0),
            (call("PA0BWL"), texts::RR73, "PA0BWL K1ABC RR73", 0.0),
            (call("PA0BWL"), texts::RR73_AS_LOCATOR, "PA0BWL K1ABC RR73", 0.0),
            (call("PA0BWL"), texts::REPORT - 12, "PA0BWL K1ABC -12", 0.0),
        ] {
            assert_eq!(normal(to, rest, &memory), (text.into(), costs));
        }
        // A call sign in full letters.
        let full = texts::Message { text: "CQ PJ4/K1ABC".into(), to: 0, from: 0, odd: false, special: false, whole: vec![] };
        assert_eq!(seldom(&(0, 0), &full, &memory), 8.0);
        assert_eq!(seldom(&(0, 0), &texts::Message { odd: true, ..full }, &memory), 0.0, "that costs a lot already");
        memory.locators.insert(call("K1ABC"), fn42);
        assert_eq!(normal(texts::CQ, fn42, &memory).1, 0.0, "it was heard there before");
        assert_eq!(normal(texts::CQ, fn42 + 1, &memory).1, 14.0, "it was heard somewhere else before");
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
