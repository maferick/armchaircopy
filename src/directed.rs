//! For whom a CQ is, such as "CQ DX" or "CQ JA", and whether that can be this station.
//!
//! These words are a habit and not a rule, so this never says more than what a word mostly means.

use std::sync::Arc;

use crate::contest::Activity;
use crate::country::{Countries, Country};
use crate::packing::STATES;

/// What the word in a CQ mostly means, when that is probably not this station.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum For {
    /// Far away. With this station it is not even another continent.
    Dx { same_country: bool },
    /// Two letters, like EU.
    Continent(String),
    Country(String),
    /// A state or a province in North America. The same letters can be a country too.
    State(Option<String>),
    /// It says what the station does itself, and mostly everybody may answer.
    Park,
    Summit,
    Island,
    LowPower,
    Contest,
    /// It listens at so many kHz of the band.
    Elsewhere,
    Unclear,
}

pub const CONTINENTS: [(&str, &str); 7] =
    [("EU", "Europe"), ("NA", "North America"), ("SA", "South America"), ("AS", "Asia"), ("AF", "Africa"), ("OC", "Oceania"), ("AN", "Antarctica")];
/// Words that people use for a country, and are not the start of its call signs.
const HABITS: [(&str, &str); 6] = [("USA", "K"), ("US", "K"), ("UK", "G"), ("JP", "JA"), ("NL", "PA"), ("AUS", "VK")];
/// The states and provinces of the United States and Canada. After these come the Dutch ones, that nobody calls in FT8.
const IN_AMERICA: usize = 65;

fn country(word: &str, all: &Countries) -> Option<Arc<Country>> {
    let start = HABITS.iter().find(|(w, _)| *w == word).map_or(word, |(_, start)| start);
    all.starting(start).cloned()
}

/// For whom a CQ with this word is. Nothing if it can be for `me`.
pub fn not_for(me: &str, wanted: &str, from: &str, all: &Countries, activity: Activity) -> Option<For> {
    let (mine, theirs) = (all.of(me, false), all.of(from, false));
    let continent = |c: Option<&Arc<Country>>| c.map(|c| c.continent.clone());
    if !activity.cq().is_empty() && activity.cq() == wanted {
        return None;
    }
    if wanted == "DX" {
        let far = continent(mine).zip(continent(theirs)).is_some_and(|(a, b)| a != b);
        let same_country = mine.zip(theirs).is_some_and(|(a, b)| a.name == b.name);
        return (!far).then_some(For::Dx { same_country });
    }
    if CONTINENTS.iter().any(|(c, _)| *c == wanted) {
        return (continent(mine).as_deref() != Some(wanted)).then(|| For::Continent(wanted.into()));
    }
    Some(match wanted {
        "POTA" | "WWFF" => For::Park,
        "SOTA" => For::Summit,
        "IOTA" => For::Island,
        "QRP" => For::LowPower,
        "TEST" | "WW" | "FD" | "RU" => For::Contest,
        w if w.bytes().all(|b| b.is_ascii_digit()) => For::Elsewhere,
        w => {
            let there = country(w, all);
            let british = w == "UK" && mine.is_some_and(|m| m.prefix.starts_with('G'));
            if british || there.as_ref().zip(mine).is_some_and(|(a, b)| a.name == b.name) {
                return None;
            }
            let there = there.map(|c| c.name.clone());
            match there {
                there if STATES[..IN_AMERICA].contains(&w) => For::State(there),
                Some(name) => For::Country(name),
                None => For::Unclear,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn for_whom_a_cq_is() {
        let all = Countries::ours();
        let ask = |wanted: &str, from: &str| not_for("PA0BWL", wanted, from, &all, Activity::Normal);
        let land = |name: &str| Some(For::Country(name.into()));
        assert_eq!(STATES[IN_AMERICA - 1], "DC");
        // Nobody is asked about these.
        for (wanted, from) in [("EU", "K1ABC"), ("DX", "K1ABC"), ("DX", "JA1XYZ"), ("PA", "K1ABC"), ("NL", "K1ABC")] {
            assert_eq!(ask(wanted, from), None, "{wanted}");
        }
        assert_eq!(ask("DX", "GM4ABC"), Some(For::Dx { same_country: false }));
        assert_eq!(ask("DX", "PA3XYZ"), Some(For::Dx { same_country: true }));
        // Nobody knows where these are.
        assert_eq!(ask("DX", "QQ1ABC"), Some(For::Dx { same_country: false }));
        assert_eq!(ask("NA", "GM4ABC"), Some(For::Continent("NA".into())));
        assert_eq!((ask("JA", "GM4ABC"), ask("JP", "GM4ABC")), (land("Japan"), land("Japan")));
        assert_eq!((ask("USA", "GM4ABC"), ask("US", "GM4ABC"), ask("W", "GM4ABC")), (land("United States"), land("United States"), land("United States")));
        assert_eq!((ask("VK", "GM4ABC"), ask("UK", "K1ABC")), (land("Australia"), land("England")));
        assert_eq!(not_for("GM4ABC", "UK", "K1ABC", &all, Activity::Normal), None);
        assert_eq!((ask("GA", "K1ABC"), ask("TX", "K1ABC")), (Some(For::State(None)), Some(For::State(Some("France".into())))));
        assert_eq!(ask("CA", "K1ABC"), Some(For::State(Some("Chile".into()))));
        assert_eq!((ask("POTA", "K1ABC"), ask("SOTA", "GM4ABC")), (Some(For::Park), Some(For::Summit)));
        assert_eq!((ask("290", "K1ABC"), ask("ZZZZ", "K1ABC")), (Some(For::Elsewhere), Some(For::Unclear)));
        // In the same contest it is.
        assert_eq!(ask("TEST", "K1ABC"), Some(For::Contest));
        assert_eq!(not_for("PA0BWL", "TEST", "K1ABC", &all, Activity::EuVhf), None);
    }
}
