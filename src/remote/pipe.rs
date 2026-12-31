//! Brings long messages over in order, on a line that loses packets.
//!
//! A message is cut into pieces that fit in one packet. Whoever gets them says which ones came, and the others go
//! out again. TCP does the same, but there one lost packet holds up everything behind it. Here a click and the word
//! "stop" do not go through a pipe at all, or through one of their own, so that a waterfall can never be in the way.

use std::collections::{BTreeMap, VecDeque};

/// So many bytes in one packet. With everything around it this also fits through a VPN.
pub const PIECE: usize = 1000;
/// So many pieces can be on their way at once.
const MOST: usize = 256;
const LEAST: usize = 4;
/// A message to a remote is never longer than this, whatever the other side says.
const LONGEST: usize = 16 << 20;

struct Waiting {
    number: u32,
    last: bool,
    data: Vec<u8>,
    sent: Option<u64>,
    times: u32,
    /// The other side has it, though not yet all before it.
    there: bool,
}

/// The side that sends. Times are in milliseconds, of a clock that only goes forward.
pub struct Out {
    next: u32,
    waiting: VecDeque<Waiting>,
    window: usize,
    halved: u64,
}

impl Default for Out {
    fn default() -> Self {
        Out { next: 0, waiting: VecDeque::new(), window: 16, halved: 0 }
    }
}

impl Out {
    pub fn push(&mut self, message: &[u8]) {
        let n = message.len().div_ceil(PIECE).max(1);
        for i in 0..n {
            let data = message[i * PIECE..((i + 1) * PIECE).min(message.len())].to_vec();
            self.waiting.push_back(Waiting { number: self.next, last: i + 1 == n, data, sent: None, times: 0, there: false });
            self.next = self.next.wrapping_add(1);
        }
    }

    /// How many bytes the other side does not have yet.
    pub fn left(&self) -> usize {
        self.waiting.iter().filter(|w| !w.there).map(|w| w.data.len()).sum()
    }

    /// Gives the pieces that have to go now: their number, whether they end a message, and what is in them. `trip` is
    /// how long it takes there and back.
    pub fn due(&mut self, now: u64, trip: u64, mut send: impl FnMut(u32, bool, &[u8])) {
        let mut slow = false;
        for w in self.waiting.iter_mut().take(self.window).filter(|w| !w.there) {
            // An answer comes at once, so a little more than the way there and back. Slowly more, for when that is not known yet.
            let wait = (trip + trip / 4 + 80) * (w.times.min(8) as u64 + 7) / 8;
            if w.sent.is_none_or(|t| now.saturating_sub(t) >= wait) {
                slow |= w.sent.is_some();
                (w.sent, w.times) = (Some(now), w.times + 1);
                send(w.number, w.last, &w.data);
            }
        }
        // Too much at once for this line.
        if slow && now.saturating_sub(self.halved) > trip + 100 {
            (self.window, self.halved) = ((self.window * 3 / 4).max(LEAST), now);
        }
    }

    /// The other side has everything before `next`, and of the 64 after that the ones with a bit.
    pub fn came(&mut self, next: u32, more: u64) {
        while self.waiting.front().is_some_and(|w| next.wrapping_sub(w.number) as i32 > 0) {
            self.waiting.pop_front();
            self.window = (self.window + 1).min(MOST);
        }
        for w in self.waiting.iter_mut().take(65) {
            let i = w.number.wrapping_sub(next);
            w.there |= (1..=64).contains(&i) && more >> (i - 1) & 1 == 1;
        }
    }
}

/// The side that gets them.
pub struct In {
    longest: usize,
    next: u32,
    early: BTreeMap<u32, (bool, Vec<u8>)>,
    part: Vec<u8>,
    /// This message is longer than it may be. Of the rest nothing is kept.
    over: bool,
    /// Something came, so the other side has to hear of it.
    news: bool,
}

impl Default for In {
    fn default() -> Self {
        In::up_to(LONGEST)
    }
}

impl In {
    /// For messages of so many bytes. Of a longer one only the beginning comes out.
    pub fn up_to(longest: usize) -> In {
        In { longest, next: 0, early: BTreeMap::new(), part: vec![], over: false, news: false }
    }

