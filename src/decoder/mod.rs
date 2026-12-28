//! The seam between the program and its decoder.
//!
//! The sound of one period goes in, a list of messages comes out. The rest of the program knows nothing
//! else about decoding, so another decoder only has to provide [`Decoder`] and be named in [`best`].

mod ft8lib;

pub use ft8lib::{Ft8Lib, tones_of};

/// Samples per second that a decoder gets.
pub const RATE: u32 = 12_000;
/// Samples in one period of 15 seconds.
pub const PERIOD: usize = 15 * RATE as usize;
/// A transmission starts half a second into the period.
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

pub trait Decoder: Send {
    /// What the settings screen calls it.
    fn name(&self) -> &str;

    /// `sound` is exactly [`PERIOD`] samples at [`RATE`], mono, between -1 and 1. The first sample is the
    /// start of the period by the clock of this PC. Sound that has not come yet, or got lost, is zero:
    /// normally the last 0.8 seconds, because the answer has to go out at the start of the next period.
    ///
    /// Called once for every period, in order, on a thread of its own. It may keep what it learns, such as
    /// call signs, for later periods. The answer should be there within half a second.
    fn decode(&mut self, sound: &[f32]) -> Vec<Decode>;
}

/// The decoder that the program uses.
pub fn best() -> Box<dyn Decoder> {
    Box::new(Ft8Lib::new())
}
