//! The messages of JT65, JT9 and JT4, as the 72 bits that travel, and back. And the 50 bits of WSPR.
//!
//! | what               | looks like                  |
//! |--------------------|-----------------------------|
//! | a contact          | K1ABC W9XYZ EN37, or -07    |
//! | a call to all      | CQ K1ABC FN42, CQ DX K1ABC  |
//! | a long call sign   | CQ PJ4/K1ABC FN42           |
//! | a text             | 13 characters               |
//! | WSPR               | K1ABC FN42 37               |
//! | WSPR, long call    | PJ4/K1ABC 37                |
//! | WSPR, whole square | <PJ4/K1ABC> FK52UD 37       |
//!
//! Written from "The JT65 Communications Protocol" by Joe Taylor, K1JT (QEX, September 2005), and from the
//! descriptions of WSPR and JT4 by Andy Talbot, G4JNT. Not in those are: the numbers of CQ, QRZ, DE and the reports, also
//! with a long call sign, CQ with two letters behind it (sent as a call sign: CQ9DX, or E9 and the letters), how 3DA0 and 3X fit in a call sign,
//! reports outside -01 to -30, and how WSPR writes a long call sign. For that, `packjt.f90`, `pfx.f90`,
//! `wsprd_utils.c` and `nhash.c` of WSJT-X were read. The numbers are a part of the protocols, and the code is our own.

use std::collections::BTreeMap;

/// What a call sign can begin with, and a text can consist of.
const TEXT: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ +-./?";
/// Numbers below this are call signs.
const CALLS: u32 = 37 * 36 * 10 * 27 * 27 * 27;
const CQ: u32 = CALLS + 1;
const QRZ: u32 = CALLS + 2;
/// Calls on one frequency, and listens on another.
const CQ_ON: u32 = CALLS + 3;
const DE: u32 = 267_796_945;
/// CQ, QRZ and DE with the first or the last part of a long call sign. These and DE were read in `packjt.f90`.
const LONG: [(&str, u32, u32); 3] = [("CQ", 262_178_563, 267_649_090), ("QRZ", 264_002_072, 267_698_375), ("DE", 265_825_581, 267_747_660)];
/// What travels for "CQ DX". With two other letters it is a call sign too, which begins with E9.
const CQ_DX: &str = "CQ9DX";
const BEFORE: u32 = 37 * 37 * 37 * 37;
const AFTER: u32 = 37 * 37 * 37;
/// Numbers below this are locators.
const LOCATORS: u32 = 180 * 180;
/// This bit says that it is a text.
const IS_TEXT: u32 = 1 << 15;

