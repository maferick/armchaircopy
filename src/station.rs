//! What is going on: everything that was heard, the contact in progress, the switch for sending and the
//! log. The time is always passed in, so that tests can play whole contacts in a moment.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use crate::clock::{ClockCheck, Verdict};
use crate::config::Config;
use crate::contact::{Heard, News, Sequence, Step};
use crate::country::Countries;
use crate::decoder::tones_of;
use crate::contest::{self, Activity, Score};
use crate::for_you::{self, ForYou};
use crate::fox::{self, APART_HZ, Fox, Plan};
use crate::history::{Attempt, History, Said};
use crate::log::{Entry, Log};
use crate::message::{Message, Says, base, is_grid, is_whole_call, report, same_station, text_is_for};
use crate::mode::Mode;
use serde::{Deserialize, Serialize};
use crate::sending::{Output, Switch, What, send};
use crate::time::Ms;
use crate::waterfall::Waterfall;
use crate::worked::{Kind, Worked};

/// How long what was heard is kept.
const KEEP_MS: Ms = 2 * 3_600_000;
/// How long to wait for the messages of the period before. The answer depends on them.
const WAIT_MS: Ms = 1000;
/// A tone for tuning stops by itself after this. The guard of the radio would not allow much more.
pub const TUNE_S: f64 = 12.0;
/// Whoever calls again within this time was announced already.
const CALLS_AGAIN_MS: Ms = 10 * 60_000;
/// From the click to the tone.
const SOON_MS: Ms = 300;

/// One period on the screen.
#[derive(Clone)]
pub struct Period {
    pub at: Ms,
    pub mode: Mode,
    pub heard: Vec<Heard>,
    /// What this station sent in it.
    pub sent: Vec<String>,
}

/// What goes out at this moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnAir {
    pub what: String,
    pub since: Ms,
    pub until: Ms,
    pub tuning: bool,
}

/// What came of the second look at a period.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Second {
    pub at: Ms,
    pub new: usize,
    pub took: Duration,
    /// It came to the end. Otherwise it took too long, or the next period began.
    pub whole: bool,
    pub out_of_time: bool,
}

/// Another PC that steers this one now.
#[derive(Clone, Debug, PartialEq)]
pub struct Steered {
    pub name: String,
    /// Every time that it begins to steer has a number of its own.
    pub turn: u64,
    /// When it was surely still there.
    pub heard: Ms,
    /// How long it may be silent.
    pub limit_ms: Ms,
}

/// Why it does not steer any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LetGo {
    /// It stopped itself.
    Left,
    /// Somebody at this PC wanted it.
    Here,
    /// Nothing was heard of it for too long.
    Silent,
}

/// What a remote began here. It stops when the remote leaves.
#[derive(Clone, Debug, Default)]
struct Theirs {
    /// The CQ or the contact.
    contact: bool,
    /// Who comes after the contact of now.
    next: bool,
    /// The text that goes out once.
    text: bool,
    /// WSPR in the next period.
    beacon: bool,
    /// What goes out at this moment.
    on_air: bool,
    /// Whom it put in the line of the expedition.
    line: Vec<String>,
}

/// Something that others want to know: programs on the network, the text file, and the reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Heard { period: Ms, mode: Mode, heard: Vec<Heard>, recording: bool },
    Sent { at: Ms, mode: Mode, hz: f32, text: String },
    /// A station that says it is the real expedition, with the code for this moment.
    Proof { at: Ms, call: String, code: String },
    Logged(Box<Entry>),
    /// Somebody calls this station, for the first time in a while.
    Calls(String),
    Erased,
}

pub struct Station {
    /// The settings that it works with.
    pub set: Config,
    pub periods: VecDeque<Period>,
    /// Every message to this station and from it. These stay when the periods go.
    pub for_you: ForYou,
    pub waterfall: Waterfall,
    /// Loudest sample of about the last second, in dB below the most there can be.
    pub level_db: Option<f32>,
    /// Why there is no sound.
    pub trouble: Option<String>,
    /// The sound is an old recording, so nothing in it can be answered.
    pub recording: bool,
    pub clock: ClockCheck,
    pub sequence: Sequence,
    /// Takes the place of the sequence for an expedition that answers several stations at once.
    pub fox: Fox,
    /// What the expedition of now can prove, and when that was asked. None: nobody could say.
    pub proof: Option<(Ms, String, Option<bool>)>,
    /// What the station got for that, only while the program runs.
    proof_key: Option<String>,
    /// The user wants to answer this one as soon as the contact of now is done.
    pub next: Option<for_you::Said>,
    /// A text of the user, that goes out once instead of the next message.
    pub free: Option<String>,
    pub switch: Switch,
    /// The program ends now, for a newer version. Nothing can be sent any more.
    pub leaving: bool,
    /// False while another program asks for something: that does not count as somebody being there.
    pub by_hand: bool,
    /// True while a remote asks for something.
    pub by_remote: bool,
    theirs: Theirs,
    pub output: Box<dyn Output>,
    pub log: Log,
    /// Who was called and answered, with what came of it, and the one of now.
    pub history: History,
    trying: Option<Attempt>,
    /// A contact that waits until the user looked at it.
    pub to_log: Option<Entry>,
    pub countries: Arc<Countries>,
    pub worked: Worked,
    /// Who uses the Logbook of the World, and since when they were not seen there.
    pub lotw: HashMap<String, Ms>,
    /// Colours that another program gave to call signs: behind the text, and of the text.
    pub painted: HashMap<String, [Option<[u8; 3]>; 2]>,
    /// What happened last, for the line at the bottom.
    pub note: Option<(Ms, String)>,
    pub events: Vec<Event>,
    pub steered: Option<Steered>,
    /// The last one that steered, by its number, and why that is over.
    pub let_go: Option<(u64, LetGo)>,
    /// Counts the stops at this PC itself. What a remote wanted before one of them does not count any more.
    pub stops: u64,
    /// The remote that turned sending on.
    pub sending_by: Option<String>,
    decoded: Option<Ms>,
    looked: Option<Ms>,
    /// The last period that late messages can still say something about.
    open: Option<Ms>,
    /// Nothing starts late in this period, because what it answers came late itself.
    hold: Option<Ms>,
    /// When each station last said something to this one.
    said_here: HashMap<String, Ms>,
    /// The last second look, if there are any.
    pub second: Option<Second>,
    pub on_air: Option<OnAir>,
    /// The last period of ours, and when the call sign last went out in Morse.
    pub(crate) last_sent: Option<Ms>,
    /// Where it went.
    pub(crate) sent_hz: Option<f32>,
    morse_at: Option<Ms>,
    morse_due: bool,
    /// Before the next message.
    morse_first: bool,
    /// Sending goes off then.
    off_at: Option<Ms>,
    /// The user has enough after this contact, or after the next one while a CQ goes out. For one time.
    pub last_one: bool,
    /// The user wants WSPR to send in the next period.
    pub beacon_next: bool,
}

impl Station {
    pub fn new(c: &Config, log: Log, output: Box<dyn Output>) -> Station {
        let countries = Arc::new(Countries::ours());
        let mut s = Station {
            set: c.clone(),
            periods: VecDeque::new(),
            for_you: ForYou::default(),
            waterfall: Waterfall::default(),
            level_db: None,
            trouble: None,
            recording: false,
            clock: ClockCheck::default(),
            sequence: Sequence::new(&c.call, c.here()),
            fox: Fox::default(),
            proof: None,
            proof_key: None,
            next: None,
            free: None,
            switch: Switch::default(),
            leaving: false,
            by_hand: true,
            by_remote: false,
            theirs: Theirs::default(),
            output,
            worked: Worked::new(&log.entries, &countries, c.counting),
            countries,
            log,
            history: History::default(),
            trying: None,
            to_log: None,
            lotw: HashMap::new(),
            painted: HashMap::new(),
            note: None,
            events: vec![],
            steered: None,
            let_go: None,
            stops: 0,
            sending_by: None,
            decoded: None,
            looked: None,
            open: None,
            hold: None,
            said_here: HashMap::new(),
            second: None,
            on_air: None,
            last_sent: None,
            sent_hz: None,
            morse_at: None,
            morse_due: false,
            morse_first: false,
            off_at: None,
            last_one: false,
            beacon_next: false,
        };
        s.follow(c);
        s
    }

    /// The settings changed. Another call sign or locator ends the contact, because it was made with the old one.
    pub fn follow(&mut self, c: &Config) {
        let old = std::mem::replace(&mut self.set, c.clone());
        if (&old.call, old.here().get(..4)) != (&c.call, c.here().get(..4)) {
            self.sequence = Sequence::new(&c.call, c.here());
            self.next = None;
            self.set_sending(false, 0);
        }
        // Another band or mode is another contact, and the log must not say the wrong one.
        if (&old.band, old.mode, old.rules.activity) != (&c.band, c.mode, c.rules.activity) {
            self.open = None;
            let next = self.beacon_next && c.mode == Mode::Wspr;
            let theirs = self.theirs.beacon;
            self.halt();
            (self.beacon_next, self.theirs.beacon) = (next, theirs);
            self.for_you.moved();
        }
        if old.rules.activity != c.rules.activity {
            self.proof = None;
        }
        if !c.deeper || old.mode != c.mode {
            self.second = None;
        }
        if old.mode != c.mode {
            (self.decoded, self.looked) = (None, None);
        }
        if old.counting != c.counting {
            self.compare_again();
        }
        self.sequence.mode = c.mode;
        self.waterfall.flatten = c.fall.flatten;
        self.sequence.rules = c.rules.clone();
        if c.mode.is_slow() {
            self.sequence.rules.activity = Activity::Normal;
        }
        self.sequence.whole_grid = c.here().to_uppercase();
        if old.send_hz != c.send_hz {
            self.sequence.move_to(c.send_hz);
        }
        self.fox.me = c.call.clone();
        self.fox.grid = four(c.here()).unwrap_or_default();
        self.fox.rules = c.fox.clone();
        if old.proof_key != c.proof_key || self.proof_key.is_none() {
            self.proof_key = crate::secret::unprotect(&c.proof_key).ok().and_then(|k| String::from_utf8(k).ok());
        }
        self.count();
        self.switch.alone_ms = if self.alone_min() == 0 { Ms::MAX } else { self.alone_min() as Ms * 60_000 };
    }

    /// Sending goes off when nobody used the program for so many minutes. In WSPR little happens in ten.
    fn alone_min(&self) -> u32 {
        if self.set.mode == Mode::Wspr { self.set.beacon.alone_min } else { self.set.alone_min }
    }

    /// There are only expeditions like this in FT8.
    pub fn is_fox(&self) -> bool {
        self.set.rules.activity == Activity::Fox && self.set.mode == Mode::Ft8
    }

    /// Where everybody else is. An expedition may not take that place.
    pub fn on_usual_place(&self) -> bool {
        crate::places::usual().iter().any(|p| p.mode == self.set.mode && p.hz == self.set.dial)
    }

    /// Puts the first ones of the list in the line.
    pub fn fox_pick(&mut self, n: usize, now: Ms) {
        self.now_please(now);
        self.in_line(|f| f.pick_some(n));
    }

    /// Puts this caller in the line.
    pub fn fox_take(&mut self, call: &str, first: bool, now: Ms) {
        self.touched(now);
        self.in_line(|f| f.pick(call, first));
    }

    /// Remembers whom a remote put in the line.
    fn in_line(&mut self, pick: impl FnOnce(&mut Fox)) {
        let was: Vec<String> = self.fox.line.iter().map(|h| h.call.clone()).collect();
        pick(&mut self.fox);
        let new = self.fox.line.iter().map(|h| h.call.clone()).filter(|c| !was.contains(c));
        for call in new {
            self.theirs.line.retain(|c| *c != call);
            if self.by_remote {
                self.theirs.line.push(call);
            }
        }
    }

    /// WSPR sends in the next period.
    pub fn send_beacon(&mut self) {
        (self.beacon_next, self.theirs.beacon) = (true, self.by_remote);
    }

    /// The contacts of the contest of now.
    pub fn in_contest(&self) -> Vec<&Entry> {
        let name = self.set.rules.activity.name();
        self.log.entries.iter().filter(|e| e.activity == name && e.began >= self.set.contest_since).collect()
    }

    pub fn score(&self, now: Ms) -> Score {
        contest::score(self.set.rules.activity, &self.in_contest(), self.set.here(), &self.countries, now)
    }

    /// The number for the next contact in a contest.
    fn count(&mut self) {
        self.sequence.number = self.number(0, self.to_log.as_ref());
    }

    fn number(&self, more: usize, waits: Option<&Entry>) -> u32 {
        let waits = waits.filter(|e| !e.activity.is_empty()).iter().count();
        let n = if self.set.rules.activity.is_contest() { self.in_contest().len() + more + waits } else { 0 };
        (n as i64 + 1).saturating_add(self.set.numbers_more).clamp(1, 7999) as u32
    }

    /// Whether the next contact gets another number when this goes in the log. None: what waits for the log stays out of it.
    pub fn changes_the_number(&self, e: Option<&Entry>) -> bool {
        let counts = e.is_some_and(|e| e.activity == self.set.rules.activity.name() && e.began >= self.set.contest_since);
        self.number(counts.into(), None) != self.number(0, self.to_log.as_ref())
    }

    /// The name of the contest of now for others.
    pub fn contest_id(&self) -> String {
        let name = self.set.paper.contest.trim();
        if name.is_empty() { self.set.rules.activity.usual_id().into() } else { name.into() }
    }

    /// Where the next message goes.
    pub fn send_hz(&self) -> f32 {
        if self.is_fox() {
            let room = (self.set.fox.at_once - 1) as f32 * APART_HZ;
            return self.set.send_hz.clamp(fox::LOWEST_HZ, fox::HIGHEST_HZ - room);
        }
        let hz = self.sequence.own_hz().unwrap_or(self.set.send_hz);
        if self.set.mode.is_slow() { self.set.in_range(hz) } else { hz }
    }

