//! Our own decoder. It works in rounds: find places where there could be a message, try to read each of them,
//! take what was read out of the sound, and look again at what was hidden underneath.
//!
//! The method was learned from the papers about FT8 and from reading WSJT-X and ft8_lib. The code is our own, except one
//! small function that says so. Which numbers are the same as in WSJT-X is in `docs/for-builders.md`.

mod choose;
mod deep;
mod exists;
mod find;
mod listen;
mod later;
mod memory;
mod repair;
mod repeat;
mod shape;
mod signal;
mod tables;
mod texts;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use rustfft::num_complex::Complex32;

use super::{Ask, Decode, Decoder, Depth, STARTS_AT, usable};
use crate::mode::Mode;
use crate::packing::{calls_in, number_of};
use find::Finder;
pub use later::{Deeper, Late, Rest};
pub(super) use texts::{bytes_of, pack, read as read_bits};
use listen::{Bessel, Heard, Noise};
use memory::{Earlier, Groups, Memory, both_calls, groups_of, sender};
use choose::{choose, dearer};
use deep::{Spread, WORTH_A_LOOK};
use listen::{Fading, Score};
use repair::{Repair, Sure, Word, search, search_with_check, suppose_first_call};
use shape::{Ft4, Ft8, Shape};
use signal::{Background, Place, Received, Tones, Transforms, heard_when, symbols, tones_of};
use texts::{CQ, Message};

/// Places to try in one round.
const PLACES: usize = 500;
/// More threads than this hardly make it faster.
const MOST_THREADS: usize = 8;
/// Trying again where nothing could be read is of use when this part of the sound there has changed, or when a
/// call sign that was not known before fits this well.
const HAS_CHANGED: f32 = 0.01;
const FITS: f32 = 0.45;
/// A message counts when the evidence for it is this much more than how unlikely it is, as a natural
/// logarithm. With what is known from earlier it takes more, because so many messages are compared.
const SURE_ENOUGH: f32 = 6.0;
const SURE_ENOUGH_FROM_MEMORY: f32 = 10.0;
/// A message from the list of the error correction, chosen in the end where nothing else could be read. For three ways to
/// hear it only the best counts, and that is worth the logarithm of three less.
const SURE_ENOUGH_FROM_LIST: f32 = 14.0;
const BEST_OF_THREE: f32 = 1.1;
/// So much better than the next best guess.
const CLEARLY_BETTER: f32 = 3.0;

/// A message that was read, with everything needed to take it out of the sound.
#[derive(Clone)]
pub struct Found {
    text: String,
    to: u32,
    from: u32,
    special: bool,
    whole: Vec<String>,
    word: Word,
    tones: Tones,
    place: Place,
    snr: f32,
    quality: f32,
    /// Only the list gave it: next time it may be a bit weaker, and then this one can help.
    from_list: bool,
}

/// What does not change while decoding.
struct Tools<S> {
    transforms: Transforms<S>,
    finder: Finder<S>,
    bessel: Bessel,
    repair: Repair,
    /// Only for FT8.
    spreads: Vec<Spread>,
}

/// The decoder for one mode.
struct One<S> {
    tools: Arc<Tools<S>>,
    memory: Memory,
    team: Team,
}

pub struct Own {
    ft8: One<Ft8>,
    ft4: One<Ft4>,
    patient: bool,
    rest: Option<Rest>,
}

/// How far to go: the number of rounds, and how long it may take while an answer is waiting for it.
fn effort(depth: Depth) -> (usize, Duration) {
    match depth {
        Depth::Fast => (1, Duration::from_millis(300)),
        Depth::Normal => (3, Duration::from_millis(500)),
        Depth::Deep => (5, Duration::from_millis(700)),
    }
}

impl Own {
    pub fn new() -> Own {
        let team = Team { threads: threads(), calm: false };
        Own { ft8: One::new(team), ft4: One::new(team), patient: false, rest: None }
    }

    /// One that takes all the time it needs, to compare recordings.
    pub fn patient() -> Own {
        Own { patient: true, ..Own::new() }
    }
}

impl Default for Own {
    fn default() -> Self {
        Self::new()
    }
}

/// Those who do the work.
#[derive(Clone, Copy)]
struct Team {
    threads: usize,
    /// Everything else on the PC goes first.
    calm: bool,
}

