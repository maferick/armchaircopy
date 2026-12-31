//! What is new about a station: its country, its locator and so on, compared with the log.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::country::Countries;
use crate::log::Entry;
use crate::message::base;
use crate::mode::Mode;
use crate::time::{Ms, parse};

/// Something that a message can be marked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    CallsYou,
    Sent,
    Continent,
    ContinentBand,
    CqZone,
    CqZoneBand,
    ItuZone,
    ItuZoneBand,
    Country,
    CountryBand,
    Grid,
    GridBand,
    Call,
    CallBand,
    Lotw,
    /// In the log for this band. The list on the screen looks that up itself, so no message carries it.
    InLog,
    Cq,
    /// Marked by another program over the network. Not in the list of the user.
    Other,
}

impl Kind {
    /// Whether it says that something is not in the log yet.
    pub fn is_new(self) -> bool {
        !matches!(self, Kind::CallsYou | Kind::Sent | Kind::Lotw | Kind::InLog | Kind::Cq | Kind::Other)
    }

    /// What the settings call it, and the short text next to a message.
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Kind::CallsYou => ("Calls you", "Calls you"),
            Kind::Sent => ("Sent by you", ""),
            Kind::Continent => ("New continent", "new continent"),
            Kind::ContinentBand => ("New continent on this band", "continent new on band"),
            Kind::CqZone => ("New CQ zone", "new CQ zone"),
            Kind::CqZoneBand => ("New CQ zone on this band", "CQ zone new on band"),
            Kind::ItuZone => ("New ITU zone", "new ITU zone"),
            Kind::ItuZoneBand => ("New ITU zone on this band", "ITU zone new on band"),
            Kind::Country => ("New country", "new country"),
            Kind::CountryBand => ("New country on this band", "country new on band"),
            Kind::Grid => ("New locator", "new locator"),
            Kind::GridBand => ("New locator on this band", "locator new on band"),
            Kind::Call => ("New station", "new"),
            Kind::CallBand => ("New station on this band", "new on band"),
            Kind::Lotw => ("Uses Logbook of the World", "LoTW"),
            Kind::InLog => ("Already in your log", ""),
            Kind::Cq => ("Calls CQ", ""),
            Kind::Other => ("Marked by another program", ""),
        }
    }
}

/// One line of the list with colours. The first line that fits a message gives it its colour.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub kind: Kind,
    pub on: bool,
    pub color: [u8; 3],
}

pub fn usual() -> Vec<Mark> {
    let m = |kind, on, color| Mark { kind, on, color };
    vec![
        m(Kind::CallsYou, true, [0xE3, 0x9A, 0x1B]),
        m(Kind::Sent, true, [0xC8, 0x37, 0x2D]),
        m(Kind::Continent, true, [0xD4, 0x3A, 0x7E]),
        m(Kind::ContinentBand, true, [0xD4, 0x60, 0x9C]),
        m(Kind::Country, true, [0x9B, 0x5D, 0xD0]),
        m(Kind::CountryBand, true, [0x82, 0x68, 0xB4]),
        m(Kind::CqZone, false, [0xC9, 0x97, 0x00]),
        m(Kind::CqZoneBand, false, [0xB3, 0x92, 0x3C]),
        m(Kind::ItuZone, false, [0x8E, 0xA8, 0x1E]),
        m(Kind::ItuZoneBand, false, [0x7E, 0x90, 0x3E]),
        m(Kind::Grid, false, [0xC7, 0x6B, 0x1E]),
        m(Kind::GridBand, false, [0xB3, 0x7A, 0x4A]),
        m(Kind::Call, false, [0x12, 0x96, 0x8A]),
        m(Kind::CallBand, false, [0x3C, 0x8C, 0x88]),
        m(Kind::Lotw, false, [0x2F, 0x6D, 0xB5]),
        m(Kind::InLog, true, [0x8A, 0x94, 0x9A]),
        m(Kind::Cq, true, [0x3F, 0xAE, 0x5A]),
    ]
}

