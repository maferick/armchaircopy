//! Which country a call sign belongs to.
//!
//! The list is cty.dat by Jim Reisert, AD1C (country-files.com), which most programs for radio amateurs use.
//! One goes with the program. A newer one next to the settings is used instead.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, ensure};

const OURS: &str = include_str!("../assets/country/cty.dat");
pub const FILE: &str = "cty.dat";

#[derive(Clone, Debug, PartialEq)]
pub struct Country {
    pub name: String,
    /// The usual start of its call signs.
    pub prefix: String,
    /// Two letters, like EU.
    pub continent: String,
    pub cq_zone: u8,
    pub itu_zone: u8,
    /// Latitude and longitude in degrees, somewhere in the middle.
    pub middle: (f64, f64),
    /// Counts only for some awards, such as those of the German DARC. For others it is part of this one.
    pub part_of: Option<String>,
}

pub struct Countries {
    starts: HashMap<String, Arc<Country>>,
    exact: HashMap<String, Arc<Country>>,
    pub count: usize,
}

/// The part between two marks, such as (14).
fn between(s: &str, open: char, close: char) -> Option<&str> {
    let (_, rest) = s.split_once(open)?;
    rest.split_once(close).map(|(inside, _)| inside)
}

impl Countries {
    pub fn ours() -> Countries {
        Countries::read(OURS).expect("a test reads this file")
    }

    pub fn read(text: &str) -> Result<Countries> {
        let mut c = Countries { starts: HashMap::new(), exact: HashMap::new(), count: 0 };
        for record in text.split(';') {
            let Some((head, aliases)) = record.rsplit_once(':') else { continue };
            let f: Vec<&str> = head.split(':').map(str::trim).collect();
            let [name, cq, itu, continent, lat, lon, _, prefix] = f[..] else { continue };
            let country = Country {
                name: name.into(),
                prefix: prefix.trim_start_matches('*').into(),
                continent: continent.into(),
                cq_zone: cq.parse().unwrap_or(0),
                itu_zone: itu.parse().unwrap_or(0),
                // This list counts to the west.
                middle: (lat.parse().unwrap_or(0.0), -lon.parse().unwrap_or(0.0)),
                part_of: None,
            };
            c.count += 1;
            for alias in aliases.split(',').map(str::trim).filter(|a| !a.is_empty()) {
                let start = alias.find(['(', '[', '<', '{', '~']).unwrap_or(alias.len());
                let (call, special) = alias.split_at(start);
                let mut own = country.clone();
                if let Some(z) = between(special, '(', ')').and_then(|z| z.parse().ok()) {
                    own.cq_zone = z;
                }
                if let Some(z) = between(special, '[', ']').and_then(|z| z.parse().ok()) {
                    own.itu_zone = z;
                }
                if let Some(x) = between(special, '{', '}') {
                    own.continent = x.into();
                }
                match call.strip_prefix('=') {
                    Some(call) => c.exact.insert(call.into(), Arc::new(own)),
                    // A country that only counts for some awards shares its start with the real one.
                    None if prefix.starts_with('*') => c.starts.insert(format!("*{call}"), Arc::new(own)),
                    None => c.starts.insert(call.into(), Arc::new(own)),
                };
            }
        }
        ensure!(c.count > 200, "this is not a list of countries");
        for (key, country) in c.starts.clone().iter().filter(|(k, _)| k.starts_with('*')) {
            let real = c.longest(&key[1..], false).map(|r| r.name.clone());
            c.starts.insert(key.clone(), Arc::new(Country { part_of: real, ..country.as_ref().clone() }));
        }
        Ok(c)
    }

    fn longest(&self, call: &str, extra: bool) -> Option<&Arc<Country>> {
        (1..=call.len()).rev().filter_map(|n| call.get(..n)).find_map(|s| {
            let special = extra.then(|| self.starts.get(&format!("*{s}"))).flatten();
            special.or_else(|| self.starts.get(s))
        })
    }

    /// The country whose call signs begin with exactly this.
    pub fn starting(&self, start: &str) -> Option<&Arc<Country>> {
        self.starts.get(start)
    }

    /// `extra`: also the ones that only count for some awards.
    pub fn of(&self, call: &str, extra: bool) -> Option<&Arc<Country>> {
        if let Some(c) = self.exact.get(call) {
            return Some(c);
        }
        let parts: Vec<&str> = call.split('/').collect();
        // At sea or in the air it is nowhere.
        if parts.len() > 1 && parts[1..].iter().any(|p| matches!(*p, "MM" | "AM")) {
            return None;
        }
        let says_nothing = |p: &str| matches!(p, "P" | "M" | "A" | "R" | "QRP" | "QRPP" | "LH") || p.len() == 1;
        let real: Vec<&str> = parts.into_iter().filter(|p| !says_nothing(p)).collect();
        // PJ4/K1ABC is in the country of PJ4, and so is K1ABC/PJ4.
        let place = real.iter().min_by_key(|p| p.len())?;
        self.longest(place, extra).or_else(|| self.longest(real.first()?, extra))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_signs_and_their_countries() {
        let c = Countries::ours();
        assert!(c.count > 330, "{}", c.count);
        for (call, name, continent, zone) in [
            ("PA0BWL", "Netherlands", "EU", 14),
            ("K1ABC", "United States", "NA", 5),
            ("W6XYZ", "United States", "NA", 3),
            ("G4ABC/P", "England", "EU", 14),
            ("GM4ABC", "Scotland", "EU", 14),
            ("PJ4/K1ABC", "Bonaire", "SA", 9),
            ("K1ABC/PJ4", "Bonaire", "SA", 9),
            ("KH6ABC", "Hawaii", "OC", 31),
            ("JA1XYZ", "Japan", "AS", 25),
        ] {
            let found = c.of(call, false).unwrap_or_else(|| panic!("{call}"));
            assert_eq!((found.name.as_str(), found.continent.as_str(), found.cq_zone), (name, continent, zone), "{call}");
        }
        assert!(c.of("K1ABC/MM", false).is_none() && c.of("QQ1ABC", false).is_none());
        // Sicily only counts for some.
        let (normal, extra) = (c.of("IT9ABC", false).unwrap(), c.of("IT9ABC", true).unwrap());
        assert_eq!((normal.name.as_str(), extra.name.as_str(), extra.part_of.as_deref()), ("Italy", "Sicily", Some("Italy")));
        assert!(Countries::read("something else").is_err());
    }
}
