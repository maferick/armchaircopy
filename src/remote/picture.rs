//! What the station shows, cut into pieces with a name, so that only what changed has to go over the line. On the remote
//! it becomes the same screen again.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::act;
use crate::config::Config;
use crate::contact::Heard;
use crate::decoder::Decode;
use crate::for_you;
use crate::history::Attempt;
use crate::log::Entry;
use crate::mode::Mode;
use crate::radio::RadioView;
use crate::station::{Period, Station};
use crate::time::Ms;
use crate::waterfall::{BINS, ROWS, Row};
use crate::worked::Kind;

/// Pieces with their names. Null: it is gone.
pub type Pieces = Map<String, Value>;

/// What the station's own screen gets from the program and not from the [`Station`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Around {
    /// Where the sound of a message goes, and whether others can hear it.
    pub output: String,
    pub on_air: bool,
    pub radio: Option<RadioView>,
    pub listening: bool,
    pub busy: bool,
}

/// One message: text, frequency, strength, time, late, and what it is marked for.
type Line = (String, f32, f32, f32, bool, Vec<Kind>);

#[derive(Serialize, Deserialize)]
struct Lines {
    mode: Mode,
    heard: Vec<Line>,
    sent: Vec<String>,
}

fn value(v: &impl Serialize) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}

fn hash(p: &Period) -> u64 {
    let mut h = DefaultHasher::new();
    (p.mode, &p.sent).hash(&mut h);
    for x in &p.heard {
        (&x.text, x.hz.to_bits(), x.late, &x.kinds).hash(&mut h);
    }
    h.finish()
}

/// What the other side has already.
#[derive(Default)]
pub struct Sent {
    small: Pieces,
    periods: BTreeMap<Ms, u64>,
    /// The lines that are for the user, by their numbers.
    lines: BTreeSet<u64>,
    entries: Option<(usize, Option<Entry>)>,
    size: (usize, u64),
    tries: HashMap<i64, u64>,
    changes: Option<u64>,
    /// The last row of the waterfall that went over, by its number, and the oldest one.
    row: Option<u64>,
    oldest: u64,
}

/// The log and the list of contacts, the newest first when it is a long one.
#[derive(Serialize, Deserialize)]
pub enum Books {
    /// These go before the ones that are there. `anew`: after throwing those away.
    Before { anew: bool, entries: Vec<Entry> },
    After(Vec<Entry>),
    Tries { new: Vec<Attempt>, gone: Vec<i64> },
}

/// One that could not be written in the file has no number there.
fn key(a: &Attempt) -> i64 {
    if a.id == 0 { -a.began } else { a.id }
}

/// So many contacts in one message.
const PART: usize = 200;

