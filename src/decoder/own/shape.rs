//! What differs between FT8 and FT4. Both carry the same messages with the same repair bits, but the signals look
//! different: FT4 has four tones instead of eight, and changes tone more than three times as fast.
//!
//! Lengths are counted in symbols and frequencies in tones wherever that is possible, so that most of the decoder
//! is the same for both.

use std::sync::LazyLock;

use super::listen::Fading;
use super::repair::{Word, with_check, word_of};
use crate::decoder::RATE;
use crate::mode::Mode;

/// Room for the symbols of every mode.
pub const MOST_SYMBOLS: usize = 103;
/// Samples of a symbol, once a signal is cut out.
pub const SPS: usize = 32;

pub trait Shape: Copy + Send + Sync + 'static {
    const MODE: Mode;
    /// Bits in one symbol, and the tone for each value of them.
    const BITS: usize;
    const GRAY: &'static [usize];
    const TONES: usize = Self::GRAY.len();
    /// All symbols that count: those of the message and those that are always the same.
    const SYMBOLS: usize;
    /// The tones that are the same in every message: where each group starts, and what is in it. When there are
    /// fewer patterns than groups, they come round again.
    const SYNC_AT: &'static [usize];
    const SYNC: &'static [&'static [usize]];
    /// How many different tones there are in those groups.
    const SYNC_TONES: usize;
    /// Whether the search for the exact place hears a whole group as one, instead of tone by tone.
    const TOGETHER: bool;
    /// Where the stretches of 29 message symbols start.
    const DATA_AT: &'static [usize];
    /// Groups of bits in a message.
    const DATA: usize = Self::DATA_AT.len() * STRETCH;
    /// Symbols before the first and after the last that only make the start and the end soft.
    const RAMP: usize;
    /// How soft the change from tone to tone is.
    const SMOOTHING: f64;
    /// Turned over in every message before it is sent, so that a dull message does not give a dull signal.
    fn scramble() -> Word;

    /// Samples in one symbol of the sound.
    const SYMBOL: usize;
    /// The whole band goes through one transform of this length, a bit longer than a period.
    const BAND: usize;
    /// One signal is cut out of that with 32 samples for each symbol.
    const CUT: usize = Self::BAND / Self::SYMBOL * SPS;
    const CUT_RATE: f32 = RATE as f32 * SPS as f32 / Self::SYMBOL as f32;
    /// Samples of a cut before the period is over.
    const CUT_PERIOD: usize = Self::MODE.samples() * SPS / Self::SYMBOL;
    const TONE_HZ: f32 = RATE as f32 / Self::SYMBOL as f32;
    /// Steps of the transform in one tone, and the width of one.
    const TONE_BINS: usize = Self::BAND / Self::SYMBOL;
    const BIN_HZ: f32 = RATE as f32 / Self::BAND as f32;

    /// The first start of a message that is looked for, and how many, in quarters of a symbol.
    const FIRST_START: i32;
    const STARTS: usize;
    /// Fewer symbols than this are not enough to try.
    const LEAST_SYMBOLS: usize;
    /// Exact times and frequencies to try at one place.
    const EXACT: usize;
    /// Of the sync tones, at least this many have to be the strongest at their moment.
    const LEAST_RIGHT: usize;
    /// The thorough way of repairing costs most of the time, so it is only for places that look like a message:
    /// this many right sync tones, and this many bits of information. Trying it everywhere finds hardly anything more.
    const THOROUGH_RIGHT: usize;
    const THOROUGH_INFORMATION: f32;
    /// The same for supposing who the message is for.
    const SUPPOSE_RIGHT: usize;
    /// How many symbols at a time are heard as one.
    const TOGETHERS: [usize; 3];
    /// The same when judging whether a message can be believed.
    const PROOF: &'static [usize];
    /// Someone may choose another message while the first one is being sent. When a signal is clear, with this
    /// many bits of information, but makes no sense, only what comes after these groups of bits is believed.
    const CLEAR: f32 = 80.0;
    const SWITCHED: &'static [usize];
    /// One group of sync tones alone counts for this much less than two or three. Not at all when it is short:
    /// then noise looks like it too often.
    const ALONE: f32;
    /// A place must be this much better than most frequencies are at their best.
    const BETTER: f32;
    const FADINGS: [Fading; 3];
    /// How much the noise of a moment counts that is so many symbols away, and that of the whole message.
    const NOISE_NEAR: &'static [f32];
    const NOISE_ALL: f32;
    /// How far to smooth when a signal is taken out: half the width, in samples of a cut.
    const SMOOTH: [usize; 5];
    /// Call signs count as known for this many periods.
    const KNOWN_PERIODS: i64;
    /// A station from earlier fits every guess of what it says, as far as its own call sign goes. When it calls somebody who was
    /// not heard, the right message is not among the guesses. So this much has to speak for the rest, without the sender, as a
    /// natural logarithm. The second is for a call to the user, because the program answers that by itself. Wrong ones come less
    /// high in FT4, and in FT8 the phase helps, so there it can be stricter.
    const BESIDES_THE_SENDER: f32;
    const TO_ME: f32;
}

/// Message symbols come in stretches of this many.
pub const STRETCH: usize = 29;

#[derive(Clone, Copy)]
pub struct Ft8;

