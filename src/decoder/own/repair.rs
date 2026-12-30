//! The error correction: 91 bits of message and check, followed by 83 repair bits.
//!
//! Every bit comes in as a number: above zero means 1, below zero 0, and the further from zero the surer.

use std::sync::LazyLock;

use super::tables::{CHECKS, REPAIR};

pub const BITS: usize = 174;
const INFO: usize = 91;
const MESSAGE: usize = 77;
const RULES: usize = BITS - INFO;

/// How sure each bit is.
pub type Sure = [f32; BITS];
/// All 174 bits: message and check in the first, repair bits in the second. The lowest bit is sent first.
pub type Word = (u128, u128);

pub fn bit(w: &Word, i: usize) -> bool {
    if i < INFO { w.0 >> i & 1 == 1 } else { w.1 >> (i - INFO) & 1 == 1 }
}

/// The message with its check of 14 bits behind it.
pub fn with_check(message: u128) -> u128 {
    let message = message & ((1 << MESSAGE) - 1);
    let mut check = 0u32;
    // The check is made over 82 bits, of which the last five are zero.
    for i in 0..82 {
        let top = check >> 13 & 1 ^ (message >> i & 1) as u32;
        check = check << 1 & 0x3fff;
        if top == 1 {
            check ^= 0x2757;
        }
    }
    (0..14).fold(message, |m, i| m | ((check >> (13 - i) & 1) as u128) << (MESSAGE + i))
}

fn check_is_right(info: u128) -> bool {
    info != 0 && with_check(info) == info
}

/// Adds the repair bits.
pub fn word_of(info: u128) -> Word {
    let odd = |rule: &u128| u128::from((rule & info).count_ones() & 1);
    (info, REPAIR.iter().enumerate().fold(0, |all, (i, r)| all | odd(r) << i))
}

/// Each rule says that its six or seven bits together are even.
const MEMBERS: usize = 7;
/// The rules, rounded up to a multiple of eight: the processor does that many at once.
const ROOM: usize = 88;
type Row = [f32; ROOM];

pub struct Repair {
    /// The bits of the rules: first of each rule its first bit, then of each its second, and so on.
    bits: [[u8; ROOM]; MEMBERS],
    /// 1 where there is no such bit.
    empty: [Row; MEMBERS],
    /// Where each bit is in there: as which member, of which rule.
    places: Vec<[(u8, u8); 3]>,
}

/// A quick tanh: the longer formula that stands in `fast_tanh` of ft8_lib by Kārlis Goba (MIT) as a comment, in
/// `vendor/ft8_lib/ft8/ldpc.c`. ft8_lib itself uses a shorter one.
fn tanh(x: f32) -> f32 {
    let x = x.clamp(-4.97, 4.97);
    let q = x * x;
    x * (135135.0 + q * (17325.0 + q * (378.0 + q))) / (135135.0 + q * (62370.0 + q * (3150.0 + q * 28.0)))
}

/// A quick logarithm. Exact to about 0.001, which is plenty here.
#[inline(always)]
pub fn ln(x: f32) -> f32 {
    let b = x.to_bits();
    let exponent = ((b >> 23) as i32 - 127) as f32;
    let m = f32::from_bits(b & 0x7f_ffff | 0x3f80_0000);
    let u = (m - 1.0) / (m + 1.0);
    let v = u * u;
    exponent * std::f32::consts::LN_2 + 2.0 * u * (1.0 + v * (1.0 / 3.0 + v * (0.2 + v / 7.0)))
}

impl Repair {
    pub fn new() -> Repair {
        let mut bits = [[NOBODY; ROOM]; MEMBERS];
        let mut empty = [[1.0; ROOM]; MEMBERS];
        let mut places = vec![[(0, 0); 3]; BITS];
        let mut count = [0; RULES];
        for (b, checks) in CHECKS.iter().enumerate() {
            for (place, rule) in places[b].iter_mut().zip(checks) {
                let r = *rule as usize;
                *place = (count[r] as u8, *rule);
                bits[count[r]][r] = b as u8;
                empty[count[r]][r] = 0.0;
                count[r] += 1;
            }
        }
        Repair { bits, empty, places }
    }

    /// The quick way: bits and rules tell each other what they think, until everything fits. Gives the message
    /// if it does, and always the sum of the first three opinions, a better start for [`search`].
    pub fn talk(&self, sure: &Sure, rounds: usize) -> (Option<Word>, Sure) {
        let (word, first, _) = self.rounds(sure, rounds);
        (word, first)
    }

