//! Looks once a day whether there is a newer version, and puts it in place when the user asks for that.
//! The way it goes is that of ShackPatch.
//!
//! With P the running program, such as `armchaircopy.exe`:
//!
//! 1. The new program comes in as `P.new.exe`, and is compared with the list of check sums of that version. From before that
//!    comparison until its window is there, we keep it open, so that nobody else can change it or put another one there.
//! 2. It has to say its version when it is asked.
//! 3. `P.old.exe` becomes a second name of the running program, and then `P.new.exe` gets the name P. Windows does that
//!    in one step, so at every moment there is a working program at P.
//! 4. The window closes, everything stops, and the new program starts. It says so when its window is there. Only then
//!    the old one ends, and the new one removes `P.old.exe`.
//! 5. If its window does not come, what it started is ended too. `P.old.exe` gets the name P back, and starts again. If the new
//!    one is still in use, by a box on the screen or by another copy, it is moved aside to `P.failed.exe`.

mod http;
pub mod release;

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_RENAME_INFO, FILE_SHARE_READ, FileRenameInfoEx, SetFileInformationByHandle};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetErrorMode};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::core::HSTRING;

use crate::engine::Engine;
use crate::station::Station;
use crate::time::{Ms, now};
use release::{Feed, PROGRAM, Release, SUMS, TRIAL, Version};

/// Set for the program that starts after an update: what to signal once its window is there.
const UP: &str = "ARMCHAIRCOPY_UPDATED";
/// Set when the old program starts again: the version that did not come up.
const CAME_BACK: &str = "ARMCHAIRCOPY_UPDATE_CAME_BACK";
const DAY_MS: Ms = 24 * 60 * 60 * 1000;
const FIRST_LOOK: Duration = Duration::from_secs(5);
/// An answer about a version, and the list of check sums, are much smaller.
const MOST_TEXT: u64 = 1 << 20;

/// What is kept in the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Looking {
    pub on: bool,
    pub last: Ms,
    /// The newer version that was found.
    pub newest: Option<String>,
}

impl Default for Looking {
    fn default() -> Self {
        Looking { on: true, last: 0, newest: None }
    }
}

impl Looking {
    /// Once a day. A last time in the future comes from a clock that was wrong.
    fn is_due(&self, now: Ms) -> bool {
        self.on && !(0..DAY_MS).contains(&(now - self.last))
    }

    /// If it is still newer than this program.
    pub fn newer(&self) -> Option<Version> {
        self.newest.as_deref().and_then(Version::parse).filter(|v| *v > Version::own())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Idle,
    Asking,
    /// Percent.
    Getting(u8),
    Checking,
    Restarting,
    Refused(Why),
}

/// Why there is no new version now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// A contact goes on, or sending is on.
    Busy,
    NoAnswer,
    /// The version that was found is gone.
    Gone,
    /// It has no program with a check sum.
    NotWhole,
    CutOff,
    WrongSum,
    DoesNotRun,
    /// Nothing can be written in the folder of the program.
    Locked,
    /// The disk cannot give a file a second name, so the old program cannot be kept. Some USB sticks and network folders.
    NoSecondName,
    /// Another copy of the program is getting it now, or still runs an even older version.
    OtherCopy,
    /// It was put in place but its window did not come, so the old one is back.
    CameBack(Version),
}

/// What came of "Look now".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Looked {
    Busy,
    Newest,
    NoAnswer,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub stage: Stage,
    pub looked: Option<Looked>,
    /// This is the first run after an update.
    pub updated: bool,
    /// The user does not want to hear about it until the next start.
    pub later: bool,
}

#[derive(Clone, Copy)]
enum Wish {
    Look,
    Install,
}

pub struct Updates {
    /// None in a test run without a pretend GitHub: then nothing is ever asked.
    feed: Option<Feed>,
    paths: Option<Paths>,
    pub state: Mutex<State>,
    wish: Mutex<Option<Wish>>,
    /// The new program is in place, and waits for this one to end.
    ready: Mutex<Option<Ready>>,
    up: AtomicBool,
}

struct Ready {
    to: Version,
    /// Holds the new program. None if another copy put it there.
    held: Option<File>,
}

