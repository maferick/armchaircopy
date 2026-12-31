//! "For you": every message to this station, and every one that it sent. The band runs on in the big list, and these
//! lines stay until the user empties them.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::contact::Heard;
use crate::decoder::Decode;
use crate::message::{Message, Says, same_station};
use crate::time::Ms;
use crate::worked::Kind;

/// More than an evening of contacts. The oldest ones go first.
pub const MOST: usize = 500;
/// Who called longer ago than this, and longer than so many periods, is not waiting any more.
const WAITS_MS: Ms = 10 * 60_000;
const WAITS_PERIODS: Ms = 10;

/// A message with its period, and enough to answer it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub at: Ms,
    pub text: String,
    pub hz: f32,
    pub snr: f32,
    pub dt: f32,
    pub late: bool,
}

impl Said {
    pub fn new(at: Ms, h: &Heard) -> Said {
        Said { at, text: h.text.clone(), hz: h.hz, snr: h.snr, dt: h.dt, late: h.late }
    }

    pub fn heard(&self) -> Heard {
        let h = Heard::new(Decode { text: self.text.clone(), dt: self.dt, hz: self.hz, snr: self.snr });
        Heard { late: self.late, kinds: vec![Kind::CallsYou], ..h }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub number: u64,
    /// This station sent it.
    pub ours: bool,
    pub said: Said,
    /// The other station, if the message says it.
    pub who: Option<String>,
    /// The end of a contact, so there is nothing to answer.
    pub over: bool,
}

/// What a line is at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Sent,
    /// From the station of the contact, of now or of before.
    Contact,
    /// From another one.
    Other,
    /// From another one, and it can be answered.
    Waits,
}

#[derive(Default)]
pub struct ForYou {
    pub lines: VecDeque<Line>,
    /// The number of the next line.
    pub made: u64,
    /// Who called before this one is on another band, or in another mode.
    pub since: u64,
}

impl ForYou {
    fn add(&mut self, ours: bool, said: Said) {
        let m = Message::read(&said.text);
        let who = match &m {
            Message::To { to, .. } if ours => Some(to.clone()),
            _ if ours => None,
            _ => m.from().map(String::from),
        };
        let over = matches!(m, Message::To { says: Says::Bye | Says::RogerBye | Says::Roger, .. });
        if self.lines.iter().any(|l| l.ours == ours && l.said.at == said.at && l.said.text == said.text) {
            return;
        }
        let line = Line { number: self.made, ours, said, who, over };
        self.made += 1;
        self.put(line);
        while self.lines.len() > MOST {
            self.lines.pop_front();
        }
    }

    /// In the order of the periods: the deep decode can find something after the answer went out.
    pub fn put(&mut self, line: Line) {
        let i = self.lines.partition_point(|l| (l.said.at, l.number) < (line.said.at, line.number));
        self.lines.insert(i, line);
    }

    pub fn heard(&mut self, at: Ms, heard: &[Heard]) {
        for h in heard.iter().filter(|h| h.kinds.contains(&Kind::CallsYou)) {
            self.add(false, Said::new(at, h));
        }
    }

    pub fn sent(&mut self, at: Ms, text: &str, hz: f32) {
        self.add(true, Said { at, text: text.into(), hz, snr: 0.0, dt: 0.0, late: false });
    }

    /// Another band or mode: the lines stay, and nobody in them can be answered here.
    pub fn moved(&mut self) {
        self.since = self.made;
    }

    /// The last thing that this station said, if that can be answered.
    pub fn newest_from(&self, call: &str) -> Option<&Said> {
        let from = |l: &&Line| !l.ours && l.who.as_deref().is_some_and(|w| same_station(w, call));
        self.lines.iter().rev().find(from).filter(|l| !l.over).map(|l| &l.said)
    }