    /// What it thinks of each bit after so many rounds.
    pub fn after(&self, sure: &Sure, rounds: usize) -> Sure {
        self.rounds(sure, rounds).2
    }

    #[inline(always)]
    fn rounds(&self, sure: &Sure, rounds: usize) -> (Option<Word>, Sure, Sure) {
        // What each rule says about each of its bits.
        let mut said = [[0f32; ROOM]; MEMBERS];
        let mut sum = [0f32; BITS];
        let mut first = *sure;
        let mut best = (usize::MAX, 0);
        let mut now = [0f32; NOBODY as usize + 1];
        for round in 0..=rounds {
            let mut ones = [0u8; NOBODY as usize + 1];
            for (b, places) in self.places.iter().enumerate() {
                now[b] = places.iter().fold(sure[b], |s, (member, rule)| s + said[*member as usize][*rule as usize]);
                sum[b] += now[b];
                ones[b] = u8::from(now[b] > 0.0);
            }
            if (1..=3).contains(&round) {
                first = sum;
            }
            let mut odd = [0u8; ROOM];
            for bits in &self.bits {
                odd.iter_mut().zip(bits).for_each(|(o, b)| *o ^= ones[*b as usize]);
            }
            let broken = odd.iter().map(|o| *o as usize).sum();
            if broken == 0 {
                let word = word_from(|b| ones[b] == 1);
                if check_is_right(word.0) {
                    return (Some(word), first, std::array::from_fn(|b| now[b]));
                }
            }
            // It goes nowhere: for a while no fewer rules were broken than before.
            if broken < best.0 {
                best = (broken, round);
            } else if round >= best.1 + 5 {
                break;
            }
            let mut t = [[0f32; ROOM]; MEMBERS];
            for (((t, bits), empty), said) in t.iter_mut().zip(&self.bits).zip(&self.empty).zip(&said) {
                let mut heard = [0f32; ROOM];
                heard.iter_mut().zip(bits).for_each(|(h, b)| *h = now[*b as usize]);
                for i in 0..ROOM {
                    t[i] = empty[i] - (1.0 - empty[i]) * tanh((heard[i] - said[i]) * 0.5);
                }
            }
            // The product of all the others, from both ends.
            let mut right = [[1f32; ROOM]; MEMBERS + 1];
            for m in (0..MEMBERS).rev() {
                right[m] = std::array::from_fn(|i| right[m + 1][i] * t[m][i]);
            }
            let mut left = [1f32; ROOM];
            for m in 0..MEMBERS {
                for i in 0..ROOM {
                    let p = (left[i] * right[m + 1][i]).clamp(-0.999_999, 0.999_999);
                    said[m][i] = -ln((1.0 + p) / (1.0 - p));
                    left[i] *= t[m][i];
                }
            }
        }
        (None, first, std::array::from_fn(|b| now[b]))
    }
}

/// Stands for a bit that is not there.
const NOBODY: u8 = BITS as u8;

fn word_from(bit: impl Fn(usize) -> bool) -> Word {
    let take = |from: usize, n: usize| (0..n).fold(0u128, |w, i| w | u128::from(bit(from + i)) << i);
    (take(0, INFO), take(INFO, RULES))
}

/// The surest 91 bits that say all the others, and what follows from them.
struct Believed {
    weights: Sure,
    /// The bits to believe, the surest first.
    base: [u8; INFO],
    /// The others, also the surest first.
    rest: [u8; RULES],
    /// Which of the rest change when one of the believed bits is turned over.
    changes: [u128; INFO],
    /// Which of the rest are not as they were heard.
    wrong: u128,
    /// What it costs to be wrong in eight of the rest at once.
    table: [[f32; 256]; 11],
}

