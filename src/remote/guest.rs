//! The remote: finds a station, joins it, and shows its screen.
//!
//! What is on the screen is a second [`Engine`] that does nothing itself. It gets what the station shows, and passes on
//! what somebody does with it. It never says that sending is off before the station said so.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Map;
use shackpatch::pairing::{Join, Refusal};
use shackpatch::secure::Sessions;
use shackpatch::wire::Kind;

use super::act::{self, Act};
use super::picture::{self, Around, Books, Pieces};
use super::pipe::{In, Out};
use super::wire::{self, Beat, Command, Here, No, Packet, Said, Stop};
use super::{Clock, PORT, Remote, own_name};
use crate::config::Config;
use crate::engine::Engine;
use crate::sending::Output;
use crate::time::{Ms, now};
use crate::update::release::Version;

/// "I am here" goes out so often. The station needs it every second, and some get lost.
const HERE_MS: u64 = 250;
/// A stop is said so often until the station confirms it.
const STOP_MS: u64 = 100;
/// A command goes out again after about this, also when the line is slower. It is small and counts only once, and the
/// station refuses one that comes too late.
const AGAIN_MS: u64 = 800;
/// Without a word of the station for so long there is no line.
const LOST_MS: u64 = 3000;
/// What is on the screen is older than this: the line is slow.
const SLOW_MS: u64 = 1000;
/// Changes of a setting, as by dragging, go together for so long.
const TOGETHER_MS: u64 = 150;

/// A PC that can be steered.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub version: String,
    /// It shows a code now.
    pub adding: bool,
    pub address: SocketAddr,
    /// It is at the address that the user typed. Otherwise it was found on the network.
    pub typed: bool,
    pub at: u64,
}

/// For the page in the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub found: Vec<Found>,
    pub joining: bool,
    /// What came of the code, or why it does not steer.
    pub said: Option<String>,
    /// The PC that this one joined answers now.
    pub there: bool,
    /// It asks that PC now whether it can steer.
    pub asking: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Good,
    /// What is on the screen is so old, in milliseconds.
    Slow(u64),
    /// Nothing came for so long.
    Lost(u64),
}

/// How it goes with steering, for the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Steer {
    pub name: String,
    pub line: Line,
    /// The time at the station, now and when it last said something.
    pub now: Ms,
    pub seen: Ms,
    /// A stop is under way, and the station did not confirm it yet.
    pub stopping: Stop,
    /// The same for turning sending on.
    pub starting: bool,
    pub may_send: bool,
    pub silence_s: u32,
}

/// What a message would go to: the radio of the station. Nothing goes out here.
#[derive(Default)]
pub struct Far {
    pub name: String,
    pub on_air: bool,
}

impl Output for Far {
    fn name(&self) -> String {
        self.name.clone()
    }
    fn on_air(&self) -> bool {
        self.on_air
    }
    fn send(&mut self, _: Ms, _: &str, _: Vec<f32>) -> anyhow::Result<()> {
        anyhow::bail!("this is only the screen of another PC")
    }
}

#[derive(Default)]
pub struct Guest {
    state: Mutex<State>,
    mirror: Mutex<Option<Arc<Engine>>>,
    /// In a test run: where a station is on this PC. 0: nowhere.
    pub near: AtomicU16,
    own_changed: AtomicBool,
}

struct Asked {
    join: Join,
    id: String,
}

#[derive(Default)]
struct State {
    /// The page with what was found was on the screen then.
    looked: Option<Instant>,
    typed: String,
    found: Vec<Found>,
    code: Option<(Found, String)>,
    joining: Option<Asked>,
    said: Option<String>,
    there: Option<Instant>,
    /// The user wants to steer.
    wants: bool,
    link: Option<Link>,
    around: Around,
    /// For pictures.
    pretend: Option<Steer>,
    /// What was asked meanwhile. It goes nowhere.
    asked: Vec<Act>,
}

/// The line to the station while this PC steers it, or tries to.
struct Link {
    station: Remote,
    /// Of this program.
    version: String,
    sessions: Sessions,
    clock: Clock,
    /// Where it may be. The first is where it was heard last.
    at: Vec<SocketAddr>,
    started: u64,
    /// The first time of these, and when the key came that is used now.
    knocked: u64,
    keyed: u64,
    said_here: u64,
    /// The time of steering, since when it is asked for, and whether the station agreed.
    turn: u64,
    asked: u64,
    granted: bool,
    /// The last number of anything.
    number: u64,
    /// The last beat, and when it came.
    beat: Beat,
    came: u64,
    trip: u64,
    out: Out,
    into: [In; 3],
    /// What came before the word that this PC steers: on the way one packet can pass another.
    early: Vec<News>,
    touches: u64,
    stop: Option<(u64, Stop)>,
    on: Option<u64>,
    /// Settings that the user changed: not sent yet, and sent but not in the picture yet.
    wishes: Pieces,
    wished: u64,
    sent: Vec<(u64, Pieces)>,
    /// The settings of the station.
    settings: Pieces,
    /// A picture of this time of steering is there.
    shown: bool,
    rings: u64,
    refused: u64,
    /// It ends. The station still has to hear that.
    leaving: Option<u64>,
}

