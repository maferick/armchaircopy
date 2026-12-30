//! The slow modes: WSPR, JT65, JT9 and JT4. A message takes most of a minute, or almost two, and because of that
//! it can be read when it is much weaker than one of FT8.
//!
//! All four are read in the same way: look for the known tones, measure how sure each bit is, repair the message,
//! and weigh the evidence against how unlikely the message is. What was read is taken out of the sound, and then
//! we look again. Written from the published descriptions of the modes; the method is our own.

mod band;
mod blocks;
mod chain;
mod find;
mod listen;
mod memory;
mod shape;

use std::f64::consts::TAU;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{Ask, Decode, Decoder, Depth, RATE, usable};
use crate::mode::Mode;
use crate::time::Ms;
use band::{Band, Place};
use find::Picture;
use listen::{Ear, Heard, Tones};
use memory::{Guess, Memory};
use shape::{OOO, Shape, has_ooo, shape_of};

/// A message counts when the evidence for it is this much more than how unlikely it is, as a natural logarithm.
const SURE_ENOUGH: f32 = 10.0;
/// Known tones as clear as this are never by chance: chance gives about 4.
const SURELY_THERE: f32 = 8.0;

#[derive(Default)]
pub struct Slow {
    memory: Memory,
    patient: bool,
}

struct Found {
    text: String,
    message: u128,
    place: Place,
    snr: f32,
    turned: bool,
    /// How far the tones were smeared out, in the way of listening that read it.
    spread: usize,
}

/// What could not be read, to add up with later periods.
pub struct Unread {
    place: Place,
    heard: Heard,
    clear: f32,
    when: Ms,
    turned: bool,
}

struct Effort {
    rounds: usize,
    places: usize,
    keep: usize,
    tries: usize,
    time: Duration,
}

fn effort(depth: Depth) -> Effort {
    match depth {
        Depth::Fast => Effort { rounds: 1, places: 60, keep: 300, tries: 300, time: Duration::from_millis(1500) },
        Depth::Normal => Effort { rounds: 2, places: 150, keep: 1500, tries: 2000, time: Duration::from_millis(3500) },
        Depth::Deep => Effort { rounds: 3, places: 300, keep: 5000, tries: 15_000, time: Duration::from_millis(6000) },
    }
}

/// One way to listen.
#[derive(Clone, Copy, PartialEq)]
struct Way {
    /// So many symbols are taken together.
    together: usize,
    /// So many steps a tone is smeared out.
    spread: usize,
    /// At the place that is best for the whole message. That is wrong for a signal that is not steady.
    sharp: bool,
}

fn ways(mode: Mode) -> Vec<Way> {
    let together = match mode {
        Mode::Wspr => [1, 3, 5],
        Mode::Jt4(_) => [1, 3, 7],
        _ => [1, 2, 3],
    };
    let steady = [Way { together: 1, spread: 0, sharp: false }].into_iter().chain(together.map(|together| Way { together, spread: 0, sharp: true }));
    let smeared = [1, 2, 4, 8, 16, 32].into_iter().filter(|s| 2 * s <= mode.apart()).map(|spread| Way { together: 1, spread, sharp: false });
    steady.chain(smeared).collect()
}

/// The tones of a text, if the mode can carry it exactly as it is written.
pub fn tones_of(mode: Mode, text: &str) -> Option<Vec<usize>> {
    let shape = shape_of(mode)?;
    match text.strip_suffix(OOO).filter(|_| has_ooo(mode)) {
        Some(text) => Some(shape.turned().tones_of(shape::pack(mode, text)?)),
        None => Some(shape.tones_of(shape::pack(mode, text)?)),
    }
}

impl Slow {
    pub fn new() -> Slow {
        Slow::default()
    }

    /// One that takes all the time it needs, to compare recordings.
    pub fn patient() -> Slow {
        Slow { patient: true, ..Slow::new() }
    }