    /// The log or the list of countries is another one now.
    pub fn compare_again(&mut self) {
        self.count();
        self.worked = Worked::new(&self.log.entries, &self.countries, self.set.counting);
        for i in 0..self.periods.len() {
            let mut heard = std::mem::take(&mut self.periods[i].heard);
            heard.iter_mut().for_each(|h| self.look_up(h));
            self.periods[i].heard = heard;
        }
    }

    /// Finds out what is new about a message.
    fn look_up(&self, h: &mut Heard) {
        let from = h.message.from();
        h.country = from.and_then(|c| self.countries.of(c, self.set.counting.extra_countries)).cloned();
        h.kinds.clear();
        if let Message::Beacon { .. } = h.message {
            return;
        }
        let for_me = text_is_for(&h.text, &self.set.call);
        if for_me {
            h.kinds.push(Kind::CallsYou);
        }
        let cq = matches!(h.message, Message::Cq { .. });
        let bye = matches!(h.message, Message::To { says: Says::Bye | Says::RogerBye, .. });
        if let Some(from) = from.filter(|_| cq || for_me || bye && self.set.counting.also_73) {
            let grid = match &h.message {
                Message::Cq { grid: Some(g), .. } | Message::To { says: Says::Grid(g) | Says::RGrid(g), .. } => Some(g.as_str()),
                _ => None,
            };
            h.kinds.extend(self.worked.new_in(from, grid, &self.set.band, self.set.mode, &self.countries));
            let since = crate::time::now() - self.set.lotw_days as Ms * 86_400_000;
            if self.lotw.get(from).is_some_and(|last| *last >= since) {
                h.kinds.push(Kind::Lotw);
            }
        }
        if cq {
            h.kinds.push(Kind::Cq);
        }
    }

    pub fn say(&mut self, now: Ms, text: impl Into<String>) {
        self.note = Some((now, text.into()));
    }

    /// The period in the list, made if it is not there. Newest last.
    fn period(&mut self, at: Ms) -> &mut Period {
        let mode = self.set.mode;
        let i = match self.periods.iter().rposition(|p| p.at <= at) {
            Some(i) if self.periods[i].at == at => i,
            before => {
                let i = before.map_or(0, |i| i + 1);
                self.periods.insert(i, Period { at, mode, heard: vec![], sent: vec![] });
                i
            }
        };
        &mut self.periods[i]
    }

    /// The decoder is ready with a period.
    pub fn heard(&mut self, at: Ms, mut heard: Vec<Heard>, now: Ms) {
        self.leave_out(&mut heard);
        heard.iter_mut().for_each(|h| self.look_up(h));
        self.for_the_user(at, &heard);
        if !self.recording {
            (self.decoded, self.open) = (Some(at), Some(at));
            self.who_calls(&heard, at);
            self.they_said(&heard, at);
            // By the moon a signal takes 2.7 seconds. Then it says nothing about the clock.
            if !matches!(self.set.mode, Mode::Jt65(_) | Mode::Jt4(_)) {
                self.clock.heard(at, heard.iter().map(|h| (&h.message, h.dt)));
            }
            if self.is_fox() {
                self.fox_hears(&heard, at);
            } else {
                self.sequence.waits = self.next.is_some();
                for news in self.sequence.heard(&heard, at) {
                    self.on_news(news, now);
                }
                self.cq_goes_on();
            }
            if self.sequence.is_hound() && self.set.proof_ask {
                for (call, code) in heard.iter().filter_map(|h| fox::proof_in(&h.text)) {
                    self.events.push(Event::Proof { at, call: call.into(), code: code.into() });
                }
            }
        }
        // Somebody is in a contest that is not on here.
        let activity = self.set.rules.activity;
        let contest = heard.iter().filter(|h| !self.recording && h.message.is_for(&self.set.call)).find_map(|h| match &h.message {
            Message::To { from, says: Says::Exchange { text, .. }, .. } => contest::contest_of(text.split_once(' ')?.0, text.split_once(' ')?.1).filter(|c| *c != activity).map(|c| (from.clone(), c)),
            _ => None,
        });
        if let Some((call, c)) = contest {
            self.say(now, format!("{call} is in the contest {}. To answer that, choose it under Contest or expedition in the menu.", c.name()));
        }
        self.events.push(Event::Heard { period: at, mode: self.set.mode, heard: heard.clone(), recording: self.recording });
        self.period(at).heard = heard;
        while self.periods.front().is_some_and(|p| p.at < at - KEEP_MS) {
            self.periods.pop_front();
        }
    }

    /// Tells it when somebody calls this station. Not when that is the station of the contact of now, when they only say
    /// goodbye, or when they called a moment ago. An expedition is called all the time.
    fn who_calls(&mut self, heard: &[Heard], at: Ms) {
        let mut first = None;
        for h in heard.iter().filter(|h| h.message.is_for(&self.set.call)) {
            let Some(from) = h.message.from().filter(|f| !same_station(f, &self.set.call)) else { continue };
            let before = self.said_here.insert(base(from).into(), at);
            let over = matches!(h.message, Message::To { says: Says::Bye | Says::RogerBye | Says::Roger, .. });
            let busy = self.sequence.with().is_some_and(|w| same_station(&w.call, from));
            let known = !self.set.bell.known && self.log.has(from, &self.set.band);
            if !over && !busy && !known && before.is_none_or(|b| at - b > CALLS_AGAIN_MS) {
                first.get_or_insert(from.to_string());
            }
        }
        self.said_here.retain(|_, t| at - *t <= CALLS_AGAIN_MS);
        if let Some(call) = first.filter(|_| !self.is_fox()) {
            self.events.push(Event::Calls(call));
        }
    }

    /// An expedition has the list of its callers for this, and in WSPR nobody calls. A recording is of another time.
    fn keeps_for_you(&self) -> bool {
        !self.recording && !self.is_fox() && self.set.mode.has_contacts()
    }

    fn for_the_user(&mut self, at: Ms, heard: &[Heard]) {
        if self.keeps_for_you() {
            self.for_you.heard(at, heard);
        }
    }

    /// A Hound only wants to see the Fox, below the others.
    fn leave_out(&self, heard: &mut Vec<Heard>) {
        if self.sequence.is_hound() && !self.set.hear_hounds && !self.recording {
            heard.retain(|h| h.hz < crate::contact::HOUND_FROM_HZ);
        }
    }

    /// The same period was decoded once more. Only the list changes: the answer went out already. Gives how
    /// many messages are new.
    pub fn heard_again(&mut self, at: Ms, mut heard: Vec<Heard>) -> usize {
        self.leave_out(&mut heard);
        let known: Vec<String> = self.period(at).heard.iter().map(|h| h.text.clone()).collect();
        let mut new: Vec<Heard> = heard.into_iter().filter(|h| !known.contains(&h.text)).collect();
        new.iter_mut().for_each(|h| self.look_up(h));
        self.for_the_user(at, &new);
        self.events.push(Event::Heard { period: at, mode: self.set.mode, heard: new.clone(), recording: self.recording });
        let n = new.len();
        let all = &mut self.period(at).heard;
        all.extend(new);
        all.sort_by(|a, b| a.late.cmp(&b.late).then(a.hz.total_cmp(&b.hz)));
        n
    }

    /// The second look is ready with a period that was shown already. What it found joins the list with a mark, and can be
    /// answered, but never by starting late. Gives how many messages are new.
    pub fn heard_late(&mut self, at: Ms, mut heard: Vec<Heard>, now: Ms) -> usize {
        self.leave_out(&mut heard);
        let known: Vec<String> = self.period(at).heard.iter().map(|h| h.text.clone()).collect();
        heard.retain(|h| !known.contains(&h.text));
        for h in &mut heard {
            h.late = true;
            self.look_up(h);
        }
        if heard.is_empty() {
            return 0;
        }
        self.for_the_user(at, &heard);
        if !self.recording && self.open == Some(at) {
            self.who_calls(&heard, at);
            self.they_said(&heard, at);
            let period = self.set.mode.period_of(now);
            let too_late = now > period + self.set.mode.starts_ms();
            if too_late {
                // What was due already does not wait for this.
                self.tick(now);
                if heard.iter().any(|h| h.message.is_for(&self.set.call)) {
                    self.hold = Some(period);
                }
            }
            if self.is_fox() {
                self.fox_hears(&heard, at);
            } else {
                if let Some(news) = self.sequence.heard_late(&heard, at) {
                    self.on_news(news, now);
                }
                self.cq_goes_on();
            }
        }
        self.events.push(Event::Heard { period: at, mode: self.set.mode, heard: heard.clone(), recording: self.recording });
        let n = heard.len();
        // Below the others, so that the lines above keep their order while somebody reads them.
        self.period(at).heard.extend(heard);
        n
    }

    fn fox_hears(&mut self, heard: &[Heard], at: Ms) {
        let (log, band) = (&self.log.entries, &self.set.band);
        let known = |c: &str| log.iter().any(|e| e.activity == Activity::Fox.name() && e.band == *band && base(&e.call) == base(c));
        self.fox.heard(heard, at, &self.countries, known);
    }

    /// Clears the list of messages.
    pub fn erase(&mut self) {
        self.periods.clear();
        self.events.push(Event::Erased);
    }

    /// Whether a station is called until it answers or the user stops.
    pub fn calls_on(&self) -> bool {
        self.sequence.calls_on(self.next.is_some())
    }

    /// Whether what is kept about an attempt is about the contact of now.
    fn is_trying(&self) -> bool {
        self.trying.as_ref().is_some_and(|t| self.sequence.with().is_some_and(|c| c.call == t.call && c.began == t.began))
    }

    /// Keeps what they said to this station in the contact of now.
    fn they_said(&mut self, heard: &[Heard], at: Ms) {
        let Some(t) = &mut self.trying else { return };
        for h in heard.iter().filter(|h| h.message.is_for(&self.set.call) && h.message.from().is_some_and(|f| same_station(f, &t.call))) {
            t.answered = true;
            t.messages.push(Said { at, ours: false, text: h.text.clone() });
        }
    }

    /// Keeps what goes out in the contact of now. What nobody can hear is no attempt.
    fn we_said(&mut self, text: &str, period: Ms) {
        if !self.output.on_air() || self.sequence.with().is_none() {
            return;
        }
        if !self.is_trying() {
            self.end_attempt(period);
        }
        let Some(c) = self.sequence.with() else { return };
        let t = self.trying.get_or_insert_with(|| {
            let mut t = Attempt::new(&c.call, &self.set.band, self.set.mode.name(), c.began);
            // The message that it answers.
            let first = self.periods.iter().filter(|p| p.at == c.began).flat_map(|p| &p.heard).filter(|h| h.message.from().is_some_and(|f| same_station(f, &c.call)));
            t.messages = first.clone().map(|h| Said { at: c.began, ours: false, text: h.text.clone() }).collect();
            t.answered = first.clone().any(|h| h.message.is_for(&self.set.call));
            t
        });
        (t.grid, t.sent, t.received) = (c.grid.clone(), c.sent, c.received);
        if let Some(with) = self.sequence.busy_with() {
            t.busy_with = Some(with.into());
        }
        (t.ended, t.times) = (period + self.set.mode.period_ms(), t.times + 1);
        t.messages.push(Said { at: period, ours: true, text: text.into() });
    }

    /// The contact of now is over, in whatever way. What came of it goes in the list.
    pub fn end_attempt(&mut self, now: Ms) {
        let Some(t) = self.trying.take() else { return };
        if let Err(e) = self.history.add(t) {
            self.say(now, format!("{e:#}."));
        }
    }

    fn on_news(&mut self, news: News, now: Ms) {
        if let Some(t) = &mut self.trying {
            match &news {
                News::Complete(c) if c.call == t.call => (t.complete, t.grid, t.sent, t.received) = (true, c.grid.clone(), c.sent, c.received),
                News::Busy { call, with, .. } if *call == t.call => t.busy_with = Some(with.clone()),
                _ => {}
            }
        }
        let text = match news {
            News::Complete(c) => {
                let entry = self.fill_in(Entry::of(&c, &self.set.band, self.set.mode, self.set.dial + self.sent_hz.unwrap_or(self.set.send_hz) as u64));
                if self.set.logging.ask {
                    self.to_log = Some(entry);
                    self.count();
                    format!("Contact with {} is complete. Look at it, and put it in the log.", c.call)
                } else {
                    match self.put_in_log(entry) {
                        Ok(()) => format!("Contact with {} is complete and in the log.", c.call),
                        Err(e) => format!("Contact with {} is complete, but {e:#}.", c.call),
                    }
                }
            }
            News::GaveUp { call, tries } => format!("{call} did not answer. Stopped after {tries} times."),
            News::NobodyCame => "Nobody answered the CQ. Stopped calling.".into(),
            // The panel with the contact says it.
            News::Busy { stopped: false, .. } => return,
            News::Gone { call } => format!("{call} is not heard any more. Stopped calling."),
            News::Busy { call, with, .. } => format!("{call} is in contact with {with}. Stopped calling; try again when they are ready."),
        };
        self.say(now, text);
    }

    /// What the settings say about every contact.
    fn fill_in(&self, mut e: Entry) -> Entry {
        let l = &self.set.logging;
        (e.power, e.comment, e.propagation) = (l.power.clone(), l.comment.clone(), l.propagation.clone());
        e.operator = self.set.operator.clone();
        if l.reports_in_comment {
            let reports = format!("{}  Sent: {}  Received: {}", self.set.mode.name(), e.sent, e.received);
            e.comment = if e.comment.is_empty() { reports } else { format!("{}  {reports}", e.comment) };
        }
        if l.as_rtty {
            e.mode = "RTTY".into();
        }
        if self.set.rules.activity.is_contest() && !e.exchange_received.is_empty() {
            (e.contest, e.activity) = (self.contest_id(), self.set.rules.activity.name().into());
        }
        e
    }