#[derive(Clone)]
struct Paths {
    program: PathBuf,
    new: PathBuf,
    old: PathBuf,
    /// A new one that did not start, when it could not be thrown away.
    failed: PathBuf,
}

impl Paths {
    fn of(program: PathBuf) -> Paths {
        Paths { new: program.with_extension("new.exe"), old: program.with_extension("old.exe"), failed: program.with_extension("failed.exe"), program }
    }

    /// The running program gets a second name, under which it stays when the new one takes its place.
    fn keep_old(&self) -> Result<(), Why> {
        if self.old.exists() {
            // It cannot go while a copy of the program still runs it.
            fs::remove_file(&self.old).map_err(|_| Why::OtherCopy)?;
        }
        fs::hard_link(&self.program, &self.old).map_err(|_| Why::NoSecondName)
    }

    /// Puts the new program in the place of the running one. It stays open, and closed to others, all the while.
    fn swap(&self, new: &File) -> Result<(), Why> {
        self.keep_old()?;
        // A virus scanner may still be looking at it.
        patiently(10, || rename_open(new, &self.program)).map_err(|_| {
            let _ = fs::remove_file(&self.old);
            Why::Locked
        })
    }

    fn swap_back(&self) -> Result<()> {
        if patiently(2, || fs::rename(&self.old, &self.program)).is_ok() {
            return Ok(());
        }
        // Somebody still runs the new one. Windows lets a running program have another name, but not disappear.
        let _ = fs::remove_file(&self.failed);
        patiently(5, || fs::rename(&self.program, &self.failed))?;
        patiently(10, || fs::rename(&self.old, &self.program)).inspect_err(|_| {
            // Better a new one that does not start than none at all.
            let _ = fs::rename(&self.failed, &self.program);
        })?;
        let _ = fs::remove_file(&self.failed);
        Ok(())
    }
}

/// Gives an open file another name, and replaces what has that name now.
fn rename_open(file: &File, to: &Path) -> std::io::Result<()> {
    // From Windows' own description of FILE_RENAME_INFO: replace what is there, also while it is in use.
    const REPLACE: u32 = 1;
    const WHILE_IN_USE: u32 = 2;
    let name: Vec<u16> = to.as_os_str().encode_wide().collect();
    let size = size_of::<FILE_RENAME_INFO>() + 2 * name.len();
    let mut room = vec![0u64; size.div_ceil(8)];
    let info = room.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: there is room for the structure with the whole name and a zero after it, on a multiple of 8. The file is open.
    unsafe {
        (*info).Anonymous.Flags = REPLACE | WHILE_IN_USE;
        (*info).FileNameLength = 2 * name.len() as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (&raw mut (*info).FileName).cast::<u16>(), name.len());
        SetFileInformationByHandle(HANDLE(file.as_raw_handle()), FileRenameInfoEx, info.cast(), size as u32)?;
    }
    Ok(())
}

/// Tries for so many seconds.
fn patiently(seconds: u64, f: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        match f() {
            Err(e) if e.kind() != ErrorKind::NotFound && Instant::now() < end => std::thread::sleep(Duration::from_millis(200)),
            r => return r,
        }
    }
}

/// Whether the program can go away for a moment: no contact, and sending is off.
pub fn is_free(s: &Station) -> bool {
    !s.switch.is_on() && s.on_air.is_none() && s.sequence.step().is_none() && !s.fox.on
}

impl Updates {
    pub fn new(feed: Option<Feed>, program: Option<PathBuf>) -> Updates {
        let mut state = State { updated: std::env::var_os(UP).is_some(), ..State::default() };
        if let Some(v) = std::env::var(CAME_BACK).ok().and_then(|v| Version::parse(&v)) {
            state.stage = Stage::Refused(Why::CameBack(v));
        }
        Updates { feed, paths: program.map(Paths::of), state: Mutex::new(state), wish: Mutex::default(), ready: Mutex::default(), up: AtomicBool::new(false) }
    }

    pub fn look(&self) {
        self.state.lock().unwrap().looked = Some(Looked::Busy);
        *self.wish.lock().unwrap() = Some(Wish::Look);
    }

    pub fn install(&self) {
        self.state.lock().unwrap().stage = Stage::Asking;
        *self.wish.lock().unwrap() = Some(Wish::Install);
    }

