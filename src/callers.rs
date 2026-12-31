//! Who can be answered now: the stations that call CQ, and those that call this one.

use crate::contact::Heard;
use crate::message::{Message, Says, same_station, text_is_for};
use crate::place;
use crate::station::Station;
use crate::time::Ms;

/// A station sends every other period. So long after its last call it may just have been missed twice.
const KEEP: Ms = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Caller {
    /// The period of its last call.
    pub at: Ms,
    pub heard: Heard,
    pub call: String,
    pub grid: Option<String>,
    /// Like "5900 km NW".
    pub far: Option<String>,
    pub calls_me: bool,
    /// There is a contact with it in the log, on this band.
    pub known: bool,
    /// What the CQ is for, like DX.
    pub wanted: Option<String>,
}

fn grid_of(m: &Message) -> Option<&String> {
    match m {
        Message::Cq { grid, .. } => grid.as_ref(),
        Message::To { says: Says::Grid(g), .. } => Some(g),
        _ => None,
    }
}

/// The newest period that there can be now.
fn newest(s: &Station, now: Ms) -> Ms {
    if s.recording { s.periods.back().map_or(0, |p| p.at) } else { s.set.mode.period_of(now) }
}

/// Whether something of this station came after its place in the list of callers would be over. `since`: when the user began to look at it, as
/// a period. That counts as well, so that an old message can still be chosen.
pub fn is_here(s: &Station, call: &str, since: Ms, now: Ms) -> bool {
    let first = newest(s, now) - KEEP * s.set.mode.period_ms();
    since >= first || s.periods.iter().rev().take_while(|p| p.at >= first).flat_map(|p| &p.heard).any(|h| h.message.from().is_some_and(|f| same_station(f, call)))
}

/// Whoever calls this station comes first, then those that are not in the log yet, then the strongest.
pub fn callers(s: &Station, now: Ms) -> Vec<Caller> {
    let newest = newest(s, now);
    // What it said in a contact that went in the log after that is no call any more.
    let done = |from: &str, at: Ms| s.log.entries.iter().rev().take(20).any(|e| same_station(&e.call, from) && e.band == s.set.band && e.ended > at && e.began <= at);
    let mut seen: Vec<&str> = vec![];
    let mut all: Vec<Caller> = vec![];
    for p in s.periods.iter().rev().take_while(|p| p.at >= newest - KEEP * s.set.mode.period_ms()) {
        for h in &p.heard {
            let Some(from) = h.message.from().filter(|f| !same_station(f, &s.set.call)) else { continue };
            if let Some(c) = all.iter_mut().find(|c| c.call == from) {
                c.grid = c.grid.take().or_else(|| grid_of(&h.message).cloned());
                continue;
            }
            // Only the last thing that it said counts: after that it may be busy with somebody else.
            if seen.contains(&from) {
                continue;
            }
            seen.push(from);
            let calls_me = text_is_for(&h.text, &s.set.call);
            let over = matches!(h.message, Message::To { says: Says::Bye | Says::RogerBye, .. }) || calls_me && done(from, p.at);
            let wanted = match &h.message {
                Message::Cq { wanted, .. } => wanted.clone(),
                _ if calls_me && !over => None,
                _ => continue,
            };
            if s.sequence.with().is_some_and(|w| same_station(&w.call, from)) {
                continue;
            }
            all.push(Caller {
                at: p.at,
                call: from.into(),
                grid: grid_of(&h.message).cloned(),
                far: None,
                calls_me,
                known: s.log.has(from, &s.set.band),
                wanted,
                heard: h.clone(),
            });
        }
    }
    for c in &mut all {
        c.far = c.grid.as_deref().and_then(|g| place::describe(s.set.here(), g, s.set.miles));
    }
    all.sort_by(|a, b| (!a.calls_me, a.known).cmp(&(!b.calls_me, b.known)).then(b.heard.snr.total_cmp(&a.heard.snr)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::decoder::Decode;
    use crate::log::{Entry, Log};
    use crate::sending::Pretend;

    const T: Ms = 1_800_000_000_000;
    const PERIOD_MS: Ms = 15_000;

    #[test]
    fn only_those_that_can_be_answered() {
        let known = Entry {
            call: "G4ABC".into(),
            grid: None,
            sent: "-01".into(),
            received: "-01".into(),
            band: "20m".into(),
            mode: "FT8".into(),
            began: T,
            ended: T,
            ..Entry::default()
        };
        let c = Config { call: "K1ABC".into(), locator: "FN42".into(), ..Config::default() };
        let mut s = Station::new(&c, Log::in_memory(vec![known]), Box::new(Pretend::default()));
        let mut hear = |n: i64, texts: &[(&str, f32)]| {
            let all = texts.iter().map(|(t, snr)| Heard::new(Decode { text: t.to_string(), dt: 0.0, hz: 1000.0, snr: *snr }));
            s.heard(T + n * PERIOD_MS, all.collect(), T + n * PERIOD_MS + 14_000);
        };
        hear(0, &[("CQ PA3XYZ IO91", 1.0), ("CQ W9XYZ EN37", 5.0)]);
        hear(1, &[("CQ G4ABC IO91", 9.0), ("CQ DX GM4ABC IO85", -12.0), ("K1ABC KA1ABC 73", 0.0)]);
        // W9XYZ is busy now, and somebody calls this station.
        hear(2, &[("G4ABC W9XYZ -05", 5.0), ("K1ABC PA3XYZ -11", -11.0)]);
        let all = callers(&s, T + 3 * PERIOD_MS);
        let calls: Vec<_> = all.iter().map(|c| (c.call.as_str(), c.calls_me, c.known)).collect();
        assert_eq!(calls, [("PA3XYZ", true, false), ("GM4ABC", false, false), ("G4ABC", false, true)]);
        assert_eq!((all[0].grid.as_deref(), all[1].wanted.as_deref()), (Some("IO91"), Some("DX")));
        assert_eq!(all[1].far.as_deref(), Some("4900 km NE"));
        // After a contact that is in the log, what it said in that contact is no call any more.
        let of_now = Entry { call: "PA3XYZ".into(), band: "20m".into(), mode: "FT8".into(), began: T + PERIOD_MS, ended: T + 3 * PERIOD_MS, ..Entry::default() };
        s.put_in_log(of_now).unwrap();
        assert!(!callers(&s, T + 3 * PERIOD_MS).iter().any(|c| c.call == "PA3XYZ"));
        // Something of it came a moment ago, or the user looked at it a moment ago.
        assert!(is_here(&s, "PA3XYZ", 0, T + 7 * PERIOD_MS) && !is_here(&s, "PA3XYZ", 0, T + 8 * PERIOD_MS));
        assert!(is_here(&s, "PA3XYZ", T + 3 * PERIOD_MS, T + 8 * PERIOD_MS) && !is_here(&s, "PA3XYZ", T + 3 * PERIOD_MS, T + 9 * PERIOD_MS));
        // Nobody stays in the list for ever.
        assert!(callers(&s, T + 20 * PERIOD_MS).is_empty());
    }
}
