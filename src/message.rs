//! What a decoded text says.

use crate::contest::contest_of;

/// Reads the texts of a contact. Everything else is `Other`.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Cq {
        /// "DX" in "CQ DX K1ABC FN42".
        wanted: Option<String>,
        from: String,
        grid: Option<String>,
    },
    To {
        to: String,
        from: String,
        says: Says,
    },
    /// A Fox ends one contact and begins another: "K1ABC RR73; W9XYZ <KH1/KH7Z> -08".
    Both {
        done: String,
        next: String,
        /// Empty if nobody said this call sign whole yet.
        from: String,
        db: i32,
    },
    /// WSPR: who, where and with how much power, in dBm. No call sign: it came as a number that nobody explained yet.
    Beacon {
        from: Option<String>,
        grid: Option<String>,
        dbm: u32,
    },
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Says {
    Nothing,
    Grid(String),
    /// Got the locator, and here is one. Only in contests.
    RGrid(String),
    Report(i32),
    /// Got the report, and here is one.
    RReport(i32),
    /// What stations tell each other in a contest, such as "2B EMA" or "579 0013". With R: got yours, and here is mine.
    Exchange { roger: bool, text: String },
    /// Got everything.
    Roger,
    /// Got everything and goodbye: RR73.
    RogerBye,
    Bye,
}

/// Four characters such as AA00.
pub fn is_grid(s: &str) -> bool {
    matches!(s.as_bytes(), [a, b, c, d] if [a, b].iter().all(|x| (b'A'..=b'R').contains(x)) && c.is_ascii_digit() && d.is_ascii_digit())
}

/// A locator as it is typed: four or six characters.
pub fn is_locator(s: &str) -> bool {
    let (Some(four), rest) = (s.get(..4), s.get(4..).unwrap_or("")) else { return false };
    is_grid(&four.to_uppercase()) && (rest.is_empty() || rest.len() == 2 && rest.bytes().all(|b| (b'a'..=b'x').contains(&b.to_ascii_lowercase())))
}

/// Whether this can be a call sign: letters and at least one digit, perhaps with a stroke.
pub fn is_call(s: &str) -> bool {
    let fine = s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/');
    fine && (3..=11).contains(&s.len()) && s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().any(|b| b.is_ascii_uppercase())
}

/// Whether this is a whole call sign, and not one that is half typed, such as PA0: one of its parts has a letter, a
/// digit, and a letter at the end. Nothing is sent or reported under anything else.
pub fn is_whole_call(s: &str) -> bool {
    let whole = |p: &str| {
        let last = p.bytes().rposition(|b| b.is_ascii_digit());
        p.ends_with(|c: char| c.is_ascii_uppercase()) && last.is_some_and(|i| i > 0 && p[..=i].bytes().any(|b| b.is_ascii_uppercase()))
    };
    is_call(s) && s.split('/').any(whole)
}

/// Whether every message can carry this call sign whole: one or two characters, a digit, and up to three
/// letters, perhaps with /P or /R. Others need messages of their own, as PJ4/K1ABC does.
pub fn is_standard(call: &str) -> bool {
    let b = call.strip_suffix("/P").or(call.strip_suffix("/R")).unwrap_or(call).as_bytes();
    let Some(digit) = b.iter().rposition(u8::is_ascii_digit) else { return false };
    let (before, after) = (&b[..digit], &b[digit + 1..]);
    let fine = before.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && before.iter().any(u8::is_ascii_uppercase);
    fine && (1..=2).contains(&before.len()) && (1..=3).contains(&after.len()) && after.iter().all(u8::is_ascii_uppercase)
}

/// The call sign without what comes before or after a stroke: PA0BWL in PA0BWL/P.
pub fn base(call: &str) -> &str {
    call.split('/').max_by_key(|p| p.len()).unwrap_or(call)
}

pub fn same_station(a: &str, b: &str) -> bool {
    !a.is_empty() && base(a) == base(b)
}

/// A report as it is sent: -12 or +05.
pub fn report(db: i32) -> String {
    format!("{}{:02}", if db < 0 { '-' } else { '+' }, db.abs())
}

/// The strength as a number that a report can carry.
pub fn as_report(snr: f32) -> i32 {
    (snr.round() as i32).clamp(-30, 30)
}

fn read_report(s: &str) -> Option<i32> {
    let digits = s.strip_prefix(['-', '+'])?;
    let n: i32 = (digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok())??;
    Some(if s.starts_with('-') { -n } else { n })
}