    pub fn set_stage(&self, stage: Stage) {
        self.state.lock().unwrap().stage = stage;
    }

    /// The window was drawn, so the old program that started this one can go.
    pub fn is_up(&self) {
        if self.up.swap(true, Relaxed) {
            return;
        }
        if let Some(event) = waiting() {
            // SAFETY: the handle is open.
            let _ = unsafe { SetEvent(HANDLE(event.as_raw_handle())) };
        }
    }

    /// What is left to do when this program has stopped, if there is a new one.
    pub fn hand_over(&self, settings: &Path) -> Option<HandOver> {
        let Ready { to, held } = self.ready.lock().unwrap().take()?;
        Some(HandOver { paths: self.paths.clone()?, settings: settings.into(), to, held, patience: Duration::from_secs(60) })
    }

    fn is_wanted(&self) -> bool {
        self.feed.is_some()
    }
}

/// What the old program waits for, if it is still there to wait for this one.
fn waiting() -> Option<OwnedHandle> {
    let name = HSTRING::from(std::env::var(UP).ok()?);
    // SAFETY: the text lives through the call, and the handle is ours alone.
    unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name).ok().map(|e| OwnedHandle::from_raw_handle(e.0)) }
}

/// Whether this is a new program whose window has not come yet, and the old one is ready to come back. Then no box should
/// wait for a click.
pub fn is_on_trial() -> bool {
    // SAFETY: the handle is open, and this does not wait.
    waiting().is_some_and(|e| unsafe { WaitForSingleObject(HANDLE(e.as_raw_handle()), 0) } != WAIT_OBJECT_0)
}

/// Starts something that has to go on when a new version is ended because its window does not come: the guard of the
/// radio, which first makes it receive.
pub fn start_outliving(c: &mut Command, flags: u32) -> std::io::Result<Child> {
    if is_on_trial()
        && let Ok(child) = c.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB.0).spawn()
    {
        return Ok(child);
    }
    c.creation_flags(flags).spawn()
}

/// Another copy of the program that starts now has nothing to do with an update.
pub fn not_after_update(c: &mut Command) -> &mut Command {
    c.env_remove(UP).env_remove(CAME_BACK)
}

/// Runs as long as the program.
pub fn run(e: &Arc<Engine>) {
    let u = &e.updates;
    if !u.is_wanted() {
        return;
    }
    let start = Instant::now();
    let mut leftover = u.paths.as_ref().filter(|p| {
        // From an update that was cut off.
        let _ = fs::remove_file(&p.new);
        p.old.exists() || p.failed.exists()
    });
    let mut tried = Instant::now();
    while !e.is_stopping() {
        std::thread::sleep(Duration::from_millis(200));
        if u.up.load(Relaxed) && tried.elapsed() > Duration::from_secs(1) {
            tried = Instant::now();
            // Fails while the old program still runs.
            let gone = |f: &Path| !f.exists() || fs::remove_file(f).is_ok();
            leftover.take_if(|p| gone(&p.old) & gone(&p.failed));
        }
        let wish = u.wish.lock().unwrap().take();
        match wish {
            Some(Wish::Look) => look(e),
            Some(Wish::Install) => match install(e) {
                Ok(ready) => {
                    u.set_stage(Stage::Restarting);
                    *u.ready.lock().unwrap() = Some(ready);
                    e.close.store(true, Relaxed);
                    e.changed();
                    return;
                }
                Err(why) => {
                    u.set_stage(Stage::Refused(why));
                    e.changed();
                }
            },
            // Not before the first questions are answered, and not during a contact or while sending is on.
            None if start.elapsed() > FIRST_LOOK && u.up.load(Relaxed) => {
                let c = e.config();
                if !c.here().is_empty() && c.updates.is_due(now()) && is_free(&e.lock()) {
                    look(e);
                }
            }
            None => {}
        }
    }
}

fn text(e: &Engine, feed: Feed, url: &str) -> Result<(u32, Vec<u8>)> {
    let mut all = vec![];
    let code = http::get(feed, url, MOST_TEXT, Duration::from_secs(30), |b| {
        ensure!(!e.is_stopping(), "the program ends");
        all.extend_from_slice(b);
        Ok(())
    })?;
    Ok((code, all))
}

