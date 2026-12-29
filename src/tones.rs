//! From a message to the sound that a transmitter sends.
//!
//! FT8 sends 79 symbols of 0.16 s, each one of eight tones 6.25 Hz apart. FT4 sends 105 symbols of 0.048 s in
//! four tones. The frequency glides from tone to tone along a smoothed step (a Gaussian), so that the signal
//! stays narrow. Written from the description in QEX, "The FT4 and FT8 Communication Protocols".
//! The slow modes step from tone to tone.

use std::f64::consts::{LN_2, PI, TAU};

use crate::decoder::tones_of;
use crate::mode::Mode;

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

/// How much of a symbol's tone counts at `t` symbols from its middle, with a smoothing of `bt`.
fn pulse(t: f64, bt: f64) -> f64 {
    let k = PI * (2.0 / LN_2).sqrt() * bt;
    (erf(k * (t + 0.5)) - erf(k * (t - 0.5))) / 2.0
}

/// The sound of a message, between -1 and 1, with `hz` as its lowest tone. None if the mode cannot carry the
/// text as it is written.
pub fn sound_of(mode: Mode, text: &str, hz: f64, rate: u32) -> Option<Vec<f32>> {
    let tones = tones_of(mode, text)?;
    let symbol = mode.symbol_s() * rate as f64;
    let n = (symbol * tones.len() as f64).round() as usize;
    // The first and last symbol go on outside, so that the frequency does not move at the ends.
    let tone = |i: isize| tones[i.clamp(0, tones.len() as isize - 1) as usize] as f64;
    let ramp = symbol / 8.0;
    let mut phase = 0f64;
    let out = (0..n).map(|i| {
        let at = i as f64 / symbol;
        let near = at.floor() as isize;
        let shift: f64 = match mode.smoothing() {
            Some(bt) => (near - 1..=near + 1).map(|s| tone(s) * pulse(at - s as f64 - 0.5, bt)).sum(),
            None => tone(near),
        };
        // It fades in and out over an eighth of a symbol, against clicks.
        let edge = (i as f64).min((n - 1 - i) as f64) / ramp;
        let volume = if edge < 1.0 { (1.0 - (PI * edge).cos()) / 2.0 } else { 1.0 };
        let s = phase.sin() * volume;
        phase = (phase + TAU * (hz + shift * mode.tone_hz()) / rate as f64) % TAU;
        s as f32
    });
    Some(out.collect())
}

/// Dots and dashes, by the international table.
const MORSE: [(char, &str); 37] = [
    ('A', ".-"), ('B', "-..."), ('C', "-.-."), ('D', "-.."), ('E', "."), ('F', "..-."), ('G', "--."), ('H', "...."),
    ('I', ".."), ('J', ".---"), ('K', "-.-"), ('L', ".-.."), ('M', "--"), ('N', "-."), ('O', "---"), ('P', ".--."),
    ('Q', "--.-"), ('R', ".-."), ('S', "..."), ('T', "-"), ('U', "..-"), ('V', "...-"), ('W', ".--"), ('X', "-..-"),
    ('Y', "-.--"), ('Z', "--.."), ('0', "-----"), ('1', ".----"), ('2', "..---"), ('3', "...--"), ('4', "....-"),
    ('5', "....."), ('6', "-...."), ('7', "--..."), ('8', "---.."), ('9', "----."), ('/', "-..-."),
];

/// A tone that is on and off, with soft edges.
fn keyed(parts: &[(bool, f64)], hz: f64, rate: u32) -> Vec<f32> {
    let ramp = 0.005 * rate as f64;
    let mut out = vec![];
    for (on, seconds) in parts {
        let n = (seconds * rate as f64).round() as usize;
        for i in 0..n {
            let edge = (i as f64).min((n - 1 - i) as f64) / ramp;
            let volume = if edge < 1.0 { (1.0 - (PI * edge).cos()) / 2.0 } else { 1.0 };
            let phase = (out.len() as f64 * hz / rate as f64).fract() * TAU;
            out.push(if *on { (phase.sin() * volume) as f32 } else { 0.0 });
        }
    }
    out
}

/// A text in Morse, at 25 words a minute. Characters that Morse does not have are left out.
pub fn morse(text: &str, hz: f64, rate: u32) -> Vec<f32> {
    const DOT: f64 = 0.048;
    let mut parts = vec![];
    for c in text.to_uppercase().chars() {
        let Some((_, code)) = MORSE.iter().find(|(m, _)| *m == c) else { continue };
        for mark in code.chars() {
            parts.extend([(true, if mark == '-' { 3.0 * DOT } else { DOT }), (false, DOT)]);
        }
        parts.push((false, 2.0 * DOT));
    }
    keyed(&parts, hz, rate)
}

/// One steady tone, for tuning.
pub fn steady(seconds: f64, hz: f64, rate: u32) -> Vec<f32> {
    keyed(&[(true, seconds)], hz, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pulses_of_neighbours_add_up_to_one() {
        for (i, bt) in (0..100).flat_map(|i| [2.0, 1.0].map(|bt| (i, bt))) {
            let t = i as f64 / 100.0 - 0.5;
            let sum: f64 = (-2..=2).map(|s| pulse(t - s as f64, bt)).sum();
            assert!((sum - 1.0).abs() < 1e-5, "{t}: {sum}");
        }
        assert!((erf(0.5) - 0.5204998778).abs() < 1e-6);
    }

    #[test]
    fn length_and_volume() {
        for mode in Mode::ALL {
            let text = if mode.has_contacts() { "CQ K1ABC FN42" } else { "K1ABC FN42 37" };
            let s = sound_of(mode, text, 1500.0, 48_000).unwrap();
            assert_eq!(s.len(), (mode.lasts_s() * 48_000.0).round() as usize);
            assert!(s[0] == 0.0 && s.iter().all(|v| v.abs() <= 1.0) && s.iter().any(|v| *v > 0.99));
        }
    }

    #[test]
    fn a_call_sign_in_morse() {
        // PARIS and the space after it take 50 dots, 4 of which are not made here.
        let s = morse("paris", 700.0, 48_000);
        assert_eq!(s.len(), (46.0 * 0.048 * 48_000.0) as usize);
        assert!(morse("PA0BWL", 700.0, 48_000).len() < 6 * 48_000 && morse("é", 700.0, 48_000).is_empty());
        assert_eq!(steady(2.0, 1500.0, 48_000).len(), 96_000);
    }
}