impl Link {
    fn new(station: &Remote, own: &Config, version: &str) -> Option<Link> {
        let clock = Clock::new();
        Some(Link {
            sessions: Sessions::new(station.open()?, own.id.clone()),
            at: station.address.into_iter().collect(),
            station: station.clone(),
            version: version.into(),
            number: clock.ms(),
            clock,
            started: 0,
            knocked: 0,
            keyed: 0,
            said_here: 0,
            turn: 0,
            asked: 0,
            granted: false,
            beat: Beat::default(),
            came: 0,
            trip: 200,
            out: Out::default(),
            into: Default::default(),
            early: vec![],
            touches: 1,
            stop: None,
            on: None,
            wishes: Map::new(),
            wished: 0,
            sent: vec![],
            settings: Map::new(),
            shown: false,
            rings: 0,
            refused: 0,
            leaving: None,
        })
    }

    fn next(&mut self) -> u64 {
        self.number = self.number.max(self.beat.done) + 1;
        self.number
    }

    /// Whether another key is needed. On a slow line the first word through a new one takes a while, and yet another key
    /// would throw away what is on its way.
    fn needs_key(&self) -> bool {
        self.sessions.current(&self.station.id).is_none() || self.clock.ms() > self.came.max(self.keyed) + LOST_MS + self.trip
    }

    fn line(&self) -> Line {
        let gap = self.clock.ms().saturating_sub(self.came);
        let old = gap.saturating_sub(HERE_MS) + self.trip / 2;
        match gap {
            LOST_MS.. => Line::Lost(gap),
            _ if old >= SLOW_MS => Line::Slow(old),
            _ => Line::Good,
        }
    }

    fn command(&mut self, act: Act) -> u64 {
        let number = self.next();
        let c = Command { number, mark: self.beat.mark, stops: self.beat.stops, stop: self.stop, act };
        self.out.push(&serde_json::to_vec(&c).expect("writing to memory"));
        number
    }

    /// The settings that were changed go to the station.
    fn wish(&mut self) {
        if !self.wishes.is_empty() {
            let wishes = std::mem::take(&mut self.wishes);
            let number = self.command(Act::Set(wishes.clone()));
            self.sent.push((number, wishes));
            self.wished = self.clock.ms();
        }
    }

    /// Asks to steer, for the first time or once more.
    fn ask(&mut self) {
        (self.turn, self.asked, self.granted, self.shown) = (self.next(), self.clock.ms(), false, false);
        (self.out, self.into, self.on) = (Out::default(), Default::default(), None);
        self.wishes.clear();
        self.sent.clear();
        self.early.clear();
    }

    fn steer(&self) -> Steer {
        let since = self.clock.ms().saturating_sub(self.came) as Ms;
        Steer {
            name: self.station.name.clone(),
            line: self.line(),
            now: self.beat.now + self.trip as Ms / 2 + since,
            seen: self.beat.now,
            stopping: self.stop.map(|s| s.1).unwrap_or_default(),
            starting: self.on.is_some(),
            may_send: self.beat.may_send,
            silence_s: self.beat.silence,
        }
    }
}

impl Guest {
    /// What was found and joined, for the settings. Only while somebody looks at that, this PC looks around.
    pub fn view(&self) -> View {
        let mut s = self.state.lock().unwrap();
        s.looked = Some(Instant::now());
        let there = s.there.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        View { found: s.found.clone(), joining: s.joining.is_some() || s.code.is_some(), said: s.said.clone(), there, asking: s.wants && !s.link.as_ref().is_some_and(|l| l.shown) }
    }

    /// Looks for a station at this address too.
    pub fn look_at(&self, address: &str) {
        let mut s = self.state.lock().unwrap();
        if s.typed != address {
            s.typed = address.into();
            s.found.retain(|f| !f.typed);
        }
    }

