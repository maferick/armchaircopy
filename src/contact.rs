//! The order of messages in a normal contact, and what to do when an answer does not come.
//!
//! | who calls CQ     | who answers       |
//! |------------------|-------------------|
//! | CQ K1ABC FN42    |                   |
//! |                  | K1ABC W9XYZ EN37  |
//! | W9XYZ K1ABC -12  |                   |
//! |                  | K1ABC W9XYZ R-07  |
//! | W9XYZ K1ABC RR73 |                   |
//! |                  | K1ABC W9XYZ 73    |
//!
//! In a contest where stations exchange locators, the locator takes the place of the report: W9XYZ K1ABC R FN42.
//!
//! Only logic: it is told what was heard and what was really sent, and says what to send next. It never
//! goes a step further because of something this program sent, only because of something it heard. The
//! same message goes out again until the answer comes, or until it was sent often enough.

use serde::{Deserialize, Serialize};

use std::sync::Arc;

use crate::country::Country;
use crate::message::{Message, Says, as_report, is_standard, report, same_station};
use crate::mode::Mode;
use crate::place;
use crate::time::Ms;
use crate::worked::Kind;

/// How often the last message goes out again when the other station repeats its own.
const MAX_LAST: u32 = 3;

/// A message that was heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub message: Message,
    pub hz: f32,
    pub snr: f32,
    pub dt: f32,
    /// Everything that it can be marked for, and the country of whoever sent it. The station fills these in.
    pub kinds: Vec<Kind>,
    pub country: Option<Arc<Country>>,
}

impl Heard {
    pub fn new(d: crate::decoder::Decode) -> Self {
        Heard { message: Message::read(&d.text), text: d.text, hz: d.hz, snr: d.snr, dt: d.dt, kinds: vec![], country: None }
    }
}

/// Who gets the answer when several stations answer a CQ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Respond {
    #[default]
    Strongest,
    Farthest,
    /// Nobody by itself: the user chooses from the list.
    Ask,
}

impl Respond {
    pub const ALL: [(Respond, &str); 3] =
        [(Respond::Strongest, "The strongest station"), (Respond::Farthest, "The farthest station"), (Respond::Ask, "Nobody, you choose")];

    pub fn next(self) -> Respond {
        let i = Respond::ALL.iter().position(|(r, _)| *r == self).unwrap_or(0);
        Respond::ALL[(i + 1) % 3].0
    }
}

/// In which periods a CQ goes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    /// The first one that comes.
    #[default]
    Next,
    Even,
    Odd,
}

/// The habits of this station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Goes on by itself when an answer comes.
    pub auto: bool,
    pub respond: Respond,
    pub turn: Turn,
    /// For whom the CQ is, like DX or EU. Up to four letters or three digits, or empty.
    pub wanted: String,
    /// Answers a CQ with the report at once, without the locator.
    pub skip_locator: bool,
    /// RRR instead of RR73, and then a goodbye.
    pub rrr: bool,
    /// A contest where stations exchange locators.
    pub contest: bool,
    /// How often a message goes out without an answer.
    pub tries: u32,
    /// The same for a CQ.
    pub cq_tries: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            auto: true,
            respond: Respond::Strongest,
            turn: Turn::Next,
            wanted: String::new(),
            skip_locator: false,
            rrr: false,
            contest: false,
            tries: 6,
            // Ten minutes, in FT8.
            cq_tries: 20,
        }
    }
}

/// Whether FT8 can say for whom a CQ is with this word.
pub fn is_wanted(word: &str) -> bool {
    let all = |f: fn(&u8) -> bool| word.bytes().all(|b| f(&b));
    word.is_empty() || word.len() <= 4 && all(u8::is_ascii_uppercase) || word.len() == 3 && all(u8::is_ascii_digit)
}

/// What this station sends now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Cq,
    /// The first answer to a CQ, with the locator.
    Answer,
    Report,
    RReport,
    /// Everything is in. RR73.
    RogerBye,
    Bye,
}

