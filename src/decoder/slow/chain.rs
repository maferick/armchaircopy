//! The error correction of WSPR, JT9 and JT4: a chain. Each bit of the message goes into 64 of the bits that are
//! sent, each time together with other bits, so what is lost of it can be found back from its neighbours.
//!
//! The code is published in the descriptions of these modes. Reading it is our own way: we walk along the chain
//! and keep the few thousand beginnings of a message that fit best with what was heard.

/// Which of the last 32 bits go into the two bits that are sent for each bit of the message.
const TAPS: [u32; 2] = [0xf2d0_5351, 0xe461_3c47];
/// So many zeros come after the message, to bring its last bits home.
pub const TAIL: usize = 31;

const fn parity(x: u32) -> u8 {
    (x.count_ones() & 1) as u8
}

/// The place where each bit is sent, for a word of `n` bits: neighbours end up far from each other.
fn places(n: usize) -> impl Iterator<Item = usize> {
    (0..=255u8).map(|i| i.reverse_bits() as usize).filter(move |p| *p < n)
}

/// The bits that are sent for the last `bits` bits of `message`, in the order of sending.
pub fn protect(message: u128, bits: usize) -> Vec<u8> {
    let n = 2 * (bits + TAIL);
    let (mut out, mut last) = (vec![0; n], 0u32);
    let mut place = places(n);
    for i in 0..bits + TAIL {
        let bit = if i < bits { (message >> (bits - 1 - i)) as u32 & 1 } else { 0 };
        last = last << 1 | bit;
        for taps in TAPS {
            out[place.next().unwrap()] = parity(last & taps);
        }
    }
    out
}

/// How much more likely a word is than a blind guess, as a natural logarithm.
pub fn evidence(heard: &[f32], sent: &[u8]) -> f32 {
    heard.iter().zip(sent).map(|(h, s)| std::f32::consts::LN_2 - (1.0 + (if *s == 1 { -h } else { *h }).exp()).ln()).sum()
}

/// The message that fits best, with how well it does: 1 is perfect, and noise gives about 0. `heard` has a number for
/// each bit that was sent: positive if it sounds like a one, and further from zero if that is surer. `keep`: how many beginnings to go on with.
pub fn read(heard: &[f32], bits: usize, keep: usize) -> (u128, f32) {
    let n = 2 * (bits + TAIL);
    assert_eq!(heard.len(), n);
    let mut inner = vec![0f32; n];
    for (to, from) in inner.iter_mut().zip(places(n)) {
        *to = heard[from];
    }
    let mut ways: Vec<(f32, u128)> = vec![(0.0, 0)];
    let mut next = Vec::with_capacity(2 * keep);
    for (i, pair) in inner.as_chunks::<2>().0.iter().enumerate() {
        next.clear();
        for (score, message) in &ways {
            for bit in 0..if i < bits { 2 } else { 1 } {
                let message = message << 1 | bit;
                let gain = |k: usize| if parity(message as u32 & TAPS[k]) == 1 { pair[k] } else { -pair[k] };
                next.push((score + gain(0) + gain(1), message));
            }
        }
        if next.len() > keep {
            next.select_nth_unstable_by(keep, |a, b| b.0.total_cmp(&a.0));
            next.truncate(keep);
        }
        std::mem::swap(&mut ways, &mut next);
    }
    let best = ways.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    let power: f32 = heard.iter().map(|h| h * h).sum();
    (best.1 >> TAIL, best.0 / (power * n as f32).sqrt().max(1e-20))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_a_message() {
        for (message, bits) in [(0x2_5a3c_96f0_1234u128, 50), (0xf5_e75c_276f_a68c_3c50, 72)] {
            let sent = protect(message, bits);
            assert_eq!(sent.len(), 2 * (bits + TAIL));
            // One in twelve is wrong.
            let heard: Vec<f32> = sent.iter().enumerate().map(|(i, s)| if (*s == 1) != (i * i % 23 == 4) { 1.0 } else { -1.0 }).collect();
            let (read, fits) = read(&heard, bits, 2000);
            assert!(read == message && fits > 0.6, "{fits}");
            assert!(evidence(&heard, &sent) > 20.0 && evidence(&vec![0.0; heard.len()], &sent).abs() < 1e-3);
        }
    }
}
