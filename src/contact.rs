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
//! A contest has something else in place of the report. Where stations exchange locators, that is W9XYZ K1ABC R FN42.
//! In Field Day and FT Roundup, whoever answers a CQ says it at once: K1ABC W9XYZ 6A WI, and then W9XYZ K1ABC R 2B EMA.
//!
//! A Hound calls an expedition, the Fox, that answers several stations at once:
//!
//! | Fox                              | Hound                                              |
//! |----------------------------------|----------------------------------------------------|
//! | CQ KH7Z                          | KH7Z W9XYZ EN37, above 1000 Hz                     |
//! | K1ABC RR73; W9XYZ <KH7Z> -08     | KH7Z W9XYZ R-12, where the Fox sent this           |
//! | W9XYZ RR73; G4ABC <KH7Z> -15     | nothing: the contact is complete                   |
//!
//! Only logic: it is told what was heard and what was really sent, and says what to send next. It never
//! goes a step further because of something this program sent, only because of something it heard. The
//! same message goes out again until the answer comes, or until it was sent often enough.

use serde::{Deserialize, Serialize};

use std::sync::Arc;

use crate::contest::{Activity, contest_of, strength};
use crate::country::Country;
use crate::message::{Message, Says, as_report, base, is_standard, report, same_station};
use crate::mode::Mode;
use crate::place;
use crate::time::Ms;
use crate::worked::Kind;

/// How often the last message goes out again when the other station repeats its own.
const MAX_LAST: u32 = 3;
/// A Hound calls for two minutes, and then the user has to want it once more.
pub const HOUND_TRIES: u32 = 5;
/// Below this only the Fox sends.
pub const HOUND_FROM_HZ: f32 = 1000.0;
/// A station that the user calls is gone when it was not heard for so long.
const GONE_MS: Ms = 5 * 60_000;
/// A Hound that gets no answer to its report tries another place, so far from the first.
const HOUND_STEP_HZ: f32 = 300.0;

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
    /// Found by the second look, some time after the others.
    pub late: bool,
}

impl Heard {
    pub fn new(d: crate::decoder::Decode) -> Self {
        Heard::in_mode(d, Mode::Ft8)
    }

    pub fn in_mode(d: crate::decoder::Decode, mode: Mode) -> Self {
        Heard { message: if mode == Mode::Wspr { Message::read_beacon(&d.text) } else { Message::read(&d.text) }, text: d.text, hz: d.hz, snr: d.snr, dt: d.dt, kinds: vec![], country: None, late: false }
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
    pub activity: Activity,
    /// What this station says in Field Day, such as "2B EMA".
    pub field_day: String,
    /// The state or province in FT Roundup. DX: the number of the contact.
    pub state: String,
    /// How often a message goes out without an answer.
    pub tries: u32,
    /// A station that the user chose is called until it answers or the user stops, however often that is.
    pub keep_calling: bool,
    /// The same for a CQ.
    pub cq_tries: u32,
    /// After a contact with somebody who came on our CQ, that CQ goes out again.
    pub cq_goes_on: bool,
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
            activity: Activity::Normal,
            field_day: "1D DX".into(),
            state: "DX".into(),
            tries: 6,
            keep_calling: true,
            // Ten minutes, in FT8.
            cq_tries: 20,
            cq_goes_on: true,
        }
    }
}

/// Whether FT8 can say for whom a CQ is with this word.
pub fn is_wanted(word: &str) -> bool {
    let all = |f: fn(&u8) -> bool| word.bytes().all(|b| f(&b));
    word.is_empty() || word.len() <= 4 && all(u8::is_ascii_uppercase) || word.len() == 3 && all(u8::is_ascii_digit)
}

/// What this station sends now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    /// The number of this contact, for contests that count them.
    pub number: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Both sides have both reports: this goes in the log.
    Complete(Contact),
    /// They did not answer any more.
    GaveUp { call: String, tries: u32 },
    /// Nobody answered the CQ.
    NobodyCame,
    /// The station that we call is in contact with another one. Stopped calling, or not.
    Busy { call: String, with: String, stopped: bool },
    /// The station that we call is not heard any more.
    Gone { call: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// Where a Hound sends.
    hz: Option<f32>,
    /// They came on a CQ of ours.
    from_cq: bool,
    /// The user chose this station, and it did not answer yet.
    calling: bool,
    /// The period in which it was last heard, while we call it.
    last: Option<Ms>,
    /// It is in contact with this one, while we call it.
    busy_with: Option<String>,
}

