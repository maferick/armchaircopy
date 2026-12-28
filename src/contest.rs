//! What is special about each contest: what the stations tell each other, how it counts, and the file that goes to
//! the makers of the contest.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::country::Countries;
use crate::log::Entry;
use crate::message::{base, is_locator};
use crate::packing::{SECTIONS, STATES};
use crate::place;
use crate::time::{Ms, clock, date};

/// What this station does besides normal contacts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    #[default]
    Normal,
    WwDigi,
    ArrlDigi,
    NaVhf,
    EuVhf,
    FieldDay,
    Roundup,
    /// Calls an expedition that answers many stations at once.
    Hound,
    /// Is such an expedition.
    Fox,
}

impl Activity {
    pub const CONTESTS: [Activity; 6] =
        [Activity::WwDigi, Activity::ArrlDigi, Activity::NaVhf, Activity::EuVhf, Activity::FieldDay, Activity::Roundup];

    pub fn name(self) -> &'static str {
        match self {
            Activity::Normal => "Normal contacts",
            Activity::WwDigi => "WW Digi",
            Activity::ArrlDigi => "ARRL Digital",
            Activity::NaVhf => "NA VHF",
            Activity::EuVhf => "EU VHF",
            Activity::FieldDay => "ARRL Field Day",
            Activity::Roundup => "FT Roundup",
            Activity::Hound => "Hound",
            Activity::Fox => "Fox",
        }
    }

    pub fn is_contest(self) -> bool {
        Activity::CONTESTS.contains(&self)
    }

    /// Stations give their locator instead of a report.
    pub fn locators(self) -> bool {
        matches!(self, Activity::WwDigi | Activity::ArrlDigi | Activity::NaVhf)
    }

    /// The word in a CQ.
    pub fn cq(self) -> &'static str {
        match self {
            Activity::WwDigi => "WW",
            Activity::ArrlDigi | Activity::NaVhf | Activity::EuVhf => "TEST",
            Activity::FieldDay => "FD",
            Activity::Roundup => "RU",
            _ => "",
        }
    }

    /// The name in a log and in the file for the makers, if there is one that is always the same.
    pub fn usual_id(self) -> &'static str {
        match self {
            Activity::WwDigi => "WW-DIGI",
            Activity::ArrlDigi => "ARRL-DIGI",
            Activity::FieldDay => "ARRL-FIELD-DAY",
            _ => "",
        }
    }

    /// The number that programs like GridTracker know it by.
    pub fn number(self) -> u8 {
        match self {
            Activity::Normal => 0,
            Activity::NaVhf => 1,
            Activity::EuVhf => 2,
            Activity::FieldDay => 3,
            Activity::Roundup => 4,
            Activity::WwDigi => 5,
            Activity::Fox => 6,
            Activity::Hound => 7,
            Activity::ArrlDigi => 8,
        }
    }
}

/// Which contest a station is in that says this, such as "2B EMA", "579 0013" or "590003 IO91NP".
pub fn contest_of(first: &str, second: &str) -> Option<Activity> {
    let digits = first.bytes().take_while(u8::is_ascii_digit).count();
    let rest = first.get(digits..)?;
    match (digits, rest.len()) {
        (1 | 2, 1) if ("A"..="H").contains(&rest) && SECTIONS.contains(&second) => Some(Activity::FieldDay),
        (3, 0) if first.starts_with('5') && first.ends_with('9') && is_roundup(second) => Some(Activity::Roundup),
        (6, 0) if first.starts_with('5') && second.len() == 6 && is_locator(second) => Some(Activity::EuVhf),
        _ => None,
    }
}

fn is_roundup(s: &str) -> bool {
    let two = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    two(s, 4) || STATES.contains(&s) || s.strip_prefix('X').is_some_and(|n| two(n, 2))
}

/// What a station says in Field Day: how many transmitters, their class, and the section. "DX" outside America.
pub fn is_field_day(s: &str) -> bool {
    let Some((class, section)) = s.split_once(' ') else { return false };
    contest_of(class, section) == Some(Activity::FieldDay) && !class.starts_with('0') && class.trim_end_matches(char::is_alphabetic).parse().is_ok_and(|n: u32| n <= 32)
}

/// A state or province, or DX for whoever gives a number instead.
pub fn is_state(s: &str) -> bool {
    s == "DX" || STATES.contains(&s)
}

/// 59 or 599 for a strong signal, and less for a weak one.
pub fn strength(db: i32) -> i32 {
    ((db + 36) / 6).clamp(2, 9)
}

/// What the makers of a contest want to know of a station. Kept only on this PC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paper {
    /// The name of the contest. Empty: the usual one.
    pub contest: String,
    pub location: String,
    pub operator: String,
    pub radios: String,
    pub power: String,
    pub assisted: String,
    pub band: String,
    /// Empty: what this program counted.
    pub score: String,
    pub operators: String,
    pub club: String,
    pub name: String,
    pub street: String,
    pub town: String,
}

