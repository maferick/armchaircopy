//! The modes, with everything that differs between them: how long a period is, and how a signal looks.
//!
//! Another mode needs a line here in each place, and a decoder behind the seam in [`crate::decoder`].

use serde::{Deserialize, Serialize};

use crate::decoder::RATE;
use crate::time::Ms;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    #[serde(rename = "FT8")]
    Ft8,
    #[serde(rename = "FT4")]
    Ft4,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Ft8, Mode::Ft4];

    pub const fn name(self) -> &'static str {
        match self {
            Mode::Ft8 => "FT8",
            Mode::Ft4 => "FT4",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(name))
    }

    pub const fn period_ms(self) -> Ms {
        match self {
            Mode::Ft8 => 15_000,
            Mode::Ft4 => 7_500,
        }
    }

    /// Samples in one period, at the rate of the decoder.
    pub const fn samples(self) -> usize {
        self.period_ms() as usize * RATE as usize / 1000
    }

    /// A message starts so long after the start of its period.
    pub const fn starts_ms(self) -> Ms {
        match self {
            Mode::Ft8 => 500,
            Mode::Ft4 => 300,
        }
    }

    /// When to decode, after the start of the period. Late enough for stations that are a second late, early
    /// enough to answer in the next period.
    pub const fn decode_at(self) -> Ms {
        match self {
            Mode::Ft8 => 14_200,
            Mode::Ft4 => 6_400,
        }
    }

    /// When the user is late, a message begins in the middle, up to this long after the start of its period.
    /// The code in it can do without so much.
    pub const fn latest_start(self) -> Ms {
        match self {
            Mode::Ft8 => 4_000,
            Mode::Ft4 => 1_600,
        }
    }

    pub const fn symbols(self) -> usize {
        match self {
            Mode::Ft8 => 79,
            Mode::Ft4 => 105,
        }
    }

    pub const fn tones(self) -> usize {
        match self {
            Mode::Ft8 => 8,
            Mode::Ft4 => 4,
        }
    }

    pub const fn symbol_s(self) -> f64 {
        match self {
            Mode::Ft8 => 0.16,
            Mode::Ft4 => 0.048,
        }
    }

    /// Distance between two tones.
    pub const fn tone_hz(self) -> f64 {
        1.0 / self.symbol_s()
    }

    /// Bandwidth of the smoothing between tones, times the length of a symbol.
    pub const fn smoothing(self) -> f64 {
        match self {
            Mode::Ft8 => 2.0,
            Mode::Ft4 => 1.0,
        }
    }

    /// What a signal takes in the waterfall.
    pub const fn wide_hz(self) -> f32 {
        self.tones() as f32 * self.tone_hz() as f32
    }

    /// How long a transmission takes.
    pub const fn lasts_s(self) -> f64 {
        self.symbols() as f64 * self.symbol_s()
    }

    /// Start of the period that this moment is in.
    pub const fn period_of(self, at: Ms) -> Ms {
        at.div_euclid(self.period_ms()) * self.period_ms()
    }

    /// Whether this is the first, third and so on period of a minute. Two stations in contact take turns.
    pub const fn is_even(self, period: Ms) -> bool {
        period.div_euclid(self.period_ms()) % 2 == 0
    }

    /// In the middle of the text of a screen: "15 seconds".
    pub const fn period_text(self) -> &'static str {
        match self {
            Mode::Ft8 => "15 seconds",
            Mode::Ft4 => "7.5 seconds",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse;

    #[test]
    fn periods() {
        let at = parse("20261228", "140530").unwrap();
        assert_eq!((Mode::Ft8.period_of(at + 14_999), Mode::Ft8.period_of(at - 1)), (at, at - 15_000));
        assert!(Mode::Ft8.is_even(at) && !Mode::Ft8.is_even(at + 15_000));
        assert_eq!(Mode::Ft4.period_of(at + 7_600), at + 7_500);
        assert!(Mode::Ft4.is_even(at) && !Mode::Ft4.is_even(at + 7_500) && Mode::Ft4.is_even(at + 15_000));
    }

    #[test]
    fn a_message_fits_in_its_period() {
        for m in Mode::ALL {
            let ends = m.starts_ms() + (m.lasts_s() * 1000.0) as Ms;
            assert!(ends < m.decode_at() && m.latest_start() < m.period_ms() / 3, "{m:?}");
            assert_eq!(Mode::from_name(&m.name().to_lowercase()), Some(m));
            assert_eq!(serde_json::to_string(&m).unwrap(), format!("\"{}\"", m.name()));
        }
    }
}