impl Team {
    /// Does this for all items, and gives the answers in their order. As soon as `stop` says so it does not start with new ones.
    fn all<T: Sync, R: Send>(self, items: &[T], stop: impl Fn() -> bool + Sync, f: impl Fn(&T) -> Option<R> + Sync) -> Vec<R> {
        let next = AtomicUsize::new(0);
        let out = Mutex::new(vec![]);
        std::thread::scope(|s| {
            for _ in 0..self.threads.min(items.len()) {
                s.spawn(|| {
                    if self.calm {
                        calm_down();
                    }
                    while !stop() {
                        let i = next.fetch_add(1, Relaxed);
                        let Some(item) = items.get(i) else { break };
                        if let Some(r) = f(item) {
                            out.lock().unwrap().push((i, r));
                        }
                    }
                });
            }
        });
        let mut out = out.into_inner().unwrap();
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().map(|(_, r)| r).collect()
    }
}

/// Lets everything else on the PC go before this thread. A new thread does not take this over from the one that made it.
pub fn calm_down() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    // SAFETY: the handle always means the thread that asks.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
}

/// So many threads for the decoder. One is left for the rest of the program.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get() - 1).clamp(1, MOST_THREADS)
}

/// How many bits of information there are in what was heard, if every bit is as sure as it says.
fn information(sure: &Sure) -> f32 {
    let doubt = |p: f32| if p > 1e-6 { -p * p.log2() } else { 0.0 };
    sure.iter().map(|s| 1.0 / (1.0 + s.abs().exp())).map(|p| 1.0 - doubt(p) - doubt(1.0 - p)).sum()
}

/// How well a call sign fits what was heard, bit by bit.
fn fit(heard: &[f32], call: u32) -> f32 {
    heard.iter().enumerate().map(|(b, s)| if call >> (27 - b) & 1 == 1 { *s } else { -s }).sum()
}

/// A place where nothing could be read. Trying again is only of use when something has changed.
struct Hopeless<S> {
    place: Place,
    /// What the two call signs sounded like, in each attempt.
    calls: Vec<[f32; 57]>,
    open: Vec<Open<S>>,
}

/// An attempt that heard something and could not read it: there may be a message in the list.
struct Open<S> {
    place: Place,
    heard: Heard<S>,
    bits: Vec<Sure>,
}

impl<S> Hopeless<S> {
    fn could_be(&self, call: u32) -> bool {
        let fits = |heard: &[f32]| fit(heard, call) > FITS * heard.iter().map(|h| h.abs()).sum::<f32>();
        self.calls.iter().any(|c| fits(&c[..28]) || fits(&c[29..]))
    }
}

/// How much the sound has changed, for each piece of the spectrum as wide as a tone.
struct Changed(Vec<(f32, f32)>);

impl Changed {
    fn between<S: Shape>(before: &[Complex32], now: &[Complex32]) -> Changed {
        let piece = |(a, b): (&[Complex32], &[Complex32])| {
            (a.iter().zip(b).map(|(a, b)| (a - b).norm_sqr()).sum(), b.iter().map(|b| b.norm_sqr()).sum())
        };
        Changed(before.chunks(S::TONE_BINS).zip(now.chunks(S::TONE_BINS)).map(piece).collect())
    }

    /// The part of the sound that has changed for a message with this lowest tone.
    fn at<S: Shape>(&self, hz: f32) -> f32 {
        let first = (hz / S::TONE_HZ) as usize;
        let near = &self.0[first.saturating_sub(1)..(first + S::TONES + 1).min(self.0.len())];
        let (changed, all) = near.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
        changed / all
    }
}

/// How unlikely a message is before anything was heard, as a natural logarithm. Known call signs are likely.
/// In a contest its messages are as likely as normal ones: it only counts whether the call signs are known.
fn cost(m: &Message, memory: &Memory, in_contest: bool) -> f32 {
    if m.from == 0 && m.special && in_contest {
        let call = |c: &str| match texts::number_of(c) {
            Some(n) if memory.is_known(n) => 5.0,
            None if c.starts_with('<') && c != "<...>" => 9.0,
            _ if c.starts_with('<') => 19.0,
            _ => 19.0 + exists::doubt_about(c),
        };
        return 6.0 + calls_in(&m.text).map(call).sum::<f32>();
    }
    if m.from == 0 {
        // Who was heard before does exist.
        let new = m.whole.iter().filter(|_| !m.special).filter(|c| memory.calls.find(number_of(c), 22).is_none());
        return if m.odd { 56.0 } else { 34.0 } + new.map(|c| exists::doubt_about(c)).sum::<f32>();
    }
    let call = |n: u32| match n {
        n if memory.is_known(n) => 5.0,
        n if n < texts::FIRST_SHORT => 2.0,
        _ => 19.0,
    };
    call(m.to) + call(m.from) + 4.0 + if m.odd && !(m.special && in_contest) { 14.0 } else { 0.0 } + exists::doubt(m, memory)
}

