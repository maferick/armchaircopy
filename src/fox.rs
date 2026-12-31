//! The rare station that everybody wants: it answers several callers in one transmission.
//!
//! The Fox sends in the even periods, between 300 and 900 Hz, up to five messages next to each other. Hounds call
//! above 1000 Hz. The user picks who is answered, and the rest goes by itself: a report until the answer comes, RR73,
//! and the next one from the line. Where it can, one message does both: "K1ABC RR73; W9XYZ <KH1/KH7Z> -08".
//!
//! How the turns go is in the "FT8 DXpedition Mode User Guide" by Joe Taylor, K1JT (2018).
//!
//! Like [`crate::contact`] this is only logic. It is told what was heard and what was really sent.

use serde::{Deserialize, Serialize};

use crate::contact::{Contact, Heard};
use crate::country::Countries;
use crate::message::{Message, Says, as_report, base, is_standard, report, same_station};
use crate::mode::Mode;
use crate::place;
use crate::time::Ms;

/// Between two messages in one transmission.
pub const APART_HZ: f32 = 60.0;
pub const MOST_AT_ONCE: u32 = 5;
pub const LOWEST_HZ: f32 = 300.0;
pub const HIGHEST_HZ: f32 = 900.0;
/// How often a report goes out, and RR73.
const MAX_REPORTS: u32 = 3;
const MAX_BYES: u32 = 3;
/// So many turns of ours somebody can still answer after our last message.
const PATIENCE: u32 = 3;
/// Whoever does not call any more leaves the list after this.
const KEEP_MS: Ms = 4 * 30_000;
/// A CQ between the other messages, every so many turns.
const CQ_EVERY: u32 = 4;

/// The order of the list of callers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Strongest,
    Farthest,
    /// Whoever calls longest.
    First,
    Call,
    Locator,
    Continent,
    /// Another order in every period.
    Random,
}

impl Order {
    pub const ALL: [(Order, &str); 7] = [
        (Order::Strongest, "The strongest first"),
        (Order::Farthest, "The farthest first"),
        (Order::First, "Whoever waits longest first"),
        (Order::Call, "By call sign"),
        (Order::Locator, "By locator"),
        (Order::Continent, "By continent"),
        (Order::Random, "In no order"),
    ];
}

/// The habits of the Fox.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FoxRules {
    /// How many are answered at once.
    pub at_once: u32,
    pub order: Order,
    /// How many callers are in the list.
    pub show: u32,
    /// Callers that are stronger than this are left out: they get through later as well.
    pub most_db: i32,
    /// For whom the CQ is: empty, a continent, or a digit in the call sign.
    pub wanted: String,
    pub more_cqs: bool,
    /// A text of its own, between the other messages.
    pub text: String,
    pub send_text: bool,
    /// Stations that are in the log on this band may call again.
    pub again: bool,
    /// Shows with a code that this is the real one.
    pub prove: bool,
    /// One code every so many turns.
    pub prove_every: u32,
}

impl Default for FoxRules {
    fn default() -> Self {
        FoxRules {
            at_once: 3,
            order: Order::Strongest,
            show: 30,
            most_db: 30,
            wanted: String::new(),
            more_cqs: true,
            text: String::new(),
            send_text: false,
            again: false,
            prove: false,
            prove_every: 4,
        }
    }
}

/// For whom the CQ of an expedition can be: nobody in particular, a continent, or a digit in the call sign.
pub const WANTED: [&str; 17] = ["", "EU", "NA", "SA", "AS", "AF", "OC", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub fn is_wanted(word: &str) -> bool {
    WANTED.contains(&word)
}

/// Somebody who calls the Fox.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hound {
    pub call: String,
    pub grid: Option<String>,
    pub db: i32,
    pub hz: f32,
    pub since: Ms,
    pub last: Ms,
    pub km: f64,
    pub continent: String,
}