impl Believed {
    fn new(sure: &Sure, fixed: bool) -> Believed {
        let weights: Sure = std::array::from_fn(|b| if fixed && is_fixed(b) { CERTAIN } else { sure[b].abs() });
        let surest_first = |a: &u8, b: &u8| weights[*b as usize].total_cmp(&weights[*a as usize]);

        // At first the message bits are the ones to believe, and each repair bit is a sum of some of them.
        let mut base: [u8; INFO] = std::array::from_fn(|i| i as u8);
        let mut rest: [u8; RULES] = std::array::from_fn(|i| (INFO + i) as u8);
        let mut sums = REPAIR;
        // Then every repair bit takes the place of the least sure bit in its sum, if it is surer itself.
        let mut order = base;
        order.sort_unstable_by(surest_first);
        let mut worst: Vec<u8> = order.to_vec();
        let mut turns: [u8; RULES] = std::array::from_fn(|i| i as u8);
        turns.sort_unstable_by(|a, b| surest_first(&rest[*a as usize], &rest[*b as usize]));
        for j in turns.map(usize::from) {
            let sum = sums[j];
            let Some(at) = worst.iter().rposition(|p| sum >> p & 1 == 1) else { continue };
            let p = worst[at] as usize;
            if weights[p] >= weights[rest[j] as usize] {
                continue;
            }
            worst.remove(at);
            std::mem::swap(&mut base[p], &mut rest[j]);
            let others = sum & !(1 << p);
            for (k, s) in sums.iter_mut().enumerate() {
                // Without a branch: whether it has the bit is a coin toss.
                *s ^= others & u128::from(k != j && *s >> p & 1 == 1).wrapping_neg();
            }
        }

        // Turned around: which of the rest change when one of the believed bits is turned over. Surest first.
        let mut rows: [u8; INFO] = std::array::from_fn(|i| i as u8);
        rows.sort_unstable_by(|a, b| surest_first(&base[*a as usize], &base[*b as usize]));
        turns.sort_unstable_by(|a, b| surest_first(&rest[*a as usize], &rest[*b as usize]));
        let mut by_row = [0u128; INFO];
        for (i, j) in turns.iter().enumerate() {
            let mut left = sums[*j as usize];
            while left != 0 {
                by_row[left.trailing_zeros() as usize] |= 1 << i;
                left &= left - 1;
            }
        }
        let base = rows.map(|r| base[r as usize]);
        let changes = rows.map(|r| by_row[r as usize]);
        let rest = turns.map(|j| rest[j as usize]);
        let is_one = |b: u8| sure[b as usize] > 0.0;

        let mut wrong = rest.iter().enumerate().fold(0u128, |all, (i, b)| all | u128::from(is_one(*b)) << i);
        for (b, change) in base.iter().zip(&changes) {
            wrong ^= change & u128::from(is_one(*b)).wrapping_neg();
        }
        let mut table = [[0f32; 256]; 11];
        for (part, bits) in table.iter_mut().zip(rest.chunks(8)) {
            for (i, b) in bits.iter().enumerate() {
                let (done, new) = part.split_at_mut(1 << i);
                new.iter_mut().zip(done).for_each(|(n, d)| *n = *d + weights[*b as usize]);
            }
        }
        Believed { weights, base, rest, changes, wrong, table }
    }

    /// What it costs that these of the rest are wrong, or something above `most`.
    #[inline(always)]
    fn cost(&self, wrong: u128, most: f32) -> f32 {
        let bytes = wrong.to_le_bytes();
        let part = |from: usize, to: usize| (from..to).map(|k| self.table[k][bytes[k] as usize]).sum::<f32>();
        let half = part(0, 5);
        if half >= most { half } else { half + part(5, 11) }
    }

    /// The message when these of the believed bits are turned over, if its check is right.
    fn word(&self, sure: &Sure, turned: &[u8]) -> Option<Word> {
        let is_one = |b: u8| sure[b as usize] > 0.0;
        let mut wrong = self.wrong;
        let mut ones = [false; BITS];
        for (i, b) in self.base.iter().enumerate() {
            let turn = turned.contains(&(i as u8));
            ones[*b as usize] = is_one(*b) ^ turn;
            wrong ^= self.changes[i] & u128::from(turn).wrapping_neg();
        }
        for (i, b) in self.rest.iter().enumerate() {
            ones[*b as usize] = is_one(*b) ^ (wrong >> i & 1 == 1);
        }
        let word = word_from(|b| ones[b]);
        check_is_right(word.0).then_some(word)
    }
}

/// The thorough way: believe the 91 surest bits, work out the rest, and see whether turning over one or two of
/// them fits better. Gives the message that fits best, if its check is right. With `fixed`, the first call sign
/// and the kind of message are certain.
pub fn search(sure: &Sure, fixed: bool) -> Option<Word> {
    let all = Believed::new(sure, fixed);
    let Believed { weights, base, changes, wrong, .. } = &all;
    let mut best = (all.cost(*wrong, f32::MAX), [NOBODY; 2]);
    let free = base.iter().position(|b| weights[*b as usize] < CERTAIN).unwrap_or(INFO);
    for i in (free..INFO).rev() {
        let one = weights[base[i] as usize];
        if one >= best.0 {
            break;
        }
        let wrong = wrong ^ changes[i];
        let c = one + all.cost(wrong, best.0 - one);
        if c < best.0 {
            best = (c, [i as u8, NOBODY]);
        }
        for j in (i + 1..INFO).rev() {
            let two = one + weights[base[j] as usize];
            if two >= best.0 {
                break;
            }
            let c = two + all.cost(wrong ^ changes[j], best.0 - two);
            if c < best.0 {
                best = (c, [i as u8, j as u8]);
            }
        }
    }
    all.word(sure, &best.1)
}