impl<S: Shape> Tools<S> {
    /// Tries to read a message at this place.
    fn read(&self, spectrum: &[Complex32], place: &Place, memory: &Memory, in_contest: bool, enough: f32) -> Result<Found, Hopeless<S>> {
        let cut = self.transforms.cut(spectrum, place.hz, false);
        let mut hopeless = Hopeless { place: *place, calls: vec![], open: vec![] };
        for (start, off) in self.finder.exactly(&cut, place.start, S::EXACT) {
            let symbols = symbols::<S>(&cut, start, off);
            let Some(noise) = Noise::new::<S>(&symbols).filter(|n| n.right >= S::LEAST_RIGHT) else { continue };
            for fading in S::FADINGS {
                let heard = Heard::new(&symbols, &noise, fading);
                let place = Place { start, hz: place.hz + off };
                let mut bits = vec![];
                if let Some((word, m, quality)) = self.message(&heard, memory, in_contest, enough, &mut hopeless.calls, &mut bits) {
                    return Ok(Found::new::<S>(word, m, quality, place));
                }
                if !bits.is_empty() {
                    hopeless.open.push(Open { place, heard, bits });
                }
            }
        }
        Err(hopeless)
    }

    /// Where nothing else could be read: whether one message from the lists stands out.
    fn stands_out(&self, hopeless: &Hopeless<S>, memory: &Memory, in_contest: bool) -> Option<Found> {
        let one = |open: &Open<S>| {
            let mut words: Vec<Word> = vec![];
            for word in open.bits.iter().flat_map(|sure| search_with_check(sure, WORTH_A_LOOK)) {
                if !words.contains(&word) {
                    words.push(word);
                }
            }
            if words.is_empty() {
                return None;
            }
            let scores = S::TOGETHERS.map(|n| open.heard.scores(n, &self.bessel));
            let says = |g: &Groups| scores.iter().map(|s| Score::all_of(s, g)).fold(f32::MIN, f32::max) - BEST_OF_THREE;
            let all = words.into_iter().map(|w| (w, groups_of::<S>(&w))).map(|w| (says(&w.1), w)).collect();
            let price = |(word, _): &(Word, Groups)| {
                let m = texts::read(word.0, &memory.calls)?;
                Some(cost(&m, memory, in_contest) + dearer(word, &m, memory)?)
            };
            let fits = |(_, g): &(Word, Groups)| scores.iter().map(|s| Score::as_expected(s, g)).fold(f32::MAX, f32::min);
            let ((word, _), quality) = choose(all, SURE_ENOUGH_FROM_LIST, price, fits)?;
            let found = Found::new::<S>(word, texts::read(word.0, &memory.calls)?, quality, open.place);
            Some(Found { from_list: true, ..found })
        };
        hopeless.open.iter().filter_map(one).max_by(|a, b| a.quality.total_cmp(&b.quality))
    }

