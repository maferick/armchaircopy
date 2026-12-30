//! The messages of contests and of expeditions, as the 77 bits that travel, and back.
//!
//! The messages of a normal contact are in `decoder/own/texts.rs`. These are the others:
//!
//! | kind | looks like                         | used in                          |
//! |------|------------------------------------|----------------------------------|
//! | 0.1  | K1ABC RR73; W9XYZ <KH1/KH7Z> -08   | an expedition, to two at once    |
//! | 0.3  | W9XYZ K1ABC R 2B EMA               | Field Day, up to 16 transmitters |
//! | 0.4  | W9XYZ K1ABC 32A EMA                | Field Day, 17 to 32              |
//! | 3    | TU; W9XYZ K1ABC R 579 MA           | FT Roundup                       |
//! | 5    | <PA3XYZ> <G4ABC/P> R 590003 IO91NP | EU VHF Contest                   |
//!
//! Written from the description in QEX, "The FT4 and FT8 Communication Protocols", and after reading `packjt77.f90` of
//! WSJT-X. The code is our own.

use std::collections::BTreeMap;

/// The 77 bits, from the highest bit of the first byte on.
pub type Payload = [u8; 10];

/// More than a day of a busy band.
const MAX_CALLS: usize = 20_000;

/// Call signs that were heard. Some messages carry only a number that stands for one, of 22 bits or fewer.
#[derive(Default)]
pub struct Calls {
    /// Each with whether it was heard more than once.
    heard: BTreeMap<u32, (String, bool)>,
    /// This station and the one it is in contact with. On a busy band many call signs share a short number, and
    /// then it is one of these.
    pub ours: Vec<String>,
}

impl Calls {
    pub fn learn(&mut self, call: &str) {
        if self.heard.len() >= MAX_CALLS {
            self.heard.clear();
        }
        let number = number_of(call);
        let again = self.heard.get(&number).is_some_and(|h| h.0 == call);
        self.heard.insert(number, (call.into(), again));
    }

    /// Whether it was heard more than once, or is one of ours. A station that is heard once, and happens to have the same
    /// short number as another, is easily taken for that other one.
    pub fn is_familiar(&self, call: &str) -> bool {
        self.ours.iter().any(|c| c == call) || self.heard.get(&number_of(call)).is_some_and(|h| h.0 == call && h.1)
    }

    /// The call sign for the first `bits` of its number. Two that fit are none: better no call sign than a wrong one.
    pub fn find(&self, number: u32, bits: u32) -> Option<&str> {
        let fits = |n: u32| n >> (22 - bits) == number;
        if let Some(call) = self.ours.iter().find(|c| fits(number_of(c))) {
            return Some(call);
        }
        let shift = 22 - bits;
        let mut fitting = self.heard.range(number << shift..(number + 1) << shift);
        fitting.next().filter(|_| fitting.next().is_none()).map(|(_, (call, _))| call.as_str())
    }

    /// The same, as it stands in a message.
    pub fn show(&self, number: u32, bits: u32) -> String {
        format!("<{}>", self.find(number, bits).unwrap_or("..."))
    }
}

/// The call signs in the text of a contest or an expedition. Those between < and > travel as a number.
pub fn calls_in(text: &str) -> impl Iterator<Item = &str> {
    let text = text.strip_prefix("TU; ").unwrap_or(text);
    // What a contest is about comes after the first two words, and those of an expedition stand around RR73.
    let two = if text.contains(" RR73; ") { [0, 2, 3] } else { [0, 1, 1] };
    text.split(' ').enumerate().filter(move |(i, _)| two.contains(i)).map(|(_, w)| w)
}