/// What can stand before a call sign. The order is a part of the protocol. It is the list at the end of the paper, with what
/// `pfx.f90` of WSJT-X has more or else: HK0 for HK0A, and the last two.
const FIRST_PARTS: &str = "1A 1S 3A 3B6 3B8 3B9 3C 3C0 3D2 3D2C 3D2R 3DA 3V 3W 3X 3Y 3YB 3YP 4J 4L 4S 4U1I 4U1U 4W 4X 5A 5B 5H 5N 5R \
    5T 5U 5V 5W 5X 5Z 6W 6Y 7O 7P 7Q 7X 8P 8Q 8R 9A 9G 9H 9J 9K 9L 9M2 9M6 9N 9Q 9U 9V 9X 9Y A2 \
    A3 A4 A5 A6 A7 A9 AP BS7 BV BV9 BY C2 C3 C5 C6 C9 CE CE0X CE0Y CE0Z CE9 CM CN CP CT CT3 CU CX CY0 CY9 \
    D2 D4 D6 DL DU E3 E4 EA EA6 EA8 EA9 EI EK EL EP ER ES ET EU EX EY EZ F FG FH FJ FK FKC FM FO \
    FOA FOC FOM FP FR FRG FRJ FRT FT5W FT5X FT5Z FW FY M MD MI MJ MM MU MW H4 H40 HA HB HB0 HC HC8 HH HI HK \
    HK0 HK0M HL HM HP HR HS HV HZ I IS IS0 J2 J3 J5 J6 J7 J8 JA JDM JDO JT JW JX JY K KG4 KH0 KH1 KH2 \
    KH3 KH4 KH5 KH5K KH6 KH7 KH8 KH9 KL KP1 KP2 KP4 KP5 LA LU LX LY LZ OA OD OE OH OH0 OJ0 OK OM ON OX OY OZ \
    P2 P4 PA PJ2 PJ7 PY PY0F PT0S PY0T PZ R1F R1M S0 S2 S5 S7 S9 SM SP ST SU SV SVA SV5 SV9 T2 T30 T31 T32 T33 \
    T5 T7 T8 T9 TA TF TG TI TI9 TJ TK TL TN TR TT TU TY TZ UA UA2 UA9 UK UN UR V2 V3 V4 V5 V6 V7 \
    V8 VE VK VK0H VK0M VK9C VK9L VK9M VK9N VK9W VK9X VP2E VP2M VP2V VP5 VP6 VP6D VP8 VP8G VP8H VP8O VP8S VP9 VQ9 VR VU VU4 VU7 XE XF4 \
    XT XU XW XX9 XZ YA YB YI YJ YK YL YN YO YS YU YV YV0 Z2 Z3 ZA ZB ZC4 ZD7 ZD8 ZD9 ZF ZK1N ZK1S ZK2 ZK3 \
    ZL ZL7 ZL8 ZL9 ZP ZS ZS8 KC4 E5";
/// The last parts come after the first ones. The paper names them too, except A.
const LAST_PARTS: &str = "P 0 1 2 3 4 5 6 7 8 9 A";
const FIRST_LAST_PART: u32 = 401;
/// There is room for this many. For the second call sign of a message they are counted on from here.
const PARTS: u32 = 450;

fn place(alphabet: &[u8], c: u8) -> Option<u32> {
    alphabet.iter().position(|a| *a == c).map(|p| p as u32)
}

/// The number of a call sign that fits in 28 bits.
fn number_of(call: &str) -> Option<u32> {
    let call = match (call.strip_prefix("3DA0"), call.strip_prefix("3X")) {
        (Some(rest), _) => format!("3D0{rest}"),
        (_, Some(rest)) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => format!("Q{rest}"),
        _ => call.to_string(),
    };
    // The digit comes third.
    let call = if call.as_bytes().get(2).is_some_and(u8::is_ascii_digit) { call } else { format!(" {call}") };
    let (all, letters) = (&TEXT[..37], &TEXT[10..37]);
    let mut left = call.bytes();
    let n = [all, &TEXT[..36], &TEXT[..10], letters, letters, letters]
        .iter()
        .try_fold(0, |n, alphabet| Some(n * alphabet.len() as u32 + place(alphabet, left.next().unwrap_or(b' '))?));
    n.filter(|_| left.next().is_none())
}