    /// The code that a station shows was typed.
    pub fn join(&self, station: &Found, code: &str) {
        let mut s = self.state.lock().unwrap();
        (s.code, s.said) = (Some((station.clone(), code.into())), None);
    }

    pub fn start(&self) {
        let mut s = self.state.lock().unwrap();
        (s.wants, s.said) = (true, None);
    }

    /// The user has enough of it. What this PC turned on goes off at the station.
    pub fn end(&self) {
        *self.mirror.lock().unwrap() = None;
        let mut s = self.state.lock().unwrap();
        s.wants = false;
        if let Some(l) = &mut s.link {
            l.leaving.get_or_insert(l.clock.ms());
            l.said_here = 0;
        }
    }

    /// The screen of the station that is steered now.
    pub fn mirror(&self) -> Option<Arc<Engine>> {
        self.mirror.lock().unwrap().clone()
    }

    /// How that goes. None: nothing is steered.
    pub fn steer(&self) -> Option<Steer> {
        let s = self.state.lock().unwrap();
        s.pretend.clone().or_else(|| s.link.as_ref().filter(|l| s.wants && l.came > 0).map(Link::steer))
    }

    pub fn around(&self) -> Around {
        self.state.lock().unwrap().around.clone()
    }

    /// For pictures and tests: what the screen asked for.
    pub fn asked(&self) -> Vec<Act> {
        std::mem::take(&mut self.state.lock().unwrap().asked)
    }

    /// For pictures and tests.
    pub fn pretend(&self, mirror: Arc<Engine>, steer: Steer, around: Around) {
        *self.mirror.lock().unwrap() = Some(mirror);
        let mut s = self.state.lock().unwrap();
        (s.pretend, s.around) = (Some(steer), around);
    }

    pub(crate) fn settings_changed(&self) {
        self.own_changed.store(true, Relaxed);
    }

    pub fn touched(&self) {
        if let Some(l) = &mut self.state.lock().unwrap().link {
            l.touches += 1;
        }
    }

    /// Asks the station to do something. A stop is always taken, whatever the line is.
    pub fn act(&self, what: Act) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        if let Some(p) = &s.pretend {
            let lost = matches!(p.line, Line::Lost(_)) && what.stops().is_none();
            s.asked.push(what);
            return if lost { Err("There is no line to the station now.") } else { Ok(()) };
        }
        let Some(l) = &mut s.link else { return Err("There is no line to the station now.") };
        if let Some(new) = what.stops() {
            let old = l.stop.map(|s| s.1).unwrap_or_default();
            let all = Stop { contact: old.contact | new.contact, sending: old.sending | new.sending, tone: old.tone | new.tone };
            l.stop = Some((l.next(), all));
            // At once, and nothing that was wanted before still counts.
            (l.said_here, l.on) = (0, None);
            return Ok(());
        }
        if !l.granted || matches!(l.line(), Line::Lost(_)) {
            return Err("There is no line to the station now.");
        }
        l.wish();
        let on = what == Act::Sending(true);
        let number = l.command(what);
        if on {
            l.on = Some(number);
        }
        Ok(())
    }
}

/// Somebody changed the settings on the screen of the station. Some belong to the station, and some to this PC.
pub fn change(own: &Arc<Engine>, mirror: &Arc<Engine>, f: impl FnOnce(&mut Config)) {
    let old = mirror.config();
    let mut new = old.clone();
    f(&mut new);
    changed(own, mirror, &old, &new);
}

fn changed(own: &Arc<Engine>, mirror: &Arc<Engine>, old: &Config, new: &Config) {
    let (theirs, mine) = act::split(old, new);
    if !mine.is_empty() {
        own.change(|c| act::keep_own(c, &mine));
    }
    if !theirs.is_empty() {
        let mut s = own.guest.state.lock().unwrap();
        if let Some(l) = s.link.as_mut().filter(|l| l.granted && !matches!(l.line(), Line::Lost(_))) {
            l.wishes.extend(theirs);
        }
    }
    settle(own, mirror);
}

/// The settings on the screen: those of the station, with what was changed here a moment ago, and the look of this PC.
fn settle(own: &Arc<Engine>, mirror: &Arc<Engine>) {
    let mine = own.config();
    let c = {
        let s = own.guest.state.lock().unwrap();
        let Some(l) = &s.link else { return };
        act::on_the_remote(&l.settings, &mine, l.sent.iter().map(|(_, m)| m.clone()).chain([l.wishes.clone()]))
    };
    if let Some(c) = c {
        mirror.pretend(c.clone());
        mirror.lock().set = c;
    }
    own.changed();
}