fn read_says(rest: &[&str]) -> Option<Says> {
    Some(match rest {
        [] => Says::Nothing,
        ["RRR"] => Says::Roger,
        ["RR73"] => Says::RogerBye,
        ["73"] => Says::Bye,
        ["R", g] if is_grid(g) => Says::RGrid(g.to_string()),
        [g] if is_grid(g) => Says::Grid(g.to_string()),
        ["R", a, b] if contest_of(a, b).is_some() => Says::Exchange { roger: true, text: format!("{a} {b}") },
        [a, b] if contest_of(a, b).is_some() => Says::Exchange { roger: false, text: format!("{a} {b}") },
        [r] => match r.strip_prefix('R') {
            Some(r) => Says::RReport(read_report(r)?),
            None => Says::Report(read_report(r)?),
        },
        _ => return None,
    })
}

impl Message {
    /// Reads a text of WSPR. There a locator and a number stand where other modes have something else.
    pub fn read_beacon(text: &str) -> Message {
        let words: Vec<&str> = text.split_whitespace().collect();
        let (who, grid, dbm) = match words[..] {
            [who, grid, dbm] => (who, Some(grid), dbm),
            [who, dbm] => (who, None, dbm),
            _ => return Message::Other,
        };
        let from = Some(who.trim_matches(['<', '>'])).filter(|c| is_call(c)).map(String::from);
        match (grid.is_none_or(is_locator), dbm.parse()) {
            (true, Ok(dbm)) => Message::Beacon { from, grid: grid.map(String::from), dbm },
            _ => Message::Other,
        }
    }

    pub fn read(text: &str) -> Message {
        let words: Vec<&str> = text.split_whitespace().collect();
        // A call sign that travelled as a number is between < and >.
        let call = |w: &str| Some(w.trim_matches(['<', '>'])).filter(|c| is_call(c)).map(String::from);
        let grid = |w: Option<&&str>| w.filter(|g| is_grid(g)).map(|g| g.to_string());
        // The thanks are for somebody else.
        let words = words.strip_prefix(&["TU;"]).unwrap_or(&words);
        // In JT65 and JT4 this says that both call signs were read, also when the rest is too weak for a report.
        let words = words.strip_suffix(&["OOO"]).unwrap_or(words);
        match words[..] {
            [done, "RR73;", next, from, db] => match (call(done), call(next), read_report(db)) {
                (Some(done), Some(next), Some(db)) => Message::Both { done, next, from: call(from).unwrap_or_default(), db },
                _ => Message::Other,
            },
            ["CQ", from, ref rest @ ..] if call(from).is_some() && rest.len() <= 1 => {
                Message::Cq { wanted: None, from: call(from).unwrap_or_default(), grid: grid(rest.first()) }
            }
            ["CQ", wanted, from, ref rest @ ..] if call(from).is_some() && rest.len() <= 1 => {
                Message::Cq { wanted: Some(wanted.into()), from: call(from).unwrap_or_default(), grid: grid(rest.first()) }
            }
            [to, from, ref rest @ ..] => match (call(to), call(from), read_says(rest)) {
                (Some(to), Some(from), Some(says)) => Message::To { to, from, says },
                _ => Message::Other,
            },
            _ => Message::Other,
        }
    }

    /// Who sent it.
    pub fn from(&self) -> Option<&str> {
        match self {
            Message::Cq { from, .. } | Message::To { from, .. } => Some(from),
            Message::Both { from, .. } => Some(from.as_str()).filter(|f| !f.is_empty()),
            Message::Beacon { from, .. } => from.as_deref(),
            Message::Other => None,
        }
    }

    pub fn is_for(&self, me: &str) -> bool {
        match self {
            Message::To { to, .. } => same_station(to, me),
            Message::Both { done, next, .. } => same_station(done, me) || same_station(next, me),
            _ => false,
        }
    }
}