impl Sent {
    /// What changed, without the messages of the periods.
    pub fn small(&mut self, s: &Station, c: &Config, around: &Around, done: u64, now: Ms) -> Pieces {
        let mut all = Pieces::new();
        for (k, v) in act::for_a_remote(c) {
            all.insert(format!("set {k}"), v);
        }
        let rest = [
            ("sequence", value(&s.sequence)),
            ("fox", value(&s.fox)),
            ("trouble", value(&s.trouble)),
            ("recording", value(&s.recording)),
            ("clock", value(&s.clock.fast(now))),
            ("proof", value(&s.proof)),
            ("next", value(&s.next)),
            ("waiting since", value(&s.for_you.since)),
            ("free", value(&s.free)),
            ("last one", value(&s.last_one)),
            ("beacon next", value(&s.beacon_next)),
            ("to log", value(&s.to_log)),
            ("note", value(&s.note)),
            ("second", value(&s.second)),
            ("last sent", value(&(s.last_sent, s.sent_hz))),
            ("painted", value(&s.painted)),
            ("around", value(around)),
            // The last command that all of this comes after.
            ("done", value(&done)),
        ];
        all.extend(rest.map(|(k, v)| (k.to_string(), v)));
        let changed = all.iter().filter(|(k, v)| self.small.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        self.small = all;
        changed
    }

    /// The newest periods that changed, at most so many.
    pub fn periods(&mut self, s: &Station, most: usize) -> Pieces {
        let mut out = Pieces::new();
        let there: BTreeMap<Ms, &Period> = s.periods.iter().map(|p| (p.at, p)).collect();
        self.periods.retain(|at, _| {
            let still = there.contains_key(at);
            if !still {
                out.insert(at.to_string(), Value::Null);
            }
            still
        });
        for (at, p) in there.iter().rev() {
            let h = hash(p);
            if self.periods.get(at) != Some(&h) {
                self.periods.insert(*at, h);
                let heard = p.heard.iter().map(|h| (h.text.clone(), h.hz, h.snr, h.dt, h.late, h.kinds.clone())).collect();
                out.insert(at.to_string(), value(&Lines { mode: p.mode, heard, sent: p.sent.clone() }));
                if out.len() >= most {
                    break;
                }
            }
        }
        out
    }

    /// The lines that are for the user: the newest ones that are not there yet, at most so many, and which are gone.
    pub fn for_you(&mut self, s: &Station, most: usize) -> Pieces {
        let mut out = Pieces::new();
        let there: BTreeSet<u64> = s.for_you.lines.iter().map(|l| l.number).collect();
        for n in self.lines.difference(&there) {
            out.insert(format!("{LINE}{n}"), Value::Null);
        }
        self.lines.retain(|n| there.contains(n));
        for l in s.for_you.lines.iter().rev().filter(|l| !self.lines.contains(&l.number)).take(most) {
            out.insert(format!("{LINE}{}", l.number), value(l));
        }
        self.lines.extend(out.values().filter_map(|v| v.get("number")?.as_u64()));
        out
    }

    /// The next part of the log and the contacts, if the other side does not have everything.
    pub fn books(&mut self, s: &Station) -> Option<Books> {
        let all = &s.log.entries;
        if self.entries.is_none() || self.size != s.log.size() {
            let had = self.size.0;
            // Only longer at the end, as after every contact. Otherwise somebody changed more.
            let (left, last) = self.entries.take().unwrap_or((usize::MAX, None));
            self.size = s.log.size();
            let grew = left != usize::MAX && all.len() >= had && (had == 0 || all.get(had - 1) == last.as_ref());
            if grew {
                self.entries = Some((left, all.last().cloned()));
                if all.len() > had {
                    return Some(Books::After(all[had..].to_vec()));
                }
            } else {
                let from = all.len().saturating_sub(PART);
                self.entries = Some((from, all.last().cloned()));
                return Some(Books::Before { anew: true, entries: all[from..].to_vec() });
            }
        }
        if let Some((left, _)) = self.entries.as_mut().filter(|(left, _)| *left > 0) {
            let to = std::mem::replace(left, left.saturating_sub(PART));
            return Some(Books::Before { anew: false, entries: all[*left..to].to_vec() });
        }
        if self.changes != Some(s.history.changes) {
            let hash = |a: &Attempt| {
                let mut h = DefaultHasher::new();
                (a.ended, a.times, a.received, a.complete, a.logged, a.messages.len(), &a.call).hash(&mut h);
                h.finish()
            };
            let there: HashMap<i64, u64> = s.history.all.iter().map(|a| (key(a), hash(a))).collect();
            let gone: Vec<i64> = self.tries.keys().filter(|id| !there.contains_key(id)).copied().collect();
            self.tries.retain(|id, _| there.contains_key(id));
            let changed = |a: &&Attempt| self.tries.get(&key(a)) != there.get(&key(a));
            let new: Vec<Attempt> = s.history.all.iter().rev().filter(changed).take(PART).cloned().collect();
            self.tries.extend(new.iter().map(|a| (key(a), there[&key(a)])));
            if new.len() < PART {
                self.changes = Some(s.history.changes);
            }
            if !new.is_empty() || !gone.is_empty() {
                return Some(Books::Tries { new, gone });
            }
        }
        None
    }

    /// New rows of the waterfall. `behind`: the line cannot keep up, so what is old is left out.
    pub fn rows(&mut self, s: &Station, behind: bool) -> Option<Vec<u8>> {
        let w = &s.waterfall;
        let first = w.made - w.rows.len() as u64;
        // The other side begins with a few seconds, and gets what is older when there is time for it.
        let begins = w.made.saturating_sub(FEW).max(first);
        let from = match self.row {
            None => {
                self.oldest = begins;
                begins
            }
            Some(n) => n.clamp(first, w.made),
        };
        self.row = Some(w.made);
        let from = if behind { from.max(w.made.saturating_sub(1)) } else { from };
        rows(w.rows.iter().skip((from - first) as usize), false)
    }

    /// The rows from before the oldest one that the other side has.
    pub fn older_rows(&mut self, s: &Station) -> Option<Vec<u8>> {
        let w = &s.waterfall;
        let first = w.made - w.rows.len() as u64;
        let to = self.row.and(Some(self.oldest)).filter(|o| *o > first)?;
        self.oldest = to.saturating_sub(FEW).max(first);
        rows(w.rows.iter().skip((self.oldest - first) as usize).take((to - self.oldest) as usize), true)
    }
}

const FEW: u64 = 60;
const LINE: &str = "line ";

/// The strength in 32 steps, which nobody can see from 256 in colours, and which is much smaller.
fn rows<'a>(all: impl Iterator<Item = &'a Row>, older: bool) -> Option<Vec<u8>> {
    let mut b = vec![older as u8];
    for r in all {
        b.extend(r.at.to_le_bytes());
        b.extend(r.levels.iter().map(|l| l >> 3));
    }
    (b.len() > 1).then(|| super::wire::squeeze(&b))
}

