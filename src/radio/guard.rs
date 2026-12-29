//! The guard between the program and the radio. It is a process of its own, so that the radio goes back to
//! receiving when the program crashes, hangs or is ended by the user.
//!
//! It hears lines on its standard input: `tune <Hz>`, `transmit <from> <to> <shift>` in milliseconds from now and Hz,
//! `longest <ms>` for the messages of the mode, and `receive`. It says how things are on its standard output: `trouble`
//! until `good` is about the link, and `careful` until `calm` about the radio. When its input ends, the program is gone.
//!
//! Hamlib may say yes to "receive" while the radio missed it. So the guard asks the radio itself, and says `receiving`
//! only after that.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::hamlib::Rig;
use super::{KeyBy, RadioSettings, Split};

/// A message in FT8 takes 12.64 s. Nothing makes the radio transmit longer than this, unless the program said that
/// the mode has longer messages.
pub const LONGEST: Duration = Duration::from_millis(13_500);
/// And whatever the program says, never longer than for a message in WSPR, which takes 110.6 s.
pub const LONGEST_OF_ALL: Duration = Duration::from_millis(112_000);
const AGAIN: Duration = Duration::from_secs(3);
/// How long it goes on trying to make the radio receive when the program is gone.
const GIVE_UP: Duration = Duration::from_secs(60);
/// For Kenwood radios, Hamlib repeats an answer of half a second ago, also when it is told to remember nothing. So
/// "it receives" is only believed the second time, after this.
const OLD_NEWS: Duration = Duration::from_millis(600);
/// So long after a message, a radio that transmits is still doing it for us.
const OURS: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize)]
pub struct Work {
    pub settings: RadioSettings,
    pub rigctld: PathBuf,
}

/// For `main`, when the program was started as the guard.
pub fn run(work: &str) -> Result<()> {
    let work: Work = serde_json::from_str(work)?;
    let (to, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if to.send(line).is_err() {
                return;
            }
        }
    });
    serve(&work, &lines, |line| {
        let mut out = std::io::stdout().lock();
        // The program may be gone. The end of the input will tell.
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    });
    Ok(())
}

/// What the user has to know, while the link itself is good.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// The radio was told to receive, and says that it transmits.
    Stuck,
    /// It did not do what it was told.
    Missed,
    /// It transmits, and not for us.
    ByHand,
}

struct Guard<'a> {
    set: &'a RadioSettings,
    rigctld: &'a Path,
    say: &'a dyn Fn(&str),
    rig: Option<Rig>,
    /// It answered, and has its mode.
    ready: bool,
    tried: Option<Instant>,
    /// When to transmit, until when, and how much higher.
    due: Option<(Instant, Instant, i64)>,
    longest: Duration,
    /// Until the radio said that it receives, it may be transmitting: an earlier guard may have been killed.
    on: bool,
    /// Whether it was told to transmit, and not to receive after that.
    keyed: bool,
    /// Whether it ever transmitted for us.
    ever: bool,
    /// Whether it ever said itself if it transmits. After that, no answer is not a reason to believe that it receives.
    tells: bool,
    /// How much higher it is now than it receives.
    shift: i64,
    /// Since when it is told to receive, how often, and when to tell it again.
    stopping: Option<(Instant, u32, Instant)>,
    /// It said once that it receives. That may be old news.
    said_so: bool,
    stopped: Option<Instant>,
    /// Where the radio has to go back to after the message.
    home: Option<u64>,
    /// A new frequency, for as soon as the radio receives, and how many were asked for.
    wish: Option<u64>,
    wishes: u32,
    looked: Option<Instant>,
    asked: Option<Instant>,
    /// In this message the radio said that it transmits, and after that so many times that it does not.
    heard: bool,
    silent: u32,
    careful: Option<(Why, Instant)>,
}