/// Whether a text starts with this call sign. Also true when the rest cannot be read, such as an unknown
/// sender: the user wants to see those too.
pub fn text_is_for(text: &str, me: &str) -> bool {
    if Message::read(text).is_for(me) {
        return true;
    }
    text.split_once(' ').is_some_and(|(to, _)| same_station(to.trim_matches(['<', '>']), me))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_texts_of_a_contact() {
        let cq = |wanted: Option<&str>, from: &str, grid: Option<&str>| Message::Cq {
            wanted: wanted.map(Into::into),
            from: from.into(),
            grid: grid.map(Into::into),
        };
        let to = |says| Message::To { to: "PA0BWL".into(), from: "K1ABC".into(), says };
        for (text, m) in [
            ("CQ K1ABC FN42", cq(None, "K1ABC", Some("FN42"))),
            ("CQ DX K1ABC FN42", cq(Some("DX"), "K1ABC", Some("FN42"))),
            ("CQ PJ4/K1ABC", cq(None, "PJ4/K1ABC", None)),
            ("CQ 040 K1ABC", cq(Some("040"), "K1ABC", None)),
            ("PA0BWL K1ABC FN42", to(Says::Grid("FN42".into()))),
            ("PA0BWL K1ABC", to(Says::Nothing)),
            ("PA0BWL K1ABC R FN42", to(Says::RGrid("FN42".into()))),
            ("PA0BWL K1ABC -09", to(Says::Report(-9))),
            ("PA0BWL K1ABC R+11", to(Says::RReport(11))),
            ("<PA0BWL> K1ABC RRR", to(Says::Roger)),
            ("PA0BWL K1ABC RR73", to(Says::RogerBye)),
            ("PA0BWL K1ABC 73", to(Says::Bye)),
            ("TNX BOB 73 GL", Message::Other),
            ("<...> K1ABC 73", Message::Other),
            ("PA0BWL K1ABC R 579 MA", to(Says::Exchange { roger: true, text: "579 MA".into() })),
            ("TU; PA0BWL K1ABC 579 0013", to(Says::Exchange { roger: false, text: "579 0013".into() })),
            ("PA0BWL K1ABC 2B EMA", to(Says::Exchange { roger: false, text: "2B EMA".into() })),
            ("<PA0BWL> <K1ABC> R 590003 IO91NP", to(Says::Exchange { roger: true, text: "590003 IO91NP".into() })),
            ("PA0BWL K1ABC 2B XYZ", Message::Other),
            (
                "PA0BWL RR73; W9XYZ <KH1/KH7Z> -08",
                Message::Both { done: "PA0BWL".into(), next: "W9XYZ".into(), from: "KH1/KH7Z".into(), db: -8 },
            ),
            ("PA0BWL K1ABC FN42 OOO", to(Says::Grid("FN42".into()))),
            ("", Message::Other),
        ] {
            assert_eq!(Message::read(text), m, "{text}");
        }
        assert!(Message::read("PA0BWL/P K1ABC -09").is_for("PA0BWL"));
        let beacon = |from: Option<&str>, grid: Option<&str>| Message::Beacon { from: from.map(Into::into), grid: grid.map(Into::into), dbm: 37 };
        for (text, m) in [
            ("K1ABC FN42 37", beacon(Some("K1ABC"), Some("FN42"))),
            ("PJ4/K1ABC 37", beacon(Some("PJ4/K1ABC"), None)),
            ("<PJ4/K1ABC> FK52UD 37", beacon(Some("PJ4/K1ABC"), Some("FK52UD"))),
            ("<...> FK52UD 37", beacon(None, Some("FK52UD"))),
            ("K1ABC W9XYZ 73", Message::Other),
        ] {
            assert_eq!(Message::read_beacon(text), m, "{text}");
        }
        assert!(!Message::read("K1ABC PA0BWL -09").is_for("PA0BWL"));
        assert!(!to(Says::Nothing).is_for(""));
        for (text, mine) in [("PA0BWL <...>", true), ("<PA0BWL/P> K1ABC R 579 MA", true), ("K1ABC PA0BWL -09", false), ("PA0BWL", false), ("K1ABC RR73; PA0BWL <...> -08", true)] {
            assert_eq!(text_is_for(text, "PA0BWL"), mine, "{text}");
        }
    }

    #[test]
    fn call_signs_that_fit_everywhere() {
        for c in ["K1ABC", "PA0BWL", "G4ABC/P", "9A1A", "3Z9DX"] {
            assert!(is_standard(c), "{c}");
        }
        for c in ["PJ4/K1ABC", "YW18FIFA", "PA0BWL/M", "PA150BWL", "K1", "HELLO", "11ABC"] {
            assert!(!is_standard(c), "{c}");
        }
    }

    #[test]
    fn reports_and_locators() {
        for db in -30..=30 {
            assert_eq!(read_report(&report(db)), Some(db));
        }
        assert_eq!((report(-5), report(0), as_report(-44.0), as_report(-12.4)), ("-05".into(), "+00".into(), -30, -12));
        assert!(is_locator("AA00") && is_locator("aa00xx") && !is_locator("AA00zz") && !is_locator("AA0") && !is_locator("ZZ00"));
        for (call, whole) in [("PA0BWL", true), ("PA0BWL/P", true), ("PJ4/K1ABC", true), ("K1ABC/7", true), ("9A9G", true), ("3DA0XYZ", true), ("PA0", false), ("PA", false), ("PA0/P", false), ("PJ4/", false), ("", false)] {
            assert_eq!(is_whole_call(call), whole, "{call}");
        }
        assert!(is_call("PA0BWL") && is_call("PJ4/K1ABC") && !is_call("HELLO") && !is_call("73") && !is_call("pa0bwl"));
    }
}