/// Whether these come before the others, and the rows.
pub fn read_rows(b: &[u8]) -> Option<(bool, Vec<Row>)> {
    let b = super::wire::unsqueeze(b)?;
    let (older, b) = b.split_first()?;
    let row = |r: &[u8]| Some(Row { at: Ms::from_le_bytes(r[..8].try_into().ok()?), levels: r[8..].iter().map(|l| l << 3 | l >> 2).collect() });
    Some((*older == 1, b.as_chunks::<{ 8 + BINS }>().0.iter().filter_map(|r| row(r)).collect()))
}

/// Puts rows in the waterfall of the remote.
pub fn add_rows(s: &mut Station, (older, rows): (bool, Vec<Row>)) {
    let w = &mut s.waterfall;
    if older {
        rows.into_iter().rev().take(ROWS.saturating_sub(w.rows.len())).for_each(|r| w.rows.push_front(r));
    } else {
        w.made += rows.len() as u64;
        w.rows.extend(rows);
        let most = w.rows.len().saturating_sub(ROWS);
        w.rows.drain(..most);
    }
    w.made = w.made.max(w.rows.len() as u64);
}

/// Puts pieces of the picture in the station of the remote. Gives the settings that changed, what is around it, and the
/// last command that it comes after.
#[derive(Default)]
pub struct Got {
    pub settings: Pieces,
    pub around: Option<Around>,
    pub done: Option<u64>,
}

