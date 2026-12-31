//! The bottom right: how the clock and the sound are, in numbers.

use eframe::egui::Color32;

use armchaircopy::clock::Verdict;
use armchaircopy::engine::SILENT_DB;

use super::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    Good,
    Wrong,
    /// Nothing to say yet.
    Unknown,
}

impl Light {
    pub fn color(self, c: &Palette) -> Color32 {
        match self {
            Light::Good => c.good_text,
            Light::Wrong => c.warn_text,
            Light::Unknown => c.muted,
        }
    }
}

/// A number without a sign when it comes to nothing.
fn number(n: f32, digits: usize) -> String {
    let text = format!("{n:+.digits$}");
    if text.bytes().any(|b| (b'1'..=b'9').contains(&b)) { text } else { text[1..].into() }
}

/// How much the clock is fast or slow, and whether that is good enough. `far`: the PC whose clock it is, if it is another one.
pub fn clock(fast: Option<f32>, verdict: Verdict, far: Option<&str>) -> (String, Light) {
    let much = |fast: f32| {
        let n = number(fast, if fast.abs() < 10.0 { 1 } else { 0 });
        far.map_or(format!("Clock {n} s"), |name| format!("Clock of {name} {n} s"))
    };
    match (fast, verdict) {
        (Some(fast), Verdict::Good) => (much(fast), Light::Good),
        (Some(fast), Verdict::Off(_)) => (much(fast), Light::Wrong),
        _ => (far.map_or("Clock not checked yet".into(), |name| format!("Clock of {name} is not checked yet")), Light::Unknown),
    }
}

/// How loud the sound is, in dB below the most there can be.
pub fn sound(listening: bool, source: bool, db: Option<f32>) -> (String, Light) {
    match db {
        _ if !listening => ("Not listening".into(), Light::Wrong),
        _ if !source => ("No sound".into(), Light::Wrong),
        None => ("Waiting for sound".into(), Light::Unknown),
        Some(db) if db < SILENT_DB => (format!("The sound is silent ({} dB)", number(db, 0)), Light::Wrong),
        Some(db) if db > -1.0 => (format!("The sound is too loud ({} dB)", number(db, 0)), Light::Wrong),
        Some(db) => (format!("Sound {} dB", number(db, 0)), Light::Good),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use armchaircopy::clock::ClockCheck;

    #[test]
    fn the_clock_in_numbers() {
        let says = |fast: Option<f32>, far| {
            let mut c = ClockCheck::default();
            if let Some(f) = fast {
                c.server_says(1000, f);
            }
            let (text, light) = clock(c.fast(2000), c.verdict(2000), far);
            // The number is only green when the program finds the clock good enough to send.
            assert_eq!(light == Light::Good, c.verdict(2000) == Verdict::Good);
            (text, light)
        };
        let is = |text: &str, light| (text.to_string(), light);
        assert_eq!(says(None, None), is("Clock not checked yet", Light::Unknown));
        assert_eq!(says(Some(0.12), None), is("Clock +0.1 s", Light::Good));
        assert_eq!(says(Some(-0.31), None), is("Clock -0.3 s", Light::Good));
        assert_eq!(says(Some(-0.02), None), is("Clock 0.0 s", Light::Good));
        assert_eq!(says(Some(1.38), None), is("Clock +1.4 s", Light::Wrong));
        assert_eq!(says(Some(-3600.0), None), is("Clock -3600 s", Light::Wrong));
        assert_eq!(says(Some(0.12), Some("RADIO-PC")), is("Clock of RADIO-PC +0.1 s", Light::Good));
        assert_eq!(says(None, Some("RADIO-PC")), is("Clock of RADIO-PC is not checked yet", Light::Unknown));
    }

    #[test]
    fn the_sound_in_numbers() {
        let is = |text: &str, light| (text.to_string(), light);
        assert_eq!(sound(false, true, Some(-18.0)), is("Not listening", Light::Wrong));
        assert_eq!(sound(true, false, None), is("No sound", Light::Wrong));
        assert_eq!(sound(true, true, None), is("Waiting for sound", Light::Unknown));
        assert_eq!(sound(true, true, Some(-18.4)), is("Sound -18 dB", Light::Good));
        assert_eq!(sound(true, true, Some(SILENT_DB)), is("Sound -75 dB", Light::Good));
        assert_eq!(sound(true, true, Some(-90.0)), is("The sound is silent (-90 dB)", Light::Wrong));
        assert_eq!(sound(true, true, Some(-0.2)), is("The sound is too loud (0 dB)", Light::Wrong));
    }
}