fn call_of(n: u32) -> Option<String> {
    let (mut n, letters) = (Some(n).filter(|n| *n < CALLS)? as usize, &TEXT[10..37]);
    let mut s = [0u8; 6];
    for (c, alphabet) in s.iter_mut().zip([&TEXT[..37], &TEXT[..36], &TEXT[..10], letters, letters, letters]).rev() {
        *c = alphabet[n % alphabet.len()];
        n /= alphabet.len();
    }
    let call = String::from_utf8_lossy(&s).trim().to_string();
    // There is a letter before the digit.
    if call.contains(' ') || !s[..2].iter().any(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(match call.strip_prefix("3D0") {
        Some(rest) => format!("3DA0{rest}"),
        None if call.starts_with('Q') => format!("3X{}", &call[1..]),
        None => call,
    })
}

/// A part of a call sign as a number, filled up at the end with spaces.
fn part(s: &str, room: usize) -> Option<u32> {
    let fits = !s.is_empty() && s.len() <= room;
    s.bytes().chain(std::iter::repeat(b' ')).take(room).try_fold(0, |n, c| Some(n * 37 + place(&TEXT[..37], c)?)).filter(|_| fits)
}

fn part_of(mut n: u32, room: usize) -> Option<String> {
    let mut s = vec![0u8; room];
    for c in s.iter_mut().rev() {
        *c = TEXT[(n % 37) as usize];
        n /= 37;
    }
    let s = String::from_utf8_lossy(&s).trim_end().to_string();
    (n == 0 && !s.is_empty() && !s.contains(' ')).then_some(s)
}

/// The number of the four characters of a locator.
fn locator(g: &str) -> Option<u32> {
    let b = g.as_bytes();
    let n = |i: usize, zero: u8| (b[i] - zero) as u32;
    crate::message::is_grid(g).then(|| (179 - 10 * n(0, b'A') - n(2, b'0')) * 180 + 10 * n(1, b'A') + n(3, b'0'))
}

fn locator_of(n: u32) -> String {
    let (east, north) = (179 - n / 180, n % 180);
    let c = |zero: u8, n: u32| (zero + n as u8) as char;
    [c(b'A', east / 10), c(b'A', north / 10), c(b'0', east % 10), c(b'0', north % 10)].iter().collect()
}

/// The last word of a message.
fn rest(word: &str) -> Option<u32> {
    match word {
        "" => return Some(LOCATORS + 1),
        "RO" => return Some(LOCATORS + 62),
        "RRR" => return Some(LOCATORS + 63),
        "73" => return Some(LOCATORS + 64),
        _ => {}
    }
    let (roger, db) = word.strip_prefix('R').map_or((false, word), |r| (true, r));
    if db.len() == 3 && db.starts_with(['+', '-']) {
        let db: i32 = db.parse().ok()?;
        return match db {
            -30..=-1 => Some(LOCATORS + 1 + if roger { 30 } else { 0 } + db.unsigned_abs()),
            // These borrow the squares of an empty piece of sea.
            -50..=49 => locator(&format!("{}{:02}", if roger { "LA" } else { "KA" }, db + 50)),
            _ => None,
        };
    }
    locator(word).filter(|n| n % 180 < 175 && !["KA", "LA"].contains(&&word[..2]))
}

fn rest_of(n: u32) -> Option<String> {
    let signed = |g: &str| g[2..].parse::<i32>().map(|n| n - 50).ok();
    Some(match n.checked_sub(LOCATORS) {
        None => match locator_of(n) {
            g if g.starts_with("KA") => format!("{:+03}", signed(&g)?),
            g if g.starts_with("LA") => format!("R{:+03}", signed(&g)?),
            g => g,
        },
        Some(1) => String::new(),
        Some(n @ 2..=31) => format!("-{:02}", n - 1),
        Some(n @ 32..=61) => format!("R-{:02}", n - 31),
        Some(62) => "RO".into(),
        Some(63) => "RRR".into(),
        Some(64) => "73".into(),
        _ => return None,
    })
}

/// A long call sign: what stands before or after the stroke, and the call sign itself.
fn split(call: &str) -> Option<(Option<&str>, &str, Option<&str>)> {
    match call.split_once('/') {
        None => Some((None, call, None)),
        // The longer part is the call sign.
        Some((a, b)) if number_of(b).is_some() && (a.len() < b.len() || number_of(a).is_none()) => Some((Some(a), b, None)),
        Some((a, b)) if number_of(a).is_some() => Some((None, a, Some(b))),
        _ => None,
    }
}

fn bits(first: u32, second: u32, rest: u32) -> u128 {
    (first as u128) << 44 | (second as u128) << 16 | rest as u128
}

fn pack_words(text: &str) -> Option<u128> {
    let mut words = text.split(' ');
    let (mut first, mut second) = (words.next()?, words.next()?);
    let directed = Some(second).filter(|w| first == "CQ" && (w.len() == 3 && w.bytes().all(|b| b.is_ascii_digit()) || w.len() == 2 && w.bytes().all(|b| b.is_ascii_uppercase())));
    let instead;
    if let Some(to) = directed {
        if to.len() == 2 {
            instead = if to == "DX" { CQ_DX.into() } else { format!("E9{to}") };
            first = &instead;
        }
        second = words.next()?;
    }
    let last = words.next().unwrap_or("");
    if words.next().is_some() {
        return None;
    }
    let word = match first {
        "CQ" => Some(directed.map_or(CQ, |on| CQ_ON + on.parse::<u32>().unwrap_or(0))),
        "QRZ" => Some(QRZ),
        "DE" => Some(DE),
        _ => None,
    };
    match (word, split(second)?) {
        (Some(w), (None, call, None)) => Some(bits(w, number_of(call)?, rest(last)?)),
        (Some(_), (before, call, after)) if directed.is_none() => {
            let (_, with_first, with_last) = LONG.iter().find(|l| l.0 == first)?;
            let n = match (before, after) {
                (Some(b), _) => with_first + part(b, 4)?,
                (_, Some(a)) => with_last + part(a, 3)?,
                _ => return None,
            };
            Some(bits(n, number_of(call)?, rest(last)?))
        }
        (Some(_), _) => None,
        (None, (before, call, after)) => {
            let one = |before: Option<&str>, after: Option<&str>| match (before, after) {
                (Some(b), _) => FIRST_PARTS.split_whitespace().position(|p| p == b).map(|p| p as u32 + 1),
                (_, Some(a)) => LAST_PARTS.split(' ').position(|p| p == a).map(|p| p as u32 + FIRST_LAST_PART),
                _ => Some(0),
            };
            let (to_before, to, to_after) = split(first)?;
            let (a, b) = (one(to_before, to_after)?, one(before, after)?);
            let last = match (a, b) {
                (0, 0) => rest(last)?,
                // There is no room for anything else then.
                (n, 0) if last.is_empty() => (n - 1) / 5 * 180 + 175 + (n - 1) % 5,
                (0, n) if last.is_empty() => ((n - 1) / 5 + PARTS / 5) * 180 + 175 + (n - 1) % 5,
                _ => return None,
            };
            Some(bits(number_of(to)?, number_of(call)?, last))
        }
    }
}

fn pack_text(text: &str) -> Option<u128> {
    if text.len() > 13 || text.trim() != text {
        return None;
    }
    let mut c = text.bytes().chain(std::iter::repeat(b' '));
    let mut number = |n: usize| (0..n).try_fold(0, |s, _| Some(s * 42 + place(TEXT, c.next()?)?));
    let (a, b, c) = (number(5)?, number(5)?, number(3)?);
    Some(bits(a << 1 | c >> 15 & 1, b << 1 | c >> 16 & 1, c & 0x7fff | IS_TEXT))
}

/// The 72 bits of a message. None if it cannot be sent exactly as it is written here.
pub fn pack(text: &str) -> Option<u128> {
    let same = |m: &u128| unpack(*m).as_deref() == Some(text);
    pack_words(text).filter(same).or_else(|| pack_text(text).filter(same))
}

/// The text of 72 bits. None if it cannot be a message.
pub fn unpack(m: u128) -> Option<String> {
    let (first, second, last) = ((m >> 44) as u32 & 0xfff_ffff, (m >> 16) as u32 & 0xfff_ffff, m as u32 & 0xffff);
    if last & IS_TEXT != 0 {
        let last = last & 0x7fff | (first & 1) << 15 | (second & 1) << 16;
        let letters = |mut n: u32, room: usize| {
            let mut s = vec![0u8; room];
            for c in s.iter_mut().rev() {
                *c = TEXT[(n % 42) as usize];
                n /= 42;
            }
            (n == 0).then(|| String::from_utf8_lossy(&s).to_string())
        };
        let text = letters(first >> 1, 5)? + &letters(second >> 1, 5)? + &letters(last, 3)?;
        let text = text.trim().to_string();
        return (!text.is_empty()).then_some(text);
    }
    let from = call_of(second)?;
    let long = LONG.iter().find_map(|(word, with_first, with_last)| {
        let before = first.checked_sub(*with_first).filter(|n| *n < BEFORE).and_then(|n| part_of(n, 4));
        let after = first.checked_sub(*with_last).filter(|n| *n < AFTER - 1).and_then(|n| part_of(n, 3));
        before.map(|b| format!("{word} {b}/{from}")).or(after.map(|a| format!("{word} {from}/{a}")))
    });
    let start = match first {
        CQ => format!("CQ {from}"),
        QRZ => format!("QRZ {from}"),
        DE => format!("DE {from}"),
        n if (CQ_ON..CQ_ON + 1000).contains(&n) => format!("CQ {:03} {from}", n - CQ_ON),
        _ => match (long, call_of(first)) {
            (Some(text), _) => text,
            (_, Some(to)) if to == CQ_DX => format!("CQ DX {from}"),
            (_, Some(to)) => match to.strip_prefix("E9") {
                Some(where_to) if where_to.len() == 2 => format!("CQ {where_to} {from}"),
                _ if last < LOCATORS && last % 180 >= 175 => {
                    let n = (last / 180) % (PARTS / 5) * 5 + last % 180 - 175;
                    let parts = || FIRST_PARTS.split_whitespace();
                    let long = |call: &str| match (parts().nth(n as usize), (n + 1).checked_sub(FIRST_LAST_PART)) {
                        (Some(p), _) => Some(format!("{p}/{call}")),
                        (_, Some(n)) => LAST_PARTS.split(' ').nth(n as usize).map(|p| format!("{call}/{p}")),
                        _ => None,
                    };
                    return if last / 180 < PARTS / 5 { Some(format!("{} {from}", long(&to)?)) } else { Some(format!("{to} {}", long(&from)?)) };
                }
                _ => format!("{to} {from}"),
            },
            _ => return None,
        },
    };
    Some(format!("{start} {}", rest_of(last)?).trim_end().into())
}

/// Call signs heard in WSPR, by the number that stands for them.
pub type Heard = BTreeMap<u32, String>;

/// The strengths that WSPR knows, in dBm.
pub fn is_power(dbm: u32) -> bool {
    dbm <= 60 && matches!(dbm % 10, 0 | 3 | 7)
}

/// The number of 15 bits that stands for a call sign in WSPR: "lookup3" of Bob Jenkins, which is free for any use.
/// That it is this one, and begins with 146, was read in `nhash.c` and `wsprd_utils.c` of WSJT-X.
pub fn short_number(call: &str) -> u32 {
    let start = 0xdead_beef_u32.wrapping_add(call.len() as u32).wrapping_add(146);
    let mut b: Vec<u8> = call.bytes().take(12).collect();
    b.resize(12, 0);
    let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let [mut a, mut b, mut c] = [0, 4, 8].map(|i| start.wrapping_add(word(i)));
    let mix = |x: &mut u32, y: u32, turn: u32| *x = (*x ^ y).wrapping_sub(y.rotate_left(turn));
    mix(&mut c, b, 14);
    mix(&mut a, c, 11);
    mix(&mut b, a, 25);
    mix(&mut c, b, 16);
    mix(&mut a, c, 4);
    mix(&mut b, a, 14);
    mix(&mut c, b, 24);
    c & 0x7fff
}

fn bits50(call: u32, place: u32, kind: i32) -> u64 {
    (call as u64) << 22 | ((place * 128) as i64 + kind as i64 + 64) as u64
}

/// The 50 bits of a message of WSPR.
pub fn pack_wspr(text: &str) -> Option<u64> {
    let words: Vec<&str> = text.split(' ').collect();
    let dbm: u32 = words.last()?.parse().ok().filter(|p| is_power(*p))?;
    match words[..] {
        [call, square, _] if call.starts_with('<') && square.len() == 6 => {
            // Only then the first letter is one byte.
            if !crate::message::is_locator(square) {
                return None;
            }
            let call = call.strip_prefix('<')?.strip_suffix('>')?;
            let turned = format!("{}{}", &square[1..], &square[..1]);
            Some(bits50(number_of(&turned)?, short_number(call), -(dbm as i32) - 1))
        }
        [call, square, _] => Some(bits50(number_of(call)?, locator(square)?, dbm as i32)),
        [call, _] => {
            let (before, call, after) = split(call)?;
            let n = match (before, after) {
                (Some(b), _) if b.len() <= 3 => format!("{b:>3}").bytes().try_fold(0, |n, c| Some(n * 37 + place(&TEXT[..37], c)?))?,
                (_, Some(a)) if a.len() == 1 => 60_000 + place(&TEXT[..36], a.as_bytes()[0])?,
                (_, Some(a)) if a.len() == 2 => 60_026 + a.parse::<u32>().ok().filter(|n| *n >= 10)?,
                _ => return None,
            };
            Some(bits50(number_of(call)?, n % 32_768, (dbm + 1 + n / 32_768) as i32))
        }
        _ => None,
    }
}

/// The text of 50 bits, and the call sign to remember. None if it cannot be a message.
pub fn unpack_wspr(m: u64, heard: &Heard) -> Option<(String, Option<String>)> {
    let (call, place, kind) = ((m >> 22) as u32 & 0xfff_ffff, (m >> 7) as u32 & 0x7fff, (m & 0x7f) as i32 - 64);
    let first = call_of(call);
    if kind < 0 {
        let dbm = Some((-kind - 1) as u32).filter(|p| is_power(*p))?;
        // The square with its first letter at the end, packed like a call sign.
        let mut n = call as usize;
        let letters = &TEXT[10..37];
        let mut s = [0u8; 6];
        for (c, alphabet) in s.iter_mut().zip([&TEXT[..37], &TEXT[..36], &TEXT[..10], letters, letters, letters]).rev() {
            *c = alphabet[n % alphabet.len()];
            n /= alphabet.len();
        }
        s.rotate_right(1);
        let square = String::from_utf8_lossy(&s).to_string();
        let known = heard.get(&place).map_or("...", |c| c.as_str());
        return crate::message::is_locator(&square).then(|| (format!("<{known}> {square} {dbm}"), None));
    }
    let first = first?;
    if is_power(kind as u32) {
        let square = (place < LOCATORS).then(|| locator_of(place))?;
        return Some((format!("{first} {square} {kind}"), Some(first)));
    }
    let more = [1, 2].into_iter().find(|n| kind >= *n && is_power((kind - n) as u32))?;
    let n = place + 32_768 * (more as u32 - 1);
    let long = match n.checked_sub(60_000) {
        None => {
            let c = |n: u32| TEXT[(n % 37) as usize] as char;
            let before: String = [c(n / 1369), c(n / 37), c(n)].iter().collect();
            let before = before.trim_start();
            (n < AFTER && !before.is_empty() && !before.contains(' ')).then(|| format!("{before}/{first}"))?
        }
        Some(n @ 0..=35) => format!("{first}/{}", TEXT[n as usize] as char),
        Some(n @ 36..=125) => format!("{first}/{}", n - 26),
        _ => return None,
    };
    Some((format!("{long} {}", kind - more), Some(long)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sixes(m: u128) -> Vec<u32> {
        (0..12).map(|i| (m >> (66 - 6 * i)) as u32 & 63).collect()
    }

    /// Six bytes that are not six letters.
    #[test]
    fn a_square_of_other_letters_is_no_message() {
        for square in ["éO22A", "JOéé", "JO22é", "€€", "123456"] {
            assert_eq!((square.len(), pack_wspr(&format!("<PA0BWL> {square} 37"))), (6, None), "{square}");
        }
        assert!(pack_wspr("<PA0BWL> JO22AB 37").is_some());
    }

    /// The examples in the paper.
    #[test]
    fn as_in_the_paper() {
        for (text, wanted) in [
            ("G3LTF DL9KR JO40", [61, 37, 30, 28, 9, 27, 61, 58, 26, 3, 49, 16]),
            ("G3LTE DL9KR JO40", [61, 37, 30, 28, 5, 27, 61, 58, 26, 3, 49, 16]),
            ("G3LTF DL9KR JO41", [61, 37, 30, 28, 9, 27, 61, 58, 26, 3, 49, 17]),
        ] {
            assert_eq!(sixes(pack(text).unwrap()), wanted, "{text}");
        }
    }

    /// WSJT-X sends CQ9DX. This program sent E9DX before version 0.3.2, and WSJT-X reads that as the same.
    #[test]
    fn cq_dx_goes_as_wsjtx_sends_it() {
        let as_call = |to: &str| bits(number_of(to).unwrap(), number_of("K1ABC").unwrap(), rest("FN42").unwrap());
        assert_eq!(pack("CQ DX K1ABC FN42"), Some(as_call("CQ9DX")));
        assert_eq!(pack("CQ EU K1ABC FN42"), Some(as_call("E9EU")));
        for (to, text) in [("CQ9DX", "CQ DX K1ABC FN42"), ("E9DX", "CQ DX K1ABC FN42"), ("E9EU", "CQ EU K1ABC FN42")] {
            assert_eq!(unpack(as_call(to)).as_deref(), Some(text));
        }
    }

    #[test]
    fn there_and_back() {
        for text in [
            "CQ K1ABC FN42", "CQ K1ABC", "CQ DX K1ABC FN42", "CQ 040 K1ABC FN42", "QRZ PA0BWL", "DE K1ABC RRR", "K1ABC W9XYZ EN37",
            "K1ABC W9XYZ -07", "K1ABC W9XYZ R-30", "K1ABC W9XYZ +05", "K1ABC W9XYZ R+49", "K1ABC W9XYZ -31", "K1ABC W9XYZ RRR",
            "K1ABC W9XYZ RR73", "K1ABC W9XYZ 73", "K1ABC W9XYZ RO", "K1ABC W9XYZ", "CQ PJ4/K1ABC FN42", "CQ K1ABC/QRP FN42", "QRZ PJ4/K1ABC",
            "DE PJ4/K1ABC R-07", "ZA/PA2CHR G4ABC", "PA2CHR ZA/G4ABC", "K1ABC G4ABC/P", "K1ABC/7 G4ABC", "CQ 3DA0XYZ", "CQ 3XY1A", "CQ G4A IO91",
            "TNX BOB 73 GL", "73", "A", "5W VERT 1/2", "G4JNT IO90IV",
        ] {
            let m = pack(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(unpack(m).as_deref(), Some(text));
        }
        assert_eq!((FIRST_PARTS.split_whitespace().count(), LAST_PARTS.split(' ').count()), (339, 12));
        for text in ["", "THIS IS TOO LONG", "K1ABC W9XYZ RR", "K1ABC PJ4/W9XYZ -10", "k1abc", "K1ABC W9XYZ -51"] {
            assert_eq!(pack(text), None, "{text}");
        }
    }

    #[test]
    fn beacons() {
        let mut heard = Heard::new();
        heard.insert(short_number("PJ4/K1ABC"), "PJ4/K1ABC".into());
        for text in ["K1ABC FN42 37", "PA0BWL AA00 0", "PJ4/K1ABC 37", "K1ABC/P 23", "K1ABC/7 30", "K1ABC/12 7", "PA/K1ABC 60", "<PJ4/K1ABC> FK52UD 37"] {
            let m = pack_wspr(text).unwrap_or_else(|| panic!("{text}"));
            assert!(m < 1 << 50);
            assert_eq!(unpack_wspr(m, &heard).unwrap().0, text);
        }
        assert_eq!(unpack_wspr(pack_wspr("<PA0BWL> AA00AA 10").unwrap(), &heard).unwrap().0, "<...> AA00AA 10");
        for text in ["K1ABC FN42 38", "K1ABC FN42", "K1ABC", "", "K1ABC FN42 63", "PJ44/K1ABC 37"] {
            assert_eq!(pack_wspr(text), None, "{text}");
        }
    }
}