pub fn show(s: &mut Station, pieces: Pieces) -> Got {
    let mut got = Got::default();
    fn put<T: for<'a> Deserialize<'a>>(to: &mut T, v: Value) {
        if let Ok(v) = serde_json::from_value(v) {
            *to = v;
        }
    }
    for (k, v) in pieces {
        if let Some(k) = k.strip_prefix("set ") {
            got.settings.insert(k.into(), v);
            continue;
        }
        if let Some(n) = k.strip_prefix(LINE).and_then(|n| n.parse::<u64>().ok()) {
            s.for_you.lines.retain(|l| l.number != n);
            if let Ok(l) = serde_json::from_value::<for_you::Line>(v) {
                s.for_you.put(l);
            }
            continue;
        }
        if let Ok(at) = k.parse::<Ms>() {
            let i = s.periods.partition_point(|p| p.at < at);
            if s.periods.get(i).is_some_and(|p| p.at == at) {
                s.periods.remove(i);
            }
            if let Ok(l) = serde_json::from_value::<Lines>(v) {
                let heard = l.heard.into_iter().map(|(text, hz, snr, dt, late, kinds)| {
                    let mut h = Heard::in_mode(Decode { text, dt, hz, snr }, l.mode);
                    h.country = h.message.from().and_then(|c| s.countries.of(c, s.set.counting.extra_countries)).cloned();
                    Heard { late, kinds, ..h }
                });
                s.periods.insert(i, Period { at, mode: l.mode, heard: heard.collect(), sent: l.sent });
            }
            continue;
        }
        match k.as_str() {
            "sequence" => put(&mut s.sequence, v),
            "fox" => put(&mut s.fox, v),
            "trouble" => put(&mut s.trouble, v),
            "recording" => put(&mut s.recording, v),
            "clock" => s.clock.station_says(serde_json::from_value(v).unwrap_or_default()),
            "proof" => put(&mut s.proof, v),
            "next" => put(&mut s.next, v),
            "waiting since" => put(&mut s.for_you.since, v),
            "free" => put(&mut s.free, v),
            "last one" => put(&mut s.last_one, v),
            "beacon next" => put(&mut s.beacon_next, v),
            "to log" => put(&mut s.to_log, v),
            "note" => put(&mut s.note, v),
            "second" => put(&mut s.second, v),
            "last sent" => {
                if let Ok((at, hz)) = serde_json::from_value(v) {
                    (s.last_sent, s.sent_hz) = (at, hz);
                }
            }
            "painted" => put(&mut s.painted, v),
            "around" => got.around = serde_json::from_value(v).ok(),
            "done" => got.done = v.as_u64(),
            _ => {}
        }
    }
    got
}

