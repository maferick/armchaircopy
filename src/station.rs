//! What is going on: everything that was heard, the contact in progress, the switch for sending and the
//! log. The time is always passed in, so that tests can play whole contacts in a moment.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use crate::clock::{ClockCheck, Verdict};
use crate::config::Config;
use crate::contact::{Heard, News, Sequence, Step};
use crate::country::Countries;
use crate::decoder::tones_of;
use crate::log::{Entry, Log};
use crate::message::{Message, Says, base, is_grid, report, text_is_for};
use crate::mode::Mode;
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
/// From the click to the tone.
const SOON_MS: Ms = 300;

/// One period on the screen.
pub struct Period {
    pub at: Ms,
    pub mode: Mode,
    pub heard: Vec<Heard>,
    /// What this station sent in it.
    pub sent: Option<String>,
}

/// What goes out at this moment.
#[derive(Clone, Debug, PartialEq)]
pub struct OnAir {
    pub what: String,
    pub since: Ms,
    pub until: Ms,
    pub tuning: bool,
}

/// Something that others want to know: programs on the network, the text file, and the reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Heard { period: Ms, mode: Mode, heard: Vec<Heard>, recording: bool },
    Sent { at: Ms, mode: Mode, text: String },
    Logged(Box<Entry>),
    Erased,
}

pub struct Station {
    /// The settings that it works with.
    pub set: Config,
    pub periods: VecDeque<Period>,
    pub waterfall: Waterfall,
    /// Loudest sample of about the last second, in dB below the most there can be.
    pub level_db: Option<f32>,
    /// Why there is no sound.
    pub trouble: Option<String>,
    /// The sound is an old recording, so nothing in it can be answered.
    pub recording: bool,
    pub clock: ClockCheck,
    pub sequence: Sequence,
    /// A text of the user, that goes out once instead of the next message.
    pub free: Option<String>,
    pub switch: Switch,
    /// False while another program asks for something: that does not count as somebody being there.
    pub by_hand: bool,
    pub output: Box<dyn Output>,
    pub log: Log,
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
    decoded: Option<Ms>,
    looked: Option<Ms>,
    pub on_air: Option<OnAir>,
    /// The last period of ours, and when the call sign last went out in Morse.
    last_sent: Option<Ms>,
    morse_at: Option<Ms>,
    morse_due: bool,
    /// Sending goes off then.
    off_at: Option<Ms>,
}

impl Station {
    pub fn new(c: &Config, log: Log, output: Box<dyn Output>) -> Station {
        let countries = Arc::new(Countries::ours());
        let mut s = Station {
            set: c.clone(),
            periods: VecDeque::new(),
            waterfall: Waterfall::default(),
            level_db: None,
            trouble: None,
            recording: false,
            clock: ClockCheck::default(),
            sequence: Sequence::new(&c.call, c.here()),
            free: None,
            switch: Switch::default(),
            by_hand: true,
            output,
            worked: Worked::new(&log.entries, &countries, c.counting),
            countries,
            log,
            to_log: None,
            lotw: HashMap::new(),
            painted: HashMap::new(),
            note: None,
            events: vec![],
            decoded: None,
            looked: None,
            on_air: None,
            last_sent: None,
            morse_at: None,
            morse_due: false,
            off_at: None,
        };
        s.follow(c);
        s
    }