/// Everywhere that a station can hear this PC ask. A test run asks only on this PC.
fn everywhere(e: &Arc<Engine>) -> Vec<SocketAddr> {
    if e.is_test() {
        let near = e.guest.near.load(Relaxed);
        return if near == 0 { vec![] } else { vec![(Ipv4Addr::LOCALHOST, near).into()] };
    }
    let mut all = vec![Ipv4Addr::BROADCAST];
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = i.addr
            && !v4.ip.is_loopback()
        {
            all.extend(v4.broadcast);
        }
    }
    all.sort();
    all.dedup();
    all.into_iter().map(|ip| (ip, PORT).into()).collect()
}

/// What the user typed: an address, a name, and perhaps a port.
fn address_of(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(ip) = text.parse::<Ipv4Addr>() {
        return Some((ip, PORT).into());
    }
    if let Ok(a) = text.parse::<SocketAddr>() {
        return Some(a).filter(SocketAddr::is_ipv4);
    }
    let v4 = |mut all: std::vec::IntoIter<SocketAddr>| all.find(SocketAddr::is_ipv4);
    if text.contains(':') { text.to_socket_addrs().ok().and_then(v4) } else { (text, PORT).to_socket_addrs().ok().and_then(v4) }
}

/// The part that belongs to the thread.
struct Running {
    socket: Option<UdpSocket>,
    clock: Clock,
    asked: u64,
    /// The address that was typed last, and what it is.
    typed: (String, Option<SocketAddr>),
    /// This PC listened itself before it began to steer.
    listened: Option<bool>,
}

/// Something for the screen, that has to wait until nothing else is locked.
enum News {
    Screen(Pieces),
    Books(Books),
    Rows(Vec<u8>),
    Beat(Box<Beat>),
    Joined(Remote),
    Moved(SocketAddr),
    /// It does not steer any more, and why.
    Over(String),
    Granted,
    Refused(String),
    Ring,
}

/// Runs as long as the program.
pub fn run(e: &Arc<Engine>) {
    let guest = &e.guest;
    let set = e.remote_settings();
    if set.at_start && set.station.is_some() {
        guest.start();
    }
    let mut r = Running { socket: None, clock: Clock::new(), asked: 0, typed: Default::default(), listened: None };
    while !e.is_stopping() {
        let needed = {
            let s = guest.state.lock().unwrap();
            s.wants || s.link.is_some() || s.code.is_some() || s.joining.is_some() || s.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(4))
        };
        if !needed {
            r.socket = None;
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        if r.socket.is_none() {
            r.socket = open(e.is_test()).ok();
        }
        let Some(socket) = &r.socket else {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        };
        let packets = read(socket);
        r.look_around(e);
        let mut news = vec![];
        {
            let config = e.config();
            let mut s = guest.state.lock().unwrap();
            for (b, from) in packets {
                hear(&mut s, &b, from, r.typed.1, &r.clock, &mut news);
            }
            let socket = r.socket.as_ref().expect("it is open");
            join(e, &mut s, socket, &config, &r.clock, &mut news);
            link(e, &mut s, socket, &config, &mut news);
        }
        r.tell(e, news);
    }
    // The station hears that this PC goes.
    guest.end();
    let mut s = guest.state.lock().unwrap();
    if let (Some(socket), Some(l)) = (&r.socket, &mut s.link) {
        for _ in 0..3 {
            here(l, socket);
        }
    }
}

fn open(test: bool) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((if test { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED }, 0))?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(15)))?;
    Ok(socket)
}

fn read(socket: &UdpSocket) -> Vec<(Vec<u8>, SocketAddr)> {
    let mut all = vec![];
    let mut b = [0; 2048];
    while let Ok((n, from)) = socket.recv_from(&mut b) {
        all.push((b[..n].to_vec(), from));
        if all.len() >= 200 || socket.set_nonblocking(true).is_err() {
            break;
        }
    }
    let _ = socket.set_nonblocking(false);
    all
}

