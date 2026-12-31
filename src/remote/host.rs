//! The station: answers the PCs that may steer it, and does what they ask, as far as the rules allow it.
//!
//! It never begins to talk by itself, and without the tick in the settings it does not even listen.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use shackpatch::pairing::{CODE_LASTS_NS, Host as Code, HostState, Welcome, random_code};
use shackpatch::secure::{Sessions, StationKey};
use shackpatch::wire::{self as shack, Datagram, Kind, good_id};

use super::act::Act;
use super::picture::{Around, Sent};
use super::pipe::{In, Out};
use super::wire::{self, Beat, Command, Here, Iam, LARGEST, No, Packet, Said};
use super::{Clock, PORT, Remote, RemoteSettings, own_name};
use crate::engine::Engine;
use crate::station::{LetGo, Steered};
use crate::time::now;

/// A command is for this moment. When it was so long under way, it is not done any more.
const LATE_MS: u64 = 10_000;
/// How often the remote hears of the station, and how often a new picture is made.
const BEAT_MS: u64 = 250;
/// A command is never longer than this. The longest one has the whole list of frequencies in it.
const LONGEST: usize = 128 << 10;
const TOO_MUCH: &str = "Not done: that is more than this program can keep.";
/// With more than this under way, nothing is added to a pipe.
const FULL: usize = 48_000;
/// The three pipes to a remote: what is on the screen, the log and the contacts, and the waterfall.
pub const SCREEN: u8 = 0;
pub const BOOKS: u8 = 1;
pub const FALL: u8 = 2;

/// How it goes with a remote, for the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Away,
    /// It is there, but does not steer.
    There,
    Good,
    Slow,
    /// It steers, but was not heard for a few seconds.
    Silent,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// Why nobody can find this PC, though it is allowed.
    pub trouble: Option<String>,
    /// The code for a new remote, and how long it is still good, in seconds.
    pub code: Option<(String, u32)>,
    /// What came of the last code.
    pub said: Option<String>,
    /// How it goes with every remote, by its id.
    pub lines: Vec<(String, Line)>,
}

enum Ask {
    Add,
    NoAdd,
}

pub struct Host {
    pub view: Mutex<View>,
    asks: Mutex<Vec<Ask>>,
    /// Counts the calls for which there is a sound.
    pub rings: AtomicU64,
    /// Where it listens. In a test run that is another one, and only on this PC. 0: anywhere free, and then this says where.
    pub port: AtomicU16,
    /// The version that this program says it is. A test can say another one.
    pub version: Mutex<String>,
}

impl Host {
    pub fn new(test: bool) -> Host {
        Host { view: Mutex::default(), asks: Mutex::default(), rings: AtomicU64::new(0), port: AtomicU16::new(if test { 0 } else { PORT }), version: Mutex::new(env!("CARGO_PKG_VERSION").into()) }
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    /// Shows a code for one new remote.
    pub fn add(&self) {
        self.asks.lock().unwrap().push(Ask::Add);
    }

    pub fn no_add(&self) {
        self.asks.lock().unwrap().push(Ask::NoAdd);
    }
}

/// One remote that has a key.
struct Known {
    is: Remote,
    sessions: Sessions,
    at: Option<SocketAddr>,
    /// When something of it came last.
    came: u64,
    /// The clock of the remote in its last word, for the answer.
    echo: u64,
    /// The mark of the last beat. Two in the same millisecond have to differ, or the second one looks like an old one.
    mark: u64,
    version_ok: bool,
    /// Why it does not steer.
    no: Option<No>,
    /// The last command that was done or refused, and the last stop. A time of steering has a number from the same row.
    done: u64,
    stopped: u64,
    refused: Option<(u64, String)>,
}

impl Known {
    fn new(is: &Remote, key: StationKey, me: &str) -> Known {
        Known { is: is.clone(), sessions: Sessions::new(key, me.into()), at: None, came: 0, echo: 0, mark: 0, version_ok: false, no: None, done: 0, stopped: 0, refused: None }
    }