    /// `seen` and `open` are for what could not be read: what the call signs sounded like, and all the bits.
    fn message(&self, heard: &Heard<S>, memory: &Memory, in_contest: bool, enough: f32, seen: &mut Vec<[f32; 57]>, open: &mut Vec<Sure>) -> Option<(Word, Message, f32)> {
        let believe_from = |word: Word, first: usize, extra: f32| {
            let m = texts::read(word.0, &memory.calls)?;
            let tones = tones_of::<S>(&word);
            let evidence = S::PROOF.iter().map(|n| heard.evidence(&tones, first, *n, &self.bessel)).fold(f32::MIN, f32::max);
            let quality = evidence - cost(&m, memory, in_contest) - extra;
            (quality >= enough).then_some((word, m, quality))
        };
        let believe = |word: Word, extra: f32| believe_from(word, 0, extra);
        let mut heard_as: Vec<(Sure, Sure)> = vec![];
        for n in S::TOGETHERS {
            let sure = heard.bits(n, &self.bessel);
            let (word, first) = self.repair.talk(&sure, 30);
            if let Some(m) = word.and_then(|w| believe(w, 0.0)) {
                return Some(m);
            }
            heard_as.push((sure, first));
            if n == 1 && (heard.right < S::THOROUGH_RIGHT || information(&sure) < S::THOROUGH_INFORMATION) {
                return None;
            }
        }
        for (sure, first) in &heard_as {
            for s in [sure, first] {
                if let Some(m) = search(s, false).and_then(|w| believe(w, 0.0)) {
                    return Some(m);
                }
            }
        }
        // Clear, but it makes no sense: perhaps another message began on the way. Only a normal one is believed.
        if information(&heard_as[0].0) > S::CLEAR {
            for first in S::SWITCHED {
                let mut sure = heard_as[0].0;
                sure[..first * S::BITS].fill(0.0);
                let word = self.repair.talk(&sure, 30).0.or_else(|| search(&sure, false));
                if let Some(m) = word.and_then(|w| believe_from(w, *first, 10.0)).filter(|(_, m, _)| m.from != 0) {
                    return Some(m);
                }
            }
        }
        // Suppose that it starts with CQ or with a call sign that was heard before.
        let calls: [f32; 57] = std::array::from_fn(|b| heard_as[2].0[b].clamp(-4.0, 4.0));
        seen.push(calls);
        open.extend(heard_as.iter().flat_map(|(sure, first)| [*sure, *first]));
        let fits = |call: u32| fit(&calls[..28], call);
        let mut calls: Vec<(f32, u32)> = memory.known().map(|c| (fits(c), c)).chain([(fits(CQ) + 6.0, CQ)]).collect();
        calls.sort_by(|a, b| b.0.total_cmp(&a.0));
        if heard.right < S::SUPPOSE_RIGHT {
            return None;
        }
        for (_, call) in calls.into_iter().take(3) {
            for (sure, _) in [&heard_as[0], &heard_as[2]] {
                if let Some(m) = search(&suppose_first_call(sure, call), true).and_then(|w| believe(w, 1.0)) {
                    return Some(m);
                }
            }
        }
        None
    }

    /// Compares everything that a station from earlier may say now with what is heard at its place.
    fn recall(&self, spectrum: &[Complex32], e: &Earlier, memory: &Memory) -> Option<Found> {
        let guesses = memory.guesses::<S>(e);
        let mut best = vec![f32::MIN; guesses.len()];
        let mut top: Option<(f32, usize, (i32, f32), Fading)> = None;
        let cut = self.transforms.cut(spectrum, e.place.hz, false);
        for (start, off) in self.finder.exactly(&cut, e.place.start, 3).into_iter().filter(|(_, off)| off.abs() <= 0.512 * S::TONE_HZ) {
            let symbols = symbols::<S>(&cut, start, off);
            let noise = Noise::new::<S>(&symbols)?;
            for fading in &S::FADINGS[..2] {
                let heard = Heard::<S>::new(&symbols, &noise, *fading);
                for n in S::TOGETHERS {
                    let scores = heard.scores(n, &self.bessel);
                    guesses.each(&scores, |i, score| {
                        best[i] = best[i].max(score);
                        if top.as_ref().is_none_or(|t| score > t.0) {
                            top = Some((score, i, (start, off), *fading));
                        }
                    });
                }
            }
        }
        let (quality, i, (start, off), fading) = top?;
        let second = best.iter().enumerate().filter(|(j, _)| *j != i).fold(f32::MIN, |m, (_, b)| m.max(*b));
        if quality < SURE_ENOUGH_FROM_MEMORY || quality - second < CLEARLY_BETTER {
            return None;
        }
        let word = guesses.word(i);
        let m = texts::read(word.0, &memory.calls)?;
        let symbols = symbols::<S>(&cut, start, off);
        let (rest, after_calls) = self.besides_the_sender(&symbols, fading, &word)?;
        let (to, says) = guesses.costs(i);
        // What comes after both call signs has to be heard too, or an old message comes out again as if it was sent now.
        let enough = if memory.is_me(m.to) { S::TO_ME } else { S::BESIDES_THE_SENDER };
        if rest - to - says < enough || after_calls < says {
            return None;
        }
        Some(Found::new::<S>(word, m, quality, Place { start, hz: e.place.hz + off }))
    }

