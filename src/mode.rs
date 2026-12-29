//! The modes, with everything that differs between them: how long a period is, and how a signal looks.
//!
//! Another mode needs a line here in each place, and a decoder behind the seam in [`crate::decoder`].

use serde::{Deserialize, Serialize};

use crate::decoder::RATE;
use crate::time::Ms;

/// How far apart the tones of a slow mode are. On short wave A is usual. On VHF and by the moon a signal gets
/// smeared out, and then a wider kind works better.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wide {
    #[default]
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Mode {
    #[default]
    Ft8,
    Ft4,
    Jt65(Wide),
    Jt9(Wide),
    Jt4(Wide),
    Wspr,
}

impl From<Mode> for String {
    fn from(mode: Mode) -> String {
        mode.name().into()
    }
}

impl TryFrom<String> for Mode {
    type Error = String;

    fn try_from(name: String) -> Result<Mode, String> {
        Mode::from_name(&name).ok_or(format!("there is no mode {name}"))
    }
}

impl Mode {
    /// Each mode once. The slow ones have more than one width, see [`Mode::widths`].
    pub const ALL: [Mode; 6] = [Mode::Ft8, Mode::Ft4, Mode::Jt65(Wide::A), Mode::Jt9(Wide::A), Mode::Jt4(Wide::A), Mode::Wspr];

    /// The ones with a short period.
    pub const QUICK: [Mode; 2] = [Mode::Ft8, Mode::Ft4];

    /// All widths of this mode, the narrowest first. Only itself if it has one.
    pub fn widths(self) -> Vec<Mode> {
        use Wide::*;
        match self {
            Mode::Jt65(_) => [A, B, C].map(Mode::Jt65).into(),
            Mode::Jt9(_) => [A, B, C, D, E, F, G, H].map(Mode::Jt9).into(),
            Mode::Jt4(_) => [A, B, C, D, E, F, G].map(Mode::Jt4).into(),
            _ => vec![self],
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Mode::Ft8 => "FT8",
            Mode::Ft4 => "FT4",
            Mode::Jt65(w) => ["JT65A", "JT65B", "JT65C", "", "", "", "", ""][w as usize],
            Mode::Jt9(w) => ["JT9A", "JT9B", "JT9C", "JT9D", "JT9E", "JT9F", "JT9G", "JT9H"][w as usize],
            Mode::Jt4(w) => ["JT4A", "JT4B", "JT4C", "JT4D", "JT4E", "JT4F", "JT4G", ""][w as usize],
            Mode::Wspr => "WSPR",
        }
    }

    /// The name without the width.
    pub const fn family(self) -> &'static str {
        match self {
            Mode::Jt65(_) => "JT65",
            Mode::Jt9(_) => "JT9",
            Mode::Jt4(_) => "JT4",
            _ => self.name(),
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        let named = |m: &Mode| m.name().eq_ignore_ascii_case(name) || m.family().eq_ignore_ascii_case(name);
        Mode::ALL.into_iter().flat_map(Mode::widths).find(named)
    }

    /// Whether two stations can make a contact in it. WSPR only shows how far a signal goes.
    pub const fn has_contacts(self) -> bool {
        !matches!(self, Mode::Wspr)
    }

    /// The modes with a period of a minute or more.
    pub const fn is_slow(self) -> bool {
        !matches!(self, Mode::Ft8 | Mode::Ft4)
    }

    pub const fn period_ms(self) -> Ms {
        match self {
            Mode::Ft8 => 15_000,
            Mode::Ft4 => 7_500,
            Mode::Jt65(_) | Mode::Jt9(_) | Mode::Jt4(_) => 60_000,
            Mode::Wspr => 120_000,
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
            _ => 1_000,
        }
    }

    /// When to decode, after the start of the period. Late enough for stations that are a second late, early
    /// enough to answer in the next period. In JT65 and JT4 also late enough for the moon: there and back takes
    /// 2.7 seconds.
    pub const fn decode_at(self) -> Ms {
        match self {
            Mode::Ft8 => 14_200,
            Mode::Ft4 => 6_400,
            Mode::Jt65(_) | Mode::Jt9(_) | Mode::Jt4(_) => 52_500,
            Mode::Wspr => 114_500,
        }
    }

    /// When the user is late, a message begins in the middle, up to this long after the start of its period.
    /// The code in it can do without so much.
    pub const fn latest_start(self) -> Ms {
        match self {
            Mode::Ft8 => 4_000,
            Mode::Ft4 => 1_600,
            Mode::Jt65(_) | Mode::Jt9(_) | Mode::Jt4(_) => 10_000,
            Mode::Wspr => 3_000,
        }
    }

    pub const fn symbols(self) -> usize {
        match self {
            Mode::Ft8 => 79,
            Mode::Ft4 => 105,
            Mode::Jt65(_) => 126,
            Mode::Jt9(_) => 85,
            Mode::Jt4(_) => 207,
            Mode::Wspr => 162,
        }
    }

    /// Tones from the lowest to the highest, with the one that JT65 leaves empty.
    pub const fn tones(self) -> usize {
        match self {
            Mode::Ft8 => 8,
            Mode::Ft4 | Mode::Jt4(_) | Mode::Wspr => 4,
            Mode::Jt65(_) => 66,
            Mode::Jt9(_) => 9,
        }
    }

    pub const fn symbol_s(self) -> f64 {
        match self {
            Mode::Ft8 => 0.16,
            Mode::Ft4 => 0.048,
            Mode::Jt65(_) => 4096.0 / 11_025.0,
            Mode::Jt9(_) => 0.576,
            Mode::Jt4(_) => 2520.0 / 11_025.0,
            Mode::Wspr => 8192.0 / 12_000.0,
        }
    }

    /// Distance between two tones, in steps of one divided by the length of a symbol.
    pub const fn apart(self) -> usize {
        match self {
            Mode::Jt65(w) | Mode::Jt9(w) => 1 << w as usize,
            Mode::Jt4(w) => [1, 2, 4, 9, 18, 36, 72, 72][w as usize],
            _ => 1,
        }
    }

    /// Distance between two tones.
    pub const fn tone_hz(self) -> f64 {
        self.apart() as f64 / self.symbol_s()
    }

    /// Bandwidth of the smoothing between tones, times the length of a symbol. None: it steps.
    pub const fn smoothing(self) -> Option<f64> {
        match self {
            Mode::Ft8 => Some(2.0),
            Mode::Ft4 => Some(1.0),
            _ => None,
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

    /// Whether this is the first, third and so on period of an hour. Two stations in contact take turns.
    pub const fn is_even(self, period: Ms) -> bool {
        period.div_euclid(self.period_ms()) % 2 == 0
    }

    /// In the middle of the text of a screen: "15 seconds".
    pub const fn period_text(self) -> &'static str {
        match self {
            Mode::Ft8 => "15 seconds",
            Mode::Ft4 => "7.5 seconds",
            Mode::Jt65(_) | Mode::Jt9(_) | Mode::Jt4(_) => "1 minute",
            Mode::Wspr => "2 minutes",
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
        for m in Mode::ALL.into_iter().flat_map(Mode::widths) {
            let ends = m.starts_ms() + (m.lasts_s() * 1000.0) as Ms;
            assert!(ends < m.decode_at() && m.latest_start() < m.period_ms() / 3, "{m:?}");
            assert_eq!(Mode::from_name(&m.name().to_lowercase()), Some(m));
            assert_eq!(serde_json::to_string(&m).unwrap(), format!("\"{}\"", m.name()));
            assert!(m.wide_hz() < 2010.0 && m.name().starts_with(m.family()));
        }
    }
}