    /// Every number counts once, and only when it is higher than all before it.
    fn takes(&mut self, command: u64) -> bool {
        let new = command > self.done;
        self.done = self.done.max(command);
        new
    }

    /// The same for a stop. What was asked before it does not count any more.
    fn takes_stop(&mut self, number: u64) -> bool {
        let new = number > self.stopped;
        if new {
            (self.stopped, self.done) = (number, self.done.max(number));
        }
        new
    }
}

/// What goes on with the one that steers.
struct Steering {
    id: String,
    turn: u64,
    /// The clock of the remote when it began.
    began: u64,
    touches: u64,
    out: [Out; 3],
    into: In,
    sent: Sent,
    /// There and back, in milliseconds.
    trip: u64,
    beat: u64,
    picture: u64,
}

impl Steering {
    fn new(id: &str, h: &Here, trip: u64) -> Steering {
        Steering { id: id.into(), turn: h.turn, began: h.at, touches: h.touches, out: Default::default(), into: In::up_to(LONGEST), sent: Sent::default(), trip, beat: 0, picture: 0 }
    }
}

/// A code on the screen, and the key for whoever types it.
struct Adding {
    code: Code,
    welcome: Welcome,
    asked: Asked,
}

/// Which id belongs to an exchange, as the library took it: the number of the exchange, what the library answered, and the
/// id. Everybody on the network can send an Ask with any number and any id.
#[derive(Default)]
struct Asked(Vec<([u8; 16], Vec<u8>, String)>);

impl Asked {
    /// The library answered this Ask. To the same number it says the same again, and then only the first one counts.
    fn answered(&mut self, ask: &[u8], answer: &[u8]) {
        let (Some(number), Datagram::Message(Kind::PairAnswer, said)) = (ask.first_chunk::<16>().copied(), shack::read(answer)) else { return };
        let Some(id) = ask.get(49..).and_then(|b| std::str::from_utf8(b).ok()).filter(|id| good_id(id)) else { return };
        if self.0.iter().any(|(n, a, _)| *n == number && a == said) {
            return;
        }
        self.0.retain(|(n, ..)| *n != number);
        self.0.push((number, said.into(), id.into()));
        // The library remembers fewer than this.
        let most = self.0.len().saturating_sub(32);
        self.0.drain(..most);
    }

    fn id(&self, number: &[u8]) -> Option<&str> {
        self.0.iter().find(|(n, ..)| number.starts_with(n)).map(|(.., id)| id.as_str())
    }
}

/// The new remote, and what to say about it. The code is used up now, so when it cannot be kept, somebody has to know.
fn joined(id: Option<&str>, name: &str, key: &StationKey) -> (Option<Remote>, String) {
    let new = id.ok_or_else(|| anyhow::anyhow!("this PC does not know which one it was")).and_then(|id| Remote::new(id, name, key, None));
    match new {
        Ok(new) => (Some(new), format!("{name} is joined.")),
        Err(e) => (None, format!("{name} typed the code, but it cannot be kept: {e:#}. Click \"Add a remote\" again for a new code.")),
    }
}

struct Running {
    socket: UdpSocket,
    known: Vec<Known>,
    steering: Option<Steering>,
    adding: Option<Adding>,
}

fn listen(test: bool, port: u16) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((if test { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED }, port))?;
    socket.set_read_timeout(Some(Duration::from_millis(15)))?;
    Ok(socket)
}

