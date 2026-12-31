//! Makes everything run: the source of sound, the decoder, the clock check and the sending, each on a
//! thread of its own. The window only looks at the [`Station`] and tells the engine what the user did.
//!
//! Other programs on the network can ask for things too. Nothing that they ask can switch sending on.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::calibrate::{self, Calibration};
use crate::clock::{TIME_SERVER, ask_server, search};
use crate::config::{Config, Keep, SendTo, SourceKind, Telling, Texts};
use crate::contact::Heard;
use crate::contest::Activity;
use crate::country::{self, Countries};
use crate::decoder::{Ask, Decoder, Depth, Late, LookAgain, RATE, Rest, best, best_again, calm_down};
use crate::history::History;
use crate::log::Log;
use crate::message::{Message, is_call, is_locator, is_whole_call};
use crate::mode::Mode;
use crate::network::{self, HEARTBEAT, Line, Link, Out, Request, Status};
use crate::pages;
use crate::radio::fetched::{self, Hamlib};
use crate::radio::{Keyed, Radio, RadioSettings};
use crate::recorder::Recorder;
use crate::remote::{RemoteSettings, act::Act, guest, guest::Guest, host, host::Host};
use crate::radio::RadioView;
use crate::sending::{Files, Output, Pretend};
use crate::sound::bell::{Around, Nothing, Speaker, ThisPc, chime};
use crate::sound::device::Recording;
use crate::sound::play::Playback;
use crate::sound::shackpatch::{self, Listening, Net, Saved, Setup, ToShackPatch};
use crate::sound::wav::{self, WavFiles};
use crate::sound::{Running, Said, Source, ToRate, start};
use crate::spots::{Receiver as Hearer, SERVER, Spots};
use crate::station::{Event, LetGo, Second, Station, four};
use crate::time::{Ms, clock, date, now};
use crate::update::release::Feed;
use crate::update::{self, Looking, Updates};
use crate::{places, worked, wsprnet};

/// Half of a message can be enough, less is not.
const ENOUGH: f32 = 0.5;
/// So many periods with sound but without a message, and the clock may be off.
const EMPTY: u32 = 4;
/// Quieter than this there is no radio connected, or it is off.
pub const SILENT_DB: f32 = -75.0;

/// The settings are saved when they did not change for so long.
const SAVE_AFTER: Duration = Duration::from_millis(400);
/// How often to see whether another copy of the program wrote in the log.
const LOOK_AT_LOG: Duration = Duration::from_secs(3);
/// The second look at a period stops after this. The likeliest messages come first, so a slow PC only misses the last few.
const LOOKS_FOR: Duration = Duration::from_secs(8);

enum Job {
    Decode { turn: u64, period: Ms, mode: Mode, sound: Vec<f32> },
    /// The user wants the last period decoded once more, as well as it can be done.
    Again,
    /// The user wants to begin again with adding up periods.
    Forget,
    /// Nothing is decoded: perhaps the clock is off.
    Search { turn: u64, recorder: Box<Recorder> },
}

/// For the second look, which finds what is weaker still.
enum Later {
    Look { turn: u64, look: u64, period: Ms, rest: Box<Rest> },
    Forget,
}

/// Something to report to PSK Reporter: the period, the mode, the dial and the stations.
type Spotted = (Ms, Mode, u64, Vec<Heard>);

/// A file on the internet that the user can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetch {
    Countries,
    Lotw,
    /// A recording of WSJT-X to try the program with.
    Sample(Mode),
}

/// How it goes with getting Hamlib.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Getting {
    No,
    Busy,
    Failed(String),
}

impl Fetch {
    pub fn url(self) -> &'static str {
        match self {
            Fetch::Countries => "https://www.country-files.com/cty/cty.dat",
            Fetch::Lotw => worked::LOTW_URL,
            // Always the same ones, whatever changes there.
            Fetch::Sample(Mode::Ft8) => "https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/FT8/210703_133430.wav",
            Fetch::Sample(Mode::Ft4) => "https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/FT4/000000_000002.wav",
            Fetch::Sample(Mode::Jt65(_)) => "https://downloads.sourceforge.net/project/wsjt/samples/JT9%2BJT65/130610_2343.wav",
            Fetch::Sample(Mode::Jt9(_)) => "https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/JT9/130418_1742.wav",
            Fetch::Sample(Mode::Jt4(_)) => "https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/JT4/JT4A/DF2ZC_070926_040700.WAV",
            Fetch::Sample(Mode::Wspr) => "https://raw.githubusercontent.com/WSJTX/wsjtx/b4f9a431bcf6449df8f37b56de79d48b665b044c/samples/WSPR/150426_0918.wav",
        }
    }
}

pub struct Options {
    /// The settings file. The log and the recordings go next to it.
    pub config: PathBuf,
    /// Test run: never leaves this PC.
    pub test: bool,
    /// Where ShackPatch is in a test run.
    pub test_port: u16,
    /// This program, for the guard of the radio. None: the running one.
    pub exe: Option<PathBuf>,
    /// For a test: a pretend PSK Reporter on this PC. Without it, a test run reports nothing.
    pub spot_server: Option<String>,
    /// The same for WSPRnet.
    pub wspr_server: Option<String>,
    /// A pretend GitHub on this PC, for newer versions of the program.
    pub update_server: Option<String>,
}

pub struct Engine {
    pub station: Mutex<Station>,
    config: Mutex<Config>,
    path: PathBuf,
    test: bool,
    running: Mutex<Option<Running>>,
    /// The ShackPatch station, while something needs it.
    shackpatch: Mutex<Option<(Arc<shackpatch::Station>, Running)>>,
    /// For tests, where the port of ShackPatch is another one.
    net: Net,
    /// The radio, if the settings have one, and what it was started with.
    radio: Mutex<Option<(Arc<Radio>, RadioSettings)>>,
    exe: Option<PathBuf>,
    getting: Mutex<Getting>,
    /// How often Hamlib was put next to the program, so that the window knows when to look again.
    pub hamlibs: AtomicU64,
    jobs: OnceLock<SyncSender<Job>>,
    /// Counts the sources, so that what an old one still had to say is not taken for the new one.
    turn: AtomicU64,
    empty: AtomicU64,
    ask_time_now: AtomicBool,
    stop: AtomicBool,
    /// The user listens. Off, the sound device is free.
    listening: AtomicBool,
    pub decoding: AtomicBool,
    /// Gives a period to the second look. It takes one when it is ready with the one before.
    later: OnceLock<SyncSender<Later>>,
    /// The number of the second look of now. One with another number stops.
    look: AtomicU64,
    /// For a test: who reads the periods, in the place of the usual one. It has to be there before the program runs.
    pub reads: Mutex<Option<Box<dyn Decoder>>>,
    /// Who takes that second look. Made when it is needed: most of the time it is not.
    pub looks_again: Mutex<Option<Box<dyn LookAgain>>>,
    /// It stopped because a new period had to be decoded, and not for something that the user did.
    in_the_way: AtomicBool,
    looking: AtomicBool,
    /// The frequency, and since when, with a few from before. What was heard belongs to the one of its period.
    dials: Mutex<Vec<(Ms, u64)>>,
    pub calibration: Mutex<Calibration>,
    /// The period that WSPR last looked for another band.
    hopped: AtomicI64,
    /// The radio was not heard of yet.
    first_word: AtomicBool,
    /// Taken while the frequency changes, here and in the radio. Without it, what the radio said just before could undo
    /// what the user chose.
    moving: Mutex<()>,
    dirty: Mutex<Option<Instant>>,
    /// The sound of the last period, to decode once more.
    last: Mutex<Option<(Ms, Mode, Vec<f32>)>>,
    opened: Mutex<Option<PathBuf>>,
    /// The mode and the frequency of the user, while an example of another mode plays.
    before: Mutex<Option<(Mode, u64)>>,
    spot_server: Option<String>,
    wspr_server: Option<String>,
    /// What makes the sound when somebody calls. In a test run there is none.
    pub speaker: Mutex<Box<dyn Speaker>>,
    /// The addresses that a test run would have given to the browser.
    pub pages: Mutex<Vec<String>>,
    /// Another program asked something, so the window can draw attention. And to close it.
    pub attention: AtomicBool,
    pub front: AtomicBool,
    pub close: AtomicBool,
    pub updates: Updates,
    /// For a PC that steers this one, and for steering another PC from here.
    pub host: Host,
    pub guest: Guest,
    /// This is only the screen of a station somewhere else, and that is the program itself.
    own: Option<Arc<Engine>>,
    /// Called when there is something new to show.
    pub on_change: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// All copies of the program in a folder share the log.
pub fn log_path(config: &Path) -> PathBuf {
    config.with_file_name("armchaircopy-log.adi")
}

/// They share this too: who was called and what came of it.
pub fn history_path(config: &Path) -> PathBuf {
    config.with_file_name("armchaircopy-contacts.db")
}

/// What the name of the settings file adds to armchaircopy: "-Hall" for armchaircopy-Hall.json. Other files that
/// belong to only one copy get it too, so that two copies do not write over each other.
fn copy_of(config: &Path) -> String {
    let stem = config.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    stem.strip_prefix("armchaircopy").filter(|r| r.starts_with('-')).unwrap_or_default().to_string()
}

fn output(c: &Config, path: &Path, station: Option<Arc<shackpatch::Station>>, radio: Option<Arc<Radio>>) -> Box<dyn Output> {
    match c.send_to {
        // Only the sound on this PC switches the radio on this PC. With ShackPatch, its own switch decides.
        SendTo::Device if !c.play_device.is_empty() => {
            let inner = Box::new(Playback::new(&c.play_device, c.play_side));
            match radio {
                Some(radio) => Box::new(Keyed::new(inner, radio)),
                None => inner,
            }
        }
        SendTo::Device => Box::new(Pretend::default()),
        SendTo::ShackPatch if let Some(s) = station => Box::new(ToShackPatch(s)),
        SendTo::ShackPatch | SendTo::Pretend => Box::new(Pretend::default()),
        SendTo::Files => Box::new(Files { folder: path.with_file_name(format!("sent{}", copy_of(path))), mode: c.mode }),
    }
}

/// The settings file of a copy with this name.
pub fn settings_of(folder: &Path, copy: &str) -> PathBuf {
    folder.join(if copy.is_empty() { "armchaircopy.json".into() } else { format!("armchaircopy-{copy}.json") })
}

/// Whether a copy of the program can have this name: it becomes part of the names of files.
pub fn is_copy_name(name: &str) -> bool {
    (1..=20).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'_') && name.trim() == name
}