/// The sections of Field Day, from number 1. The order is a part of the protocol, and was taken from the list `csec` in
/// `packjt77.f90` of WSJT-X. The file that the makers published with their article, `arrl_rac_sections.txt`, has an older list:
/// GTA, MAR and NT where GH, NS and TER are now, and no PE and NB. The names are from the ARRL.
pub const SECTIONS: [&str; 86] = [
    "AB", "AK", "AL", "AR", "AZ", "BC", "CO", "CT", "DE", "EB", "EMA", "ENY", "EPA", "EWA", "GA", "GH", "IA", "ID", "IL", "IN", "KS", "KY",
    "LA", "LAX", "NS", "MB", "MDC", "ME", "MI", "MN", "MO", "MS", "MT", "NC", "ND", "NE", "NFL", "NH", "NL", "NLI", "NM", "NNJ", "NNY",
    "TER", "NTX", "NV", "OH", "OK", "ONE", "ONN", "ONS", "OR", "ORG", "PAC", "PR", "QC", "RI", "SB", "SC", "SCV", "SD", "SDG", "SF", "SFL",
    "SJV", "SK", "SNJ", "STX", "SV", "TN", "UT", "VA", "VI", "VT", "WCF", "WI", "WMA", "WNY", "WPA", "WTX", "WV", "WWA", "WY", "DX", "PE",
    "NB",
];

/// The states and provinces of FT Roundup, from number 1. After them come X01 to X99. The order is a part of the protocol,
/// and was taken from the list `cmult` in `packjt77.f90` of WSJT-X. The file with the article,
/// `states_provinces.txt`, has the first 65 and stops at DC.
pub const STATES: [&str; 72] = [
    "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "FL", "GA", "HI", "ID", "IL", "IN", "IA", "KS", "KY", "LA", "ME", "MD", "MA", "MI", "MN",
    "MS", "MO", "MT", "NE", "NV", "NH", "NJ", "NM", "NY", "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD", "TN", "TX", "UT", "VT", "VA",
    "WA", "WV", "WI", "WY", "NB", "NS", "QC", "ON", "MB", "SK", "AB", "BC", "NWT", "NF", "LB", "NU", "YT", "PEI", "DC", "DR", "FR", "GD", "GR",
    "OV", "ZH", "ZL",
];

/// The highest number of a contact that fits.
pub const MOST_ROUNDUP: u32 = 7999;
pub const MOST_VHF: u32 = 2047;

/// Numbers below this stand for CQ and the like, and then come the call signs that travel as a number.
const TOKENS: u32 = 2_063_592;
const NUMBERS: u32 = 1 << 22;

/// The number that stands for a call sign.
pub fn number_of(call: &str) -> u32 {
    const LETTERS: &[u8] = b" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/";
    let digit = |b: u8| LETTERS.iter().position(|l| *l == b).unwrap_or(0) as u64;
    let n = call.bytes().chain(std::iter::repeat(b' ')).take(11).fold(0u64, |n, b| n * 38 + digit(b));
    (n.wrapping_mul(47_055_833_459) >> 42) as u32
}

/// A row of bits that numbers go into.
#[derive(Default)]
struct Writer(u128);

impl Writer {
    fn put(mut self, value: u32, bits: u32) -> Writer {
        self.0 = self.0 << bits | value as u128;
        self
    }

    /// `kind` has the last bits: three, or six.
    fn done(self) -> Payload {
        (self.0 << 3).to_be_bytes()[6..].try_into().expect("16 less 6 is 10")
    }
}

/// And that they come out of.
struct Reader(u128, u32);

impl Reader {
    fn new(p: &Payload) -> Reader {
        Reader(p.iter().fold(0, |n, b| n << 8 | *b as u128) >> 3, 77)
    }

    fn get(&mut self, bits: u32) -> u32 {
        self.1 -= bits;
        (self.0 >> self.1) as u32 & ((1 << bits) - 1)
    }
}

const FIRST: &[u8] = b" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// A call sign in 28 bits: whole if it has the usual shape, and as its number if not.
fn pack_call(call: &str) -> u32 {
    whole(call).map_or_else(|| TOKENS + number_of(call), |n| TOKENS + NUMBERS + n)
}