pub fn add_books(s: &mut Station, b: Books) {
    match b {
        Books::Before { anew, mut entries } => {
            if !anew {
                entries.append(&mut s.log.entries);
            }
            s.log.show(entries);
        }
        Books::After(new) => {
            let mut entries = std::mem::take(&mut s.log.entries);
            entries.extend(new);
            s.log.show(entries);
        }
        Books::Tries { new, gone } => {
            let all = &mut s.history.all;
            all.retain(|a| !gone.contains(&key(a)) && !new.iter().any(|n| key(n) == key(a)));
            all.extend(new);
            all.sort_by_key(|a| (a.began, a.id));
            s.history.changes += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::Log;
    use crate::sending::Pretend;
    use crate::waterfall::PER_SECOND;

    fn station() -> Station {
        let c = Config { call: "PA0BWL".into(), locator: "AA00aa".into(), ..Config::default() };
        Station::new(&c, Log::in_memory(vec![]), Box::new(Pretend::default()))
    }

    fn over(from: &Station, to: &mut Station, sent: &mut Sent) {
        let c = from.set.clone();
        let mut all = sent.small(from, &c, &Around::default(), 0, 0);
        all.extend(sent.periods(from, 1000));
        show(to, serde_json::from_slice(&serde_json::to_vec(&all).unwrap()).unwrap());
        while let Some(b) = sent.books(from) {
            add_books(to, serde_json::from_slice(&serde_json::to_vec(&b).unwrap()).unwrap());
        }
    }

    #[test]
    fn the_same_picture_on_the_other_side() {
        let (mut a, mut b, mut sent) = (station(), station(), Sent::default());
        let t: Ms = 1_800_000_000_000;
        let heard = |text: &str| Heard::new(Decode { text: text.into(), dt: 0.2, hz: 742.0, snr: -9.0 });
        for i in 0..5 {
            a.heard(t + i * 15_000, vec![heard("CQ K1ABC FN42"), heard("PA0BWL W9XYZ EN37")], t + i * 15_000 + 14_000);
        }
        a.answer(t + 60_000, &heard("CQ K1ABC FN42"), t + 74_000);
        for i in 0..450 {
            a.put_in_log(Entry { call: format!("K{i}ABC"), band: "20m".into(), began: t + i, ..Entry::default() }).unwrap();
            a.history.all.push(Attempt { id: i + 1, ..Attempt::new("K1ABC", "20m", "FT8", t + i) });
        }
        a.history.changes += 1;
        over(&a, &mut b, &mut sent);
        let texts = |s: &Station| s.periods.iter().map(|p| (p.at, p.heard.clone(), p.sent.clone())).collect::<Vec<_>>();
        assert_eq!(texts(&a), texts(&b));
        assert_eq!(b.sequence.with().map(|w| w.call.as_str()), Some("K1ABC"));
        assert_eq!((b.sequence.text(), &b.note), (a.sequence.text(), &a.note));
        assert!(a.log.entries == b.log.entries && a.history.all == b.history.all);
        // After that, only what is new.
        let nothing = sent.small(&a, &a.set.clone(), &Around::default(), 0, 0).len() + sent.periods(&a, 100).len();
        assert!(nothing == 0 && sent.books(&a).is_none());
        a.put_in_log(Entry { call: "G4ABC".into(), ..Entry::default() }).unwrap();
        assert!(matches!(sent.books(&a), Some(Books::After(n)) if n.len() == 1));
        a.history.all[7].logged = true;
        a.history.all.remove(3);
        a.history.changes += 1;
        assert!(matches!(sent.books(&a), Some(Books::Tries { new, gone }) if new.len() == 1 && gone == [4]));
        // Another log.
        a.log = Log::in_memory(vec![]);
        assert!(matches!(sent.books(&a), Some(Books::Before { anew: true, entries }) if entries.is_empty()));
        a.erase();
        assert!(sent.periods(&a, 100).values().all(Value::is_null));
    }

    #[test]
    fn the_waterfall_comes_over_in_parts() {
        let (mut a, mut b, mut sent) = (station(), station(), Sent::default());
        let sound: Vec<f32> = (0..12_000 * 40).map(|i| (i as f32 * 0.5).sin() * 0.1 + (i as f32 * 7.7).sin() * 0.01).collect();
        a.waterfall.push(&sound, 40_000);
        add_rows(&mut b, read_rows(&sent.rows(&a, false).unwrap()).unwrap());
        assert_eq!(b.waterfall.rows.len(), FEW as usize);
        while let Some(r) = sent.older_rows(&a) {
            add_rows(&mut b, read_rows(&r).unwrap());
        }
        a.waterfall.push(&sound[..24_000], 42_000);
        let two = sent.rows(&a, false).unwrap();
        add_rows(&mut b, read_rows(&two).unwrap());
        assert!(sent.rows(&a, false).is_none());
        assert_eq!(a.waterfall.rows.len(), b.waterfall.rows.len());
        for (x, y) in a.waterfall.rows.iter().zip(&b.waterfall.rows) {
            assert!(x.at == y.at && x.levels.iter().zip(&y.levels).all(|(x, y)| x.abs_diff(*y) < 8));
        }
        assert!(two.len() < 2 * PER_SECOND * BINS * 3 / 4, "{} bytes for two seconds", two.len());
        a.waterfall.push(&sound[..24_000], 44_000);
        assert_eq!(read_rows(&sent.rows(&a, true).unwrap()).unwrap().1.len(), 1, "a slow line gets only the newest");
        assert!(read_rows(b"junk").is_none());
    }
}