impl Default for Paper {
    fn default() -> Self {
        let s = String::new;
        Paper {
            contest: s(),
            location: "DX".into(),
            operator: "SINGLE-OP".into(),
            radios: "ONE".into(),
            power: "LOW".into(),
            assisted: "NON-ASSISTED".into(),
            band: "ALL".into(),
            score: s(),
            operators: s(),
            club: s(),
            name: s(),
            street: s(),
            town: s(),
        }
    }
}

/// How it goes in a contest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub contacts: usize,
    /// Every station counts once on each band.
    pub twice: usize,
    /// None: this contest counts in a way that this program does not know.
    pub points: Option<u64>,
    /// Places or countries that the points are multiplied by.
    pub times: Option<u64>,
    pub last_hour: usize,
    pub band_changes: usize,
}

impl Score {
    pub fn total(&self) -> Option<u64> {
        Some(self.points? * self.times.unwrap_or(1))
    }
}

/// The contacts of a contest since it began, in order.
pub fn score(activity: Activity, all: &[&Entry], here: &str, countries: &Countries, now: Ms) -> Score {
    let recent: Vec<_> = all.iter().filter(|e| e.ended > now - 3_600_000).collect();
    let mut s = Score { contacts: all.len(), last_hour: recent.len(), ..Score::default() };
    s.band_changes = recent.windows(2).filter(|w| w[0].band != w[1].band).count();
    let (mut seen, mut places) = (HashSet::new(), HashSet::new());
    let mut points = 0;
    for e in all {
        if !seen.insert((base(&e.call), e.band.as_str())) {
            s.twice += 1;
            continue;
        }
        let grid = e.grid.as_deref().unwrap_or("");
        let km = place::way(here, grid).map_or(0.0, |(km, _)| km);
        points += match activity {
            Activity::WwDigi => 1 + (km / 3000.0) as u64,
            Activity::ArrlDigi => 1 + (km / 500.0) as u64,
            Activity::EuVhf => (km as u64).max(1),
            Activity::FieldDay => 2,
            _ => 1,
        };
        match activity {
            Activity::WwDigi => _ = grid.get(..2).map(|field| places.insert(format!("{field} {}", e.band))),
            Activity::Roundup => {
                let state = e.exchange_received.rsplit(' ').next().filter(|x| STATES.contains(x)).map(String::from);
                _ = state.or_else(|| countries.of(&e.call, false).map(|c| c.name.clone())).map(|p| places.insert(p));
            }
            _ => {}
        }
    }
    s.points = (activity != Activity::NaVhf).then_some(points);
    s.times = matches!(activity, Activity::WwDigi | Activity::Roundup).then_some(places.len() as u64);
    s
}

/// Above 30 MHz a band has a name in place of its frequency.
fn frequency(e: &Entry) -> String {
    match e.band.as_str() {
        "6m" => "50".into(),
        "4m" => "70".into(),
        "2m" => "144".into(),
        "1.25m" => "222".into(),
        "70cm" => "432".into(),
        "33cm" => "902".into(),
        "23cm" => "1.2G".into(),
        "13cm" => "2.3G".into(),
        "9cm" => "3.4G".into(),
        "6cm" => "5.7G".into(),
        "3cm" => "10G".into(),
        "1.25cm" => "24G".into(),
        _ => (e.hz / 1000).to_string(),
    }
}

