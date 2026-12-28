//! Sound straight from ShackPatch over the network, without a virtual cable.
//!
//! This program becomes a member of the ShackPatch station, just like another PC: it joins once with the
//! six-digit code, and from then on ShackPatch shows it as a place to put a cord. All rules of the network
//! (the code, the encryption, the packets) come from ShackPatch's own library, used as it is.
//!
//! Sound goes both ways: a line that arrives is a source like any other, and what this program sends can go
//! out as a line to the PC with the transmitter. What happens there is up to ShackPatch: the user draws the
//! cord to the transmitter there and arms it there. Nothing here can do that, and the network has no message
//! for it.
//!
//! The rest of the program talks to it through [`Station`]. Nothing opens the network before the user
//! chooses ShackPatch, for listening or for sending.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use shackpatch::control::{Goodbye, Line, Message, SOUND};
use shackpatch::link::{Event, Link, Offer, Status};
use shackpatch::packet::{MAX_PACKET, Packet};
use shackpatch::packetizer::Packetizer;
use shackpatch::pairing::{Join, Refusal, SavedMember};
use shackpatch::secure::{OVERHEAD, Session, StationKey, open, random_bytes};
use shackpatch::shared::Shared;
use shackpatch::twice::Twice;
use shackpatch::wire::{self, Age, Datagram, Kind};
use shackpatch::{WIRE_CHANNELS, WIRE_RATE};

use super::play::Voice;
use super::{Outlet, Running, Said, Source};
use crate::time::{Ms, now};

/// Where ShackPatch listens.
const SHACKPATCH_PORT: u16 = 47_000;
/// ShackPatch may run on this PC as well, so this program needs a port of its own.
const OWN_PORT: u16 = 47_020;
const S: u64 = 1_000_000_000;
/// What ShackPatch remembers the cord by, and what it shows.
pub const SENT_LINE: &str = "FT8";
const SENT_TITLE: &str = "FT8 to send";
/// ShackPatch keeps a little sound waiting against hiccups of the network. So much earlier it leaves here.
const EARLY_MS: Ms = 50;

/// What has to be kept in the settings.
#[derive(Clone)]
pub struct Membership {
    pub key: StationKey,
    pub members: Vec<SavedMember>,
}

pub struct Setup {
    /// Stays the same for ever; ShackPatch keeps cords with it.
    pub id: String,
    /// What the other PCs call this program.
    pub name: String,
    pub member: Option<Membership>,
    /// The line to listen to, by the id of the PC and the label of the line. None: whatever arrives.
    pub line: Option<LineId>,
    /// The PC that gets what this program sends, by its id.
    pub send_to: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct LineId {
    pub pc: String,
    pub label: String,
}

enum Ask {
    Join { pc: String, code: String },
    Leave,
    Take(Option<LineId>),
    SendTo(Option<String>),
}

/// For the settings screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// PCs nearby where ShackPatch shows a code now: id and name.
    pub showing_code: Vec<(String, String)>,
    /// How many PCs with ShackPatch are nearby at all.
    pub nearby: usize,
    pub joining: bool,
    /// Why the last try to join did not work.
    pub refused: Option<String>,
    pub is_member: bool,
    /// The other PCs of the station, each with its lines.
    pub pcs: Vec<Pc>,
    /// The line that is listened to now.
    pub taking: Option<LineId>,
    pub trouble: Option<String>,
}

/// Another PC, as ShackPatch shows it: with the lines that arrive from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pc {
    pub id: String,
    pub name: String,
    pub linked: bool,
    pub lines: Vec<PcLine>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcLine {
    pub label: String,
    /// The user's own name for it.
    pub name: String,
    /// A number in ShackPatch's list of colours.
    pub color: Option<u8>,
    pub level_db: f32,
}

impl View {
    pub fn name_of(&self, pc: &str) -> &str {
        self.pcs.iter().find(|p| p.id == pc).map_or("the other PC", |p| &p.name)
    }

    pub fn lines(&self) -> impl Iterator<Item = (&Pc, &PcLine)> {
        self.pcs.iter().flat_map(|p| p.lines.iter().map(move |l| (p, l)))
    }
}

/// The road for what this program sends: a line that always runs, and is silent except during a message.
#[derive(Default)]
struct Road {
    to: Option<Target>,
    /// Sound at 48 kHz, and when its first sample is due.
    message: Option<(Ms, Vec<f32>)>,
}