impl Guard<'_> {
    fn careful(&mut self, why: Why, text: &str) {
        if self.careful.is_none_or(|(w, _)| w != why) {
            (self.say)(&format!("careful {text}"));
        }
        self.careful = Some((why, Instant::now()));
    }

    fn calm(&mut self, why: Why) {
        if self.careful.is_some_and(|(w, _)| w == why) {
            self.careful = None;
            (self.say)("calm");
        }
    }

    /// Answers for every frequency that was asked for, also when it came to nothing.
    fn wishes_are_done(&mut self) {
        self.wish = None;
        for _ in 0..std::mem::take(&mut self.wishes) {
            (self.say)("tuned");
        }
    }

    fn missed(&mut self, hz: u64) {
        self.careful(Why::Missed, &format!("The radio did not go to {:.4} MHz. Look at its display.", hz as f64 / 1e6));
    }

    /// Does what is to be done now. After an error the link cannot be trusted.
    fn step(&mut self) -> Result<()> {
        if self.rig.is_none() && self.tried.is_none_or(|t| t.elapsed() > AGAIN) {
            self.tried = Some(Instant::now());
            self.rig = Some(Rig::start(self.rigctld, self.set)?);
        }
        if self.rig.is_none() {
            self.wishes_are_done();
            return Ok(());
        }
        let now = Instant::now();
        let wanted = self.ready && self.due.is_some_and(|(from, to, _)| (from..to).contains(&now));
        if self.due.is_some_and(|(_, to, _)| now >= to) {
            self.due = None;
        }
        // A new message while the last stop is still being checked begins at once: what that stop was for is over. But
        // not when the radio does not stop, or has to go somewhere else first.
        let at_once = self.wish.is_none()
            && self.careful.is_none_or(|(w, _)| w != Why::Stuck)
            && self.due.is_some_and(|(.., shift)| self.set.split == Split::None || shift == self.shift);
        // Before everything else. Some radios do nothing else as long as they transmit.
        if self.on && (!wanted || !self.keyed && !at_once) && !self.receive()? {
            return Ok(());
        }
        let Some(r) = &mut self.rig else { return Ok(()) };
        if !self.ready {
            // Something has to answer before it is good.
            r.frequency()?;
            r.set_mode(self.set.mode)?;
            self.ready = true;
            (self.say)("good");
        }
        if !self.on
            && let Some(hz) = self.wish
        {
            let there = r.tune(hz, !self.set.plain)?;
            if there {
                r.set_mode(self.set.mode)?;
                self.calm(Why::Missed);
            } else {
                self.missed(hz);
            }
            self.looked = None;
            self.wishes_are_done();
        } else if wanted && !self.keyed {
            self.transmit()?;
        } else if self.on {
            self.watch(now)?;
        } else if self.due.is_none() {
            self.look()?;
        }
        Ok(())
    }

    /// Whether the radio says that it transmits. None: it refuses to say.
    fn asks(&mut self) -> Result<Option<bool>> {
        let says = self.rig.as_mut().context("the link is closed")?.transmits()?;
        self.tells |= says.is_some();
        Ok(says)
    }

    /// Tells the radio to receive, and believes only what the radio says itself. It is told again and again.
    fn receive(&mut self) -> Result<bool> {
        let keys = self.set.keys();
        self.keyed = false;
        let Some(r) = &mut self.rig else { return Ok(false) };
        if self.stopping.is_some_and(|(.., next)| Instant::now() < next) {
            return Ok(false);
        }
        if keys {
            let (since, times, _) = self.stopping.unwrap_or((Instant::now(), 0, Instant::now()));
            if !self.said_so {
                r.transmit(false, self.set.sound)?;
            }
            let says = self.asks()?;
            if says == Some(true) || says.is_none() && self.tells {
                self.said_so = false;
                self.stopping = Some((since, times + 1, Instant::now() + Duration::from_millis(100)));
                if times >= 2 && since.elapsed() > Duration::from_secs(2) {
                    self.careful(Why::Stuck, "The radio may still be transmitting. Make it receive by hand, or switch it off.");
                }
                return Ok(false);
            }
            // A wire is what it is.
            if says == Some(false) && !self.said_so && self.set.key_by == KeyBy::Command {
                self.said_so = true;
                self.stopping = Some((since, times, Instant::now() + OLD_NEWS));
                return Ok(false);
            }
        }
        self.said_so = false;
        let Some(r) = &mut self.rig else { return Ok(false) };
        if self.set.split == Split::Radio && self.ever {
            r.split(None)?;
        }
        // It goes somewhere else at once if the user wants that.
        if let Some(here) = self.home.filter(|_| self.wish.is_none())
            && !r.tune(here, !self.set.plain)?
        {
            self.missed(here);
        }
        (self.on, self.home, self.shift, self.stopping, self.stopped) = (false, None, 0, None, Some(Instant::now()));
        (self.say)("receiving");
        self.calm(Why::Stuck);
        Ok(true)
    }

    fn transmit(&mut self) -> Result<()> {
        let Some(r) = &mut self.rig else { return Ok(()) };
        // Before the command: if it fails, nobody knows whether the radio heard it.
        (self.on, self.keyed, self.ever, self.heard, self.silent) = (true, true, true, false, 0);
        (self.stopping, self.said_so) = (None, false);
        if let Some((.., shift)) = self.due.filter(|(.., shift)| *shift != self.shift) {
            self.shift = shift;
            let here = r.frequency()?;
            let there = here.saturating_add_signed(shift);
            match self.set.split {
                Split::None => {}
                Split::Radio => r.split(Some(there))?,
                Split::Fake => {
                    self.home = Some(here);
                    if !r.tune(there, !self.set.plain)? {
                        // Not on the wrong place.
                        self.due = None;
                        self.missed(there);
                        return Ok(());
                    }
                }
            }
            (self.say)(&format!("moved {there}"));
        }
        if self.set.keys() {
            r.transmit(true, self.set.sound)?;
        }
        self.asked = Some(Instant::now());
        (self.say)("transmitting");
        Ok(())
    }

    /// During a message: is the radio still there, and does it still transmit?
    fn watch(&mut self, now: Instant) -> Result<()> {
        let ending = self.due.is_none_or(|(_, to, _)| to < now + Duration::from_millis(300));
        let Some(r) = self.rig.as_mut().filter(|_| !self.set.plain && self.set.keys() && !ending) else { return Ok(()) };
        if self.asked.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return Ok(());
        }
        self.asked = Some(now);
        // A wire says nothing about the radio, and its frequency does.
        if self.set.key_by != KeyBy::Command {
            return r.frequency().map(drop);
        }
        match self.asks()? {
            Some(true) => (self.heard, self.silent) = (true, 0),
            Some(false) if self.heard => self.silent += 1,
            _ => {}
        }
        if self.silent >= 2 {
            self.due = None;
            self.careful(Why::Missed, "The radio stopped transmitting by itself.");
        }
        Ok(())
    }

    fn look(&mut self) -> Result<()> {
        let Some(r) = &mut self.rig else { return Ok(()) };
        let every = Duration::from_secs(self.set.ask_every.clamp(1, 60) as u64);
        if self.looked.is_none_or(|t| t.elapsed() > every) {
            self.looked = Some(Instant::now());
            (self.say)(&format!("frequency {}", r.frequency()?));
        }
        let by_hand = self.careful.is_some_and(|(w, _)| w == Why::ByHand);
        if self.set.key_by == KeyBy::Command && self.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(if by_hand { 1 } else { 5 })) {
            self.asked = Some(Instant::now());
            match self.asks()? {
                // Ours after all. Later than this it is somebody with a microphone or a key, who may go on.
                Some(true) if self.stopped.is_some_and(|t| t.elapsed() < OURS) => self.on = true,
                Some(true) => self.careful(Why::ByHand, "The radio is transmitting, and not for this program."),
                Some(false) => self.calm(Why::ByHand),
                None => {}
            }
        }
        if self.careful.is_some_and(|(w, t)| w == Why::Missed && t.elapsed() > Duration::from_secs(10)) {
            self.calm(Why::Missed);
        }
        Ok(())
    }
}

