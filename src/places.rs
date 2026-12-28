//! Bands, and where on them each mode is usual.

use serde::{Deserialize, Serialize};

use crate::mode::Mode;

/// Every band with its edges in kHz.
const BANDS: [(&str, f64, f64); 18] = [
    ("2200m", 135.7, 137.8),
    ("630m", 472.0, 479.0),
    ("160m", 1800.0, 2000.0),
    ("80m", 3500.0, 4000.0),
    ("60m", 5250.0, 5450.0),
    ("40m", 7000.0, 7300.0),
    ("30m", 10100.0, 10150.0),
    ("20m", 14000.0, 14350.0),
    ("17m", 18068.0, 18168.0),
    ("15m", 21000.0, 21450.0),
    ("12m", 24890.0, 24990.0),
    ("10m", 28000.0, 29700.0),
    ("6m", 50000.0, 54000.0),
    ("4m", 70000.0, 71000.0),
    ("2m", 144000.0, 148000.0),
    ("1.25m", 222000.0, 225000.0),
    ("70cm", 420000.0, 450000.0),
    ("23cm", 1240000.0, 1300000.0),
];

pub fn band_of(hz: u64) -> Option<&'static str> {
    let khz = hz as f64 / 1000.0;
    BANDS.iter().find(|(_, from, to)| (*from..=*to).contains(&khz)).map(|(b, ..)| *b)
}

pub fn bands() -> impl Iterator<Item = &'static str> {
    BANDS.iter().map(|(b, ..)| *b)
}

/// The parts of the world with their own band plans.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    /// All regions.
    All,
    /// Europe, Africa, the Middle East and northern Asia.
    #[default]
    One,
    /// The Americas.
    Two,
    /// The rest of Asia, and Oceania.
    Three,
}

impl Region {
    pub const ALL: [(Region, &'static str); 4] = [
        (Region::One, "1: Europe, Africa"),
        (Region::Two, "2: the Americas"),
        (Region::Three, "3: Asia, Oceania"),
        (Region::All, "Show all"),
    ];
}

/// A frequency that the radio can be set to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub mode: Mode,
    pub hz: u64,
    #[serde(default = "everywhere")]
    pub region: Region,
    /// The one to go to, when a band has several.
    #[serde(default)]
    pub main: bool,
    #[serde(default)]
    pub note: String,
}

fn everywhere() -> Region {
    Region::All
}

/// What most of the world uses.
pub fn usual() -> Vec<Place> {
    let ft8: [(u64, Region); 14] = [
        (1840, Region::All),
        (3573, Region::All),
        (5357, Region::All),
        (7074, Region::All),
        (10136, Region::All),
        (14074, Region::All),
        (18100, Region::All),
        (21074, Region::All),
        (24915, Region::All),
        (28074, Region::All),
        (50313, Region::All),
        (50323, Region::All),
        (70154, Region::One),
        (144174, Region::All),
    ];
    let ft4: [(f64, Region); 11] = [
        (3575.0, Region::All),
        (3568.0, Region::Three),
        (7047.5, Region::All),
        (10140.0, Region::All),
        (14080.0, Region::All),
        (18104.0, Region::All),
        (21140.0, Region::All),
        (24919.0, Region::All),
        (28180.0, Region::All),
        (50318.0, Region::All),
        (144170.0, Region::All),
    ];
    let place = |mode, khz: f64, region| Place { mode, hz: (khz * 1000.0).round() as u64, region, main: khz == 50313.0, note: String::new() };
    let mut all: Vec<Place> = ft8.into_iter().map(|(k, r)| place(Mode::Ft8, k as f64, r)).collect();
    all.extend(ft4.into_iter().map(|(k, r)| place(Mode::Ft4, k, r)));
    sort(&mut all);
    all
}

/// First FT8 and then FT4, each from low to high.
pub fn sort(all: &mut [Place]) {
    all.sort_by_key(|p| (p.mode != Mode::Ft8, p.hz));
}

/// The places of a mode in a part of the world, from low to high.
pub fn of(all: &[Place], mode: Mode, region: Region) -> Vec<&Place> {
    let here = |p: &&Place| p.mode == mode && (p.region == Region::All || region == Region::All || p.region == region);
    let mut out: Vec<&Place> = all.iter().filter(here).collect();
    out.sort_by_key(|p| p.hz);
    out
}

/// Where to go on a band: the main place, or else the first.
pub fn on_band(all: &[Place], mode: Mode, region: Region, band: &str) -> Option<u64> {
    let there: Vec<&Place> = of(all, mode, region).into_iter().filter(|p| band_of(p.hz) == Some(band)).collect();
    there.iter().find(|p| p.main).or(there.first()).map(|p| p.hz)
}

/// Whether nearly everybody who uses this mode is somewhere else.
pub fn is_unusual(all: &[Place], mode: Mode, hz: u64) -> bool {
    !all.iter().any(|p| p.mode == mode && p.hz.abs_diff(hz) <= 500)
}

/// Reads what somebody types instead of a frequency: a band, or "165k" for that many kHz above the whole MHz of now.
pub fn read_short(text: &str, now: u64, on_band: impl Fn(&str) -> Option<u64>) -> Option<u64> {
    let text = text.trim().to_lowercase();
    if let Some(khz) = text.strip_suffix('k').and_then(|t| t.trim().parse::<f64>().ok()).filter(|k| (0.0..1000.0).contains(k)) {
        return Some(now / 1_000_000 * 1_000_000 + (khz * 1000.0).round() as u64);
    }
    on_band(&text).or_else(|| read_frequency(&text))
}

/// Reads what somebody types: "14.074", "14074" or "14074000".
pub fn read_frequency(text: &str) -> Option<u64> {
    let n: f64 = text.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == ' ').replace(',', ".").parse().ok()?;
    let hz = match n {
        n if n < 1300.0 => n * 1e6,
        n if n < 1_300_000.0 => n * 1e3,
        n => n,
    };
    (hz.is_finite() && (100_000.0..=1_300_000_000.0).contains(&hz)).then_some(hz.round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_on_a_band() {
        let all = usual();
        for p in &all {
            assert!(band_of(p.hz).is_some() && !is_unusual(&all, p.mode, p.hz), "{p:?}");
        }
        assert_eq!(on_band(&all, Mode::Ft8, Region::One, "6m"), Some(50_313_000));
        assert_eq!(on_band(&all, Mode::Ft4, Region::One, "80m"), Some(3_575_000));
        assert_eq!(on_band(&all, Mode::Ft8, Region::Two, "4m"), None);
        assert_eq!((band_of(14_200_000), is_unusual(&all, Mode::Ft8, 14_200_000)), (Some("20m"), true));
        assert!(is_unusual(&all, Mode::Ft8, 14_080_000) && !is_unusual(&all, Mode::Ft4, 14_080_000));
        assert_eq!(band_of(15_000_000), None);
    }

    #[test]
    fn frequencies_as_people_type_them() {
        for (text, hz) in [("14.074", 14_074_000), ("14,074 MHz", 14_074_000), ("14074", 14_074_000), ("14074500", 14_074_500), ("144.174", 144_174_000)] {
            assert_eq!(read_frequency(text), Some(hz), "{text}");
        }
        assert_eq!((read_frequency("abc"), read_frequency("0"), read_frequency("NaN")), (None, None, None));
        let short = |t| read_short(t, 10_368_100_000, |b| (b == "20m").then_some(14_074_000));
        assert_eq!((short("165k"), short("20m "), short("7.074")), (Some(10_368_165_000), Some(14_074_000), Some(7_074_000)));
    }
}
