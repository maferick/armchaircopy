//! From the 77 bits of a message to its text, for the kinds that are normal on the air. Those of contests are in
//! [`crate::packing`], and what is left goes to ft8_lib.

use crate::packing::{self, Calls};

/// The characters of a call sign, with the names from `std_call_to_c28.f90`, which the makers published with their article.
const A1: &[u8] = b" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const A2: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const A4: &[u8] = b" ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const CALL: &[u8] = b" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ/";
const FREE: &[u8] = b" 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ+-./?";

/// A call sign is a number of 28 bits. Below this it is a word such as CQ.
pub const FIRST_SHORT: u32 = 2_063_592;
/// From here on it is a real call sign, before that a short number that stands for one.
pub const FIRST_CALL: u32 = FIRST_SHORT + 4_194_304;
pub const CQ: u32 = 2;
/// The 15 bits at the end are a locator below this, and above it one of these, or a report.
pub const LOCATORS: u32 = 32_400;
pub const NOTHING: u32 = LOCATORS + 1;
pub const RRR: u32 = LOCATORS + 2;
pub const RR73: u32 = LOCATORS + 3;
pub const BYE: u32 = LOCATORS + 4;
/// A report of 0 dB.
pub const REPORT: u32 = LOCATORS + 35;
/// RR73 also looks like a locator, and some programs send it that way.
pub const RR73_AS_LOCATOR: u32 = 32_373;

/// The number in these bits. The first bit counts most.
pub fn get(m: u128, at: usize, n: usize) -> u32 {
    (0..n).fold(0, |v, i| v << 1 | (m >> (at + i) & 1) as u32)
}

fn long(m: u128, at: usize, n: usize) -> u128 {
    (0..n).fold(0, |v, i| v << 1 | m >> (at + i) & 1)
}

fn put(m: &mut u128, at: usize, n: usize, v: u32) {
    for i in 0..n {
        *m |= u128::from(v >> (n - 1 - i) & 1) << (at + i);
    }
}

/// A normal message from its parts: who to, who from, whether there is an R before the rest, and the rest.
pub fn normal(to: u32, from: u32, r: u32, rest: u32) -> u128 {
    let mut m = 0;
    for (at, n, v) in [(0, 28, to), (29, 28, from), (58, 1, r), (59, 15, rest), (74, 3, 1)] {
        put(&mut m, at, n, v);
    }
    m
}

/// The number of a normal call sign, the opposite of [`call_of`]. None if it does not fit in 28 bits.
pub fn number_of(call: &str) -> Option<u32> {
    let main = call.strip_suffix("/P").or(call.strip_suffix("/R")).unwrap_or(call);
    let main = match (main.strip_prefix("3DA0"), main.strip_prefix("3X")) {
        (Some(rest), _) => format!("3D0{rest}"),
        (_, Some(rest)) => format!("Q{rest}"),
        _ => main.to_string(),
    };
    // The digit comes third.
    let main = if main.as_bytes().get(2).is_some_and(u8::is_ascii_digit) { main } else { format!(" {main}") };
    let mut left = main.bytes();
    let number = [A1, A2, &A2[..10], A4, A4, A4].iter().try_fold(0, |n, alphabet| {
        let letter = left.next().unwrap_or(b' ');
        let place = alphabet.iter().position(|a| *a == letter)?;
        Some(n * alphabet.len() as u32 + place as u32)
    })?;
    (left.next().is_none() && plausible(call)).then_some(FIRST_CALL + number)
}

fn letters<const N: usize>(mut v: u128, alphabet: &[u8]) -> Option<String> {
    let mut s = [0u8; N];
    for c in s.iter_mut().rev() {
        *c = alphabet[(v % alphabet.len() as u128) as usize];
        v /= alphabet.len() as u128;
    }
    let text = String::from_utf8_lossy(&s).trim().to_string();
    (v == 0 && !text.is_empty()).then_some(text)
}