/// A contact with one station, complete or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub call: String,
    pub grid: Option<String>,
    /// How strong they are here.
    pub sent: i32,
    /// How strong we are there.
    pub received: Option<i32>,
    pub hz: f32,
    pub began: Ms,
    pub ended: Ms,
    /// In a contest: what this station gave, and what it got.
    pub exchange: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Both sides have both reports: this goes in the log.
    Complete(Contact),
    /// They did not answer any more.
    GaveUp { call: String, tries: u32 },
    /// Nobody answered the CQ.
    NobodyCame,
    /// The station that we call is in contact with another one.
    Busy { call: String, with: String },
}

#[derive(Clone, Debug)]
struct Now {
    step: Step,
    /// None while calling CQ.
    with: Option<Contact>,
    /// Which periods are ours.
    even: bool,
    tries: u32,
    /// The contact is in the log; only a goodbye is left.
    complete: bool,
    /// The message has to go out in the next period of ours.
    due: bool,
}

pub struct Sequence {
    pub me: String,
    /// Four characters, or empty.
    pub grid: String,
    pub mode: Mode,
    pub rules: Rules,
    now: Option<Now>,
}

impl Sequence {
    pub fn new(me: &str, grid: &str) -> Self {
        Sequence { me: me.into(), grid: grid.get(..4).unwrap_or("").to_uppercase(), mode: Mode::Ft8, rules: Rules::default(), now: None }
    }

    pub fn call_cq(&mut self, even: bool) {
        self.now = Some(Now { step: Step::Cq, with: None, even, tries: 0, complete: false, due: true });
    }

    /// Answers a station that was heard in this period: one that calls CQ, one that calls us, or any other.
    /// False if there is nobody to answer in it.
    pub fn answer(&mut self, h: &Heard, period: Ms) -> bool {
        let Some(call) = h.message.from().filter(|c| !same_station(c, &self.me)) else { return false };
        let grid = match &h.message {
            Message::Cq { grid, .. } => grid.clone(),
            Message::To { says: Says::Grid(g), .. } => Some(g.clone()),
            _ => None,
        };
        let contact = Contact {
            call: call.into(),
            grid,
            sent: as_report(h.snr),
            received: None,
            hz: h.hz,
            began: period,
            ended: period,
            exchange: None,
        };
        // They send in this period, so we send in the other one.
        self.begin(contact, !self.mode.is_even(period));
        if h.message.is_for(&self.me) {
            self.go_on(h, period);
        }
        true
    }

    fn begin(&mut self, with: Contact, even: bool) {
        let step = if self.rules.skip_locator && !self.rules.contest { Step::Report } else { Step::Answer };
        self.now = Some(Now { step, with: Some(with), even, tries: 0, complete: false, due: true });
    }

    /// Calls a station that was not heard, or not by this program.
    pub fn call(&mut self, call: &str, grid: Option<String>, hz: f32, now: Ms, even: bool) {
        self.begin(Contact { call: call.into(), grid, sent: -10, received: None, hz, began: now, ended: now, exchange: None }, even);
    }

    /// The user chooses what goes out next, in the contact that is going on.
    pub fn choose(&mut self, step: Step) {
        if let Some(n) = &mut self.now
            && (n.with.is_some() || step == Step::Cq)
        {
            (n.step, n.tries, n.due) = (step, 0, true);
        }
    }

    /// The user knows better how strong they are.
    pub fn set_report(&mut self, db: i32) {
        if let Some(c) = self.now.as_mut().and_then(|n| n.with.as_mut()) {
            c.sent = db.clamp(-30, 30);
        }
    }

    /// The user says that this contact is good enough for the log. None if it is there already.
    pub fn complete_now(&mut self, now: Ms) -> Option<Contact> {
        let n = self.now.as_mut().filter(|n| !n.complete)?;
        let c = n.with.as_mut()?;
        (n.complete, c.ended) = (true, now);
        Some(c.clone())
    }

    /// The periods that this station sends in.
    pub fn set_even(&mut self, even: bool) {
        if let Some(n) = &mut self.now {
            n.even = even;
        }
    }

    pub fn stop(&mut self) {
        self.now = None;
    }

    pub fn step(&self) -> Option<Step> {
        self.now.as_ref().map(|n| n.step)
    }

