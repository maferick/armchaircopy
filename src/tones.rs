//! From a message to the sound that a transmitter sends.
//!
//! FT8 sends 79 symbols of 0.16 s, each one of eight tones 6.25 Hz apart. The frequency glides from tone
//! to tone along a smoothed step (a Gaussian with a bandwidth of twice the symbol rate), so that the signal
//! stays narrow. Written from the description in QEX, "The FT4 and FT8 Communication Protocols".

use std::f64::consts::{LN_2, PI, TAU};

use crate::decoder::tones_of;

pub const TONE_HZ: f64 = 6.25;
const SYMBOL_S: f64 = 0.16;
/// Bandwidth of the smoothing, times the length of a symbol.
const BT: f64 = 2.0;
/// How long a transmission takes.
pub const LASTS_S: f64 = 79.0 * SYMBOL_S;

/// Close to the exact error function: off by at most 1.2e-7.
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.5 * x.abs());
    const C: [f64; 10] = [
        -1.26551223, 1.00002368, 0.37409196, 0.09678418, -0.18628806, 0.27886807, -1.13520398, 1.48851587, -0.82215223,
        0.17087277,
    ];
    let sum = C.iter().rev().fold(0.0, |sum, c| sum * t + c);
    let tail = t * (-x * x + sum).exp();
    if x >= 0.0 { 1.0 - tail } else { tail - 1.0 }
}

/// How much of a symbol's tone counts at `t` symbols from its middle.
fn pulse(t: f64) -> f64 {
    let k = PI * (2.0 / LN_2).sqrt() * BT;
    (erf(k * (t + 0.5)) - erf(k * (t - 0.5))) / 2.0
}

/// The sound of a message, between -1 and 1, with `hz` as its lowest tone. None if FT8 cannot carry the
/// text as it is written.
pub fn sound_of(text: &str, hz: f64, rate: u32) -> Option<Vec<f32>> {
    let tones = tones_of(text)?;
    let symbol = SYMBOL_S * rate as f64;
    let n = (symbol * tones.len() as f64).round() as usize;
    // The first and last symbol go on outside, so that the frequency does not move at the ends.
    let tone = |i: isize| tones[i.clamp(0, tones.len() as isize - 1) as usize] as f64;
    let ramp = symbol / 8.0;
    let mut phase = 0f64;
    let out = (0..n).map(|i| {
        let at = i as f64 / symbol;
        let near = at.floor() as isize;
        let shift: f64 = (near - 1..=near + 1).map(|s| tone(s) * pulse(at - s as f64 - 0.5)).sum();
        // It fades in and out over an eighth of a symbol, against clicks.
        let edge = (i as f64).min((n - 1 - i) as f64) / ramp;
        let volume = if edge < 1.0 { (1.0 - (PI * edge).cos()) / 2.0 } else { 1.0 };
        let s = phase.sin() * volume;
        phase = (phase + TAU * (hz + shift * TONE_HZ) / rate as f64) % TAU;
        s as f32
    });
    Some(out.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pulses_of_neighbours_add_up_to_one() {
        for i in 0..100 {
            let t = i as f64 / 100.0 - 0.5;
            let sum: f64 = (-2..=2).map(|s| pulse(t - s as f64)).sum();
            assert!((sum - 1.0).abs() < 1e-5, "{t}: {sum}");
        }
        assert!((erf(0.5) - 0.5204998778).abs() < 1e-6);
    }

    #[test]
    fn length_and_volume() {
        let s = sound_of("CQ K1ABC FN42", 1500.0, 48_000).unwrap();
        assert_eq!(s.len(), (LASTS_S * 48_000.0).round() as usize);
        assert!(s[0] == 0.0 && s.iter().all(|v| v.abs() <= 1.0) && s.iter().any(|v| *v > 0.99));
    }
}