fn call_of(n: u32, calls: &Calls) -> Option<String> {
    match n {
        0 => return Some("DE".into()),
        1 => return Some("QRZ".into()),
        CQ => return Some("CQ".into()),
        3..=1002 => return Some(format!("CQ {:03}", n - 3)),
        1003..=532_443 => return letters::<4>(u128::from(n - 1003), A4).filter(|t| !t.contains(' ')).map(|t| format!("CQ {t}")),
        532_444..FIRST_SHORT => return None,
        FIRST_SHORT..FIRST_CALL => return Some(calls.show(n - FIRST_SHORT, 22)),
        FIRST_CALL.. => {}
    }
    let mut v = (n - FIRST_CALL) as usize;
    let mut s = [0u8; 6];
    for (c, alphabet) in s.iter_mut().zip([A1, A2, &A2[..10], A4, A4, A4]).rev() {
        *c = alphabet[v % alphabet.len()];
        v /= alphabet.len();
    }
    let t = String::from_utf8_lossy(&s).trim().to_string();
    if v != 0 || t.contains(' ') || t.len() < 3 {
        return None;
    }
    // Two countries with call signs that do not fit in the normal shape.
    Some(match t.strip_prefix("3D0") {
        Some(rest) => format!("3DA0{rest}"),
        None if t.starts_with('Q') && t.as_bytes()[1].is_ascii_alphabetic() => format!("3X{}", &t[1..]),
        None => t,
    })
}

pub fn locator(g: u32) -> String {
    let c = |first: u8, v: u32| (first + v as u8) as char;
    [c(b'A', g / 1800), c(b'A', g / 100 % 18), c(b'0', g / 10 % 10), c(b'0', g % 10)].iter().collect()
}

pub struct Message {
    pub text: String,
    /// Who to and who from, as numbers. Both 0 when it is not a normal message.
    pub to: u32,
    pub from: u32,
    /// Hardly ever heard, so it takes more to believe it.
    pub odd: bool,
    /// Of a contest or an expedition.
    pub special: bool,
}

/// None if these bits cannot be a message.
pub fn read(m: u128, calls: &Calls) -> Option<Message> {
    let other = |text: String, odd| Some(Message { text, to: 0, from: 0, odd, special: false });
    match (get(m, 74, 3), get(m, 71, 3)) {
        (0, 0) => other(letters::<13>(long(m, 0, 71), FREE)?, true),
        (0, 1) => {
            let (a, b) = (call_of(get(m, 0, 28), calls)?, call_of(get(m, 28, 28), calls)?);
            let db = get(m, 66, 5) as i32 * 2 - 30;
            let fine = !a.starts_with("CQ") && !b.starts_with("CQ");
            let text = format!("{a} RR73; {b} {} {db:+03}", calls.show(get(m, 56, 10), 10));
            fine.then_some(Message { special: true, ..other(text, true)? })
        }
        (kind @ (1 | 2), _) => read_normal(m, kind, calls),
        (4, _) => {
            let from = letters::<11>(long(m, 12, 58), CALL).filter(|t| !t.contains(' ') && t.len() >= 3)?;
            let (turned, says, cq) = (get(m, 70, 1) == 1, get(m, 71, 2), get(m, 73, 1) == 1);
            let odd = !plausible(&from);
            if cq {
                return other(format!("CQ {from}"), odd).filter(|_| says == 0 && !turned);
            }
            let short = calls.show(get(m, 0, 12), 12);
            let (a, b) = if turned { (from, short) } else { (short, from) };
            other(format!("{a} {b}{}", ["", " RRR", " RR73", " 73"][says as usize]), odd)
        }
        _ => {
            let bytes = std::array::from_fn(|i| (get(m & ((1 << 77) - 1), i * 8, 8)) as u8);
            // Ours begins with the highest bit of the first byte.
            match packing::unpack(&bytes, calls) {
                Some(text) => Some(Message { special: true, ..other(text, true)? }),
                None => other(crate::decoder::ft8lib::text_of_bits(bytes)?, true),
            }
        }
    }
}