impl Now {
    /// The station that the user called said something to us. From here on every message counts its own tries.
    fn answered(&mut self) {
        if std::mem::take(&mut self.calling) {
            (self.tries, self.busy_with) = (self.tries.min(1), None);
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Sequence {
    pub me: String,
    /// Four characters, or empty.
    pub grid: String,
    /// Six characters if the user gave them.
    pub whole_grid: String,
    pub mode: Mode,
    pub rules: Rules,
    /// The number that the next contact gets in a contest.
    pub number: u32,
    now: Option<Now>,
    /// Counts the contacts that began, for the screen: a choice from before one of them is an old one.
    pub begun: u64,
    /// The periods of a CQ of ours, when a contact that came from it is complete and over.
    #[serde(skip)]
    came_from: Option<bool>,
    /// Somebody else waits for the end of this contact.
    #[serde(skip)]
    pub waits: bool,
}

impl Sequence {
    pub fn new(me: &str, grid: &str) -> Self {
        Sequence {
            me: me.into(),
            grid: grid.get(..4).unwrap_or("").to_uppercase(),
            whole_grid: grid.to_uppercase(),
            mode: Mode::Ft8,
            rules: Rules::default(),
            number: 1,
            now: None,
            begun: 0,
            came_from: None,
            waits: false,
        }
    }

    /// There are only expeditions like this in FT8.
    pub fn is_hound(&self) -> bool {
        self.rules.activity == Activity::Hound && self.mode == Mode::Ft8
    }

    /// Where the message of now goes, if that is not the place that the user chose.
    pub fn own_hz(&self) -> Option<f32> {
        self.now.as_ref()?.hz
    }

    /// The user wants a Hound to call somewhere else.
    pub fn move_to(&mut self, hz: f32) {
        if let Some(n) = self.now.as_mut().filter(|n| n.step == Step::Answer && hz >= HOUND_FROM_HZ) {
            n.hz = n.hz.map(|_| hz);
        }
    }

    /// How often the message of now goes out without an answer.
    pub fn most_tries(&self) -> u32 {
        match self.step() {
            Some(Step::Cq) => self.rules.cq_tries,
            Some(Step::Answer) if self.is_hound() => HOUND_TRIES,
            _ => self.rules.tries,
        }
    }

    /// What this station says in the contest of now, apart from a locator.
    fn exchange(&self) -> Option<String> {
        let c = self.with();
        let (db, number) = c.map_or((0, self.number), |c| (c.sent, c.number));
        match self.rules.activity {
            Activity::FieldDay => Some(self.rules.field_day.clone()),
            Activity::Roundup if self.rules.state == "DX" => Some(format!("5{}9 {number:04}", strength(db))),
            Activity::Roundup => Some(format!("5{}9 {}", strength(db), self.rules.state)),
            Activity::EuVhf => Some(format!("5{}{number:04} {}", strength(db), self.whole_grid)),
            _ => None,
        }
    }

    pub fn call_cq(&mut self, even: bool) {
        // Nobody could answer a Hound, and the Fox would lose its place.
        if self.is_hound() {
            return;
        }
        self.now = Some(Now { step: Step::Cq, with: None, even, tries: 0, complete: false, due: true, hz: None, from_cq: false, calling: false, last: None, busy_with: None });
    }

    /// Whether a station is called until it answers or the user stops. Not when somebody else waits for the end of it.
    pub fn calls_on(&self, waits: bool) -> bool {
        self.rules.keep_calling && !waits && self.now.as_ref().is_some_and(|n| n.calling && !n.complete)
    }

    /// Whom the station that we call is in contact with.
    pub fn busy_with(&self) -> Option<&str> {
        self.now.as_ref()?.busy_with.as_deref()
    }

    /// The user answers a station that was heard in this period: one that calls CQ, one that calls us, or any other.
    /// False if there is nobody to answer in it.
    pub fn answer(&mut self, h: &Heard, period: Ms) -> bool {
        let there = self.take(h, period);
        let hound = self.is_hound();
        if let Some(n) = self.now.as_mut().filter(|_| there) {
            n.calling = !hound;
        }
        there
    }

    /// The same, for somebody who came on our CQ.
    fn take(&mut self, h: &Heard, period: Ms) -> bool {
        let Some(call) = h.message.from().filter(|c| !same_station(c, &self.me)) else { return false };
        let grid = match &h.message {
            Message::Cq { grid, .. } => grid.clone(),
            Message::To { says: Says::Grid(g), .. } => Some(g.clone()),
            _ => None,
        };
        let number = self.number;
        let contact = Contact {
            call: call.into(),
            grid,
            sent: as_report(h.snr),
            received: None,
            hz: h.hz,
            began: period,
            ended: period,
            exchange: None,
            number,
        };
        let from_cq = h.message.is_for(&self.me) && self.now.as_ref().is_some_and(|n| n.step == Step::Cq || n.from_cq && n.with.as_ref().is_some_and(|c| same_station(&c.call, call)));
        // They send in this period, so we send in the other one.
        self.begin(contact, !self.mode.is_even(period));
        if let Some(n) = &mut self.now {
            n.from_cq = from_cq;
        }
        if h.message.is_for(&self.me) {
            self.go_on(h, period);
        }
        true
    }

    fn begin(&mut self, with: Contact, even: bool) {
        let normal = self.rules.activity == Activity::Normal;
        let step = if self.rules.skip_locator && normal { Step::Report } else { Step::Answer };
        // Every Hound somewhere else, so that they do not all call in the same place.
        let hz = self.is_hound().then(|| HOUND_FROM_HZ + (with.began / 1000 * 733 + self.me.bytes().map(Ms::from).sum::<Ms>() * 37).rem_euclid(1800) as f32);
        // The Fox has the even periods.
        let even = even && !self.is_hound();
        self.now = Some(Now { step, with: Some(with), even, tries: 0, complete: false, due: true, hz, from_cq: false, calling: !self.is_hound(), last: None, busy_with: None });
        self.begun += 1;
    }

    /// Calls a station that was not heard, or not by this program.
    pub fn call(&mut self, call: &str, grid: Option<String>, hz: f32, now: Ms, even: bool) {
        self.begin(Contact { call: call.into(), grid, sent: -10, received: None, hz, began: now, ended: now, exchange: None, number: self.number }, even);
    }

    /// The user chooses what goes out next, in the contact that is going on.
    pub fn choose(&mut self, step: Step) {
        if let Some(n) = &mut self.now
            && (n.with.is_some() || step == Step::Cq)
        {
            (n.step, n.tries, n.due) = (step, 0, true);
            // What comes later is no call any more.
            n.calling &= step <= Step::Report;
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
        (self.now, self.came_from) = (None, None);
    }

    /// A contact is complete, and there is nothing more to say.
    fn over(&mut self) {
        self.came_from = self.now.take().filter(|n| n.from_cq && self.rules.auto).map(|n| n.even);
    }

    /// The periods of the CQ that the contact came from which is over now. Says it once.
    pub fn take_cq(&mut self) -> Option<bool> {
        self.came_from.take()
    }

    /// After the contact of now it is done, also when it came from a CQ.
    pub fn no_more_cq(&mut self) {
        self.came_from = None;
        self.now.iter_mut().for_each(|n| n.from_cq = false);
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
        if self.mode.is_slow() {
            return self.slow_text_at(step);
        }
        let me = &self.me;
        let (them, db) = self.with().map_or(("", 0), |c| (c.call.as_str(), c.sent));
        // A call sign like PJ4/K1ABC takes the room of the locator.
        let grid = if is_standard(me) { self.grid.as_str() } else { "" };
        let wanted = match () {
            _ if !is_standard(me) => "",
            _ if self.rules.wanted.is_empty() && self.rules.activity.cq().is_empty() => "",
            _ if self.rules.wanted.is_empty() => &format!("{} ", self.rules.activity.cq()),
            _ => &format!("{} ", self.rules.wanted),
        };
        // Whoever sends a report in a contest gets one back.
        let contest = self.with().is_none_or(|c| c.received.is_none());
        let locators = self.rules.activity.locators() && contest;
        let exchange = self.exchange().filter(|_| contest);
        // In Europe a locator goes first, because the other message has no call signs that can be read.
        let at_once = exchange.as_ref().filter(|_| self.rules.activity != Activity::EuVhf);
        let text = match step {
            Step::Cq => format!("CQ {wanted}{me} {grid}"),
            Step::Answer if let Some(e) = at_once => format!("{them} {me} {e}"),
            Step::Answer if self.is_hound() => format!("{} {me} {grid}", base(them)),
            Step::Answer => format!("{them} {me} {grid}"),
            Step::Report if let Some(e) = &exchange => format!("{them} {me} {e}"),
            Step::Report => format!("{them} {me} {}", report(db)),
            Step::RReport if let Some(e) = &exchange => format!("{them} {me} R {e}"),
            Step::RReport if self.is_hound() => format!("{} {me} R{}", base(them), report(db)),
            Step::RReport if locators => format!("{them} {me} R {}", self.grid),
            Step::RReport => format!("{them} {me} R{}", report(db)),
            // FT4 has no time for one more round.
            Step::RogerBye if self.rules.rrr && self.mode == Mode::Ft8 => format!("{them} {me} RRR"),
            Step::RogerBye => format!("{them} {me} RR73"),
            Step::Bye => format!("{them} {me} 73"),
        };
        text.trim_end().into()
    }

    /// The same in JT65, JT9 and JT4. Those have room for a long call sign only in a CQ, or at the end.
    fn slow_text_at(&self, step: Step) -> String {
        let (me, long) = (base(&self.me), base(&self.me) != self.me);
        let (them, db) = self.with().map_or(("", 0), |c| (base(&c.call), c.sent));
        let wanted = &self.rules.wanted;
        // Only like CQ DX or CQ 040.
        let fits = wanted.len() == 2 && wanted.bytes().all(|b| b.is_ascii_uppercase()) || wanted.len() == 3 && wanted.bytes().all(|b| b.is_ascii_digit());
        let text = match step {
            Step::Cq if fits && !long => format!("CQ {wanted} {me} {}", self.grid),
            Step::Cq => format!("CQ {} {}", self.me, self.grid),
            Step::Answer => format!("{them} {me} {}", self.grid),
            Step::Report => format!("{them} {me} {}", report(db.min(-1))),
            Step::RReport => format!("{them} {me} R{}", report(db.min(-1))),
            Step::RogerBye => format!("{them} {me} RRR"),
            Step::Bye if long => format!("DE {} 73", self.me),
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
            // Perhaps somebody else is louder there.
            if let (Some(hz), Some(c), Step::RReport, 1..) = (&mut n.hz, &n.with, n.step, n.tries) {
                *hz = if c.hz > 600.0 { c.hz - HOUND_STEP_HZ } else { c.hz + HOUND_STEP_HZ };
            }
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
            if let Some(h) = self.caller(all).cloned() {
                self.take(&h, period);
                self.now.iter_mut().for_each(|n| n.calling = false);
            } else if n.tries >= self.rules.cq_tries {
                self.now = None;
                news.push(News::NobodyCame);
            }
            return news;
        }
        let Some(them) = n.with.as_ref().map(|c| c.call.clone()) else { return news };
        let hound = self.is_hound();
        let theirs = |h: &&Heard| self.is_theirs(h, &them);
        if let Some(h) = all.iter().filter(theirs).find(|h| h.message.is_for(&self.me)) {
            news.extend(self.go_on(h, period));
            return news;
        }
        // In a contest the thanks to us can come together with a message to the next one.
        let thanked = all.iter().filter(theirs).any(|h| h.text.starts_with("TU; "));
        let other = all.iter().filter(theirs).find_map(|h| match &h.message {
            Message::To { to, .. } => Some(to.clone()),
            _ => None,
        });
        let (most, on) = (self.most_tries(), self.calls_on(self.waits));
        self.seen(all, &them, period);
        let n = self.now.as_mut().expect("it was there above");
        if thanked && n.step == Step::RReport && n.tries > 0 && !n.complete {
            n.complete = true;
            let mut c = n.with.take().expect("a report goes to somebody");
            c.ended = period + self.mode.period_ms();
            self.over();
            news.push(News::Complete(c));
            return news;
        }
        if n.complete {
            // They are content, or they are gone. Either way it is over.
            if !n.due {
                self.over();
            }
            return news;
        }
        if on {
            if n.last.is_some_and(|last| period - last >= GONE_MS) {
                self.now = None;
                news.push(News::Gone { call: them });
            } else if let Some(with) = other {
                news.push(News::Busy { call: them, with, stopped: false });
            }
        } else if let Some(with) = other.filter(|_| n.step == Step::Answer && !hound) {
            self.now = None;
            news.push(News::Busy { call: them, with, stopped: true });
        } else if n.tries >= most {
            let tries = n.tries;
            self.now = None;
            news.push(News::GaveUp { call: them, tries });
        }
        news
    }

    /// Keeps when the station that we call was heard, and with whom it is in contact.
    fn seen(&mut self, all: &[Heard], them: &str, period: Ms) {
        let theirs = all.iter().rfind(|h| self.is_theirs(h, them)).map(|h| &h.message);
        let ago = period - 2 * self.mode.period_ms();
        let Some(n) = self.now.as_mut().filter(|n| n.calling) else { return };
        let began = n.with.as_ref().map_or(ago, |c| c.began);
        n.last = match n.last {
            _ if theirs.is_some() => Some(period),
            Some(last) if n.tries > 0 => Some(last),
            // The time begins with our first call.
            _ => Some(began.max(ago)),
        };
        if let Some(m) = theirs {
            n.busy_with = match m {
                Message::To { says: Says::Bye | Says::RogerBye, .. } => None,
                Message::To { to, .. } => Some(to.clone()),
                _ => None,
            };
        }
    }

    /// Something of a period that was looked at already. Only an answer changes anything: that nobody answered, or that
    /// they talk to somebody else, was decided with the others.
    pub fn heard_late(&mut self, all: &[Heard], period: Ms) -> Option<News> {
        let n = self.now.as_ref().filter(|n| n.even != self.mode.is_even(period))?;
        if n.step == Step::Cq {
            let h = self.caller(all)?.clone();
            self.take(&h, period);
            self.now.iter_mut().for_each(|n| n.calling = false);
            return None;
        }
        let them = n.with.as_ref()?.call.clone();
        let Some(h) = all.iter().find(|h| self.is_theirs(h, &them) && h.message.is_for(&self.me)) else {
            if all.iter().any(|h| self.is_theirs(h, &them)) {
                self.seen(all, &them, period);
            }
            return None;
        };
        self.go_on(h, period)
    }

    /// Who gets the answer to our CQ.
    fn caller<'a>(&self, all: &'a [Heard]) -> Option<&'a Heard> {
        // Only a first call: somebody who is still at the end of a contact with us does not start one.
        let calls_us = |h: &&Heard| {
            matches!(&h.message, Message::To { to, says: Says::Grid(_) | Says::Nothing | Says::Report(_) | Says::Exchange { roger: false, .. }, .. } if same_station(to, &self.me))
        };
        let far = |h: &Heard| match &h.message {
            Message::To { says: Says::Grid(g), .. } => place::way(&self.grid, g).map_or(0.0, |(km, _)| km),
            _ => 0.0,
        };
        let better = |a: &&Heard, b: &&Heard| match self.rules.respond {
            Respond::Farthest => far(a).total_cmp(&far(b)).then(a.snr.total_cmp(&b.snr)),
            _ => a.snr.total_cmp(&b.snr),
        };
        all.iter().filter(calls_us).filter(|_| self.rules.auto && self.rules.respond != Respond::Ask).max_by(better)
    }

    fn is_theirs(&self, h: &Heard, them: &str) -> bool {
        // On a busy band the call sign of the Fox can be missing in its message. There is only one that sends such.
        let nameless = || self.is_hound() && h.message.from().is_none() && matches!(h.message, Message::Both { .. });
        h.message.from().is_some_and(|f| same_station(f, them)) || nameless()
    }

    /// They said something to us.
    fn go_on(&mut self, h: &Heard, period: Ms) -> Option<News> {
        let (contest, auto, hound, activity) = (self.rules.activity.locators(), self.rules.auto, self.is_hound(), self.rules.activity);
        let mine = self.exchange().unwrap_or(self.grid.clone());
        let n = self.now.as_mut()?;
        let c = n.with.as_mut()?;
        let from_fox;
        let says = match &h.message {
            Message::To { says, .. } => says,
            // The end of our contact, or its beginning.
            Message::Both { done, .. } if same_station(done, &self.me) => &Says::RogerBye,
            Message::Both { db, .. } => {
                from_fox = Says::Report(*db);
                &from_fox
            }
            _ => return None,
        };
        c.hz = h.hz;
        if !auto && n.tries > 0 {
            // The user chooses what comes next. What they said is kept for the log.
            match says {
                Says::Report(r) | Says::RReport(r) => c.received = Some(*r),
                Says::Grid(g) | Says::RGrid(g) => c.grid = Some(g.clone()),
                Says::Exchange { text, .. } => c.exchange = Some((mine, text.clone())),
                _ => {}
            }
            if !matches!(says, Says::Roger | Says::RogerBye | Says::Bye) {
                n.answered();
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
            Says::Exchange { roger: true, .. } if n.step == Step::RogerBye => Step::RogerBye,
            // Only what belongs to this contest can be answered.
            Says::Exchange { roger, text } if !n.complete && text.split_once(' ').and_then(|(a, b)| contest_of(a, b)) == Some(activity) => {
                if activity == Activity::EuVhf {
                    c.grid = text.split_once(' ').map(|(_, g)| g.into());
                }
                let told = n.tries > 0 && (n.step == Step::Report || n.step == Step::Answer && activity != Activity::EuVhf);
                if *roger && !told {
                    return None;
                }
                c.exchange = Some((mine, text.clone()));
                if *roger { Step::RogerBye } else { Step::RReport }
            }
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
                self.over();
                return None;
            }
            // Something that does not fit. Go on with what we were sending.
            _ => return None,
        };
        n.answered();
        let c = n.with.as_mut()?;
        if next != n.step {
            (n.step, n.tries) = (next, 0);
        }
        // A Hound answers in the place where the Fox called it.
        if hound && next == Step::RReport {
            n.hz = Some(h.hz);
        }
        n.due = next < Step::RogerBye || n.tries < MAX_LAST;
        if next >= Step::RogerBye && !n.complete {
            n.complete = true;
            c.ended = period + self.mode.period_ms();
            let news = News::Complete(c.clone());
            if hound {
                // The Fox needs no goodbye.
                self.now = None;
            }
            return Some(news);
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

    /// Every message of a contact fits in every slow mode, for normal and for long call signs.
    #[test]
    fn slow_modes_carry_every_message() {
        use crate::mode::Wide;
        for (mode, me, them) in [(Mode::Jt65(Wide::B), "PA0BWL", "K1ABC"), (Mode::Jt9(Wide::A), "PA0BWL/P", "PJ4/K1ABC"), (Mode::Jt4(Wide::F), "PJ4/PA0BWL", "W9XYZ/7")] {
            let mut s = Sequence::new(me, "AA00");
            (s.mode, s.rules.wanted) = (mode, "DX".into());
            s.call(them, None, 1000.0, T, true);
            for step in [Step::Cq, Step::Answer, Step::Report, Step::RReport, Step::RogerBye, Step::Bye] {
                let text = s.text_at(step);
                assert!(crate::decoder::tones_of(mode, &text).is_some(), "{text}");
            }
            assert_eq!(s.text_at(Step::RReport), format!("{} PA0BWL R-10", base(them)));
        }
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
        p.s.rules.keep_calling = false;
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
        // Only with "after N times", or when somebody else waits.
        for (keep_calling, waits) in [(false, false), (true, true)] {
            let mut p = Play::new();
            (p.s.rules.keep_calling, p.s.waits) = (keep_calling, waits);
            p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
            p.hear(&[]);
            assert_eq!(p.hear(&["G4ABC K1ABC -08"]), None);
            assert_eq!(p.news, [News::Busy { call: "K1ABC".into(), with: "G4ABC".into(), stopped: true }]);
        }
    }

    #[test]
    fn calls_a_chosen_station_until_it_answers() {
        // Also when it is in contact with somebody else, and with the report at once.
        for skip_locator in [false, true] {
            let mut p = Play::new();
            p.s.rules.skip_locator = skip_locator;
            let call = some(if skip_locator { "K1ABC PA0BWL -12" } else { "K1ABC PA0BWL AA00" });
            p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
            for i in 0..40 {
                assert_eq!(p.hear(&[if i % 4 == 3 { "CQ K1ABC FN42" } else { "G4ABC K1ABC -08" }]), call, "{i}");
                assert_eq!(p.s.busy_with(), (i % 4 != 3).then_some("G4ABC"));
            }
            assert_eq!(p.hear(&["G4ABC K1ABC RR73"]), call);
            assert!(p.s.busy_with().is_none() && p.s.tries() > 40);
            assert!(p.news.iter().all(|n| matches!(n, News::Busy { stopped: false, .. })));
            p.news.clear();
            // Once it answers, the contact goes as always, and the next message counts its own tries.
            let next = p.hear(&["PA0BWL K1ABC -08"]);
            assert_eq!(next, some("K1ABC PA0BWL R-12"));
            assert!(!p.s.calls_on(false));
            let sent = 1 + (0..20).filter(|_| p.hear(&["CQ G4ABC IO91"]).is_some()).count() as u32;
            assert_eq!((sent, &p.news[..]), (MAX_TRIES, &[News::GaveUp { call: "K1ABC".into(), tries: MAX_TRIES }][..]));
        }
        // One that called us gets its answer in the same way. When it calls once more, that is a new beginning.
        let mut p = Play::new();
        p.s.answer(&heard("PA0BWL K1ABC FN42", -12.0), T);
        (0..8).for_each(|_| assert_eq!(p.hear(&["CQ G4ABC IO91"]), some("K1ABC PA0BWL -12")));
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC R-07"]), some("K1ABC PA0BWL RR73"));
    }

    #[test]
    fn stops_calling_a_station_that_is_gone() {
        let mut p = Play::new();
        p.s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        (0..30).for_each(|_| assert!(p.hear(&["CQ K1ABC FN42"]).is_some()));
        // Five minutes are ten rounds.
        (0..9).for_each(|i| assert!(p.hear(&["CQ G4ABC IO91"]).is_some(), "{i}"));
        assert_eq!(p.hear(&[]), None);
        assert_eq!(p.news, [News::Gone { call: "K1ABC".into() }]);
        // One that was typed, or that called long ago, gets the whole five minutes too.
        for typed in [true, false] {
            let mut p = Play::new();
            if typed {
                p.s.call("K1ABC", None, 1000.0, T, false);
            } else {
                p.s.answer(&heard("PA0BWL K1ABC FN42", -12.0), T - 40 * PERIOD_MS);
            }
            let sent = (0..30).filter(|_| p.hear(&[]).is_some()).count();
            assert!((9..=11).contains(&sent), "{sent}");
            assert_eq!(p.news, [News::Gone { call: "K1ABC".into() }]);
        }
        // While sending is off, nothing was called yet.
        let mut s = Sequence::new("PA0BWL", "");
        s.answer(&heard("CQ K1ABC FN42", -12.0), T);
        (0..60).for_each(|i| assert_eq!(s.heard(&[], T + i * 2 * PERIOD_MS), []));
        s.sent();
        assert_eq!(s.heard(&[], T + 120 * PERIOD_MS), []);
        assert_eq!(s.heard(&[], T + 122 * PERIOD_MS), []);
    }

    #[test]
    fn who_came_on_a_cq_gets_a_number_of_tries() {
        let mut p = Play::new();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert!(!p.s.calls_on(false));
        let sent = 1 + (0..20).filter(|_| p.hear(&["CQ K1ABC FN42"]).is_some()).count() as u32;
        assert_eq!(sent, MAX_TRIES);
        assert!(matches!(&p.news[..], [News::GaveUp { .. }]));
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
        let rules = Rules { activity: Activity::NaVhf, ..Rules::default() };
        let (mut a, mut b) = (station("PA0BWL", "AA00", &rules), station("K1ABC", "FN42", &rules));
        a.call_cq(true);
        b.answer(&heard("CQ TEST PA0BWL AA00", 0.0), T);
        let (said, news) = both(&mut a, &mut b);
        assert_eq!(said, ["CQ TEST PA0BWL AA00", "PA0BWL K1ABC FN42", "K1ABC PA0BWL R AA00", "PA0BWL K1ABC RR73", "K1ABC PA0BWL 73"]);
        let given: Vec<_> = news.iter().map(|n| if let News::Complete(c) = n { c.exchange.clone().unwrap() } else { panic!() }).collect();
        assert_eq!(given, [("FN42".into(), "AA00".into()), ("AA00".into(), "FN42".into())]);
    }

    /// What two stations say in a contest, and what the first and the second one log.
    fn contest(a: Rules, b: Rules) -> (Vec<String>, Vec<(String, String)>) {
        let (mut a, mut b) = (station("PA0BWL", "AA00bb", &a), station("K1ABC", "FN42aa", &b));
        (a.number, b.number) = (3, 47);
        a.call_cq(true);
        b.answer(&heard(&a.text().unwrap(), -9.0), T);
        let (said, news) = both(&mut a, &mut b);
        (said, news.into_iter().map(|n| if let News::Complete(c) = n { c.exchange.unwrap() } else { panic!("{n:?}") }).collect())
    }

    #[test]
    fn the_other_contests() {
        let rules = |activity, field_day: &str, state: &str| Rules { activity, field_day: field_day.into(), state: state.into(), ..Rules::default() };
        let (said, logged) = contest(rules(Activity::FieldDay, "1D DX", ""), rules(Activity::FieldDay, "2B EMA", ""));
        assert_eq!(said, ["CQ FD PA0BWL AA00", "PA0BWL K1ABC 2B EMA", "K1ABC PA0BWL R 1D DX", "PA0BWL K1ABC RR73", "K1ABC PA0BWL 73"]);
        assert_eq!(logged, [("2B EMA".into(), "1D DX".into()), ("1D DX".into(), "2B EMA".into())]);

        let (said, logged) = contest(rules(Activity::Roundup, "", "DX"), rules(Activity::Roundup, "", "MA"));
        assert_eq!(said, ["CQ RU PA0BWL AA00", "PA0BWL K1ABC 549 MA", "K1ABC PA0BWL R 549 0003", "PA0BWL K1ABC RR73", "K1ABC PA0BWL 73"]);
        assert_eq!(logged[1], ("549 0003".into(), "549 MA".into()));

        let (said, logged) = contest(rules(Activity::EuVhf, "", ""), rules(Activity::EuVhf, "", ""));
        assert_eq!(said[..3], ["CQ TEST PA0BWL AA00", "PA0BWL K1ABC FN42", "K1ABC PA0BWL 540003 AA00BB"]);
        assert_eq!(said[3..], ["PA0BWL K1ABC R 540047 FN42AA", "K1ABC PA0BWL RR73", "PA0BWL K1ABC 73"]);
        assert_eq!(logged[0], ("540003 AA00BB".into(), "540047 FN42AA".into()));
    }

    #[test]
    fn somebody_who_is_not_in_the_contest() {
        let rules = Rules { activity: Activity::FieldDay, ..Rules::default() };
        // They call as usual, and get what is said in the contest, and then a report if they give one.
        let mut p = Play::new();
        p.s.rules = rules.clone();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL 1D DX"));
        assert_eq!(p.hear(&["PA0BWL K1ABC -07"]), some("K1ABC PA0BWL R-12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC RR73"]), some("K1ABC PA0BWL 73"));
        assert!(matches!(&p.news[..], [News::Complete(c)] if c.exchange.is_none() && c.received == Some(-7)));
        // What belongs to another contest changes nothing.
        let mut p = Play::new();
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC FN42"]), some("K1ABC PA0BWL -12"));
        assert_eq!(p.hear(&["PA0BWL K1ABC R 2B EMA"]), some("K1ABC PA0BWL -12"));
        // Thanks to us, in a message to the next one.
        let mut p = Play::new();
        p.s.rules = Rules { activity: Activity::Roundup, ..Rules::default() };
        p.s.call_cq(false);
        assert_eq!(p.hear(&["PA0BWL K1ABC 579 MA"]), some("K1ABC PA0BWL R 549 0001"));
        assert_eq!(p.hear(&["TU; W9XYZ K1ABC R 579 MA"]), None);
        assert!(matches!(&p.news[..], [News::Complete(c)] if c.exchange.is_some()) && p.s.step().is_none());
    }

    #[test]
    fn calling_an_expedition() {
        let mut p = Play::new();
        p.s.rules = Rules { activity: Activity::Hound, tries: 3, ..Rules::default() };
        p.s.call_cq(false);
        assert_eq!(p.s.step(), None, "a Hound does not call CQ");
        assert!(p.s.answer(&heard("CQ KH1/KH7Z", -9.0), T));
        let hz = p.s.own_hz().unwrap();
        assert!((HOUND_FROM_HZ..2900.0).contains(&hz));
        assert_eq!(p.hear(&[]), some("KH7Z PA0BWL AA00"));
        // It answers others. That is no reason to stop.
        assert_eq!(p.hear(&["K1ABC RR73; W9XYZ <KH1/KH7Z> -08"]), some("KH7Z PA0BWL AA00"));
        assert_eq!(p.hear(&["G4ABC KH7Z -11"]), some("KH7Z PA0BWL AA00"));
        assert_eq!(p.s.own_hz(), Some(hz));
        let mut h = heard("W9XYZ RR73; PA0BWL <KH1/KH7Z> -14", -10.0);
        h.hz = 480.0;
        p.s.heard(&[h.clone()], p.period);
        assert_eq!((p.s.text(), p.s.own_hz()), (some("KH7Z PA0BWL R-09"), Some(480.0)));
        p.s.sent();
        assert_eq!(p.s.own_hz(), Some(780.0), "the next time it is somewhere else");
        h.hz = 720.0;
        h.message = Message::read("W9XYZ RR73; PA0BWL <...> -14");
        p.s.heard(&[h], p.period);
        assert_eq!(p.s.own_hz(), Some(720.0));
        p.s.sent();
        assert_eq!(p.s.own_hz(), Some(420.0));
        let news = p.s.heard(&[heard("PA0BWL RR73; K1ABC <KH1/KH7Z> -08", -9.0)], p.period);
        assert!(matches!(&news[..], [News::Complete(c)] if c.received == Some(-14) && c.sent == -9 && c.call == "KH1/KH7Z"));
        assert_eq!(p.s.step(), None);

        // It only calls in the periods that are not for the Fox, and not for ever.
        let mut p = Play::new();
        p.s.rules.activity = Activity::Hound;
        p.s.call("KH7Z", None, 0.0, T, true);
        assert_eq!((0..20).filter(|_| p.hear(&["CQ KH7Z BL01"]).is_some()).count() as u32, HOUND_TRIES);
        assert!(matches!(&p.news[..], [News::GaveUp { .. }]));
        // In FT4 it is a station as every other.
        p.s.mode = Mode::Ft4;
        assert!(!p.s.is_hound());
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
