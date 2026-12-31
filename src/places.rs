//! Bands, and where on them each mode is usual.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::mode::{Mode, Wide};
use crate::time::{Ms, moment, read_moment};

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

/// The highest frequency that can be typed.
pub const HIGHEST_HZ: u64 = 1_300_000_000;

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
    /// Only shown between these moments, as for an expedition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Ms>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
}

impl Place {
    pub fn new(mode: Mode, hz: u64) -> Place {
        Place { mode, hz, region: Region::All, main: false, note: String::new(), from: None, until: None }
    }

    pub fn is_open(&self, now: Ms) -> bool {
        self.from.is_none_or(|f| f <= now) && self.until.is_none_or(|u| now < u)
    }
}

fn everywhere() -> Region {
    Region::All
}

/// What most of the world uses. The list was read in `FrequencyList.cpp` of WSJT-X. Nearly all of it is
/// published too, by the makers or in the band plans of amateur radio bodies: `docs/for-builders.md` says where.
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
    // The slow modes. On the higher bands they are used for contacts by the moon.
    let jt65: [(f64, Region); 16] = [
        (1838.0, Region::All),
        (3570.0, Region::All),
        (7076.0, Region::All),
        (10138.0, Region::All),
        (14076.0, Region::All),
        (18102.0, Region::All),
        (21076.0, Region::All),
        (24917.0, Region::All),
        (28076.0, Region::All),
        (50276.0, Region::Two),
        (50276.0, Region::Three),
        (50310.0, Region::All),
        (70102.0, Region::One),
        (144120.0, Region::All),
        (432065.0, Region::All),
        (1296065.0, Region::All),
    ];
    let jt9: [(f64, Region); 13] = [
        (136.0, Region::All),
        (474.2, Region::All),
        (1839.0, Region::All),
        (3572.0, Region::All),
        (7078.0, Region::All),
        (10140.0, Region::All),
        (14078.0, Region::All),
        (18104.0, Region::All),
        (21078.0, Region::All),
        (24919.0, Region::All),
        (28078.0, Region::All),
        (50312.0, Region::All),
        (70104.0, Region::One),
    ];
    // JT4 is for bands above these. What stands here is where JT65 is used for the same.
    let jt4: [(f64, Region); 2] = [(432065.0, Region::All), (1296065.0, Region::All)];
    let wspr: [(f64, Region); 17] = [
        (136.0, Region::All),
        (474.2, Region::All),
        (1836.6, Region::All),
        (3568.6, Region::All),
        (7038.6, Region::All),
        (10138.7, Region::All),
        (14095.6, Region::All),
        (18104.6, Region::All),
        (21094.6, Region::All),
        (24924.6, Region::All),
        (28124.6, Region::All),
        (50293.0, Region::Two),
        (50293.0, Region::Three),
        (70091.0, Region::One),
        (144489.0, Region::All),
        (432300.0, Region::All),
        (1296500.0, Region::All),
    ];
    let place = |mode, khz: f64, region| Place { region, main: khz == 50313.0, ..Place::new(mode, (khz * 1000.0).round() as u64) };
    let mut all: Vec<Place> = ft8.into_iter().map(|(k, r)| place(Mode::Ft8, k as f64, r)).collect();
    all.extend(ft4.into_iter().map(|(k, r)| place(Mode::Ft4, k, r)));
    let slow: [(Mode, &[(f64, Region)]); 4] = [(Mode::Jt65(Wide::A), &jt65), (Mode::Jt9(Wide::A), &jt9), (Mode::Jt4(Wide::A), &jt4), (Mode::Wspr, &wspr)];
    all.extend(slow.into_iter().flat_map(|(mode, all)| all.iter().map(move |(k, r)| place(mode, *k, *r))));
    sort(&mut all);
    all
}

/// First FT8 and then FT4, each from low to high.
pub fn sort(all: &mut [Place]) {
    all.sort_by_key(|p| (Mode::ALL.iter().position(|m| m.family() == p.mode.family()), p.hz));
}