    pub fn with(&self) -> Option<&Contact> {
        self.now.as_ref()?.with.as_ref()
    }

    pub fn is_complete(&self) -> bool {
        self.now.as_ref().is_some_and(|n| n.complete)
    }

    /// How often the message of now went out.
    pub fn tries(&self) -> u32 {
        self.now.as_ref().map_or(0, |n| n.tries)
    }

    /// Whether we send in the first and third period of the minute.
    pub fn even(&self) -> Option<bool> {
        self.now.as_ref().map(|n| n.even)
    }

    /// The text of the message of now.
    pub fn text(&self) -> Option<String> {
        self.now.as_ref().map(|n| self.text_at(n.step))
    }

    /// What this station would send at a step of this contact.
    pub fn text_at(&self, step: Step) -> String {
        let me = &self.me;
        let (them, db) = self.with().map_or(("", 0), |c| (c.call.as_str(), c.sent));
        // A call sign like PJ4/K1ABC takes the room of the locator.
        let grid = if is_standard(me) { self.grid.as_str() } else { "" };
        let wanted = match () {
            _ if !is_standard(me) => "",
            _ if self.rules.contest && self.rules.wanted.is_empty() => "TEST ",
            _ if self.rules.wanted.is_empty() => "",
            _ => &format!("{} ", self.rules.wanted),
        };
        // Whoever sends a report in a contest gets one back.
        let locators = self.rules.contest && self.with().is_none_or(|c| c.received.is_none());
        let text = match step {
            Step::Cq => format!("CQ {wanted}{me} {grid}"),
            Step::Answer => format!("{them} {me} {grid}"),
            Step::Report => format!("{them} {me} {}", report(db)),
            Step::RReport if locators => format!("{them} {me} R {}", self.grid),
            Step::RReport => format!("{them} {me} R{}", report(db)),
            // FT4 has no time for one more round.
            Step::RogerBye if self.rules.rrr && self.mode == Mode::Ft8 => format!("{them} {me} RRR"),
            Step::RogerBye => format!("{them} {me} RR73"),
            Step::Bye => format!("{them} {me} 73"),
        };
        text.trim_end().into()
    }

    /// What has to go out in this period.
    pub fn to_send(&self, period: Ms) -> Option<String> {
        let n = self.now.as_ref()?;
        (n.due && n.even == self.mode.is_even(period)).then(|| self.text_at(n.step))
    }

    /// Call when the message of [`Self::to_send`] really went out.
    pub fn sent(&mut self) {
        if let Some(n) = &mut self.now {
            n.tries += 1;
            // A goodbye goes out once, and again only if they show that they missed it.
            n.due = n.step < Step::RogerBye;
        }
    }

    /// Everything that was heard in a period. Call this for every period, also when nothing was heard.
    pub fn heard(&mut self, all: &[Heard], period: Ms) -> Vec<News> {
        let mut news = vec![];
        let Some(n) = &self.now else { return news };
        // In our own periods there is nothing to hear from them.
        if n.even == self.mode.is_even(period) {
            return news;
        }
        if n.step == Step::Cq {
            // Only a first call: somebody who is still at the end of a contact with us does not start one.
            let calls_us = |h: &&Heard| {
                matches!(&h.message, Message::To { to, says: Says::Grid(_) | Says::Nothing | Says::Report(_), .. } if same_station(to, &self.me))
            };
            let far = |h: &Heard| match &h.message {
                Message::To { says: Says::Grid(g), .. } => place::way(&self.grid, g).map_or(0.0, |(km, _)| km),
                _ => 0.0,
            };
            let better = |a: &&Heard, b: &&Heard| match self.rules.respond {
                Respond::Farthest => far(a).total_cmp(&far(b)).then(a.snr.total_cmp(&b.snr)),
                _ => a.snr.total_cmp(&b.snr),
            };
            let best = all.iter().filter(calls_us).filter(|_| self.rules.auto && self.rules.respond != Respond::Ask).max_by(better);
            if let Some(h) = best.cloned() {
                self.answer(&h, period);
            } else if n.tries >= self.rules.cq_tries {
                self.now = None;
                news.push(News::NobodyCame);
            }
            return news;
        }
        let Some(them) = n.with.as_ref().map(|c| c.call.clone()) else { return news };
        let theirs = |h: &&Heard| h.message.from().is_some_and(|f| same_station(f, &them));
        if let Some(h) = all.iter().filter(theirs).find(|h| h.message.is_for(&self.me)) {
            news.extend(self.go_on(h, period));
            return news;
        }
        let n = self.now.as_mut().expect("it was there above");
        if n.complete {
            // They are content, or they are gone. Either way it is over.
            if !n.due {
                self.now = None;
            }
            return news;
        }
        let other = all.iter().filter(theirs).find_map(|h| match &h.message {
            Message::To { to, .. } => Some(to.clone()),
            _ => None,
        });
        if let Some(with) = other.filter(|_| n.step == Step::Answer) {
            self.now = None;
            news.push(News::Busy { call: them, with });
        } else if n.tries >= self.rules.tries {
            let tries = n.tries;
            self.now = None;
            news.push(News::GaveUp { call: them, tries });
        }
        news
    }