/// Somebody who is being answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Working {
    pub hound: Hound,
    pub received: Option<i32>,
    pub reports: u32,
    pub byes: u32,
    /// It is in the log.
    pub complete: bool,
    /// RR73 has to go out.
    bye_due: bool,
    /// Turns of ours since something went to it.
    quiet: u32,
    began: Ms,
}

/// Everything that goes out in one period.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub texts: Vec<String>,
    byes: Vec<String>,
    reports: Vec<String>,
    cq: bool,
    proof: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Fox {
    pub me: String,
    pub grid: String,
    pub rules: FoxRules,
    /// Calls and answers now.
    pub on: bool,
    /// Everybody who calls, in no order.
    callers: Vec<Hound>,
    /// Whom the user picked, in order.
    pub line: Vec<Hound>,
    pub working: Vec<Working>,
    since_cq: u32,
    since_proof: u32,
    turns: u32,
}

/// The report in a message to two stations goes in steps of two dB.
fn even(db: i32) -> i32 {
    (db.clamp(-30, 30)) & !1
}

impl Fox {
    /// Forgets everybody. What is in the log stays there.
    pub fn reset(&mut self) {
        (self.callers, self.line, self.working) = (vec![], vec![], vec![]);
    }

    pub fn stop(&mut self) {
        self.on = false;
        self.reset();
    }

    /// Who is wanted by the CQ.
    fn is_wanted(&self, call: &str, continent: &str) -> bool {
        let w = &self.rules.wanted;
        match w.parse::<u8>() {
            Ok(digit) => base(call).bytes().rev().find(u8::is_ascii_digit) == Some(b'0' + digit),
            Err(_) => w.is_empty() || w == continent,
        }
    }

    /// Everything that was heard in a period. `known` says who is in the log on this band.
    pub fn heard(&mut self, all: &[Heard], period: Ms, countries: &Countries, known: impl Fn(&str) -> bool) {
        for h in all {
            let Message::To { to, from, says } = &h.message else { continue };
            if !same_station(to, &self.me) || same_station(from, &self.me) {
                continue;
            }
            let db = as_report(h.snr);
            if let Some(w) = self.working.iter_mut().find(|w| same_station(&w.hound.call, from)) {
                match says {
                    // Before our report went out, theirs cannot be an answer to it.
                    Says::RReport(r) if w.reports > 0 => {
                        w.received = Some(*r);
                        w.bye_due = w.byes < MAX_BYES;
                    }
                    Says::Bye | Says::RogerBye if w.complete => w.quiet = PATIENCE + 1,
                    _ => {}
                }
                continue;
            }
            if let Some(l) = self.line.iter_mut().find(|l| same_station(&l.call, from)) {
                (l.db, l.last) = (db, period);
                continue;
            }
            let grid = match says {
                Says::Grid(g) => Some(g.clone()),
                Says::Nothing => None,
                _ => continue,
            };
            let continent = countries.of(from, false).map(|c| c.continent.clone()).unwrap_or_default();
            if !self.is_wanted(from, &continent) || !self.rules.again && known(from) {
                continue;
            }
            let km = grid.as_deref().and_then(|g| place::way(&self.grid, g)).map_or(0.0, |(km, _)| km);
            match self.callers.iter_mut().find(|c| c.call == *from) {
                Some(c) => (c.db, c.hz, c.last, c.grid) = (db, h.hz, period, grid.or(c.grid.take())),
                None => self.callers.push(Hound { call: from.clone(), grid, db, hz: h.hz, since: period, last: period, km, continent }),
            }
        }
        self.callers.retain(|c| c.last > period - KEEP_MS);
    }

