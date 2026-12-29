//! The guard between the program and the radio. It is a process of its own, so that the radio goes back to
//! receiving when the program crashes, hangs or is ended by the user.
//!
//! It hears lines on its standard input: `tune <Hz>`, `transmit <from> <to> <shift>` in milliseconds
//! from now and Hz, `longest <ms>` for the messages of the mode, and `receive`. It says how things are on its standard output. When its input ends, the program is gone.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::hamlib::Rig;
use super::{RadioSettings, Split};

/// A message in FT8 takes 12.64 s. Nothing makes the radio transmit longer than this, unless the program said that
/// the mode has longer messages.
pub const LONGEST: Duration = Duration::from_millis(13_500);
/// And whatever the program says, never longer than for a message in WSPR, which takes 110.6 s.
pub const LONGEST_OF_ALL: Duration = Duration::from_millis(112_000);
const AGAIN: Duration = Duration::from_secs(3);
/// How long it goes on trying to make the radio receive when the program is gone.
const GIVE_UP: Duration = Duration::from_secs(60);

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

fn serve(work: &Work, lines: &Receiver<String>, say: impl Fn(&str)) {
    let keys = work.settings.keys();
    let look = Duration::from_secs(work.settings.ask_every.clamp(1, 60) as u64);
    let mut rig: Option<Rig> = None;
    let mut tried: Option<Instant> = None;
    let mut looked: Option<Instant> = None;
    // When to transmit, until when, and how much higher.
    let mut due: Option<(Instant, Instant, i64)> = None;
    let mut longest = LONGEST;
    // Where the radio has to go back to after the message.
    let mut home: Option<u64> = None;
    // Until the radio said yes to receiving, it may be transmitting: an earlier guard may have been killed.
    let mut on = keys;
    let mut ever = false;
    // When the program ended.
    let mut gone: Option<Instant> = None;
    loop {
        let result = (|| -> Result<()> {
            if rig.is_none() && tried.is_none_or(|t| t.elapsed() > AGAIN) {
                tried = Some(Instant::now());
                let mut r = Rig::start(&work.rigctld, &work.settings)?;
                // Something has to answer before it is good.
                r.frequency()?;
                r.set_mode(work.settings.mode)?;
                rig = Some(r);
                say("good");
            }
            let Some(r) = &mut rig else { return Ok(()) };
            let now = Instant::now();
            let wanted = due.is_some_and(|(from, to, _)| (from..to).contains(&now));
            if due.is_some_and(|(_, to, _)| now >= to) {
                due = None;
            }
            if wanted && !on {
                // Before the command: if it fails, nobody knows whether the radio heard it.
                (on, ever) = (true, true);
                if let Some((.., shift)) = due.filter(|(.., shift)| *shift != 0) {
                    let here = r.frequency()?;
                    let there = here.saturating_add_signed(shift);
                    match work.settings.split {
                        Split::None => {}
                        Split::Radio => r.split(Some(there))?,
                        Split::Fake => {
                            home = Some(here);
                            r.tune(there)?;
                        }
                    }
                    say(&format!("moved {there}"));
                }
                if keys {
                    r.transmit(true, work.settings.sound)?;
                }
                say("transmitting");
            } else if on && !wanted {
                if keys {
                    r.transmit(false, work.settings.sound)?;
                }
                if work.settings.split == Split::Radio && ever {
                    r.split(None)?;
                }
                if let Some(here) = home {
                    r.tune(here)?;
                    home = None;
                }
                on = false;
                say("receiving");
            }
            if due.is_none() && looked.is_none_or(|t| t.elapsed() > look) {
                looked = Some(Instant::now());
                say(&format!("frequency {}", r.frequency()?));
            }
            Ok(())
        })();
        if let Err(e) = result {
            // A new line to the radio, and the first thing it hears there is to receive.
            (rig, due) = (None, None);
            say(&format!("trouble No link to the radio: {e}. Is it on, and is its cable in?"));
        }
        if gone.is_some_and(|t| !ever || !on || t.elapsed() > GIVE_UP) {
            return;
        }
        let wait = if due.is_some() || on { 5 } else { 50 };
        let line = match lines.recv_timeout(Duration::from_millis(wait)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                due = None;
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
                due = None;
                if let Some(r) = &mut rig {
                    let receive = if on && keys { r.transmit(false, work.settings.sound) } else { Ok(()) };
                    let done = receive.and_then(|()| r.tune(hz)).and_then(|()| r.set_mode(work.settings.mode));
                    if done.is_ok() {
                        (on, home) = (false, None);
                    }
                    if let Err(e) = done {
                        rig = None;
                        say(&format!("trouble The radio did not take the frequency: {e}."));
                    }
                }
                looked = None;
                say("tuned");
            }
            (Some("transmit"), Some(from), Some(to)) => {
                let now = Instant::now();
                let from = now + Duration::from_millis(from.min(60_000));
                let shift = number().unwrap_or(0).clamp(-3000, 3000);
                due = Some((from, (now + Duration::from_millis(to.min(120_000))).min(from + longest), shift));
            }
            (Some("longest"), Some(ms), _) => longest = Duration::from_millis(ms).clamp(LONGEST, LONGEST_OF_ALL),
            (Some("receive"), ..) => due = None,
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