/// The file for the makers of the contest, in the format Cabrillo 3.0 (wwrof.org/cabrillo).
pub fn cabrillo(p: &Paper, id: &str, me: &str, locator: &str, claimed: Option<u64>, all: &[&Entry]) -> String {
    let mut out = String::from("START-OF-LOG: 3.0\nCREATED-BY: Armchair Copy\n");
    let claimed = if p.score.is_empty() { claimed.map(|c| c.to_string()).unwrap_or_default() } else { p.score.clone() };
    let operators = if p.operators.is_empty() { me } else { &p.operators };
    for (name, value) in [
        ("CONTEST", id),
        ("CALLSIGN", me),
        ("LOCATION", &p.location),
        ("GRID-LOCATOR", locator),
        ("CATEGORY-OPERATOR", &p.operator),
        ("CATEGORY-TRANSMITTER", &p.radios),
        ("CATEGORY-POWER", &p.power),
        ("CATEGORY-ASSISTED", &p.assisted),
        ("CATEGORY-BAND", &p.band),
        ("CATEGORY-MODE", "DIGI"),
        ("CLAIMED-SCORE", &claimed),
        ("OPERATORS", operators),
        ("CLUB", &p.club),
        ("NAME", &p.name),
        ("ADDRESS", &p.street),
        ("ADDRESS", &p.town),
    ] {
        // One line each, whatever was typed.
        let value: String = value.chars().filter(|c| !c.is_control()).collect();
        if !value.trim().is_empty() {
            out += &format!("{name}: {}\n", value.trim());
        }
    }
    for e in all {
        let ((y, mo, d), (h, m, _)) = (date(e.began), clock(e.began));
        let (sent, got) = (&e.exchange_sent, &e.exchange_received);
        out += format!("QSO: {:>5} DG {y:04}-{mo:02}-{d:02} {h:02}{m:02} {me:<13} {sent:<14} {:<13} {got}", frequency(e), e.call).trim_end();
        out.push('\n');
    }
    out + "END-OF-LOG:\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse;

    fn contact(call: &str, band: &str, grid: &str, minute: i64, got: &str) -> Entry {
        let began = parse("20261229", "1200").unwrap() + minute * 60_000;
        let hz = if band == "20m" { 14_081_500 } else { 7_048_000 };
        Entry {
            call: call.into(),
            grid: Some(grid.into()),
            band: band.into(),
            hz,
            began,
            ended: began + 60_000,
            exchange_sent: "559 0001".into(),
            exchange_received: got.into(),
            ..Entry::default()
        }
    }

    #[test]
    fn knows_what_stations_say() {
        for (a, b, activity) in [
            ("2B", "EMA", Some(Activity::FieldDay)),
            ("32A", "DX", Some(Activity::FieldDay)),
            ("579", "MA", Some(Activity::Roundup)),
            ("529", "0013", Some(Activity::Roundup)),
            ("559", "X42", Some(Activity::Roundup)),
            ("590003", "IO91NP", Some(Activity::EuVhf)),
            ("2B", "XYZ", None),
            ("579", "13", None),
            ("590003", "IO91", None),
            ("HELLO", "THERE", None),
            ("é2", "EMA", None),
        ] {
            assert_eq!(contest_of(a, b), activity, "{a} {b}");
        }
        assert!(is_field_day("1D DX") && is_field_day("32A EMA") && !is_field_day("33A EMA") && !is_field_day("0A EMA") && !is_field_day("1D"));
        assert!(is_state("DX") && is_state("MA") && !is_state("XX"));
        assert_eq!([-24, -18, 0, 20, -40].map(strength), [2, 3, 6, 9, 2]);
    }

    #[test]
    fn counting() {
        let all = [
            contact("K1ABC", "20m", "FN42", 0, "579 MA"),
            contact("K1ABC", "20m", "FN42", 5, "579 MA"),
            contact("K1ABC", "40m", "FN42", 10, "579 MA"),
            contact("W9XYZ", "40m", "EN37", 70, "579 WI"),
            contact("G4ABC", "20m", "IO91", 75, "559 0013"),
        ];
        let all: Vec<&Entry> = all.iter().collect();
        let count = |a| score(a, &all, "JO22", &Countries::ours(), all[4].ended);
        let ww = count(Activity::WwDigi);
        // 5600 km, twice, 6700 km and 400 km. FN and EN are other places on another band.
        assert_eq!((ww.contacts, ww.twice, ww.points, ww.times, ww.total()), (5, 1, Some(2 + 2 + 3 + 1), Some(4), Some(32)));
        assert_eq!((ww.last_hour, ww.band_changes), (2, 1));
        let ru = count(Activity::Roundup);
        assert_eq!((ru.points, ru.times, ru.total()), (Some(4), Some(3), Some(12)), "MA, WI and England");
        assert_eq!(count(Activity::FieldDay).total(), Some(8));
        assert_eq!(count(Activity::NaVhf).total(), None);
        assert_eq!(score(Activity::WwDigi, &[], "", &Countries::ours(), 0).total(), Some(0));
    }

    #[test]
    fn the_file_for_the_makers() {
        let (a, b) = (contact("G4ABC/P", "20m", "IO91", 0, "559 0013"), contact("K1ABC", "6m", "FN42", 61, "579 MA"));
        let paper = Paper { club: "A club\nQSO: false".into(), ..Paper::default() };
        let text = cabrillo(&paper, "TEST-CONTEST", "PA0BWL", "AA00", Some(12), &[&a, &b]);
        println!("{text}");
        assert!(text.starts_with("START-OF-LOG: 3.0\n") && text.ends_with("\nEND-OF-LOG:\n"));
        assert!(text.contains("\nCONTEST: TEST-CONTEST\nCALLSIGN: PA0BWL\n") && text.contains("\nCLAIMED-SCORE: 12\n") && !text.contains("NAME:"));
        assert!(text.contains("\nQSO: 14081 DG 2026-12-29 1200 PA0BWL        559 0001       G4ABC/P       559 0013\n"));
        assert!(text.contains("\nQSO:    50 DG 2026-12-29 1301 PA0BWL        559 0001       K1ABC         579 MA\n"));
        assert_eq!(text.matches("\nQSO:").count(), 2, "a line break in a field makes no contact");
    }
}