    /// Who calls, in the order that the user wants. The first ones are the ones to answer.
    pub fn list(&self) -> Vec<&Hound> {
        let mut all: Vec<&Hound> = self.callers.iter().filter(|c| c.db <= self.rules.most_db).collect();
        all.sort_by(|a, b| a.call.cmp(&b.call));
        match self.rules.order {
            Order::Strongest => all.sort_by_key(|c| -c.db),
            Order::Farthest => all.sort_by(|a, b| b.km.total_cmp(&a.km)),
            Order::First => all.sort_by_key(|c| c.since),
            Order::Call => {}
            Order::Locator => all.sort_by_key(|c| c.grid.clone().unwrap_or("~".into())),
            Order::Continent => all.sort_by_key(|c| c.continent.clone()),
            Order::Random => all.sort_by_key(|c| c.call.bytes().fold(self.turns.wrapping_mul(40_503), |n, b| (n ^ b as u32).wrapping_mul(16_777_619))),
        }
        all.truncate(self.rules.show as usize);
        all
    }

    pub fn calling(&self) -> usize {
        self.callers.len()
    }

    /// The user picks somebody: at the end of the line, or before everybody else.
    pub fn pick(&mut self, call: &str, first: bool) {
        let Some(i) = self.callers.iter().position(|c| c.call == call) else { return };
        let c = self.callers.remove(i);
        self.line.insert(if first { 0 } else { self.line.len() }, c);
    }

    /// The first so many of the list.
    pub fn pick_some(&mut self, n: usize) {
        let calls: Vec<String> = self.list().iter().take(n).map(|c| c.call.clone()).collect();
        calls.iter().for_each(|c| self.pick(c, false));
    }

    /// Somebody does not have to be answered after all.
    pub fn drop(&mut self, call: &str) {
        self.line.retain(|c| c.call != call);
        self.working.retain(|w| w.hound.call != call);
    }

    /// Only the even periods are for the Fox.
    pub fn is_ours(period: Ms) -> bool {
        Mode::Ft8.is_even(period)
    }

    fn cq(&self) -> String {
        let wanted = if self.rules.wanted.is_empty() { String::new() } else { format!("{} ", self.rules.wanted) };
        // FT8 knows no CQ for one digit. Such a one goes to everybody, and only the wanted ones are listed.
        let wanted = if wanted.starts_with(|c: char| c.is_ascii_digit()) || !is_standard(&self.me) { String::new() } else { wanted };
        let grid = if is_standard(&self.me) { self.grid.as_str() } else { "" };
        format!("CQ {wanted}{} {grid}", self.me).trim_end().into()
    }

    /// What goes out in the next period of ours. `code` is the proof of now, if there is one.
    pub fn plan(&self, code: Option<&str>) -> Plan {
        let mut p = Plan::default();
        if !self.on {
            return p;
        }
        let most = self.rules.at_once.clamp(1, MOST_AT_ONCE) as usize;
        let short = base(&self.me);
        if self.rules.send_text && !self.rules.text.is_empty() {
            p.texts.push(self.rules.text.clone());
        }
        if let Some(code) = code.filter(|_| self.rules.prove && self.since_proof + 1 >= self.rules.prove_every && p.texts.len() < most) {
            p.texts.push(format!("{}.{code}", short.get(..6).unwrap_or(short)));
            p.proof = true;
        }
        let free = most - p.texts.len();
        let byes: Vec<&Working> = self.working.iter().filter(|w| w.bye_due).take(free).collect();
        // Whoever has no answer yet, and then the next ones in the line.
        let again = self.working.iter().filter(|w| w.received.is_none() && w.reports < MAX_REPORTS).map(|w| &w.hound);
        // Enough room for the reports of now when their answers come.
        let new = self.line.iter().take(most.saturating_sub(self.working.iter().filter(|w| w.received.is_none()).count()));
        let reports: Vec<&Hound> = again.chain(new).take(free).collect();
        for i in 0..byes.len().max(reports.len()) {
            let bye = byes.get(i).map(|w| base(&w.hound.call));
            let next = reports.get(i).map(|h| (base(&h.call), h.db));
            match (bye, next) {
                (Some(done), Some((next, db))) => {
                    let both = format!("{done} RR73; {next} <{}> {}", self.me, report(even(db)));
                    if crate::packing::pack(&both).is_some() {
                        p.texts.push(both);
                    } else {
                        // One of them has a call sign that does not fit here. The other one waits a turn.
                        p.texts.push(format!("{done} {short} RR73"));
                        p.byes.push(byes[i].hound.call.clone());
                        continue;
                    }
                }
                (Some(done), None) => p.texts.push(format!("{done} {short} RR73")),
                (None, Some((next, db))) => p.texts.push(format!("{next} {short} {}", report(even(db)))),
                (None, None) => {}
            }
            p.byes.extend(byes.get(i).map(|w| w.hound.call.clone()));
            p.reports.extend(reports.get(i).map(|h| h.call.clone()));
        }
        if p.texts.is_empty() || self.rules.more_cqs && self.since_cq + 1 >= CQ_EVERY && p.texts.len() < most {
            p.texts.push(self.cq());
            p.cq = true;
        }
        p
    }