    /// How much speaks for a message without its sender, and how much for what comes after both call signs. It is heard in
    /// every way that there is, and the best counts.
    fn besides_the_sender(&self, symbols: &signal::Symbols, fading: Fading, word: &Word) -> Option<(f32, f32)> {
        let noise = Noise::new::<S>(symbols)?;
        let heard = Heard::<S>::new(symbols, &noise, fading);
        let groups = groups_of::<S>(word);
        let scores = S::TOGETHERS.map(|n| heard.scores(n, &self.bessel));
        let beyond = |known: Groups| scores.iter().map(|s| Score::beyond(s, &groups, &known)).fold(f32::MIN, f32::max);
        let (rest, after_calls) = (beyond(sender::<S>()), beyond(both_calls::<S>()));
        if self.spreads.is_empty() {
            return Some((rest, after_calls));
        }
        let with_phase = deep::beyond_the_sender(symbols, &noise, &self.spreads, &tones_of::<S>(word));
        Some((rest.max(with_phase.0), after_calls.max(with_phase.1)))
    }
}

/// A period after everything that could be read was taken out of it.
struct Looked {
    spectrum: Vec<Complex32>,
    found: Vec<Found>,
    taken: Vec<Received>,
    /// When there was sound.
    heard: Vec<bool>,
}

impl<S: Shape> Tools<S> {
    /// Now that the others are gone, each can be taken out more exactly.
    fn take_out_again(&self, spectrum: &mut [Complex32], found: &mut [Found], taken: &mut [Received]) {
        for (f, r) in found.iter_mut().zip(taken) {
            r.put_back::<S>(spectrum);
            *r = self.transforms.received(spectrum, &f.tones, &mut f.place, false);
            r.take_out::<S>(spectrum);
        }
    }

    /// Only noise is left now. Each signal is measured against that, alone.
    fn measure(&self, spectrum: &mut [Complex32], found: &mut [Found], taken: &[Received], heard: &[bool]) {
        let background = Background { picture: self.finder.picture(&self.transforms.sound(spectrum)), heard };
        for (f, r) in found.iter_mut().zip(taken) {
            r.put_back::<S>(spectrum);
            f.snr = self.transforms.strength(spectrum, &f.tones, &f.place, &background);
            r.take_out::<S>(spectrum);
        }
    }
}

impl Found {
    fn decode<S: Shape>(&self) -> Decode {
        Decode { text: self.text.clone(), dt: self.place.start as f32 / S::CUT_RATE - STARTS_AT, hz: self.place.hz, snr: self.snr }
    }

    /// A message without any call sign helps nobody, and is more often wrong.
    fn helps(&self) -> bool {
        !self.text.starts_with("<...> <...>")
    }

    fn new<S: Shape>(word: Word, m: Message, quality: f32, place: Place) -> Found {
        let tones = tones_of::<S>(&word);
        Found { text: m.text, to: m.to, from: m.from, special: m.special, whole: m.whole, word, tones, place, snr: 0.0, quality, from_list: false }
    }
}

impl<S: Shape> One<S> {
    fn new(team: Team) -> One<S> {
        let tools = Tools { transforms: Transforms::new(), finder: Finder::new(), bessel: Bessel::new(), repair: Repair::new(), spreads: if S::MODE == Mode::Ft8 { Spread::all() } else { vec![] } };
        One { tools: Arc::new(tools), memory: Memory::default(), team }
    }

