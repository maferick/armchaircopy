//! The radio, by way of Hamlib: its frequency, and the switch between receiving and transmitting.
//!
//! Hamlib knows some three hundred radios. Its program rigctld runs as it is, as a program of its own, and is
//! only reachable from this PC. rigctld leaves a radio transmitting when the program that talks to it is gone,
//! so there is a guard in between: this program once more, without a window. See [`guard`].

pub mod guard;
pub mod fetched;
pub mod hamlib;

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::mode::Mode;
use crate::sending::{Output, SEND_RATE};
use crate::time::{Ms, now};

/// Between the start of transmitting and the sound, for a relay to switch over.
pub const BEFORE_MS: u32 = 200;
/// Between the end of the sound and the end of transmitting.
const AFTER_MS: Ms = 100;
/// So much sooner when the radio first has to go to another frequency.
const MOVE_MS: Ms = 300;
/// The tones that a radio lets through best start here. Others are brought between this and 500 Hz more.
const BEST_HZ: f32 = 1500.0;
/// Above this the filter of the radio takes too much away.
const HIGHEST_HZ: f32 = 2900.0;
const STEP_HZ: f32 = 500.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyBy {
    /// The interface hears the sound and does it itself.
    #[default]
    Vox,
    /// A command to the radio, over the same cable as the frequency.
    Command,
    /// A wire of the serial port.
    Rts,
    Dtr,
}

/// What the program sets the radio to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RadioMode {
    #[default]
    Leave,
    Usb,
    /// USB for data, that many radios have as a mode of its own.
    Data,
}

/// Where the radio takes its sound from when a command makes it transmit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundFrom {
    #[default]
    Usual,
    Rear,
    Front,
}