    /// The settings changed. Another call sign or locator ends the contact, because it was made with the old one.
    pub fn follow(&mut self, c: &Config) {
        let old = std::mem::replace(&mut self.set, c.clone());
        if (&old.call, old.here().get(..4)) != (&c.call, c.here().get(..4)) {
            self.sequence = Sequence::new(&c.call, c.here());
            self.set_sending(false, 0);
        }
        // Another band or mode is another contact, and the log must not say the wrong one.
        if (&old.band, old.mode) != (&c.band, c.mode) {
            self.halt();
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
        self.switch.alone_ms = if c.alone_min == 0 { Ms::MAX } else { c.alone_min as Ms * 60_000 };
    }

    /// The log or the list of countries is another one now.
    pub fn compare_again(&mut self) {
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
                self.periods.insert(i, Period { at, mode, heard: vec![], sent: None });
                i
            }
        };
        &mut self.periods[i]
    }

    /// The decoder is ready with a period.
    pub fn heard(&mut self, at: Ms, mut heard: Vec<Heard>, now: Ms) {
        heard.iter_mut().for_each(|h| self.look_up(h));
        if !self.recording {
            self.decoded = Some(at);
            self.clock.heard(at, heard.iter().map(|h| (&h.message, h.dt)));
            for news in self.sequence.heard(&heard, at) {
                self.on_news(news, now);
            }
        }
        self.events.push(Event::Heard { period: at, mode: self.set.mode, heard: heard.clone(), recording: self.recording });
        self.period(at).heard = heard;
        while self.periods.front().is_some_and(|p| p.at < at - KEEP_MS) {
            self.periods.pop_front();
        }
    }

    /// The same period was decoded once more. Only the list changes: the answer went out already. Gives how
    /// many messages are new.
    pub fn heard_again(&mut self, at: Ms, heard: Vec<Heard>) -> usize {
        let known: Vec<String> = self.period(at).heard.iter().map(|h| h.text.clone()).collect();
        let mut new: Vec<Heard> = heard.into_iter().filter(|h| !known.contains(&h.text)).collect();
        new.iter_mut().for_each(|h| self.look_up(h));
        self.events.push(Event::Heard { period: at, mode: self.set.mode, heard: new.clone(), recording: self.recording });
        let n = new.len();
        let all = &mut self.period(at).heard;
        all.extend(new);
        all.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        n
    }

    /// Clears the list of messages.
    pub fn erase(&mut self) {
        self.periods.clear();
        self.events.push(Event::Erased);
    }

    fn on_news(&mut self, news: News, now: Ms) {
        let text = match news {
            News::Complete(c) => {
                let entry = self.fill_in(Entry::of(&c, &self.set.band, self.set.mode, self.set.dial + self.set.send_hz as u64));
                if self.set.logging.ask {
                    self.to_log = Some(entry);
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
            News::Busy { call, with } => format!("{call} is in contact with {with}. Stopped calling; try again when they are ready."),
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
        e
    }

    pub fn put_in_log(&mut self, e: Entry) -> anyhow::Result<()> {
        self.to_log = None;
        self.log.add(e.clone(), &self.set.call, self.set.here())?;
        self.worked.add(&e, &self.countries);
        self.events.push(Event::Logged(Box::new(e)));
        Ok(())
    }

    /// Puts the contact of now in the log, though it is not complete.
    pub fn log_now(&mut self, now: Ms) {
        if let Some(c) = self.sequence.complete_now(now) {
            self.to_log = Some(self.fill_in(Entry::of(&c, &self.set.band, self.set.mode, self.set.dial + self.set.send_hz as u64)));
        }
    }

    /// Call this often. Sends what is due, once in every period.
    pub fn tick(&mut self, now: Ms) {
        if self.switch.left_alone(now) {
            self.set_sending(false, now);
            self.say(now, format!("Sending went off: nobody used the program for {} minutes.", self.set.alone_min));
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
        // The answer may still change with what was heard in the period before.
        let ready = self.decoded.is_none_or(|d| d >= period - mode.period_ms());
        if !ready && now - period < WAIT_MS {
            return;
        }
        self.looked = Some(period);
        let Some(what) = self.due(period, now).filter(|_| !self.recording) else { return };
        let begins = period + mode.starts_ms();
        match send(&self.switch, self.output.as_mut(), now, begins, &what, self.set.send_hz, self.set.level()) {
            Ok(false) => {}
            Ok(true) => self.went_out(what, period, begins),
            Err(e) => {
                self.set_sending(false, now);
                self.say(now, format!("Sending is off, because it failed: {e:#}."));
            }
        }
    }

    /// What has to go out in this period.
    fn due(&self, period: Ms, now: Ms) -> Option<What> {
        let mode = self.set.mode;
        let ours = |even: bool| mode.is_even(period) == even;
        if let Some(text) = &self.free
            && self.sequence.even().or(self.last_sent.map(|p| mode.is_even(p))).is_none_or(ours)
        {
            return Some(What::Message(mode, text.clone()));
        }
        if let Some(text) = self.sequence.to_send(period) {
            return Some(What::Message(mode, text));
        }
        let last = self.last_sent.filter(|p| ours(mode.is_even(*p)))?;
        let every = self.set.morse_every_min as Ms * 60_000;
        let again = every > 0 && self.morse_at.is_none_or(|m| last > m && now - m >= every);
        (self.morse_due || again).then(|| What::Morse(self.set.call.clone()))
    }

    fn went_out(&mut self, what: What, period: Ms, begins: Ms) {
        let mode = self.set.mode;
        let on_air = |what: String, seconds: f64| OnAir { what, since: begins, until: begins + (seconds * 1000.0) as Ms, tuning: false };
        match what {
            What::Message(_, text) => {
                self.on_air = Some(on_air(text.clone(), mode.lasts_s()));
                if self.free.take_if(|f| *f == text).is_none() {
                    if self.sequence.step().is_some_and(|s| s >= Step::RogerBye) {
                        self.morse_due = self.set.morse_after_bye;
                        self.off_at = self.on_air.as_ref().map(|a| a.until).filter(|_| self.set.off_after_bye);
                    }
                    self.sequence.sent();
                }
                self.last_sent = Some(period);
                self.period(period).sent = Some(text.clone());
                self.events.push(Event::Sent { at: period, mode, text });
            }
            What::Morse(text) => {
                // At 25 words a minute, a call sign takes less than this.
                self.on_air = Some(on_air(format!("{text} in Morse"), (text.len() as f64 * 0.95).min(mode.lasts_s())));
                (self.morse_due, self.morse_at) = (false, Some(period));
            }
            What::Tone(_) => {}
        }
    }

    fn touched(&mut self, now: Ms) {
        if self.by_hand {
            self.switch.touched(now);
        }
    }

    /// The user wants something now. A message can still begin in this period, if it is ours.
    fn now_please(&mut self, now: Ms) {
        self.touched(now);
        self.looked = None;
    }

    /// Starts to answer the station that sent this message.
    pub fn answer(&mut self, at: Ms, h: &Heard, now: Ms) {
        self.now_please(now);
        if self.sequence.answer(h, at) {
            self.free = None;
        } else {
            self.say(now, "There is no call sign to answer in that message.");
        }
    }

    /// Calls a station that the user typed.
    pub fn call(&mut self, call: &str, grid: Option<String>, now: Ms) {
        self.now_please(now);
        let grid = grid.or_else(|| self.grid_of(call));
        let even = self.next_turn(now);
        self.sequence.call(call, grid, self.set.listen_hz, now, even);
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
        self.now_please(now);
        self.free = None;
        let even = self.next_turn(now);
        self.sequence.call_cq(even);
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
        let fits = tones_of(self.set.mode, &text).is_some();
        if fits {
            self.now_please(now);
            self.free = Some(text);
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

    fn halt(&mut self) {
        self.sequence.stop();
        self.output.stop();
        (self.free, self.on_air, self.off_at, self.morse_due) = (None, None, None, false);
    }

    /// Stops the contact, and what goes out.
    pub fn stop(&mut self, now: Ms) {
        self.touched(now);
        self.halt();
    }

    /// A steady tone for a few seconds, to tune an antenna with. Only when sending is on.
    pub fn tune(&mut self, on: bool, now: Ms) {
        self.switch.touched(now);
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
        match self.clock.verdict(now) {
            Verdict::Off(_) => Some("the clock of this PC is wrong".into()),
            _ => self.output.trouble(),
        }
    }

    /// Going on can fail, and then the note says why. Going off also stops a message halfway.
    pub fn set_sending(&mut self, on: bool, now: Ms) {
        if on && let Some(why) = self.why_not(now) {
            self.say(now, format!("Sending stays off: {why}."));
            return;
        }
        self.switch.set(on, now);
        if on {
            self.looked = None;
        } else {
            self.output.stop();
            (self.on_air, self.off_at) = (None, None);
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
        if recording {
            self.sequence.stop();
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
            for s in [&a.0, &b.0] {
                assert_eq!(s.log.entries.len(), 1, "{} with {lost:?} lost", s.set.call);
                assert_eq!((s.log.entries[0].sent.as_str(), s.log.entries[0].received.as_str()), ("-09", "-09"));
                assert_eq!(s.sequence.step(), None);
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
        assert_eq!(s.periods.back().unwrap().sent.as_deref(), Some("K1ABC PA0BWL AA00"));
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
        let (mut s, ear) = station("NOTACALLSIGN99");
        s.set_sending(true, T);
        s.call_cq(T);
        (0..200).for_each(|i| s.tick(T + i * 100));
        assert!(ear.0.lock().unwrap().is_empty() && !s.switch.is_on());
        assert!(s.note.unwrap().1.contains("Sending is off"));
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