/// What each bit of the message does to its check.
static CHECK_OF: LazyLock<[u16; INFO]> = LazyLock::new(|| {
    let alone = |b: usize| ((with_check(1 << b) ^ 1 << b) >> MESSAGE) as u16;
    std::array::from_fn(alone)
});

/// So many messages at most come out of one search with the check.
pub const LIST: usize = 4;

/// The [`LIST`] cheapest ways to turn bits over, the cheapest first.
struct Cheapest {
    /// Only what costs less than this is of use.
    most: f32,
    all: Vec<(f32, [u8; 4])>,
}

impl Cheapest {
    #[inline(always)]
    fn add(&mut self, cost: f32, turned: [u8; 4]) {
        if cost >= self.most {
            return;
        }
        let at = self.all.partition_point(|(c, _)| *c <= cost);
        self.all.insert(at, (cost, turned));
        self.all.truncate(LIST);
        if self.all.len() == LIST {
            self.most = self.all[LIST - 1].0;
        }
    }
}

/// One or two of the believed bits, turned over.
#[derive(Clone, Copy)]
struct Turned {
    weight: f32,
    /// What that does to the check.
    check: u16,
    /// The first is the surer one. [`NOBODY`] for none.
    bits: [u8; 2],
    /// The one before it that does the same to the check.
    next: u16,
    changes: u128,
}

/// More thorough: up to four of the believed bits, and only what makes the check right. The check is a sum of bits, as the
/// rest is, so for each pair it is known beforehand what it does to the check. Then for one pair only those others are of use
/// that make up for it: one in 16384. So four take no longer than two without this.
///
/// There is nearly always something with a right check, so what comes out proves nothing yet. `least` is how much better than
/// chance the bits together have to fit, as a natural logarithm: below that it is not worth looking at.
///
/// Gives up to [`LIST`] messages, the one that fits these bits best first. Whoever asks can judge better which it is.
pub fn search_with_check(sure: &Sure, least: f32) -> Vec<Word> {
    const NONE: u16 = u16::MAX;
    let said: f32 = sure.iter().map(|s| std::f32::consts::LN_2 - (-s.abs()).exp().ln_1p()).sum();
    if said < least {
        return vec![];
    }
    let all = Believed::new(sure, false);
    let Believed { weights, base, rest, changes, wrong, .. } = &all;
    let check_of = |b: u8| if (b as usize) < INFO { CHECK_OF[b as usize] } else { 0 };
    let of_rest = rest.map(check_of);
    let sum_of = |mut which: u128| {
        let mut sum = 0;
        while which != 0 {
            sum ^= of_rest[which.trailing_zeros() as usize];
            which &= which - 1;
        }
        sum
    };
    let checks: [u16; INFO] = std::array::from_fn(|i| check_of(base[i]) ^ sum_of(changes[i]));
    // What is not right yet about the check, when nothing is turned over.
    let heard = (0..INFO).filter(|b| sure[*b] > 0.0).fold(0, |sum, b| sum ^ CHECK_OF[b]);
    let now = heard ^ sum_of(*wrong);

    let mut best = Cheapest { most: said - least, all: vec![] };
    let nothing = Turned { weight: 0.0, check: 0, bits: [NOBODY; 2], next: NONE, changes: 0 };
    let mut before: Vec<Turned> = Vec::with_capacity(1024);
    before.push(nothing);
    let mut last = [NONE; 1 << 14];
    last[0] = 0;
    if now == 0 {
        best.add(all.cost(*wrong, best.most), [NOBODY; 4]);
    }
    // The least sure ones first. Each pair goes with those before it of which both are less sure, so nothing comes twice.
    for i in (0..INFO).rev() {
        let one = weights[base[i] as usize];
        if one >= best.most {
            break;
        }
        let from = before.len();
        for j in (i + 1..=INFO).rev() {
            let me = if j == INFO {
                Turned { weight: one, check: checks[i], bits: [i as u8, NOBODY], next: NONE, changes: changes[i] }
            } else {
                let weight = one + weights[base[j] as usize];
                Turned { weight, check: checks[i] ^ checks[j], bits: [i as u8, j as u8], next: NONE, changes: changes[i] ^ changes[j] }
            };
            if me.weight >= best.most {
                break;
            }
            let mut at = last[(now ^ me.check) as usize];
            while at != NONE {
                let other = &before[at as usize];
                let turned = me.weight + other.weight;
                let apart = other.bits[0] == NOBODY || other.bits[0] > me.bits[1] && me.bits[1] != NOBODY;
                if apart && turned < best.most {
                    let c = turned + all.cost(wrong ^ me.changes ^ other.changes, best.most - turned);
                    best.add(c, [me.bits[0], me.bits[1], other.bits[0], other.bits[1]]);
                }
                at = other.next;
            }
            before.push(me);
        }
        for (n, me) in before.iter_mut().enumerate().skip(from) {
            me.next = std::mem::replace(&mut last[me.check as usize], n as u16);
        }
    }
    best.all.iter().filter_map(|(_, turned)| all.word(sure, turned)).collect()
}

