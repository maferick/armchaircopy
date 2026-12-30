//! The seam between the program and its decoder.
//!
//! The sound of one period goes in, a list of messages comes out. The rest of the program knows nothing
//! else about decoding, so another decoder only has to provide [`Decoder`] and be named in [`best`]. The same
//! goes for another mode: see [`crate::mode`].
//!
//! The second, later look at a period has a seam of its own, [`LookAgain`], and is named in [`best_again`].

mod ft8lib;
mod own;
mod slow;

pub use ft8lib::Ft8Lib;
pub use own::{Deeper, Late, Own, Rest, calm_down};
pub use slow::Slow;

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::mode::Mode;
use crate::time::Ms;

/// Samples per second that a decoder gets.
pub const RATE: u32 = 12_000;
/// The lateness of a message is counted from here, in seconds after the start of the period.
pub const STARTS_AT: f32 = 0.5;

/// One message that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Decode {
    pub text: String,
    /// How much later than half a second into the period it began, in seconds. Negative: earlier.
    pub dt: f32,
    /// Audio frequency of its lowest tone.
    pub hz: f32,
    /// Strength in dB, against the noise in a band of 2500 Hz, as usual for FT8.
    pub snr: f32,
}

/// How much work to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Depth {
    Fast,
    Normal,
    #[default]
    Deep,
}

/// What the program wants to know about a period.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub mode: Mode,
    pub depth: Depth,
    /// Where to look: from the lowest to the highest frequency.
    pub from_hz: f32,
    pub to_hz: f32,
    /// The call sign of this station, and of the one it is in contact with. A decoder can use them to read
    /// an answer that is too weak otherwise. ft8_lib does not, our own does.
    pub me: String,
    pub them: Option<String>,
    /// The start of the period. None if the sound is not that of one period, or not of now: then it has nothing
    /// to do with the periods before it.
    pub when: Option<Ms>,
    /// The user is in a contest or with an expedition, so the messages of those are no surprise.
    pub special: bool,
    /// Keep what is left of the period for a second look, see [`LookAgain`].
    pub deeper: bool,
}

impl Default for Ask {
    fn default() -> Self {
        Ask { mode: Mode::Ft8, depth: Depth::Normal, from_hz: 100.0, to_hz: 3100.0, me: String::new(), them: None, when: None, special: false, deeper: false }
    }
}

/// A sample louder than this is a fault of the sound card. The loudest real one is 1.
const TOO_LOUD: f32 = 1e9;
/// Near half of [`RATE`] there is no sound any more.
const HIGHEST_HZ: f32 = 5900.0;

/// The sound as a decoder can use it: samples that are no number, or far too loud, are silence. None if it is not one period
/// of this mode, or if no signal fits between these frequencies: then there is nothing to find. Also what to look for, in frequencies that exist.
fn usable<'a>(sound: &'a [f32], ask: &Ask) -> Option<(Cow<'a, [f32]>, Ask)> {
    let fits = sound.len() == ask.mode.samples() && ask.from_hz < ask.to_hz && ask.from_hz + ask.mode.wide_hz() < HIGHEST_HZ;
    let fine = |s: &f32| s.abs() < TOO_LOUD;
    let sound = || if sound.iter().all(fine) { sound.into() } else { sound.iter().map(|s| if fine(s) { *s } else { 0.0 }).collect() };
    fits.then(|| (sound(), Ask { from_hz: ask.from_hz.max(0.0), to_hz: ask.to_hz.min(HIGHEST_HZ), ..ask.clone() }))
}

pub trait Decoder: Send {
    /// Which modes it can read.
    fn modes(&self) -> &[Mode];

    /// `sound` is exactly one period of the mode at [`RATE`], mono, between -1 and 1. In anything else it finds nothing. The first sample is the
    /// start of the period by the clock of this PC. Sound that has not come yet, or got lost, is zero:
    /// normally the last second, because the answer has to go out at the start of the next period.
    ///
    /// Called for every period, in order, on a thread of its own, and once more for the last one if the user
    /// asks for that. It may keep what it learns, such as call signs, for later periods. The answer should be
    /// there before the period is over, which is within 0.8 seconds in FT8 and 7 in the slow modes.
    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode>;

    /// What is left of the last period, when [`Ask::deeper`] asked for that and the mode has it.
    fn rest(&mut self) -> Option<Rest> {
        None
    }

    /// Forgets what it learned from earlier periods.
    fn forget(&mut self) {}
}

/// Looks at a period once more, when its ordinary messages are on the screen already.
///
/// It gets a thread of its own that everything else goes before. When the next period has to be decoded, or when it
/// takes too long, `stop` says so. It should be ready soon then, because it cannot take the next period before.
pub trait LookAgain: Send {
    /// Gives messages to `say` as soon as it has them, the likeliest first: what was given stays, also when it is
    /// stopped. Each message only once, and none that the ordinary look found. Gives whether it came to the end.
    fn look(&mut self, rest: Rest, stop: &(dyn Fn() -> bool + Sync), say: &mut dyn FnMut(Vec<Late>)) -> bool;

    /// Forgets what it learned from earlier periods.
    fn forget(&mut self);

    /// The same, for who can wait: everything together.
    fn all(&mut self, rest: Rest, stop: &(dyn Fn() -> bool + Sync)) -> (Vec<Late>, bool) {
        let mut all = vec![];
        let whole = self.look(rest, stop, &mut |l| all.extend(l));
        (all, whole)
    }
}

/// What the program uses for the second look.
pub fn best_again() -> Box<dyn LookAgain> {
    Box::new(Deeper::new())
}

/// Each mode goes to the decoder that reads it best.
struct Best {
    quick: Own,
    slow: Slow,
}

impl Decoder for Best {
    fn modes(&self) -> &[Mode] {
        &Mode::ALL
    }

    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode> {
        if ask.mode.is_slow() { self.slow.decode(sound, ask) } else { self.quick.decode(sound, ask) }
    }

    fn rest(&mut self) -> Option<Rest> {
        self.quick.rest()
    }

    fn forget(&mut self) {
        self.quick.forget();
        self.slow.forget();
    }
}

/// The decoder that the program uses.
pub fn best() -> Box<dyn Decoder> {
    Box::new(Best { quick: Own::new(), slow: Slow::new() })
}

/// The tones of a text. None if the mode cannot carry it exactly as it is written.
pub fn tones_of(mode: Mode, text: &str) -> Option<Vec<usize>> {
    if mode.is_slow() { slow::tones_of(mode, text) } else { ft8lib::tones_of(mode, text).map(|t| t.into_iter().map(usize::from).collect()) }
}