/// Settings of an older version do not have every line. A new one comes at its usual place: right above the line that it is
/// usually above, but never above one that is on and that usually comes first.
pub fn fill_up(marks: &mut Vec<Mark>) {
    let usual = usual();
    for (i, m) in usual.iter().enumerate() {
        if marks.iter().any(|x| x.kind == m.kind) {
            continue;
        }
        let first = marks.iter().rposition(|x| x.on && usual[..i].iter().any(|u| u.kind == x.kind)).map_or(0, |at| at + 1);
        let below = usual[i + 1..].iter().find_map(|u| marks.iter().position(|x| x.kind == u.kind)).unwrap_or(marks.len());
        marks.insert(first.max(below), *m);
    }
}

/// How to compare with the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counting {
    /// A country in FT8 is still new in FT4.
    pub by_mode: bool,
    /// Only the first two letters of a locator count.
    pub fields_only: bool,
    /// Also the countries that only count for some awards.
    pub extra_countries: bool,
    /// Also mark the end of a contact, when a station is about to be free.
    pub also_73: bool,
}

/// Everything in the log, ready to look things up in. A band or a mode that is empty means any.
pub struct Worked {
    seen: HashSet<(Kind, String, String, String)>,
    counting: Counting,
}

impl Worked {
    pub fn new(entries: &[Entry], countries: &Countries, counting: Counting) -> Worked {
        let mut w = Worked { seen: HashSet::new(), counting };
        entries.iter().for_each(|e| w.add(e, countries));
        w
    }

    fn what(&self, call: &str, grid: Option<&str>, countries: &Countries) -> Vec<(Kind, String)> {
        let mut out = vec![(Kind::Call, base(call).to_string())];
        if let Some(c) = countries.of(call, self.counting.extra_countries) {
            out.push((Kind::Country, c.name.clone()));
            out.push((Kind::Continent, c.continent.clone()));
            out.push((Kind::CqZone, c.cq_zone.to_string()));
            out.push((Kind::ItuZone, c.itu_zone.to_string()));
        }
        if let Some(g) = grid.and_then(|g| g.get(..if self.counting.fields_only { 2 } else { 4 })) {
            out.push((Kind::Grid, g.to_uppercase()));
        }
        out
    }

    pub fn add(&mut self, e: &Entry, countries: &Countries) {
        // JT65A and JT65B count as one mode.
        let family = Mode::from_name(&e.mode).map_or(e.mode.as_str(), |m| m.family());
        for (kind, what) in self.what(&e.call, e.grid.as_deref(), countries) {
            for band in ["", &e.band] {
                for mode in ["", family] {
                    self.seen.insert((kind, what.clone(), band.into(), mode.into()));
                }
            }
        }
    }

    /// Everything that is new about this station.
    pub fn new_in(&self, call: &str, grid: Option<&str>, band: &str, mode: Mode, countries: &Countries) -> Vec<Kind> {
        // With an empty log everything is new, and marking everything says nothing.
        if self.seen.is_empty() {
            return vec![];
        }
        let mode = if self.counting.by_mode { mode.family() } else { "" };
        let mut out = vec![];
        for (kind, what) in self.what(call, grid, countries) {
            let on_band = match kind {
                Kind::Call => Kind::CallBand,
                Kind::Country => Kind::CountryBand,
                Kind::Continent => Kind::ContinentBand,
                Kind::CqZone => Kind::CqZoneBand,
                Kind::ItuZone => Kind::ItuZoneBand,
                _ => Kind::GridBand,
            };
            if !self.seen.contains(&(kind, what.clone(), String::new(), mode.into())) {
                out.extend([kind, on_band]);
            } else if !self.seen.contains(&(kind, what, band.into(), mode.into())) {
                out.push(on_band);
            }
        }
        out
    }
}