fn serve(work: &Work, lines: &Receiver<String>, say: impl Fn(&str)) {
    let mut g = Guard {
        set: &work.settings,
        rigctld: &work.rigctld,
        say: &say,
        rig: None,
        ready: false,
        tried: None,
        due: None,
        longest: LONGEST,
        on: work.settings.keys(),
        keyed: false,
        ever: false,
        tells: false,
        shift: 0,
        stopping: None,
        said_so: false,
        stopped: None,
        home: None,
        wish: None,
        wishes: 0,
        looked: None,
        asked: None,
        heard: false,
        silent: 0,
        careful: None,
    };
    // When the program ended.
    let mut gone: Option<Instant> = None;
    loop {
        if let Err(e) = g.step() {
            // A new line to the radio, and the first thing it hears there is to receive.
            (g.rig, g.ready, g.due, g.keyed, g.stopping, g.said_so, g.careful) = (None, false, None, false, None, false, None);
            let more = if g.on && g.ever { " It may still be transmitting: look at it." } else { "" };
            say(&format!("trouble No link to the radio: {e}. Is it on, and is its cable in?{more}"));
            g.wishes_are_done();
        }
        if gone.is_some_and(|t| !g.ever || !g.on || t.elapsed() > GIVE_UP) {
            return;
        }
        let wait = if g.due.is_some() || g.on || g.wish.is_some() { 5 } else { 50 };
        let line = match lines.recv_timeout(Duration::from_millis(wait)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                (g.due, g.wish) = (None, None);
                if gone.is_none() {
                    gone = Some(Instant::now());
                } else {
                    std::thread::sleep(Duration::from_millis(wait));
                }
                continue;
            }
        };
        let mut words = line.split(' ');
        let what = words.next();
        let mut number = || words.next().and_then(|w| w.parse::<i64>().ok());
        match (what, number().and_then(|n| u64::try_from(n).ok()), number().and_then(|n| u64::try_from(n).ok())) {
            (Some("tune"), Some(hz), _) => {
                // Not while transmitting: the radio would send on the new frequency.
                g.due = None;
                g.wish = Some(hz);
                g.wishes += 1;
            }
            (Some("transmit"), Some(from), Some(to)) => {
                let now = Instant::now();
                let from = now + Duration::from_millis(from.min(60_000));
                let shift = number().unwrap_or(0).clamp(-3000, 3000);
                g.due = Some((from, (now + Duration::from_millis(to.min(120_000))).min(from + g.longest), shift));
            }
            (Some("longest"), Some(ms), _) => g.longest = Duration::from_millis(ms).clamp(LONGEST, LONGEST_OF_ALL),
            (Some("receive"), ..) => g.due = None,
            _ => {}
        }
    }
}

/// Lets Windows end this program together with ours, however ours ends. Otherwise it would keep the serial port.
pub fn goes_with_us(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    // The handle is never closed. Windows does that at the end of this process, and that is the point.
    static JOB: OnceLock<Option<isize>> = OnceLock::new();
    // SAFETY: the structure goes with its own size, and both handles are open.
    unsafe {
        let job = JOB.get_or_init(|| {
            let job = CreateJobObjectW(None, None).ok()?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size).ok()?;
            Some(job.0 as isize)
        });
        if let Some(job) = job {
            let _ = AssignProcessToJobObject(HANDLE(*job as *mut _), HANDLE(child.as_raw_handle()));
        }
    }
}