/// Settings for a new copy: who and where you are, and how it looks. The radio and the sound are its own.
pub fn begin_copy(folder: &Path, copy: &str) -> Result<()> {
    let to = settings_of(folder, copy);
    if to.exists() {
        return Ok(());
    }
    let (c, _) = Config::load(&settings_of(folder, ""));
    let telling = Telling { name: format!("Armchair Copy {copy}"), ..Telling::default() };
    Config { call: c.call, locator: c.locator, operator: c.operator, region: c.region, look: c.look, size: c.size, language: c.language, first_list: c.first_list, fall_goes_on: c.fall_goes_on, show_deep: c.show_deep, updates: Looking { on: c.updates.on, ..Looking::default() }, bell: c.bell, marks: c.marks, telling, ..Config::default() }.save(&to)
}

impl Engine {
    /// Everything in its place, but nothing runs yet.
    pub fn new(o: Options) -> Arc<Engine> {
        let (config, mut note) = Config::load(&o.config);
        let log = Log::open(&log_path(&o.config)).unwrap_or_else(|e| {
            note = Some(format!("{e:#}."));
            Log::in_memory(vec![])
        });
        let mut station = Station::new(&config, log, output(&config, &o.config, None, None));
        let (history, damaged) = History::open_or_begin(&history_path(&o.config));
        station.history = history;
        station.note = note.or(damaged).map(|n| (now(), n));
        let folder = o.config.parent().unwrap_or(Path::new("."));
        if let Some(c) = std::fs::read(folder.join(country::FILE)).ok().and_then(|b| Countries::read(&String::from_utf8_lossy(&b)).ok()) {
            station.countries = Arc::new(c);
            station.compare_again();
        }
        station.lotw = worked::load_lotw(folder);
        let feed = match &o.update_server {
            Some(url) => Feed::pretend(url),
            None => (!o.test).then_some(Feed::GitHub),
        };
        let updates = Updates::new(feed, o.exe.clone().or_else(|| std::env::current_exe().ok()));
        Arc::new(Engine::with(o, config, station, updates, None))
    }

    /// The screen of the station that this PC steers. It keeps nothing and does nothing: what somebody does with it goes to
    /// the station.
    pub fn mirror(own: &Arc<Engine>) -> Arc<Engine> {
        let config = Config::default();
        let mut station = Station::new(&config, Log::in_memory(vec![]), Box::new(guest::Far::default()));
        station.countries = own.lock().countries.clone();
        let o = Options { config: own.path.clone(), test: own.test, test_port: 0, exe: own.exe.clone(), spot_server: None, wspr_server: None, update_server: None };
        Arc::new(Engine::with(o, config, station, Updates::new(None, None), Some(own.clone())))
    }

    fn with(o: Options, config: Config, station: Station, updates: Updates, own: Option<Arc<Engine>>) -> Engine {
        Engine {
            station: Mutex::new(station),
            config: Mutex::new(config),
            path: o.config,
            net: if o.test { Net::inside(o.test_port) } else { Net::HOME },
            test: o.test,
            radio: Mutex::default(),
            exe: o.exe,
            getting: Mutex::new(Getting::No),
            hamlibs: AtomicU64::new(0),
            running: Mutex::default(),
            shackpatch: Mutex::default(),
            jobs: OnceLock::new(),
            turn: AtomicU64::new(0),
            empty: AtomicU64::new(0),
            ask_time_now: AtomicBool::new(true),
            stop: AtomicBool::new(false),
            listening: AtomicBool::new(true),
            decoding: AtomicBool::new(false),
            later: OnceLock::new(),
            look: AtomicU64::new(0),
            reads: Mutex::default(),
            looks_again: Mutex::default(),
            in_the_way: AtomicBool::new(false),
            looking: AtomicBool::new(false),
            dials: Mutex::default(),
            calibration: Mutex::default(),
            hopped: AtomicI64::new(0),
            first_word: AtomicBool::new(true),
            moving: Mutex::new(()),
            dirty: Mutex::default(),
            last: Mutex::default(),
            opened: Mutex::default(),
            before: Mutex::default(),
            spot_server: o.spot_server.or_else(|| (!o.test).then(|| SERVER.into())),
            wspr_server: o.wspr_server.or_else(|| (!o.test).then(|| wsprnet::SERVER.into())),
            speaker: Mutex::new(if o.test { Box::new(Nothing) } else { Box::new(ThisPc) }),
            pages: Mutex::new(vec![]),
            attention: AtomicBool::new(false),
            front: AtomicBool::new(false),
            close: AtomicBool::new(false),
            updates,
            host: Host::new(o.test),
            guest: Guest::default(),
            own,
            on_change: OnceLock::new(),
        }
    }

    pub fn run(self: &Arc<Self>) {
        let (tx, jobs) = sync_channel(2);
        let _ = self.jobs.set(tx);
        let me = self.clone();
        std::thread::spawn(move || me.decode(jobs));
        let (tx, later) = sync_channel(0);
        let _ = self.later.set(tx);
        let me = self.clone();
        std::thread::spawn(move || me.look_again(&later));
        let me = self.clone();
        std::thread::spawn(move || me.keep_time());
        let (tx, spotted) = channel();
        let me = self.clone();
        std::thread::spawn(move || me.tell(&tx));
        let me = self.clone();
        std::thread::spawn(move || me.report(&spotted));
        if !self.test {
            let me = self.clone();
            std::thread::spawn(move || me.ask_the_time());
        }
        let me = self.clone();
        std::thread::spawn(move || update::run(&me));
        let me = self.clone();
        std::thread::spawn(move || host::run(&me));
        let me = self.clone();
        std::thread::spawn(move || guest::run(&me));
        self.keep_links(true);
        self.listening.store(self.config().listen_at_start, Relaxed);
        self.start_source();
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.load(Relaxed)
    }

    /// Where the settings are.
    pub fn settings_file(&self) -> &Path {
        &self.path
    }

