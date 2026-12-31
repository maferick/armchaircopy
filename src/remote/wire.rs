//! What goes over the network between the two PCs.
//!
//! Every packet is UDP and begins with `ARMC` and its kind:
//!
//! | kind | what                                                                    |
//! |------|-------------------------------------------------------------------------|
//! | 1    | "Who is there?", from a PC that looks for a station                     |
//! | 2    | "I am here", the answer: name, version, and whether it shows a code now |
//! | 3    | joining, or a locked packet, as ShackPatch makes them                   |
//!
//! Kinds 1 and 2 can be read by everybody on the network, and nothing is done because of them. They keep this shape
//! in every version, so that two versions can always tell each other that they differ. Everything else is in kind 3.
//! The code, the keys and the lock are those of ShackPatch's own library, used as it is.

use serde::{Deserialize, Serialize};
use shackpatch::secure::{OVERHEAD, Session, Sessions, open};
use shackpatch::wire::{self, Datagram, Kind, good_id, tidy};
use std::sync::Arc;

use super::pipe::PIECE;
use crate::station::OnAir;
use crate::time::Ms;

const MAGIC: &[u8; 4] = b"ARMC";
/// The longest packet.
pub const LARGEST: usize = 5 + OVERHEAD + 16 + PIECE;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Who {
    /// Of the PC that asks.
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Iam {
    pub id: String,
    pub name: String,
    pub version: String,
    /// It shows a code now.
    #[serde(default)]
    pub adding: bool,
}

pub enum Packet<'a> {
    Who(Who),
    Iam(Iam),
    /// Joining or the start of a session: the kind, and what is in it.
    Open(Kind, &'a [u8]),
    /// A locked packet, whole.
    Locked(&'a [u8]),
}

fn plain(kind: u8, what: &impl Serialize) -> Vec<u8> {
    [&MAGIC[..], &[kind], &serde_json::to_vec(what).expect("writing to memory")].concat()
}

pub fn who(id: &str) -> Vec<u8> {
    plain(1, &Who { id: id.into() })
}

pub fn iam(i: &Iam) -> Vec<u8> {
    plain(2, i)
}

/// Around a packet of ShackPatch's library.
pub fn wrap(packet: &[u8]) -> Vec<u8> {
    [&MAGIC[..], &[3], packet].concat()
}

pub fn read(b: &[u8]) -> Option<Packet<'_>> {
    let (kind, rest) = b.strip_prefix(MAGIC)?.split_first()?;
    match kind {
        1 => serde_json::from_slice::<Who>(rest).ok().filter(|w| good_id(&w.id)).map(Packet::Who),
        2 => {
            let mut i: Iam = serde_json::from_slice(rest).ok()?;
            tidy(&mut i.name);
            tidy(&mut i.version);
            good_id(&i.id).then_some(Packet::Iam(i))
        }
        3 => match wire::read(rest) {
            Datagram::Message(Kind::Sealed, _) => Some(Packet::Locked(rest)),
            Datagram::Message(kind, body) => Some(Packet::Open(kind, body)),
            _ => None,
        },
        _ => None,
    }
}

/// What a stop is about. Any of them can be true.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    /// The contact, and what goes out.
    pub contact: bool,
    /// The switch for sending.
    pub sending: bool,
    /// The tone for tuning.
    pub tone: bool,
}

/// "I am here", from the laptop, about four times a second.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Here {
    /// The version of the program. It comes first, and is read before the rest.
    pub version: String,
    /// The number of this time of steering, from the same row as the commands. A higher one begins anew. 0: this PC does
    /// not steer, or not any more.
    pub turn: u64,
    /// The newest [`Beat::mark`] that came, so the station knows how long ago this PC last heard it, and how long ago that
    /// came.
    pub mark: u64,
    pub held: u64,
    /// The clock of the laptop, that only comes back in [`Beat::echo`].
    pub at: u64,
    /// Counts the keys and clicks there, because somebody who is there keeps sending on.
    pub touches: u64,
    /// The last stop, with a number from the same row as the commands. It is said again and again until the station
    /// says that it was done, and it does not wait for anything else.
    pub stop: Option<(u64, Stop)>,
}

/// Why a station does not let itself be steered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum No {
    /// This one is steering already.
    Busy(String),
    /// It has this version.
    Version(String),
    /// Somebody at the station stopped it, or turned remote control off.
    Stopped,
    /// The station did not hear it for too long. It can ask again.
    Silent,
    /// This remote was taken out of the list.
    Removed,
}

