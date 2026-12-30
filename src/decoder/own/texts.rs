//! From the 77 bits of a message to its text and back, for the kinds that are normal on the air. Those of contests are in
//! [`crate::packing`].

use crate::message::{is_call, is_grid, is_whole_call};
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
/// The reports from -50 to -31 come after those up to +50.
const LOW_REPORTS: i32 = 101;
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
    packing::whole(main).filter(|_| plausible(call)).map(|n| FIRST_CALL + n)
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
    if v != 0 || t.contains(' ') || t.len() < 3 || s[..2].iter().all(|c| !c.is_ascii_uppercase()) {
        return None;
    }
    // Two countries with call signs that do not fit in the normal shape. Nearly everybody sends those as any other long one, but
    // some programs do it this way.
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

#[derive(Clone)]
pub struct Message {
    pub text: String,
    /// Who to and who from, as numbers. Both 0 when it is not a normal message.
    pub to: u32,
    pub from: u32,
    /// Hardly ever heard, so it takes more to believe it.
    pub odd: bool,
    /// Of a contest or an expedition.
    pub special: bool,
    /// The call signs that stand whole in it, where a call sign belongs.
    pub whole: Vec<String>,
}

/// None if these bits cannot be a message.
pub fn read(m: u128, calls: &Calls) -> Option<Message> {
    let other = |text: String, odd| Some(Message { text, to: 0, from: 0, odd, special: false, whole: vec![] });
    let special = |text: String| {
        let whole = packing::calls_in(&text).filter(|c| !c.starts_with('<')).map(String::from).collect();
        Some(Message { text, to: 0, from: 0, odd: true, special: true, whole })
    };
    match (get(m, 74, 3), get(m, 71, 3)) {
        (0, 0) => other(letters::<13>(long(m, 0, 71), FREE)?, true),
        (0, 1) => {
            let (done, next) = (get(m, 0, 28), get(m, 28, 28));
            if done.min(next) < FIRST_SHORT {
                return None;
            }
            let db = get(m, 66, 5) as i32 * 2 - 30;
            special(format!("{} RR73; {} {} {db:+03}", call_of(done, calls)?, call_of(next, calls)?, calls.show(get(m, 56, 10), 10)))
        }
        (kind @ (1 | 2), _) => read_normal(m, kind, calls),
        (4, _) => {
            let from = letters::<11>(long(m, 12, 58), CALL).filter(|t| !t.contains(' ') && t.len() >= 3)?;
            let (turned, says, cq) = (get(m, 70, 1) == 1, get(m, 71, 2), get(m, 73, 1) == 1);
            let (odd, whole) = (!usual(&from), vec![from.clone()]);
            if cq {
                return other(format!("CQ {from}"), odd).filter(|_| says == 0 && !turned).map(|m| Message { whole, ..m });
            }
            let short = calls.show(get(m, 0, 12), 12);
            let (a, b) = if turned { (from, short) } else { (short, from) };
            other(format!("{a} {b}{}", ["", " RRR", " RR73", " 73"][says as usize]), odd).map(|m| Message { whole, ..m })
        }
        // Measurements and the like: 71 bits that only the sender understands.
        (0, 5) => other(Some(long(m, 0, 71)).filter(|v| *v != 0).map(|v| format!("{v:X}"))?, true),
        _ => {
            let bytes = bytes_of(m);
            special(packing::unpack(&bytes, calls)?)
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
    // A station can have a call sign that begins with CQ, such as CQ7ABC.
    let cq = (CQ..FIRST_SHORT).contains(&to);
    if to_stroke && to < FIRST_CALL || from_stroke && from < FIRST_CALL || cq && (rest > NOTHING || r) {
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
        32_405..=32_505 => {
            let db = rest as i32 - REPORT as i32;
            format!("{}{:+03}", if r { "R" } else { "" }, if db > 50 { db - LOW_REPORTS } else { db })
        }
        _ => return None,
    };
    let odd = to_stroke || from_stroke || r && rest < LOCATORS || to < CQ || (3..=1002).contains(&to) || rest > REPORT + 30;
    let text = format!("{a} {b} {says}").trim_end().into();
    let whole = [(to, a), (from, b)].into_iter().filter(|(n, _)| *n >= FIRST_CALL).map(|(_, call)| call).collect();
    Some(Message { text, to, from, odd, special: r && rest < LOCATORS, whole })
}

/// The bits of a message as bytes. The first bit is the highest of the first byte.
pub fn bytes_of(m: u128) -> packing::Payload {
    std::array::from_fn(|i| get(m & ((1 << 77) - 1), i * 8, 8) as u8)
}

/// The opposite of [`letters`]: a text of at most `most` characters as a number, moved to the end.
fn number(text: &str, most: usize, alphabet: &[u8]) -> Option<u128> {
    let add = |n: u128, b: u8| Some(n * alphabet.len() as u128 + alphabet.iter().position(|a| *a == b)? as u128);
    if text.len() > most { None } else { text.bytes().try_fold(0, add).filter(|n| *n > 0) }
}

/// The bits of a message, the opposite of [`read`]. None if it cannot be sent exactly as it is written here. A call sign that
/// has to travel as a number may stand between < and >, or not.
pub fn pack(text: &str) -> Option<u128> {
    if let Some(bytes) = packing::pack(text) {
        return Some((0..77).fold(0, |m, i| m | u128::from(bytes[i / 8] >> (7 - i % 8) & 1) << i));
    }
    // What others will see, if they know the call signs.
    let plain = text.replace(['<', '>'], "");
    let mut calls = Calls::default();
    calls.ours = plain.split(' ').filter(|w| is_call(w)).map(String::from).collect();
    let right = |m: &u128| read(*m, &calls).is_some_and(|b| b.text.replace(['<', '>'], "") == plain);
    let free = || number(text, 13, FREE).map(|n| (0..71).fold(0, |m, i| m | (n >> (70 - i) & 1) << i));
    pack_call(&plain).filter(right).or_else(|| free().filter(right))
}

/// A call sign in a normal message: its number, and whether /P or /R comes after it. Without a number it only fits as a short one.
fn in_28_bits(call: &str) -> Option<(u32, Option<u32>)> {
    let kind = if call.ends_with("/P") { Some(2) } else if call.ends_with("/R") { Some(1) } else { None };
    number_of(call).map(|n| (n, kind))
}

/// CQ, or CQ with a word for whom it is, and what comes after that.
fn after_cq<'a, 'b>(words: &'b [&'a str]) -> Option<(u32, &'b [&'a str])> {
    let special = |w: &str| match w.len() {
        3 if w.bytes().all(|b| b.is_ascii_digit()) => Some(3 + w.parse::<u32>().ok()?),
        1..=4 if w.bytes().all(|b| b.is_ascii_uppercase()) => Some(1003 + number(w, 4, A4)? as u32),
        _ => None,
    };
    match words {
        ["CQ", word, rest @ ..] if rest.first().is_some_and(|c| is_whole_call(c)) && special(word).is_some() => Some((special(word)?, rest)),
        [word, rest @ ..] => ["DE", "QRZ", "CQ"].iter().position(|w| w == word).map(|n| (n as u32, rest)),
        [] => None,
    }
}