const CERTAIN: f32 = 1e6;

/// The first call sign, whether it has a stroke, and the kind of message.
fn is_fixed(b: usize) -> bool {
    b < 29 || (74..77).contains(&b)
}

/// The same bits, but sure of the first call sign, and that it is a normal message.
pub fn suppose_first_call(sure: &Sure, call: u32) -> Sure {
    let mut out = *sure;
    for (b, s) in out[..28].iter_mut().enumerate() {
        *s = if call >> (27 - b) & 1 == 1 { 12.0 } else { -12.0 };
    }
    (out[28], out[74], out[75], out[76]) = (-12.0, -12.0, -12.0, 12.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_deeper_with_the_check() {
        let word = word_of(with_check(0x0bad_cafe_1234_5678_9abc));
        // Four bits that look sure and are wrong, among others that are less sure.
        let heard = |wrong: &[usize]| -> Sure {
            std::array::from_fn(|b| {
                let sure = 2.0 + (b * 37 % 11) as f32 * 0.2;
                if bit(&word, b) != wrong.contains(&b) { sure } else { -sure }
            })
        };
        // Believing the surest bits, so many of the wrong ones are among them.
        let believed = |sure: &Sure| Believed::new(sure, false).base.iter().filter(|b| (sure[**b as usize] > 0.0) != bit(&word, **b as usize)).count();
        let (mut both, mut only_deeper) = (0, 0);
        for n in 0..400 {
            let sure = heard(&std::array::from_fn::<usize, 7, _>(|i| (n * 13 + i * (23 + n % 7)) % BITS));
            let (near, deeper) = (search(&sure, false), search_with_check(&sure, 12.0).first().copied());
            match believed(&sure) {
                0..=2 => {
                    assert_eq!((near, deeper), (Some(word), Some(word)), "{n}");
                    both += 1;
                }
                3 | 4 => {
                    assert!(near != Some(word) && deeper == Some(word), "{n}");
                    only_deeper += 1;
                }
                _ => assert_ne!(near, Some(word), "{n}"),
            }
        }
        assert!(both > 20 && only_deeper > 20, "{both} {only_deeper}");
        // What says too little is not looked at.
        assert_eq!(search_with_check(&heard(&[]).map(|s| s * 0.01), 12.0), []);
    }

    #[test]
    fn repairs_a_damaged_message() {
        let repair = Repair::new();
        let word = word_of(with_check(0x1234_5678_9abc_def0_1357));
        assert!(check_is_right(word.0) && !check_is_right(word.0 ^ 4));
        let mut sure: Sure = std::array::from_fn(|b| {
            (if bit(&word, b) { 3.0 } else { -3.0 }) + ((b * 37 % 11) as f32 - 5.0) * 0.3
        });
        for b in [3, 50, 77, 100, 160] {
            sure[b] *= -0.3;
        }
        assert_eq!(repair.talk(&sure, 30).0, Some(word));
        assert_eq!(search(&sure, false), Some(word));
        assert_eq!(search_with_check(&sure, 24.0)[0], word);
        for b in (0..BITS).step_by(2) {
            sure[b] = -sure[b];
        }
        assert_eq!((repair.talk(&sure, 30).0, search(&sure, false)), (None, None));
    }
}
