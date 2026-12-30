//! Whether the call sign and the locator in a message can exist: is there a country that gives out such call signs, is there
//! land in that square, and does the one fit the other. By chance that is nearly never so, and for real stations nearly always.
//!
//! Nearly: a ship, a reef, somebody on holiday, a special call sign. So it is a doubt, and not a ban.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::country::{Countries, Country};
use crate::message::is_grid;
use crate::place;

use super::memory::Memory;
use super::texts::{FIRST_CALL, Message};

/// One bit for each square, from Natural Earth. Made by `tools/land.py`, as is the other one.
const LAND: &[u8; 4050] = include_bytes!("../../../assets/country/land.bin");
/// How far the land goes from the middle of a country, in hundreds of km.
const REACH: &str = include_str!("../../../assets/country/reach.txt");
/// Half a square, and a bit for those who sail along the coast.
const NEAR_KM: f64 = 250.0;

/// What speaks against a message with something strange in it, as a natural logarithm. A station that is loud enough
/// is read all the same.
const DOUBT: f32 = 14.0;
/// And what the deep decode adds for a place at sea. The wrong messages that looked very sure were all found there.
const MORE_AT_SEA: f32 = 31.0;

struct World {
    countries: Countries,
    reach: HashMap<&'static str, f64>,
}

static WORLD: LazyLock<World> = LazyLock::new(|| {
    let line = |l: &'static str| l.split_once(' ').and_then(|(p, n)| Some((p, n.parse::<f64>().ok()? * 100.0)));
    World { countries: Countries::ours(), reach: REACH.lines().filter_map(line).collect() }
});

/// What is strange about a call sign and a locator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Strange {
    NoCountry,
    AtSea,
    Elsewhere,
}

fn has_land(locator: &str) -> Option<bool> {
    let [a, b, c, d] = *locator.as_bytes().get(..4)? else { return None };
    let n = usize::from(a.checked_sub(b'A')?) * 1800 + usize::from(b.checked_sub(b'A')?) * 100 + usize::from(c.checked_sub(b'0')?) * 10 + usize::from(d.checked_sub(b'0')?);
    Some(LAND.get(n / 8)? >> (n % 8) & 1 == 1)
}

impl World {
    /// Whether this square can be in this country, as far as anybody can say.
    fn fits(&self, country: &Country, locator: &str) -> bool {
        let Some(at) = place::middle(locator) else { return true };
        let near = |c: &Country| self.reach.get(c.prefix.as_str()).is_none_or(|r| place::km_between(c.middle, at) <= r + NEAR_KM);
        // Who moves from Hawaii to Ohio keeps the call sign, and the same in Russia.
        let whole = [("K", "K"), ("UA", "UA"), ("UA", "UA9")].into_iter().filter(|(start, _)| country.prefix.starts_with(start));
        near(country) || whole.filter_map(|(_, all)| self.countries.starting(all)).any(|c| near(c))
    }

    fn strange(&self, call: &str, locator: Option<&str>) -> Option<Strange> {
        // These countries put no digit behind their one letter, so W32XFH has two numbers.
        let two_numbers = matches!(call.as_bytes(), [b'B' | b'F' | b'G' | b'I' | b'K' | b'M' | b'N' | b'W', a, b, ..] if a.is_ascii_digit() && b.is_ascii_digit());
        let Some(country) = self.countries.of(call, false).filter(|_| !two_numbers) else { return Some(Strange::NoCountry) };
        let locator = locator?;
        match has_land(locator)? {
            false => Some(Strange::AtSea),
            true => (!self.fits(country, locator)).then_some(Strange::Elsewhere),
        }
    }
}

/// What is strange about the call signs and the locator of a message. What was heard before is not.
fn strange(m: &Message, memory: &Memory) -> impl Iterator<Item = Strange> {
    let words: Vec<&str> = m.text.split(' ').collect();
    let locator = words.last().copied().filter(|w| is_grid(w) && *w != "RR73");
    // After CQ there can be a word for whom it is.
    let from = match &words[..] {
        ["CQ", _, from] if locator.is_none() => Some(*from),
        ["CQ", _, from, _] | [_, from, ..] => Some(*from),
        _ => None,
    };
    let one = |n: u32, call: Option<&str>, locator: Option<&str>| {
        let strange = call.filter(|_| n >= FIRST_CALL).and_then(|c| WORLD.strange(c, locator));
        strange.filter(|s| *s != Strange::NoCountry || !memory.is_known(n))
    };
    let locator = locator.filter(|l| !memory.is_known_at(m.from, l));
    [one(m.to, words.first().copied(), None), one(m.from, from, locator)].into_iter().flatten()
}

/// How much that speaks against it, as a natural logarithm.
pub fn doubt(m: &Message, memory: &Memory) -> f32 {
    strange(m, memory).map(|_| DOUBT).sum()
}