/// The bits of a message from one station to another, or to everybody. None if it is not one, such as TNX DL1ABC.
fn pack_call(text: &str) -> Option<u128> {
    let words: Vec<&str> = text.split(' ').collect();
    // A call sign has a letter before a digit. 100W has not.
    let named = |c: &str| is_call(c) && c.split('/').any(|p| p.find(|c: char| c.is_ascii_uppercase()).is_some_and(|i| p[i..].contains(|c: char| c.is_ascii_digit())));
    let (to, everybody, from, says) = match (after_cq(&words), &words[..]) {
        (Some((n, [from, says @ ..])), _) => (None, n, *from, says),
        (None, [to, from, says @ ..]) if is_whole_call(to) || !says.is_empty() && named(to) => (Some(*to), 0, *from, says),
        _ => return None,
    };
    if !is_whole_call(from) {
        return None;
    }
    let report = |s: &str| {
        let db: i32 = s.parse().ok().filter(|n| s.len() == 3 && s.starts_with(['+', '-']) && (-50..=50).contains(n))?;
        Some((REPORT as i32 + if db < -30 { db + LOW_REPORTS } else { db }) as u32)
    };
    let grid = |g: &str| {
        let b = g.as_bytes();
        is_grid(g).then(|| u32::from(b[0] - b'A') * 1800 + u32::from(b[1] - b'A') * 100 + u32::from(b[2] - b'0') * 10 + u32::from(b[3] - b'0'))
    };
    let (r, rest) = match says {
        [] => (0, NOTHING),
        ["RRR"] => (0, RRR),
        ["RR73"] => (0, RR73),
        ["73"] => (0, BYE),
        ["R", g] => (1, grid(g)?),
        [s] => match s.strip_prefix('R').and_then(report) {
            Some(n) => (1, n),
            None => (0, report(s).or_else(|| grid(s))?),
        },
        _ => return None,
    };
    let (sender, call) = (in_28_bits(from), to.map(in_28_bits));
    // A call sign that does not fit in the usual way travels whole here, so that others learn it.
    if sender.is_none() && (NOTHING..=BYE).contains(&rest) && (to.is_some() || everybody == CQ && rest == NOTHING) {
        let mut m = 0;
        let n = number(from, 11, CALL)?;
        put(&mut m, 0, 12, to.map_or(0, |c| packing::number_of(c) >> 10));
        (0..58).for_each(|i| m |= (n >> (57 - i) & 1) << (12 + i));
        put(&mut m, 71, 2, [0, 1, 2, 3][(rest - NOTHING) as usize]);
        put(&mut m, 73, 1, u32::from(to.is_none()));
        put(&mut m, 74, 3, 4);
        return Some(m);
    }
    if sender.is_none() && to.is_none() {
        return None;
    }
    let short = |c: &str| FIRST_SHORT + packing::number_of(c);
    let (from_number, from_stroke) = sender.unwrap_or_else(|| (short(from), None));
    let (to_number, to_stroke) = call.map_or((everybody, None), |c| c.unwrap_or_else(|| (short(to.unwrap_or_default()), None)));
    // One of them with /P and the other with /R does not fit.
    let kind = match (to_stroke, from_stroke) {
        (Some(a), Some(b)) if a != b => return None,
        (a, b) => a.or(b).unwrap_or(1),
    };
    let mut m = 0;
    for (at, n, v) in [(0, 28, to_number), (28, 1, to_stroke.is_some() as u32), (29, 28, from_number), (57, 1, from_stroke.is_some() as u32)] {
        put(&mut m, at, n, v);
    }
    for (at, n, v) in [(58, 1, r), (59, 15, rest), (74, 3, kind)] {
        put(&mut m, at, n, v);
    }
    Some(m)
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

/// Whether a call sign that does not fit in a normal message looks like those that are given out: a country, a number and letters, as
/// in YW18FIFA, 3DA0RU and 9A100XYZ. Perhaps with a short part before or after a stroke. A few real ones do not, such as LM9L40Y.
fn usual(call: &str) -> bool {
    let main = |c: &str| {
        let c = c.strip_prefix(|c: char| c.is_ascii_digit()).unwrap_or(c);
        let letters = c.bytes().take_while(u8::is_ascii_uppercase).count();
        let digits = c[letters..].bytes().take_while(u8::is_ascii_digit).count();
        let end = &c[letters + digits..];
        (1..=2).contains(&letters) && (1..=4).contains(&digits) && (1..=7).contains(&end.len()) && end.bytes().all(|b| b.is_ascii_uppercase())
    };
    // PJ4, VE3, 7 or QRP: a digit stands at the end or not at all, but for the first place, as in 9A or 3D2.
    let short = |c: &str| {
        let inside = c.strip_prefix(|c: char| c.is_ascii_digit()).unwrap_or(c);
        c.starts_with("VP2") && c.len() < 5 || (1..=4).contains(&c.len()) && inside.bytes().rev().skip_while(u8::is_ascii_digit).all(|b| b.is_ascii_uppercase())
    };
    match call.split_once('/') {
        None => main(call),
        Some((a, b)) => main(a) && short(b) && !b.contains('/') || short(a) && main(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bits that ft8_lib makes of a text.
    fn by_ft8_lib(text: &str) -> Option<u128> {
        #[repr(C)]
        #[derive(Default)]
        struct Bits {
            payload: [u8; 10],
            hash: u16,
        }
        unsafe extern "C" {
            fn ftx_message_encode(m: *mut Bits, calls: *mut std::ffi::c_void, text: *const std::ffi::c_char) -> std::ffi::c_int;
        }
        let (mut m, text) = (Bits::default(), std::ffi::CString::new(text).unwrap());
        // SAFETY: the text ends with a zero, and without a list of call signs ft8_lib keeps none.
        let result = unsafe { ftx_message_encode(&mut m, std::ptr::null_mut(), text.as_ptr()) };
        (result == 0).then(|| (0..77).fold(0, |bits, i| bits | u128::from(m.payload[i / 8] >> (7 - i % 8) & 1) << i))
    }

    #[test]
    fn the_same_bits_as_ft8_lib() {
        let (mut calls, long) = (Calls::default(), "PJ4/K1ABC");
        calls.learn(long);
        for text in [
            "CQ K1ABC FN42", "CQ DX K1ABC FN42", "CQ 040 K1ABC FN42", "CQ POTA K1ABC FN42", "K1ABC W9XYZ -07", "PA0XYZ DL1AB R+03", "W9XYZ G4A RR73",
            "K1ABC W9XYZ", "CQ 9A9A JN75", "K1ABC W9XYZ RRR", "K1ABC W9XYZ 73", "CQ PJ4/K1ABC", "CQ G4ABC/P IO91", "K1ABC/R W9XYZ EN37",
            "DE K1ABC FN42", "QRZ K1ABC FN42", "K1ABC W9XYZ +12", "CQ K1ABC", "G4ABC/P PA9XYZ/P JO22",
        ] {
            let m = pack(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((Some(m), read(m, &calls).unwrap().text.as_str()), (by_ft8_lib(text), text));
        }
        for text in ["K1ABC W9XYZ R FN42", "TNX BOB 73 GL", "K1ABC W9XYZ -35", "K1ABC W9XYZ R-50", "K1ABC W9XYZ +50", "+", "QRP 100W/ANT?"] {
            assert_eq!(read(pack(text).unwrap(), &calls).unwrap().text, text);
        }
        for call in ["PA0BWL", "K1ABC", "9A9A", "G4A", "EA6EE", "K1A"] {
            assert_eq!(number_of(call).and_then(|n| call_of(n, &calls)).as_deref(), Some(call));
        }
        assert_eq!([number_of(long), number_of(""), number_of("pa0bwl"), number_of("PA0BWLX"), number_of("3DA0XYZ")], [None; 5]);
        // A call sign that travels as a number.
        let number = packing::number_of(long);
        let m = normal(number_of("W9XYZ").unwrap(), FIRST_SHORT + number, 1, REPORT - 12);
        assert_eq!(read(m, &calls).unwrap().text, "W9XYZ <PJ4/K1ABC> R-12");
        assert_eq!(read(m, &Calls::default()).unwrap().text, "W9XYZ <...> R-12");
        let m = normal(CQ, FIRST_CALL + 100_000_000, 0, NOTHING);
        assert!(read(m, &calls).unwrap().text.starts_with("CQ ") && read(m ^ 1 << 58, &calls).is_none());
    }

    /// What a station sees that never heard any of these call signs.
    fn seen(text: &str) -> String {
        read(pack(text).unwrap_or_else(|| panic!("{text}")), &Calls::default()).unwrap().text
    }

    #[test]
    fn a_long_call_sign_goes_out_whole() {
        for cq in ["CQ 3DA0RU", "CQ 3XY1T", "CQ PA100BWL", "CQ YW18FIFA", "CQ OE21FTDMC", "CQ PJ4/K1ABC"] {
            assert_eq!(seen(cq), cq);
        }
        for (text, others_see) in [
            ("PA0BWL 3DA0RU", "<...> 3DA0RU"), ("PA0BWL 3DA0RU 73", "<...> 3DA0RU 73"), ("PA0BWL YW18FIFA RR73", "<...> YW18FIFA RR73"),
            // The rest leaves no room for it, so it travels as a number.
            ("3DA0RU PA0BWL JO22", "<...> PA0BWL JO22"), ("3XY1T PA0BWL -11", "<...> PA0BWL -11"), ("PA0BWL 3DA0RU R-11", "PA0BWL <...> R-11"),
            ("PJ4/K1ABC PA0BWL 73", "<...> PA0BWL 73"), ("YW18FIFA 3DA0RU -11", "<...> <...> -11"),
        ] {
            assert_eq!(seen(text), others_see, "{text}");
            let whole = pack(text).unwrap();
            let mut calls = Calls::default();
            text.split(' ').take(2).for_each(|c| calls.learn(c));
            assert_eq!(read(whole, &calls).unwrap().text.replace(['<', '>'], ""), text);
        }
        assert_eq!([pack("CQ 3DA0RU KG53XX"), pack("CQ DX PJ4/K1ABC"), pack("PA0BWL/P K1ABC/R -10")], [None; 3]);
    }

    #[test]
    fn a_text_of_a_few_words_stays_a_text() {
        for text in [
            "DL1ABC TNX", "PA0BWL QRP", "PA0BWL 100W", "TNX DL1ABC", "DL1ABC PSE", "HL3Z 7CY", "K1ABC 5W", "GL DL1ABC", "DL1ABC 73", "TNX BOB 73 GL",
            "PA0BWL/QRP 5W", "100W PA0BWL", "ANT 3EL YAGI", "CQ DX", "73",
        ] {
            assert_eq!(seen(text), text);
            assert!(read(pack(text).unwrap(), &Calls::default()).unwrap().whole.is_empty(), "{text}");
        }
        assert_eq!([pack("A TEXT OF 14 C"), pack(""), pack("SMALL letters"), pack(" A"), pack("A ")], [None; 5]);
    }

    #[test]
    fn stations_with_a_call_sign_that_begins_with_cq() {
        for text in [
            "CQ9T PA0BWL JO22", "CQ9T PA0BWL -12", "CQ9T PA0BWL R-12", "CQ9T PA0BWL RRR", "CQ9T PA0BWL RR73", "CQ9T PA0BWL 73", "CQ9T PA0BWL R JO22",
            "CQ9T/P PA0BWL 73", "CQ9T PA0BWL", "PA0BWL CQ9T -05", "CQ CQ9T IM12", "PA0BWL RR73; CQ7ZY <...> -08", "CQ7ZY RR73; PA0BWL <...> -08",
        ] {
            let m = match text.split_once(" <...>") {
                Some((start, end)) => pack(&format!("{start} KH1/KH7Z{end}")),
                None => pack(text),
            };
            assert_eq!(read(m.unwrap(), &Calls::default()).map(|m| m.text).as_deref(), Some(text));
        }
        // To everybody, with a report: nobody sends that.
        assert!(read(normal(CQ, number_of("PA0BWL").unwrap(), 0, REPORT), &Calls::default()).is_none());
    }

    #[test]
    fn what_special_call_signs_look_like() {
        for call in [
            "PJ4/K1ABC", "K1ABC/QRP", "PA0BWL/M", "KH1/KH7Z", "K1ABC/7", "YW18FIFA", "PA100BWL", "3DA0RU", "3XY1T", "9A100XYZ", "OE21FTDMC", "PA33EUDXF",
            "R120RP", "LZ365BM", "E70ABCD", "VP2E/K1ABC", "4U1ITU/P", "3D2/K1ABC", "9A/K1ABC", "K1ABC/VE3",
        ] {
            assert!(usual(call), "{call}");
        }
        for call in ["B6J3GIP13RR", "5GN54RFT0HV", "BFNU4MOW26K", "BZGLB2U/JZ4", "VF67XFT/I9J", "H73LA8C8RGH", "II555G06FLZ", "A/B/K1ABC", "/K1ABC", "K1ABC/", "HELLO", ""] {
            assert!(!usual(call), "{call}");
        }
    }

    #[test]
    fn all_reports() {
        for db in -50..=50 {
            for r in ["", "R"] {
                let text = format!("K1ABC PA0BWL {r}{db:+03}");
                assert_eq!(seen(&text), text);
            }
        }
        let after = |rest: u32| read(normal(number_of("K1ABC").unwrap(), number_of("PA0BWL").unwrap(), 0, rest), &Calls::default()).map(|m| m.text);
        assert_eq!((after(REPORT + 101 - 31).as_deref(), after(REPORT + 71)), (Some("K1ABC PA0BWL -31"), None));
    }

    #[test]
    fn telemetry_without_zeros_in_front() {
        let telemetry = |v: u128| read((0..71).fold(0b101 << 71, |m, i| m | (v >> (70 - i) & 1) << i), &Calls::default()).map(|m| m.text);
        assert_eq!((telemetry(0x907f).as_deref(), telemetry(0)), (Some("907F"), None));
    }

    #[test]
    fn only_call_signs_are_remembered() {
        let whole = |text: &str| read(pack(text).unwrap(), &Calls::default()).unwrap().whole;
        assert_eq!(whole("K1ABC/P G4A -10"), ["K1ABC/P", "G4A"]);
        assert_eq!((whole("PA0BWL YW18FIFA"), whole("CQ 3DA0RU")), (vec!["YW18FIFA".into()], vec!["3DA0RU".into()]));
        assert_eq!(whole("K1ABC RR73; W9XYZ KH1/KH7Z -08"), ["K1ABC", "W9XYZ"]);
        for text in ["QSL DL1ABC", "RIG FT8XYZ", "W1 K2ABC"] {
            assert!(whole(text).is_empty(), "{text}");
        }
    }
}