/// A call sign of the usual shape as a number: one or two characters, a digit, and up to three letters.
///
/// Those of Eswatini (3DA0) and most of Guinea (3XY1) have more before the digit. There is a shorter way to write them, but other
/// programs show that as 3D0 or not at all, so they travel as any other long call sign.
pub fn whole(call: &str) -> Option<u32> {
    let b = call.as_bytes();
    let digit = b.iter().rposition(u8::is_ascii_digit).filter(|d| (1..=2).contains(d))?;
    if b.len() > digit + 4 || digit == 1 && !b[0].is_ascii_uppercase() {
        return None;
    }
    // The digit is always at the third place.
    let mut six = [b' '; 6];
    six[2 - digit..2 - digit + b.len()].copy_from_slice(b);
    let at = |letters: &[u8], c: u8| letters.iter().position(|l| *l == c).map(|i| i as u32);
    let mut n = at(FIRST, six[0])? * 36 + at(&FIRST[1..], six[1])?;
    n = n * 10 + at(&FIRST[1..11], six[2])?;
    for c in &six[3..] {
        n = n * 27 + if *c == b' ' { 0 } else { at(&FIRST[11..], *c)? + 1 };
    }
    // Letters after a gap do not come back as they were.
    (whole_text(n).as_deref() == Some(call)).then_some(n)
}

fn whole_text(mut n: u32) -> Option<String> {
    let mut six = [b' '; 6];
    for c in six[3..].iter_mut().rev() {
        *c = if n.is_multiple_of(27) { b' ' } else { FIRST[10 + n as usize % 27] };
        n /= 27;
    }
    six[2] = FIRST[1 + n as usize % 10];
    n /= 10;
    six[1] = FIRST[1 + n as usize % 36];
    six[0] = *FIRST.get(n as usize / 36)?;
    let text = String::from_utf8(six.to_vec()).ok()?.trim().to_string();
    Some(match text.strip_prefix('Q') {
        _ if text.starts_with("3D0") => text.replacen("3D0", "3DA0", 1),
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => format!("3X{rest}"),
        _ => text,
    })
}

/// None for what cannot be a call sign here, such as CQ.
fn unpack_call(n: u32, calls: &Calls) -> Option<String> {
    let n = n.checked_sub(TOKENS)?;
    match n.checked_sub(NUMBERS) {
        None => Some(calls.show(n, 22)),
        Some(n) => whole_text(n).filter(|c| crate::message::is_call(c)),
    }
}

fn pack_grid(g: &str) -> Option<u32> {
    let g = g.as_bytes();
    let letter = |i: usize, most: u8| g[i].checked_sub(b'A').filter(|n| *n < most).map(|n| n as u32);
    let digit = |i: usize| g[i].checked_sub(b'0').filter(|n| *n < 10).map(|n| n as u32);
    if g.len() != 6 {
        return None;
    }
    let field = (letter(0, 18)? * 18 + letter(1, 18)?) * 10 + digit(2)?;
    Some(((field * 10 + digit(3)?) * 24 + letter(4, 24)?) * 24 + letter(5, 24)?)
}

fn unpack_grid(mut n: u32) -> Option<String> {
    let mut out = [0u8; 6];
    for (i, (zero, base)) in [(b'A', 18), (b'A', 18), (b'0', 10), (b'0', 10), (b'A', 24), (b'A', 24)].into_iter().enumerate().rev() {
        out[i] = zero + (n % base) as u8;
        n /= base;
    }
    (n == 0).then(|| out.iter().map(|b| *b as char).collect())
}

/// The strength from 519 to 599, or from 51 to 59, as three bits.
fn pack_strength(s: &str) -> Option<u32> {
    let n = s.strip_prefix('5')?.chars().next()?.to_digit(10)?;
    n.checked_sub(2).filter(|n| *n < 8)
}