    #[expect(clippy::too_many_arguments)]
    fn look(&self, sound: &[f32], ask: &Ask, shape: &Shape, e: &Effort, guesses: &[Guess], before: &[&Unread], until: Option<Instant>) -> (Vec<Found>, Vec<Unread>) {
        let band = Band::new(sound, shape);
        let (from, to) = (ask.from_hz as f64, ask.to_hz as f64);
        let picture = Picture::new(&band, shape, from, to);
        let drift = if ask.mode == Mode::Wspr { 3.0 } else { 0.0 };
        let spreads: Vec<usize> = ways(ask.mode).iter().map(|w| w.spread).filter(|s| *s > 0).collect();
        let turned = shape.turned();
        let mut places: Vec<(f32, Place, bool)> = vec![];
        let mut add = |picture: &Picture, most: usize| {
            for (shape, side) in [(shape, false), (&turned, true)].into_iter().take(if has_ooo(ask.mode) { 2 } else { 1 }) {
                let found = picture.places(shape, from, to, late(ask.mode), drift, most);
                places.extend(found.into_iter().map(|(clear, p)| (clear, p, side)));
            }
        };
        add(&picture, e.places);
        for spread in &spreads {
            add(&picture.smeared(*spread), e.places / 4);
        }
        // Where something was in an earlier period, look again.
        places.extend(before.iter().map(|b| (b.clear, b.place, b.turned)));
        // The clearest first, and none twice.
        places.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut once: Vec<(f32, Place, bool)> = vec![];
        for p in places {
            let same = |o: &(f32, Place, bool)| o.2 == p.2 && (o.1.hz - p.1.hz).abs() < 0.6 * shape.step_hz() && (o.1.start - p.1.start).abs() < 0.3 / shape.step_hz();
            if !once.iter().any(same) {
                once.push(p);
            }
        }
        let places = once;
        let next = AtomicUsize::new(0);
        let (found, unread) = (Mutex::new(vec![]), Mutex::new(vec![]));
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get() - 1).clamp(1, 8);
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while until.is_none_or(|u| Instant::now() < u)
                        && let rank = next.fetch_add(1, Relaxed)
                        && let Some((clear, place, side)) = places.get(rank)
                    {
                        // The hard work is for the clearest places. The others are often another part of the same signal.
                        let hard = if rank < e.places / 6 { 1 } else { 10 };
                        let ear = Ear::new(&band, shape, place.hz, picture.noise_at(place.hz));
                        match self.read(&ear, (*clear, *place, *side), ask.mode, if *side { &turned } else { shape }, (e.keep / hard.min(4), e.tries / hard), guesses, before) {
                            Ok(f) => found.lock().unwrap().push(f),
                            Err(u) => unread.lock().unwrap().extend(u),
                        }
                    }
                });
            }
        });
        (found.into_inner().unwrap(), unread.into_inner().unwrap())
    }

    #[allow(clippy::too_many_arguments)]
    fn read(&self, ear: &Ear, (clear, place, side): (f32, Place, bool), mode: Mode, shape: &Shape, (keep, tries): (usize, usize), guesses: &[Guess], before: &[&Unread]) -> Result<Found, Option<Unread>> {
        let read = |heard: &Heard, tones: &Tones, place: &Place, spread: usize| {
            let found = |message: u128, text: String| {
                let strength = tones.strength_of(shape, &shape.tones_of(message), spread).max(0.1);
                Found { text, message, place: *place, snr: 10.0 * (strength * shape.step_hz() as f32 / 2500.0).log10(), turned: side, spread }
            };
            let (message, evidence) = heard.read(shape, keep, tries);
            if let Some(text) = self.memory.text_of(mode, message)
                && evidence > self.memory.cost(mode, message, &text) + SURE_ENOUGH
            {
                return Some(found(message, text));
            }
            // Something that we expect takes less evidence.
            let best = guesses.iter().map(|g| (heard.evidence(&g.sent), g)).max_by(|a, b| a.0.total_cmp(&b.0));
            best.filter(|(evidence, _)| *evidence > (guesses.len() as f32).ln() + SURE_ENOUGH).map(|(_, g)| found(g.message, g.text.clone()))
        };
        let mut left = None;
        let mut at: Option<(Way, Place, Tones)> = None;
        for Way { together, spread, sharp } in ways(mode) {
            if at.as_ref().is_none_or(|a| (a.0.spread, a.0.sharp) != (spread, sharp)) {
                let place = match &at {
                    Some(a) if sharp => ear.sharper(a.1, shape, mode == Mode::Wspr, 3),
                    _ => ear.exactly(place, shape, mode == Mode::Wspr, spread),
                };
                at = Some((Way { together, spread, sharp }, place, ear.tones(&place, shape)));
            }
            let (_, place, tones) = at.as_ref().unwrap();
            let heard = tones.heard(shape, together, spread).0;
            if let Some(f) = read(&heard, tones, place, spread) {
                return Ok(f);
            }
            if left.is_none() && mode != Mode::Wspr {
                let near: Vec<&&Unread> = before.iter().filter(|b| b.turned == side && (b.place.hz - place.hz).abs() < 0.6 * shape.step_hz() * shape.apart as f64 && (b.place.start - place.start).abs() < 0.15).collect();
                if !near.is_empty() {
                    let mut sum = heard.clone();
                    near.iter().for_each(|n| sum.add(&n.heard));
                    if let Some(f) = read(&sum, tones, place, spread) {
                        return Ok(f);
                    }
                }
                left = Some(Unread { place: *place, heard, clear, when: 0, turned: side });
            }
        }
        if clear > SURELY_THERE {
            // An unsteady signal is not at its best where the known tones are.
            let there = ear.exactly(place, shape, mode == Mode::Wspr, 0);
            for (late, up) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (-1, 1), (1, -1), (1, 1), (-2, 0), (2, 0)] {
                let place = Place { start: there.start + late as f64 / 16.0 / shape.step_hz(), hz: there.hz + up as f64 / 8.0 * shape.step_hz(), ..there };
                let tones = ear.tones(&place, shape);
                if let Some(f) = read(&tones.heard(shape, 1, 0).0, &tones, &place, 0) {
                    return Ok(f);
                }
            }
        }
        Err(left)
    }
}

