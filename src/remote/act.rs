//! Everything that somebody can do with the station from its screen, whether that is on this PC or on a remote.
//!
//! A remote can ask for what is in this list and for nothing else. The settings that belong to the station PC alone are
//! not in it: which radio, which sound, who the station is, and the remote control itself.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::wire::Stop;
use crate::config::{Config, LONGEST_TEXT, MOST_MACROS, MOST_PLACES};
use crate::contact::{Heard, Step};
use crate::contact::is_wanted;
use crate::decoder::{Decode, tones_of};
use crate::engine::Engine;
use crate::for_you::Said;
use crate::fox;
use crate::log::Entry;
use crate::mode::Mode;
use crate::places::{HIGHEST_HZ, bands};
use crate::time::Ms;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Act {
    Sending(bool),
    /// The contact, and what goes out.
    Stop,
    Answer { at: Ms, text: String, hz: f32, snr: f32, dt: f32, late: bool },
    /// The same, but not before the contact of now is done. None: not any more.
    Next(Option<Said>),
    CallCq,
    /// Another message of the contact, next or in the place of the one that just began.
    Choose { step: Step, at_once: bool },
    /// The report that they get.
    Report(i32),
    /// A text, once.
    Say(String),
    Call(String),
    Tune(bool),
    LastOne(bool),
    BeaconNext,
    /// The form for the log is filled in, or the contact stays out of it.
    Log(Option<Box<Entry>>),
    LogNow,
    Erase,
    /// The lines that are for the user.
    Empty,
    DecodeAgain,
    Forget,
    /// From a recording to the live sound.
    Live,
    Mode(Mode),
    Frequency(u64),
    FoxPick(usize),
    FoxTake { call: String, first: bool },
    FoxDrop(String),
    /// Settings, by their names in the settings file. Only some of them can be changed from a remote.
    Set(Map<String, Value>),
}

/// Settings of the station that a remote can change.
const SHARED: [&str; 20] = [
    "depth", "deeper", "look_near_hz", "send_level", "tune_level", "levels_by_band", "bands", "send_hz", "hold", "listen_hz", "rules", "beacon", "contest_since",
    "numbers_more", "paper", "fox", "hear_hounds", "ask_directed", "macros", "places",
];

/// Of these, the ones that change nothing of what goes out, or where. The list of frequencies is not one of them: a beacon
/// that hops takes the next one from it.
const HARMLESS: [&str; 6] = ["depth", "deeper", "look_near_hz", "listen_hz", "paper", "hear_hounds"];

/// The most characters in a field of the log. A comment can have the reports in it.
const LONGEST_FIELD: usize = 1000;
/// The same for a text that goes out, and for a call sign.
const LONGEST_SAID: usize = 34;

/// What a remote keeps of its own: how it looks, its language, its keys and its speaker.
const OWN: [&str; 24] = [
    "look", "size", "text_size", "language", "bell", "keys_send", "miles", "short_countries", "show_country", "period_lines", "newest_on_top", "first_list", "show_deep",
    "mark_call", "mark_grid", "marks", "fall", "fall_high", "site", "updates", "remote", "id", "name", "others",
];

/// What never leaves the station: keys, and what the other side has no use for.
const SECRET: [&str; 14] = ["proof_key", "station", "line", "remote", "others", "id", "telling", "radio", "updates", "recordings", "send_pc", "bell", "off_ppm", "off_hz"];