    /// Gives the messages that are whole now.
    pub fn piece(&mut self, number: u32, last: bool, data: &[u8]) -> Vec<Vec<u8>> {
        self.news = true;
        let ahead = number.wrapping_sub(self.next);
        if ahead < 2 * MOST as u32 {
            self.early.insert(number, (last, data.to_vec()));
        }
        let mut whole = vec![];
        while let Some((last, data)) = self.early.remove(&self.next) {
            self.next = self.next.wrapping_add(1);
            self.over |= self.part.len() + data.len() > self.longest;
            if !self.over {
                self.part.extend(data);
            }
            if last {
                self.over = false;
                whole.push(std::mem::take(&mut self.part));
            }
        }
        whole
    }

    /// What to tell the other side, if anything came since the last time.
    pub fn tell(&mut self) -> Option<(u32, u64)> {
        let more = || (0..64).filter(|i| self.early.contains_key(&self.next.wrapping_add(i + 1))).fold(0, |m, i| m | 1 << i);
        std::mem::take(&mut self.news).then(|| (self.next, more()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends messages over a line that loses, doubles and delays. Gives how long it took and how many packets.
    fn over(messages: &[Vec<u8>], loses: u32, delay: u64) -> (u64, usize) {
        let (mut out, mut into) = (Out::default(), In::default());
        messages.iter().for_each(|m| out.push(m));
        let mut seed = 7u32;
        let mut chance = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 16
        };
        type Packet = (u32, bool, Vec<u8>);
        let (mut there, mut back) = (Vec::<(u64, Packet)>::new(), Vec::<(u64, (u32, u64))>::new());
        let (mut got, mut packets) = (vec![], 0);
        for now in (0..600_000).step_by(10) {
            out.due(now, 2 * delay, |n, last, data| {
                packets += 1;
                if chance() % 100 >= loses {
                    let late = chance() as u64 % (delay / 4 + 1);
                    there.push((now + delay + late, (n, last, data.to_vec())));
                    if chance() % 10 == 0 {
                        there.push((now + delay + 3 * late, (n, last, data.to_vec())));
                    }
                }
            });
            let (come, wait): (Vec<_>, Vec<_>) = there.drain(..).partition(|(at, _)| *at <= now);
            there = wait;
            come.into_iter().for_each(|(_, (n, last, data))| got.extend(into.piece(n, last, &data)));
            if let Some(t) = into.tell().filter(|_| chance() % 100 >= loses) {
                back.push((now + delay, t));
            }
            let (come, wait): (Vec<_>, Vec<_>) = back.drain(..).partition(|(at, _)| *at <= now);
            back = wait;
            come.into_iter().for_each(|(_, (next, more))| out.came(next, more));
            if out.left() == 0 {
                assert!(got == messages, "what comes out is what went in, in the same order");
                return (now, packets);
            }
        }
        panic!("it never came over");
    }

    #[test]
    fn everything_comes_over_in_order() {
        let messages: Vec<Vec<u8>> = (0..60usize).map(|i| (0..i * i * 7).map(|k| (k * 31 + i) as u8).collect()).collect();
        let pieces: usize = messages.iter().map(|m| m.len().div_ceil(PIECE).max(1)).sum();
        for (loses, delay, seconds) in [(0, 1, 3), (0, 2000, 30), (20, 40, 30), (30, 1500, 200)] {
            let (took, packets) = over(&messages, loses, delay);
            assert!(took < seconds * 1000, "{loses}% lost, {delay} ms: {took} ms");
            assert!(packets < pieces * 3, "{packets} packets for {pieces} pieces");
        }
    }

    #[test]
    fn a_message_that_is_too_long_loses_its_end() {
        let mut i = In::up_to(5);
        assert!(i.piece(0, false, b"abc").is_empty() && i.piece(1, false, b"def").is_empty());
        assert_eq!(i.piece(2, true, b"g"), [b"abc"], "nothing from behind the gap");
        assert_eq!(i.piece(3, true, b"next"), [b"next"]);
    }

    #[test]
    fn what_makes_no_sense_does_no_harm() {
        let mut i = In::default();
        assert!(i.piece(5000, true, b"far ahead").is_empty() && i.piece(u32::MAX, true, b"long ago").is_empty());
        assert_eq!(i.tell(), Some((0, 0)));
        assert_eq!(i.tell(), None);
        assert_eq!(i.piece(0, true, b"a"), [b"a"]);
        assert!(i.piece(0, true, b"a").is_empty(), "the same one again");
        let mut o = Out::default();
        o.push(b"x");
        o.came(900, u64::MAX);
        assert_eq!(o.left(), 0);
    }
}
