//! The seam between the program and its decoder.
//!
//! The sound of one period goes in, a list of messages comes out. The rest of the program knows nothing
//! else about decoding, so another decoder only has to provide [`Decoder`] and be named in [`best`]. The same
//! goes for another mode: see [`crate::mode`].

mod ft8lib;

pub use ft8lib::{Ft8Lib, tones_of};

use serde::{Deserialize, Serialize};

use crate::mode::Mode;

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
    /// an answer that is too weak otherwise. ft8_lib does not.
    pub me: String,
    pub them: Option<String>,
}

impl Default for Ask {
    fn default() -> Self {
        Ask { mode: Mode::Ft8, depth: Depth::Normal, from_hz: 100.0, to_hz: 3100.0, me: String::new(), them: None }
    }
}

pub trait Decoder: Send {
    /// What the settings screen calls it.
    fn name(&self) -> &str;

    /// Which modes it can read.
    fn modes(&self) -> &[Mode];

    /// `sound` is exactly one period of the mode at [`RATE`], mono, between -1 and 1. The first sample is the
    /// start of the period by the clock of this PC. Sound that has not come yet, or got lost, is zero:
    /// normally the last second, because the answer has to go out at the start of the next period.
    ///
    /// Called once for every period, in order, on a thread of its own. It may keep what it learns, such as
    /// call signs, for later periods. The answer should be there within half a second.
    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode>;
}

/// The decoder that the program uses.
pub fn best() -> Box<dyn Decoder> {
    Box::new(Ft8Lib::new())
}