/// Asks for the newest version. Ok(None): there is none.
fn ask(e: &Engine, feed: Feed) -> Result<Option<Release>> {
    match text(e, feed, &feed.newest())? {
        (200, answer) => release::read_answer(&answer).context("an answer that makes no sense").map(Some),
        (404, _) => Ok(None),
        (code, _) => anyhow::bail!("GitHub said {code}"),
    }
}

fn look(e: &Arc<Engine>) {
    let answer = e.updates.feed.context("a test run").and_then(|f| ask(e, f));
    let newest = answer.as_ref().ok().map(|r| r.map(|r| r.version).filter(|v| *v > Version::own()));
    // Without an answer it also counts for today.
    e.change(|c| {
        c.updates.last = now();
        if let Some(v) = newest {
            c.updates.newest = v.map(|v| v.to_string());
        }
    });
    {
        let mut state = e.updates.state.lock().unwrap();
        // Only whoever asked hears that there is nothing.
        let asked = state.looked.is_some();
        state.looked = match newest {
            None => Some(Looked::NoAnswer),
            Some(None) => Some(Looked::Newest),
            Some(Some(_)) => None,
        }
        .filter(|_| asked);
        state.later &= !asked;
    }
    e.changed();
}

fn install(e: &Arc<Engine>) -> Result<Ready, Why> {
    let u = &e.updates;
    let stage = |s| {
        u.set_stage(s);
        e.changed();
    };
    let free = || is_free(&e.lock());
    if !free() {
        return Err(Why::Busy);
    }
    let (Some(feed), Some(paths)) = (u.feed, &u.paths) else { return Err(Why::Locked) };
    let found = ask(e, feed).map_err(|_| Why::NoAnswer)?;
    let newer = found.filter(|r| r.version > Version::own());
    // It may be another one than was found yesterday.
    e.change(|c| c.updates.newest = newer.map(|r| r.version.to_string()));
    let r = newer.ok_or(Why::Gone)?;
    let v = r.version;
    // Another copy of the program did it already.
    if says(&paths.program, v) {
        return if leave(e) { Ok(Ready { to: v, held: None }) } else { Err(Why::Busy) };
    }
    let size = r.size.ok_or(Why::NotWhole)?;
    let sum = match text(e, feed, &feed.file(v, SUMS)) {
        Ok((200, list)) => release::read_sums(&list).ok_or(Why::NotWhole)?,
        Ok(_) => return Err(Why::NotWhole),
        Err(_) => return Err(Why::NoAnswer),
    };

    let taken = |e: std::io::Error| if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) { Why::OtherCopy } else { Why::Locked };
    let mut file = create(&paths.new).map_err(taken)?;
    let clean = |why: Why| {
        let _ = fs::remove_file(&paths.new);
        why
    };
    // Now, and not after the whole download.
    let kept = paths.keep_old();
    if kept.is_ok() {
        let _ = fs::remove_file(&paths.old);
    }
    if let Err(why) = kept {
        drop(file);
        return Err(clean(why));
    }
    let got = download(e, feed, v, size, &mut file, |percent| stage(Stage::Getting(percent)));
    drop(file);
    // It has to be closed for writing before it can run. So the sum is made of what is on the disk, and nobody can
    // write in it from then on, or put another one there, until its window has come.
    let held = match got.and_then(|()| hold(&paths.new, &sum)) {
        Err(_) => return Err(clean(Why::CutOff)),
        Ok(None) => return Err(clean(Why::WrongSum)),
        Ok(Some(held)) => held,
    };
    stage(Stage::Checking);
    let why = if !says(&paths.new, v) {
        Why::DoesNotRun
    } else if !leave(e) {
        // Somebody began a contact meanwhile.
        Why::Busy
    } else if let Err(why) = paths.swap(&held) {
        e.lock().leaving = false;
        why
    } else {
        return Ok(Ready { to: v, held: Some(held) });
    };
    drop(held);
    Err(clean(why))
}

/// From here on sending cannot be turned on any more. False if it is on, or a contact goes on.
fn leave(e: &Engine) -> bool {
    let mut s = e.lock();
    s.leaving = is_free(&s);
    s.leaving
}

