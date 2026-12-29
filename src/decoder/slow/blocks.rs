//! The error correction of JT65: 12 numbers of six bits become 63, by the method of Reed and Solomon. All 63 are
//! points on one curve, and any 12 good ones are enough to find the curve back.
//!
//! The code itself, the order of sending and the Gray code are described in "The JT65 Communications Protocol"
//! (QEX, September 2005). Its three examples are in the test. Reading it: keep the numbers that were heard best,
//! leave out the others, repair what is wrong among the rest, and see how well the whole word fits. Then again with
//! another choice, thousands of times. That such a play of chance works well for JT65 is shown in "Open Source
//! Soft-Decision Decoder for the JT65 (63,12) Reed-Solomon Code" by Steven Franke, K9AN, and Joe Taylor, K1JT
//! (QEX, May 2016).

pub const N: usize = 63;
pub const K: usize = 12;
const PARITY: usize = N - K;
/// The first root of the code.
const FIRST: usize = 3;

pub type Word = [u8; N];

/// Counting with the 64 numbers of six bits: powers of two, and which power a number is.
struct Field {
    power: [u8; 2 * N],
    log: [u8; 64],
}

const FIELD: Field = {
    let (mut power, mut log) = ([0u8; 2 * N], [0u8; 64]);
    let (mut x, mut i) = (1usize, 0);
    while i < N {
        power[i] = x as u8;
        power[i + N] = x as u8;
        log[x] = i as u8;
        x <<= 1;
        if x > 63 {
            x ^= 0b100_0011;
        }
        i += 1;
    }
    Field { power, log }
};
static F: Field = FIELD;

fn times(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 { 0 } else { F.power[F.log[a as usize] as usize + F.log[b as usize] as usize] }
}

fn over(a: u8, b: u8) -> u8 {
    if a == 0 { 0 } else { F.power[F.log[a as usize] as usize + N - F.log[b as usize] as usize] }
}

/// Two to this power.
fn two(power: usize) -> u8 {
    F.power[power % N]
}

fn gray(x: u8) -> u8 {
    x ^ x >> 1
}

fn ungray(x: u8) -> u8 {
    x ^ x >> 1 ^ x >> 2 ^ x >> 3 ^ x >> 4 ^ x >> 5
}

/// The value of a curve at `x`, the lowest coefficient first.
fn at(curve: &[u8], x: u8) -> u8 {
    curve.iter().rev().fold(0, |sum, c| times(sum, x) ^ c)
}

/// The curve through zero at all these powers of two, the lowest coefficient first.
fn zeros(powers: impl Iterator<Item = usize>) -> Vec<u8> {
    let mut out = vec![1u8];
    for p in powers {
        out.insert(0, 0);
        for i in 0..out.len() - 1 {
            out[i] ^= times(out[i + 1], two(p));
        }
    }
    out
}

/// The place in the code of the number that is sent at this place: neighbours end up seven apart.
fn place(sent: usize) -> usize {
    sent % 9 * 7 + sent / 9
}

/// The 63 numbers to send. In the code, the repairs are the low end of the curve and the message is the high end.
pub fn protect(message: u128) -> Word {
    let mut curve = [0u8; N];
    for i in 0..K {
        curve[PARITY + i] = (message >> (6 * (K - 1 - i))) as u8 & 63;
    }
    let mut rest = curve;
    let g = zeros(FIRST..FIRST + PARITY);
    for i in (PARITY..N).rev() {
        let c = rest[i];
        for (j, g) in g.iter().enumerate() {
            rest[i - PARITY + j] ^= times(c, *g);
        }
    }
    curve[..PARITY].copy_from_slice(&rest[..PARITY]);
    std::array::from_fn(|sent| gray(curve[place(sent)]))
}

fn message_in(curve: &Word) -> u128 {
    curve[PARITY..].iter().fold(0, |m, c| m << 6 | *c as u128)
}

/// What a word in the air looks like in the code.
fn curve_of(sent: &Word) -> Word {
    let mut curve = [0; N];
    for (i, c) in sent.iter().enumerate() {
        curve[place(i)] = ungray(*c);
    }
    curve
}

/// How far a word is from the code, once for each zero that it should have.
fn misses(curve: &Word) -> [u8; PARITY] {
    std::array::from_fn(|i| at(curve, two(FIRST + i)))
}

