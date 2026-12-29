//! What was heard before: call signs, messages, and signals that were too weak to read.

use std::collections::BTreeMap;

use super::band::Place;
use super::listen::Sent;
use super::shape::{Shape, pack};
use super::Unread;
use crate::decoder::Ask;
use crate::message::is_grid;
use crate::mode::Mode;
use crate::packing72::{self, Heard};
use crate::time::Ms;

/// Call signs to remember, and messages.
const MOST_CALLS: usize = 300;
const MOST_TEXTS: usize = 200;
/// Periods to add up, and signals to remember of each.
const MOST_PERIODS: Ms = 8;
const MOST_UNREAD: usize = 100;

/// A message that would not be a surprise.
pub struct Guess {
    pub text: String,
    pub message: u128,
    pub sent: Sent,
}

#[derive(Default)]
pub struct Memory {
    /// With the square, and a number that goes up: the last one heard has the highest.
    calls: BTreeMap<String, (Option<String>, u64)>,
    texts: Vec<(Mode, String)>,
    count: u64,
    /// For the short numbers in WSPR.
    long: Heard,
    unread: Vec<(Mode, Ms, Unread)>,
}

/// The two call signs and the rest of a message. CQ counts as a call sign.
fn words(text: &str) -> Option<(&str, &str, &str)> {
    let mut words = text.split(' ');
    let (to, mut from) = (words.next()?, words.next()?);
    if to == "CQ" && (from.len() <= 3 && !from.bytes().any(|b| b.is_ascii_digit()) || from.bytes().all(|b| b.is_ascii_digit())) {
        from = words.next()?;
    }
    Some((to, from, words.next().unwrap_or("")))
}

impl Memory {
    pub fn text_of(&self, mode: Mode, message: u128) -> Option<String> {
        if mode == Mode::Wspr { packing72::unpack_wspr(message as u64, &self.long).map(|m| m.0) } else { packing72::unpack(message) }
    }

    /// How unlikely a message is before anything was heard, as a natural logarithm.
    pub fn cost(&self, mode: Mode, message: u128, text: &str) -> f32 {
        let known = |call: &str| self.calls.contains_key(call);
        if mode == Mode::Wspr {
            let mut words = text.split(' ');
            let (call, square) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
            return match self.calls.get(call) {
                Some((Some(s), _)) if s == square => 9.0,
                Some(_) => 18.0,
                // One that nobody knows, of a call sign that we have not heard either.
                None if text.starts_with("<...>") => 45.0,
                None if call.contains('/') => 42.0,
                None => 35.0,
            };
        }
        if message >> 15 & 1 == 1 {
            return 50.0;
        }
        let Some((to, from, _)) = words(text) else { return 50.0 };
        let call = |c: &str| match c {
            "CQ" => 2.0,
            "QRZ" | "DE" => 8.0,
            c if known(c) => 6.0,
            c if c.contains('/') => 36.0,
            _ => 20.0,
        };
        call(to) + call(from) + 9.0
    }

    pub fn learn(&mut self, mode: Mode, text: &str, when: Option<Ms>) {
        if mode == Mode::Wspr {
            let call = text.split(' ').next().unwrap_or("").to_string();
            if !call.contains('<') {
                self.long.insert(packing72::short_number(&call), call);
            }
        }
        if when.is_none() {
            return;
        }
        self.count += 1;
        let who = if mode == Mode::Wspr {
            let mut words = text.split(' ');
            words.next().zip(words.next())
        } else {
            words(text).map(|(_, from, rest)| (from, rest))
        };
        if let Some((call, rest)) = who
            && crate::message::is_call(call)
        {
            let entry = self.calls.entry(call.to_string()).or_default();
            entry.1 = self.count;
            if is_grid(rest) && rest != "RR73" {
                entry.0 = Some(rest.to_string());
            }
        }
        if self.calls.len() > MOST_CALLS {
            let oldest = self.calls.iter().min_by_key(|c| c.1.1).map(|c| c.0.clone());
            oldest.map(|c| self.calls.remove(&c));
        }
        self.texts.retain(|t| t.1 != text);
        self.texts.push((mode, text.to_string()));
        if self.texts.len() > MOST_TEXTS {
            self.texts.remove(0);
        }
    }

    /// The messages that would not be a surprise now.
    pub fn guesses(&self, ask: &Ask, shape: &Shape) -> Vec<Guess> {
        let mut out: Vec<String> = self.texts.iter().filter(|t| t.0.family() == ask.mode.family()).map(|t| t.1.clone()).collect();
        if ask.mode != Mode::Wspr {
            for (call, (square, _)) in &self.calls {
                out.push(format!("CQ {call}"));
                out.extend(square.as_ref().map(|s| format!("CQ {call} {s}")));
                if !ask.me.is_empty() {
                    out.push(format!("{} {call}", ask.me));
                    out.extend(square.as_ref().map(|s| format!("{} {call} {s}", ask.me)));
                }
            }
            if let Some(them) = ask.them.as_ref().filter(|_| !ask.me.is_empty()) {
                let square = self.calls.get(them).and_then(|c| c.0.clone());
                let reports = (-35..=10).flat_map(|n| [format!("{n:+03}"), format!("R{n:+03}")]);
                let rest = ["RRR", "RR73", "73"].map(String::from).into_iter().chain(reports).chain(square);
                out.extend(rest.map(|r| format!("{} {them} {r}", ask.me)));
            }
        }
        out.sort();
        out.dedup();
        out.into_iter()
            .filter_map(|text| {
                let message = pack(ask.mode, &text)?;
                Some(Guess { message, sent: Sent::new(shape, message), text })
            })
            .collect()
    }

    /// What could not be read in the last periods of the same station: it takes turns with another one.
    pub fn unread(&mut self, ask: &Ask) -> Vec<Unread> {
        let Some(now) = ask.when else { return vec![] };
        let fits = |(mode, when, _): &(Mode, Ms, Unread)| *mode == ask.mode && ask.mode.is_even(*when) == ask.mode.is_even(now) && *when < now;
        let mut out = vec![];
        self.unread.retain(|u| now - u.1 <= 2 * MOST_PERIODS * ask.mode.period_ms() && u.0 == ask.mode);
        for u in std::mem::take(&mut self.unread) {
            if fits(&u) { out.push(u) } else { self.unread.push(u) }
        }
        out.into_iter().map(|u| (u.1, u.2)).map(|(when, u)| Unread { when, ..u }).collect()
    }

    /// Keeps what could not be read. What was near a message that has been read is not needed any more.
    pub fn keep(&mut self, ask: &Ask, before: Vec<Unread>, mut now: Vec<Unread>, read: Vec<Place>) {
        let Some(when) = ask.when.filter(|_| ask.mode != Mode::Wspr) else { return };
        now.sort_by(|a, b| b.clear.total_cmp(&a.clear));
        now.truncate(MOST_UNREAD);
        now.iter_mut().for_each(|u| u.when = when);
        let near = |u: &Unread| read.iter().any(|r| (r.hz - u.place.hz).abs() < 4.0 * ask.mode.tone_hz() && (r.start - u.place.start).abs() < 0.3);
        self.unread.extend(before.into_iter().chain(now).filter(|u| !near(u)).map(|u| (ask.mode, u.when, u)));
    }
}