/// Runs as long as the program.
pub fn run(e: &Arc<Engine>) {
    let host = &e.host;
    let clock = Clock::new();
    let mut running: Option<Running> = None;
    let mut tried = 0;
    while !e.is_stopping() {
        let set = e.remote_settings();
        if !set.allow {
            if let Some(mut r) = running.take() {
                r.end(e, LetGo::Here);
                r.goodbye(e, &clock, &No::Stopped);
                *host.view.lock().unwrap() = View::default();
                e.changed();
            }
            host.asks.lock().unwrap().clear();
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        let Some(r) = &mut running else {
            if clock.ms() >= tried + 2000 || tried == 0 {
                tried = clock.ms();
                let port = host.port.load(Relaxed);
                match listen(e.is_test(), port) {
                    Ok(socket) => {
                        if let Ok(at) = socket.local_addr() {
                            host.port.store(at.port(), Relaxed);
                        }
                        host.view.lock().unwrap().trouble = None;
                        running = Some(Running { socket, known: vec![], steering: None, adding: None });
                    }
                    Err(_) => host.view.lock().unwrap().trouble = Some(format!("Another program on this PC uses port {port}, so no remote can find this PC now.")),
                }
                e.changed();
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        r.follow(e, &set, &clock);
        r.hear(e, &set, &clock);
        r.work(e, &set, &clock);
        r.show(e, &clock);
    }
    if let Some(mut r) = running {
        r.end(e, LetGo::Here);
        r.goodbye(e, &clock, &No::Silent);
    }
}

impl Running {
    /// The list of remotes is the one in the settings.
    fn follow(&mut self, e: &Arc<Engine>, set: &RemoteSettings, clock: &Clock) {
        if self.known.iter().map(|k| &k.is).eq(&set.remotes) {
            return;
        }
        let gone: Vec<String> = self.known.iter().filter(|k| !set.remotes.contains(&k.is)).map(|k| k.is.id.clone()).collect();
        if self.steering.as_ref().is_some_and(|s| gone.contains(&s.id)) {
            self.end(e, LetGo::Here);
        }
        for k in self.known.iter_mut().filter(|k| gone.contains(&k.is.id)) {
            k.no = Some(No::Removed);
        }
        if !gone.is_empty() {
            self.last_word(e, clock, &gone);
        }
        let id = &e.config().id;
        let old = std::mem::take(&mut self.known);
        let mut old: Vec<Known> = old.into_iter().filter(|k| set.remotes.contains(&k.is)).collect();
        for is in &set.remotes {
            let known = old.iter().position(|k| k.is == *is).map(|i| old.swap_remove(i));
            let new = || {
                Some(Known::new(is, is.open()?, id))
            };
            self.known.extend(known.or_else(new));
        }
    }

    fn hear(&mut self, e: &Arc<Engine>, set: &RemoteSettings, clock: &Clock) {
        let mut b = [0; 2048];
        for _ in 0..200 {
            // Windows also says here that somebody else is gone. That ends nothing.
            let Ok((n, from)) = self.socket.recv_from(&mut b) else { return };
            if n > LARGEST + 100 {
                continue;
            }
            match wire::read(&b[..n]) {
                Some(Packet::Who(w)) if w.id != e.config().id => {
                    let adding = self.adding.as_ref().is_some_and(|a| a.code.waiting(clock.ns()));
                    let i = Iam { id: e.config().id, name: own_name(&e.copy_name()), version: e.host.version.lock().unwrap().clone(), adding };
                    let _ = self.socket.send_to(&wire::iam(&i), from);
                }
                Some(Packet::Open(kind @ (Kind::PairAsk | Kind::PairProve), body)) => self.join(e, kind, body, from, clock),
                Some(Packet::Open(Kind::Start, body)) => {
                    for k in &mut self.known {
                        let id = k.is.id.clone();
                        if let Some((_, answer)) = k.sessions.on_start(body, clock.ns(), |who| who == id) {
                            let _ = self.socket.send_to(&wire::wrap(&answer), from);
                            // Its program may have started again, with another clock.
                            k.echo = 0;
                            break;
                        }
                    }
                }
                Some(Packet::Locked(p)) => {
                    let opened = self.known.iter_mut().find_map(|k| {
                        let (session, plain) = wire::unlock(&mut k.sessions, p, clock.ns())?;
                        (session.member == k.is.id).then(|| (k.is.id.clone(), plain))
                    });
                    if let Some((id, plain)) = opened {
                        self.said(e, set, &id, &plain, from, clock);
                    }
                }
                _ => {}
            }
            if self.socket.set_nonblocking(true).is_err() {
                return;
            }
        }
    }

    /// Somebody types the code.
    fn join(&mut self, e: &Arc<Engine>, kind: Kind, body: &[u8], from: SocketAddr, clock: &Clock) {
        let Some(a) = &mut self.adding else { return };
        let was = matches!(a.code.state(clock.ns()), HostState::Added(_));
        if let Some(answer) = a.code.on_message(kind, body, &a.welcome, clock.ns()) {
            if kind == Kind::PairAsk {
                a.asked.answered(body, &answer);
            }
            let _ = self.socket.send_to(&wire::wrap(&answer), from);
        }
        if let (false, HostState::Added(name)) = (was, a.code.state(clock.ns())) {
            let (new, said) = joined(a.asked.id(body), &name, &a.welcome.key);
            if let Some(new) = new {
                e.change(|c| {
                    c.remote.remotes.retain(|r| r.id != new.id);
                    c.remote.remotes.push(new);
                });
            }
            e.host.view.lock().unwrap().said = Some(said);
        }
    }

    fn said(&mut self, e: &Arc<Engine>, set: &RemoteSettings, id: &str, plain: &[u8], from: SocketAddr, clock: &Clock) {
        let t = clock.ms();
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        (k.at, k.came) = (Some(from), t);
        // Before anything else, because another version may mean something else with the rest.
        if let Some(theirs) = wire::version_in(plain) {
            let ours = e.host.version.lock().unwrap().clone();
            k.version_ok = theirs == ours;
            if !k.version_ok {
                k.no = Some(No::Version(ours));
                if self.steering.as_ref().is_some_and(|s| s.id == id) {
                    self.end(e, LetGo::Left);
                }
                return self.beat(e, id, clock);
            }
        }
        if !k.version_ok {
            return;
        }
        match Said::read(plain) {
            Some(Said::Here(h)) => self.here(e, set, id, h, clock),
            Some(Said::Piece { pipe: 0, turn, number, last, data }) => {
                let Some(s) = self.steering.as_mut().filter(|s| s.id == id && s.turn as u32 == turn) else { return };
                let whole = s.into.piece(number, last, &data);
                for m in whole {
                    match serde_json::from_slice::<Command>(&m) {
                        Ok(c) => self.command(e, id, c, clock),
                        Err(_) => self.unreadable(e, id, &m, clock),
                    }
                }
            }
            Some(Said::Came { pipe, turn, next, more }) => {
                if let Some(s) = self.steering.as_mut().filter(|s| s.id == id && s.turn as u32 == turn)
                    && let Some(o) = s.out.get_mut(pipe as usize)
                {
                    o.came(next, more);
                }
            }
            _ => {}
        }
    }

    /// The remote is there. It may want to steer, and it may want to stop something.
    fn here(&mut self, e: &Arc<Engine>, set: &RemoteSettings, id: &str, h: Here, clock: &Clock) {
        let t = clock.ms();
        let limit = set.silence_s as u64 * 1000;
        // Counted from what it heard of this PC, so that a packet that hung about somewhere does not say that somebody is
        // there now. A mark can be a moment ahead of the clock.
        let age = if (1..=t + 10).contains(&h.mark) { t.saturating_sub(h.mark) } else { u64::MAX };
        let steers = self.steering.as_ref().map(|s| (s.id.clone(), s.turn, s.began));
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        k.echo = h.at.max(k.echo);
        let name = k.is.name.clone();
        let mut answer = false;
        if let Some((number, what)) = h.stop {
            answer = k.stopped < number;
            self.stop(e, id, number, what);
        }
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        match &steers {
            Some((who, turn, began)) if who == id => {
                if h.turn == 0 && h.at > *began || h.turn > *turn {
                    // It stopped, or its program started again.
                    self.end(e, LetGo::Left);
                    answer = true;
                } else if h.turn == *turn && age < limit {
                    let there = now() - age as i64;
                    let mut s = e.lock();
                    if let Some(x) = s.steered.as_mut().filter(|x| x.turn == *turn) {
                        // An old packet that comes late takes nothing back.
                        x.heard = there.max(x.heard.min(now()));
                    }
                    drop(s);
                    let s = self.steering.as_mut().expect("it steers");
                    let trip = t.saturating_sub(h.mark + h.held);
                    s.trip = if trip < s.trip { (s.trip + trip) / 2 } else { s.trip + (trip - s.trip) / 8 };
                    if h.touches > s.touches {
                        s.touches = h.touches;
                        // Without the tick, only somebody at this PC keeps sending on.
                        if set.may_send {
                            e.lock().switch.touched(now());
                        }
                    }
                }
            }
            _ if h.turn == 0 => k.no = None,
            _ if h.turn <= k.done => {}
            Some((who, ..)) => {
                let who = set.remotes.iter().find(|r| r.id == *who).map(|r| r.name.clone()).unwrap_or_default();
                answer |= k.no.is_none();
                k.no = Some(No::Busy(who));
            }
            None if age < limit => {
                (k.done, k.no, k.refused) = (h.turn, None, None);
                let heard = now() - age as i64;
                self.steering = Some(Steering::new(id, &h, t.saturating_sub(h.mark + h.held)));
                let mut s = e.lock();
                s.steer(Steered { name: name.clone(), turn: h.turn, heard, limit_ms: limit as i64 });
                s.say(now(), format!("{name} steers this PC now."));
                drop(s);
                e.changed();
                answer = true;
            }
            None => {}
        }
        // Whoever does not steer gets an answer to every word, and the other one hears of this PC all the time.
        if answer || !self.steering.as_ref().is_some_and(|s| s.id == id) {
            self.beat(e, id, clock);
        }
    }

    /// A stop counts for whoever has a key, whatever else goes on.
    fn stop(&mut self, e: &Arc<Engine>, id: &str, number: u64, what: wire::Stop) {
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        if !k.takes_stop(number) {
            return;
        }
        let all = [(what.sending, Act::Sending(false)), (what.contact, Act::Stop), (what.tone, Act::Tune(false))];
        all.into_iter().filter(|(wanted, _)| *wanted).for_each(|(_, act)| perform(e, act));
        e.changed();
    }

    /// A command that is longer than it may be, or that makes no sense. The remote hears that it was not done.
    fn unreadable(&mut self, e: &Arc<Engine>, id: &str, b: &[u8], clock: &Clock) {
        let Some(number) = Command::number_in(b) else { return };
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        if k.takes(number) {
            k.refused = Some((number, TOO_MUCH.into()));
            self.beat(e, id, clock);
        }
    }

    fn command(&mut self, e: &Arc<Engine>, id: &str, c: Command, clock: &Clock) {
        if let Some((number, what)) = c.stop {
            self.stop(e, id, number, what);
        }
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        if !k.takes(c.number) {
            return;
        }
        let turn = self.steering.as_ref().map_or(0, |s| s.turn);
        if let Err(why) = may(e, &c, turn, clock.ms()) {
            k.refused = Some((c.number, why.into()));
        } else {
            let (on, name) = (c.act == Act::Sending(true), k.is.name.clone());
            // The same as a click here, only that it says who it was.
            let was = e.lock().switch.is_on();
            perform(e, c.act);
            let mut s = e.lock();
            if (on || !was) && s.switch.is_on() {
                if s.stops == c.stops {
                    s.sending_by = Some(name);
                } else {
                    // Somebody stopped at this very moment.
                    s.set_sending(false, now());
                }
            }
        }
        e.changed();
        self.beat(e, id, clock);
        if let Some(s) = &mut self.steering {
            s.picture = 0;
        }
    }

    /// It does not steer any more.
    fn end(&mut self, e: &Arc<Engine>, why: LetGo) {
        let Some(s) = self.steering.take() else { return };
        let mut station = e.lock();
        let why = station.let_go.filter(|(turn, _)| *turn == s.turn).map_or(why, |(_, w)| w);
        station.let_go(why, now());
        drop(station);
        if let Some(k) = self.known.iter_mut().find(|k| k.is.id == s.id) {
            k.no = match why {
                LetGo::Left => None,
                LetGo::Here => Some(No::Stopped),
                LetGo::Silent => Some(No::Silent),
            };
        }
        e.changed();
    }

    fn work(&mut self, e: &Arc<Engine>, set: &RemoteSettings, clock: &Clock) {
        for a in std::mem::take(&mut *e.host.asks.lock().unwrap()) {
            e.host.view.lock().unwrap().said = None;
            self.adding = match a {
                Ask::NoAdd => None,
                Ask::Add => {
                    let c = e.config();
                    let welcome = Welcome { key: StationKey::new_random(), station: own_name(&e.copy_name()), members: vec![] };
                    Some(Adding { code: Code::new(c.id, random_code(), CODE_LASTS_NS, clock.ns()), welcome, asked: Asked::default() })
                }
            };
        }
        self.known.iter_mut().for_each(|k| k.sessions.expire(clock.ns()));
        let t = clock.ms();
        // Somebody at this PC ended it, or it was silent for too long.
        let gone = |s: &Steering| e.lock().steered.as_ref().is_none_or(|x| x.turn != s.turn);
        if let Some(id) = self.steering.as_ref().filter(|s| gone(s)).map(|s| s.id.clone()) {
            self.end(e, LetGo::Here);
            self.beat(e, &id, clock);
        }
        let Some(s) = &self.steering else { return };
        {
            let mut station = e.lock();
            if let Some(x) = &mut station.steered {
                x.limit_ms = set.silence_s as i64 * 1000;
            }
            if !set.may_send && station.sending_by.is_some() {
                station.set_sending(false, now());
            }
        }
        if t >= s.beat + BEAT_MS {
            let id = s.id.clone();
            self.beat(e, &id, clock);
        }
        self.picture(e, clock);
        self.flush(clock);
    }

    /// What is new on the screen goes in the pipes.
    fn picture(&mut self, e: &Arc<Engine>, clock: &Clock) {
        let t = clock.ms();
        let Some(s) = self.steering.as_mut().filter(|s| t >= s.picture + BEAT_MS) else { return };
        s.picture = t;
        let done = self.known.iter().find(|k| k.is.id == s.id).map_or(0, |k| k.done);
        let config = e.config();
        let (radio, listening, busy) = (e.radio_view(), e.is_listening(), e.is_busy());
        let station = e.lock();
        let around = Around { output: station.output.name(), on_air: station.output.on_air(), radio, listening, busy };
        if s.out[SCREEN as usize].left() < FULL {
            let small = s.sent.small(&station, &config, &around, done, now());
            if !small.is_empty() {
                s.out[SCREEN as usize].push(&wire::pack(&small));
            }
            let periods = s.sent.periods(&station, 40);
            if !periods.is_empty() {
                s.out[SCREEN as usize].push(&wire::pack(&periods));
            }
            let lines = s.sent.for_you(&station, 100);
            if !lines.is_empty() {
                s.out[SCREEN as usize].push(&wire::pack(&lines));
            }
        }
        let books = if s.out[BOOKS as usize].left() < FULL { s.sent.books(&station) } else { None };
        let left = s.out[FALL as usize].left();
        let rows = s.sent.rows(&station, left > FULL / 2);
        let older = if left == 0 { s.sent.older_rows(&station) } else { None };
        drop(station);
        if let Some(b) = books {
            s.out[BOOKS as usize].push(&wire::pack(&b));
        }
        rows.into_iter().chain(older).for_each(|r| s.out[FALL as usize].push(&r));
    }

    /// Sends what is due in the pipes, and what came.
    fn flush(&mut self, clock: &Clock) {
        let Some(s) = &mut self.steering else { return };
        let Some(k) = self.known.iter().find(|k| k.is.id == s.id) else { return };
        let (Some(at), Some(session)) = (k.at, k.sessions.current(&s.id)) else { return };
        let turn = s.turn as u32;
        let send = |plain: &[u8]| {
            if let Some(p) = wire::lock(session, plain) {
                let _ = self.socket.send_to(&p, at);
            }
        };
        if let Some((next, more)) = s.into.tell() {
            send(&Said::Came { pipe: 0, turn, next, more }.bytes());
        }
        for (pipe, out) in s.out.iter_mut().enumerate() {
            out.due(clock.ms(), s.trip, |number, last, data| send(&wire::piece(pipe as u8, turn, number, last, data)));
        }
    }

    /// Tells a remote how things are now.
    fn beat(&mut self, e: &Arc<Engine>, id: &str, clock: &Clock) {
        let t = clock.ms();
        let Some(k) = self.known.iter_mut().find(|k| k.is.id == id) else { return };
        k.mark = t.max(k.mark + 1);
        let (Some(at), Some(session)) = (k.at, k.sessions.current(id)) else { return };
        let steering = self.steering.as_mut().filter(|s| s.id == id);
        let set = e.remote_settings();
        let mut b = Beat { version: e.host.version.lock().unwrap().clone(), no: k.no.clone(), mark: k.mark, echo: k.echo, held: t.saturating_sub(k.came), now: now(), done: k.done, stopped: k.stopped, refused: k.refused.clone(), may_send: set.may_send, silence: set.silence_s, ..Beat::default() };
        if let Some(s) = steering {
            (b.turn, b.no, s.beat) = (s.turn, None, t);
            let station = e.lock();
            (b.stops, b.sending, b.goes_off) = (station.stops, station.switch.is_on(), station.switch.goes_off());
            (b.on_air, b.level_db, b.rings) = (station.on_air.clone(), station.level_db, e.host.rings.load(Relaxed));
        }
        if let Some(p) = wire::lock(session, &Said::Beat(b).bytes()) {
            let _ = self.socket.send_to(&p, at);
        }
    }

    /// The last word to everybody who was there a moment ago.
    fn goodbye(&mut self, e: &Arc<Engine>, clock: &Clock, why: &No) {
        let ids: Vec<String> = self.known.iter().map(|k| k.is.id.clone()).collect();
        self.known.iter_mut().for_each(|k| k.no = Some(why.clone()));
        self.last_word(e, clock, &ids);
    }

    /// After this nothing comes any more, so it goes out more than once.
    fn last_word(&mut self, e: &Arc<Engine>, clock: &Clock, ids: &[String]) {
        for i in 0..3 {
            std::thread::sleep(Duration::from_millis(i * 15));
            ids.iter().for_each(|id| self.beat(e, id, clock));
        }
    }

    /// How it goes, for the settings.
    fn show(&mut self, e: &Arc<Engine>, clock: &Clock) {
        let _ = self.socket.set_nonblocking(false);
        let t = clock.ms();
        let line = |k: &Known| match self.steering.as_ref().filter(|s| s.id == k.is.id) {
            Some(_) if t > k.came + 3000 => Line::Silent,
            Some(s) if s.trip > 1500 => Line::Slow,
            Some(_) => Line::Good,
            None if k.came > 0 && t < k.came + 3000 => Line::There,
            None => Line::Away,
        };
        let state = self.adding.as_ref().map(|a| (a.code.state(clock.ns()), a.code.code().to_string()));
        let mut v = e.host.view.lock().unwrap();
        let mut new = View { lines: self.known.iter().map(|k| (k.is.id.clone(), line(k))).collect(), code: None, ..v.clone() };
        match state {
            Some((HostState::Waiting { left_ns, .. }, code)) => new.code = Some((code, left_ns.div_ceil(1_000_000_000) as u32)),
            Some((HostState::Dead, _)) => new.said = Some("Three wrong codes were typed. Click \"Add a remote\" again for a new one.".into()),
            Some((HostState::Expired, _)) => new.said = Some("The two minutes are over. Click \"Add a remote\" again for a new code.".into()),
            _ => {}
        }
        if *v != new {
            *v = new;
            drop(v);
            e.changed();
        }
    }
}

/// Does this for a remote. Without the tick it does not count as somebody who is at this PC.
fn perform(e: &Arc<Engine>, act: Act) {
    let may_send = e.remote_settings().may_send;
    let as_who = |hand, remote| {
        let mut s = e.lock();
        (s.by_hand, s.by_remote) = (hand, remote);
    };
    as_who(may_send, true);
    act.perform(e, now(), may_send);
    as_who(true, false);
}

/// Whether a command can be done now. All of it at the station, whatever the remote believes.
fn may(e: &Arc<Engine>, c: &Command, turn: u64, now_ms: u64) -> Result<(), &'static str> {
    let config = e.config();
    let set = &config.remote;
    let s = e.lock();
    if !set.allow || s.steered.as_ref().is_none_or(|x| x.turn != turn) {
        return Err("Not done: this PC does not steer the station any more.");
    }
    if now_ms.saturating_sub(c.mark) > LATE_MS {
        return Err("Not done: it came too late at the station.");
    }
    if c.act.is_only_there() {
        return Err("Not done: that can only be changed at the station PC.");
    }
    if c.act.is_too_much(&config, now()) {
        return Err(TOO_MUCH);
    }
    if c.act.starts() && c.stops != s.stops {
        return Err("Not done: somebody at the station stopped just before that.");
    }
    if !set.may_send && matches!(c.act, Act::Sending(true) | Act::Tune(true)) {
        return Err("Not done: sending is only turned on at the station PC.");
    }
    // The number of the next contact in a contest goes out too.
    let number = match &c.act {
        Act::Log(entry) => s.changes_the_number(entry.as_deref()),
        Act::LogNow => s.set.rules.activity.is_contest(),
        _ => false,
    };
    if !set.may_send && s.switch.is_on() && (c.act.starts() || number) {
        return Err("Not done: sending is on, and only somebody at the station PC can change what goes out.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rule 2: the station says so when the code is used up and there is no new remote.
    #[test]
    fn a_code_that_is_used_up_for_nothing_is_said() {
        let key = StationKey::new_random();
        let (new, said) = joined(None, "LAPTOP", &key);
        assert!(new.is_none() && said.starts_with("LAPTOP typed the code, but it cannot be kept") && said.contains("Add a remote"));
        assert!(joined(Some("a"), "LAPTOP", &key).0.is_some_and(|r| r.id == "a"));
    }

    #[test]
    fn an_exchange_keeps_its_first_id() {
        let ask = |number: u8, id: &str| [&[number; 16][..], &[0; 33], id.as_bytes()].concat();
        let answer = |number: u8, said: u8| shack::message(Kind::PairAnswer, &[&[number; 16], &[said; 33]]);
        let mut a = Asked::default();
        a.answered(&ask(1, "right"), &answer(1, 5));
        a.answered(&ask(1, "wrong"), &answer(1, 5));
        a.answered(&ask(2, "other"), &answer(2, 6));
        a.answered(&ask(3, ""), &answer(3, 6));
        a.answered(&ask(4, "refused"), &shack::message(Kind::PairNo, &[&[4; 16], &[3]]));
        assert_eq!([1, 2, 3, 4].map(|n| a.id(&[n; 40])), [Some("right"), Some("other"), None, None]);
        // The library forgot the first one, and began anew with the same number.
        a.answered(&ask(1, "new"), &answer(1, 7));
        assert_eq!(a.id(&[1; 16]), Some("new"));
    }

    /// Rule 7, also when a packet opens.
    #[test]
    fn a_number_counts_once() {
        let mut k = Known::new(&Remote::default(), StationKey::new_random(), "me");
        assert!(k.takes(7) && !k.takes(7) && !k.takes(6) && k.takes(8));
        // A stop also counts for a command that is still under way, and one that comes twice does nothing.
        assert!(k.takes_stop(10) && !k.takes(9) && !k.takes_stop(10) && !k.takes_stop(3) && k.takes(11));
        // A stop that comes after a newer command still counts.
        k.takes(20);
        assert!(k.takes_stop(15) && !k.takes(20) && k.done == 20);
    }
}
