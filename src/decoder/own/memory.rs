//! What was heard before. A station that sent something half a minute ago probably sends again now, at the same
//! frequency, and there are only so many things that it can say. Each of those can be compared with the sound,
//! which works for signals that are too weak to read without knowing anything.

use std::collections::BTreeMap;

use super::listen::Score;
use super::repair::{Word, bit, with_check, word_of};
use super::shape::Shape;
use super::signal::Place;
use super::texts::{BYE, CQ, FIRST_CALL, FIRST_SHORT, LOCATORS, NOTHING, REPORT, RR73, RR73_AS_LOCATOR, RRR, get, normal, number_of, read};
use super::Found;
use crate::decoder::Ask;
use crate::packing::{Calls, calls_in};

/// Where a station was is remembered for this many periods.
const PLACE_PERIODS: i64 = 4;

/// A message as groups of bits, one for each symbol: 58 of three bits or 87 of two.
pub type Groups = [u8; 96];

/// A message heard before: who sent it to whom, and where.
#[derive(Clone, Copy)]
pub struct Earlier {
    period: i64,
    pub place: Place,
    to: u32,
    pub from: u32,
}

#[derive(Default)]
pub struct Memory {
    pub calls: Calls,
    /// The period that is being decoded, or was last.
    period: Option<i64>,
    /// Call signs heard lately, and in which period.
    known: BTreeMap<u32, i64>,
    pub(super) locators: BTreeMap<u32, u32>,
    earlier: Vec<Earlier>,
    /// The call sign of the user.
    me: Option<u32>,
}

/// One of the things that a station may say now, with how unlikely that is as a natural logarithm.
struct Part {
    bits: u128,
    groups: Groups,
    cost: f32,
    /// Only after a call sign, not after CQ.
    to_one: bool,
}

fn part<S: Shape>(bits: u128, cost: f32, to_one: bool) -> Part {
    let bits = with_check(bits);
    Part { bits, groups: groups_of::<S>(&word_of(bits)), cost, to_one }
}

pub fn groups_of<S: Shape>(w: &Word) -> Groups {
    groups_where::<S>(|b| bit(w, b))
}

/// The bits for which this is true, as groups.
fn groups_where<S: Shape>(is: impl Fn(usize) -> bool) -> Groups {
    let group = |g: usize| (0..S::BITS).fold(0, |v, i| v << 1 | u8::from(is(g * S::BITS + i)));
    std::array::from_fn(|g| if g < S::DATA { group(g) } else { 0 })
}

/// The bits that say who sends a message, or both call signs, and that it is a normal one.
pub fn sender<S: Shape>() -> Groups {
    groups_where::<S>(|b| (29..58).contains(&b) || (74..77).contains(&b))
}

pub fn both_calls<S: Shape>() -> Groups {
    groups_where::<S>(|b| b < 58 || (74..77).contains(&b))
}

/// Everything that a station may say now.
pub struct Guesses {
    to: Vec<Part>,
    says: Vec<Part>,
}

impl Guesses {
    /// Calls `each` with every message: its number, and how much speaks for it.
    #[inline(always)]
    pub fn each(&self, scores: &[Score], mut each: impl FnMut(usize, f32)) {
        // Adding messages bit by bit also adds their checks and repair bits. So both halves are turned into patterns
        // once, and those are added.
        let patterns = |parts: &[Part]| -> Vec<u16> { parts.iter().flat_map(|p| scores.iter().map(|s| s.pattern(&p.groups))).collect() };
        let (to_all, says_all) = (patterns(&self.to), patterns(&self.says));
        for (i, (to, a)) in self.to.iter().zip(to_all.chunks(scores.len())).enumerate() {
            for (j, (says, b)) in self.says.iter().zip(says_all.chunks(scores.len())).enumerate() {
                if says.to_one && i == 0 {
                    continue;
                }
                let sum: f32 = scores.iter().zip(a.iter().zip(b)).map(|(s, (a, b))| s.of(a ^ b)).sum();
                each(i * self.says.len() + j, sum - (to.cost + says.cost));
            }
        }
    }

    pub fn len(&self) -> usize {
        self.to.len() * self.says.len()
    }

    /// How unlikely this message is: that it goes to this station, and what it says then.
    pub fn costs(&self, number: usize) -> (f32, f32) {
        (self.to[number / self.says.len()].cost, self.says[number % self.says.len()].cost)
    }

    pub fn word(&self, number: usize) -> Word {
        word_of(self.to[number / self.says.len()].bits ^ self.says[number % self.says.len()].bits)
    }
}

impl Memory {
    pub fn is_known(&self, call: u32) -> bool {
        self.known.contains_key(&call)
    }