    pub fn put_in_log(&mut self, e: Entry) -> anyhow::Result<()> {
        self.to_log = None;
        let kept = self.log.add(e.clone(), &self.set.call, self.set.here());
        self.count();
        kept?;
        self.worked.add(&e, &self.countries);
        match &mut self.trying {
            Some(t) if t.is_near(&e) => t.logged = true,
            // The log is what counts, and that has it.
            _ => _ = self.history.went_in_log(&e),
        }
        self.events.push(Event::Logged(Box::new(e)));
        Ok(())
    }

    /// Puts the contact of now in the log, though it is not complete.
    pub fn log_now(&mut self, now: Ms) {
        if let Some(c) = self.sequence.complete_now(now) {
            self.to_log = Some(self.fill_in(Entry::of(&c, &self.set.band, self.set.mode, self.set.dial + self.sent_hz.unwrap_or(self.set.send_hz) as u64)));
        }
    }

    /// Call this often. Sends what is due, once in every period.
    pub fn tick(&mut self, now: Ms) {
        // First of all: who steers from somewhere else has to be there. A clock that was set back counts as well.
        if let Some(r) = self.steered.take_if(|r| !(-1000..r.limit_ms).contains(&(now - r.heard))) {
            let what = if self.switch.is_on() { "Sending went off" } else { "The remote control ended" };
            self.let_go = Some((r.turn, LetGo::Silent));
            self.stop_theirs();
            self.set_sending(false, now);
            self.say(now, format!("{what}: {} was silent for {} seconds.", r.name, r.limit_ms / 1000));
        }
        if !self.is_trying() {
            self.end_attempt(now);
        }
        // The contact ended in another way than with a last message of ours: they gave up, or it was stopped.
        if self.last_one && self.sequence.step().is_none() && self.off_at.is_none() && !self.is_fox() {
            self.set_sending(false, now);
            self.say(now, "Sending went off after this contact.");
        }
        self.begin_next(now);
        if self.switch.left_alone(now) {
            self.set_sending(false, now);
            self.say(now, format!("Sending went off: nobody used the program for {} minutes.", self.alone_min()));
        }
        // A link that comes back later must not find it still on.
        if self.switch.is_on()
            && let Some(why) = self.why_not(now)
        {
            self.set_sending(false, now);
            self.say(now, format!("Sending went off: {why}."));
        }
        if self.on_air.as_ref().is_some_and(|a| now >= a.until) || !self.switch.is_on() {
            self.on_air = None;
        }
        if self.off_at.is_some_and(|at| now >= at) {
            self.off_at = None;
            self.set_sending(false, now);
            self.say(now, "Sending went off after the last message.");
        }
        let mode = self.set.mode;
        let period = mode.period_of(now);
        if self.looked == Some(period) || now - period > mode.latest_start() || self.on_air.is_some() {
            return;
        }
        if self.hold == Some(period) && now > period + mode.starts_ms() {
            return;
        }
        // The answer may still change with what was heard in the period before.
        let ready = !mode.has_contacts() || self.decoded.is_none_or(|d| d >= period - mode.period_ms());
        if !ready && now - period < WAIT_MS {
            return;
        }
        self.looked = Some(period);
        let plan = self.plan(period);
        let several = plan.as_ref().map(|p| What::Several(mode, p.texts.clone()));
        let Some(what) = several.or_else(|| self.due(period, now)).filter(|_| !self.recording) else { return };
        let begins = period + mode.starts_ms();
        let hz = self.send_hz();
        match send(&self.switch, self.output.as_mut(), now, begins, &what, hz, self.set.level()) {
            Ok(false) => {}
            Ok(true) => {
                self.sent_hz = Some(hz);
                self.went_out(what, period, begins);
                if let Some(p) = plan {
                    self.fox_sent(&p, period, now);
                }
            }
            Err(e) => {
                self.set_sending(false, now);
                self.say(now, format!("Sending is off, because it failed: {e:#}."));
            }
        }
    }

    /// Whoever came on our CQ is in the log and has our goodbye. The same CQ goes out again, unless the user wants something
    /// else after this contact, or has a form to look at. Nobody touched the program for it, so it does not keep sending on.
    fn cq_goes_on(&mut self) {
        let Some(even) = self.sequence.take_cq() else { return };
        let ends = self.last_one || self.set.off_after_bye || self.off_at.is_some();
        let waits = self.next.is_some() || self.to_log.is_some();
        if self.set.rules.cq_goes_on && self.switch.is_on() && !ends && !waits && self.sequence.step().is_none() {
            self.sequence.call_cq(even);
            // The call sign in Morse belongs to the contact.
            self.morse_first = self.morse_due;
        }
    }

    /// The contact is done, and the user said who comes after it. That is nobody at the program now, so it does not
    /// keep sending on.
    fn begin_next(&mut self, now: Ms) {
        if self.sequence.step().is_some() || self.recording {
            return;
        }
        let Some(said) = self.next.take() else { return };
        let h = said.heard();
        let Some(who) = h.message.from().map(String::from) else { return };
        // It may have called again, or gone further.
        let said = self.for_you.newest_from(&who).filter(|s| s.at > said.at).cloned().unwrap_or(said);
        if self.sequence.answer(&said.heard(), said.at) {
            self.looked = None;
            self.theirs.contact = std::mem::take(&mut self.theirs.next);
            self.not_too_late(said.at, said.late, now);
            self.say(now, format!("{who} called you during the last contact, and is answered now."));
        }
    }

    /// An answer to something that was found late does not start late as well.
    fn not_too_late(&mut self, at: Ms, late: bool, now: Ms) {
        let (mode, period) = (self.set.mode, self.set.mode.period_of(now));
        if late && at + mode.period_ms() == period && now > period + mode.starts_ms() {
            self.hold = Some(period);
        }
    }

    /// What the Fox says in this period.
    fn plan(&self, period: Ms) -> Option<Plan> {
        if !self.is_fox() || self.free.is_some() || !Fox::is_ours(period) {
            return None;
        }
        let code = self.proof_key.as_deref().filter(|_| self.set.fox.prove).and_then(|k| fox::code_at(k, period));
        Some(self.fox.plan(code.as_deref())).filter(|p| !p.texts.is_empty())
    }

    /// The Fox logs a contact when its RR73 goes out. With so many there is no form to look at.
    fn fox_sent(&mut self, plan: &Plan, period: Ms, now: Ms) {
        for (i, c) in self.fox.sent(plan, period, period + self.set.mode.period_ms()).into_iter().enumerate() {
            let hz = self.set.dial + (self.send_hz() + i as f32 * APART_HZ) as u64;
            let mut e = self.fill_in(Entry::of(&c, &self.set.band, self.set.mode, hz));
            e.activity = Activity::Fox.name().into();
            let text = match self.put_in_log(e) {
                Ok(()) => format!("Contact with {} is complete and in the log.", c.call),
                Err(e) => format!("Contact with {} is complete, but {e:#}.", c.call),
            };
            self.say(now, text);
        }
    }

    /// What has to go out in this period.
    fn due(&self, period: Ms, now: Ms) -> Option<What> {
        let mode = self.set.mode;
        let ours = |even: bool| mode.is_even(period) == even;
        if mode == Mode::Wspr {
            let sends = self.beacon_next || self.beacon_sends(period, self.last_sent);
            return sends.then(|| self.beacon_text(period)).flatten().map(|t| What::Message(mode, t));
        }
        if let Some(text) = &self.free
            && (!self.is_fox() || Fox::is_ours(period))
            && self.sequence.even().or(self.last_sent.map(|p| mode.is_even(p))).is_none_or(ours)
        {
            return Some(What::Message(mode, text.clone()));
        }
        if self.morse_first && self.sequence.even().is_some_and(ours) {
            return Some(What::Morse(self.set.call.clone()));
        }
        if let Some(text) = self.sequence.to_send(period) {
            return Some(What::Message(mode, text));
        }
        let last = self.last_sent.filter(|p| ours(mode.is_even(*p)))?;
        let every = self.set.morse_every_min as Ms * 60_000;
        let again = every > 0 && self.morse_at.is_none_or(|m| last > m && now - m >= every);
        (self.morse_due || again).then(|| What::Morse(self.set.call.clone()))
    }

    /// Whether WSPR sends in this period: by chance, but always the same answer for the same period. Never
    /// twice in a row, if it has to send in less than half of them.
    fn beacon_sends(&self, period: Ms, last: Option<Ms>) -> bool {
        let part = self.set.beacon.percent as f64 / 100.0;
        let just = last == Some(period - Mode::Wspr.period_ms());
        // Because of the periods that it skips, the chance in the others is higher.
        let chance = if part > 0.5 { part } else { part / (1.0 - part) };
        let mut x = (period / Mode::Wspr.period_ms()) as u64 ^ self.set.call.bytes().fold(7, |n: u64, b| n.wrapping_mul(131).wrapping_add(b as u64)) << 20;
        for turn in [30, 27, 31] {
            x = (x ^ x >> turn).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        }
        !(just && part <= 0.5) && ((x >> 11) as f64 / (1u64 << 53) as f64) < chance
    }

    /// What WSPR says. A long call sign has no room for a locator, so that goes in the next one, with a number for
    /// the call sign.
    pub fn beacon_text(&self, period: Ms) -> Option<String> {
        let (call, dbm, here) = (&self.set.call, self.set.beacon.dbm, self.set.here());
        let second = self.last_sent.is_some_and(|p| self.beacon_was_first(p)) && period > 0;
        let four = four(here)?;
        let six = if here.len() == 6 { here.to_uppercase() } else { format!("{four}LL") };
        let long = base(call) != call;
        let text = match () {
            _ if second && (long || self.set.beacon.exact && here.len() == 6) => format!("<{call}> {six} {dbm}"),
            _ if long => format!("{call} {dbm}"),
            _ => format!("{call} {four} {dbm}"),
        };
        tones_of(Mode::Wspr, &text).map(|_| text)
    }

    /// Whether what went out in this period had the call sign itself in it.
    fn beacon_was_first(&self, period: Ms) -> bool {
        self.periods.iter().rev().find(|p| p.at == period).and_then(|p| p.sent.first()).is_some_and(|t| !t.starts_with('<'))
    }

    fn went_out(&mut self, what: What, period: Ms, begins: Ms) {
        let mode = self.set.mode;
        let on_air = |what: String, seconds: f64| OnAir { what, since: begins, until: begins + (seconds * 1000.0) as Ms, tuning: false };
        match what {
            What::Message(_, text) => {
                self.on_air = Some(on_air(text.clone(), mode.lasts_s()));
                self.we_said(&text, period);
                let free = self.free.take_if(|f| *f == text).is_some();
                self.theirs.on_air = match () {
                    _ if free => std::mem::take(&mut self.theirs.text),
                    _ if mode == Mode::Wspr => std::mem::take(&mut self.theirs.beacon) && self.beacon_next,
                    _ => self.theirs.contact,
                };
                if !free {
                    if self.sequence.step().is_some_and(|s| s >= Step::RogerBye) {
                        self.morse_due = self.set.morse_after_bye;
                        self.off_at = self.on_air.as_ref().map(|a| a.until).filter(|_| self.set.off_after_bye || self.last_one);
                    }
                    self.sequence.sent();
                }
                self.last_sent = Some(period);
                self.beacon_next = false;
                self.period(period).sent.push(text.clone());
                let hz = self.sent_hz.unwrap_or(self.set.send_hz);
                if self.keeps_for_you() {
                    self.for_you.sent(period, &text, hz);
                }
                self.events.push(Event::Sent { at: period, mode, hz, text });
            }
            What::Several(_, texts) => {
                self.on_air = Some(on_air(texts.join("   "), mode.lasts_s()));
                self.theirs.on_air = self.theirs.contact;
                self.last_sent = Some(period);
                self.period(period).sent = texts.clone();
                for (i, text) in texts.into_iter().enumerate() {
                    let hz = self.sent_hz.unwrap_or(self.set.send_hz) + i as f32 * APART_HZ;
                    self.events.push(Event::Sent { at: period, mode, hz, text });
                }
            }
            What::Morse(text) => {
                // At 25 words a minute, a call sign takes less than this.
                self.on_air = Some(on_air(format!("{text} in Morse"), (text.len() as f64 * 0.95).min(mode.lasts_s())));
                (self.morse_due, self.morse_first, self.morse_at) = (false, false, Some(period));
                self.theirs.on_air = self.theirs.contact;
            }
            What::Tone(_) => {}
        }
    }

    pub fn touched(&mut self, now: Ms) {
        if self.by_hand {
            self.switch.touched(now);
        }
    }

    /// The user wants something now. A message can still begin in this period, if it is ours.
    fn now_please(&mut self, now: Ms) {
        self.touched(now);
        (self.looked, self.hold) = (None, None);
    }

    /// Starts to answer the station that sent this message.
    pub fn answer(&mut self, at: Ms, h: &Heard, now: Ms) {
        if self.no_contacts(now) {
            return;
        }
        self.now_please(now);
        self.not_too_late(at, h.late, now);
        if self.is_fox() {
            if let Some(from) = h.message.from() {
                self.in_line(|f| f.pick(from, false));
            }
            return;
        }
        if self.sequence.answer(h, at) {
            self.free = None;
            self.theirs.contact = self.by_remote;
            self.next.take_if(|n| n.heard().message.from() == h.message.from());
        } else {
            self.say(now, "There is no call sign to answer in that message.");
        }
    }

    /// Answers this station when the contact of now is done. The user can take that back with [`Self::next`].
    pub fn answer_after_this(&mut self, said: for_you::Said, now: Ms) {
        self.touched(now);
        if let Some(who) = said.heard().message.from() {
            self.say(now, format!("{who} is answered as soon as this contact is done."));
            self.next = Some(said);
            self.theirs.next = self.by_remote;
        }
    }

    /// Nobody can be answered in WSPR.
    fn no_contacts(&mut self, now: Ms) -> bool {
        let none = !self.set.mode.has_contacts();
        if none {
            self.say(now, "There are no contacts in WSPR. It only shows how far a signal goes.");
        }
        none
    }