impl Shape for Ft8 {
    const MODE: Mode = Mode::Ft8;
    const BITS: usize = 3;
    const GRAY: &'static [usize] = &[0, 1, 3, 2, 5, 6, 4, 7];
    const SYMBOLS: usize = 79;
    const SYNC_AT: &'static [usize] = &[0, 36, 72];
    const SYNC: &'static [&'static [usize]] = &[&[3, 1, 4, 0, 6, 5, 2]];
    const SYNC_TONES: usize = 7;
    const TOGETHER: bool = false;
    const DATA_AT: &'static [usize] = &[7, 43];
    const RAMP: usize = 0;
    const SMOOTHING: f64 = 2.0;
    fn scramble() -> Word {
        (0, 0)
    }
    const SYMBOL: usize = 1920;
    const BAND: usize = 192_000;
    // From 2.1 seconds before to 3.6 seconds after the start of the period.
    const FIRST_START: i32 = -52;
    const STARTS: usize = 144;
    const LEAST_SYMBOLS: usize = 45;
    const LEAST_RIGHT: usize = 6;
    const THOROUGH_RIGHT: usize = 8;
    const THOROUGH_INFORMATION: f32 = 35.0;
    const EXACT: usize = 4;
    const SUPPOSE_RIGHT: usize = 8;
    const TOGETHERS: [usize; 3] = [1, 2, 3];
    const PROOF: &'static [usize] = &[1];
    const SWITCHED: &'static [usize] = &[8, 16, 24];
    const ALONE: f32 = 0.8;
    const BETTER: f32 = 1.0;
    // Slowly changing, always the same, and fast.
    const FADINGS: [Fading; 3] = [Fading(4.0, 4), Fading(1000.0, 4), Fading(1.0, 2)];
    const NOISE_NEAR: &'static [f32] = &[5.0, 2.0];
    const NOISE_ALL: f32 = 6.0;
    const SMOOTH: [usize; 5] = [14, 24, 40, 70, 120];
    const KNOWN_PERIODS: i64 = 40;
    const BESIDES_THE_SENDER: f32 = 8.0;
    const TO_ME: f32 = 10.0;
}

#[derive(Clone, Copy)]
pub struct Ft4;

impl Shape for Ft4 {
    const MODE: Mode = Mode::Ft4;
    const BITS: usize = 2;
    const GRAY: &'static [usize] = &[0, 1, 3, 2];
    const SYMBOLS: usize = 103;
    const SYNC_AT: &'static [usize] = &[0, 33, 66, 99];
    const SYNC: &'static [&'static [usize]] = &[&[0, 1, 3, 2], &[1, 0, 2, 3], &[2, 3, 1, 0], &[3, 2, 0, 1]];
    const SYNC_TONES: usize = 4;
    const TOGETHER: bool = true;
    const DATA_AT: &'static [usize] = &[4, 37, 70];
    const RAMP: usize = 1;
    const SMOOTHING: f64 = 1.0;
    fn scramble() -> Word {
        static WORD: LazyLock<Word> = LazyLock::new(|| {
            // The first bit counts most, 77 bits in all.
            const BITS: u128 = 0b01001010010111101000100110110100101100001000101001111001010101011011111000101;
            word_of(with_check(BITS.reverse_bits() >> (128 - 77)))
        });
        *WORD
    }
    const SYMBOL: usize = 576;
    const BAND: usize = 92_160;
    // From 0.7 seconds before to 2.2 seconds after the start of the period.
    const FIRST_START: i32 = -58;
    const STARTS: usize = 242;
    const LEAST_SYMBOLS: usize = 60;
    const LEAST_RIGHT: usize = 7;
    const THOROUGH_RIGHT: usize = 8;
    const THOROUGH_INFORMATION: f32 = 12.0;
    const EXACT: usize = 2;
    const SUPPOSE_RIGHT: usize = 9;
    const TOGETHERS: [usize; 3] = [1, 2, 4];
    const PROOF: &'static [usize] = &[1, 2, 4];
    const SWITCHED: &'static [usize] = &[12, 24, 36];
    const ALONE: f32 = 0.0;
    const BETTER: f32 = 0.9;
    const FADINGS: [Fading; 3] = [Fading(13.0, 13), Fading(1000.0, 13), Fading(3.0, 6)];
    const NOISE_NEAR: &'static [f32] = &[4.0, 3.0, 2.0, 1.0];
    const NOISE_ALL: f32 = 30.0;
    const SMOOTH: [usize; 5] = [30, 60, 110, 200, 380];
    const KNOWN_PERIODS: i64 = 80;
    const BESIDES_THE_SENDER: f32 = 7.0;
    const TO_ME: f32 = 7.0;
}

/// Which symbol carries this group of bits.
pub fn symbol_of<S: Shape>(group: usize) -> usize {
    S::DATA_AT[group / STRETCH] + group % STRETCH
}

/// The symbols that are the same in every message, each with its tone.
pub fn sync_of<S: Shape>() -> impl Iterator<Item = (usize, usize)> {
    let group = |(g, at): (usize, &'static usize)| S::SYNC[g % S::SYNC.len()].iter().enumerate().map(move |(n, tone)| (at + n, *tone));
    S::SYNC_AT.iter().enumerate().flat_map(group)
}