#[derive(Clone)]
struct Target {
    session: Arc<Session>,
    at: SocketAddr,
    twice: bool,
}

pub struct Station {
    asks: Sender<Ask>,
    todo: Mutex<Option<(Receiver<Ask>, Setup)>>,
    /// Who wants the sound of the line, and the last trouble that was told there.
    listener: Mutex<Option<(Outlet, Option<String>)>>,
    road: Mutex<Road>,
    halt: AtomicBool,
    view: Mutex<View>,
    /// Changed since it was last saved. The inner None means: no longer a member.
    changed: Mutex<Option<Option<Membership>>>,
    net: Net,
}

#[derive(Clone, Copy)]
pub struct Net {
    on: IpAddr,
    own_port: u16,
    their_port: u16,
}

impl Net {
    pub const HOME: Net = Net { on: IpAddr::V4(Ipv4Addr::UNSPECIFIED), own_port: OWN_PORT, their_port: SHACKPATCH_PORT };

    /// For tests: stays inside this PC.
    pub fn inside(their_port: u16) -> Net {
        Net { on: Ipv4Addr::LOCALHOST.into(), own_port: 0, their_port }
    }
}

pub fn new_id() -> String {
    random_bytes::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

impl Station {
    pub fn new(setup: Setup, net: Net) -> Arc<Station> {
        let (asks, rx) = channel();
        let view = View { is_member: setup.member.is_some(), ..View::default() };
        Arc::new(Station {
            asks,
            todo: Mutex::new(Some((rx, setup))),
            listener: Mutex::default(),
            road: Mutex::default(),
            halt: AtomicBool::new(false),
            view: Mutex::new(view),
            changed: Mutex::default(),
            net,
        })
    }

    /// Joins the network, until what this gives is dropped.
    pub fn start(self: &Arc<Self>) -> Running {
        let me = self.clone();
        Running::new(move |stop| me.run(&stop))
    }

    fn run(&self, stop: &AtomicBool) {
        let Some((asks, setup)) = self.todo.lock().unwrap().take() else { return };
        let mut m = Member::new(self, setup);
        while !stop.load(Relaxed) {
            match listen(self.net) {
                Ok(socket) => std::thread::scope(|s| {
                    let over = Arc::new(AtomicBool::new(false));
                    let (socket, stream, end) = (&socket, m.stream, over.clone());
                    let pump = s.spawn(move || self.pump(socket, stream, &end));
                    m.run(socket, &asks, stop);
                    over.store(true, Relaxed);
                    let _ = pump.join();
                    m.bye(socket);
                }),
                Err(e) => {
                    let why = format!("The network cannot be used: {e}.");
                    self.view.lock().unwrap().trouble = Some(why.clone());
                    self.say(Said::Trouble(why));
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }
    }

    /// For whoever listens to the line now.
    fn say(&self, s: Said) {
        let out = {
            let mut listener = self.listener.lock().unwrap();
            let Some((out, told)) = listener.as_mut().filter(|(o, _)| !o.stopped()) else { return };
            let trouble = if let Said::Trouble(t) = &s { Some(t.clone()) } else { None };
            // The same trouble again is no news.
            if trouble.is_some() && *told == trouble {
                return;
            }
            *told = trouble;
            out.clone()
        };
        out.say(s);
    }

    /// Lets a message go out, with its first sample at this moment. In place of what was still going out.
    pub fn send(&self, at: Ms, sound: Vec<f32>) {
        self.halt.store(false, Relaxed);
        self.road.lock().unwrap().message = Some((at, sound));
    }

    /// Stops a message halfway.
    pub fn hush(&self) {
        self.halt.store(true, Relaxed);
        self.road.lock().unwrap().message = None;
    }

    pub fn can_send(&self) -> bool {
        self.road.lock().unwrap().to.is_some()
    }

    pub fn send_to(&self, pc: Option<String>) {
        self.hush();
        // At once, and not only when the other thread gets to it.
        self.road.lock().unwrap().to = None;
        let _ = self.asks.send(Ask::SendTo(pc));
    }

    /// Makes the packets of the line, at the speed of the clock. On a thread of its own: a late packet is a
    /// gap in the message.
    fn pump(&self, socket: &UdpSocket, stream: u32, over: &AtomicBool) {
        super::hurry();
        let start = Instant::now();
        let mut z = Packetizer::new(stream, 480, 0.0);
        let mut copies = Twice::default();
        let mut made = 0u64;
        let mut voice = Voice::default();
        let mut target: Option<Target> = None;
        while !over.load(Relaxed) {
            let idle = target.is_none();
            std::thread::sleep(Duration::from_millis(if idle { 20 } else { 2 }));
            let elapsed = start.elapsed();
            let due = (elapsed.as_secs_f64() * WIRE_RATE as f64) as u64;
            if idle || due - made > WIRE_RATE as u64 {
                // Nobody to send to, or the PC stood still. What is left of a message has no use any more.
                made = due;
                voice.forget();
                z.start_at(made.next_multiple_of(480));
            }
            {
                let mut road = self.road.lock().unwrap();
                target.clone_from(&road.to);
                if let Some((at, sound)) = road.message.take() {
                    voice.say(due as i64 + (at - now()) * WIRE_RATE as i64 / 1000, sound);
                }
            }
            let now_ns = elapsed.as_nanos() as u64;
            while made < due {
                let s = voice.next(made as i64, WIRE_RATE, self.halt.load(Relaxed) || target.is_none());
                made += 1;
                z.push(s, |p| {
                    if let Some(t) = &target {
                        send_packet(socket, t, p);
                        if t.twice {
                            copies.add(p, now_ns);
                        }
                    }
                });
            }
            while let Some(p) = copies.due(now_ns) {
                if let Some(t) = &target {
                    send_packet(socket, t, &p);
                }
            }
        }
        // So that the other side knows that the silence is meant.
        for _ in 0..3 {
            if let Some(t) = &target {
                send_packet(socket, t, z.end());
            }
        }
    }

    pub fn view(&self) -> View {
        self.view.lock().unwrap().clone()
    }

    pub fn join(&self, pc: &str, code: &str) {
        let _ = self.asks.send(Ask::Join { pc: pc.into(), code: code.into() });
    }

    pub fn leave(&self) {
        let _ = self.asks.send(Ask::Leave);
    }

    pub fn take(&self, line: Option<LineId>) {
        let _ = self.asks.send(Ask::Take(line));
    }

    /// The new membership, if it changed since the last call.
    pub fn to_save(&self) -> Option<Option<Membership>> {
        self.changed.lock().unwrap().take()
    }
}

fn send_packet(socket: &UdpSocket, to: &Target, p: &Packet) {
    let (mut plain, mut sealed) = ([SOUND; 1 + MAX_PACKET], [0; 1 + MAX_PACKET + OVERHEAD]);
    let n = p.encode((&mut plain[1..]).try_into().expect("the size of a packet"));
    if let Some(n) = to.session.seal(&plain[..1 + n], &mut sealed) {
        let _ = socket.send_to(&sealed[..n], to.at);
    }
}

/// A line of the station as a source of sound.
pub struct Listening(pub Arc<Station>);

impl Source for Listening {
    fn run(self: Box<Self>, out: Outlet) {
        *self.0.listener.lock().unwrap() = Some((out.clone(), None));
        while !out.stopped() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn listen(net: Net) -> std::io::Result<UdpSocket> {
    // The port matters little, because members tell each other where they are.
    let s = UdpSocket::bind((net.on, net.own_port)).or_else(|_| UdpSocket::bind((net.on, 0)))?;
    s.set_broadcast(true)?;
    s.set_read_timeout(Some(Duration::from_millis(20)))?;
    Ok(s)
}

/// The broadcast address of every network this PC is on.
fn everywhere(net: Net) -> Vec<SocketAddr> {
    if net.on.is_loopback() {
        return vec![(net.on, net.their_port).into()];
    }
    let mut hosts = vec![Ipv4Addr::BROADCAST];
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if let if_addrs::IfAddr::V4(v4) = i.addr
            && !v4.ip.is_loopback()
        {
            hosts.extend(v4.broadcast);
        }
    }
    hosts.sort();
    hosts.dedup();
    hosts.into_iter().map(|h| (h, net.their_port).into()).collect()
}

/// Puts packets in order. A packet that is late by more than this many others is given up: there is time
/// enough, but not for ever.
const WAIT_FOR: usize = 12;
/// A hole of more than a second is not a few lost packets.
const MAX_HOLE: u64 = WIRE_RATE as u64;

#[derive(Default)]
struct Ordered {
    stream: Option<u32>,
    next: u64,
    waiting: BTreeMap<u64, Vec<f32>>,
}

impl Ordered {
    fn push(&mut self, p: &Packet) -> Vec<f32> {
        let far = p.position > self.next + MAX_HOLE || p.position + MAX_HOLE < self.next;
        if self.stream != Some(p.stream_id) || far {
            *self = Ordered { stream: Some(p.stream_id), next: p.position, waiting: BTreeMap::new() };
        }
        let mut out = vec![];
        // The second copy, or one that was given up.
        if p.is_end() || p.position < self.next {
            return out;
        }
        self.waiting.insert(p.position, p.samples().iter().map(|s| *s as f32 / 32768.0).collect());
        while let Some(first) = self.waiting.first_entry() {
            let at = *first.key();
            if at > self.next {
                if self.waiting.len() < WAIT_FOR {
                    break;
                }
                // Silence in place of what was lost keeps the rest at the right time.
                out.resize(out.len() + (at - self.next) as usize, 0.0);
                self.next = at;
                continue;
            }
            let samples = first.remove();
            // They cannot overlap, except when somebody sends nonsense.
            if at == self.next {
                self.next += samples.len() as u64;
                out.extend(samples);
            }
        }
        out
    }
}

struct Member<'a> {
    station: &'a Station,
    link: Link,
    join: Option<Join>,
    wanted: Option<LineId>,
    line: Option<(LineId, u32)>,
    send_to: Option<String>,
    /// Stream id of the line that this program sends.
    stream: u32,
    /// How loud each arriving line is, by PC and stream.
    levels: BTreeMap<(String, u32), f32>,
    order: Ordered,
    refused: Option<String>,
    began: Instant,
    last_hello: u64,
    last_look: Option<u64>,
    last_sound: u64,
}

impl<'a> Member<'a> {
    fn new(station: &'a Station, setup: Setup) -> Self {
        let mut link = Link::new(setup.id, setup.name);
        if let Some(m) = setup.member {
            link.enter(m.key, m.members);
        }
        Member {
            station,
            link,
            join: None,
            wanted: setup.line,
            line: None,
            send_to: setup.send_to,
            stream: u32::from_le_bytes(random_bytes()) | 1,
            levels: BTreeMap::new(),
            order: Ordered::default(),
            refused: None,
            began: Instant::now(),
            last_hello: 0,
            last_look: None,
            last_sound: 0,
        }
    }

    fn now(&self) -> u64 {
        // Not from 0, because then nothing would seem to be a while ago.
        100 * S + self.began.elapsed().as_nanos() as u64
    }

    fn membership(&self) -> Option<Membership> {
        Some(Membership { key: self.link.key()?.clone(), members: self.link.members() })
    }

    fn save(&self) {
        *self.station.changed.lock().unwrap() = Some(self.membership());
    }

    fn run(&mut self, socket: &UdpSocket, asks: &Receiver<Ask>, stop: &AtomicBool) {
        let mut buf = vec![0u8; 65_536];
        let mut plain = vec![0u8; 65_536];
        let mut errors = 0;
        let mut last_tick = 0;
        let send = |to: SocketAddr, bytes: &[u8]| socket.send_to(bytes, to).is_ok();
        while !stop.load(Relaxed) {
            let now_ns = self.now();
            while let Ok(ask) = asks.try_recv() {
                self.on_ask(ask, now_ns, &send);
            }
            if now_ns - last_tick > S / 20 {
                last_tick = now_ns;
                self.tick(now_ns, &send);
                self.show(now_ns);
            }
            let (n, from) = match socket.recv_from(&mut buf) {
                Ok(r) => r,
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::ConnectionReset) => continue,
                Err(_) => {
                    errors += 1;
                    if errors > 20 {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
            };
            errors = 0;
            if let Some((samples, end)) = self.on_datagram(&buf[..n], &mut plain, from, &send) {
                self.station.say(Said::Sound { samples, rate: WIRE_RATE, end });
            }
        }
    }

    fn bye(&self, socket: &UdpSocket) {
        self.station.road.lock().unwrap().to = None;
        for (to, b) in self.link.byes(Goodbye::Closing) {
            let _ = socket.send_to(&b, to);
        }
    }

    fn on_ask(&mut self, ask: Ask, now_ns: u64, send: &impl Fn(SocketAddr, &[u8]) -> bool) {
        match ask {
            Ask::Join { pc, code } => {
                self.refused = None;
                let host = self.link.found().find(|f| f.id == pc).map(|f| f.addr);
                match host {
                    Some(at) => self.join = Some(Join::new(&code, &self.link.id, &self.link.name, &pc, at, now_ns)),
                    None => self.refused = Some("That PC is gone. Is ShackPatch still open there?".into()),
                }
            }
            Ask::Leave => {
                for (to, b) in self.link.byes(Goodbye::Leaving) {
                    send(to, &b);
                }
                self.link.leave();
                (self.line, self.wanted) = (None, None);
                self.save();
            }
            Ask::Take(line) => self.wanted = line,
            Ask::SendTo(pc) => {
                self.send_to = pc;
                self.link.hurry = true;
            }
        }
    }

    fn tick(&mut self, now_ns: u64, send: &impl Fn(SocketAddr, &[u8]) -> bool) {
        for (to, b) in self.link.tick(now_ns) {
            send(to, &b);
        }
        if self.link.hurry || now_ns - self.last_hello > S / 2 {
            self.last_hello = now_ns;
            // The boards of the station are left alone: an empty list changes nothing there.
            for (to, b) in self.link.hellos(&self.offers(), &Shared::default(), now_ns) {
                send(to, &b);
            }
        }
        // Gone members need nothing from us; this only keeps the list right.
        self.link.silent(now_ns);
        let pause = if self.link.key().is_some() { 5 } else { 1 } * S;
        if self.last_look.is_none_or(|t| now_ns - t > pause) {
            self.last_look = Some(now_ns);
            let beacon = self.link.beacon(false, false).encode();
            for to in everywhere(self.station.net) {
                send(to, &beacon);
            }
        }
        match self.join.as_mut().map(|j| (j.host, j.tick(now_ns))) {
            Some((host, Ok(Some(bytes)))) => {
                send(host, &bytes);
            }
            Some((_, Err(why))) => self.no(why),
            _ => {}
        }
    }

    /// The one line of this program, for the PC that the user chose.
    fn offers(&self) -> BTreeMap<String, Offer> {
        let line = Line { label: SENT_LINE.into(), stream: self.stream, title: SENT_TITLE.into(), ..Line::default() };
        self.send_to.iter().map(|pc| (pc.clone(), Offer { lines: vec![line.clone()], resting: vec![] })).collect()
    }

    fn no(&mut self, why: Refusal) {
        self.join = None;
        self.refused = Some(
            match why {
                Refusal::Wrong => "That is not the right code. Look again and type it once more.",
                Refusal::Dead => "Too many wrong codes. Ask ShackPatch for a new one.",
                Refusal::Over => "That code is too old. Ask ShackPatch for a new one.",
                Refusal::NoAnswer => "That PC does not answer. Is its firewall open for ShackPatch?",
                Refusal::Full => "That station already has as many PCs as it can have.",
            }
            .into(),
        );
    }

    /// Gives sound, if it was sound for us, and when its last sample arrived.
    fn on_datagram(
        &mut self,
        bytes: &[u8],
        plain: &mut [u8],
        from: SocketAddr,
        send: &impl Fn(SocketAddr, &[u8]) -> bool,
    ) -> Option<(Vec<f32>, Ms)> {
        let now_ns = self.now();
        let events = match wire::read(bytes) {
            Datagram::Beacon(b, age) => {
                if self.link.on_beacon(b, age, from, now_ns) {
                    send(from, &self.link.beacon(true, false).encode());
                }
                vec![]
            }
            Datagram::Message(Kind::Sealed, _) => {
                let sessions = self.link.sessions();
                let (session, n) = open(&sessions, bytes, plain, now_ns)?;
                if let Some(sound) = plain[..n].strip_prefix(&[SOUND]) {
                    let p = Packet::decode(sound).ok()?;
                    let level = self.levels.entry((session.member.clone(), p.stream_id)).or_default();
                    *level = level.max(p.peak());
                    let (line, stream) = self.line.as_ref()?;
                    let ours = line.pc == session.member && *stream == p.stream_id;
                    if !ours || p.sample_rate != WIRE_RATE || p.channels != WIRE_CHANNELS {
                        return None;
                    }
                    self.last_sound = now_ns;
                    let samples = self.order.push(&p);
                    return (!samples.is_empty()).then(|| (samples, now()));
                }
                let session = session.clone();
                self.link.on_message(&session, Message::decode(&plain[..n])?, from, now_ns)
            }
            Datagram::Message(kind @ (Kind::Start | Kind::Answer), body) => self.link.on_greeting(kind, body, from, now_ns),
            Datagram::Message(kind, body) => {
                match self.join.as_mut()?.on_message(kind, body)? {
                    Ok(w) => {
                        let host = self.join.take()?.host;
                        // The one that let us in does not know its own address.
                        let members = w.members.into_iter().map(|m| SavedMember { address: m.address.or(Some(host)), ..m });
                        self.link.enter(w.key, members.collect());
                        self.refused = None;
                        self.save();
                    }
                    Err(why) => self.no(why),
                }
                vec![]
            }
            Datagram::Foreign => vec![],
        };
        for e in events {
            match e {
                Event::Send(to, b) => {
                    send(to, &b);
                }
                Event::Changed | Event::MemberLeft(_) | Event::NewKey(_) => self.save(),
                _ => {}
            }
        }
        None
    }

    /// Picks the line, and tells the rest of the program how things are.
    fn show(&mut self, now_ns: u64) {
        let linked = |id: &str| self.link.status_of(id, now_ns) == Status::Linked;
        let mut pcs: Vec<Pc> = self
            .link
            .members()
            .into_iter()
            .map(|m| Pc { linked: linked(&m.id), id: m.id, name: m.name, lines: vec![] })
            .collect();
        pcs.sort_by_key(|p| (p.name.to_lowercase(), p.id.clone()));
        let mut first = None;
        let mut line = None;
        let mut levels = BTreeMap::new();
        for p in &mut pcs {
            for l in self.link.lines(&p.id, now_ns) {
                let id = LineId { pc: p.id.clone(), label: l.label.clone() };
                if self.wanted.as_ref() == Some(&id) {
                    line = Some((id.clone(), l.stream));
                }
                first.get_or_insert((id, l.stream));
                let key = (p.id.clone(), l.stream);
                let level = self.levels.get(&key).copied().unwrap_or(0.0);
                let level_db = 20.0 * level.max(1e-6).log10();
                p.lines.push(PcLine { label: l.label.clone(), name: l.name().into(), color: l.color, level_db });
                // Falls slowly, so that a lamp is not only on for a blink.
                levels.insert(key, level * 0.8);
            }
        }
        self.levels = levels;
        self.line = if self.wanted.is_some() { line } else { first };
        let to = self.send_to.as_ref().and_then(|pc| {
            let (session, at) = self.link.targets(now_ns).remove(pc)?;
            Some(Target { session, at, twice: self.link.takes_twice(pc) })
        });
        self.station.road.lock().unwrap().to = to;
        let quiet = now_ns - self.last_sound > 2 * S;
        let trouble = match () {
            _ if self.link.key().is_none() => Some("Not in a ShackPatch station yet. Open Settings to join one.".to_string()),
            _ if !pcs.iter().any(|p| p.linked) => Some("No other PC of the ShackPatch station is on.".into()),
            _ if self.line.is_none() && self.wanted.is_some() => Some("The chosen ShackPatch line is not there.".into()),
            _ if self.line.is_none() => {
                Some(format!("Nothing is sent here yet. In ShackPatch on the other PC, put a cord from the radio to \"{}\".", self.link.name))
            }
            _ if quiet => Some("The ShackPatch line is there, but no sound comes through it.".into()),
            _ => None,
        };
        let nearby: Vec<_> = self.link.found().filter(|f| f.age == Age::Same).collect();
        let view = View {
            showing_code: nearby.iter().filter(|f| f.adding).map(|f| (f.id.clone(), f.name.clone())).collect(),
            nearby: nearby.len(),
            joining: self.join.is_some(),
            refused: self.refused.clone(),
            is_member: self.link.key().is_some(),
            pcs,
            taking: self.line.as_ref().map(|(l, _)| l.clone()),
            trouble: trouble.clone(),
        };
        *self.station.view.lock().unwrap() = view;
        if let Some(t) = trouble {
            self.station.say(Said::Trouble(t));
        }
    }
}

/// Sends what goes out over the line to the PC with the transmitter.
pub struct ToShackPatch(pub Arc<Station>);

impl crate::sending::Output for ToShackPatch {
    fn name(&self) -> String {
        "Goes to the other PC through ShackPatch. The transmitter there has a switch of its own.".into()
    }

    fn on_air(&self) -> bool {
        true
    }

    fn trouble(&self) -> Option<String> {
        (!self.0.can_send()).then(|| "the ShackPatch PC with the transmitter is not linked".into())
    }

    fn send(&mut self, begins: Ms, _: &str, sound: Vec<f32>) -> Result<()> {
        self.0.send(begins - EARLY_MS, sound);
        Ok(())
    }

    fn stop(&mut self) {
        self.0.hush();
    }
}

/// For the settings file: which key and which PCs. The key is protected by Windows.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Saved {
    key: String,
    members: Vec<SavedMember>,
}

impl Saved {
    pub fn from(m: &Membership) -> Result<Saved> {
        Ok(Saved { key: crate::secret::protect(m.key.bytes())?, members: m.members.clone() })
    }

    pub fn open(&self) -> Option<Membership> {
        let key = StationKey::from_bytes(&crate::secret::unprotect(&self.key).ok()?)?;
        Some(Membership { key, members: self.members.clone() })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use shackpatch::control::Line;
    use shackpatch::link::Offer;
    use shackpatch::packetizer::Packetizer;
    use shackpatch::pairing::{CODE_LASTS_NS, Host, Welcome};
    use shackpatch::secure::OVERHEAD;

    use super::*;

    #[test]
    fn packets_come_out_in_order_and_holes_stay_holes() {
        let mut packets = vec![];
        let mut z = Packetizer::new(1, 480, 0.0);
        z.start_at(1000);
        (0..480 * 40).for_each(|i| z.push((i / 480 + 1) as f32 / 100.0, |p| packets.push(*p)));
        let mut o = Ordered::default();
        let mut out = vec![];
        packets.swap(3, 5);
        for (i, p) in packets.iter().enumerate() {
            if i != 10 {
                out.extend(o.push(p));
            }
            // The second copy.
            if i > 0 && i != 11 {
                out.extend(o.push(&packets[i - 1]));
            }
        }
        assert_eq!(out.len(), 480 * 40);
        for (i, part) in out.chunks(480).enumerate() {
            let want = if i == 10 { 0.0 } else { (i + 1) as f32 / 100.0 };
            assert!(part.iter().all(|s| (s - want).abs() < 1e-3), "{i}");
        }
    }

    /// A PC with ShackPatch, made from the same library that ShackPatch is made from.
    struct RadioPc {
        socket: UdpSocket,
        link: Link,
        host: Option<Host>,
        began: Instant,
        sent: u64,
        packets: Packetizer,
        cord: bool,
    }

    impl RadioPc {
        fn new() -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            socket.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
            let mut link = Link::new("radio".into(), "RADIO-PC".into());
            link.enter(StationKey::new_random(), vec![]);
            RadioPc { socket, link, host: None, began: Instant::now(), sent: 0, packets: Packetizer::new(77, 480, 0.0), cord: false }
        }

        fn step(&mut self) {
            let now = 100 * S + self.began.elapsed().as_nanos() as u64;
            let send = |to: SocketAddr, b: &[u8]| self.socket.send_to(b, to).unwrap();
            for (to, b) in self.link.tick(now) {
                send(to, &b);
            }
            let line = Line { label: "Line (Radio)".into(), stream: 77, title: "Radio receive".into(), ..Line::default() };
            let offer = Offer { lines: if self.cord { vec![line] } else { vec![] }, resting: vec![] };
            let offers = self.link.members().into_iter().map(|m| (m.id, offer.clone())).collect();
            for (to, b) in self.link.hellos(&offers, &Shared::default(), now) {
                send(to, &b);
            }
            let mut buf = [0u8; 2000];
            while let Ok((n, from)) = self.socket.recv_from(&mut buf) {
                match wire::read(&buf[..n]) {
                    Datagram::Beacon(b, age) => {
                        if self.link.on_beacon(b, age, from, now) {
                            send(from, &self.link.beacon(true, self.host.is_some()).encode());
                        }
                    }
                    Datagram::Message(Kind::Sealed, _) => {
                        let mut plain = [0u8; 2000];
                        let sessions = self.link.sessions();
                        if let Some((s, n)) = open(&sessions, &buf[..n], &mut plain, now) {
                            let s = s.clone();
                            self.link.on_message(&s, Message::decode(&plain[..n]).unwrap(), from, now);
                        }
                    }
                    Datagram::Message(kind @ (Kind::Start | Kind::Answer), body) => {
                        for e in self.link.on_greeting(kind, body, from, now) {
                            if let Event::Send(to, b) = e {
                                send(to, &b);
                            }
                        }
                    }
                    Datagram::Message(kind, body) => {
                        let me = SavedMember { id: "radio".into(), name: "RADIO-PC".into(), address: None };
                        let welcome = Welcome { key: self.link.key().unwrap().clone(), station: "Test".into(), members: vec![me] };
                        if let Some(answer) = self.host.as_mut().and_then(|h| h.on_message(kind, body, &welcome, now)) {
                            send(from, &answer);
                        }
                    }
                    Datagram::Foreign => {}
                }
            }
            // Sound at its real speed.
            while self.sent < self.began.elapsed().as_millis() as u64 * 48 {
                self.sent += 1;
                let s = (std::f32::consts::TAU * 1000.0 * self.sent as f32 / 48_000.0).sin() * 0.5;
                let targets = self.link.targets(now);
                self.packets.push(s, |p| {
                    for (session, to) in targets.values().filter(|_| self.cord) {
                        let (mut plain, mut sealed) = ([SOUND; 1 + shackpatch::packet::MAX_PACKET], [0; 1 + shackpatch::packet::MAX_PACKET + OVERHEAD]);
                        let n = p.encode((&mut plain[1..]).try_into().unwrap());
                        let n = session.seal(&plain[..1 + n], &mut sealed).unwrap();
                        send(*to, &sealed[..n]);
                    }
                });
            }
        }

        fn until(&mut self, what: &str, mut done: impl FnMut() -> bool) {
            let start = Instant::now();
            while !done() {
                assert!(start.elapsed() < Duration::from_secs(15), "waited too long: {what}");
                self.step();
            }
        }
    }

    #[test]
    fn joins_with_a_code_and_hears_the_line() {
        let mut radio = RadioPc::new();
        let port = radio.socket.local_addr().unwrap().port();
        let setup = |member| Setup { id: "ft8".into(), name: "FT8".into(), member, line: None, send_to: None };
        let station = Station::new(setup(None), Net::inside(port));
        let (tx, rx) = sync_channel(10_000);
        let network = station.start();
        let running = super::super::start(Box::new(Listening(station.clone())), tx);

        radio.host = Some(Host::new("radio".into(), "123456".into(), CODE_LASTS_NS, 100 * S));
        radio.until("the code shows", || !station.view().showing_code.is_empty());
        assert_eq!(station.view().showing_code, [("radio".to_string(), "RADIO-PC".to_string())]);
        station.join("radio", "999999");
        radio.until("a wrong code", || station.view().refused.is_some());
        assert!(!station.view().is_member);
        station.join("radio", "123456");
        radio.until("the station", || station.view().pcs.iter().any(|p| p.name == "RADIO-PC" && p.linked));
        assert!(station.view().trouble.unwrap().contains("put a cord"));

        radio.cord = true;
        radio.until("the line", || station.view().taking.is_some());
        while rx.try_recv().is_ok() {}
        let mut heard: Vec<f32> = vec![];
        let mut last = 0;
        radio.until("sound", || {
            while let Ok(s) = rx.try_recv() {
                if let Said::Sound { samples, rate, end } = s {
                    assert_eq!(rate, 48_000);
                    heard.extend(samples);
                    last = end;
                }
            }
            heard.len() > 24_000
        });
        assert!((now() - last).abs() < 1000);
        let power = heard.iter().map(|s| s * s).sum::<f32>() / heard.len() as f32;
        assert!((power - 0.125).abs() < 0.01, "{power}");
        let view = station.view();
        let (pc, line) = view.lines().next().unwrap();
        assert_eq!((pc.name.as_str(), line.name.as_str()), ("RADIO-PC", "Radio receive"));
        assert!((line.level_db + 6.0).abs() < 3.0, "{}", line.level_db);

        // The next start needs no code.
        let saved = Saved::from(&station.to_save().unwrap().unwrap()).unwrap();
        let json = serde_json::to_string(&saved).unwrap();
        drop(running);
        network.end();
        let again: Saved = serde_json::from_str(&json).unwrap();
        let station = Station::new(setup(again.open()), Net::inside(port));
        let (tx, _rx) = sync_channel(10_000);
        let _network = station.start();
        let _running = super::super::start(Box::new(Listening(station.clone())), tx);
        radio.until("back again", || station.view().taking.is_some());
        station.leave();
        radio.until("left", || !station.view().is_member);
        assert!(station.to_save().unwrap().is_none());
    }
}