/// The same for one call sign alone, in a message of another kind.
pub fn doubt_about(call: &str) -> f32 {
    if WORLD.strange(call, None).is_some() { DOUBT } else { 0.0 }
}

/// What comes on top of that in the deep decode.
pub fn doubt_when_deep(m: &Message, memory: &Memory) -> f32 {
    if strange(m, memory).any(|s| s == Strange::AtSea) { MORE_AT_SEA } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::super::texts::{LOCATORS, locator};
    use super::*;

    #[test]
    fn what_can_exist() {
        let strange = |call: &str, locator: &str| WORLD.strange(call, Some(locator).filter(|l| !l.is_empty()));
        for (call, locator) in [
            ("PA0BWL", "JO22"), ("K1ABC", "FN42"), ("G4ABC/P", "IO91"), ("GM4ABC", "IO85"), ("JA1XYZ", "PM95"), ("ZL1ABC", "RF73"), ("EA8ABC", "IL18"),
            // Moved, with the call sign of before.
            ("KH6ABC", "EN91"), ("KL7ABC", "EM12"), ("UA9ABC", "KO85"), ("G4ABC", "IO85"),
            // Islands that are on no large map.
            ("VP8ABC", "GD18"), ("3D2ABC", "RH91"), ("KH1ABC", "AJ10"), ("W9XYZ", ""),
        ] {
            assert_eq!(strange(call, locator), None, "{call} {locator}");
        }
        assert_eq!([strange("W32XFH", ""), strange("M25RQD", ""), strange("Z70ZYG", "")], [Some(Strange::NoCountry); 3]);
        assert_eq!([strange("E77VM", ""), strange("R25ABC", ""), strange("S50XYZ", "")], [None; 3]);
        assert_eq!((strange("0S2REQ", ""), strange("QQ1ABC", "JO22")), (Some(Strange::NoCountry), Some(Strange::NoCountry)));
        assert_eq!((strange("K1ABC", "AA00"), strange("K1ABC", "HM00")), (Some(Strange::Elsewhere), Some(Strange::AtSea)));
        assert_eq!((strange("PA0BWL", "FN42"), strange("K1ABC", "JO22")), (Some(Strange::Elsewhere), Some(Strange::Elsewhere)));
        // What the deep decode once read, and nobody sent.
        assert_eq!((strange("4U8EPC", "MG83"), strange("9D2RXZ", "AF96"), strange("0S2REQ", "JB84")), (Some(Strange::AtSea), Some(Strange::AtSea), Some(Strange::NoCountry)));
    }

    #[test]
    fn it_is_a_doubt_and_not_a_ban() {
        let mut memory = Memory::default();
        let message = |a: &str, b: &str, rest: &str| Message { text: format!("{a} {b} {rest}"), to: FIRST_CALL + 1, from: FIRST_CALL + 2, odd: false, special: false, whole: vec![] };
        let weigh = |m: &Message, memory: &Memory| (doubt(m, memory), doubt_when_deep(m, memory));
        assert_eq!(weigh(&message("PA0BWL", "K1ABC", "FN42"), &memory), (0.0, 0.0));
        assert_eq!(weigh(&message("PA0BWL", "K1ABC", "RR73"), &memory), (0.0, 0.0));
        assert_eq!(weigh(&message("PA0BWL", "K1ABC", "-12"), &memory), (0.0, 0.0));
        assert_eq!(weigh(&message("PA0BWL", "0S2REQ", "-12"), &memory), (DOUBT, 0.0));
        assert_eq!(weigh(&message("PA0BWL", "K1ABC", "JO22"), &memory), (DOUBT, 0.0));
        for text in ["CQ POTA K1ABC FN42", "CQ POTA K1ABC", "CQ K1ABC", "CQ K1ABC FN42", "CQ 040 K1ABC FN42", "PA0BWL K1ABC", "PA0BWL K1ABC R FN42"] {
            assert_eq!(weigh(&Message { text: text.into(), ..message("", "", "") }, &memory), (0.0, 0.0), "{text}");
        }
        assert_eq!(weigh(&Message { text: "CQ POTA 0S2REQ".into(), ..message("", "", "") }, &memory), (DOUBT, 0.0));
        assert_eq!(weigh(&message("CF3VSN/R", "9D2RXZ", "R AF96"), &memory), (DOUBT, MORE_AT_SEA));
        // China has no call signs with BB either.
        assert_eq!(weigh(&message("BB0ZWK/R", "4U8EPC", "MG83"), &memory), (2.0 * DOUBT, MORE_AT_SEA));
        // Heard before at that place.
        let number = (0..LOCATORS).find(|n| locator(*n) == "HM00").unwrap();
        memory.locators.insert(FIRST_CALL + 2, number);
        assert_eq!(weigh(&message("PA0BWL", "K1ABC", "HM00"), &memory), (0.0, 0.0));
    }
}