impl Running {
    /// Asks who is there, once a second. Not while the line is good, because then nobody needs it.
    fn look_around(&mut self, e: &Arc<Engine>) {
        let t = self.clock.ms();
        let joined = e.remote_settings().station;
        let typed = {
            let mut s = e.guest.state.lock().unwrap();
            s.found.retain(|f| t < f.at + 4000);
            if t < self.asked + 1000 || s.link.as_ref().is_some_and(|l| l.granted && !matches!(l.line(), Line::Lost(_))) {
                return;
            }
            s.typed.clone()
        };
        self.asked = t;
        if self.typed.0 != typed {
            // A name can take a moment, so not with anything locked.
            self.typed = (typed.clone(), address_of(&typed));
        }
        let Some(socket) = &self.socket else { return };
        let mut all = everywhere(e);
        all.extend(self.typed.1);
        all.extend(joined.and_then(|s| s.address));
        all.sort();
        all.dedup();
        for to in all.into_iter().filter(|a| !e.is_test() || a.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST)) {
            // A network that cannot be reached now is no reason to skip the others.
            let _ = socket.send_to(&wire::who(&e.config().id), to);
        }
    }

    /// What came, for the screen and the settings. Nothing is locked here.
    fn tell(&mut self, e: &Arc<Engine>, news: Vec<News>) {
        let guest = &e.guest;
        let mut settled = !guest.own_changed.swap(false, Relaxed);
        let any = !news.is_empty();
        for n in news {
            match n {
                News::Granted => {
                    if self.listened.is_none() {
                        self.listened = Some(e.is_listening());
                        // Only one PC works at a time. Nothing goes out from here meanwhile.
                        e.listen(false);
                    }
                }
                News::Screen(pieces) => {
                    let first = !guest.state.lock().unwrap().link.as_ref().is_some_and(|l| l.shown);
                    let mirror = guest.mirror().filter(|_| !first).unwrap_or_else(|| Engine::mirror(e));
                    let got = picture::show(&mut mirror.lock(), pieces);
                    if let Some(a) = got.around {
                        let mut s = guest.state.lock().unwrap();
                        let output = match s.link.as_ref().filter(|_| a.on_air) {
                            Some(l) => format!("Goes to the radio on {}.", l.station.name),
                            None => a.output.clone(),
                        };
                        let on_air = a.on_air;
                        s.around = a;
                        drop(s);
                        mirror.lock().output = Box::new(Far { name: output, on_air });
                    }
                    let mut s = guest.state.lock().unwrap();
                    if let Some(l) = &mut s.link {
                        l.shown = true;
                        l.settings.extend(got.settings);
                        if let Some(done) = got.done {
                            l.sent.retain(|(n, _)| *n > done);
                        }
                    }
                    let wants = s.wants;
                    drop(s);
                    settle(e, &mirror);
                    settled = true;
                    if first && wants {
                        *guest.mirror.lock().unwrap() = Some(mirror);
                    }
                }
                News::Books(b) => {
                    if let Some(m) = guest.mirror() {
                        picture::add_books(&mut m.lock(), b);
                    }
                }
                News::Rows(b) => {
                    if let (Some(m), Some(rows)) = (guest.mirror(), picture::read_rows(&b)) {
                        picture::add_rows(&mut m.lock(), rows);
                    }
                }
                News::Beat(b) => {
                    if let Some(m) = guest.mirror() {
                        let mut s = m.lock();
                        s.switch.show(b.sending, b.goes_off, b.now);
                        (s.on_air, s.level_db) = (b.on_air, b.level_db);
                    }
                }
                News::Joined(station) => e.change(|c| c.remote.station = Some(station)),
                News::Moved(at) => e.change(|c| {
                    if let Some(s) = &mut c.remote.station {
                        s.address = Some(at);
                    }
                }),
                News::Refused(why) => {
                    if let Some(m) = guest.mirror() {
                        let t = m.now();
                        m.lock().say(t, why);
                    }
                }
                News::Over(why) => {
                    guest.end();
                    guest.state.lock().unwrap().said = Some(why.clone());
                    e.lock().say(now(), why);
                }
                News::Ring => {
                    if e.config().bell.on {
                        e.ring();
                    }
                }
            }
        }
        if !settled && let Some(m) = guest.mirror() {
            settle(e, &m);
        }
        if guest.mirror().is_none() && !guest.state.lock().unwrap().wants && let Some(on) = self.listened.take() {
            e.listen(on);
        }
        if any {
            e.changed();
        }
    }
}