/// The answer of the station, about four times a second and after every command.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Beat {
    pub version: String,
    /// [`Here::turn`] of the PC that gets this, if it steers now. Otherwise 0.
    pub turn: u64,
    pub no: Option<No>,
    /// The clock of the program at the station, in milliseconds. It only goes up.
    pub mark: u64,
    /// [`Here::at`] of the newest one that came, and how long ago that was.
    pub echo: u64,
    pub held: u64,
    /// The time at the station.
    pub now: Ms,
    /// The last command that was done or refused.
    pub done: u64,
    /// The last stop that was done.
    pub stopped: u64,
    /// The last command that was refused, and why.
    pub refused: Option<(u64, String)>,
    /// Counts the stops at the station itself.
    pub stops: u64,
    /// Whether sending is on, when it goes off by itself, and what goes out now.
    pub sending: bool,
    pub goes_off: Option<Ms>,
    pub on_air: Option<OnAir>,
    pub level_db: Option<f32>,
    /// Counts the calls for which the sound is made.
    pub rings: u64,
    /// What is allowed there, and after how many seconds of silence sending goes off.
    pub may_send: bool,
    pub silence: u32,
}

/// Something that the user of the laptop wants from the station. It goes through a pipe, so nothing gets lost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Command {
    /// It only goes up. One that is not higher than the last is refused.
    pub number: u64,
    /// [`Beat::mark`] and [`Beat::stops`] as they were at the click. One that comes too late is refused, and one from
    /// before a stop at the station too.
    pub mark: u64,
    pub stops: u64,
    /// The last stop before it, in case that is still under way.
    pub stop: Option<(u64, Stop)>,
    pub act: super::act::Act,
}

impl Command {
    /// The number of a command that cannot be read any further. It is the first thing in it.
    pub fn number_in(b: &[u8]) -> Option<u64> {
        let digits = b.strip_prefix(br#"{"number":"#)?;
        let n = digits.iter().take_while(|b| b.is_ascii_digit()).count();
        std::str::from_utf8(&digits[..n]).ok()?.parse().ok()
    }
}

/// What is in a locked packet.
#[derive(Debug, PartialEq)]
pub enum Said {
    Here(Here),
    Beat(Beat),
    Piece { pipe: u8, turn: u32, number: u32, last: bool, data: Vec<u8> },
    Came { pipe: u8, turn: u32, next: u32, more: u64 },
}

impl Said {
    /// The first byte is never 1: in ShackPatch that has a meaning of its own.
    pub fn bytes(&self) -> Vec<u8> {
        let json = |tag: u8, v: Result<Vec<u8>, _>| -> Vec<u8> {
            let v: Vec<u8> = Result::<_, serde_json::Error>::expect(v, "writing to memory");
            [&[tag][..], &v].concat()
        };
        match self {
            Said::Here(h) => json(2, serde_json::to_vec(h)),
            Said::Beat(b) => json(3, serde_json::to_vec(b)),
            Said::Piece { pipe, turn, number, last, data } => piece(*pipe, *turn, *number, *last, data),
            Said::Came { pipe, turn, next, more } => [&[5, *pipe][..], &turn.to_le_bytes(), &next.to_le_bytes(), &more.to_le_bytes()].concat(),
        }
    }

    pub fn read(b: &[u8]) -> Option<Said> {
        let (tag, rest) = b.split_first()?;
        match tag {
            2 => serde_json::from_slice(rest).ok().map(Said::Here),
            3 => serde_json::from_slice(rest).ok().map(Said::Beat),
            4 => {
                let ([pipe, t0, t1, t2, t3, n0, n1, n2, n3, last], data) = rest.split_first_chunk()?;
                let (turn, number) = (u32::from_le_bytes([*t0, *t1, *t2, *t3]), u32::from_le_bytes([*n0, *n1, *n2, *n3]));
                Some(Said::Piece { pipe: *pipe, turn, number, last: *last == 1, data: data.into() })
            }
            5 => {
                let pipe = *rest.first()?;
                let turn = u32::from_le_bytes(rest.get(1..5)?.try_into().ok()?);
                let next = u32::from_le_bytes(rest.get(5..9)?.try_into().ok()?);
                Some(Said::Came { pipe, turn, next, more: u64::from_le_bytes(rest.get(9..17)?.try_into().ok()?) })
            }
            _ => None,
        }
    }
}

pub fn piece(pipe: u8, turn: u32, number: u32, last: bool, data: &[u8]) -> Vec<u8> {
    [&[4, pipe][..], &turn.to_le_bytes(), &number.to_le_bytes(), &[last.into()], data].concat()
}

/// Only the version, that every later one will still have in the same place.
#[derive(Deserialize)]
struct Version {
    version: String,
}

/// The version in a [`Here`] or a [`Beat`] that may be of another version of the program.
pub fn version_in(b: &[u8]) -> Option<String> {
    let v: Version = serde_json::from_slice(b.strip_prefix(&[2]).or_else(|| b.strip_prefix(&[3]))?).ok()?;
    Some(v.version)
}

/// Locks a packet, ready for the network.
pub fn lock(session: &Session, plain: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; OVERHEAD + plain.len()];
    let n = session.seal(plain, &mut out)?;
    Some(wrap(&out[..n]))
}