fn state_name(n: u32) -> Option<String> {
    let i = n.checked_sub(1)? as usize;
    match STATES.get(i) {
        Some(s) => Some(s.to_string()),
        None => Some(i + 1 - STATES.len()).filter(|n| *n <= 99).map(|n| format!("X{n:02}")),
    }
}

/// A call sign as it is written in a message.
fn plain(word: &str) -> Option<&str> {
    Some(word.trim_matches(['<', '>'])).filter(|c| crate::message::is_call(c))
}

/// The bits of a message of one of these kinds. None: it is not one of them, or something in it does not fit.
pub fn pack(text: &str) -> Option<Payload> {
    let words: Vec<&str> = text.split(' ').collect();
    // Two stations at once.
    if let [done, "RR73;", next, from, db] = words[..] {
        let (done, next, from) = (whole(plain(done)?)?, whole(plain(next)?)?, plain(from)?);
        let db: i32 = db.strip_prefix('+').unwrap_or(db).parse().ok()?;
        let steps = (-30..=32).contains(&db).then_some((db + 30) as u32).filter(|n| n.is_multiple_of(2))? / 2;
        let whole = |n: u32| TOKENS + NUMBERS + n;
        return Some(Writer::default().put(whole(done), 28).put(whole(next), 28).put(number_of(from) >> 12, 10).put(steps, 5).put(1, 3).put(0, 3).done());
    }
    let (thanks, words) = match &words[..] {
        ["TU;", rest @ ..] => (true, rest),
        all => (false, all),
    };
    let (to, from, roger, a, b) = match words {
        [to, from, "R", a, b] => (plain(to)?, plain(from)?, 1, *a, *b),
        [to, from, a, b] => (plain(to)?, plain(from)?, 0, *a, *b),
        _ => return None,
    };
    if !a.is_ascii() {
        return None;
    }
    let digits = a.len() - a.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let both = Writer::default();
    match (digits, a.len() - digits) {
        // 16A EMA
        (1 | 2, 1) if !thanks => {
            let many: u32 = a[..digits].parse().ok().filter(|n| (1..=32).contains(n) && !a.starts_with('0'))?;
            let class = a.as_bytes()[digits].checked_sub(b'A').filter(|c| *c < 8)?;
            let section = SECTIONS.iter().position(|s| *s == b)? as u32 + 1;
            let both = both.put(pack_call(to), 28).put(pack_call(from), 28).put(roger, 1);
            Some(both.put((many - 1) % 16, 4).put(class as u32, 3).put(section, 7).put(3 + (many - 1) / 16, 3).put(0, 3).done())
        }
        // 579 MA, or 579 0013
        (3, 0) if a.ends_with('9') => {
            let what = match b.parse::<u32>() {
                Ok(n) => Some(n).filter(|n| b.len() == 4 && (1..=MOST_ROUNDUP).contains(n))?,
                Err(_) => 8000 + (1..=171).find(|n| state_name(*n).as_deref() == Some(b))?,
            };
            let both = both.put(thanks as u32, 1).put(pack_call(to), 28).put(pack_call(from), 28).put(roger, 1);
            Some(both.put(pack_strength(a)?, 3).put(what, 13).put(3, 3).done())
        }
        // 590003 IO91NP
        (6, 0) if !thanks => {
            let number: u32 = a[2..].parse().ok().filter(|n| *n <= MOST_VHF)?;
            let both = both.put(number_of(to) >> 10, 12).put(number_of(from), 22).put(roger, 1);
            Some(both.put(pack_strength(a)?, 3).put(number, 11).put(pack_grid(b)?, 25).put(5, 3).done())
        }
        _ => None,
    }
}