fn hear(s: &mut State, b: &[u8], from: SocketAddr, typed: Option<SocketAddr>, clock: &Clock, news: &mut Vec<News>) {
    match wire::read(b) {
        Some(Packet::Iam(i)) => {
            let typed = typed == Some(from);
            s.found.retain(|f| (&f.id, f.typed) != (&i.id, typed) && f.address != from);
            if let Some(l) = s.link.as_mut().filter(|l| l.station.id == i.id && !l.at.contains(&from)) {
                // Perhaps it has another address now. It only counts when it has the key too.
                l.at.truncate(3);
                l.at.push(from);
            }
            s.found.push(Found { id: i.id, name: i.name, version: i.version, adding: i.adding, address: from, typed, at: clock.ms() });
            s.found.sort_by(|a, b| (a.typed, &a.name, a.address).cmp(&(b.typed, &b.name, b.address)));
        }
        Some(Packet::Open(kind @ (Kind::PairAnswer | Kind::PairWelcome | Kind::PairNo), body)) => {
            let Some(a) = s.joining.as_mut().filter(|a| a.join.host == from) else { return };
            let Some(answer) = a.join.on_message(kind, body) else { return };
            let id = a.id.clone();
            s.joining = None;
            match answer.map(|w| Remote::new(&id, &w.station, &w.key, Some(from))) {
                Ok(Ok(station)) => news.push(News::Joined(station)),
                Ok(Err(e)) => s.said = Some(format!("Not joined: {e:#}.")),
                Err(why) => s.said = Some(refused(why).into()),
            }
        }
        Some(Packet::Open(Kind::Answer, body)) => {
            if let Some(l) = &mut s.link
                && l.needs_key()
                && l.sessions.on_answer(body, l.clock.ns()).is_some()
            {
                l.at.retain(|a| *a != from);
                l.at.insert(0, from);
                (l.said_here, l.keyed) = (0, l.clock.ms());
                if l.came == 0 {
                    l.trip = (l.keyed - l.knocked).min(10_000);
                }
            }
        }
        Some(Packet::Locked(p)) => {
            let Some(l) = &mut s.link else { return };
            let ns = l.clock.ns();
            let Some((_, plain)) = wire::unlock(&mut l.sessions, p, ns) else { return };
            if l.at.first() != Some(&from) {
                l.at.retain(|a| *a != from);
                l.at.insert(0, from);
            }
            if l.station.address != Some(from) {
                l.station.address = Some(from);
                news.push(News::Moved(from));
            }
            said(l, &plain, news);
        }
        _ => {}
    }
}

fn refused(why: Refusal) -> &'static str {
    match why {
        Refusal::Wrong => "That is not the code. Look again at the other PC, and type it once more.",
        Refusal::Dead => "Three wrong codes were typed. Click \"Add a remote\" on the other PC again for a new one.",
        Refusal::Over => "That code is over. Click \"Add a remote\" on the other PC again for a new one.",
        Refusal::Full => "That PC cannot have more remotes.",
        Refusal::NoAnswer => "The other PC does not answer. Look whether \"Allow remote control of this PC\" is on there, and whether Windows lets the program use your network.",
    }
}

fn said(l: &mut Link, plain: &[u8], news: &mut Vec<News>) {
    let t = l.clock.ms();
    let beat = match Said::read(plain) {
        Some(Said::Beat(b)) => b,
        Some(Said::Piece { pipe, turn, number, last, data }) if l.turn > 0 && turn == l.turn as u32 => {
            let Some(p) = l.into.get_mut(pipe as usize) else { return };
            for m in p.piece(number, last, &data) {
                let to = if l.granted { &mut *news } else { &mut l.early };
                to.extend(match pipe {
                    super::host::SCREEN => wire::unpack(&m).map(News::Screen),
                    super::host::BOOKS => wire::unpack(&m).map(News::Books),
                    _ => Some(News::Rows(m)),
                });
            }
            return;
        }
        Some(Said::Came { pipe: 0, turn, next, more }) if turn == l.turn as u32 => return l.out.came(next, more),
        // Another version may say it in another way.
        _ => match wire::version_in(plain) {
            Some(version) => Beat { no: Some(No::Version(version)), echo: t, mark: l.beat.mark + 1, ..Beat::default() },
            None => return,
        },
    };
    // An older one came later.
    if beat.mark <= l.beat.mark && beat.version == l.beat.version && l.came + 10_000 > t {
        return;
    }
    if beat.echo > 0 {
        let trip = t.saturating_sub(beat.echo + beat.held);
        l.trip = match l.trip {
            _ if l.came == 0 => trip,
            was if trip < was => (was + trip) / 2,
            was => was + (trip - was) / 8,
        };
    }
    l.came = t;
    if l.stop.is_some_and(|(n, _)| beat.stopped >= n) {
        l.stop = None;
    }
    if l.on.is_some_and(|n| beat.done >= n) {
        l.on = None;
    }
    if let Some((n, why)) = beat.refused.as_ref().filter(|(n, _)| *n > l.refused && l.granted) {
        l.refused = *n;
        news.push(News::Refused(why.clone()));
    }
    let name = &l.station.name;
    let mut over = None;
    if l.leaving.is_none() {
        // An answer from before this PC asked says nothing about now.
        match beat.no.as_ref().filter(|_| beat.echo >= l.asked && (l.asked > 0 || matches!(beat.no, Some(No::Version(_))))) {
            Some(No::Version(v)) => over = Some(differ(name, v, &l.version)),
            Some(No::Busy(who)) => over = Some(format!("{who} steers {name} now. Only one PC can do that at a time.")),
            Some(No::Stopped) => over = Some(format!("Somebody at {name} ended the remote control.")),
            Some(No::Removed) => over = Some(format!("{name} removed this PC from its list. To steer it again, join it with a new code.")),
            _ => {}
        }
    }
    let granted = beat.turn == l.turn && l.turn > 0;
    let again = !granted && (l.turn == 0 || beat.done >= l.turn && beat.echo >= l.asked);
    if granted {
        if !l.granted {
            (l.granted, l.rings) = (true, beat.rings);
            news.push(News::Granted);
            news.append(&mut l.early);
        }
        if beat.rings > l.rings {
            l.rings = beat.rings;
            news.push(News::Ring);
        }
        news.push(News::Beat(Box::new(beat.clone())));
    }
    l.beat = beat;
    if let Some(why) = over {
        news.push(News::Over(why));
    } else if again && l.leaving.is_none() {
        l.ask();
        l.said_here = 0;
    }
}