    /// They said something to us.
    fn go_on(&mut self, h: &Heard, period: Ms) -> Option<News> {
        let (contest, auto, mine) = (self.rules.contest, self.rules.auto, self.grid.clone());
        let n = self.now.as_mut()?;
        let c = n.with.as_mut()?;
        let Message::To { says, .. } = &h.message else { return None };
        c.hz = h.hz;
        if !auto && n.tries > 0 {
            // The user chooses what comes next. What they said is kept for the log.
            match says {
                Says::Report(r) | Says::RReport(r) => c.received = Some(*r),
                Says::Grid(g) | Says::RGrid(g) => c.grid = Some(g.clone()),
                _ => {}
            }
            return None;
        }
        let next = match says {
            Says::Grid(g) if contest && !n.complete => {
                (c.grid, c.exchange) = (Some(g.clone()), Some((mine, g.clone())));
                Step::RReport
            }
            Says::RGrid(g) if n.step == Step::Answer && n.tries > 0 => {
                (c.grid, c.exchange) = (Some(g.clone()), Some((mine, g.clone())));
                Step::RogerBye
            }
            Says::RGrid(_) if n.step == Step::RogerBye => Step::RogerBye,
            // A first call, or our report did not arrive.
            Says::Grid(_) | Says::Nothing if !n.complete => {
                if let Says::Grid(g) = says {
                    c.grid = Some(g.clone());
                }
                Step::Report
            }
            Says::Report(r) if !n.complete => {
                c.received = Some(*r);
                Step::RReport
            }
            // Before our own report went out, theirs cannot confirm it.
            Says::RReport(r) if n.step == Step::Report && n.tries > 0 => {
                c.received = Some(*r);
                Step::RogerBye
            }
            // Our RR73 did not arrive.
            Says::RReport(_) if n.step == Step::RogerBye => Step::RogerBye,
            Says::Roger | Says::RogerBye if n.step >= Step::RReport && n.step != Step::RogerBye => Step::Bye,
            // Goodbye without RR73, after our R-report: they have everything too.
            Says::Bye if n.step == Step::RReport => Step::Bye,
            Says::Bye if n.complete => {
                self.now = None;
                return None;
            }
            // Something that does not fit. Go on with what we were sending.
            _ => return None,
        };
        if next != n.step {
            (n.step, n.tries) = (next, 0);
        }
        n.due = next < Step::RogerBye || n.tries < MAX_LAST;
        if next >= Step::RogerBye && !n.complete {
            n.complete = true;
            c.ended = period + self.mode.period_ms();
            return Some(News::Complete(c.clone()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Ms = 1_800_000_000_000;
    const PERIOD_MS: Ms = Mode::Ft8.period_ms();
    const MAX_TRIES: u32 = 6;
    const MAX_CQ: u32 = 20;

    fn heard(text: &str, snr: f32) -> Heard {
        Heard::new(crate::decoder::Decode { text: text.into(), hz: 1000.0, snr, dt: 0.1 })
    }

    /// Plays one minute after the other: what they send, and what we send in the period after it.
    struct Play {
        s: Sequence,
        period: Ms,
        news: Vec<News>,
    }

    impl Play {
        fn new() -> Play {
            Play { s: Sequence::new("PA0BWL", "AA00xx"), period: T, news: vec![] }
        }

        /// They send in even periods. Gives what we send after it.
        fn hear(&mut self, texts: &[&str]) -> Option<String> {
            let all: Vec<_> = texts.iter().map(|t| heard(t, -12.4)).collect();
            assert_eq!(self.s.to_send(self.period), None, "that is their period");
            self.news.extend(self.s.heard(&all, self.period));
            self.period += PERIOD_MS;
            let out = self.s.to_send(self.period);
            if out.is_some() {
                self.s.sent();
            }
            // Whatever comes in during our own period changes nothing.
            self.news.extend(self.s.heard(&[heard("PA0BWL K1ABC R-01", 0.0)], self.period));
            self.period += PERIOD_MS;
            out
        }
    }

    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    #[test]
    fn calling_cq_until_the_end() {
        let mut p = Play::new();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["CQ G4ABC IO91"]), some("CQ PA0BWL AA00"));
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC R-07"]), some("K1ABC PA0BWL RR73"));
        assert_eq!(p.hear(&["PA0BWL K1ABC 73"]), None);
        let [News::Complete(c)] = &p.news[..] else { panic!("{:?}", p.news) };
        assert_eq!((c.call.as_str(), c.grid.as_deref(), c.sent, c.received), ("K1ABC", Some("FN42"), -12, Some(-7)));
        assert_eq!((c.began, c.ended), (T + 30_000, T + 75_000));
        assert_eq!(p.s.step(), None);
    }

    #[test]
    fn answering_a_cq_until_the_end() {
        let mut p = Play::new();
        assert!(p.s.answer(&heard("CQ K1ABC FN42", 3.2), T));
        assert_eq!(p.hear(&[]), some("K1ABC PA0BWL AA00"));
        assert_eq!(p.hear(&["PA0BWL K1ABC -15"]), some("K1ABC PA0BWL R+03"));
        assert!(p.news.is_empty());
        assert_eq!(p.hear(&["PA0BWL K1ABC RR73"]), some("K1ABC PA0BWL 73"));
        assert!(matches!(&p.news[..], [News::Complete(c)] if c.received == Some(-15) && c.sent == 3));
        assert_eq!(p.hear(&["CQ K1ABC FN42"]), None);
        assert_eq!((p.s.step(), p.news.len()), (None, 1));
    }

    #[test]
    fn every_message_can_get_lost() {
        let mut p = Play::new();
        p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        assert_eq!(p.hear(&[]), some("K1ABC PA0BWL AA00"));
        assert_eq!(p.hear(&["CQ K1ABC FN42"]), some("K1ABC PA0BWL AA00"));
        assert_eq!(p.hear(&["PA0BWL K1ABC -15"]), some("K1ABC PA0BWL R-12"));
        // They missed it, then we heard nothing.
        assert_eq!(p.hear(&["PA0BWL K1ABC -15"]), some("K1ABC PA0BWL R-12"));
        assert_eq!(p.hear(&[]), some("K1ABC PA0BWL R-12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC RRR"]), some("K1ABC PA0BWL 73"));
        // They repeat, so they missed our 73. But not for ever, and it is logged once.
        for want in [some("K1ABC PA0BWL 73"), some("K1ABC PA0BWL 73"), None] {
            assert_eq!(p.hear(&["PA0BWL K1ABC RRR"]), want);
        }
        assert_eq!(p.news.len(), 1);

        let mut p = Play::new();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC R-07"]), some("K1ABC PA0BWL RR73"));
        assert_eq!(p.hear(&["PA0BWL K1ABC R-07"]), some("K1ABC PA0BWL RR73"));
        assert_eq!(p.hear(&[]), None);
        assert_eq!((p.news.len(), p.s.step()), (1, None));
    }

    #[test]
    fn gives_up_when_no_answer_comes() {
        let mut p = Play::new();
        p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        let sent = (0..10).filter(|_| p.hear(&["CQ G4ABC IO91"]).is_some()).count() as u32;
        assert_eq!(sent, MAX_TRIES);
        assert_eq!(p.news, [News::GaveUp { call: "K1ABC".into(), tries: MAX_TRIES }]);

        // Halfway a contact it is the same, and nothing goes in the log.
        let mut p = Play::new();
        p.s.call_cq(false);
        p.hear(&["PA0BWL K1ABC FN42"]);
        let sent = 1 + (0..10).filter(|_| p.hear(&[]).is_some()).count() as u32;
        assert_eq!((sent, p.news.len()), (MAX_TRIES, 1));
        assert!(matches!(p.news[0], News::GaveUp { .. }));

        let mut p = Play::new();
        p.s.call_cq(false);
        let sent = (0..30).filter(|_| p.hear(&[]).is_some()).count() as u32;
        assert_eq!((sent, &p.news[..]), (MAX_CQ, &[News::NobodyCame][..]));
    }

    #[test]
    fn stops_calling_a_station_that_works_another() {
        let mut p = Play::new();
        p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        p.hear(&[]);
        assert_eq!(p.hear(&["G4ABC K1ABC -08"]), None);
        assert_eq!(p.news, [News::Busy { call: "K1ABC".into(), with: "G4ABC".into() }]);
    }

    #[test]
    fn nothing_goes_out_while_sending_is_off() {
        // `sent` is not called then. The message waits, and is not counted.
        let mut s = Sequence::new("PA0BWL", "");
        s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        for i in 0..20 {
            assert_eq!(s.heard(&[], T + i * 2 * PERIOD_MS), []);
            assert_eq!(s.to_send(T + (i * 2 + 1) * PERIOD_MS), some("K1ABC PA0BWL"));
        }
        assert_eq!(s.tries(), 0);
        // An R-report cannot be an answer to a report that never went out.
        s.heard(&[heard("PA0BWL K1ABC FN42", 0.0)], T);
        s.heard(&[heard("PA0BWL K1ABC R-05", 0.0)], T);
        assert_eq!(s.step(), Some(Step::Report));
    }

    #[test]
    fn a_strange_start() {
        // Somebody starts with a report instead of a locator.
        let mut p = Play::new();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC -03"]), some("K1ABC PA0BWL R-12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC RR73"]), some("K1ABC PA0BWL 73"));
        assert_eq!(p.news.len(), 1);
        // The loudest of two callers goes first, and a goodbye is no call.
        let mut s = Sequence::new("PA0BWL", "AA00");
        s.call_cq(false);
        s.heard(&[heard("PA0BWL K1ABC FN42", -15.0), heard("PA0BWL G4ABC IO91", -3.0), heard("PA0BWL W9XYZ 73", 9.0)], T);
        assert_eq!(s.text(), some("G4ABC PA0BWL -03"));
        // Our own message is not somebody to answer.
        assert!(!s.answer(&heard("CQ PA0BWL AA00", 0.0), T) && !s.answer(&heard("TNX 73 GL", 0.0), T));
    }

    #[test]
    fn all_messages_can_be_sent() {
        let mut s = Sequence::new("PA0BWL", "AA00");
        s.answer(&heard("CQ K1ABC FN42", -30.0), T);
        for step in [Step::Cq, Step::Answer, Step::Report, Step::RReport, Step::RogerBye, Step::Bye] {
            let text = s.text_at(step);
            assert!(crate::decoder::tones_of(Mode::Ft8, &text).is_some(), "{text}");
        }
    }

    /// Two stations that hear each other, one period after the other.
    fn both(a: &mut Sequence, b: &mut Sequence) -> (Vec<String>, Vec<News>) {
        let (mut said, mut news) = (vec![], vec![]);
        for i in 0..12 {
            let period = T + i * a.mode.period_ms();
            let (from, to) = if a.to_send(period).is_some() { (&mut *a, &mut *b) } else { (&mut *b, &mut *a) };
            let Some(text) = from.to_send(period) else { continue };
            assert!(crate::decoder::tones_of(from.mode, &text).is_some(), "\"{text}\" cannot be sent");
            from.sent();
            news.extend(to.heard(&[heard(&text, -9.0)], period));
            said.push(text);
        }
        (said, news)
    }

    fn station(me: &str, grid: &str, rules: &Rules) -> Sequence {
        let mut s = Sequence::new(me, grid);
        s.rules = rules.clone();
        s
    }

    #[test]
    fn a_contest_with_locators() {
        let rules = Rules { contest: true, ..Rules::default() };
        let (mut a, mut b) = (station("PA0BWL", "AA00", &rules), station("K1ABC", "FN42", &rules));
        a.call_cq(true);
        b.answer(&heard("CQ TEST PA0BWL AA00", 0.0), T);
        let (said, news) = both(&mut a, &mut b);
        assert_eq!(said, ["CQ TEST PA0BWL AA00", "PA0BWL K1ABC FN42", "K1ABC PA0BWL R AA00", "PA0BWL K1ABC RR73", "K1ABC PA0BWL 73"]);
        let given: Vec<_> = news.iter().map(|n| if let News::Complete(c) = n { c.exchange.clone().unwrap() } else { panic!() }).collect();
        assert_eq!(given, [("FN42".into(), "AA00".into()), ("AA00".into(), "FN42".into())]);
    }

    #[test]
    fn a_long_call_sign_on_either_side() {
        for (one, other) in [("PJ4/K1ABC", "PA0BWL"), ("PA0BWL", "PJ4/K1ABC")] {
            let (mut a, mut b) = (station(one, "FK52", &Rules::default()), station(other, "AA00", &Rules::default()));
            a.call_cq(true);
            let cq = a.text().unwrap();
            b.answer(&heard(&cq, 0.0), T);
            let (said, news) = both(&mut a, &mut b);
            println!("{said:#?}");
            assert_eq!((said.len(), news.len()), (6, 2));
        }
    }

    #[test]
    fn every_habit_changes_the_messages() {
        let rules = Rules { skip_locator: true, rrr: true, wanted: "DX".into(), ..Rules::default() };
        let mut s = station("PA0BWL", "AA00", &rules);
        s.call_cq(true);
        assert_eq!(s.text(), some("CQ DX PA0BWL AA00"));
        s.answer(&heard("CQ K1ABC FN42", 2.0), T);
        assert_eq!((s.text(), s.text_at(Step::RogerBye)), (some("K1ABC PA0BWL +02"), "K1ABC PA0BWL RRR".into()));
        s.mode = Mode::Ft4;
        assert_eq!(s.text_at(Step::RogerBye), "K1ABC PA0BWL RR73");
        s.set_report(-4);
        s.choose(Step::RReport);
        assert_eq!(s.text(), some("K1ABC PA0BWL R-04"));
        assert!(s.complete_now(T).is_some() && s.complete_now(T).is_none());

        // The farthest, or nobody.
        let calls = [heard("PA0BWL G4ABC AB01", 5.0), heard("PA0BWL K1ABC FN42", -15.0)];
        for (respond, with) in [(Respond::Strongest, Some("G4ABC")), (Respond::Farthest, Some("K1ABC")), (Respond::Ask, None)] {
            let mut s = station("PA0BWL", "AA00", &Rules { respond, ..Rules::default() });
            s.call_cq(false);
            s.heard(&calls, T);
            assert_eq!(s.with().map(|c| c.call.as_str()), with);
        }
        // Without automatic steps the user has to choose, but what they said is kept.
        let mut s = station("PA0BWL", "AA00", &Rules { auto: false, ..Rules::default() });
        s.answer(&heard("CQ K1ABC FN42", 0.0), T);
        s.sent();
        s.heard(&[heard("PA0BWL K1ABC -15", 0.0)], T + 2 * PERIOD_MS);
        assert_eq!((s.step(), s.with().unwrap().received), (Some(Step::Answer), Some(-15)));
        for (word, fine) in [("", true), ("DX", true), ("TEST", true), ("040", true), ("40", false), ("EUROPE", false), ("dx", false)] {
            assert_eq!(is_wanted(word), fine, "{word}");
        }
    }
}