    /// Call when everything in the plan really went out. Gives the contacts that are complete now.
    pub fn sent(&mut self, plan: &Plan, begins: Ms, ends: Ms) -> Vec<Contact> {
        self.turns += 1;
        self.since_cq = if plan.cq { 0 } else { self.since_cq + 1 };
        self.since_proof = if plan.proof { 0 } else { self.since_proof + 1 };
        for call in &plan.reports {
            if let Some(i) = self.line.iter().position(|l| l.call == *call) {
                let hound = self.line.remove(i);
                self.working.push(Working { hound, received: None, reports: 0, byes: 0, complete: false, bye_due: false, quiet: 0, began: begins });
            }
        }
        let mut done = vec![];
        for w in &mut self.working {
            w.quiet += 1;
            if plan.reports.contains(&w.hound.call) {
                (w.reports, w.quiet) = (w.reports + 1, 0);
            }
            if plan.byes.contains(&w.hound.call) {
                (w.byes, w.quiet, w.bye_due) = (w.byes + 1, 0, false);
                if !w.complete {
                    w.complete = true;
                    let h = &w.hound;
                    done.push(Contact {
                        call: h.call.clone(),
                        grid: h.grid.clone(),
                        sent: even(h.db),
                        received: w.received,
                        hz: h.hz,
                        began: w.began,
                        ended: ends,
                        exchange: None,
                        number: 0,
                    });
                }
            }
        }
        self.working.retain(|w| w.quiet <= PATIENCE);
        done
    }
}

/// The code of six digits that changes every half minute, as other programs make it too (RFC 6238). `secret` is
/// what the station got for it, in the letters A to Z and the digits 2 to 7. None if it is not right.
pub fn code_at(secret: &str, now: Ms) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_HMAC_SHA1_ALG_HANDLE, BCryptHash};
    let mut key = vec![];
    let (mut bits, mut n) = (0u32, 0);
    for c in secret.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let five = match c.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        (bits, n) = (bits << 5 | five as u32, n + 5);
        if n >= 8 {
            n -= 8;
            key.push((bits >> n) as u8);
        }
    }
    if key.is_empty() {
        return None;
    }
    let mut out = [0u8; 20];
    // SAFETY: everything lives through the call, and SHA-1 gives 20 bytes.
    unsafe { BCryptHash(BCRYPT_HMAC_SHA1_ALG_HANDLE, Some(&key), &(now / 30_000).to_be_bytes(), &mut out) }.ok().ok()?;
    let at = (out[19] & 15) as usize;
    let number = u32::from_be_bytes(out[at..at + 4].try_into().ok()?) & 0x7fff_ffff;
    Some(format!("{:06}", number % 1_000_000))
}