    /// Calls a station that the user typed.
    pub fn call(&mut self, call: &str, grid: Option<String>, now: Ms) {
        if self.no_contacts(now) {
            return;
        }
        self.now_please(now);
        if self.is_fox() {
            self.in_line(|f| f.pick(call, true));
            return;
        }
        let grid = grid.or_else(|| self.grid_of(call));
        let even = self.next_turn(now);
        self.sequence.call(call, grid, self.set.listen_hz, now, even);
        self.theirs.contact = self.by_remote;
    }

    /// The locator of a station: what it said here, or what the log says.
    pub fn grid_of(&self, call: &str) -> Option<String> {
        let said = |h: &Heard| match &h.message {
            Message::Cq { from, grid: Some(g), .. } | Message::To { from, says: Says::Grid(g) | Says::RGrid(g), .. } if base(from) == base(call) => Some(g.clone()),
            _ => None,
        };
        self.periods.iter().rev().flat_map(|p| &p.heard).find_map(said).or_else(|| self.log.grid_of(call).map(String::from))
    }

    /// In which periods to call: the settings can say it, and otherwise it is the next one.
    fn next_turn(&self, now: Ms) -> bool {
        let mode = self.set.mode;
        match self.set.rules.turn {
            crate::contact::Turn::Even => true,
            crate::contact::Turn::Odd => false,
            crate::contact::Turn::Next => mode.is_even(mode.period_of(now) + mode.period_ms()),
        }
    }

    /// Calls CQ, from the next period on.
    pub fn call_cq(&mut self, now: Ms) {
        if self.no_contacts(now) {
            return;
        }
        self.now_please(now);
        (self.free, self.next, self.morse_first) = (None, None, false);
        if self.is_fox() {
            self.fox.on = !self.on_usual_place();
            self.theirs.contact = self.by_remote;
            if !self.fox.on {
                self.say(now, "This is the normal frequency of FT8. An expedition may not be here.");
            }
            return;
        }
        if self.sequence.is_hound() {
            self.say(now, "A Hound does not call CQ. Click on the expedition to call it.");
            return;
        }
        let even = self.next_turn(now);
        self.sequence.call_cq(even);
        self.theirs.contact = self.by_remote;
        if self.set.rules.turn == crate::contact::Turn::Next {
            // Not in this one.
            self.looked = Some(self.set.mode.period_of(now));
        }
    }

    /// The user picked a message of the contact.
    pub fn choose(&mut self, step: Step, now: Ms) {
        if step == Step::Cq {
            return self.call_cq(now);
        }
        self.now_please(now);
        self.sequence.choose(step);
    }

    /// The same, but it takes the place of a message that has only just begun.
    pub fn choose_now(&mut self, step: Step, now: Ms) {
        let mode = self.set.mode;
        if self.on_air.as_ref().is_some_and(|a| !a.tuning) && now - mode.period_of(now) <= mode.latest_start() {
            self.output.stop();
            self.on_air = None;
        }
        self.choose(step, now);
    }

    /// Sends this text once. False if the mode cannot carry it.
    pub fn say_once(&mut self, text: &str, now: Ms) -> bool {
        let text = text.trim().to_uppercase();
        // A beacon only says who and where it is.
        let fits = self.set.mode.has_contacts() && tones_of(self.set.mode, &text).is_some();
        if fits {
            self.now_please(now);
            self.free = Some(text);
            self.theirs.text = self.by_remote;
        }
        fits
    }

    /// Lets the message of now finish, and then switches sending off.
    pub fn finish(&mut self, now: Ms) {
        match self.on_air.as_ref().filter(|a| !a.tuning) {
            Some(a) => self.off_at = Some(a.until),
            None => self.set_sending(false, now),
        }
    }

    /// Stops what a remote began, and nothing else.
    fn stop_theirs(&mut self) {
        let t = std::mem::take(&mut self.theirs);
        if t.contact {
            self.sequence.stop();
            self.fox.stop();
            (self.morse_due, self.morse_first) = (false, false);
        }
        t.line.iter().for_each(|call| self.fox.drop(call));
        self.next.take_if(|_| t.next);
        self.free.take_if(|_| t.text);
        self.beacon_next &= !t.beacon;
        if t.on_air && self.on_air.is_some() {
            self.output.stop();
            (self.on_air, self.off_at) = (None, None);
        }
    }

    fn halt(&mut self) {
        self.theirs = Theirs::default();
        self.morse_first = false;
        self.sequence.stop();
        self.fox.stop();
        self.output.stop();
        (self.free, self.next, self.on_air, self.off_at, self.morse_due, self.beacon_next) = (None, None, None, None, false, false);
    }

    /// Stops the contact, and what goes out.
    pub fn stop(&mut self, now: Ms) {
        self.touched(now);
        self.halt();
    }

    /// A steady tone for a few seconds, to tune an antenna with. Only when sending is on.
    pub fn tune(&mut self, on: bool, now: Ms) {
        self.touched(now);
        self.output.stop();
        self.on_air = None;
        if !on {
            return;
        }
        let begins = now + SOON_MS;
        match send(&self.switch, self.output.as_mut(), now, begins, &What::Tone(TUNE_S), self.set.send_hz, self.set.tuning_level()) {
            Ok(true) => {
                let until = begins + (TUNE_S * 1000.0) as Ms;
                self.on_air = Some(OnAir { what: "a tone to tune with".into(), since: begins, until, tuning: true });
                self.theirs.on_air = self.by_remote;
            }
            Ok(false) => self.say(now, "Switch sending on first. Then the tone can go out."),
            Err(e) => self.say(now, format!("The tone cannot go out: {e:#}.")),
        }
    }

    /// Lets the radio transmit for a moment without sound. Only when sending is on.
    pub fn try_key(&mut self, now: Ms) {
        self.switch.touched(now);
        let text = match () {
            _ if !self.switch.is_on() => "Switch sending on first. Then the radio can be tried.".into(),
            _ if self.on_air.is_some() => "Something is going out already.".into(),
            _ => match self.output.try_key() {
                Ok(()) => "The radio should transmit now, for one second and without sound.".into(),
                Err(e) => format!("Not tried: {e:#}."),
            },
        };
        self.say(now, text);
    }

    /// Why nothing may go out now.
    fn why_not(&self, now: Ms) -> Option<String> {
        if !is_whole_call(&self.set.call) {
            return Some("your call sign is not filled in yet".into());
        }
        if self.leaving {
            return Some("the new version starts now".into());
        }
        match self.clock.verdict(now) {
            Verdict::Off(_) => Some("the clock of this PC is wrong".into()),
            _ => self.output.trouble(),
        }
    }

    /// Another PC begins to steer this one.
    pub fn steer(&mut self, by: Steered) {
        self.steered = Some(by);
    }

    /// It does not steer any more. What it began stops, and what it turned on goes off.
    pub fn let_go(&mut self, why: LetGo, now: Ms) {
        let Some(r) = self.steered.take() else { return };
        self.let_go = Some((r.turn, why));
        self.stop_theirs();
        if self.sending_by.is_some() {
            self.set_sending(false, now);
        }
        self.say(now, format!("{} does not steer this PC any more.", r.name));
    }

    /// Going on can fail, and then the note says why. Going off also stops a message halfway.
    pub fn set_sending(&mut self, on: bool, now: Ms) {
        if on && let Some(why) = self.why_not(now) {
            self.say(now, format!("Sending stays off: {why}."));
            return;
        }
        self.switch.set(on, now);
        self.sending_by = None;
        if on {
            self.looked = None;
        } else {
            self.output.stop();
            (self.on_air, self.off_at, self.last_one) = (None, None, false);
        }
    }

    /// Another place for what goes out. The user has to switch on again, knowing where it goes.
    pub fn new_output(&mut self, output: Box<dyn Output>) {
        self.set_sending(false, 0);
        self.output = output;
    }

    pub fn clock_warning(&self, now: Ms) -> Option<[String; 2]> {
        (!self.recording).then(|| self.clock.verdict(now).warning())?
    }

    pub fn clock_is_good(&self, now: Ms) -> bool {
        self.clock.verdict(now) == Verdict::Good
    }

    /// The next moment that something of ours goes out.
    pub fn sends_next_at(&self, now: Ms) -> Option<Ms> {
        let mode = self.set.mode;
        let next = mode.period_of(now) + mode.period_ms();
        if mode == Mode::Wspr {
            let sends = |at: &Ms| self.beacon_next || self.beacon_sends(*at, self.last_sent);
            return (0..500).map(|i| next + i * mode.period_ms()).find(sends).filter(|_| self.beacon_text(next).is_some());
        }
        if self.is_fox() {
            return (self.fox.on || self.free.is_some()).then(|| if Fox::is_ours(next) { next } else { next + mode.period_ms() });
        }
        let even = self.sequence.even();
        if self.free.is_some() && even.is_none() {
            return Some(next);
        }
        let (even, step) = (even?, self.sequence.step()?);
        let at = if mode.is_even(next) == even { next } else { next + mode.period_ms() };
        (self.free.is_some() || step < Step::RogerBye || self.sequence.to_send(at).is_some()).then_some(at)
    }

    /// Throws away what was heard, for another source of sound.
    pub fn new_source(&mut self, recording: bool) {
        self.periods.clear();
        self.waterfall.clear();
        (self.level_db, self.trouble, self.decoded, self.recording) = (None, None, None, recording);
        (self.open, self.second) = (None, None);
        if recording {
            self.sequence.stop();
            self.next = None;
        }
    }

    /// What the report to the station of now is, as text.
    pub fn report_now(&self) -> Option<String> {
        self.sequence.with().map(|c| report(c.sent))
    }
}