    /// Whether this is the call sign of the user.
    pub fn is_me(&self, call: u32) -> bool {
        self.me == Some(call)
    }

    /// Whether this station said before that it is here.
    pub fn is_known_at(&self, call: u32, locator: &str) -> bool {
        self.locators.get(&call).is_some_and(|l| super::texts::locator(*l) == locator)
    }

    pub fn known(&self) -> impl Iterator<Item = u32> + '_ {
        self.known.keys().copied()
    }

    /// Learns the call signs in a message, so that they help with the rest of the same period.
    /// Gives those that were not known yet. A station that only the list gave is not used to fill in the names of others:
    /// the more weak stations there are, the more often one has the right number by chance.
    pub fn learn(&mut self, f: &Found) -> Vec<u32> {
        let now = self.now();
        let special: Vec<u32> = if f.special { calls_in(&f.text).filter_map(number_of).collect() } else { vec![] };
        let calls = [f.to, f.from].into_iter().filter(|c| *c >= FIRST_CALL).chain(special);
        let new = calls.filter(|c| self.known.insert(*c, now).is_none()).collect();
        if !f.from_list {
            f.whole.iter().for_each(|call| self.calls.learn(call));
        }
        new
    }

    pub fn period(&self) -> Option<i64> {
        self.period
    }

    fn now(&self) -> i64 {
        self.period.unwrap_or(0)
    }

    /// Now comes the sound of this period. It may be the same as last time, or much later.
    pub fn start<S: Shape>(&mut self, period: i64) {
        self.period = Some(period);
        self.earlier.retain(|e| (0..=PLACE_PERIODS).contains(&(period - e.period)));
        self.known.retain(|_, heard| (0..=S::KNOWN_PERIODS).contains(&(period - *heard)));
        self.locators.retain(|call, _| self.known.contains_key(call));
    }

    /// This call sign is likely, even if it was not heard yet.
    pub fn expect(&mut self, call: &str) {
        if let Some(n) = number_of(call) {
            self.known.insert(n, self.now());
            self.calls.learn(call);
        }
    }

    /// A call sign that travels as a number may have come whole in another message.
    pub fn name(&self, found: &mut [Found]) {
        for f in found.iter_mut().filter(|f| f.text.contains("<...>")) {
            if let Some(m) = read(f.word.0, &self.calls) {
                f.text = m.text;
            }
        }
    }

    /// Now is the period that this is asked about, with the call signs that may well be in it.
    pub fn begin<S: Shape>(&mut self, ask: &Ask) {
        self.start::<S>(ask.when.map_or(0, |w| w.div_euclid(S::MODE.period_ms())));
        let ours = || [Some(&ask.me), ask.them.as_ref()].into_iter().flatten();
        ours().for_each(|call| self.expect(call));
        self.me = number_of(&ask.me);
        self.calls.ours = ours().filter(|c| !c.is_empty()).cloned().collect();
    }

    /// This was in the period of now.
    pub fn remember(&mut self, found: &[Found]) {
        let period = self.now();
        for f in found.iter().filter(|f| f.from >= FIRST_CALL) {
            if !self.earlier.iter().any(|e| (e.period, e.to, e.from) == (period, f.to, f.from)) {
                self.earlier.push(Earlier { period, place: f.place, to: f.to, from: f.from });
            }
            let rest = get(f.word.0, 59, 15);
            if rest < LOCATORS && rest != RR73_AS_LOCATOR {
                self.locators.insert(f.from, rest);
            }
        }
    }

    /// Stations that were heard two or four periods ago, but not in this one yet.
    pub fn expected<'a>(&self, found: impl Iterator<Item = &'a Found> + Clone) -> Vec<Earlier> {
        let mut out: Vec<Earlier> = vec![];
        for back in [2, 4] {
            for e in self.earlier.iter().filter(|e| e.period + back == self.now()) {
                if !out.iter().any(|o| o.from == e.from) && !found.clone().any(|f| f.from == e.from) {
                    out.push(*e);
                }
            }
        }
        out
    }

    /// Everything that this station may say now.
    pub fn guesses<S: Shape>(&self, e: &Earlier) -> Guesses {
        let anybody = (self.known.len().max(4) as f32).ln() + 2.0;
        let mut to: BTreeMap<u32, f32> = self.known().map(|call| (call, anybody)).collect();
        let mut likely = |call: u32, cost: f32| {
            to.entry(call).and_modify(|c| *c = c.min(cost)).or_insert(cost);
        };
        likely(e.to, 1.0);
        likely(CQ, 1.6);
        for other in self.earlier.iter().filter(|o| o.to == e.from && o.period < self.now()) {
            likely(other.from, if other.period + 1 == self.now() { 1.8 } else { 3.0 });
        }
        // CQ first: Guesses::each counts on it.
        let cq = to.remove(&CQ).map(|cost| (CQ, cost));
        let words = to.iter().filter(|(call, _)| **call < FIRST_SHORT).map(|(call, _)| *call).collect::<Vec<_>>();
        for w in words {
            to.remove(&w);
        }
        to.remove(&e.from);
        let to = cq.into_iter().chain(to).map(|(call, cost)| part::<S>(normal(call, 0, 0, 0) & ((1 << 58) - 1), cost, false));

        let say = |r: u32, rest: u32, cost: f32, to_one: bool| part::<S>(normal(0, e.from, r, rest), cost, to_one);
        let mut says = vec![say(0, NOTHING, 4.0, false)];
        if let Some(l) = self.locators.get(&e.from) {
            says.push(say(0, *l, 1.5, false));
        }
        for (rest, cost) in [(RRR, 3.0), (RR73, 2.5), (RR73_AS_LOCATOR, 2.5), (BYE, 2.0)] {
            says.push(say(0, rest, cost, true));
        }
        for db in 0..=46 {
            says.extend([0, 1].map(|r| say(r, REPORT - 26 + db, 5.0, true)));
        }
        Guesses { to: to.collect(), says }
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::Ft8;
    use super::*;

    #[test]
    fn what_is_known_already_does_not_count_twice() {
        let word = |text: &str| word_of(with_check(super::super::pack(text).unwrap()));
        let sent = groups_of::<Ft8>(&word("K1ABC PA0BWL -10"));
        // Blocks of three symbols that are quite sure of what was sent. Together all patterns of a block are as likely as chance.
        let value = |first: usize, pattern: u16| if sent[first..first + 3].iter().fold(0, |h, g| h << 3 | u16::from(*g)) == pattern { 256f32.ln() } else { (256.0f32 / 511.0).ln() };
        let blocks: Vec<Score> = (0..19).map(|b| Score::new(b * 3, 3, 3, (0..512).map(|p| value(b * 3, p)).collect())).collect();
        let beyond = |text: &str, known: Groups| Score::beyond(&blocks, &groups_of::<Ft8>(&word(text)), &known);
        let all = Score::all_of(&blocks, &sent);
        assert!((beyond("K1ABC PA0BWL -10", [0; 96]) - all).abs() < 0.01 && all > 100.0);
        assert!(beyond("K1ABC PA0BWL -10", [7; 96]).abs() < 0.01);
        // Of the whole message there is less and less left. With another one from the same sender nothing is.
        let left = [sender::<Ft8>(), both_calls::<Ft8>()].map(|known| beyond("K1ABC PA0BWL -10", known));
        assert!(all > left[0] + 10.0 && left[0] > left[1] + 10.0 && left[1] > 50.0, "{all} {left:?}");
        assert!(beyond("DL1XYZ PA0BWL -14", sender::<Ft8>()) < 0.0);
    }

    #[test]
    fn messages_can_be_put_together_from_parts() {
        let mut m = Memory::default();
        let (a, b, c) = (FIRST_CALL + 5_000_000, FIRST_CALL + 6_000_000, FIRST_CALL + 7_000_000);
        for call in [a, b, c] {
            m.known.insert(call, 0);
        }
        m.locators.insert(a, 1234);
        let e = Earlier { period: 0, place: Place { start: 100, hz: 1000.0 }, to: b, from: a };
        let guesses = m.guesses::<Ft8>(&e);
        let mut all = vec![];
        // Blocks of three symbols in which every pattern has a value of its own, against the whole message.
        let value = |block: usize, pattern: usize| ((block * 512 + pattern) as f32 * 0.7).sin();
        let blocks: Vec<Score> = (0..19).map(|b| Score::new(b * 3, 3, 3, (0..512).map(|p| value(b, p)).collect())).collect();
        guesses.each(&blocks, |i, score| {
            let word = guesses.word(i);
            let groups = groups_of::<Ft8>(&word);
            let sum: f32 = (0..19).map(|b| value(b, groups[b * 3..][..3].iter().fold(0, |h, g| h << 3 | *g as usize))).sum();
            let (to, says) = guesses.costs(i);
            assert!((score - (sum - to - says)).abs() < 1e-4);
            all.push(word);
        });
        // CQ with or without locator, and two others with 100 texts each.
        assert_eq!(all.len(), 2 + 2 * 100);
        for wanted in [normal(CQ, a, 0, 1234), normal(b, a, 1, REPORT - 7), normal(c, a, 0, RR73)] {
            assert!(all.contains(&word_of(with_check(wanted))));
        }
        assert!(!all.contains(&word_of(with_check(normal(CQ, a, 0, RR73)))));
    }
}