fn map(c: &Config) -> Map<String, Value> {
    match serde_json::to_value(c) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn from(m: Map<String, Value>) -> Option<Config> {
    let mut c: Config = serde_json::from_value(Value::Object(m)).ok()?;
    c.repair();
    Some(c)
}

/// What a remote gets to see of the settings.
pub fn for_a_remote(c: &Config) -> Map<String, Value> {
    let mut m = map(c);
    m.retain(|k, _| !SECRET.contains(&k.as_str()) && !OWN.contains(&k.as_str()));
    m
}

/// The settings on the screen of a remote: those of the station, with its own look, and with what it changed a moment ago.
pub fn on_the_remote(station: &Map<String, Value>, own: &Config, changed: impl Iterator<Item = Map<String, Value>>) -> Option<Config> {
    let mut m = map(&Config { id: own.id.clone(), ..Config::default() });
    m.extend(station.clone());
    changed.for_each(|c| m.extend(c));
    let own = map(own);
    OWN.iter().for_each(|k| drop(m.insert((*k).into(), own[*k].clone())));
    from(m)
}

/// Splits what somebody changed on a remote: for the station, and for the remote itself. The rest cannot be changed there.
pub fn split(old: &Config, new: &Config) -> (Map<String, Value>, Map<String, Value>) {
    let was = map(old);
    let changed = || map(new).into_iter().filter(|(k, v)| was.get(k) != Some(v));
    (changed().filter(|(k, _)| SHARED.contains(&k.as_str())).collect(), changed().filter(|(k, _)| OWN.contains(&k.as_str())).collect())
}

/// Takes over what a remote changed for itself.
pub fn keep_own(c: &mut Config, changed: &Map<String, Value>) {
    take(c, changed, &OWN);
}

fn take(c: &mut Config, changed: &Map<String, Value>, may: &[&str]) {
    let mut m = map(c);
    for (k, v) in changed.iter().filter(|(k, _)| may.contains(&k.as_str())) {
        m.insert(k.clone(), v.clone());
    }
    if let Some(new) = from(m) {
        *c = Config { visiting: c.visiting.clone(), ..new };
    }
}

/// Changes settings of the station for a remote. What belongs to the station alone stays, also where it shares a name with
/// something else.
fn set(c: &mut Config, changed: &Map<String, Value>) {
    let was = c.clone();
    take(c, changed, &SHARED);
    (c.beacon.alone_min, c.beacon.report) = (was.beacon.alone_min, was.beacon.report);
    c.fox.prove = was.fox.prove;
    let new = std::mem::replace(&mut c.bands, was.bands);
    for (band, b) in new {
        let there = c.bands.entry(band).or_default();
        (there.level, there.tune_level) = (b.level, b.tune_level);
    }
}

/// Whether every text in it is on one line, and not longer than this.
fn short(v: &Value, longest: usize) -> bool {
    match v {
        Value::String(t) => t.chars().count() <= longest && !t.chars().any(char::is_control),
        Value::Array(all) => all.iter().all(|v| short(v, longest)),
        Value::Object(m) => m.iter().all(|(k, v)| k.len() <= longest && short(v, longest)),
        _ => true,
    }
}

/// Whether somebody could have typed this in the settings of the station.
fn fits(c: &Config, changed: &Map<String, Value>) -> bool {
    let mut new = c.clone();
    take(&mut new, changed, &SHARED);
    let goes_out = |t: &str| tones_of(Mode::Ft8, &t.to_uppercase()).is_some();
    let has = |k: &str| changed.contains_key(k);
    changed.values().all(|v| short(v, LONGEST_TEXT))
        && (!has("macros") || new.macros.len() <= MOST_MACROS && new.macros.iter().all(|m| goes_out(m)))
        && (!has("places") || new.places.len() <= MOST_PLACES)
        && (!has("rules") || is_wanted(&new.rules.wanted))
        && (!has("fox") || fox::is_wanted(&new.fox.wanted) && (new.fox.text.is_empty() || goes_out(&new.fox.text)))
        && (!has("beacon") || new.beacon.bands.len() <= bands().count() && new.beacon.bands.iter().all(|b| bands().any(|k| k == b)))
        && (!has("bands") || new.bands.keys().all(|b| c.bands.contains_key(b) || bands().any(|k| k == b)))
        && (!has("numbers_more") || new.numbers_more.unsigned_abs() < 1_000_000)
}

impl Act {
    pub fn answer(at: Ms, h: &Heard) -> Act {
        Act::Answer { at, text: h.text.clone(), hz: h.hz, snr: h.snr, dt: h.dt, late: h.late }
    }

    /// What it stops, if that is what it is for.
    pub fn stops(&self) -> Option<Stop> {
        match self {
            Act::Stop => Some(Stop { contact: true, ..Stop::default() }),
            Act::Sending(false) => Some(Stop { sending: true, ..Stop::default() }),
            Act::Tune(false) => Some(Stop { tone: true, ..Stop::default() }),
            _ => None,
        }
    }

    /// Whether something else can go out because of it, now or later.
    pub fn starts(&self) -> bool {
        match self {
            Act::Stop | Act::Sending(false) | Act::Tune(false) | Act::LastOne(true) | Act::Next(None) => false,
            Act::Log(_) | Act::LogNow | Act::Erase | Act::Empty | Act::DecodeAgain | Act::Forget => false,
            Act::Set(m) => m.keys().any(|k| !HARMLESS.contains(&k.as_str())),
            // Also the end of a recording: nothing goes out while one plays.
            _ => true,
        }
    }

    /// Whether it wants to change a setting that belongs to the station PC alone.
    pub fn is_only_there(&self) -> bool {
        matches!(self, Act::Set(m) if m.keys().any(|k| !SHARED.contains(&k.as_str())))
    }

    /// Whether it is more, or longer, than what somebody can do or type at the station.
    pub fn is_too_much(&self, c: &Config, now: Ms) -> bool {
        let heard = |at: Ms, text: &String| (0..now + 86_400_000).contains(&at) && text.len() <= LONGEST_TEXT;
        let fine = match self {
            Act::Set(m) => fits(c, m),
            Act::Say(t) | Act::Call(t) | Act::FoxTake { call: t, .. } | Act::FoxDrop(t) => t.chars().count() <= LONGEST_SAID,
            Act::Answer { at, text, .. } | Act::Next(Some(Said { at, text, .. })) => heard(*at, text),
            Act::Frequency(hz) => *hz <= HIGHEST_HZ,
            Act::Log(Some(e)) => serde_json::to_value(e).is_ok_and(|e| short(&e, LONGEST_FIELD)),
            _ => true,
        };
        !fine
    }

    /// `may_send`: whether a click on a station may also turn sending on, if the settings want that.
    pub fn perform(self, e: &Arc<Engine>, now: Ms, may_send: bool) {
        // Without one of these the CQ might not have gone on after this contact, and that is not for a remote without the tick.
        if !may_send && matches!(self, Act::Next(None) | Act::Log(_) | Act::LogNow) {
            e.lock().sequence.no_more_cq();
        }
        match self {
            Act::Sending(on) => e.lock().set_sending(on, now),
            Act::Stop => e.lock().stop(now),
            Act::Answer { at, text, hz, snr, dt, late } => {
                let mode = e.config().mode;
                e.answer(at, &Heard { late, ..Heard::in_mode(Decode { text, dt, hz, snr }, mode) }, may_send);
            }
            Act::Next(None) => e.lock().next = None,
            Act::Next(Some(said)) => {
                let busy = |s: &crate::station::Station| !s.is_fox() && s.sequence.with().is_some();
                let mut s = e.lock();
                if busy(&s) {
                    return s.answer_after_this(said, now);
                }
                drop(s);
                e.answer(said.at, &said.heard(), may_send);
            }
            Act::CallCq => e.lock().call_cq(now),
            Act::Choose { step, at_once: true } => e.lock().choose_now(step, now),
            Act::Choose { step, .. } => e.lock().choose(step, now),
            Act::Report(db) => e.lock().sequence.set_report(db.clamp(-50, 50)),
            Act::Say(text) => _ = e.lock().say_once(&text, now),
            Act::Call(call) => e.lock().call(&call, None, now),
            Act::Tune(on) => {
                let mut s = e.lock();
                if on || s.on_air.as_ref().is_some_and(|a| a.tuning) {
                    s.tune(on, now);
                }
            }
            Act::LastOne(on) => e.lock().last_one = on,
            Act::BeaconNext => e.lock().send_beacon(),
            Act::Log(entry) => {
                let mut s = e.lock();
                s.to_log = None;
                if let Some(Err(why)) = entry.map(|entry| s.put_in_log(*entry)) {
                    s.say(now, format!("{why:#}."));
                }
            }
            Act::LogNow => e.lock().log_now(now),
            Act::Erase => e.lock().erase(),
            Act::Empty => e.lock().for_you.lines.clear(),
            Act::DecodeAgain => e.decode_again(),
            Act::Forget => e.forget(),
            Act::Live => e.back_to_live(),
            Act::Mode(m) => e.choose_mode(m),
            Act::Frequency(hz) => e.choose_frequency(hz),
            Act::FoxPick(n) => e.lock().fox_pick(n, now),
            Act::FoxTake { call, first } => {
                e.lock().fox_take(&call, first, now);
            }
            Act::FoxDrop(call) => e.lock().fox.drop(&call),
            Act::Set(m) => e.change(|c| set(c, &m)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Band, SendTo};
    use crate::remote::Remote;

    /// Rule 1, and what belongs to the station PC alone.
    #[test]
    fn a_remote_changes_only_what_it_may() {
        let mut was = Config { call: "PA0BWL".into(), locator: "AA00aa".into(), ..Config::default() };
        was.repair();
        let mut wanted = was.clone();
        wanted.remote.allow = true;
        wanted.remote.may_send = true;
        wanted.remote.silence_s = 60;
        wanted.remote.remotes.push(Remote::default());
        (wanted.call, wanted.locator, wanted.operator) = ("K1ABC".into(), "FN42".into(), "W9XYZ".into());
        (wanted.send_to, wanted.play_device, wanted.device) = (SendTo::Files, "Speakers".into(), "Microphone".into());
        wanted.radio.model = 1;
        (wanted.alone_min, wanted.off_after_bye, wanted.click_sends) = (0, true, true);
        (wanted.beacon.alone_min, wanted.beacon.report) = (0, true);
        wanted.fox.prove = true;
        (wanted.telling.accept, wanted.spots) = (true, true);
        wanted.bands.insert("20m".into(), Band { offset: 5, antenna: "none".into(), ..Band::default() });
        let mut c = was.clone();
        set(&mut c, &map(&wanted));
        c.bands.clear();
        assert_eq!(c, was);

        // These it may.
        wanted.set_level(0.3);
        wanted.levels_by_band = true;
        wanted.set_level(0.4);
        (wanted.beacon.percent, wanted.rules.tries, wanted.fox.at_once, wanted.deeper) = (50, 3, 4, true);
        set(&mut c, &map(&wanted));
        assert_eq!((c.level(), c.bands["20m"].offset, c.bands["20m"].antenna.as_str()), (0.4, 0, ""));
        assert_eq!((c.beacon.percent, c.rules.tries, c.fox.at_once, c.deeper), (50, 3, 4, true));
        assert_eq!((c.remote.clone(), c.call.as_str()), (was.remote, "PA0BWL"));
    }

    #[test]
    fn what_the_program_has_itself_is_never_too_much() {
        let c = Config::default();
        let all = map(&c).into_iter().filter(|(k, _)| SHARED.contains(&k.as_str())).collect();
        assert!(!Act::Set(all).is_too_much(&c, 1));
        // An older list of bands may have more in it, and the loudness of the others still changes.
        let mut old = c.clone();
        old.bands.insert("90m".into(), Band::default());
        old.bands.insert("20m".into(), Band { level: Some(0.2), ..Band::default() });
        let bands = Act::Set(map(&old).into_iter().filter(|(k, _)| k == "bands").collect());
        assert!(bands.is_too_much(&c, 1) && !bands.is_too_much(&old, 1));
    }

    #[test]
    fn every_setting_has_one_place() {
        let all = map(&Config::default());
        for k in SHARED.iter().chain(&OWN).chain(&SECRET) {
            assert!(all.contains_key(*k), "{k} is no setting");
        }
        assert!(HARMLESS.iter().all(|k| SHARED.contains(k)) && !SHARED.iter().any(|k| OWN.contains(k) || SECRET.contains(k)));
        let c = Config { proof_key: "secret".into(), ..Config::default() };
        assert!(!serde_json::to_string(&for_a_remote(&c)).unwrap().contains("secret"));
    }

    #[test]
    fn a_remote_keeps_its_own_look() {
        let station = Config { call: "PA0BWL".into(), text_size: 28.0, send_hz: 700.0, ..Config::default() };
        let own = Config { call: "K1ABC".into(), text_size: 12.0, ..Config::default() };
        let mut new = on_the_remote(&for_a_remote(&station), &own, std::iter::empty()).unwrap();
        assert_eq!((new.call.as_str(), new.text_size, new.send_hz, &new.id), ("PA0BWL", 12.0, 700.0, &own.id));
        let old = new.clone();
        (new.text_size, new.send_hz, new.call, new.send_to) = (13.0, 800.0, "W9XYZ".into(), SendTo::Device);
        let (theirs, mine) = split(&old, &new);
        assert_eq!((theirs.keys().collect::<Vec<_>>(), mine.keys().collect::<Vec<_>>()), (vec![&"send_hz".to_string()], vec![&"text_size".to_string()]));
        let new = on_the_remote(&for_a_remote(&station), &own, std::iter::once(theirs)).unwrap();
        assert_eq!(new.send_hz, 800.0);
    }
}