/// How early or late a message may begin, in seconds into the period.
fn late(mode: Mode) -> (f64, f64) {
    match mode {
        Mode::Wspr => (-1.0, 4.0),
        // By the moon it comes 2.7 seconds later.
        Mode::Jt65(_) | Mode::Jt4(_) => (-1.0, 5.5),
        _ => (-1.0, 4.0),
    }
}

/// Takes a message out of the sound, so that others can be heard under it.
fn take_out(sound: &mut [f32], shape: &Shape, f: &Found) {
    let tones = shape.tones_of(f.message);
    let symbol = RATE as f64 / shape.step_hz();
    let first = (f.place.start * RATE as f64).round() as isize;
    let n = (tones.len() as f64 * symbol) as usize;
    let mut phase = 0f64;
    // The message itself, and how loud it was at each moment: averaged over two symbols on both sides.
    let ours: Vec<(f32, f32)> = (0..n)
        .map(|i| {
            let along = i as f64 / n as f64 - 0.5;
            let tone = tones[((i as f64 / symbol) as usize).min(tones.len() - 1)];
            let hz = f.place.hz + f.place.drift * along + (tone * shape.apart) as f64 * shape.step_hz();
            phase = (phase + TAU * hz / RATE as f64) % TAU;
            let (s, c) = phase.sin_cos();
            (c as f32, s as f32)
        })
        .collect();
    let mut sums = Vec::with_capacity(n + 1);
    let mut sum = (0f64, 0f64);
    sums.push(sum);
    for (i, (c, s)) in ours.iter().enumerate() {
        let x = usize::try_from(first + i as isize).ok().and_then(|i| sound.get(i)).copied().unwrap_or(0.0);
        sum = (sum.0 + (x * c) as f64, sum.1 + (x * s) as f64);
        sums.push(sum);
    }
    let half = (2.0 * symbol) as usize;
    for (i, (c, s)) in ours.iter().enumerate() {
        let (a, b) = (i.saturating_sub(half), (i + half).min(n));
        let scale = 2.0 / (b - a) as f64;
        let loud = ((sums[b].0 - sums[a].0) * scale, (sums[b].1 - sums[a].1) * scale);
        if let Some(x) = usize::try_from(first + i as isize).ok().and_then(|i| sound.get_mut(i)) {
            *x -= loud.0 as f32 * c + loud.1 as f32 * s;
        }
    }
}

impl Decoder for Slow {
    fn forget(&mut self) {
        self.memory = Memory::default();
    }

    fn modes(&self) -> &[Mode] {
        &Mode::ALL[2..]
    }

    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode> {
        let (Some(shape), Some((sound, ask))) = (shape_of(ask.mode), usable(sound, ask)) else { return vec![] };
        let (turned, ask) = (shape.turned(), &ask);
        let e = effort(ask.depth);
        let until = (!self.patient).then(|| Instant::now() + e.time);
        let guesses = self.memory.guesses(ask, &shape);
        let before = self.memory.unread(ask);
        let mut sound = sound.into_owned();
        let mut all: Vec<Found> = vec![];
        let mut unread = vec![];
        for round in 0..e.rounds {
            let before: Vec<&Unread> = if round == 0 { before.iter().collect() } else { vec![] };
            let (mut found, left) = self.look(&sound, ask, &shape, &e, &guesses, &before, until);
            // A message can be read from more than one place. Where it is sharpest, it really is.
            found.sort_by(|a, b| a.spread.cmp(&b.spread).then(b.snr.total_cmp(&a.snr)));
            let mut once: Vec<Found> = vec![];
            for f in found {
                if !once.iter().any(|o| o.text == f.text && (o.place.hz - f.place.hz).abs() < ask.mode.tone_hz().max(10.0)) {
                    once.push(f);
                }
            }
            let mut found = once;
            found.sort_by(|a, b| b.snr.total_cmp(&a.snr));
            unread = left;
            let mut news = false;
            let wide = (shape.tones * shape.apart) as f64 * shape.step_hz();
            let from = all.len();
            for f in found {
                // The tones of a loud signal can look like a weak one among them. If this one is real, it is still
                // there when the loud one is out. Only JT65 is so wide that this happens.
                let louder = |a: &Found| (a.place.hz - f.place.hz).abs() < wide && a.snr > f.snr + 3.0;
                if wide > 150.0 && all[from..].iter().any(louder) {
                    news = true;
                    continue;
                }
                let same = all.iter().any(|a| a.text == f.text && (a.place.hz - f.place.hz).abs() < ask.mode.tone_hz().max(10.0));
                if !same {
                    take_out(&mut sound, if f.turned { &turned } else { &shape }, &f);
                    self.memory.learn(ask.mode, &f.text, ask.when);
                    all.push(f);
                    news = true;
                }
            }
            if !news {
                break;
            }
        }
        self.memory.keep(ask, before, unread, all.iter().map(|f| f.place).collect());
        all.sort_by(|a, b| a.place.hz.total_cmp(&b.place.hz));
        let start = ask.mode.starts_ms() as f64 / 1000.0;
        all.into_iter().map(|f| Decode { text: if f.turned { f.text + OOO } else { f.text }, dt: (f.place.start - start) as f32, hz: f.place.hz as f32, snr: f.snr }).collect()
    }
}