/// Whether this can be a locator of four characters.
pub fn four(grid: &str) -> Option<String> {
    let g = grid.get(..4)?.to_uppercase();
    is_grid(&g).then_some(g)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::Decode;
    use crate::config::{HIGHEST_BEACON_HZ as HIGHEST, LOWEST_BEACON_HZ as LOWEST};
    use crate::mode::Wide;
    use crate::sending::ALONE_MS;
    use std::sync::{Arc, Mutex};

    const T: Ms = 1_800_000_000_000;
    const PERIOD_MS: Ms = Mode::Ft8.period_ms();

    #[derive(Clone, Default)]
    struct Ear(Arc<Mutex<Vec<(Ms, String)>>>);

    impl Output for Ear {
        fn name(&self) -> String {
            "a test".into()
        }
        fn send(&mut self, begins: Ms, text: &str, sound: Vec<f32>) -> anyhow::Result<()> {
            assert!(sound.len() > 200_000 || !text.contains(' '));
            self.0.lock().unwrap().push((begins.div_euclid(7_500) * 7_500, text.into()));
            Ok(())
        }
    }

    fn station(call: &str) -> (Station, Ear) {
        let ear = Ear::default();
        let c = Config { call: call.into(), locator: "AA00".into(), ..Config::default() };
        (Station::new(&c, Log::in_memory(vec![]), Box::new(ear.clone())), ear)
    }

    fn heard(text: &str) -> Heard {
        Heard::new(Decode { text: text.into(), dt: 0.1, hz: 900.0, snr: -9.0 })
    }

    /// The same, but somebody could hear it.
    struct Air(Ear);

    impl Output for Air {
        fn name(&self) -> String {
            self.0.name()
        }
        fn send(&mut self, begins: Ms, text: &str, sound: Vec<f32>) -> anyhow::Result<()> {
            self.0.send(begins, text, sound)
        }
        fn on_air(&self) -> bool {
            true
        }
    }

    /// One period of theirs, and the one of ours after it. Gives when theirs began.
    fn round(s: &mut Station, at: &mut Ms, texts: &[&str]) -> Ms {
        s.heard(*at, texts.iter().map(|t| heard(t)).collect(), *at + 14_300);
        *at += PERIOD_MS;
        (0..58).for_each(|i| s.tick(*at + i * 250));
        s.heard(*at, vec![], *at + 14_300);
        *at += PERIOD_MS;
        *at - 2 * PERIOD_MS
    }

    /// A CQ of ours in the odd periods, and a whole contact with W9XYZ that came on it. `halfway` is done after our report.
    fn worked_from_a_cq(change: impl FnOnce(&mut Config), halfway: impl FnOnce(&mut Station, Ms)) -> (Station, Ear, Ms) {
        let (mut s, ear) = station("PA0BWL");
        s.clock.server_says(T, 0.0);
        let mut c = s.set.clone();
        c.rules.wanted = "DX".into();
        change(&mut c);
        s.follow(&c);
        s.set_sending(true, T);
        s.call_cq(T + 100);
        assert_eq!(s.sequence.even(), Some(false));
        let mut at = T;
        (0..3).for_each(|_| _ = round(&mut s, &mut at, &[]));
        round(&mut s, &mut at, &["PA0BWL W9XYZ EN37"]);
        halfway(&mut s, at);
        round(&mut s, &mut at, &["PA0BWL W9XYZ R-07"]);
        round(&mut s, &mut at, &["PA0BWL W9XYZ 73"]);
        (s, ear, at)
    }

    fn all_sent(ear: &Ear) -> Vec<String> {
        ear.0.lock().unwrap().iter().map(|(_, t)| t.clone()).collect()
    }

    #[test]
    fn the_cq_goes_on_after_a_contact_that_came_from_it() {
        let (mut s, ear, mut at) = worked_from_a_cq(|_| (), |_, _| ());
        let cq = "CQ DX PA0BWL AA00";
        assert_eq!(all_sent(&ear), [cq, cq, cq, "W9XYZ PA0BWL -09", "W9XYZ PA0BWL RR73", cq]);
        // In the same periods, and counted from the start.
        assert!(ear.0.lock().unwrap().iter().all(|(t, _)| !Mode::Ft8.is_even(*t)));
        assert_eq!((s.sequence.step(), s.sequence.tries(), s.log.entries.len()), (Some(Step::Cq), 1, 1));
        // Nobody touched the program for it.
        assert_eq!(s.switch.goes_off(), Some(T + 100 + ALONE_MS));
        // It ends as always when nobody comes.
        s.set.rules.cq_tries = 3;
        s.sequence.rules.cq_tries = 3;
        (0..4).for_each(|_| _ = round(&mut s, &mut at, &[]));
        assert!(s.sequence.step().is_none() && s.note.as_ref().unwrap().1.contains("Nobody answered"));
        assert_eq!(all_sent(&ear).len(), 8);
        // A goodbye that nobody hears an answer to is enough as well.
        s.call_cq(at + 100);
        round(&mut s, &mut at, &[]);
        round(&mut s, &mut at, &["PA0BWL G4ABC IO91"]);
        round(&mut s, &mut at, &["PA0BWL G4ABC R-10"]);
        round(&mut s, &mut at, &[]);
        assert_eq!((all_sent(&ear).last().unwrap().as_str(), s.log.entries.len()), (cq, 2));
        // Also when the user chose who gets the answer.
        s.sequence.rules.respond = crate::contact::Respond::Ask;
        let caller = round(&mut s, &mut at, &["PA0BWL K1ABC FN42"]);
        assert_eq!(s.sequence.step(), Some(Step::Cq));
        s.answer(caller, &heard("PA0BWL K1ABC FN42"), at - 200);
        round(&mut s, &mut at, &[]);
        round(&mut s, &mut at, &["PA0BWL K1ABC R-10"]);
        round(&mut s, &mut at, &[]);
        assert_eq!((all_sent(&ear).last().unwrap().as_str(), s.log.entries.len()), (cq, 3));
    }

    #[test]
    fn the_cq_does_not_go_on_when_the_user_wants_something_else() {
        let ends = |what: &str, change: &dyn Fn(&mut Config), halfway: &dyn Fn(&mut Station, Ms)| {
            let (s, ear, _) = worked_from_a_cq(change, halfway);
            let sent = all_sent(&ear);
            assert!(!sent.last().unwrap().starts_with("CQ ") && s.sequence.step() != Some(Step::Cq), "{what}: {sent:?}");
            s
        };
        let (no_change, nothing) = (|_: &mut Config| (), |_: &mut Station, _: Ms| ());
        assert!(ends("the setting", &|c| c.rules.cq_goes_on = false, &nothing).switch.is_on());
        assert!(!ends("off after each contact", &|c| c.off_after_bye = true, &nothing).switch.is_on());
        assert!(!ends("off after this one", &no_change, &|s, _| s.last_one = true).switch.is_on());
        ends("sending off", &no_change, &|s, at| s.set_sending(false, at));
    }

    #[test]
    fn a_stop_or_somebody_who_waits_comes_before_the_cq() {
        // Stopped when only the goodbye was left.
        let (mut s, ear) = station("PA0BWL");
        s.clock.server_says(T, 0.0);
        s.set_sending(true, T);
        s.call_cq(T + 100);
        let mut at = T;
        round(&mut s, &mut at, &[]);
        round(&mut s, &mut at, &["PA0BWL W9XYZ EN37"]);
        round(&mut s, &mut at, &["PA0BWL W9XYZ R-07"]);
        s.stop(at - 100);
        round(&mut s, &mut at, &[]);
        assert!(s.sequence.step().is_none() && all_sent(&ear).last().unwrap().ends_with("RR73"));
        // Somebody else called during the contact, and is next.
        s.call_cq(at + 100);
        round(&mut s, &mut at, &[]);
        let before = round(&mut s, &mut at, &["PA0BWL G4ABC IO91", "PA0BWL K1ABC FN42"]);
        let with = s.sequence.with().unwrap().call.clone();
        let other = if with == "G4ABC" { "K1ABC" } else { "G4ABC" };
        let said = s.for_you.newest_from(other).unwrap().clone();
        assert_eq!(said.at, before);
        s.answer_after_this(said, at);
        round(&mut s, &mut at, &[&format!("PA0BWL {with} R-10")]);
        round(&mut s, &mut at, &[]);
        assert_eq!(s.sequence.with().unwrap().call, other);
        // A contact that the user began ends as before, and so does one with the form open.
        s.stop(at);
        let cq = round(&mut s, &mut at, &["CQ KA1ABC FN42"]);
        s.answer(cq, &heard("CQ KA1ABC FN42"), at - 200);
        round(&mut s, &mut at, &[]);
        round(&mut s, &mut at, &["PA0BWL KA1ABC -10"]);
        round(&mut s, &mut at, &["PA0BWL KA1ABC RR73"]);
        (0..2).for_each(|_| _ = round(&mut s, &mut at, &[]));
        assert!(s.sequence.step().is_none() && all_sent(&ear).last().unwrap() == "KA1ABC PA0BWL 73");
        let (s, _, _) = worked_from_a_cq(|c| c.logging.ask = true, |_, _| ());
        assert!(s.sequence.step().is_none() && s.to_log.is_some());
    }

    #[test]
    fn the_call_sign_in_morse_goes_before_the_cq_that_goes_on() {
        let (mut s, ear, mut at) = worked_from_a_cq(|c| c.morse_after_bye = true, |_, _| ());
        assert_eq!(all_sent(&ear).last().unwrap(), "PA0BWL");
        round(&mut s, &mut at, &[]);
        assert_eq!(all_sent(&ear).last().unwrap(), "CQ DX PA0BWL AA00");
    }

    #[test]
    fn a_cq_that_goes_on_is_still_what_the_remote_began() {
        for by_remote in [true, false] {
            let (mut s, ear) = station("PA0BWL");
            s.clock.server_says(T, 0.0);
            s.set_sending(true, T);
            s.steer(Steered { name: "LAPTOP".into(), turn: 1, heard: T, limit_ms: Ms::MAX });
            s.by_remote = by_remote;
            s.call_cq(T + 100);
            s.by_remote = false;
            let mut at = T;
            round(&mut s, &mut at, &[]);
            for texts in ["PA0BWL W9XYZ EN37", "PA0BWL W9XYZ R-07", "PA0BWL W9XYZ 73"] {
                round(&mut s, &mut at, &[texts]);
            }
            assert!(s.sequence.step() == Some(Step::Cq) && all_sent(&ear).last().unwrap().starts_with("CQ "));
            s.let_go(LetGo::Left, at);
            assert_eq!(s.sequence.step(), (!by_remote).then_some(Step::Cq));
            assert!(s.switch.is_on(), "who turned it on is at the station");
        }
    }

    /// Sending is on, and K1ABC was answered at its CQ.
    fn calling(change: impl FnOnce(&mut Station)) -> (Station, Ear, Ms) {
        let (mut s, ear) = station("PA0BWL");
        s.output = Box::new(Air(ear.clone()));
        s.clock.server_says(T, 0.0);
        s.set_sending(true, T);
        change(&mut s);
        let mut at = T;
        let cq = round(&mut s, &mut at, &["CQ K1ABC FN42"]);
        s.answer(cq, &heard("CQ K1ABC FN42"), at - 200);
        s.by_remote = false;
        (s, ear, at)
    }

    #[test]
    fn a_chosen_station_is_called_until_the_user_stops() {
        let (mut s, ear, mut at) = calling(|_| ());
        (0..12).for_each(|_| _ = round(&mut s, &mut at, &["G4ABC K1ABC -10"]));
        assert_eq!(all_sent(&ear), vec!["K1ABC PA0BWL AA00"; 12]);
        assert!(s.calls_on() && s.note.is_none(), "{:?}", s.note);
        assert!(ear.0.lock().unwrap().iter().all(|(t, _)| !Mode::Ft8.is_even(*t)));
        // Nobody touched the program for it.
        assert_eq!(s.switch.goes_off(), Some(T + 2 * PERIOD_MS - 200 + ALONE_MS));
        s.stop(at - 100);
        round(&mut s, &mut at, &["G4ABC K1ABC -10"]);
        assert!(all_sent(&ear).len() == 12 && s.sequence.step().is_none());
        let a = &s.history.all[0];
        assert_eq!((a.call.as_str(), a.times, a.answered, a.busy_with.as_deref()), ("K1ABC", 12, false, Some("G4ABC")));
        // Another band stops it too.
        let (mut s, ear, mut at) = calling(|_| ());
        (0..2).for_each(|_| _ = round(&mut s, &mut at, &[]));
        s.follow(&Config { band: "40m".into(), dial: 7_074_000, ..s.set.clone() });
        round(&mut s, &mut at, &[]);
        assert!(all_sent(&ear).len() == 2 && s.sequence.step().is_none());
        // And so does choosing somebody else.
        let (mut s, ear, mut at) = calling(|_| ());
        let cq = round(&mut s, &mut at, &["CQ W9XYZ EN37"]);
        s.answer(cq, &heard("CQ W9XYZ EN37"), at - 200);
        round(&mut s, &mut at, &[]);
        assert_eq!(all_sent(&ear), ["K1ABC PA0BWL AA00", "W9XYZ PA0BWL AA00"]);
    }

    #[test]
    fn nobody_waits_for_ever_behind_a_station_that_does_not_answer() {
        let (mut s, ear, mut at) = calling(|_| ());
        (0..8).for_each(|_| _ = round(&mut s, &mut at, &[]));
        round(&mut s, &mut at, &["PA0BWL W9XYZ EN37"]);
        assert!(s.calls_on());
        let said = s.for_you.newest_from("W9XYZ").unwrap().clone();
        s.answer_after_this(said, at - 200);
        assert!(!s.calls_on());
        (0..2).for_each(|_| _ = round(&mut s, &mut at, &[]));
        assert_eq!(all_sent(&ear).last().unwrap(), "W9XYZ PA0BWL -09");
        assert!(s.next.is_none() && s.calls_on());
    }

    #[test]
    fn calling_on_never_keeps_sending_on() {
        // The watch turns sending off, as with everything that goes by itself.
        let (mut s, ear, mut at) = calling(|_| ());
        (0..30).for_each(|_| _ = round(&mut s, &mut at, &["CQ K1ABC FN42"]));
        assert!(!s.switch.is_on());
        let n = all_sent(&ear).len();
        assert!((18..=21).contains(&n), "{n}");
        // What a remote began stops when it leaves, and when it is silent. What the station began goes on.
        for (by_remote, how) in [(true, LetGo::Left), (true, LetGo::Silent), (false, LetGo::Left)] {
            let (mut s, ear, mut at) = calling(|s| {
                s.steer(Steered { name: "LAPTOP".into(), turn: 1, heard: T, limit_ms: Ms::MAX });
                s.by_remote = by_remote;
            });
            (0..8).for_each(|_| _ = round(&mut s, &mut at, &["CQ K1ABC FN42"]));
            assert_eq!(all_sent(&ear).len(), 8);
            s.let_go(how, at);
            round(&mut s, &mut at, &["CQ K1ABC FN42"]);
            assert_eq!((s.sequence.step().is_some(), all_sent(&ear).len()), if by_remote { (false, 8) } else { (true, 9) });
        }
    }

    #[test]
    fn who_was_called_is_kept_with_what_came_of_it() {
        let (mut s, ear) = station("PA0BWL");
        s.output = Box::new(Air(ear));
        s.clock.server_says(T, 0.0);
        s.set_sending(true, T);
        (s.set.rules.tries, s.set.rules.keep_calling) = (2, false);
        s.follow(&s.set.clone());
        let mut at = T;
        // One period of what they say, and one of ours.
        let mut round = |s: &mut Station, texts: &[&str]| {
            s.heard(at, texts.iter().map(|t| heard(t)).collect(), at + 14_300);
            at += PERIOD_MS;
            (0..60).for_each(|i| s.tick(at + i * 250));
            s.heard(at, vec![], at + 14_300);
            at += PERIOD_MS;
            at - 2 * PERIOD_MS
        };
        // Nobody answers.
        let cq = round(&mut s, &["CQ K1ABC FN42"]);
        assert!(s.history.all.is_empty(), "nobody was called yet");
        s.answer(cq, &heard("CQ K1ABC FN42"), cq + 2 * PERIOD_MS - 200);
        (0..3).for_each(|_| _ = round(&mut s, &[]));
        // One that answers, and is gone then.
        let cq = round(&mut s, &["CQ JA1XYZ PM95"]);
        s.answer(cq, &heard("CQ JA1XYZ PM95"), cq + 2 * PERIOD_MS - 200);
        round(&mut s, &[]);
        round(&mut s, &["PA0BWL JA1XYZ -18"]);
        (0..3).for_each(|_| _ = round(&mut s, &[]));
        // One that is in contact with somebody else.
        let cq = round(&mut s, &["CQ W9XYZ EN37"]);
        s.answer(cq, &heard("CQ W9XYZ EN37"), cq + 2 * PERIOD_MS - 200);
        round(&mut s, &[]);
        round(&mut s, &["G4ABC W9XYZ -10"]);
        // One that becomes a contact.
        let cq = round(&mut s, &["CQ GM4ABC IO85"]);
        s.answer(cq, &heard("CQ GM4ABC IO85"), cq + 2 * PERIOD_MS - 200);
        round(&mut s, &[]);
        round(&mut s, &["PA0BWL GM4ABC -03"]);
        round(&mut s, &["PA0BWL GM4ABC RR73"]);
        round(&mut s, &[]);
        let all: Vec<_> = s.history.all.iter().map(|a| (a.call.as_str(), a.times, a.answered, a.received, a.busy_with.as_deref(), a.complete, a.logged)).collect();
        assert_eq!(all[0], ("K1ABC", 2, false, None, None, false, false));
        assert_eq!(all[1], ("JA1XYZ", 3, true, Some(-18), None, false, false));
        assert_eq!(all[2], ("W9XYZ", 1, false, None, Some("G4ABC"), false, false));
        assert_eq!(all[3], ("GM4ABC", 3, true, Some(-3), None, true, true));
        assert_eq!(all.len(), 4);
        let said: Vec<_> = s.history.all[3].messages.iter().map(|m| (m.ours, m.text.as_str())).collect();
        assert_eq!(said, [(false, "CQ GM4ABC IO85"), (true, "GM4ABC PA0BWL AA00"), (false, "PA0BWL GM4ABC -03"), (true, "GM4ABC PA0BWL R-09"), (false, "PA0BWL GM4ABC RR73"), (true, "GM4ABC PA0BWL 73")]);
        // The log only has the one that was made.
        assert_eq!(s.log.entries.iter().map(|e| e.call.as_str()).collect::<Vec<_>>(), ["GM4ABC"]);
        assert!(s.history.all[3].is(&s.log.entries[0]));
        // Stopped by the user, and in practice.
        let cq = round(&mut s, &["CQ G4ABC IO91"]);
        s.answer(cq, &heard("CQ G4ABC IO91"), cq + 2 * PERIOD_MS - 200);
        round(&mut s, &[]);
        s.stop(cq + 4 * PERIOD_MS);
        s.tick(cq + 4 * PERIOD_MS + 100);
        assert_eq!((s.history.all.len(), s.history.all[4].call.as_str()), (5, "G4ABC"));
        s.output = Box::new(Ear::default());
        let cq = round(&mut s, &["CQ KA1ABC FN42"]);
        s.answer(cq, &heard("CQ KA1ABC FN42"), cq + 2 * PERIOD_MS - 200);
        (0..4).for_each(|_| _ = round(&mut s, &[]));
        assert_eq!(s.history.all.len(), 5, "nobody could hear that");
    }

    #[test]
    fn without_a_call_sign_nothing_goes_out() {
        let (mut s, ear) = station("");
        s.clock.server_says(T, 0.0);
        s.heard(T, vec![heard("CQ K1ABC FN42")], T);
        assert!(s.periods.back().unwrap().heard.iter().all(|h| !h.message.is_for("") && !text_is_for(&h.text, "")));
        s.set_sending(true, T);
        s.call_cq(T);
        s.tune(true, T);
        (0..240).for_each(|i| s.tick(T + i * 250));
        assert!(!s.switch.is_on() && s.on_air.is_none() && ear.0.lock().unwrap().is_empty());
        // Nor when it goes away later.
        let c = |call: &str| Config { call: call.into(), locator: "AA00".into(), ..Config::default() };
        s.follow(&c("PA0BWL"));
        s.set_sending(true, T + 60_000);
        assert!(s.switch.is_on());
        s.follow(&c(""));
        s.call_cq(T + 60_000);
        (0..240).for_each(|i| s.tick(T + 60_000 + i * 250));
        assert!(!s.switch.is_on() && ear.0.lock().unwrap().is_empty());
    }

    /// What K1ABC says in the periods from T, with this station answering in between.
    fn during_a_contact(s: &mut Station, others: &[&[&str]]) -> Ms {
        s.clock.server_says(T, 0.0);
        s.set_sending(true, T);
        let mut at = T;
        for (i, texts) in others.iter().enumerate() {
            s.heard(at, texts.iter().map(|t| heard(t)).collect(), at + 14_300);
            if i == 0 {
                s.answer(at, &heard(texts[0]), at + 14_500);
            }
            at += PERIOD_MS;
            (0..59).for_each(|t| s.tick(at + t * 250));
            s.heard(at, vec![], at + 14_300);
            at += PERIOD_MS;
        }
        at
    }

    fn for_the_user(s: &Station) -> Vec<(bool, String)> {
        s.for_you.lines.iter().map(|l| (l.ours, l.said.text.clone())).collect()
    }

    #[test]
    fn what_is_kept_for_the_user() {
        let line = |ours, text: &str| (ours, text.to_string());
        let (mut s, _) = station("PA0BWL");
        let at = during_a_contact(&mut s, &[
            &["CQ K1ABC FN42", "G4ABC W9XYZ -14"],
            &["PA0BWL K1ABC -13", "PA0BWL JA1XYZ PM95", "W9XYZ G4ABC R-17"],
            &["PA0BWL K1ABC RR73", "K1ABC GM4ABC IO85"],
        ]);
        let wanted = [
            line(true, "K1ABC PA0BWL AA00"),
            line(false, "PA0BWL K1ABC -13"),
            line(false, "PA0BWL JA1XYZ PM95"),
            line(true, "K1ABC PA0BWL R-09"),
            line(false, "PA0BWL K1ABC RR73"),
            line(true, "K1ABC PA0BWL 73"),
        ];
        // Not what others say to each other, and nothing twice when the period is looked at again.
        assert_eq!(for_the_user(&s), wanted);
        assert_eq!(s.for_you.lines[0].said.at, T + PERIOD_MS);
        // The lines outlive the lists, another band and another mode.
        s.erase();
        s.follow(&Config { mode: Mode::Jt65(Wide::A), band: "40m".into(), dial: 7_076_000, ..s.set.clone() });
        assert_eq!(for_the_user(&s), wanted);
        let at = Mode::Jt65(Wide::A).period_of(at) + 60_000;
        s.heard(at, vec![heard("PA0BWL G4ABC IO91")], at + 55_000);
        assert_eq!(s.for_you.lines.len(), 7, "the slow modes with contacts are the same");

        // WSPR has nobody who calls, an expedition has its own list of callers, and a recording is not of now.
        let calls = |s: &mut Station| s.heard(at, vec![heard("PA0BWL K1ABC FN42")], at + 100);
        s.follow(&Config { mode: Mode::Wspr, ..s.set.clone() });
        calls(&mut s);
        let mut fox = Config { mode: Mode::Ft8, dial: 14_095_000, ..s.set.clone() };
        fox.rules.activity = Activity::Fox;
        s.follow(&fox);
        assert!(s.is_fox());
        calls(&mut s);
        fox.rules.activity = Activity::Normal;
        s.follow(&fox);
        s.recording = true;
        calls(&mut s);
        assert_eq!(s.for_you.lines.len(), 7);
        s.recording = false;
        // In contests, and on the side that calls the expedition, it works as always.
        for activity in [Activity::Hound, Activity::WwDigi] {
            fox.rules.activity = activity;
            s.follow(&fox);
            let was = s.for_you.lines.len();
            let at = at + 30_000 * was as Ms;
            s.heard(at, vec![heard("PA0BWL K1ABC FN42")], at + 14_000);
            assert_eq!(s.for_you.lines.len(), was + 1, "{activity:?}");
        }
    }

    #[test]
    fn who_waits_is_answered_after_the_contact() {
        let first: [&[&str]; 2] = [&["CQ K1ABC FN42"], &["PA0BWL K1ABC -13", "PA0BWL JA1XYZ PM95"]];
        let said = |s: &Station| s.for_you.newest_from("JA1XYZ").unwrap().clone();
        let contact = |s: &Station| s.sequence.with().map(|w| w.call.clone());
        let sent = |ear: &Ear| ear.0.lock().unwrap().iter().map(|(_, t)| t.clone()).collect::<Vec<_>>();
        // The rest of the contact with K1ABC, and what comes after it.
        let rest = |s: &mut Station, from: Ms, texts: [&str; 3]| {
            for (i, t) in texts.into_iter().enumerate() {
                let at = from + 2 * i as Ms * PERIOD_MS;
                s.heard(at, (!t.is_empty()).then(|| heard(t)).into_iter().collect(), at + 14_300);
                (0..59).for_each(|t| s.tick(at + PERIOD_MS + t * 250));
                s.heard(at + PERIOD_MS, vec![], at + PERIOD_MS + 14_300);
            }
        };

        let (mut s, ear) = station("PA0BWL");
        let at = during_a_contact(&mut s, &first);
        let ja = said(&s);
        s.answer_after_this(ja.clone(), at - 100);
        assert_eq!(contact(&s).as_deref(), Some("K1ABC"), "first this one");
        assert_eq!(s.note.as_ref().unwrap().1, "JA1XYZ is answered as soon as this contact is done.");
        rest(&mut s, at, ["PA0BWL K1ABC RR73", "PA0BWL JA1XYZ PM95", ""]);
        assert_eq!(sent(&ear)[..4], ["K1ABC PA0BWL AA00", "K1ABC PA0BWL R-09", "K1ABC PA0BWL 73", "JA1XYZ PA0BWL -09"]);
        assert!(contact(&s).as_deref() == Some("JA1XYZ") && s.next.is_none() && s.log.entries.len() == 1);

        // Taken back, or everything stopped: then nobody follows.
        for stops in [true, false] {
            let (mut s, ear) = station("PA0BWL");
            let at = during_a_contact(&mut s, &first);
            s.answer_after_this(ja.clone(), at - 100);
            if stops { s.stop(at - 50) } else { s.next = None }
            rest(&mut s, at, ["PA0BWL K1ABC RR73", "", ""]);
            assert!(!sent(&ear).iter().any(|t| t.starts_with("JA1XYZ")) && s.next.is_none());
        }

        // With "Stop after this contact" sending goes off, and the next one is ready for when it goes on.
        let (mut s, ear) = station("PA0BWL");
        let at = during_a_contact(&mut s, &first);
        s.answer_after_this(ja.clone(), at - 100);
        s.last_one = true;
        rest(&mut s, at, ["PA0BWL K1ABC RR73", "", ""]);
        assert!(!s.switch.is_on() && !sent(&ear).iter().any(|t| t.starts_with("JA1XYZ")));

        // Another band: that station is not there.
        let (mut s, _) = station("PA0BWL");
        let at = during_a_contact(&mut s, &first);
        s.answer_after_this(ja, at - 100);
        s.follow(&Config { band: "40m".into(), dial: 7_074_000, ..s.set.clone() });
        assert!(s.next.is_none());
    }

    #[test]
    fn enough_after_this_contact() {
        // Whoever calls CQ sends RR73 last, and whoever answers sends 73.
        for caller in [true, false] {
            let (mut a, mut b) = (station("K1ABC"), station("W9XYZ"));
            for s in [&mut a.0, &mut b.0] {
                s.clock.server_says(T, 0.0);
                s.set_sending(true, T);
            }
            a.0.call_cq(T - 1);
            minutes(&mut a, &mut b, 1, &[]);
            b.0.answer(T, &heard("CQ K1ABC FN42"), T + PERIOD_MS - 300);
            let s = if caller { &mut a.0 } else { &mut b.0 };
            s.last_one = true;
            for p in 1..9 {
                let period = T + p * PERIOD_MS;
                let said = [&mut a, &mut b].map(|s| {
                    (0..PERIOD_MS).step_by(500).for_each(|t| s.0.tick(period + t));
                    s.1.0.lock().unwrap().last().cloned().filter(|(at, _)| *at == period).map(|(_, t)| t)
                });
                a.0.heard(period, said[1].iter().map(|t| heard(t)).collect(), period + 14_300);
                b.0.heard(period, said[0].iter().map(|t| heard(t)).collect(), period + 14_300);
            }
            let (s, other) = if caller { (&a, &b) } else { (&b, &a) };
            assert!(s.0.log.entries.len() == 1 && other.0.log.entries.len() == 1);
            assert!(!s.0.switch.is_on() && !s.0.last_one && other.0.switch.is_on());
            let last = s.1.0.lock().unwrap().last().unwrap().1.clone();
            assert!(last.ends_with(if caller { " RR73" } else { " 73" }), "{last}");
        }
        // They do not answer, or the user stops it: then it is over too. And it was for one time.
        for stops in [true, false] {
            let (mut s, _) = station("K1ABC");
            s.clock.server_says(T, 0.0);
            s.set.rules.tries = 2;
            (s.sequence.rules.tries, s.sequence.rules.keep_calling) = (2, false);
            s.set_sending(true, T);
            s.answer(T, &heard("CQ W9XYZ EN37"), T + 14_500);
            s.last_one = true;
            for i in 1..12 {
                let at = T + i * PERIOD_MS;
                s.tick(at + 100);
                if stops && i == 2 {
                    s.stop(at + 200);
                }
                s.tick(at + 13_000);
                s.heard(at, vec![], at + 14_000);
                assert!(i > 1 || s.switch.is_on());
            }
            assert!(!s.switch.is_on() && !s.last_one && s.sequence.step().is_none());
            assert_eq!(s.note.as_ref().unwrap().1, "Sending went off after this contact.");
            s.set_sending(true, T + 12 * PERIOD_MS);
            s.call_cq(T + 12 * PERIOD_MS);
            s.tick(T + 13 * PERIOD_MS + 100);
            assert!(s.switch.is_on());
        }
    }

    #[test]
    fn a_caller_is_announced_once() {
        let (mut s, _) = station("PA0BWL");
        let known = |call: &str| Entry { call: call.into(), band: s.set.band.clone(), began: T, ended: T, ..Entry::default() };
        s.log = Log::in_memory(vec![known("G4ABC")]);
        let calls = |s: &mut Station, n: i64, texts: &[&str]| {
            let at = T + n * PERIOD_MS;
            s.heard(at, texts.iter().map(|t| heard(t)).collect(), at + 14_000);
            std::mem::take(&mut s.events).into_iter().filter_map(|e| if let Event::Calls(c) = e { Some(c) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(calls(&mut s, 0, &["CQ K1ABC FN42", "K1ABC W9XYZ EN37"]), [""; 0]);
        // One sound for two callers, and none for one that is in the log.
        assert_eq!(calls(&mut s, 1, &["PA0BWL G4ABC IO91", "PA0BWL K1ABC FN42", "PA0BWL W9XYZ EN37"]), ["K1ABC"]);
        assert_eq!(calls(&mut s, 3, &["PA0BWL K1ABC FN42", "PA0BWL GM4ABC 73"]), [""; 0]);
        // After a long silence it is news again.
        assert_eq!(calls(&mut s, 60, &["PA0BWL K1ABC FN42"]), ["K1ABC"]);
        // This station called them, so an answer is no surprise.
        s.answer(T + 60 * PERIOD_MS, &heard("CQ KA1ABC FN42"), T + 61 * PERIOD_MS - 500);
        assert_eq!(calls(&mut s, 62, &["PA0BWL KA1ABC -11"]), [""; 0]);
        s.stop(T + 63 * PERIOD_MS);
        // But whoever answers a CQ is one.
        s.call_cq(T + 63 * PERIOD_MS);
        assert_eq!(calls(&mut s, 64, &["PA0BWL PA3XYZ AA11"]).len() + calls(&mut s, 65, &["PA0BWL PA3XYZ AA11"]).len(), 1);
        s.stop(T);
        s.set.bell.known = true;
        assert_eq!(calls(&mut s, 200, &["PA0BWL G4ABC IO91"]), ["G4ABC"]);
        s.recording = true;
        assert_eq!(calls(&mut s, 400, &["PA0BWL K1ABC FN42"]), [""; 0]);
    }

    /// Two stations that hear each other's messages, except those that are lost.
    fn minutes(a: &mut (Station, Ear), b: &mut (Station, Ear), periods: i64, lost: &[usize]) -> Vec<String> {
        let mut all = vec![];
        for p in 0..periods {
            let period = T + p * PERIOD_MS;
            for t in (0..PERIOD_MS).step_by(500) {
                a.0.tick(period + t);
                b.0.tick(period + t);
            }
            let mut said = |s: &(Station, Ear)| {
                let last = s.1.0.lock().unwrap().last().cloned().filter(|(at, _)| *at == period).map(|(_, t)| t);
                last.filter(|t| {
                    all.push(t.clone());
                    !lost.contains(&(all.len() - 1))
                })
            };
            let (from_a, from_b) = (said(a), said(b));
            a.0.heard(period, from_b.iter().map(|t| heard(t)).collect(), period + 14_300);
            b.0.heard(period, from_a.iter().map(|t| heard(t)).collect(), period + 14_300);
        }
        all
    }

    #[test]
    fn a_wrong_clock_keeps_sending_off() {
        let (mut s, ear) = station("K1ABC");
        s.call_cq(T - 1);
        s.set_sending(true, T);
        s.clock.server_says(T, 1.4);
        s.tick(T + 100);
        assert!(!s.switch.is_on() && ear.0.lock().unwrap().is_empty());
        s.set_sending(true, T + 200);
        assert!(!s.switch.is_on() && s.note.as_ref().unwrap().1.contains("clock"));
        s.clock.server_says(T + 300, 0.1);
        s.set_sending(true, T + 400);
        assert!(s.switch.is_on());
    }

    #[test]
    fn two_stations_make_a_contact() {
        for lost in [&[][..], &[1], &[2, 3], &[4], &[5], &[6]] {
            let (mut a, mut b) = (station("K1ABC"), station("W9XYZ"));
            a.0.set_sending(true, T);
            b.0.set_sending(true, T);
            a.0.call_cq(T - 1);
            b.0.answer(T - 2 * PERIOD_MS, &heard("CQ K1ABC FN42"), T);
            let all = minutes(&mut a, &mut b, 24, lost);
            println!("lost {lost:?}: {all:#?}");
            // Whoever called CQ goes on with that.
            for (s, step) in [(&a.0, Some(Step::Cq)), (&b.0, None)] {
                assert_eq!(s.log.entries.len(), 1, "{} with {lost:?} lost", s.set.call);
                assert_eq!((s.log.entries[0].sent.as_str(), s.log.entries[0].received.as_str()), ("-09", "-09"));
                assert_eq!(s.sequence.step(), step);
            }
        }
    }

    #[test]
    fn with_sending_off_nothing_goes_out() {
        let (mut s, ear) = station("PA0BWL");
        s.answer(T, &heard("CQ K1ABC FN42"), T);
        for t in (T..T + 300_000).step_by(100) {
            s.tick(t);
        }
        assert!(ear.0.lock().unwrap().is_empty() && s.on_air.is_none());
        assert_eq!(s.sequence.text().unwrap(), "K1ABC PA0BWL AA00");
        // Switched on in the middle of a period, it waits for the start of its own.
        s.set_sending(true, T + 303_000);
        for t in (T + 303_000..T + 330_000).step_by(100) {
            s.tick(t);
        }
        assert_eq!(*ear.0.lock().unwrap(), [(T + 315_000, "K1ABC PA0BWL AA00".to_string())]);
        assert_eq!(s.periods.back().unwrap().sent, ["K1ABC PA0BWL AA00"]);
        // Left alone it goes off.
        s.tick(T + 303_000 + ALONE_MS);
        assert!(!s.switch.is_on() && s.note.is_some());
    }

    #[test]
    fn a_recording_is_never_answered() {
        let (mut s, ear) = station("PA0BWL");
        s.new_source(true);
        s.set_sending(true, T);
        s.answer(T, &heard("CQ K1ABC FN42"), T);
        s.heard(T, vec![heard("PA0BWL K1ABC -03")], T);
        (0..600).for_each(|i| s.tick(T + i * 100));
        assert!(ear.0.lock().unwrap().is_empty() && s.log.entries.is_empty());
    }

    #[test]
    fn a_text_that_cannot_be_sent_stops_sending() {
        let (mut s, ear) = station("PA0BWL");
        s.sequence = Sequence::new("NOTACALLSIGN99", "AA00");
        s.set_sending(true, T);
        s.call_cq(T);
        (0..200).for_each(|i| s.tick(T + i * 100));
        assert!(ear.0.lock().unwrap().is_empty() && !s.switch.is_on());
        assert!(s.note.unwrap().1.contains("Sending is off"));
    }

    /// One expedition and three stations that want it, until everybody is in every log.
    #[test]
    fn an_expedition_and_its_callers() {
        let make = |call: &str, activity: Activity| {
            let mut c = Config { call: call.into(), locator: "AA00".into(), ..Config::default() };
            c.rules.activity = activity;
            (c.fox.at_once, c.fox.more_cqs) = (2, false);
            let ear = Ear::default();
            let mut s = Station::new(&c, Log::in_memory(vec![]), Box::new(ear.clone()));
            s.set_sending(true, T);
            (s, ear)
        };
        let mut fox = make("KH1/KH7Z", Activity::Fox);
        let mut hounds = ["PA0BWL", "K1ABC", "W9XYZ"].map(|c| make(c, Activity::Hound));
        fox.0.call_cq(T);
        hounds.iter_mut().for_each(|h| h.0.answer(T - 2 * PERIOD_MS, &heard("CQ KH1/KH7Z"), T));
        let last = |ear: &Ear, at: Ms| ear.0.lock().unwrap().last().filter(|(t, _)| *t == at).map(|(_, t)| t.clone());
        for p in 0..16 {
            let at = T + p * PERIOD_MS;
            run(&mut fox.0, at, at + PERIOD_MS);
            hounds.iter_mut().for_each(|h| run(&mut h.0, at, at + PERIOD_MS));
            let from_fox: Vec<Heard> = last(&fox.1, at).iter().flat_map(|t| t.split(" + ").map(heard).collect::<Vec<_>>()).collect();
            let from_hounds: Vec<Heard> = hounds.iter().filter_map(|h| last(&h.1, at)).map(|t| Heard { hz: 1500.0, ..heard(&t) }).collect();
            assert!(from_fox.is_empty() || from_hounds.is_empty(), "never at the same time");
            println!("{p}: {:?}", from_fox.iter().chain(&from_hounds).map(|h| &h.text).collect::<Vec<_>>());
            fox.0.heard(at, from_hounds.clone(), at + 14_300);
            for h in &mut hounds {
                h.0.heard(at, [from_fox.clone(), from_hounds.clone()].concat(), at + 14_300);
                assert!(h.0.periods.back().unwrap().heard.iter().all(|h| h.hz < 1000.0), "only the Fox is shown");
            }
            fox.0.fox.pick_some(5);
        }
        assert_eq!(fox.0.log.entries.len(), 3);
        assert!(fox.0.log.entries.iter().all(|e| e.activity == "Fox" && !e.received.is_empty()));
        assert!(fox.0.periods.iter().any(|p| p.sent.len() == 2));
        for (h, _) in &hounds {
            assert_eq!(h.log.entries.iter().map(|e| (e.call.as_str(), e.sent.as_str())).collect::<Vec<_>>(), [("KH1/KH7Z", "-09")]);
            assert_eq!(h.sequence.step(), None);
        }
        fox.0.set.dial = 14_074_000;
        fox.0.call_cq(T);
        assert!(!fox.0.fox.on, "never on the normal frequency");
        // Off means off, and who was in the line is forgotten.
        fox.0.stop(T);
        assert!(!fox.0.fox.on && fox.0.sends_next_at(T).is_none());
    }

    #[test]
    fn contacts_in_a_contest_are_counted() {
        let ear = Ear::default();
        let mut c = Config { call: "PA0BWL".into(), locator: "AA00".into(), ..Config::default() };
        c.rules.activity = Activity::Roundup;
        let mut s = Station::new(&c, Log::in_memory(vec![]), Box::new(ear.clone()));
        s.set_sending(true, T);
        for (i, call) in ["K1ABC", "W9XYZ"].iter().enumerate() {
            let at = T + i as Ms * 8 * PERIOD_MS;
            s.call_cq(at - 1);
            for (p, text) in ["", "579 MA", "", "RR73", "", ""].iter().enumerate() {
                let p = at + p as Ms * PERIOD_MS;
                run(&mut s, p, p + PERIOD_MS);
                s.heard(p, if text.is_empty() { vec![] } else { vec![heard(&format!("PA0BWL {call} {text}"))] }, p + 14_300);
            }
        }
        let all: Vec<String> = ear.0.lock().unwrap().iter().map(|(_, t)| t.clone()).collect();
        assert_eq!(all[..3], ["CQ RU PA0BWL AA00", "K1ABC PA0BWL R 549 0001", "K1ABC PA0BWL 73"]);
        assert_eq!(all[3..], ["CQ RU PA0BWL AA00", "W9XYZ PA0BWL R 549 0002", "W9XYZ PA0BWL 73"]);
        assert_eq!((s.sequence.number, s.score(T).contacts), (3, 2));
        let e = crate::log::read(&s.log.entries[1].adif("PA0BWL", "AA00")).remove(0);
        assert_eq!((e.activity.as_str(), e.exchange_sent.as_str(), e.exchange_received.as_str()), ("FT Roundup", "549 0002", "579 MA"));
        // The user wants to go on from another number, and then begins a new contest.
        c.numbers_more = 100;
        s.follow(&c);
        assert_eq!(s.sequence.number, 103);
        (c.numbers_more, c.contest_since) = (0, T + 100 * PERIOD_MS);
        s.follow(&c);
        assert_eq!((s.sequence.number, s.score(T).contacts, s.log.entries.len()), (1, 0, 2));
    }

    fn run(s: &mut Station, from: Ms, to: Ms) {
        (from..to).step_by(50).for_each(|t| s.tick(t));
    }

    #[test]
    fn a_contact_in_ft4() {
        let c = |call: &str| Config { call: call.into(), locator: "AA00".into(), mode: Mode::Ft4, ..Config::default() };
        let mut two = ["K1ABC", "W9XYZ"].map(|call| {
            let ear = Ear::default();
            (Station::new(&c(call), Log::in_memory(vec![]), Box::new(ear.clone())), ear)
        });
        two.iter_mut().for_each(|s| s.0.set_sending(true, T));
        two[0].0.call_cq(T - 1);
        two[1].0.answer(T - 15_000, &heard("CQ K1ABC FN42"), T);
        for p in (0..10).map(|p| T + p * 7_500) {
            two.iter_mut().for_each(|s| run(&mut s.0, p, p + 7_500));
            let said = two.each_ref().map(|s| s.1.0.lock().unwrap().iter().filter(|(at, _)| *at == p).map(|(_, t)| heard(t)).collect::<Vec<_>>());
            let [a, b] = said;
            two[0].0.heard(p, b, p + 6_800);
            two[1].0.heard(p, a, p + 6_800);
        }
        for (s, _) in &two {
            assert_eq!((s.log.entries.len(), s.log.entries[0].mode.as_str()), (1, "FT4"));
        }
    }

    #[test]
    fn a_contact_in_every_slow_mode() {
        for mode in Mode::ALL.into_iter().filter(|m| m.is_slow() && m.has_contacts()) {
            let c = |call: &str| Config { call: call.into(), locator: "AA00".into(), mode, ..Config::default() };
            for lost in [99, 1, 2, 3, 4] {
                let mut two = ["K1ABC", "W9XYZ"].map(|call| {
                    let ear = Ear::default();
                    (Station::new(&c(call), Log::in_memory(vec![]), Box::new(ear.clone())), ear)
                });
                two.iter_mut().for_each(|s| s.0.set_sending(true, T));
                two[0].0.call_cq(T - 1);
                two[1].0.answer(T - 2 * mode.period_ms(), &heard("CQ K1ABC FN42"), T);
                let mut n = 0;
                for p in (0..14).map(|p| T + p * mode.period_ms()) {
                    two.iter_mut().for_each(|s| (p..p + mode.period_ms()).step_by(500).for_each(|t| s.0.tick(t)));
                    let [a, b] = two.each_ref().map(|s| s.1.0.lock().unwrap().iter().filter(|(at, _)| *at == p).map(|(_, t)| heard(t)).collect::<Vec<_>>());
                    n += a.len() + b.len();
                    let gone = n == lost && !(a.is_empty() && b.is_empty());
                    let [a, b] = [a, b].map(|x| if gone { vec![] } else { x });
                    two[0].0.heard(p, b, p + mode.decode_at());
                    two[1].0.heard(p, a, p + mode.decode_at());
                }
                for (s, ear) in &two {
                    let all = ear.0.lock().unwrap();
                    assert_eq!(s.log.entries.len(), 1, "{mode:?} without {lost}: {all:?}");
                    assert_eq!(s.log.entries[0].sent, "-09");
                }
            }
        }
    }

    /// WSPR sends now and then, never without the switch, and never twice in a row.
    #[test]
    fn a_beacon() {
        let ear = Ear::default();
        let mut c = Config { call: "K1ABC".into(), locator: "FN42ab".into(), ..Config::default() };
        c.set_mode(Mode::Wspr);
        c.beacon.alone_min = 0;
        let mut s = Station::new(&c, Log::in_memory(vec![]), Box::new(ear.clone()));
        let period = Mode::Wspr.period_ms();
        let run = |s: &mut Station, from: i64, to: i64| (from * period..to * period).step_by(1000).for_each(|t| s.tick(T + t));
        run(&mut s, 0, 100);
        assert!(ear.0.lock().unwrap().is_empty(), "the switch is off");
        s.set_sending(true, T + 100 * period);
        // What the screen says is what happens.
        let next = s.sends_next_at(T + 100 * period).unwrap();
        run(&mut s, 100, 1100);
        let all = ear.0.lock().unwrap().clone();
        assert_eq!((all[0].0, all[0].1.as_str()), (next, "K1ABC FN42 37"));
        assert!((150..250).contains(&all.len()), "20 % of 1000 periods: {}", all.len());
        assert!(all.windows(2).all(|w| w[1].0 - w[0].0 >= 2 * period));
        assert!((LOWEST..=HIGHEST).contains(&s.send_hz()));
        // Now, because the user wants it.
        c.beacon.percent = 0;
        s.follow(&c);
        assert!(s.sends_next_at(T + 1100 * period).is_none());
        s.beacon_next = true;
        run(&mut s, 1100, 1110);
        assert_eq!(ear.0.lock().unwrap().len(), all.len() + 1);
        // Every second time with the whole locator.
        (c.beacon.percent, c.beacon.exact) = (50, true);
        s.follow(&c);
        run(&mut s, 1110, 1200);
        let texts: Vec<String> = ear.0.lock().unwrap()[all.len() + 1..].iter().map(|(_, t)| t.clone()).collect();
        assert!(texts.len() > 20 && texts.windows(2).all(|w| w[0] != w[1]) && texts.contains(&"<K1ABC> FN42AB 37".to_string()), "{texts:?}");
        // Nobody can be called, whatever is clicked.
        s.call_cq(T);
        s.call("W9XYZ", None, T);
        s.answer(T, &heard("CQ W9XYZ EN37"), T);
        assert!(s.sequence.step().is_none() && !s.say_once("TNX", T));
        // Alone for long enough.
        c.beacon.alone_min = 60;
        s.follow(&c);
        s.set_sending(true, T + 1200 * period);
        run(&mut s, 1200, 1229);
        assert!(s.switch.is_on());
        run(&mut s, 1229, 1235);
        assert!(!s.switch.is_on());
    }

    #[test]
    fn a_late_message_begins_in_the_middle() {
        let (mut s, ear) = station("PA0BWL");
        s.set_sending(true, T);
        run(&mut s, T, T + 2_000);
        // They were heard in the period before, so this one is ours.
        s.answer(T - PERIOD_MS, &heard("CQ K1ABC FN42"), T + 2_000);
        run(&mut s, T + 2_000, T + 14_000);
        assert_eq!(*ear.0.lock().unwrap(), [(T, "K1ABC PA0BWL AA00".to_string())]);
        // Too late now.
        let (mut s, ear) = station("PA0BWL");
        s.set_sending(true, T);
        s.answer(T - PERIOD_MS, &heard("CQ K1ABC FN42"), T + 5_000);
        run(&mut s, T + 5_000, T + 29_000);
        assert!(ear.0.lock().unwrap().is_empty());
    }

    #[test]
    fn a_text_goes_out_once_and_then_the_call_sign_in_morse() {
        let (mut s, ear) = station("PA0BWL");
        s.set.morse_after_bye = true;
        s.set.off_after_bye = false;
        s.set_sending(true, T);
        assert!(!s.say_once("this is much too long to send", T) && s.say_once("tnx bob 73 gl", T));
        run(&mut s, T, T + 40_000);
        assert_eq!(*ear.0.lock().unwrap(), [(T, "TNX BOB 73 GL".to_string())]);
        // Now a contact until the end, in the periods of ours.
        s.answer(T + PERIOD_MS, &heard("CQ K1ABC FN42"), T + 40_000);
        s.choose(Step::Bye, T + 40_000);
        run(&mut s, T + 60_000, T + 74_000);
        s.heard(T + 5 * PERIOD_MS, vec![], T + 89_500);
        run(&mut s, T + 90_000, T + 120_000);
        let all: Vec<String> = ear.0.lock().unwrap().iter().map(|(_, t)| t.clone()).collect();
        assert_eq!(all, ["TNX BOB 73 GL", "K1ABC PA0BWL 73", "PA0BWL"]);
    }

    #[test]
    fn sending_goes_off_after_the_goodbye_if_the_user_wants_that() {
        let (mut s, ear) = station("PA0BWL");
        s.set.off_after_bye = true;
        s.set_sending(true, T);
        s.answer(T - PERIOD_MS, &heard("CQ K1ABC FN42"), T);
        s.choose(Step::Bye, T);
        run(&mut s, T, T + 13_000);
        assert!(s.switch.is_on(), "the message has to finish first");
        run(&mut s, T + 13_000, T + 14_000);
        assert!(!s.switch.is_on() && ear.0.lock().unwrap().len() == 1);
    }

    #[test]
    fn another_message_now_or_next() {
        let (mut s, ear) = station("PA0BWL");
        s.set_sending(true, T);
        s.answer(T - PERIOD_MS, &heard("CQ K1ABC FN42"), T);
        run(&mut s, T, T + 1000);
        // Next leaves the message of now alone.
        s.choose(Step::RReport, T + 1000);
        run(&mut s, T + 1000, T + 2000);
        assert_eq!(ear.0.lock().unwrap().len(), 1);
        s.choose_now(Step::Bye, T + 2000);
        run(&mut s, T + 2000, T + 14_000);
        let all: Vec<String> = ear.0.lock().unwrap().iter().map(|(_, t)| t.clone()).collect();
        assert_eq!(all, ["K1ABC PA0BWL AA00", "K1ABC PA0BWL 73"]);
    }

    /// All that went out until now.
    fn said(ear: &Ear) -> Vec<(Ms, String)> {
        ear.0.lock().unwrap().iter().map(|(at, t)| ((at - T) / PERIOD_MS, t.clone())).collect()
    }

    /// Everything that happens in these milliseconds after T.
    fn ticks(s: &mut Station, from: Ms, to: Ms) {
        (from..to).step_by(50).for_each(|t| s.tick(T + t));
    }

    #[test]
    fn a_late_answer_waits_for_the_next_round() {
        // We call CQ in the first period. K1ABC answers in the second, and only the second look finds that. Here it is
        // ready at all possible moments: before our period begins, just after, and in the middle of it.
        for (ready, round) in [(14_700, 2), (15_300, 4), (15_800, 4), (17_000, 4), (18_900, 4), (24_000, 4), (28_500, 4)] {
            let (mut s, ear) = station("PA0BWL");
            s.set_sending(true, T - 1000);
            s.call_cq(T - 1000);
            ticks(&mut s, 0, 29_300);
            s.heard(T + PERIOD_MS, vec![heard("CQ G4ABC IO91")], T + 29_400);
            ticks(&mut s, 29_400, 15_000 + ready);
            assert_eq!(s.heard_late(T + PERIOD_MS, vec![heard("PA0BWL K1ABC FN42")], T + 15_000 + ready), 1);
            ticks(&mut s, 15_000 + ready, 44_400);
            s.heard(T + 3 * PERIOD_MS, vec![], T + 59_300);
            ticks(&mut s, 60_000, 74_000);
            let all = said(&ear);
            let mut wanted = vec![(0, "CQ PA0BWL AA00".to_string()), (2, "CQ PA0BWL AA00".into()), (4, "K1ABC PA0BWL -09".into())];
            wanted[1].1 = if round == 2 { "K1ABC PA0BWL -09".into() } else { wanted[1].1.clone() };
            assert_eq!(all, wanted, "ready after {ready} ms");
        }
    }

    #[test]
    fn nothing_starts_late_because_of_a_late_message() {
        // Somebody calls while nothing goes out, and the user clicks at once.
        let late = |s: &mut Station, text: &str, at: Ms| {
            s.heard(T, vec![heard("CQ G4ABC IO91")], T + 14_400);
            ticks(s, 14_400, at);
            assert_eq!(s.heard_late(T, vec![heard("CQ G4ABC IO91"), heard(text)], T + at), 1);
            s.periods[0].heard.iter().find(|h| h.late).unwrap().clone()
        };
        let (mut s, ear) = station("PA0BWL");
        s.set_sending(true, T);
        let h = late(&mut s, "CQ K1ABC FN42", 16_000);
        s.answer(T, &h, T + 17_000);
        ticks(&mut s, 17_000, 44_400);
        assert_eq!(said(&ear), []);
        ticks(&mut s, 44_400, 50_000);
        assert_eq!(said(&ear), [(3, "K1ABC PA0BWL AA00".into())]);

        // An ordinary message can still be answered a little late, as always.
        let (mut s, ear) = station("PA0BWL");
        s.set_sending(true, T);
        late(&mut s, "CQ K1ABC FN42", 16_000);
        s.answer(T, &heard("CQ G4ABC IO91"), T + 17_000);
        ticks(&mut s, 17_000, 18_000);
        assert_eq!(said(&ear), [(1, "G4ABC PA0BWL AA00".into())]);

        // In a contact: they repeat, and the next message is only found late. Sending is switched on just after that.
        let (mut s, ear) = station("PA0BWL");
        s.answer(T - 2 * PERIOD_MS, &heard("CQ K1ABC FN42"), T - 2 * PERIOD_MS + 100);
        late(&mut s, "PA0BWL K1ABC -07", 16_000);
        s.set_sending(true, T + 16_500);
        ticks(&mut s, 16_500, 44_000);
        assert_eq!(said(&ear), []);
        ticks(&mut s, 45_000, 50_000);
        assert_eq!(said(&ear).len(), 1);
    }

    #[test]
    fn a_late_message_takes_nothing_back() {
        let (mut s, _) = station("PA0BWL");
        s.set_sending(true, T);
        s.answer(T, &heard("CQ K1ABC FN42"), T + 14_500);
        s.heard(T + 2 * PERIOD_MS, vec![], T + 44_400);
        // They talk to somebody else. Only an ordinary message stops us for that.
        s.heard_late(T + 2 * PERIOD_MS, vec![heard("G4ABC K1ABC -03")], T + 46_000);
        assert!(s.sequence.with().is_some_and(|w| w.call == "K1ABC"));
        // From a period before the last one, it only joins the list.
        s.heard(T + 4 * PERIOD_MS, vec![], T + 74_400);
        s.heard_late(T + 2 * PERIOD_MS, vec![heard("PA0BWL K1ABC -07")], T + 74_500);
        assert_eq!(s.sequence.step(), Some(Step::Answer));
        assert_eq!(s.periods.iter().find(|p| p.at == T + 2 * PERIOD_MS).unwrap().heard.len(), 2);
        // The same after a change of band.
        s.heard(T + 6 * PERIOD_MS, vec![], T + 104_400);
        s.follow(&Config { band: "40m".into(), ..s.set.clone() });
        s.answer(T, &heard("CQ K1ABC FN42"), T + 104_450);
        s.heard_late(T + 6 * PERIOD_MS, vec![heard("PA0BWL K1ABC -07")], T + 104_500);
        assert_eq!(s.sequence.step(), Some(Step::Answer));
        // What is known already is not new, and nobody is told twice.
        let before = s.events.len();
        assert_eq!(s.heard_late(T + 6 * PERIOD_MS, vec![heard("PA0BWL K1ABC -07")], T + 104_600), 0);
        assert_eq!(s.heard_again(T + 6 * PERIOD_MS, vec![heard("PA0BWL K1ABC -07")]), 0);
        assert!(s.events[before..].iter().all(|e| matches!(e, Event::Heard { heard, .. } if heard.is_empty())));
    }

    #[test]
    fn a_tone_only_with_sending_on() {
        let (mut s, ear) = station("PA0BWL");
        s.tune(true, T);
        assert!(ear.0.lock().unwrap().is_empty() && s.on_air.is_none());
        s.set_sending(true, T);
        s.try_key(T);
        assert!(s.note.as_ref().unwrap().1.starts_with("Not tried"));
        s.tune(true, T);
        assert!(s.on_air.as_ref().is_some_and(|a| a.tuning) && ear.0.lock().unwrap().len() == 1);
        s.tune(false, T + 1000);
        assert!(s.on_air.is_none());
    }

    #[test]
    fn a_contact_waits_for_the_user_if_the_settings_say_so() {
        let (mut s, _) = station("PA0BWL");
        s.set.logging.ask = true;
        s.set.logging.power = "50".into();
        s.set_sending(true, T);
        s.answer(T - PERIOD_MS, &heard("CQ K1ABC FN42"), T);
        s.log_now(T);
        assert!(s.log.entries.is_empty());
        let e = s.to_log.clone().unwrap();
        assert_eq!((e.call.as_str(), e.power.as_str(), e.hz), ("K1ABC", "50", s.set.dial + 1500));
        s.put_in_log(e).unwrap();
        assert!(s.to_log.is_none() && matches!(s.events.last(), Some(Event::Logged(_))));
        // It is not new any more.
        s.heard(T, vec![heard("CQ K1ABC FN42"), heard("CQ JA1XYZ PM95")], T);
        let kinds = |i: usize| s.periods[0].heard[i].kinds.clone();
        assert_eq!(kinds(0), [Kind::Cq]);
        assert!(kinds(1).contains(&Kind::Country));
        assert_eq!(s.grid_of("JA1XYZ/P").as_deref(), Some("PM95"));
        assert_eq!(s.heard_again(T, vec![heard("CQ K1ABC FN42"), heard("CQ G4ABC IO91")]), 1);
        assert_eq!(s.periods[0].heard.len(), 3);
    }
}