/// Which of the two PCs has the older program.
fn differ(name: &str, theirs: &str, ours: &str) -> String {
    let older = |a: &str, b: &str| Version::parse(a).zip(Version::parse(b)).is_some_and(|(a, b)| a < b);
    if older(ours, theirs) {
        format!("{name} has version {theirs}, and this PC has {ours}. Update the program on this PC first, because both need the same version.")
    } else {
        format!("{name} has version {theirs}, and this PC has {ours}. Update the program on {name} first, because both need the same version.")
    }
}

fn join(e: &Arc<Engine>, s: &mut State, socket: &UdpSocket, c: &Config, clock: &Clock, news: &mut [News]) {
    // A PC that was joined just now is there.
    if let Some(station) = &c.remote.station
        && (s.found.iter().any(|f| f.id == station.id) || news.iter().any(|n| matches!(n, News::Joined(_))))
    {
        s.there = Some(Instant::now());
    }
    if let Some((f, code)) = s.code.take() {
        let join = Join::new(&code, &c.id, &own_name(&e.copy_name()), &f.id, f.address, clock.ns());
        s.joining = Some(Asked { join, id: f.id });
    }
    if let Some(a) = &mut s.joining {
        match a.join.tick(clock.ns()) {
            Ok(Some(p)) => _ = socket.send_to(&wire::wrap(&p), a.join.host),
            Ok(None) => {}
            Err(why) => (s.joining, s.said) = (None, Some(refused(why).into())),
        }
    }
}

/// Keeps the line to the station.
fn link(e: &Arc<Engine>, s: &mut State, socket: &UdpSocket, c: &Config, news: &mut Vec<News>) {
    if s.wants && s.link.as_ref().is_none_or(|l| l.leaving.is_some()) {
        let Some(station) = &c.remote.station else { return s.wants = false };
        match Link::new(station, c, &e.host.version.lock().unwrap()) {
            Some(mut l) => {
                l.at.extend(s.found.iter().filter(|f| f.id == station.id).map(|f| f.address));
                s.link = Some(l);
                // What the line before it still brought is not the screen of now, and nothing can be asked there.
                news.retain(|n| matches!(n, News::Joined(_) | News::Moved(_)));
            }
            None => {
                (s.wants, s.said) = (false, Some("The key for that PC cannot be opened by this user of Windows. Join it once more with a code.".into()));
                return;
            }
        }
    }
    let Some(l) = &mut s.link else { return };
    let t = l.clock.ms();
    if c.remote.station.as_ref().is_none_or(|x| x.id != l.station.id || x.key != l.station.key) && l.leaving.is_none() {
        news.push(News::Over(format!("This PC left {}.", l.station.name)));
        return;
    }
    // Enough for the station to hear it, and when it does not, it is silence.
    if l.leaving.is_some_and(|since| t > since + 3000 || t > since + 300 && l.beat.turn == 0 && l.stop.is_none()) {
        s.link = None;
        return;
    }
    l.sessions.expire(l.clock.ns());
    let id = l.station.id.clone();
    if l.needs_key() && t >= l.started + 1500 {
        if l.knocked <= l.keyed {
            l.knocked = t;
        }
        l.started = t;
        if let Some(p) = l.sessions.start(&id, l.clock.ns()) {
            for at in &l.at {
                let _ = socket.send_to(&wire::wrap(&p), at);
            }
        }
    }
    if !l.wishes.is_empty() && t >= l.wished + TOGETHER_MS && l.sent.len() < 4 {
        l.wish();
    }
    if t >= l.said_here + if l.stop.is_some() { STOP_MS } else { HERE_MS } {
        here(l, socket);
    }
    let (Some(session), Some(at)) = (l.sessions.current(&id).cloned(), l.at.first().copied()) else { return };
    let turn = l.turn as u32;
    let send = |plain: &[u8]| {
        if let Some(p) = wire::lock(&session, plain) {
            let _ = socket.send_to(&p, at);
        }
    };
    if l.granted {
        for (pipe, p) in l.into.iter_mut().enumerate() {
            if let Some((next, more)) = p.tell() {
                send(&Said::Came { pipe: pipe as u8, turn, next, more }.bytes());
            }
        }
        l.out.due(t, l.trip.min(AGAIN_MS), |number, last, data| send(&wire::piece(0, turn, number, last, data)));
    }
}