    /// Ends all threads. Sending is off at once.
    pub fn shut_down(&self) {
        self.stop.store(true, Relaxed);
        {
            let mut s = self.lock();
            s.set_sending(false, now());
            s.end_attempt(now());
            s.history.close();
        }
        *self.running.lock().unwrap() = None;
        if self.guest.steer().is_some() || self.settings().remote.allow {
            // The other PC hears that this one goes.
            std::thread::sleep(Duration::from_millis(100));
        }
        self.save_station();
        self.save(true);
        // It gets a moment to say goodbye.
        let station = self.shackpatch.lock().unwrap().take();
        if let Some((_, running)) = station {
            running.end();
        }
        *self.radio.lock().unwrap() = None;
    }

    /// When something went wrong halfway a change, nobody knows what is half done. The program goes on, because somebody has
    /// to watch the silence of a remote, but sending goes off.
    pub fn lock(&self) -> MutexGuard<'_, Station> {
        self.station.lock().unwrap_or_else(|broken| {
            self.station.clear_poison();
            let mut s = broken.into_inner();
            (s.by_hand, s.by_remote) = (true, false);
            s.set_sending(false, now());
            s
        })
    }

    fn settings(&self) -> MutexGuard<'_, Config> {
        self.config.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn config(&self) -> Config {
        self.settings().clone()
    }

    pub fn remote_settings(&self) -> RemoteSettings {
        self.settings().remote.clone()
    }

    /// The program on this PC, if this is the screen of another one.
    pub fn own(&self) -> Option<&Arc<Engine>> {
        self.own.as_ref()
    }

    /// The time at the station.
    pub fn now(&self) -> Ms {
        self.own.as_ref().and_then(|o| o.guest.steer()).map_or_else(now, |s| s.now)
    }

    /// Does what the user wants, here or at the station that this PC steers.
    pub fn act(self: &Arc<Self>, act: Act, now: Ms) {
        if let Some(own) = &self.own {
            if let Err(why) = own.guest.act(act) {
                self.lock().say(now, why);
            }
            return;
        }
        if act.stops().is_some_and(|s| !s.tone) {
            self.lock().stops += 1;
        }
        act.perform(self, now, true);
    }

    /// Somebody at this PC wants it back.
    pub fn stop_remote(&self) {
        let mut s = self.lock();
        s.stops += 1;
        s.let_go(LetGo::Here, now());
    }

    /// Somebody is here, so sending does not have to go off by itself.
    pub fn touched(&self, now: Ms) {
        match &self.own {
            Some(own) => own.guest.touched(),
            None => self.lock().switch.touched(now),
        }
    }

    /// What the radio says, here or at the station.
    pub fn radio_view(&self) -> Option<RadioView> {
        match &self.own {
            Some(own) => own.guest.around().radio,
            None => self.radio().map(|r| r.view()),
        }
    }

    /// For pictures: other settings, without saving them or doing anything with them.
    pub fn pretend(&self, c: Config) {
        *self.settings() = c;
    }

    pub fn shackpatch(&self) -> Option<Arc<shackpatch::Station>> {
        self.shackpatch.lock().unwrap().as_ref().map(|(s, _)| s.clone())
    }

    pub fn radio(&self) -> Option<Arc<Radio>> {
        self.radio.lock().unwrap().as_ref().map(|(r, _)| r.clone())
    }

    /// Whether Hamlib is next to the program, and whole.
    pub fn hamlib(&self) -> Hamlib {
        self.path.parent().map_or(Hamlib::Missing, fetched::look)
    }

    pub fn getting(&self) -> Getting {
        self.getting.lock().unwrap().clone()
    }

    /// Fetches Hamlib, checks it and puts it next to the program, because the user clicked for it.
    pub fn get_hamlib(self: &Arc<Self>, url: String) {
        if std::mem::replace(&mut *self.getting.lock().unwrap(), Getting::Busy) == Getting::Busy {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let part = me.path.with_file_name(format!("armchaircopy{}-hamlib.part", copy_of(&me.path)));
            let got = crate::fetch::to_file(&url, &part)
                .and_then(|()| Ok(std::fs::read(&part)?))
                .and_then(|zip| fetched::unpack(&zip, me.path.parent().unwrap_or(Path::new("."))));
            let _ = std::fs::remove_file(&part);
            *me.getting.lock().unwrap() = got.as_ref().map_or_else(|e| Getting::Failed(format!("{e:#}")), |_| Getting::No);
            if got.is_ok() {
                me.hamlibs.fetch_add(1, Relaxed);
                me.lock().say(now(), "Hamlib is there, and it was saved well.");
                // A radio that was chosen before waited for it.
                me.keep_links(false);
            }
            me.changed();
        });
    }

    /// The links to other things that the settings ask for: the ShackPatch station and the radio. A new link
    /// means a new way out for what is sent, and that switches sending off.
    fn keep_links(self: &Arc<Self>, new_output: bool) {
        let radio = self.keep_radio();
        let shackpatch = self.keep_shackpatch(new_output);
        if radio || shackpatch || new_output {
            let c = self.config();
            let output = output(&c, &self.path, self.shackpatch(), self.radio());
            self.lock().new_output(output);
        }
    }

    fn keep_radio(self: &Arc<Self>) -> bool {
        let wanted = Some(self.config().radio).filter(RadioSettings::complete);
        let was = self.radio.lock().unwrap().take();
        if was.as_ref().map(|(_, s)| s) == wanted.as_ref() {
            *self.radio.lock().unwrap() = was;
            return false;
        }
        if was.is_some() {
            // It lets go of the radio before a new one takes the same port. Whatever sends through it goes first.
            self.lock().new_output(Box::new(Pretend::default()));
            drop(was);
        }
        let Some(settings) = wanted else { return true };
        let me = Arc::downgrade(self);
        let changed = Arc::new(move || {
            if let Some(me) = me.upgrade() {
                me.changed();
            }
        });
        let start = || {
            let exe = self.exe.clone().map_or_else(std::env::current_exe, Ok)?;
            let rigctld = match self.hamlib() {
                Hamlib::Whole(rigctld) => rigctld,
                Hamlib::Missing => bail!("Hamlib is not next to this program. Settings, Radio has a button for it"),
                Hamlib::Damaged => bail!("something in Hamlib is missing or changed. Settings, Radio has a button to get it again"),
            };
            Radio::start(&settings, exe, rigctld, changed)
        };
        match start() {
            Ok(r) => {
                r.longest(self.config().mode);
                *self.radio.lock().unwrap() = Some((Arc::new(r), settings));
            }
            Err(e) => self.lock().say(now(), format!("No link to the radio: {e:#}.")),
        }
        true
    }

    /// Another frequency, for the radio too if there is one.
    pub fn choose_frequency(self: &Arc<Self>, hz: u64) {
        *self.before.lock().unwrap() = None;
        let _moving = self.moving.lock().unwrap();
        self.change(|c| c.set_dial(hz));
        self.move_the_radio();
    }

    /// Another mode, at its own place on the same band.
    pub fn choose_mode(self: &Arc<Self>, mode: Mode) {
        *self.before.lock().unwrap() = None;
        if self.config().mode != mode {
            let _moving = self.moving.lock().unwrap();
            self.change(|c| c.set_mode(mode));
            self.move_the_radio();
        }
    }

    fn move_the_radio(&self) {
        let c = self.config();
        if let Some(Err(e)) = self.radio().map(|r| r.tune(c.for_radio(c.dial))) {
            self.lock().say(now(), format!("{e:#}."));
        }
    }

    /// The user turned the knob: the log has to say what the radio is on.
    fn follow_the_radio(self: &Arc<Self>) {
        let _moving = self.moving.lock().unwrap();
        let Some(hz) = self.radio().and_then(|r| r.view().frequency) else { return };
        let c = self.config();
        if self.first_word.swap(false, Relaxed) && c.radio_goes_back {
            self.move_the_radio();
        } else if hz != c.for_radio(c.dial) {
            self.change(|c| c.set_dial(c.from_radio(hz)));
        }
    }

    /// Joins the ShackPatch station if the settings need it, for listening or for sending, and leaves the
    /// network if not. The network is used for nothing else.
    fn keep_shackpatch(&self, new_output: bool) -> bool {
        let c = self.config();
        let needed = c.source == SourceKind::ShackPatch || c.send_to == SendTo::ShackPatch;
        let mut now = self.shackpatch.lock().unwrap();
        let was = now.is_some();
        if needed && !was {
            let setup = Setup {
                id: c.id.clone(),
                name: format!("Armchair Copy{} on {}", copy_of(&self.path).replace('-', " "), std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into())),
                member: c.station.as_ref().and_then(Saved::open),
                line: c.line.clone(),
                send_to: c.send_pc.clone().filter(|_| c.send_to == SendTo::ShackPatch),
            };
            let station = shackpatch::Station::new(setup, self.net);
            let running = station.start();
            *now = Some((station, running));
        } else if !needed && let Some((_, running)) = now.take() {
            running.end();
        }
        let station = now.as_ref().map(|(s, _)| s.clone());
        drop(now);
        if (new_output || was != needed)
            && let Some(s) = &station
        {
            s.send_to(c.send_pc.clone().filter(|_| c.send_to == SendTo::ShackPatch));
        }
        was != needed
    }

    pub fn changed(&self) {
        if let Some(f) = self.on_change.get() {
            f();
        }
    }

    /// Changes the settings, saves them, and does what follows from it.
    pub fn change(self: &Arc<Self>, f: impl FnOnce(&mut Config)) {
        if let Some(own) = &self.own {
            return guest::change(own, self, f);
        }
        let (old, new) = {
            let mut c = self.settings();
            let old = c.clone();
            f(&mut c);
            (old, c.clone())
        };
        if old == new {
            return;
        }
        self.guest.settings_changed();
        *self.dirty.lock().unwrap() = Some(Instant::now());
        if (old.dial, old.mode) != (new.dial, new.mode) {
            let mut dials = self.dials.lock().unwrap();
            if dials.is_empty() {
                dials.push((0, old.dial));
            }
            dials.push((now(), new.dial));
            let most = dials.len().saturating_sub(20);
            dials.drain(..most);
        }
        if (old.deeper, old.dial, old.mode) != (new.deeper, new.dial, new.mode) {
            self.stop_looking(false);
        }
        self.lock().follow(&new);
        if let Some(r) = self.radio().filter(|_| old.mode != new.mode) {
            r.longest(new.mode);
        }
        let way_out = |c: &Config| (c.send_to, c.send_pc.clone(), c.play_device.clone(), c.play_side, (c.send_to == SendTo::Files).then_some(c.mode));
        self.keep_links(way_out(&old) != way_out(&new));
        if new.source == SourceKind::ShackPatch && old.source == new.source {
            if old.line != new.line
                && let Some(s) = self.shackpatch()
            {
                s.take(new.line.clone());
            }
        } else if (old.source, &old.device, old.side) != (new.source, &new.device, new.side) {
            self.start_source();
        }
        self.changed();
    }

    /// Listens to what the settings say.
    pub fn start_source(self: &Arc<Self>) {
        let c = self.config();
        let source: Option<Box<dyn Source>> = match c.source {
            _ if !self.listening.load(Relaxed) => None,
            SourceKind::None => None,
            SourceKind::Device if c.device.is_empty() => None,
            SourceKind::Device => Some(Box::new(Recording { name: c.device.clone(), side: c.side })),
            SourceKind::ShackPatch => self.shackpatch().map(|s| Box::new(Listening(s)) as Box<dyn Source>),
        };
        self.listen_to(source, false);
    }

    pub fn is_listening(&self) -> bool {
        if let Some(own) = &self.own {
            return own.guest.around().listening;
        }
        self.listening.load(Relaxed)
    }

    /// Listens, or lets go of the sound. Without listening nothing goes out either.
    pub fn listen(self: &Arc<Self>, on: bool) {
        if self.own.is_some() {
            return;
        }
        self.listening.store(on, Relaxed);
        if !on {
            let mut s = self.lock();
            s.stops += 1;
            s.stop(now());
            s.set_sending(false, now());
        }
        self.start_source();
    }

    /// Plays recordings through the program instead of the live sound.
    pub fn play(self: &Arc<Self>, paths: Vec<PathBuf>) {
        *self.opened.lock().unwrap() = paths.last().cloned();
        let mode = self.config().mode;
        self.listen_to(Some(Box::new(WavFiles { paths, mode })), true);
    }

    /// The recordings in the folder after the one that was opened last.
    pub fn after_the_last(&self) -> Vec<PathBuf> {
        self.opened.lock().unwrap().as_deref().map(wav::after).unwrap_or_default()
    }

    /// Where recordings are kept.
    pub fn recordings(&self) -> PathBuf {
        let c = self.config();
        if c.recordings.is_empty() { self.path.with_file_name(format!("recordings{}", copy_of(&self.path))) } else { c.recordings.into() }
    }

    /// The name of this copy of the program, for a second radio. Empty for the first.
    pub fn copy_name(&self) -> String {
        copy_of(&self.path).trim_start_matches('-').into()
    }

    pub fn is_test(&self) -> bool {
        self.test
    }

    /// The other copies that there are settings for.
    pub fn other_copies(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.folder()).into_iter().flatten().flatten().map(|f| f.path());
        let name = |p: PathBuf| copy_of(&p).strip_prefix('-').filter(|n| is_copy_name(n) && p.extension().is_some_and(|e| e == "json")).map(String::from);
        let mut all: Vec<String> = files.filter_map(name).filter(|n| *n != self.copy_name()).collect();
        all.sort();
        all
    }

    /// The folder with the settings and the log.
    pub fn folder(&self) -> PathBuf {
        self.path.parent().unwrap_or(Path::new(".")).into()
    }

    /// Decodes the last period once more, as well as it can be done.
    pub fn decode_again(&self) {
        if let Some(jobs) = self.jobs.get() {
            let _ = jobs.try_send(Job::Again);
        }
    }

    /// The slow modes begin without what they heard before.
    pub fn forget(&self) {
        if let Some(jobs) = self.jobs.get() {
            let _ = jobs.try_send(Job::Forget);
        }
    }

    /// Measures how far the dial is off, with a station that is exactly on this frequency.
    pub fn measure_dial(self: &Arc<Self>, station: u64) {
        {
            let mut s = self.lock();
            if s.recording || !self.is_listening() {
                s.say(now(), "Measuring needs the live sound of the radio.");
                return;
            }
            s.set_sending(false, now());
        }
        let dial = station.saturating_sub(calibrate::TONE_HZ);
        self.choose_frequency(dial);
        let c = self.config();
        let (set, offset) = (c.for_radio(dial), c.bands.get(&c.band).map_or(0, |b| b.offset));
        self.calibration.lock().unwrap().begin(station, dial, set, offset);
    }

    /// The text file with every message, for this moment.
    pub fn texts_path(&self, at: Ms) -> Option<PathBuf> {
        let (y, m, _) = date(at);
        let name = match self.config().texts {
            Texts::Off => return None,
            Texts::One => "armchaircopy-messages.txt".into(),
            Texts::Yearly => format!("armchaircopy-messages-{y}.txt"),
            Texts::Monthly => format!("armchaircopy-messages-{y}-{m:02}.txt"),
        };
        Some(self.path.with_file_name(name.replacen("armchaircopy", &format!("armchaircopy{}", copy_of(&self.path)), 1)))
    }

    /// Fetches a file from the internet, because the user asked for it.
    pub fn fetch(self: &Arc<Self>, what: Fetch, url: String) {
        let me = self.clone();
        std::thread::spawn(move || {
            match me.fetch_now(what, &url) {
                Ok(text) => {
                    if let Fetch::Sample(mode) = what {
                        me.play_sample(mode);
                    }
                    me.lock().say(now(), text);
                }
                Err(e) => me.lock().say(now(), format!("Not fetched: {e:#}.")),
            }
            me.changed();
        });
    }

    /// From a recording to the sound of now.
    pub fn back_to_live(self: &Arc<Self>) {
        if let Some((mode, dial)) = self.before.lock().unwrap().take() {
            self.change(|c| {
                c.set_mode(mode);
                c.set_dial(dial);
            });
        }
        self.start_source();
    }

    fn sample_path(&self, mode: Mode) -> PathBuf {
        let name = Fetch::Sample(mode).url().rsplit('/').next().unwrap_or_default();
        self.path.with_file_name("samples").join(mode.name()).join(name)
    }

    /// Plays one of the recordings to try the program with, and fetches it first if it is not there yet.
    pub fn play_sample(self: &Arc<Self>, mode: Mode) {
        if self.sample_path(mode).is_file() {
            let c = self.config();
            if c.mode != mode {
                self.before.lock().unwrap().get_or_insert((c.mode, c.dial));
                // The radio stays where it is: nothing of this comes from it.
                self.change(|c| c.set_mode(mode));
            }
            self.play(vec![self.sample_path(mode)]);
        } else {
            self.fetch(Fetch::Sample(mode), Fetch::Sample(mode).url().into());
        }
    }

    fn fetch_now(&self, what: Fetch, url: &str) -> Result<String> {
        let part = self.path.with_file_name(format!("armchaircopy{}-fetching.part", copy_of(&self.path)));
        crate::fetch::to_file(url, &part)?;
        let bytes = std::fs::read(&part)?;
        let text = String::from_utf8_lossy(&bytes);
        let (name, said) = match what {
            Fetch::Sample(mode) => {
                wav::read(&part).context("that is not a recording")?;
                let to = self.sample_path(mode);
                std::fs::create_dir_all(to.parent().unwrap_or(Path::new(".")))?;
                std::fs::rename(&part, to).context("the file cannot be kept")?;
                return Ok(format!("This is a recording of {} from the makers of that mode.", mode.name()));
            }
            Fetch::Countries => {
                let c = Countries::read(&text)?;
                let said = format!("The list of countries is new, with {} of them.", c.count);
                let mut s = self.lock();
                s.countries = Arc::new(c);
                s.compare_again();
                (country::FILE, said)
            }
            Fetch::Lotw => {
                let all = worked::read_lotw(&text);
                anyhow::ensure!(all.len() > 1000 || self.test, "that is not a list of call signs");
                let said = format!("{} stations use the Logbook of the World.", all.len());
                let mut s = self.lock();
                s.lotw = all;
                s.compare_again();
                (worked::LOTW_FILE, said)
            }
        };
        std::fs::rename(&part, self.path.with_file_name(name)).context("the file cannot be kept")?;
        Ok(said)
    }

    /// Takes a source that is not in the settings, for measuring.
    pub fn listen_live(self: &Arc<Self>, source: Box<dyn Source>) {
        self.listen_to(Some(source), false);
    }

    fn listen_to(self: &Arc<Self>, source: Option<Box<dyn Source>>, recording: bool) {
        if self.own.is_some() {
            return;
        }
        *self.running.lock().unwrap() = None;
        let turn = self.turn.fetch_add(1, Relaxed) + 1;
        self.empty.store(0, Relaxed);
        self.calibration.lock().unwrap().stop();
        self.lock().new_source(recording);
        if let Some(source) = source {
            let (tx, rx) = sync_channel(64);
            let me = self.clone();
            std::thread::spawn(move || me.hear(rx, turn));
            *self.running.lock().unwrap() = Some(start(source, tx));
        }
        self.changed();
    }

    fn is_now(&self, turn: u64) -> bool {
        self.turn.load(Relaxed) == turn && !self.stop.load(Relaxed)
    }

    /// Takes the sound of one source: draws it, keeps it, and cuts it into periods.
    fn hear(self: Arc<Self>, sound: Receiver<Said>, turn: u64) {
        let mut rate: Option<ToRate> = None;
        let mut recorder = Recorder::default();
        let mut next: Option<Ms> = None;
        let mut loudest = 0f32;
        let mut heard_ms = 0;
        for said in sound {
            if !self.is_now(turn) {
                return;
            }
            match said {
                Said::Trouble(why) => {
                    let mut s = self.lock();
                    s.level_db = None;
                    s.trouble = Some(why);
                }
                Said::End => {
                    // Perhaps another recording follows.
                    recorder.clear();
                    (rate, next) = (None, None);
                }
                Said::Sound { samples, rate: from, end } => {
                    loudest = samples.iter().fold(loudest, |m, s| m.max(s.abs()));
                    heard_ms += samples.len() as Ms * 1000 / from as Ms;
                    let to_rate = match &mut rate {
                        Some(r) if r.from() == from => r,
                        r => r.insert(ToRate::new(from)),
                    };
                    let samples = to_rate.convert(samples);
                    recorder.push(&samples, end as f64);
                    let dial = self.settings().dial;
                    let measured = self.calibration.lock().unwrap().hear(&samples, end, dial);
                    let mut s = self.lock();
                    s.trouble = None;
                    if let Some(there) = measured {
                        s.say(now(), if there { "The station was measured." } else { "There is no steady signal on that frequency." });
                    }
                    // Everything else goes on: the period is decoded and recorded as always.
                    if s.on_air.is_some() && !s.set.fall_goes_on {
                        s.waterfall.pause();
                    } else {
                        s.waterfall.push(&samples, end);
                    }
                    if heard_ms >= 500 {
                        s.level_db = Some(20.0 * loudest.max(1e-6).log10());
                        (loudest, heard_ms) = (0.0, 0);
                    }
                    drop(s);
                    self.cut(&recorder, &mut next, turn);
                }
            }
            self.changed();
        }
    }

    /// Gives the decoder a period when it is over.
    fn cut(&self, recorder: &Recorder, next: &mut Option<Ms>, turn: u64) {
        let Some(end) = recorder.end() else { return };
        let mode = self.settings().mode;
        let (length, current) = (mode.period_ms(), mode.period_of(end));
        // At the start, or after somebody set the clock or chose another mode.
        let fits = |n: &Ms| mode.period_of(*n) == *n && ((0..=length).contains(&(current - n)) || *n == current + length);
        let period = *next.insert(next.filter(fits).unwrap_or(current));
        if end < period + mode.decode_at() {
            return;
        }
        *next = Some(period + length);
        let cut = recorder.cut(period, mode.samples());
        let Some(jobs) = self.jobs.get() else { return };
        if cut.there < ENOUGH {
            return;
        }
        let _ = jobs.send(Job::Decode { turn, period, mode, sound: cut.samples });
        // A period of the slow modes can well be empty.
        if self.empty.load(Relaxed) >= EMPTY as u64 && !mode.is_slow() {
            self.empty.store(0, Relaxed);
            let recorder = Box::new(recorder.clone());
            let _ = jobs.send(Job::Search { turn, recorder });
        }
    }

    fn ask(&self, when: Option<Ms>, mode: Mode, depth: Depth) -> Ask {
        // One after the other: the window holds the station while it asks for the settings.
        let c = self.config();
        let them = self.lock().sequence.with().map(|w| w.call.clone());
        let deeper = c.deeper && mode == Mode::Ft8 && when.is_some();
        let usual = Ask::default();
        let (from_hz, to_hz) = match (mode, c.look_near_hz as f32) {
            (Mode::Wspr, _) => (1400.0, 1600.0),
            (_, near) if near > 0.0 && mode.is_slow() => (c.listen_hz - near, c.listen_hz + near),
            _ => (usual.from_hz, usual.to_hz.max(c.fall.to_hz)),
        };
        Ask { mode, depth, from_hz, to_hz, me: c.call.clone(), them, when, special: c.rules.activity != Activity::Normal, deeper }
    }

    fn decode(self: Arc<Self>, jobs: Receiver<Job>) {
        let mut decoder: Box<dyn Decoder> = self.reads.lock().unwrap().take().unwrap_or_else(best);
        for job in jobs {
            if self.stop.load(Relaxed) {
                return;
            }
            self.decoding.store(true, Relaxed);
            match job {
                Job::Decode { turn, period, mode, sound } if self.is_now(turn) => {
                    // Now this comes first. A recording waits for nobody, so there the second look can finish.
                    if !self.lock().recording {
                        self.stop_looking(true);
                    }
                    let depth = self.settings().depth;
                    let heard: Vec<Heard> = decoder.decode(&sound, &self.ask(Some(period), mode, depth)).into_iter().map(|d| Heard::in_mode(d, mode)).collect();
                    let loudest = sound.iter().fold(0f32, |m, s| m.max(s.abs()));
                    let sound_but_nothing = heard.is_empty() && 20.0 * loudest.max(1e-6).log10() > SILENT_DB;
                    let mut s = self.lock();
                    // Somebody may have chosen another mode meanwhile.
                    if self.is_now(turn) && s.set.mode == mode {
                        let live = !s.recording;
                        if sound_but_nothing && live {
                            self.empty.fetch_add(1, Relaxed);
                        } else {
                            self.empty.store(0, Relaxed);
                        }
                        let keep = match s.set.keep {
                            Keep::Nothing => false,
                            Keep::Decoded => !heard.is_empty(),
                            Keep::All => true,
                        };
                        s.heard(period, heard, now());
                        drop(s);
                        if keep
                            && live
                            && let Err(e) = wav::write(&self.recordings(), period, &sound, RATE)
                        {
                            self.lock().say(now(), format!("The recording is not kept: {e:#}."));
                        }
                        *self.last.lock().unwrap() = Some((period, mode, sound));
                        self.changed();
                        self.look_later(turn, period, decoder.rest());
                    }
                }
                Job::Again => {
                    self.stop_looking(false);
                    let turn = self.turn.load(Relaxed);
                    let last = self.last.lock().unwrap().clone();
                    let (text, period) = match last {
                        None => ("There is no period to decode again yet.".to_string(), None),
                        Some((period, mode, sound)) => {
                            let heard: Vec<Heard> = decoder.decode(&sound, &self.ask(Some(period), mode, Depth::Deep)).into_iter().map(|d| Heard::in_mode(d, mode)).collect();
                            let n = self.lock().heard_again(period, heard);
                            (format!("Decoded once more: {n} new."), Some(period))
                        }
                    };
                    self.lock().say(now(), text);
                    if let Some(period) = period {
                        self.look_later(turn, period, decoder.rest());
                    }
                }
                Job::Forget => {
                    decoder.forget();
                    self.stop_looking(false);
                    if let Some(l) = self.later.get() {
                        let _ = l.send(Later::Forget);
                    }
                    self.lock().say(now(), "What was heard before is forgotten.");
                }
                Job::Search { turn, recorder } if self.is_now(turn) => {
                    let mode = self.settings().mode;
                    let found = search(&recorder, decoder.as_mut(), &self.ask(None, mode, Depth::Normal));
                    self.lock().clock.search_says(found);
                }
                _ => {}
            }
            self.decoding.store(false, Relaxed);
            self.changed();
        }
    }

    /// The decoder or the second look is at work.
    pub fn is_busy(&self) -> bool {
        if let Some(own) = &self.own {
            return own.guest.around().busy;
        }
        self.decoding.load(Relaxed) || self.looking.load(Relaxed)
    }

    /// The second look ends as soon as it can. Nothing waits for that.
    fn stop_looking(&self, in_the_way: bool) {
        self.in_the_way.store(in_the_way, Relaxed);
        self.look.fetch_add(1, Relaxed);
    }

    /// Hands over what is left of a period.
    fn look_later(&self, turn: u64, period: Ms, rest: Option<Rest>) {
        if let (Some(rest), Some(l)) = (rest, self.later.get()) {
            let _ = l.send(Later::Look { turn, look: self.look.load(Relaxed), period, rest: Box::new(rest) });
        }
    }

    /// Looks a second time in each period, for what is weaker still, when nothing else needs the processor.
    fn look_again(self: Arc<Self>, jobs: &Receiver<Later>) {
        calm_down();
        for job in jobs {
            let (turn, look, period, rest) = match job {
                Later::Look { turn, look, period, rest } => (turn, look, period, rest),
                Later::Forget => {
                    self.looks_again.lock().unwrap().iter_mut().for_each(|l| l.forget());
                    continue;
                }
            };
            let start = Instant::now();
            let stop = || !self.is_now(turn) || self.look.load(Relaxed) != look || start.elapsed() >= LOOKS_FOR;
            self.looking.store(true, Relaxed);
            // Somebody may have chosen something else meanwhile.
            let wanted = |s: &Station| self.is_now(turn) && s.set.mode == Mode::Ft8 && s.set.deeper;
            let mut new = 0;
            let mut say = |found: Vec<Late>| {
                let mut s = self.lock();
                if wanted(&s) {
                    new += s.heard_late(period, found.into_iter().map(|l| Heard::new(l.decode)).collect(), now());
                    drop(s);
                    self.changed();
                }
            };
            // When the PC is far too slow, the next period is there already.
            let whole = !stop() && self.looks_again.lock().unwrap().get_or_insert_with(best_again).look(*rest, &stop, &mut say);
            let took = start.elapsed();
            self.looking.store(false, Relaxed);
            let mut s = self.lock();
            let out_of_time = !whole && took >= LOOKS_FOR;
            if wanted(&s) && (whole || out_of_time || self.in_the_way.load(Relaxed)) {
                s.second = Some(Second { at: period, new, took, whole, out_of_time });
            }
            drop(s);
            self.changed();
        }
    }

    /// How things are, for other programs.
    fn status(&self) -> Status {
        let decoding = self.decoding.load(Relaxed);
        let s = self.lock();
        let c = &s.set;
        let with = s.sequence.with();
        Status {
            dial: c.dial,
            mode: c.mode,
            dx_call: with.map(|w| w.call.clone()).unwrap_or_default(),
            dx_grid: with.and_then(|w| w.grid.clone()).unwrap_or_default(),
            report: s.report_now().unwrap_or_default(),
            sending: s.switch.is_on(),
            on_air: s.on_air.is_some(),
            decoding,
            listen_hz: c.listen_hz as u32,
            send_hz: s.send_hz() as u32,
            call: c.call.clone(),
            grid: c.here().into(),
            left_alone: false,
            special: if c.rules.activity.is_contest() || s.is_fox() || s.sequence.is_hound() { c.rules.activity.number() } else { 0 },
            configuration: c.name.clone(),
            message: s.on_air.as_ref().map(|a| a.what.clone()).or_else(|| s.sequence.text()).unwrap_or_default(),
        }
    }

    /// Another copy of the program may have put a contact in the same log.
    fn look_at_log(&self) {
        let mut s = self.lock();
        let more = s.history.look_again();
        let log = s.log.changed_outside() && s.log.again().is_ok();
        if log {
            s.compare_again();
        }
        drop(s);
        if log || more {
            self.changed();
        }
    }

    /// Tells the network, the text file and the reports what happened, and does what other programs ask.
    fn tell(self: Arc<Self>, spotted: &Sender<Spotted>) {
        let mut link: Option<Link> = None;
        let mut opened = None;
        let (mut beat, mut said) = (Instant::now(), None);
        let mut looked = Instant::now();
        while !self.stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            if looked.elapsed() >= LOOK_AT_LOG {
                looked = Instant::now();
                self.look_at_log();
            }
            let t = self.config().telling;
            let wanted = t.on.then(|| (t.host.clone(), t.port, t.hops, t.networks.clone(), t.name.clone()));
            if opened != wanted {
                if let Some(l) = link.take() {
                    l.say(&Out::Close);
                }
                if let Some((host, port, hops, by, name)) = &wanted {
                    // A network that is not there now is skipped.
                    let by: Vec<_> = network::networks().into_iter().filter(|(n, _)| by.contains(n)).map(|(_, ip)| ip).collect();
                    match Link::open(host, *port, *hops, &by, name, self.test) {
                        Ok(l) => {
                            l.say(&Out::Heartbeat);
                            (link, beat, said) = (Some(l), Instant::now(), None);
                        }
                        Err(e) => self.lock().say(now(), format!("Other programs hear nothing: {e:#}.")),
                    }
                }
                opened = wanted;
            }
            let events = std::mem::take(&mut self.lock().events);
            for e in &events {
                if let Err(e) = self.on_event(e, link.as_ref(), spotted) {
                    self.lock().say(now(), format!("{e:#}."));
                }
            }
            let Some(l) = &mut link else { continue };
            for r in l.asked() {
                if t.accept {
                    if self.on_request(r, l) {
                        self.attention.store(t.blink, Relaxed);
                        self.front.store(t.front, Relaxed);
                    }
                    self.changed();
                }
            }
            let status = self.status();
            if beat.elapsed() >= HEARTBEAT {
                beat = Instant::now();
                l.say(&Out::Heartbeat);
                said = None;
            }
            if said.as_ref() != Some(&status) {
                l.say(&Out::Status(status.clone()));
                said = Some(status);
            }
        }
        if let Some(l) = link {
            l.say(&Out::Close);
        }
    }

    fn on_event(self: &Arc<Self>, e: &Event, link: Option<&Link>, spotted: &Sender<Spotted>) -> Result<()> {
        let c = self.config();
        let say = |out: Out| link.iter().for_each(|l| l.say(&out));
        match e {
            Event::Heard { period, mode, heard, recording } => {
                // What the second look found stays here. Whoever gets a message may pass it on to a map, and these are too
                // new to be trusted that far.
                let sure_ones: Vec<Heard> = heard.iter().filter(|h| !h.late).cloned().collect();
                for h in &sure_ones {
                    say(Out::Decode(line_of(h, *period, *mode, true, *recording)));
                }
                let dial = self.dial_in(*period, *mode);
                // Only what is certainly true goes on the map: heard just now, on this frequency.
                let sure = !recording && self.lock().clock_warning(now()).is_none();
                if let Some(dial) = dial.filter(|_| sure && (heard.is_empty() || !sure_ones.is_empty()) && (c.spots || c.beacon.report)) {
                    let _ = spotted.send((*period, *mode, dial, sure_ones));
                }
                if !recording {
                    let lines = heard.iter().map(|h| text_line(*period, dial.unwrap_or(c.dial), "Rx", *mode, h.snr, h.dt, h.hz, &h.text));
                    self.write_down(*period, lines.collect())?;
                }
            }
            Event::Sent { at, mode, hz, text } => self.write_down(*at, text_line(*at, c.dial, "Tx", *mode, 0.0, 0.0, *hz, text))?,
            Event::Proof { at, call, code } => self.ask_proof(*at, call, code, &c.proof_url),
            Event::Logged(entry) => {
                let (call, grid) = (c.call.clone(), c.here().to_string());
                say(Out::Logged { entry: entry.clone(), call: call.clone(), grid: grid.clone() });
                say(Out::Adif { entry: entry.clone(), call: call.clone(), grid: grid.clone() });
                let t = &c.telling;
                if t.log_on {
                    network::send_line(&t.log_host, t.log_port, &entry.adif(&call, &grid), self.test).context("the contact did not go to the other log")?;
                }
            }
            Event::Erased => say(Out::Clear),
            Event::Calls(_) => {
                self.host.rings.fetch_add(1, Relaxed);
                if c.bell.on {
                    self.ring();
                }
            }
        }
        Ok(())
    }

    /// Asks whether the code of an expedition is right. That happens on the internet, and nothing waits for it.
    fn ask_proof(self: &Arc<Self>, at: Ms, call: &str, code: &str, url: &str) {
        let ((y, mo, d), (h, m, s)) = (date(at), clock(at));
        let url = format!("{}/check/{call}/{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z/{code}.text", url.trim_end_matches('/'));
        let (me, call) = (self.clone(), call.to_string());
        std::thread::spawn(move || {
            let part = me.path.with_file_name(format!("armchaircopy{}-proof-{at}.part", copy_of(&me.path)));
            let answer = crate::fetch::to_file(&url, &part).and_then(|()| Ok(std::fs::read_to_string(&part)?));
            let _ = std::fs::remove_file(&part);
            let right = answer.ok().and_then(|a| match a.trim() {
                a if a.ends_with(" VERIFIED") => Some(true),
                a if a.ends_with(" INVALID") => Some(false),
                _ => None,
            });
            let text = match right {
                Some(true) => format!("{call} is the real one: its code is right."),
                Some(false) => format!("Careful: the code of {call} is wrong. This may be somebody else."),
                None => format!("Nobody could say whether the code of {call} is right."),
            };
            let mut s = me.lock();
            s.proof = Some((at, call, right));
            s.say(now(), text);
            drop(s);
            me.changed();
        });
    }

    /// The playback devices that carry sound to a radio, also in the settings of the other copies of the program.
    pub fn radios(&self) -> Vec<String> {
        self.radios_and_all().0
    }

    /// The same, and whether these are all of them: the settings of another copy can be in use by something else for a moment.
    fn radios_and_all(&self) -> (Vec<String>, bool) {
        let mut whole = std::fs::read_dir(self.folder()).is_ok();
        let mut all = self.config().radios();
        for copy in self.other_copies().iter().map(String::as_str).chain([""]) {
            let file = settings_of(&self.folder(), copy);
            if file == self.path {
                continue;
            }
            match std::fs::read(&file) {
                Ok(b) => all.extend(serde_json::from_slice::<Config>(&b).iter().flat_map(Config::radios)),
                Err(e) => whole &= e.kind() == std::io::ErrorKind::NotFound,
            }
        }
        (all, whole)
    }

    /// What there is to hear the sound of a caller with.
    pub fn around(&self, (outputs, usual): (Vec<String>, Option<String>)) -> Around {
        Around { outputs, usual, radios: self.radios(), ear: self.config().device }
    }

    /// Opens a page in the browser of the user. Only for a click: nothing in this program may do this by itself.
    pub fn open_page(self: &Arc<Self>, address: String) {
        if self.test {
            self.pages.lock().unwrap_or_else(|e| e.into_inner()).push(address);
            return;
        }
        let me = self.clone();
        // A browser that has to start first keeps nothing waiting here.
        std::thread::spawn(move || {
            if let Err(why) = pages::open(&address) {
                me.lock().say(now(), format!("The browser did not open: {why}. The address is {address}"));
                me.changed();
            }
        });
    }

    /// The sound when somebody calls, on a device that is not of the radio. Without one, nothing happens.
    pub fn ring(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            // The one before is still heard.
            let Ok(mut speaker) = me.speaker.try_lock() else { return };
            // Without all of them, this sound could go out to a radio.
            let radios = (0..10).find_map(|i| {
                std::thread::sleep(Duration::from_millis(i * 10));
                Some(me.radios_and_all()).filter(|(_, whole)| *whole)
            });
            let Some((radios, _)) = radios else { return };
            let around = Around { radios, ..me.around(speaker.outputs()) };
            let Ok(device) = around.device_for(&me.config().bell) else { return };
            if let Err(e) = speaker.play(device, chime()) {
                me.lock().say(now(), format!("The sound for a caller was not heard: {e:#}."));
                me.changed();
            }
        });
    }

    fn write_down(&self, at: Ms, lines: String) -> Result<()> {
        use std::io::Write;
        let Some(path) = self.texts_path(at).filter(|_| !lines.is_empty()) else { return Ok(()) };
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).with_context(|| format!("cannot write {}", path.display()))?;
        f.write_all(lines.as_bytes())?;
        Ok(())
    }

    /// Does what another program asks. It cannot switch sending on, and it does not count as somebody being
    /// here. Gives whether the user should look.
    fn on_request(self: &Arc<Self>, r: Request, link: &Link) -> bool {
        let t = now();
        let by_program = |f: &mut dyn FnMut(&mut Station)| {
            let mut s = self.lock();
            s.by_hand = false;
            f(&mut s);
            s.by_hand = true;
        };
        match r {
            Request::Clear => self.lock().erase(),
            Request::Reply { time_ms, text, hz } => {
                let found = {
                    let s = self.lock();
                    let line = |h: &&Heard| h.text == text && matches!(h.message, Message::Cq { .. }) && !s.recording;
                    s.periods.iter().rev().filter(|p| p.at.rem_euclid(86_400_000) == time_ms as Ms).find_map(|p| Some((p.at, p.heard.iter().find(line)?.clone())))
                };
                let Some((at, h)) = found else { return false };
                by_program(&mut |s| s.answer(at, &h, t));
                self.go_to(hz as f32);
                return true;
            }
            Request::Close => self.close.store(true, Relaxed),
            Request::Replay => {
                let lines: Vec<Line> = {
                    let s = self.lock();
                    s.periods.iter().flat_map(|p| p.heard.iter().filter(|h| !h.late).map(|h| line_of(h, p.at, p.mode, false, s.recording))).collect()
                };
                lines.into_iter().for_each(|l| link.say(&Out::Decode(l)));
                link.say(&Out::Status(self.status()));
            }
            Request::Halt { later } => {
                let mut s = self.lock();
                if later {
                    // The message of now may finish.
                    s.finish(t);
                } else {
                    s.set_sending(false, t);
                }
            }
            Request::Free { text, send } => {
                let mut fits = true;
                if send && !text.trim().is_empty() {
                    by_program(&mut |s| fits = s.say_once(&text, t));
                } else {
                    self.change(|c| {
                        c.macros.retain(|m| *m != text);
                        c.macros.insert(0, text.trim().to_uppercase());
                    });
                }
                return fits;
            }
            Request::Location(l) if is_locator(l.trim()) => self.change(|c| c.visiting = l.trim().into()),
            Request::Highlight { call, back: None, front: None } => drop(self.lock().painted.remove(&call)),
            Request::Highlight { call, back, front } => drop(self.lock().painted.insert(call, [back, front])),
            Request::HighlightNothing => self.lock().painted.clear(),
            Request::Configuration(name) => self.change(|c| _ = c.switch_to(&name)),
            Request::Configure { mode, listen_hz, call, grid, generate } => {
                if let Some(m) = mode {
                    self.choose_mode(m);
                }
                if let Some(hz) = listen_hz {
                    self.change(|c| c.listen_hz = c.in_range(hz as f32));
                }
                let call = call.trim().to_uppercase();
                if generate && is_call(&call) {
                    by_program(&mut |s| s.call(&call, four(&grid), t));
                }
                return true;
            }
            Request::Location(_) => {}
        }
        false
    }

    /// The place of a station in the waterfall. What this station sends goes there too, unless it has to stay.
    pub fn go_to(self: &Arc<Self>, hz: f32) {
        self.change(|c| {
            let (low, high) = c.send_range().into_inner();
            c.listen_hz = hz.clamp(low, high);
            if !c.hold {
                c.send_hz = c.listen_hz;
            }
        });
    }

    /// The user answers a station.
    pub fn answer(self: &Arc<Self>, at: Ms, h: &Heard, may_send: bool) {
        self.go_to(h.hz);
        let mut s = self.lock();
        s.answer(at, h, now());
        if may_send && s.set.click_sends && !s.switch.is_on() && !s.recording {
            s.set_sending(true, now());
        }
    }

    /// Sends the reports to PSK Reporter.
    fn report(self: Arc<Self>, spotted: &Receiver<Spotted>) {
        let mut spots = Spots::default();
        let mut wspr = wsprnet::Reports::default();
        spots.quick = self.test;
        loop {
            let next = spotted.recv_timeout(Duration::from_secs(1));
            if self.stop.load(Relaxed) || matches!(next, Err(RecvTimeoutError::Disconnected)) {
                return;
            }
            let c = self.config();
            if let Some(server) = self.wspr_server.as_ref().filter(|_| c.beacon.report) {
                if let Ok((period, mode, dial, heard)) = &next {
                    wspr.heard(*period, *mode, *dial, heard, &c.call, c.here());
                }
                let part = self.path.with_file_name(format!("armchaircopy{}-wsprnet.part", copy_of(&self.path)));
                if let Err(e) = wspr.send(now(), server, &part) {
                    self.lock().say(now(), format!("{e:#}."));
                }
            } else {
                wspr.clear();
            }
            let Some(server) = self.spot_server.as_ref().filter(|_| c.spots && is_whole_call(&c.call)) else {
                spots.clear();
                continue;
            };
            if let Ok((period, mode, dial, heard)) = next {
                spots.heard(period, mode, dial, &heard, &c.call);
            }
            let antenna = c.bands.get(&c.band).map(|b| b.antenna.clone()).unwrap_or_default();
            let me = Hearer { call: c.call.clone(), grid: c.here().into(), antenna };
            if let Err(e) = spots.send(now(), &me, server, c.spots_by_tcp) {
                self.lock().say(now(), format!("{e:#}."));
            }
        }
    }

    /// Sends when it is time, saves what ShackPatch has to say, and notices when the clock is set.
    fn keep_time(self: Arc<Self>) {
        let start = (Instant::now(), now());
        let mut ahead = 0;
        let mut careful = None;
        while !self.stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            let t = now();
            let jumped = t - start.1 - start.0.elapsed().as_millis() as Ms;
            if (jumped - ahead).abs() > 300 {
                self.lock().clock.clear();
                self.ask_time_now.store(true, Relaxed);
            }
            ahead = jumped;
            {
                let mut s = self.lock();
                let was = s.on_air.clone();
                // Not the time from before the wait for this lock: whatever was clicked meanwhile would be in the future.
                s.tick(now());
                let other = s.on_air != was;
                drop(s);
                if other {
                    self.changed();
                }
            }
            self.save_station();
            self.hop(t);
            self.follow_the_radio();
            let now_careful = self.radio().and_then(|r| r.view().careful);
            if now_careful != careful {
                if let Some(text) = &now_careful {
                    self.lock().say(t, text.clone());
                    self.changed();
                }
                careful = now_careful;
            }
            self.save(false);
        }
    }

    /// The frequency during a period. None if somebody changed it before the messages were over.
    fn dial_in(&self, period: Ms, mode: Mode) -> Option<u64> {
        let dials = self.dials.lock().unwrap();
        let changed = dials.iter().any(|(at, _)| (period + 1..period + mode.starts_ms() + (mode.lasts_s() * 1000.0) as Ms).contains(at));
        let then = dials.iter().rev().find(|(at, _)| *at <= period).map(|d| d.1);
        if changed { None } else { then.or_else(|| Some(self.config().dial)) }
    }

    /// Goes to the next band of WSPR, when a period has been decoded and before the next one begins.
    pub fn hop(self: &Arc<Self>, now: Ms) {
        let mode = Mode::Wspr;
        let (period, next) = (mode.period_of(now), mode.period_of(now) + mode.period_ms());
        if now - period < mode.decode_at() + 500 || self.hopped.load(Relaxed) == period {
            return;
        }
        let c = self.config();
        if c.mode != mode || !c.beacon.hop || !self.radio().is_some_and(|r| r.view().trouble.is_none()) {
            return;
        }
        self.hopped.store(period, Relaxed);
        if let Some(hz) = c.beacon.band_at(next).and_then(|b| places::on_band(&c.places, mode, c.region, b, next)).filter(|hz| *hz != c.dial) {
            let _moving = self.moving.lock().unwrap();
            self.change(|c| c.set_dial(hz));
            self.move_the_radio();
        }
    }

    /// Saves the settings, when the user is ready with them or at once.
    fn save(&self, at_once: bool) {
        let mut dirty = self.dirty.lock().unwrap();
        if dirty.is_some_and(|d| at_once || d.elapsed() > SAVE_AFTER) {
            *dirty = None;
            drop(dirty);
            let c = self.config();
            if let Err(e) = c.save(&self.path) {
                self.lock().say(now(), format!("{e:#}."));
            }
        }
    }

    fn save_station(&self) {
        let Some(m) = self.shackpatch().and_then(|s| s.to_save()) else { return };
        let saved = m.map(|m| Saved::from(&m)).transpose();
        let result = saved.and_then(|saved| {
            let mut c = self.settings();
            if saved.is_none() {
                c.line = None;
            }
            c.station = saved;
            c.save(&self.path)
        });
        if let Err(e) = result {
            self.lock().say(now(), format!("{e:#}."));
        }
    }

    fn ask_the_time(self: Arc<Self>) {
        let mut last: Option<Instant> = None;
        while !self.stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
            let due = last.is_none_or(|l| l.elapsed() > Duration::from_secs(30 * 60)) || self.ask_time_now.load(Relaxed);
            if !due || !self.config().ask_time_server {
                continue;
            }
            self.ask_time_now.store(false, Relaxed);
            last = Some(Instant::now());
            if let Ok(fast) = ask_server(TIME_SERVER) {
                self.lock().clock.server_says(now(), fast);
                self.changed();
            }
        }
    }
}

fn line_of(h: &Heard, at: Ms, mode: Mode, new: bool, recording: bool) -> Line {
    Line { new, at, snr: h.snr.round() as i32, dt: ((h.dt * 10.0).round() / 10.0) as f64, hz: h.hz.round() as u32, mode, text: h.text.clone(), recording }
}

/// A line of the text file, in the columns that other programs know.
#[allow(clippy::too_many_arguments)]
fn text_line(at: Ms, dial: u64, way: &str, mode: Mode, snr: f32, dt: f32, hz: f32, text: &str) -> String {
    let ((y, m, d), (h, min, s)) = (date(at), clock(at));
    let (mhz, mode) = (dial as f64 / 1e6, mode.name());
    format!("{:02}{m:02}{d:02}_{h:02}{min:02}{s:02} {mhz:9.3} {way} {mode:<6} {snr:6.0} {dt:4.1} {hz:4.0} {text}\r\n", y % 100)
}