/// The text of a message of one of these kinds. None: it is of another kind, or it makes no sense. Keeps the call
/// signs that it finds.
pub fn unpack(p: &Payload, calls: &Calls) -> Option<String> {
    let kind = p[9] >> 3 & 7;
    let sub = (p[8] & 1) << 2 | p[9] >> 6;
    let mut r = Reader::new(p);
    let roger = |r: u32| if r == 1 { "R " } else { "" };
    match (kind, sub) {
        (0, 1) => {
            let (done, next) = (unpack_call(r.get(28), calls)?, unpack_call(r.get(28), calls)?);
            let from = calls.show(r.get(10), 10);
            Some(format!("{done} RR73; {next} {from} {}", crate::message::report(r.get(5) as i32 * 2 - 30)))
        }
        (0, 3 | 4) => {
            let (to, from) = (unpack_call(r.get(28), calls)?, unpack_call(r.get(28), calls)?);
            let (roger, many, class) = (roger(r.get(1)), r.get(4) + 1 + (sub as u32 - 3) * 16, (b'A' + r.get(3) as u8) as char);
            let section = SECTIONS.get((r.get(7) as usize).checked_sub(1)?)?;
            Some(format!("{to} {from} {roger}{many}{class} {section}"))
        }
        (3, _) => {
            let thanks = if r.get(1) == 1 { "TU; " } else { "" };
            let (to, from) = (unpack_call(r.get(28), calls)?, unpack_call(r.get(28), calls)?);
            let (roger, strength, what) = (roger(r.get(1)), r.get(3) + 2, r.get(13));
            let what = match what {
                1..=MOST_ROUNDUP => format!("{what:04}"),
                _ => state_name(what.checked_sub(8000)?)?,
            };
            Some(format!("{thanks}{to} {from} {roger}5{strength}9 {what}"))
        }
        (5, _) => {
            let (to, from) = (r.get(12), r.get(22));
            let (to, from) = (calls.show(to, 12), calls.show(from, 22));
            let (roger, strength, number) = (roger(r.get(1)), r.get(3) + 52, r.get(11));
            Some(format!("{to} {from} {roger}{strength}{number:04} {}", unpack_grid(r.get(25))?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        for text in [
            "K1ABC RR73; W9XYZ <KH1/KH7Z> -08",
            "PA3XYZ RR73; G4ABC <PJ4/K1ABC> +12",
            "W9XYZ K1ABC 6A WI",
            "W9XYZ K1ABC R 2B EMA",
            "WA9XYZ KA1ABC R 16A EMA",
            "WA9XYZ KA1ABC 17F NB",
            "WA9XYZ G8ABC R 32A DX",
            "K1ABC W9XYZ 579 WI",
            "TU; W9XYZ K1ABC R 589 MA",
            "K1ABC G3AAA 529 0013",
            "K1ABC G3AAA R 599 7999",
            "K1ABC PA0BWL 559 X99",
            "<PJ4/K1ABC> PA0BWL 559 0001",
            "<PA3XYZ> <G4ABC/P> 590003 IO91NP",
            "<G4ABC/P> <PA9XYZ> R 522047 JO22DB",
        ] {
            let p = pack(text).unwrap_or_else(|| panic!("{text}"));
            let mut calls = Calls { ours: vec![text.split([' ', '<', '>']).find(|w| !w.is_empty()).unwrap().into()], ..Calls::default() };
            for c in ["KH1/KH7Z", "PJ4/K1ABC", "PA3XYZ", "G4ABC/P", "PA9XYZ"] {
                calls.learn(c);
            }
            assert_eq!(unpack(&p, &calls).as_deref(), Some(text));
        }
        let p = pack("PA3XYZ RR73; G4ABC PJ4/K1ABC +12").unwrap();
        assert_eq!(unpack(&p, &Calls::default()).unwrap(), "PA3XYZ RR73; G4ABC <...> +12");
    }

    #[test]
    fn short_numbers_on_a_busy_band() {
        let mut calls = Calls::default();
        for i in 0..3000u32 {
            calls.learn(&format!("K{}{}{}{}", i % 10, (b'A' + (i / 10 % 26) as u8) as char, (b'A' + (i / 260 % 26) as u8) as char, 'Q'));
        }
        let of_two = |text: &str| calls_in(text).map(String::from).collect::<Vec<_>>();
        assert_eq!(of_two("TU; K1ABC <PJ4/K1ABC> R 579 MA"), ["K1ABC", "<PJ4/K1ABC>"]);
        assert_eq!(of_two("K1ABC RR73; W9XYZ <...> -08"), ["K1ABC", "W9XYZ", "<...>"]);
        calls.learn("KH1/KH7Z");
        let number = number_of("KH1/KH7Z");
        assert_eq!((calls.find(number, 22), calls.find(number >> 12, 10)), (Some("KH1/KH7Z"), None));
        calls.ours = vec!["PA0BWL".into(), "KH1/KH7Z".into()];
        assert_eq!(calls.find(number >> 12, 10), Some("KH1/KH7Z"));
    }

    #[test]
    fn what_does_not_fit() {
        for text in [
            "CQ K1ABC FN42",
            "K1ABC W9XYZ RR73",
            "K1ABC W9XYZ R-12",
            "K1ABC RR73; W9XYZ <KH1/KH7Z> -07",
            "K1ABC RR73; W9XYZ/P <KH1/KH7Z> -08",
            "W9XYZ K1ABC 33A EMA",
            "W9XYZ K1ABC 0A EMA",
            "W9XYZ K1ABC 2J EMA",
            "W9XYZ K1ABC 2B XYZ",
            "TU; W9XYZ K1ABC 2B EMA",
            "K1ABC W9XYZ 579 13",
            "K1ABC W9XYZ 579 8000",
            "K1ABC W9XYZ 519 0013",
            "K1ABC W9XYZ 575 0013",
            "PA3XYZ G4ABC 592048 IO91NP",
            "PA3XYZ G4ABC 590003 IO91",
            "HELLO THERE 579 MA",
            "",
        ] {
            assert_eq!(pack(text), None, "{text}");
        }
        // Bits that nobody sends.
        assert_eq!(unpack(&[0xff; 10], &Calls::default()), None);
        assert_eq!(unpack(&[0; 10], &Calls::default()), None);
    }

    #[test]
    fn call_signs() {
        for c in ["K1ABC", "PA0BWL", "9A1A", "W1AW", "KH7Z", "3D2AB", "3X1A"] {
            assert_eq!(whole(c).and_then(whole_text).as_deref(), Some(c));
        }
        for c in ["PJ4/K1ABC", "K1ABC/P", "PA150BWL", "11ABC", "YW18FIFA", "3DA0XYZ", "3XY1A", "3D0XYZ"] {
            assert_eq!(whole(c), None, "{c}");
        }
        // Who sends those two the short way is read all the same.
        let short = |c: &[u8]| c.iter().zip([37u32, 36, 10, 27, 27, 27]).fold(0, |n, (c, size)| {
            let alphabet = [FIRST, &FIRST[1..], &FIRST[1..11], b" ABCDEFGHIJKLMNOPQRSTUVWXYZ"][match size { 37 => 0, 36 => 1, 10 => 2, _ => 3 }];
            n * size + alphabet.iter().position(|a| a == c).unwrap() as u32
        });
        assert_eq!([whole_text(short(b"3D0XYZ")).unwrap(), whole_text(short(b"QY1A  ")).unwrap()], ["3DA0XYZ", "3XY1A"]);
        // The lists have no name twice, or one of them could not be sent.
        assert!(SECTIONS.iter().enumerate().all(|(i, s)| !SECTIONS[..i].contains(s)));
        assert!(STATES.iter().enumerate().all(|(i, s)| !STATES[..i].contains(s)));
        assert_eq!((state_name(171).as_deref(), state_name(172), state_name(0)), (Some("X99"), None, None));
    }
}