/// Repairs a word, when these places are left out. Each other wrong number costs as much as two places.
fn repair(curve: &Word, misses: &[u8; PARITY], out: &[usize]) -> Option<Word> {
    let (left_out, room) = (out.len(), PARITY - out.len());
    // A curve that is one at zero, and zero at the places that are left out.
    let mut known = [0u8; PARITY + 1];
    known[0] = 1;
    for (n, p) in out.iter().enumerate() {
        for i in (0..=n).rev() {
            known[i + 1] ^= times(known[i], two(*p));
        }
    }
    let product = |a: &[u8], b: &[u8], i: usize| (0..=i.min(a.len() - 1)).filter(|j| i - j < b.len()).fold(0, |sum, j| sum ^ times(a[j], b[i - j]));
    // What the left out places cannot explain. The shortest way to make it (Berlekamp and Massey) gives the
    // places of the other errors.
    let mut unexplained = [0u8; PARITY];
    for (i, u) in unexplained[..room].iter_mut().enumerate() {
        *u = product(&known[..=left_out], misses, left_out + i);
    }
    let (mut wrong, mut before) = (vec![1u8], vec![1u8]);
    let (mut length, mut gap, mut last) = (0, 1, 1u8);
    for i in 0..room {
        let miss = (0..wrong.len().min(i + 1)).fold(0, |sum, j| sum ^ times(wrong[j], unexplained[i - j]));
        if miss == 0 {
            gap += 1;
            continue;
        }
        let (old, step) = (wrong.clone(), over(miss, last));
        wrong.resize(wrong.len().max(before.len() + gap), 0);
        for (j, b) in before.iter().enumerate() {
            wrong[j + gap] ^= times(*b, step);
        }
        if 2 * length <= i {
            (length, before, last, gap) = (i + 1 - length, old, miss, 1);
        } else {
            gap += 1;
        }
        if 2 * length > room {
            return None;
        }
    }
    let inverse = |p: usize| two(N - p);
    let mut places: Vec<usize> = (0..N).filter(|p| length > 0 && at(&wrong, inverse(*p)) == 0).collect();
    if places.len() != length || places.iter().any(|p| out.contains(p)) {
        return None;
    }
    places.extend(out);
    // How much each of them is off (Forney).
    let all: Vec<u8> = (0..=left_out + length).map(|i| product(&known[..=left_out], &wrong, i)).collect();
    let top: Vec<u8> = (0..left_out + length).map(|i| product(&all, misses, i)).collect();
    let slope: Vec<u8> = (1..all.len()).map(|i| if i % 2 == 1 { all[i] } else { 0 }).collect();
    let mut good = *curve;
    for p in places {
        let x = inverse(p);
        let down = at(&slope, x);
        if down == 0 {
            return None;
        }
        good[p] ^= times(over(at(&top, x), down), two((N - p) * (FIRST - 1)));
    }
    Some(good)
}

/// For each number that was sent, how much more likely each of the 64 values is than a blind guess: the natural
/// logarithm of that.
pub type Heard = [[f32; 64]; N];

/// How much more likely a word is than noise, as a logarithm.
pub fn fit(heard: &Heard, sent: &Word) -> f32 {
    heard.iter().zip(sent).map(|(h, s)| h[*s as usize]).sum()
}

/// How many numbers to keep: at least so many, and up to so many more.
const KEEP: usize = 14;
const KEEP_MORE: usize = 22;