    /// `with`: the station of the running contact.
    pub fn what(&self, i: usize, with: Option<&str>, now: Ms, period_ms: Ms) -> Is {
        let l = &self.lines[i];
        let Some(who) = l.who.as_deref().filter(|_| !l.ours) else { return if l.ours { Is::Sent } else { Is::Contact } };
        let same = |x: &Line| x.who.as_deref().is_some_and(|w| same_station(w, who));
        // Whoever got an answer, or says goodbye, is no new caller.
        let answered = || self.lines.iter().any(|x| x.ours && x.said.at >= l.said.at && same(x));
        if l.over || with.is_some_and(|w| same_station(w, who)) || answered() {
            return Is::Contact;
        }
        let again = self.lines.range(i + 1..).any(|x| !x.ours && same(x));
        let old = now - l.said.at > WAITS_MS.max(WAITS_PERIODS * period_ms);
        if again || old || l.number < self.since { Is::Other } else { Is::Waits }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Ms = 1_800_000_000_000;
    const P: Ms = 15_000;

    fn from(text: &str) -> Heard {
        let h = Heard::new(Decode { text: text.into(), dt: 0.1, hz: 742.0, snr: -9.0 });
        Heard { kinds: vec![Kind::CallsYou], ..h }
    }

    fn all(f: &ForYou, with: Option<&str>, now: Ms) -> Vec<Is> {
        (0..f.lines.len()).map(|i| f.what(i, with, now, P)).collect()
    }

    #[test]
    fn who_waits_for_an_answer() {
        let mut f = ForYou::default();
        f.sent(T, "K1ABC PA0BWL AA00", 1560.0);
        f.heard(T + P, &[from("PA0BWL K1ABC -13"), from("PA0BWL JA1XYZ PM95")]);
        f.sent(T + 2 * P, "K1ABC PA0BWL R-09", 1560.0);
        let now = T + 3 * P;
        assert_eq!(all(&f, Some("K1ABC"), now), [Is::Sent, Is::Contact, Is::Waits, Is::Sent]);
        // It calls once more, and only the last line has the button. The goodbye of the contact is no new call.
        f.heard(T + 3 * P, &[from("PA0BWL K1ABC RR73"), from("PA0BWL JA1XYZ PM95")]);
        assert_eq!(all(&f, Some("K1ABC"), now)[2..], [Is::Other, Is::Sent, Is::Contact, Is::Waits]);
        assert_eq!(all(&f, None, now)[1..], [Is::Contact, Is::Other, Is::Sent, Is::Contact, Is::Waits], "the same after the contact");
        assert_eq!(f.newest_from("JA1XYZ").map(|s| s.at), Some(T + 3 * P));
        assert_eq!(f.newest_from("K1ABC"), None);
        // During its own contact, and when it got an answer, it does not wait.
        assert_eq!(all(&f, Some("JA1XYZ"), now)[5], Is::Contact);
        f.sent(T + 4 * P, "JA1XYZ PA0BWL -18", 1560.0);
        assert_eq!(all(&f, None, now)[2..6], [Is::Contact, Is::Sent, Is::Contact, Is::Contact]);
        // It did not hear that, and calls again.
        f.heard(T + 5 * P, &[from("PA0BWL JA1XYZ PM95")]);
        assert_eq!(all(&f, None, now)[7], Is::Waits);
        assert_eq!(all(&f, None, T + 50 * P)[7], Is::Other, "too long ago");
        f.moved();
        assert_eq!(all(&f, None, now)[7], Is::Other, "on another band");
    }

    #[test]
    fn the_lines_keep_their_order_and_their_number() {
        let mut f = ForYou::default();
        f.heard(T, &[from("PA0BWL K1ABC FN42")]);
        f.sent(T + P, "K1ABC PA0BWL -09", 1560.0);
        // The same once more, and one that was found late.
        f.heard(T, &[from("PA0BWL K1ABC FN42"), from("PA0BWL W9XYZ EN37")]);
        let texts: Vec<_> = f.lines.iter().map(|l| l.said.text.as_str()).collect();
        assert_eq!(texts, ["PA0BWL K1ABC FN42", "PA0BWL W9XYZ EN37", "K1ABC PA0BWL -09"]);
        (0..2 * MOST as Ms).for_each(|i| f.sent(T + (2 + i) * P, "CQ PA0BWL AA00", 1560.0));
        assert_eq!(f.lines.len(), MOST);
        assert_eq!(f.lines.back().unwrap().said.at, T + (1 + 2 * MOST as Ms) * P);
    }
}