/// The list as a file. WSJT-X reads the same kind, `.qrg.json`, and writes it.
pub fn to_text(all: &[Place], now: Ms) -> String {
    let when = |t: Option<Ms>| t.map(|t| moment(t, true).replace(' ', "T") + "Z").unwrap_or_default();
    let region = |r| match r {
        Region::All => "All",
        Region::One => "Region 1",
        Region::Two => "Region 2",
        Region::Three => "Region 3",
    };
    let one = |p: &Place| {
        json!({
            "frequency": format!("{:.6}", p.hz as f64 / 1e6), "mode": p.mode.family(), "region": region(p.region), "description": p.note,
            "source": "", "start_time": when(p.from), "end_time": when(p.until), "preferred": p.main,
        })
    };
    let file = json!({
        "wsjtx_file": "qrg", "wsjtx_version": "Armchair Copy", "generated_at": when(Some(now)), "wsjtx_filetype": "0xADBCCBDB",
        "qrg_version": "0x65", "frequency_count": all.len(), "frequencies": all.iter().map(one).collect::<Vec<_>>(),
    });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// Reads such a file. Places of modes that this program does not have are left out; the second number counts them.
pub fn from_text(text: &str) -> Result<(Vec<Place>, usize)> {
    let file: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("this is not a list of frequencies. In the other program, save it with a name that ends in .qrg.json")?;
    let lines = file["frequencies"].as_array().context("there are no frequencies in it")?;
    let read = |v: &Value| {
        let text = |k: &str| v[k].as_str().unwrap_or("");
        let mhz: f64 = text("frequency").replace([' ', '\u{a0}'], "").replace(',', ".").parse().ok()?;
        let mode = Mode::from_name(text("mode"))?;
        let region = match text("region") {
            "Region 1" => Region::One,
            "Region 2" => Region::Two,
            "Region 3" => Region::Three,
            _ => Region::All,
        };
        let hz = (mhz * 1e6).round() as u64;
        band_of(hz)?;
        let main = v["preferred"].as_bool().unwrap_or(false);
        Some(Place { region, main, note: text("description").into(), from: read_moment(text("start_time")), until: read_moment(text("end_time")), ..Place::new(mode, hz) })
    };
    let mut all: Vec<Place> = lines.iter().filter_map(read).collect();
    ensure!(!all.is_empty(), "there is nothing in it for the modes of this program");
    let skipped = lines.len() - all.len();
    sort(&mut all);
    Ok((all, skipped))
}

/// Adds the places that are not there yet. Gives how many.
pub fn merge(all: &mut Vec<Place>, more: Vec<Place>) -> usize {
    let was = all.len();
    for p in more {
        if !all.iter().any(|x| (x.mode, x.hz, x.region, x.from, x.until) == (p.mode, p.hz, p.region, p.from, p.until)) {
            // The first choice of the user stays that.
            all.push(Place { main: false, ..p });
        }
    }
    sort(all);
    all.len() - was
}

/// The places of a mode in a part of the world, from low to high.
pub fn of(all: &[Place], mode: Mode, region: Region, now: Ms) -> Vec<&Place> {
    let here = |p: &&Place| p.mode.family() == mode.family() && p.is_open(now) && (p.region == Region::All || region == Region::All || p.region == region);
    let mut out: Vec<&Place> = all.iter().filter(here).collect();
    out.sort_by_key(|p| p.hz);
    out
}

/// Where to go on a band: the main place, or else the first.
pub fn on_band(all: &[Place], mode: Mode, region: Region, band: &str, now: Ms) -> Option<u64> {
    let there: Vec<&Place> = of(all, mode, region, now).into_iter().filter(|p| band_of(p.hz) == Some(band)).collect();
    there.iter().find(|p| p.main).or(there.first()).map(|p| p.hz)
}

/// Whether nearly everybody who uses this mode is somewhere else.
pub fn is_unusual(all: &[Place], mode: Mode, hz: u64) -> bool {
    !all.iter().any(|p| p.mode.family() == mode.family() && p.hz.abs_diff(hz) <= 500)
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
    (hz.is_finite() && (100_000.0..=HIGHEST_HZ as f64).contains(&hz)).then_some(hz.round() as u64)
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
        assert_eq!(on_band(&all, Mode::Ft8, Region::One, "6m", 0), Some(50_313_000));
        assert_eq!(on_band(&all, Mode::Ft4, Region::One, "80m", 0), Some(3_575_000));
        assert_eq!(on_band(&all, Mode::Ft8, Region::Two, "4m", 0), None);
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

    #[test]
    fn a_place_for_a_few_days() {
        let day = read_moment("2026-12-28").unwrap();
        let p = Place { from: Some(day), until: Some(day + 86_400_000), main: true, ..Place::new(Mode::Ft8, 14_090_000) };
        let mut all = usual();
        all.push(p);
        let there = |now| on_band(&all, Mode::Ft8, Region::One, "20m", now);
        assert_eq!((there(day - 1), there(day), there(day + 86_400_000)), (Some(14_074_000), Some(14_090_000), Some(14_074_000)));
    }

    #[test]
    fn the_list_in_a_file() {
        let mut all = usual();
        all[3] = Place { note: "DX \"net\"".into(), from: read_moment("2026-12-28 10:00"), until: read_moment("2027-01-02"), main: true, ..all[3].clone() };
        let text = to_text(&all, 0);
        assert_eq!(from_text(&text).unwrap(), (all.clone(), 0));
        // As WSJT-X writes it, with other modes in it and dates that are empty.
        let theirs = r#"{"frequencies":[{"frequency":"14.074 000","mode":"FT8","region":"All","description":"","source":"","start_time":"","end_time":"","preferred":true},
            {"frequency":"14.076000","mode":"Q65","region":"Region 1"},{"frequency":"10.131000","mode":"FT8","region":"Region 1","start_time":"2026-01-01T00:00:00Z"}]}"#;
        let (got, skipped) = from_text(theirs).unwrap();
        assert_eq!((got.len(), skipped, got[0].hz, got[0].region, got[1].main), (2, 1, 10_131_000, Region::One, true));
        assert_eq!((merge(&mut all, got.clone()), merge(&mut all, got)), (1, 0));
        assert!(from_text("{}").is_err() && from_text("\u{ad}\u{bc}").is_err());
    }
}