/// "I am here."
fn here(l: &mut Link, socket: &UdpSocket) {
    let t = l.clock.ms();
    let (Some(session), Some(at)) = (l.sessions.current(&l.station.id), l.at.first()) else { return };
    let h = Here {
        version: l.version.clone(),
        turn: if l.leaving.is_some() { 0 } else { l.turn },
        mark: l.beat.mark,
        held: t.saturating_sub(l.came),
        at: t,
        touches: l.touches,
        stop: l.stop,
    };
    if let Some(p) = wire::lock(session, &Said::Here(h).bytes()) {
        let _ = socket.send_to(&p, at);
    }
    l.said_here = t;
}

#[cfg(test)]
mod tests {
    use shackpatch::secure::StationKey;

    use super::*;

    #[test]
    fn an_address_can_be_typed() {
        assert_eq!(address_of(" 10.8.0.2 "), Some("10.8.0.2:47040".parse().unwrap()));
        assert_eq!(address_of("127.0.0.1:500"), Some("127.0.0.1:500".parse().unwrap()));
        assert_eq!((address_of(""), address_of("[::1]:5")), (None, None));
    }

    #[test]
    fn it_says_which_pc_to_update() {
        assert!(differ("RADIO-PC", "0.6.1", "0.6.0").contains("Update the program on this PC"));
        assert!(differ("RADIO-PC", "0.6.0", "0.10.0").contains("Update the program on RADIO-PC"));
    }

    fn a_link() -> (Link, StationKey) {
        let key = StationKey::new_random();
        let station = Remote::new("station", "RADIO-PC", &key, None).unwrap();
        (Link::new(&station, &Config::default(), "0.6.0").unwrap(), key)
    }

    #[test]
    fn one_key_is_enough_on_a_slow_line() {
        let (mut l, key) = a_link();
        assert!(l.needs_key());
        let ask = wire::wrap(&l.sessions.start("station", l.clock.ns()).unwrap());
        let Some(Packet::Open(Kind::Start, body)) = wire::read(&ask) else { panic!() };
        let answer = wire::wrap(&Sessions::new(key, "station".into()).on_start(body, 0, |_| true).unwrap().1);
        let Some(Packet::Open(Kind::Answer, body)) = wire::read(&answer) else { panic!() };
        assert!(l.sessions.on_answer(body, l.clock.ns()).is_some());
        // Nothing came through it yet, and that may take as long as the way there and back.
        l.trip = 4000;
        l.keyed = l.clock.ms() - LOST_MS - 3000;
        assert!(!l.needs_key());
        l.keyed -= 1500;
        assert!(l.needs_key());
    }

    #[test]
    fn what_comes_before_the_word_that_it_steers_is_kept() {
        let (mut l, _) = a_link();
        let mut news = vec![];
        l.turn = 7;
        said(&mut l, &wire::piece(2, 7, 0, true, b"rows"), &mut news);
        assert!(news.is_empty());
        said(&mut l, &Said::Beat(Beat { version: "0.6.0".into(), turn: 7, mark: 1, ..Beat::default() }).bytes(), &mut news);
        assert!(matches!(&news[..], [News::Granted, News::Rows(r), News::Beat(_)] if r == b"rows"));
    }

    #[test]
    fn nothing_goes_out_from_a_remote() {
        let mut f = Far { on_air: true, ..Far::default() };
        assert!(f.send(0, "CQ PA0BWL AA00", vec![0.0]).is_err());
    }
}