/// How the radio transmits on another frequency than it receives, so that every tone goes through well.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Split {
    #[default]
    None,
    /// With the split of the radio itself.
    Radio,
    /// The program moves the radio for the time of the message.
    Fake,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Handshake {
    #[default]
    Usual,
    None,
    XonXoff,
    Hardware,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RadioSettings {
    /// Hamlib's number for it. 0: none chosen yet.
    pub model: u32,
    pub name: String,
    /// Like COM3.
    pub port: String,
    /// None: what Hamlib thinks is usual for this radio.
    pub speed: Option<u32>,
    pub data_bits: Option<u8>,
    pub stop_bits: Option<u8>,
    pub handshake: Handshake,
    /// Keeps a wire of the port up or down, for an interface that takes its power from it.
    pub dtr: Option<bool>,
    pub rts: Option<bool>,
    pub key_by: KeyBy,
    /// The port with the wire that switches the radio. Empty: the same one.
    pub key_port: String,
    pub mode: RadioMode,
    pub sound: SoundFrom,
    pub split: Split,
    /// How often to ask for the frequency, in seconds. 0: every second.
    pub ask_every: u32,
    /// How long the radio transmits before the sound begins, in ms. None: the usual time.
    pub before_ms: Option<u32>,
    /// Without the extra checks: whether the radio really tuned, and whether it is still there during a message.
    pub plain: bool,
}

/// Hamlib's own pretend radio. It has no port.
pub const PRETEND: u32 = 1;
/// Two programs that can sit between this one and the radio: Hamlib somewhere else, and FLRig.
pub const PROGRAMS: [(u32, &str, &str); 2] = [(2, "Hamlib in another program (rigctld)", "127.0.0.1:4532"), (4, "FLRig", "127.0.0.1:12345")];

impl RadioSettings {
    /// No port is opened before this is true.
    pub fn complete(&self) -> bool {
        let port = self.model == PRETEND || !self.port.is_empty();
        self.model != 0 && port
    }

    /// Reached by an address, and not by a serial port.
    pub fn is_program(&self) -> bool {
        PROGRAMS.iter().any(|(id, ..)| *id == self.model)
    }

    fn keys(&self) -> bool {
        self.key_by != KeyBy::Vox
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RadioView {
    /// In Hz. None: not known, or it is changing.
    pub frequency: Option<u64>,
    pub transmitting: bool,
    /// Why there is no link. None: all is well.
    pub trouble: Option<String>,
    /// The link is good, but the radio does something else than it should.
    pub careful: Option<String>,
}

struct Shared {
    view: RadioView,
    /// Frequencies that were asked for and are not set yet. What the radio says meanwhile is old.
    tuning: u32,
}

pub struct Radio {
    child: Mutex<Child>,
    to: Mutex<Option<ChildStdin>>,
    shared: Arc<Mutex<Shared>>,
    keys: bool,
    split: bool,
    before: Ms,
}

impl Radio {
    /// `exe` is this program, and `rigctld` is Hamlib's.
    pub fn start(settings: &RadioSettings, exe: PathBuf, rigctld: PathBuf, on_change: Arc<dyn Fn() + Send + Sync>) -> Result<Radio> {
        let work = serde_json::to_string(&guard::Work { settings: settings.clone(), rigctld })?;
        let mut child = Command::new(exe)
            .args(["--radio-guard", &work])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(hamlib::NO_WINDOW)
            .spawn()
            .context("cannot start the guard of the radio")?;
        let trouble = Some("Looking for the radio.".to_string());
        let shared = Arc::new(Mutex::new(Shared { view: RadioView { trouble, ..RadioView::default() }, tuning: 0 }));
        let (from, theirs) = (child.stdout.take().context("no way to hear the guard")?, shared.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                theirs.lock().unwrap().on_line(&line);
                on_change();
            }
            theirs.lock().unwrap().view = RadioView { trouble: Some("The link to the radio stopped. Open Settings and choose the radio again.".into()), ..RadioView::default() };
            on_change();
        });
        let to = Mutex::new(child.stdin.take());
        Ok(Radio { child: Mutex::new(child), to, shared, keys: settings.keys(), split: settings.split != Split::None, before: settings.before_ms.unwrap_or(BEFORE_MS).min(500) as Ms })
    }

    pub fn view(&self) -> RadioView {
        self.shared.lock().unwrap().view.clone()
    }

    fn tell(&self, line: String) -> Result<()> {
        let mut to = self.to.lock().unwrap();
        let to = to.as_mut().context("the link to the radio is closed")?;
        writeln!(to, "{line}").and_then(|()| to.flush()).context("the link to the radio stopped")
    }

    pub fn tune(&self, hz: u64) -> Result<()> {
        {
            let mut s = self.shared.lock().unwrap();
            s.tuning += 1;
            s.view.frequency = None;
        }
        self.tell(format!("tune {hz}"))
    }

    /// The guard lets the radio transmit as long as a message in this mode takes, and not much longer.
    pub fn longest(&self, mode: Mode) {
        let _ = self.tell(format!("longest {:.0}", mode.lasts_s() * 1000.0 + 1000.0));
    }

    /// Transmits from one moment to the other, `shift` Hz higher than it receives. The guard ends it, whatever
    /// happens here.
    fn transmit(&self, from: Ms, to: Ms, shift: i64) -> Result<()> {
        self.tell(format!("transmit {} {} {shift}", (from - now()).max(0), (to - now()).max(0)))
    }

    fn receive(&self) {
        let _ = self.tell("receive".into());
    }
}

impl Drop for Radio {
    /// The guard ends when it hears nothing more, after it made the radio receive.
    fn drop(&mut self) {
        self.to.lock().unwrap().take();
        let mut child = self.child.lock().unwrap();
        let limit = Instant::now() + Duration::from_secs(3);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Shared {
    fn on_line(&mut self, line: &str) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "frequency" if self.tuning == 0 => self.view.frequency = rest.parse().ok(),
            "tuned" => self.tuning = self.tuning.saturating_sub(1),
            "transmitting" => self.view.transmitting = true,
            "receiving" => self.view.transmitting = false,
            "good" => self.view.trouble = None,
            "trouble" => (self.view.trouble, self.view.frequency, self.view.careful) = (Some(rest.into()), None, None),
            "careful" => self.view.careful = Some(rest.into()),
            "calm" => self.view.careful = None,
            _ => {}
        }
    }
}

/// Another output, with the radio transmitting around its sound.
pub struct Keyed {
    inner: Box<dyn Output>,
    radio: Arc<Radio>,
    shift: i64,
}

impl Keyed {
    pub fn new(inner: Box<dyn Output>, radio: Arc<Radio>) -> Keyed {
        Keyed { inner, radio, shift: 0 }
    }
}

/// For the middle of a sentence.
fn uncapped(text: &str) -> String {
    let text = text.trim_end_matches('.');
    text[..1].to_lowercase() + &text[1..]
}

/// How far the radio has to move, so that this tone becomes one that it lets through well. A signal that takes
/// `wide` above it has to begin lower, or its end does not fit.
fn shift_for(hz: f32, wide: f32) -> i64 {
    let best = (HIGHEST_HZ - STEP_HZ - wide).clamp(300.0, BEST_HZ);
    (((hz - best) / STEP_HZ).floor() * STEP_HZ) as i64
}

impl Output for Keyed {
    fn name(&self) -> String {
        self.inner.name()
    }

    fn on_air(&self) -> bool {
        self.inner.on_air()
    }

    fn trouble(&self) -> Option<String> {
        let view = self.radio.view();
        let radio = view.trouble.map(|_| "the radio does not answer".into());
        radio.or_else(|| view.careful.map(|t| uncapped(&t))).or_else(|| self.inner.trouble())
    }

    fn tone_for(&mut self, hz: f32, wide: f32) -> f32 {
        self.shift = if self.radio.split { shift_for(hz, wide) } else { 0 };
        hz - self.shift as f32
    }

    fn try_key(&mut self) -> Result<()> {
        if !self.radio.keys {
            bail!("the interface switches this radio by sound, and not this program");
        }
        self.radio.transmit(now(), now() + 1000, 0)
    }

    fn send(&mut self, begins: Ms, text: &str, sound: Vec<f32>) -> Result<()> {
        if self.radio.keys || self.shift != 0 {
            let lasts = sound.len() as Ms * 1000 / SEND_RATE as Ms;
            let before = self.radio.before + if self.shift == 0 { 0 } else { MOVE_MS };
            self.radio.transmit(begins - before, begins + lasts + AFTER_MS, self.shift)?;
        }
        self.inner.send(begins, text, sound)
    }

    fn stop(&mut self) {
        self.inner.stop();
        if self.radio.keys || self.radio.split {
            self.radio.receive();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_frequency_does_not_undo_a_new_one() {
        let mut s = Shared { view: RadioView::default(), tuning: 1 };
        s.on_line("frequency 7074000");
        assert_eq!(s.view.frequency, None);
        s.on_line("tuned");
        s.on_line("frequency 14074000");
        assert_eq!(s.view.frequency, Some(14_074_000));
        s.on_line("trouble It is off.");
        assert_eq!((s.view.trouble.as_deref(), s.view.frequency), (Some("It is off."), None));
    }

    #[test]
    fn every_tone_ends_up_where_the_radio_is_best() {
        for (hz, shift) in [(1500.0, 0), (1999.0, 0), (2000.0, 500), (2899.0, 1000), (1499.0, -500), (200.0, -1500)] {
            assert_eq!(shift_for(hz, 0.0), shift);
            assert_eq!(shift_for(hz, Mode::Ft8.wide_hz()), shift);
            assert!((1500.0..2000.0).contains(&(hz - shift as f32)));
        }
        for mode in Mode::ALL.into_iter().flat_map(Mode::widths) {
            for hz in [200.0f32, 700.0, 1000.0] {
                let begins = hz - shift_for(hz, mode.wide_hz()) as f32;
                assert!(begins >= 300.0 && begins + mode.wide_hz() <= HIGHEST_HZ, "{mode:?} {hz}");
            }
        }
    }

    #[test]
    fn nothing_is_opened_before_the_user_chose() {
        let mut s = RadioSettings::default();
        assert!(!s.complete());
        s.model = 3073;
        assert!(!s.complete(), "a radio without its port");
        s.port = "COM3".into();
        assert!(s.complete());
    }
}