pub const LOTW_FILE: &str = "lotw-user-activity.csv";
pub const LOTW_URL: &str = "https://lotw.arrl.org/lotw-user-activity.csv";

/// Who uses the Logbook of the World, and the day of the last upload. Each line of the file is a call sign,
/// a date and a time.
pub fn read_lotw(text: &str) -> HashMap<String, Ms> {
    text.lines()
        .filter_map(|l| {
            let mut parts = l.split(',');
            let (call, day) = (parts.next()?.trim(), parts.next()?.trim().replace('-', ""));
            Some((call.to_uppercase(), parse(&day, "0000")?))
        })
        .collect()
}

pub fn load_lotw(folder: &Path) -> HashMap<String, Ms> {
    std::fs::read(folder.join(LOTW_FILE)).map(|b| read_lotw(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(call: &str, grid: &str, band: &str, mode: &str) -> Entry {
        Entry { call: call.into(), grid: Some(grid.into()), band: band.into(), mode: mode.into(), ..Entry::default() }
    }

    #[test]
    fn new_and_not_new() {
        let c = Countries::ours();
        let log = [entry("K1ABC", "FN42", "20m", "FT8")];
        assert_eq!(Worked::new(&[], &c, Counting::default()).new_in("K1ABC", None, "20m", Mode::Ft8, &c), []);
        let w = Worked::new(&log, &c, Counting::default());
        let new = |w: &Worked, call, grid, band, mode| w.new_in(call, Some(grid), band, mode, &c);
        assert_eq!(new(&w, "K1ABC/P", "FN42", "20m", Mode::Ft4), []);
        assert_eq!(new(&w, "W1XYZ", "FN31", "20m", Mode::Ft8), [Kind::Call, Kind::CallBand, Kind::Grid, Kind::GridBand]);
        let band = new(&w, "K1ABC", "FN42", "40m", Mode::Ft8);
        assert_eq!(band, [Kind::CallBand, Kind::CountryBand, Kind::ContinentBand, Kind::CqZoneBand, Kind::ItuZoneBand, Kind::GridBand]);
        let japan = new(&w, "JA1XYZ", "PM95", "20m", Mode::Ft8);
        assert!([Kind::Country, Kind::Continent, Kind::CqZone].iter().all(|k| japan.contains(k)));
        let w = Worked::new(&log, &c, Counting { by_mode: true, fields_only: true, ..Counting::default() });
        assert!(new(&w, "K1ABC", "FN42", "20m", Mode::Ft4).contains(&Kind::Country));
        assert_eq!(new(&w, "K1ABC", "FN31", "20m", Mode::Ft8), []);
    }

    #[test]
    fn a_new_line_comes_at_its_usual_place() {
        let kinds = |m: &[Mark]| m.iter().map(|m| m.kind).collect::<Vec<_>>();
        let older = || usual().into_iter().filter(|m| m.kind != Kind::InLog).collect::<Vec<_>>();
        let mut m = older();
        fill_up(&mut m);
        assert_eq!(m, usual());
        // The user has another order and other colours, and keeps those.
        let mut m = older();
        m.swap(0, 4);
        m[2].color = [1, 2, 3];
        m.swap(13, 15);
        m[15].on = true;
        let before = m.clone();
        fill_up(&mut m);
        assert_eq!(kinds(&m)[16], Kind::InLog, "below a new station, which is on");
        m.remove(16);
        assert_eq!(m, before);
        // Without a list, it is the usual one.
        let mut m = vec![];
        fill_up(&mut m);
        assert_eq!(m, usual());
    }

    #[test]
    fn who_uses_the_logbook_of_the_world() {
        let all = read_lotw("K1ABC,2026-12-01,10:00:00\r\nbad line\r\nPA3XYZ,2019-01-31,00:00:01\n");
        assert_eq!((all.len(), all["K1ABC"]), (2, parse("20261201", "0000").unwrap()));
    }
}