/// Nobody else can write in it while we do.
fn create(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(path)
}

/// Opens the file so that nobody else can change, replace or rename it. None if it is not what it should be.
fn hold(path: &Path, sum: &[u8; 32]) -> Result<Option<File>> {
    let end = Instant::now() + Duration::from_secs(10);
    let mut file = loop {
        match OpenOptions::new().access_mode(GENERIC_READ.0 | DELETE.0).share_mode(FILE_SHARE_READ.0).open(path) {
            // A virus scanner may be looking at it.
            Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(200)),
            r => break r?,
        }
    };
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok((hash.finalize()[..] == sum[..]).then_some(file))
}

fn download(e: &Engine, feed: Feed, v: Version, size: u64, file: &mut File, progress: impl Fn(u8)) -> Result<()> {
    let (mut sum, mut shown) = (0, 0);
    let code = http::get(feed, &feed.file(v, PROGRAM), size, Duration::from_secs(30 * 60), |b| {
        ensure!(!e.is_stopping(), "the program ends");
        file.write_all(b)?;
        sum += b.len() as u64;
        let percent = (sum * 100 / size) as u8;
        if percent != shown {
            shown = percent;
            progress(percent);
        }
        Ok(())
    })?;
    ensure!(code == 200 && sum == size, "code {code}, {sum} bytes");
    // On the disk before it takes the place of the old one, also when the power goes.
    file.sync_all()?;
    Ok(())
}

/// Windows shows no box of its own when a program cannot start. What we start gets this too.
fn no_boxes() {
    // SAFETY: it only sets two flags of this process.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX) };
}

/// Whether this program runs at all, and says that it is this version.
fn says(program: &Path, v: Version) -> bool {
    no_boxes();
    let try_it = || -> Result<bool> {
        let mut child = Command::new(program).arg("--version").creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        // SAFETY: the child is ours, so its handle is open.
        let done = unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 20_000) } == WAIT_OBJECT_0;
        if !done {
            child.kill()?;
        }
        let out = child.wait_with_output()?;
        Ok(done && out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == format!("armchaircopy {v}{TRIAL}"))
    };
    // Again if it does not start, because a virus scanner may keep a new file closed for a moment.
    (0..3).find_map(|i| {
        std::thread::sleep(Duration::from_millis(500 * i));
        try_it().ok()
    }) == Some(true)
}

/// Starts the new program after this one has stopped, and puts the old one back if its window does not come.
pub struct HandOver {
    paths: Paths,
    settings: PathBuf,
    to: Version,
    held: Option<File>,
    pub patience: Duration,
}

impl HandOver {
    /// Whether the new one came up. With the same arguments as this one got.
    pub fn go(mut self) -> Result<bool> {
        // A new version might write them in a form that this one cannot read.
        let settings = fs::read(&self.settings).ok();
        // If it cannot even be tried, the old one comes back as well.
        if self.starts().unwrap_or(false) {
            return Ok(true);
        }
        // Our own hold on it is in the way now.
        self.held = None;
        self.paths.swap_back().with_context(|| format!("the new version did not start. The old one is {}", self.paths.old.display()))?;
        if let Some(s) = settings {
            // If this fails, those of the new version stay whole. The old program says so if it cannot read them.
            let _ = self.put_back(&s);
        }
        self.start().env_remove(UP).env(CAME_BACK, self.to.to_string()).spawn()?;
        Ok(false)
    }

    /// Only if they changed, and written next to it first: a full disk may not empty them.
    fn put_back(&self, settings: &[u8]) -> std::io::Result<()> {
        if fs::read(&self.settings).is_ok_and(|now| now == settings) {
            return Ok(());
        }
        let part = self.settings.with_extension("part.json");
        let mut f = File::create(&part)?;
        f.write_all(settings)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&part, &self.settings)
    }

    fn start(&self) -> Command {
        let mut c = Command::new(&self.paths.program);
        c.args(std::env::args_os().skip(1));
        c
    }

    fn starts(&self) -> Result<bool> {
        no_boxes();
        let name = format!("Local\\ArmchairCopy-{:016x}", u64::from_be_bytes(shackpatch::secure::random_bytes()));
        // SAFETY: the text lives through the call, and the handle is ours alone.
        let event = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &HSTRING::from(&name))?.0) };
        let all = Together::new()?;
        let Ok(mut child) = self.start().env(UP, &name).env_remove(CAME_BACK).creation_flags(CREATE_SUSPENDED.0).spawn() else { return Ok(false) };
        if all.begin(&child).is_err() {
            let _ = child.kill();
            return Ok(false);
        }
        let both = [HANDLE(event.as_raw_handle()), HANDLE(child.as_raw_handle())];
        // SAFETY: both handles are open until after the wait.
        let first = unsafe { WaitForMultipleObjects(&both, false, self.patience.as_millis() as u32) };
        let up = first == WAIT_OBJECT_0;
        if !up {
            all.end();
            let _ = child.wait();
        }
        Ok(up)
    }
}