    /// Finds everything in the sound of one period. After `until` it only finishes what it is doing.
    fn rounds(&mut self, sound: &[f32], ask: &Ask, until: Option<Instant>) -> Looked {
        let stop = || until.is_some_and(|u| Instant::now() >= u);
        let mut spectrum = self.tools.transforms.spectrum(sound);
        let mut found: Vec<Found> = vec![];
        let mut taken: Vec<Received> = vec![];
        let mut have: BTreeSet<Word> = BTreeSet::new();
        let mut hopeless: Vec<Hopeless<S>> = vec![];
        // What has changed since the places in there were tried: the call signs and the sound.
        let mut learned: Vec<u32> = vec![];
        let mut changed = Changed(vec![]);
        // So many of the found stations had their place looked at once more.
        let mut again = 0;
        let rounds = effort(ask.depth).0;
        for round in 0..rounds {
            let rest;
            let sound = if round == 0 {
                sound
            } else {
                rest = self.tools.transforms.sound(&spectrum);
                &rest
            };
            let mut places = self.tools.finder.places(sound, ask.from_hz, ask.to_hz, PLACES, self.team);
            hopeless.retain(|h| changed.at::<S>(h.place.hz) < HAS_CHANGED && !learned.iter().any(|call| h.could_be(*call)));
            learned.clear();
            places.retain(|p| !hopeless.iter().any(|h| h.place.hz == p.hz && h.place.start == p.start));
            // Where a station was taken out, another one may have been underneath.
            for p in found[again..].iter().map(|f| Finder::<S>::roughly(&f.place)) {
                if p.hz >= ask.from_hz && !places.iter().any(|q| q.hz == p.hz && q.start == p.start) {
                    places.push(p);
                }
            }
            again = found.len();
            let (tools, memory) = (&self.tools, &self.memory);
            let mut new = vec![];
            for r in self.team.all(&places, stop, |p| Some(tools.read(&spectrum, p, memory, ask.special, SURE_ENOUGH))) {
                match r {
                    Ok(f) => new.push(f),
                    Err(h) => hopeless.push(h),
                }
            }
            new.retain(|f| !have.contains(&f.word));
            if new.is_empty() || round + 1 == rounds {
                let expected = memory.expected(found.iter().chain(&new));
                new.extend(self.team.all(&expected, stop, |e| tools.recall(&spectrum, e, memory)));
            }
            // At the very end, so that it takes nothing away from the others: neither time nor sound.
            if new.is_empty() || round + 1 == rounds {
                new.extend(self.team.all(&hopeless, stop, |h| tools.stands_out(h, memory, ask.special)));
                new.retain(|f| !have.contains(&f.word));
            }
            new.sort_by(|a, b| b.quality.total_cmp(&a.quality));
            let before = (found.len(), spectrum.clone());
            for mut f in new {
                if !have.insert(f.word) {
                    continue;
                }
                learned.extend(self.memory.learn(&f));
                let received = self.tools.transforms.received(&spectrum, &f.tones, &mut f.place, true);
                received.take_out::<S>(&mut spectrum);
                taken.push(received);
                found.push(f);
            }
            if found.len() == before.0 || stop() {
                break;
            }
            self.tools.take_out_again(&mut spectrum, &mut found, &mut taken);
            changed = Changed::between::<S>(&before.1, &spectrum);
        }
        let heard = heard_when::<S>(sound);
        self.tools.measure(&mut spectrum, &mut found, &taken, &heard);
        Looked { spectrum, found, taken, heard }
    }

    fn decode(&mut self, sound: &[f32], ask: &Ask, patient: bool) -> (Vec<Decode>, Looked) {
        let start = Instant::now();
        let sound: Vec<f32> = sound.iter().map(|s| s * 32768.0).collect();
        let period = ask.when.map(|w| w.div_euclid(ask.mode.period_ms()));
        // Sound from another time has nothing to do with what was heard before, and is not to be remembered.
        let kept = period.is_none().then(|| std::mem::take(&mut self.memory));
        // Nobody waits for that, nor for a second look at the same period.
        let in_a_hurry = !patient && period.is_some() && period != self.memory.period();
        self.memory.begin::<S>(ask);
        let mut looked = self.rounds(&sound, ask, in_a_hurry.then(|| start + effort(ask.depth).1));
        self.memory.name(&mut looked.found);
        self.memory.remember(&looked.found);
        if let Some(memory) = kept {
            self.memory = memory;
        }
        // The sound of the others was taken out all the same.
        let mut out: Vec<Decode> = looked.found.iter().filter(|f| f.helps()).map(Found::decode::<S>).collect();
        out.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        (out, looked)
    }
}

impl Decoder for Own {
    fn modes(&self) -> &[Mode] {
        &[Mode::Ft8, Mode::Ft4]
    }

    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode> {
        self.rest = None;
        let Some((sound, ask)) = &usable(sound, ask) else { return vec![] };
        if ask.mode == Mode::Ft4 {
            return self.ft4.decode(sound, ask, self.patient).0;
        }
        let (out, looked) = self.ft8.decode(sound, ask, self.patient);
        if ask.deeper {
            self.rest = Some(Rest { sound: sound.to_vec(), heard: out.clone(), ask: ask.clone(), looked, tools: self.ft8.tools.clone() });
        }
        out
    }

    fn rest(&mut self) -> Option<Rest> {
        self.rest.take()
    }
}