fn read_normal(m: u128, kind: u32, calls: &Calls) -> Option<Message> {
    let (to, from) = (get(m, 0, 28), get(m, 29, 28));
    let (to_stroke, from_stroke, r, rest) = (get(m, 28, 1) == 1, get(m, 57, 1) == 1, get(m, 58, 1) == 1, get(m, 59, 15));
    let (mut a, mut b) = (call_of(to, calls)?, call_of(from, calls)?);
    if from < FIRST_SHORT || to >= FIRST_SHORT && to == from {
        return None;
    }
    let cq = a.starts_with("CQ");
    if to_stroke && (cq || a.starts_with('<')) || from_stroke && b.starts_with('<') || cq && (rest > NOTHING || r) {
        return None;
    }
    let stroke = if kind == 1 { "/R" } else { "/P" };
    if to_stroke {
        a += stroke;
    }
    if from_stroke {
        b += stroke;
    }
    let says = match rest {
        _ if rest < LOCATORS => format!("{}{}", if r { "R " } else { "" }, locator(rest)),
        NOTHING if !r => String::new(),
        RRR if !r => "RRR".into(),
        RR73 if !r => "RR73".into(),
        BYE if !r => "73".into(),
        32_405..=32_500 => format!("{}{:+03}", if r { "R" } else { "" }, rest as i32 - REPORT as i32),
        _ => return None,
    };
    let odd = to_stroke || from_stroke || r && rest < LOCATORS || to < CQ || (3..=1002).contains(&to) || rest > REPORT + 30;
    Some(Message { text: format!("{a} {b} {says}").trim_end().into(), to, from, odd, special: r && rest < LOCATORS })
}

/// Whether it has the shape of a call sign: with a digit, and a letter at the end.
pub fn plausible(call: &str) -> bool {
    let main = call.split('/').max_by_key(|p| p.len()).unwrap_or(call).as_bytes();
    let digits = main.iter().filter(|b| b.is_ascii_digit()).count();
    let starts_with_two = main.iter().take(2).all(u8::is_ascii_digit);
    call.split('/').count() <= 2
        && main.len() >= 3
        && (1..=5).contains(&digits)
        && main.last().is_some_and(u8::is_ascii_alphabetic)
        && !starts_with_two
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::own::shape::{Ft8, Shape, symbol_of};
    use crate::decoder::tones_of;
    use crate::mode::Mode;

    #[test]
    fn reads_what_ft8_lib_writes() {
        let mut calls = Calls::default();
        calls.learn("PJ4/K1ABC");
        for text in [
            "CQ K1ABC FN42", "CQ DX K1ABC FN42", "CQ 040 K1ABC FN42", "K1ABC W9XYZ -07", "PA0XYZ DL1AB R+03", "W9XYZ G4A RR73",
            "K1ABC W9XYZ", "CQ 9A9A JN75", "K1ABC W9XYZ RRR", "K1ABC W9XYZ 73", "K1ABC W9XYZ R FN42", "CQ PJ4/K1ABC",
            "CQ G4ABC/P IO91", "K1ABC/R W9XYZ EN37", "TNX BOB 73 GL",
        ] {
            let tones = tones_of(Mode::Ft8, text).unwrap_or_else(|| panic!("{text}"));
            let group = |g: usize| Ft8::GRAY.iter().position(|t| *t == tones[symbol_of::<Ft8>(g)]).unwrap();
            let bits = (0..Ft8::DATA).flat_map(|g| (0..3).map(move |i| group(g) >> (2 - i) & 1));
            let m = bits.take(77).enumerate().fold(0, |m, (i, b)| m | (b as u128) << i);
            assert_eq!(read(m, &calls).unwrap().text, text);
        }
        for call in ["PA0BWL", "K1ABC", "9A9A", "G4A", "3DA0XYZ", "3XY1A", "EA6EE", "K1A"] {
            assert_eq!(number_of(call).and_then(|n| call_of(n, &calls)).as_deref(), Some(call));
        }
        assert_eq!([number_of("PJ4/K1ABC"), number_of(""), number_of("pa0bwl"), number_of("PA0BWLX")], [None; 4]);
        // A call sign that travels as a number.
        let number = packing::number_of("PJ4/K1ABC");
        let m = normal(number_of("W9XYZ").unwrap(), FIRST_SHORT + number, 1, REPORT - 12);
        assert_eq!(read(m, &calls).unwrap().text, "W9XYZ <PJ4/K1ABC> R-12");
        assert_eq!(read(m, &Calls::default()).unwrap().text, "W9XYZ <...> R-12");
        let m = normal(CQ, FIRST_CALL + 1_000_000, 0, NOTHING);
        assert!(read(m, &calls).unwrap().text.starts_with("CQ ") && read(m ^ 1 << 58, &calls).is_none());
    }
}