/// The call sign and the code in a text like "K8R.920749".
pub fn proof_in(text: &str) -> Option<(&str, &str)> {
    let (call, code) = text.split_once('.')?;
    let fine = (2..=6).contains(&call.len()) && call.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    (fine && code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())).then_some((call, code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::{Decode, tones_of};

    const T: Ms = 1_800_000_000_000;
    const TURN: Ms = 30_000;

    fn heard(texts: &[&str]) -> Vec<Heard> {
        let one = |(i, t): (usize, &&str)| Heard::new(Decode { text: t.to_string(), dt: 0.0, hz: 1100.0 + 60.0 * i as f32, snr: -5.0 - 2.0 * i as f32 });
        texts.iter().enumerate().map(one).collect()
    }

    struct Play {
        fox: Fox,
        at: Ms,
        log: Vec<Contact>,
    }

    impl Play {
        fn new(me: &str, rules: FoxRules) -> Play {
            Play { fox: Fox { me: me.into(), grid: "BL01".into(), rules, on: true, ..Fox::default() }, at: T, log: vec![] }
        }

        /// One turn of ours, and then what the Hounds say.
        fn turn(&mut self, texts: &[&str]) -> Vec<String> {
            let plan = self.fox.plan(Some("123456"));
            for t in &plan.texts {
                assert!(tones_of(Mode::Ft8, t).is_some(), "{t}");
            }
            assert!(plan.texts.len() <= self.fox.rules.at_once as usize);
            self.log.extend(self.fox.sent(&plan, self.at, self.at + 13_000));
            let known: Vec<String> = self.log.iter().map(|c| c.call.clone()).collect();
            self.fox.heard(&heard(texts), self.at + 15_000, &Countries::ours(), |c| known.iter().any(|k| k == c));
            self.at += TURN;
            plan.texts
        }
    }

    #[test]
    fn answers_several_at_once() {
        let mut p = Play::new("KH7Z", FoxRules { at_once: 2, more_cqs: false, ..FoxRules::default() });
        assert_eq!(p.turn(&["KH7Z K1ABC FN42", "KH7Z W9XYZ EN37", "KH7Z G4ABC IO91", "K1ABC PA3XYZ -10"]), ["CQ KH7Z BL01"]);
        assert_eq!(p.fox.list().iter().map(|h| h.call.as_str()).collect::<Vec<_>>(), ["K1ABC", "W9XYZ", "G4ABC"]);
        p.fox.pick_some(3);
        assert_eq!((p.fox.line.len(), p.fox.calling()), (3, 0));
        // Two of them, and the third waits.
        assert_eq!(p.turn(&["KH7Z K1ABC R-12", "KH7Z W9XYZ EN37"]), ["K1ABC KH7Z -06", "W9XYZ KH7Z -08"]);
        assert!(p.log.is_empty());
        assert_eq!(p.turn(&["KH7Z W9XYZ R-01", "KH7Z G4ABC R+03"]), ["K1ABC RR73; W9XYZ <KH7Z> -08", "G4ABC KH7Z -10"]);
        assert_eq!(p.log.iter().map(|c| (c.call.as_str(), c.sent, c.received)).collect::<Vec<_>>(), [("K1ABC", -6, Some(-12))]);
        assert_eq!(p.turn(&["KH7Z K1ABC R-12"]), ["W9XYZ KH7Z RR73", "G4ABC KH7Z RR73"]);
        // K1ABC missed it. It gets another RR73, and is in the log once.
        assert_eq!(p.turn(&[]), ["K1ABC KH7Z RR73"]);
        assert_eq!(p.log.len(), 3);
        // Nobody is left, so it calls again. Who is in the log is not listed any more.
        assert_eq!(p.turn(&["KH7Z K1ABC FN42"]), ["CQ KH7Z BL01"]);
        for _ in 0..4 {
            p.turn(&[]);
        }
        assert!(p.fox.working.is_empty());
        p.turn(&["KH7Z K1ABC FN42"]);
        assert_eq!(p.fox.calling(), 0);
        p.fox.rules.again = true;
        p.turn(&["KH7Z K1ABC FN42"]);
        assert_eq!(p.fox.calling(), 1);
    }

    #[test]
    fn gives_up_and_goes_on() {
        let mut p = Play::new("KH1/KH7Z", FoxRules { at_once: 1, more_cqs: false, ..FoxRules::default() });
        assert_eq!(p.turn(&["KH7Z K1ABC FN42", "KH7Z PJ4/G4ABC", "KH7Z W9XYZ EN37"]), ["CQ KH1/KH7Z"]);
        p.fox.pick_some(1);
        p.fox.pick("W9XYZ", false);
        for _ in 0..3 {
            assert_eq!(p.turn(&[]), ["K1ABC KH7Z -06"]);
        }
        // After three times it waits for a late answer, and then takes the next one.
        let texts: Vec<_> = (0..5).flat_map(|_| p.turn(&[])).collect();
        assert_eq!(texts.last().unwrap(), "W9XYZ KH7Z -10");
        assert!(p.log.is_empty() && p.fox.working.len() == 1);
        p.fox.drop("W9XYZ");
        assert!(p.fox.working.is_empty());
        p.fox.stop();
        assert_eq!(p.turn(&[]), [""; 0]);
    }

    #[test]
    fn texts_and_proof_and_cq() {
        let rules = FoxRules { at_once: 5, text: "TNX 73".into(), send_text: true, prove: true, prove_every: 2, ..FoxRules::default() };
        let mut p = Play::new("KH7Z", rules);
        assert_eq!(p.turn(&[]), ["TNX 73"]);
        assert_eq!(p.turn(&[]), ["TNX 73", "KH7Z.123456"]);
        assert_eq!(p.turn(&[]), ["TNX 73"]);
        assert_eq!(p.turn(&[]), ["TNX 73", "KH7Z.123456", "CQ KH7Z BL01"]);
        assert_eq!(proof_in("KH7Z.123456"), Some(("KH7Z", "123456")));
        assert!(proof_in("TNX 73").is_none() && proof_in("KH7Z.12345").is_none() && proof_in("CQ KH7Z.123456").is_none());
    }

    #[test]
    fn whom_it_wants_and_in_what_order() {
        let mut p = Play::new("KH7Z", FoxRules::default());
        let calls = ["KH7Z K1ABC FN42", "KH7Z G4ABC IO91", "KH7Z JA1XYZ PM95", "KH7Z W9XYZ EN37"];
        p.turn(&calls);
        for (order, want) in [
            (Order::Strongest, ["K1ABC", "G4ABC", "JA1XYZ", "W9XYZ"]),
            (Order::Farthest, ["G4ABC", "K1ABC", "W9XYZ", "JA1XYZ"]),
            (Order::Call, ["G4ABC", "JA1XYZ", "K1ABC", "W9XYZ"]),
            (Order::Locator, ["W9XYZ", "K1ABC", "G4ABC", "JA1XYZ"]),
            (Order::Continent, ["JA1XYZ", "G4ABC", "K1ABC", "W9XYZ"]),
        ] {
            p.fox.rules.order = order;
            assert_eq!(p.fox.list().iter().map(|h| h.call.as_str()).collect::<Vec<_>>(), want, "{order:?}");
        }
        (p.fox.rules.most_db, p.fox.rules.show) = (-7, 2);
        assert_eq!(p.fox.list().len(), 2);
        for (wanted, cq, n) in [("EU", "CQ EU KH7Z BL01", 1), ("1", "CQ KH7Z BL01", 2)] {
            let mut p = Play::new("KH7Z", FoxRules { wanted: wanted.into(), ..FoxRules::default() });
            assert_eq!(p.turn(&calls), [cq]);
            assert_eq!(p.fox.calling(), n);
        }
        // Whoever stops calling goes away.
        for _ in 0..5 {
            p.turn(&[]);
        }
        assert_eq!(p.fox.calling(), 0);
    }

    #[test]
    fn the_code_of_the_description() {
        // RFC 6238, appendix B, of which the last six digits. The secret there is 12345678901234567890.
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        for (seconds, code) in [(59, "287082"), (1_111_111_109, "081804"), (1_234_567_890, "005924"), (20_000_000_000, "353130")] {
            assert_eq!(code_at(secret, seconds * 1000).as_deref(), Some(code));
        }
        assert!(code_at("", T).is_none() && code_at("not right!", T).is_none());
        assert!(code_at("gezd gnbv", T).is_some());
    }
}
