//! Chooses from a list. The error correction hands over the few messages that fit its bits best. Which of them it is, the
//! tones, the phase and the known call signs tell better than the bits alone.
//!
//! The list comes from rough numbers and the choice from everything that was heard: the idea of Xhemrishi, Coşkun, Liva,
//! Östman and Durisi (2019), for signals of which the phase is not known. That the best has to stand clearly above the others
//! is an idea of Forney (1968), used for lists by Sauter, Matuz and Liva (2023). Here it is only held against the next one.

use super::memory::Memory;
use super::repair::Word;
use super::{later, texts};

/// So much more has to speak for it than for the next one, as a natural logarithm.
const CLEARLY_ABOVE: f32 = 6.0;
/// The lowest that counts as fitting like the right one, see [`super::listen::as_expected`]. Next to a loud signal there are
/// messages for which a lot speaks, and still much less than for the right one.
const AS_IT_SHOULD: f32 = -5.0;
/// Only so many are worth weighing, those for which the most speaks.
const WEIGHED: usize = 12;
/// What a message costs more when it says "<...>", and when it is of a kind that is seldom sent.
const NOBODY_KNOWS: f32 = 40.0;
const ODD: f32 = 14.0;

/// The one of these that can be believed, and how much is left after its price. For each there is given how much speaks for it.
/// `price` is what the message costs, and `fits` whether it fits as the right one should.
pub fn choose<T>(mut all: Vec<(f32, T)>, enough: f32, price: impl Fn(&T) -> Option<f32>, fits: impl Fn(&T) -> f32) -> Option<(T, f32)> {
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let weighed = all.iter().take(WEIGHED).enumerate().filter_map(|(i, (says, t))| Some((i, says - price(t)?)));
    let (mine, quality) = weighed.max_by(|a, b| a.1.total_cmp(&b.1))?;
    // The next one counts without its price: that it is a strange message does not make this one right.
    let next = all.iter().enumerate().find(|(i, _)| *i != mine).map_or(0.0, |(_, (says, _))| says.max(0.0));
    let good = quality >= enough && all[mine].0 - next >= CLEARLY_ABOVE && fits(&all[mine].1) >= AS_IT_SHOULD;
    good.then(|| (all.swap_remove(mine).1, quality))
}

/// What a message from a list costs more than [`super::cost`] says. By chance the most speaks for the strangest ones.
/// None if it is not for sale.
pub fn dearer(word: &Word, m: &texts::Message, memory: &Memory) -> Option<f32> {
    // Some messages have only 10 or 12 bits for a call sign. Many fit, and one that was heard once is easily the wrong one.
    let few_bits = matches!((texts::get(word.0, 74, 3), texts::get(word.0, 71, 3)), (4 | 5, _) | (0, 1));
    let mut names = m.text.split(' ').filter_map(|w| w.strip_prefix('<')?.strip_suffix('>'));
    if few_bits && !names.clone().all(|n| memory.calls.is_familiar(n)) {
        return None;
    }
    let unknown = if names.any(|n| n == "...") { NOBODY_KNOWS } else { 0.0 };
    Some(later::seldom(word, m, memory) + unknown + if m.odd { ODD } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_sign_of_a_few_bits_has_to_be_familiar() {
        let mut memory = Memory::default();
        let mut price = |text: &str, heard: &str| {
            memory.calls.learn(heard);
            let word = super::super::repair::word_of(super::super::repair::with_check(texts::pack(text).unwrap()));
            let m = texts::read(word.0, &memory.calls).unwrap();
            assert_eq!(m.text, text);
            dearer(&word, &m, &memory)
        };
        // Heard once, it may as well be another one with the same number. Heard twice, it is most likely this one.
        assert_eq!(price("<K1ABC> PJ4/G4ABC RR73", "K1ABC"), None);
        assert!(price("<K1ABC> PJ4/G4ABC RR73", "K1ABC").unwrap() < NOBODY_KNOWS);
        // This kind has 22 bits for it, and that is enough.
        assert!(price("<PJ4/G4ABC> K1ABC FN42", "PJ4/G4ABC").unwrap() < NOBODY_KNOWS);
    }

    #[test]
    fn only_what_stands_clearly_above_the_rest() {
        // What speaks for it, what it costs, and how it fits.
        let from = |all: &[(f32, f32, f32)]| {
            let all: Vec<(f32, (f32, f32, f32))> = all.iter().map(|a| (a.0, *a)).collect();
            choose(all, 14.0, |a| (a.1 < 99.0).then_some(a.1), |a| a.2).map(|(a, left)| (a.0, left))
        };
        assert_eq!(from(&[]), None);
        assert_eq!(from(&[(50.0, 30.0, 0.0)]), Some((50.0, 20.0)));
        assert_eq!(from(&[(40.0, 30.0, 0.0)]), None, "not enough");
        assert_eq!(from(&[(30.0, 28.0, 0.0), (50.0, 30.0, 0.0), (43.0, 30.0, 0.0)]), Some((50.0, 20.0)));
        assert_eq!(from(&[(50.0, 30.0, 0.0), (45.0, 30.0, 0.0)]), None, "too close");
        assert_eq!(from(&[(50.0, 30.0, 0.0), (45.0, 70.0, 0.0)]), None, "too close, however strange the other is");
        assert_eq!(from(&[(50.0, 30.0, -6.0)]), None, "the right one would fit better");
        // Known call signs make up for a bit less, as long as it is not the second that is chosen for its price.
        assert_eq!(from(&[(50.0, 45.0, 0.0), (49.0, 14.0, 0.0)]), None);
        assert_eq!(from(&[(50.0, 99.0, 0.0)]), None, "cannot be read");
    }
}