/// Opens a packet, if it is from the PC with this key and did not come before.
pub fn unlock(sessions: &mut Sessions, packet: &[u8], now_ns: u64) -> Option<(Arc<Session>, Vec<u8>)> {
    let all = sessions.all();
    let mut out = vec![0; packet.len()];
    let (session, n) = open(&all, packet, &mut out, now_ns)?;
    sessions.confirm(session, now_ns);
    out.truncate(n);
    Some((session.clone(), out))
}

/// JSON, made smaller.
pub fn pack(what: &impl Serialize) -> Vec<u8> {
    squeeze(&serde_json::to_vec(what).expect("writing to memory"))
}

pub fn unpack<T: for<'a> Deserialize<'a>>(b: &[u8]) -> Option<T> {
    serde_json::from_slice(&unsqueeze(b)?).ok()
}

pub fn squeeze(b: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(b, 5)
}

pub fn unsqueeze(b: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(b, 64 << 20).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shackpatch::secure::StationKey;
    use shackpatch::wire::HEAD;

    #[test]
    fn everything_reads_back() {
        let here = Here { version: "0.6.0".into(), turn: 7, stop: Some((3, Stop { sending: true, ..Stop::default() })), ..Here::default() };
        let beat = Beat { version: "0.6.0".into(), no: Some(No::Busy("LAPTOP".into())), refused: Some((2, "no".into())), ..Beat::default() };
        for s in [Said::Here(here), Said::Beat(beat), Said::Piece { pipe: 2, turn: 9, number: 70_000, last: true, data: vec![1, 2] }, Said::Came { pipe: 1, turn: 9, next: 5, more: u64::MAX - 1 }] {
            let b = s.bytes();
            assert!(b[0] != 1 && Said::read(&b).as_ref() == Some(&s));
        }
        let c = Command { number: 71, mark: 1, stops: 0, stop: None, act: super::super::act::Act::CallCq };
        assert_eq!(Command::number_in(&serde_json::to_vec(&c).unwrap()[..20]), Some(71));
        assert!(Command::number_in(b"{\"mark\":1").is_none() && Command::number_in(b"").is_none());
        assert_eq!(version_in(&[&[2][..], br#"{"something":[1],"version":"9.0.0"}"#].concat()).as_deref(), Some("9.0.0"));
        for junk in [&b""[..], b"ARMC", b"ARMC\x01{", b"ARMC\x02{\"id\":\"\",\"name\":\"a\",\"version\":\"1\"}", b"ARMC\x03", b"SHPK\x02\x04abc", b"ARMC\x09"] {
            assert!(read(junk).is_none());
        }
        assert!(Said::read(&[4, 1, 2]).is_none() && Said::read(&[5, 1, 2]).is_none() && Said::read(&[]).is_none());
        let text = "the same again ".repeat(100);
        assert!(pack(&text).len() < 100 && unpack::<String>(&pack(&text)) == Some(text));
    }

    /// Rule 2 and 7: only the PC with the key can say something, and each packet counts once.
    #[test]
    fn a_locked_packet_opens_once_and_only_with_the_key() {
        let key = StationKey::new_random();
        let (mut a, mut b) = (Sessions::new(key.clone(), "a".into()), Sessions::new(key, "b".into()));
        let mut stranger = Sessions::new(StationKey::new_random(), "b".into());
        let first = a.start("b", 0).unwrap();
        assert!(stranger.on_start(&first[HEAD..], 0, |_| true).is_none(), "another key");
        let (_, answer) = b.on_start(&first[HEAD..], 0, |_| true).unwrap();
        assert!(b.on_start(&first[HEAD..], 0, |_| true).is_none(), "the same start again");
        a.on_answer(&answer[HEAD..], 0).unwrap();
        let session = a.current("b").unwrap().clone();
        let packet = lock(&session, b"\x02turn sending on").unwrap();
        assert!(!packet.windows(7).any(|w| w == b"sending"), "nobody can read it");
        let Some(Packet::Locked(p)) = read(&packet) else { panic!() };
        assert_eq!(unlock(&mut b, p, 0).unwrap().1, b"\x02turn sending on");
        assert!(unlock(&mut b, p, 0).is_none(), "it was played again");
        let mut changed = lock(&session, b"\x02turn sending off").unwrap();
        *changed.last_mut().unwrap() ^= 1;
        let Some(Packet::Locked(p)) = read(&changed) else { panic!() };
        assert!(unlock(&mut b, p, 0).is_none(), "somebody changed it");
    }
}