/// The message that fits best, and how well it does. `tries`: how many choices to try.
pub fn read(heard: &Heard, tries: usize) -> (u128, f32) {
    let best: [(u8, f32); N] = std::array::from_fn(|i| {
        let v = (0..64).max_by(|a, b| heard[i][*a].total_cmp(&heard[i][*b])).unwrap();
        (v as u8, heard[i][v])
    });
    let curve = curve_of(&best.map(|b| b.0));
    let misses = misses(&curve);
    // How much surer the best value is than all others together, as a logarithm.
    let sure = |l: f32| {
        let part = (l.exp() / 64.0).clamp(1e-3, 0.999);
        (part / (1.0 - part)).ln()
    };
    let sureness: Vec<(f32, usize)> = best.iter().enumerate().map(|(i, b)| (sure(b.1), place(i))).collect();
    let mut order: Vec<(f32, usize)> = sureness.clone();
    let mut dice = 0x9e37_79b9_7f4a_7c15u64;
    let mut found = (0, f32::MIN);
    for i in 0..tries.max(1) {
        for (o, s) in order.iter_mut().zip(&sureness) {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            let chance = ((dice >> 12) as f32 + 1.0) / (1u64 << 52) as f32;
            // The first times without chance.
            *o = (s.0 - if i < KEEP_MORE { 0.0 } else { (-chance.ln()).ln() }, s.1);
        }
        let keep = KEEP + i % KEEP_MORE;
        order.select_nth_unstable_by(keep, |a, b| b.0.total_cmp(&a.0));
        let out: [usize; N] = std::array::from_fn(|i| order[i].1);
        let Some(good) = repair(&curve, &misses, &out[keep..]) else { continue };
        let message = message_in(&good);
        if message != found.0 {
            let fits = fit(heard, &std::array::from_fn(|sent| gray(good[place(sent)])));
            if fits > found.1 {
                found = (message, fits);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three examples in the paper.
    #[test]
    fn as_in_the_paper() {
        for (message, sent) in [
            ([61u8, 37, 30, 28, 9, 27, 61, 58, 26, 3, 49, 16], "14 16 9 18 4 60 41 18 22 63 43 5 30 13 15 9 25 35 50 21 0 \
                36 17 42 33 35 39 22 25 39 46 3 47 39 55 23 61 25 58 47 16 38 39 17 2 36 4 56 5 16 15 55 18 41 7 26 51 17 18 49 10 13 24"),
            ([61, 37, 30, 28, 5, 27, 61, 58, 26, 3, 49, 16], "20 34 19 5 36 6 30 15 22 20 3 62 57 59 19 56 17 35 2 9 41 \
                10 23 24 41 35 39 60 48 33 34 49 54 53 55 23 24 59 7 9 39 51 23 17 2 12 49 6 46 7 61 49 18 41 50 16 40 8 45 55 45 7 24"),
            ([61, 37, 30, 28, 9, 27, 61, 58, 26, 3, 49, 17], "47 27 46 50 58 26 38 24 22 3 14 54 10 58 36 23 63 35 41 56 53 \
                62 11 49 14 35 39 60 40 44 15 45 7 44 55 23 12 49 39 11 18 36 26 17 2 8 60 44 37 5 48 44 18 41 32 63 4 49 55 57 37 13 25"),
        ] {
            let message = message.iter().fold(0, |m, c| m << 6 | *c as u128);
            let sent: Vec<u8> = sent.split_whitespace().map(|n| n.parse().unwrap()).collect();
            assert_eq!(protect(message).to_vec(), sent);
            assert_eq!(message_in(&curve_of(&protect(message))), message);
        }
        assert!((0..64).all(|x| ungray(gray(x)) == x));
    }

    #[test]
    fn repairs_a_word() {
        let good = curve_of(&protect(0xf5_e75c_276f_a68c_3c50));
        assert!(misses(&good).iter().all(|m| *m == 0));
        let mut bad = good;
        // 31 wrong numbers, of which 11 are known: 11 + 2 * 20 = 51.
        for i in 0..31 {
            bad[i * 2] ^= 1 + i as u8;
        }
        let known: Vec<usize> = (0..11).map(|i| i * 2).collect();
        assert_eq!(repair(&bad, &misses(&bad), &known), Some(good));
        assert_eq!(repair(&good, &misses(&good), &known), Some(good));
        assert_ne!(repair(&bad, &misses(&bad), &known[1..]), Some(good));
    }

    #[test]
    fn finds_a_weak_word() {
        let message = 0xf5_e75c_276f_a68c_3c50;
        let sent = protect(message);
        // 38 of the 63 are wrong. Those are a little less sure than the others.
        let heard: Heard = std::array::from_fn(|i| {
            let wrong = i * 38 % 63 < 38;
            let value = if wrong { (sent[i] + 1 + i as u8 % 60) % 64 } else { sent[i] };
            std::array::from_fn(|v| if v == value as usize { if wrong { 2.5 } else { 3.6 } } else { -1.0 })
        });
        assert_eq!(read(&heard, 3000).0, message);
    }
}