/// A program with everything that it starts, so that all of it can be ended at once.
struct Together(OwnedHandle);

impl Together {
    fn new() -> Result<Together> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // The guard of the radio may leave, see start_outliving.
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        // SAFETY: the handle is ours alone, and the structure goes with its own size.
        unsafe {
            let job = CreateJobObjectW(None, None)?;
            let job = Together(OwnedHandle::from_raw_handle(job.0));
            SetInformationJobObject(job.handle(), JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32)?;
            Ok(job)
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    /// Takes a program that was made but does not run yet, so that nothing it starts can be missed, and lets it run.
    fn begin(&self, child: &Child) -> Result<()> {
        // SAFETY: all handles are open or closed here, and Windows is told how large the structure is.
        unsafe {
            AssignProcessToJobObject(self.handle(), HANDLE(child.as_raw_handle()))?;
            let list = OwnedHandle::from_raw_handle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?.0);
            let list = HANDLE(list.as_raw_handle());
            let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..THREADENTRY32::default() };
            Thread32First(list, &mut t)?;
            while t.th32OwnerProcessID != child.id() {
                Thread32Next(list, &mut t)?;
            }
            let thread = OwnedHandle::from_raw_handle(OpenThread(THREAD_SUSPEND_RESUME, false, t.th32ThreadID)?.0);
            ensure!(ResumeThread(HANDLE(thread.as_raw_handle())) != u32::MAX, windows::core::Error::from_thread());
        }
        Ok(())
    }

    /// Ends all of them, and waits until they are gone.
    fn end(&self) {
        // SAFETY: the handle is open, and Windows is told how large the structure is.
        unsafe {
            let _ = TerminateJobObject(self.handle(), 1);
            for _ in 0..100 {
                let mut n = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
                let size = size_of_val(&n) as u32;
                let asked = QueryInformationJobObject(Some(self.handle()), JobObjectBasicAccountingInformation, (&raw mut n).cast(), size, None);
                if asked.is_err() || n.ActiveProcesses == 0 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Tells Windows the version in its list of installed programs, after an update of a program that the installer put here.
pub fn tell_windows() {
    if let Some(folder) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        let _ = tell_list(LIST, folder);
    }
}

/// The installer makes this one. tools/installer.iss has the same number.
const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E1B4A53-7C2D-4F0E-9B5A-3D8C1F27A640}_is1";

fn tell_list(key: &str, folder: &Path) -> Result<()> {
    use windows::Win32::System::Registry::*;
    use windows::core::w;
    let mut found = HKEY::default();
    // SAFETY: the texts live through the calls, Windows is told how large they are, and the key is closed at the end.
    unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, KEY_READ | KEY_WRITE, &mut found).ok()?;
        let read = |name| {
            let (mut text, mut size) = ([0u16; 1024], 2048);
            RegGetValueW(found, None, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
            Some(String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1)]))
        };
        let same = read(w!("InstallLocation")).is_some_and(|f| f.trim_end_matches('\\').eq_ignore_ascii_case(folder.to_string_lossy().trim_end_matches('\\')));
        let own = Version::own().to_string();
        if same && read(w!("DisplayVersion")).as_deref() != Some(own.as_str()) {
            let bytes: Vec<u8> = own.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let _ = RegSetValueExW(found, w!("DisplayVersion"), None, REG_SZ, Some(&bytes));
        }
        let _ = RegCloseKey(found);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::{Mode, Wide};

    /// The installer and the program have to know the same names. The installer itself cannot be tried here.
    #[test]
    fn the_installer_knows_the_same_names() {
        let script = include_str!("../../tools/installer.iss");
        let id = LIST.rsplit('\\').next().unwrap().strip_suffix("_is1").unwrap();
        assert!(script.lines().any(|l| l == format!("AppId={{{id}")));
        let start = include_str!("../start.rs");
        let open = "ArmchairCopyIsOpen";
        assert!(script.lines().any(|l| l == format!("AppMutex={open}")) && start.contains(&format!("w!(\"{open}\")")));
        for name in ["armchaircopy.exe", "armchaircopy.new.exe", "armchaircopy.old.exe", "armchaircopy.failed.exe", crate::radio::fetched::FOLDER, crate::country::FILE, crate::worked::LOTW_FILE] {
            assert!(script.contains(name), "{name}");
        }
        for mode in [Mode::Ft8, Mode::Ft4, Mode::Jt65(Wide::A), Mode::Jt9(Wide::A), Mode::Jt4(Wide::A), Mode::Wspr] {
            let file = crate::engine::Fetch::Sample(mode).url().rsplit('/').next().unwrap();
            assert!(script.contains(&format!("DeleteFile(Folder + '\\{file}');")), "{file}");
        }
    }

    fn folder(name: &str) -> (PathBuf, Paths) {
        let dir = std::env::temp_dir().join(format!("armchaircopy-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = Paths::of(dir.join("armchaircopy.exe"));
        assert!(p.old.ends_with("armchaircopy.old.exe") && p.new.ends_with("armchaircopy.new.exe"));
        (dir, p)
    }

    #[test]
    fn a_running_program_is_swapped_and_swapped_back() {
        let (dir, p) = folder("swap");
        // Any program that waits will do. This one is part of Windows, and shows nothing.
        let waits = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32\\findstr.exe");
        fs::copy(&waits, &p.program).unwrap();
        let mut child = Command::new(&p.program).arg("x").creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let before = fs::read(&p.program).unwrap();
        // One that is left from last time is no problem.
        fs::write(&p.old, "older").unwrap();
        fs::write(&p.new, "new").unwrap();
        let sum = Sha256::digest("new").into();
        let held = hold(&p.new, &sum).unwrap().unwrap();
        p.swap(&held).unwrap();
        // Still closed to others, in its new place.
        assert!(fs::write(&p.program, "x").is_err() && fs::rename(&p.old, &p.program).is_err());
        drop(held);
        assert_eq!((fs::read(&p.program).unwrap(), fs::read(&p.old).unwrap()), (b"new".to_vec(), before.clone()));
        assert!(!p.new.exists() && child.try_wait().unwrap().is_none());
        p.swap_back().unwrap();
        assert!(fs::read(&p.program).unwrap() == before && !p.old.exists());
        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_checked_file_cannot_be_changed_or_replaced() {
        let (dir, p) = folder("held");
        fs::write(&p.new, "new").unwrap();
        let sum = Sha256::digest("new").into();
        assert!(hold(&p.new, &[0; 32]).unwrap().is_none());
        let held = hold(&p.new, &sum).unwrap().unwrap();
        fs::write(dir.join("other"), "other").unwrap();
        assert!(fs::write(&p.new, "other").is_err());
        assert!(fs::rename(dir.join("other"), &p.new).is_err() && fs::remove_file(&p.new).is_err());
        drop(held);
        fs::rename(&p.new, &p.program).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_a_new_program_nothing_changes() {
        let (dir, p) = folder("nothing");
        fs::write(&p.program, "running").unwrap();
        fs::write(&p.new, "new").unwrap();
        // Opened in a way that does not allow another name.
        let other = File::open(&p.new).unwrap();
        assert_eq!(p.swap(&other), Err(Why::Locked));
        assert!(fs::read(&p.program).unwrap() == b"running" && !p.old.exists());
        assert!(!says(&p.program, Version::own()), "that is no program");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Somebody runs the new one, such as a box that waits for a click, or another copy of the program.
    #[test]
    fn the_old_one_comes_back_while_the_new_one_runs() {
        let (dir, p) = folder("in-use");
        let waits = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32\\findstr.exe");
        fs::copy(&waits, &p.program).unwrap();
        fs::write(&p.old, "old").unwrap();
        let mut child = Command::new(&p.program).arg("x").creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        p.swap_back().unwrap();
        assert!(fs::read(&p.program).unwrap() == b"old" && !p.old.exists() && p.failed.exists());
        assert!(child.try_wait().unwrap().is_none(), "it goes on");
        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    /// Windows gives a file at most 1024 names. A disk without second names says no in the same way.
    #[test]
    fn a_disk_that_cannot_give_a_second_name() {
        let (dir, p) = folder("names");
        fs::write(&p.program, "running").unwrap();
        for i in 1..1024 {
            fs::hard_link(&p.program, dir.join(i.to_string())).unwrap();
        }
        assert_eq!(p.keep_old(), Err(Why::NoSecondName));
        assert!(!p.old.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_are_put_back_only_when_they_changed() {
        let (dir, p) = folder("settings");
        let settings = dir.join("armchaircopy.json");
        fs::write(&settings, "old").unwrap();
        let h = HandOver { paths: p, settings: settings.clone(), to: Version::own(), held: None, patience: Duration::ZERO };
        let written = || fs::metadata(&settings).unwrap().modified().unwrap();
        let before = written();
        std::thread::sleep(Duration::from_millis(50));
        h.put_back(b"old").unwrap();
        assert_eq!(written(), before);
        // No room for them next to it: then those of now stay whole.
        fs::create_dir(settings.with_extension("part.json")).unwrap();
        assert!(h.put_back(b"older").is_err() && fs::read(&settings).unwrap() == b"old");
        fs::remove_dir(settings.with_extension("part.json")).unwrap();
        h.put_back(b"older").unwrap();
        assert_eq!(fs::read(&settings).unwrap(), b"older");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn once_a_day_and_only_a_higher_version() {
        let t = 1_800_000_000_000;
        let due = |last| Looking { last, ..Looking::default() }.is_due(t);
        assert!(due(0) && due(t - DAY_MS) && !due(t) && !due(t - DAY_MS + 1));
        assert!(due(t + 10), "the clock was wrong when it was written down");
        assert!(!Looking { on: false, ..Looking::default() }.is_due(t));
        let newer = |v: &str| Looking { newest: Some(v.into()), ..Looking::default() }.newer().is_some();
        assert!(newer("999.0.0") && !newer(env!("CARGO_PKG_VERSION")) && !newer("0.0.1") && !newer("junk"));
    }

    /// In a corner of the registry of its own, and gone again after it.
    #[test]
    fn windows_hears_the_version_only_of_an_installed_program() {
        use windows::Win32::System::Registry::*;
        use windows::core::w;
        let key = format!(r"Software\ArmchairCopyTest-{}", std::process::id());
        let text = |s: &str| -> Vec<u8> { s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
        let version = |k: HKEY| {
            let (mut b, mut size) = ([0u16; 40], 80);
            // SAFETY: Windows is told how large the text may be.
            unsafe { RegGetValueW(k, None, w!("DisplayVersion"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut size)) }.ok().unwrap();
            String::from_utf16_lossy(&b[..size as usize / 2 - 1])
        };
        assert!(tell_list(&key, Path::new(r"C:\Armchair Copy")).is_err());
        let mut k = HKEY::default();
        // SAFETY: the texts live through the calls, and the key is closed and deleted here.
        unsafe {
            RegCreateKeyW(HKEY_CURRENT_USER, &HSTRING::from(&key), &mut k).ok().unwrap();
            RegSetValueExW(k, w!("InstallLocation"), None, REG_SZ, Some(&text(r"C:\Armchair Copy\"))).ok().unwrap();
            RegSetValueExW(k, w!("DisplayVersion"), None, REG_SZ, Some(&text("0.0.1"))).ok().unwrap();
            tell_list(&key, Path::new(r"C:\Elsewhere")).unwrap();
            assert_eq!(version(k), "0.0.1");
            tell_list(&key, Path::new(r"c:\armchair copy")).unwrap();
            assert_eq!(version(k), env!("CARGO_PKG_VERSION"));
            let _ = RegCloseKey(k);
            RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(&key)).ok().unwrap();
        }
    }
}
