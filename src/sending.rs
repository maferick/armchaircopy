//! Whether anything may go out, and where it goes.
//!
//! The sound of a message goes nowhere, to a file, to the interface of the radio on this PC, or as a line to
//! ShackPatch on the PC with the transmitter, where the user has to arm the transmitter first.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::fox::APART_HZ;
use crate::mode::Mode;
use crate::sound::wav;
use crate::time::Ms;
use crate::tones::{morse, sound_of, steady};

/// Sending goes off by itself when nobody touched the program for this long. The settings can say another time.
pub const ALONE_MS: Ms = 10 * 60_000;
pub const SEND_RATE: u32 = 48_000;
/// How long it takes until the first sample can be heard.
const HANDS_OVER_MS: Ms = 200;

/// The switch for sending. It is off when it is made, and it is made at every start. There is no way to
/// save it, or to make one that is on.
#[derive(Debug)]
pub struct Switch {
    on_since: Option<Ms>,
    /// How long nobody has to touch the program.
    pub alone_ms: Ms,
}

impl Default for Switch {
    fn default() -> Self {
        Switch { on_since: None, alone_ms: ALONE_MS }
    }
}

impl Switch {
    pub fn is_on(&self) -> bool {
        self.on_since.is_some()
    }

    pub fn set(&mut self, on: bool, now: Ms) {
        self.on_since = on.then_some(now);
    }

    /// For the screen of a remote: as the station says that it is.
    pub fn show(&mut self, on: bool, goes_off: Option<Ms>, now: Ms) {
        (self.on_since, self.alone_ms) = (on.then_some(now), goes_off.map_or(Ms::MAX, |t| t - now));
    }

    /// The user did something, so somebody is there.
    pub fn touched(&mut self, now: Ms) {
        if let Some(t) = &mut self.on_since {
            *t = now;
        }
    }

    /// When it goes off by itself. None: it is off, or nothing turns it off.
    pub fn goes_off(&self) -> Option<Ms> {
        self.on_since?.checked_add(self.alone_ms)
    }

    /// True if it went off now because nobody is there. A clock that was set back counts as well: nobody can
    /// say how long ago the last touch was.
    pub fn left_alone(&mut self, now: Ms) -> bool {
        let over = self.on_since.is_some_and(|t| !(0..self.alone_ms).contains(&(now - t)));
        if over {
            self.on_since = None;
        }
        over
    }
}

/// Where the sound of a message goes.
pub trait Output: Send {
    /// A line for the window that says where it goes.
    fn name(&self) -> String;
    /// Whether others can hear it: there may be a transmitter at the end.
    fn on_air(&self) -> bool {
        false
    }
    /// The tone that the sound has to have, for a signal at this place in the waterfall. A radio that moves its
    /// own frequency while it transmits wants another one. `wide` is what the signal takes above it.
    fn tone_for(&mut self, hz: f32, _wide: f32) -> f32 {
        hz
    }
    /// Lets the radio transmit for a moment without sound, to see whether it does.
    fn try_key(&mut self) -> Result<()> {
        bail!("this program does not switch the radio now")
    }
    /// Why nothing can go out now.
    fn trouble(&self) -> Option<String> {
        None
    }
    /// Takes the sound of a message, of which the first sample is due at `begins`.
    fn send(&mut self, begins: Ms, text: &str, sound: Vec<f32>) -> Result<()>;
    /// Stops what is still going out, also halfway a message.
    fn stop(&mut self) {}
}

/// Counts what it gets and throws it away.
#[derive(Default)]
pub struct Pretend {
    pub got: Vec<String>,
}

impl Output for Pretend {
    fn name(&self) -> String {
        "Nothing goes on the air.".into()
    }

    fn send(&mut self, _: Ms, text: &str, _: Vec<f32>) -> Result<()> {
        self.got.push(text.into());
        Ok(())
    }
}

/// Every message becomes a recording, with a name that shows the start of its period.
pub struct Files {
    pub folder: PathBuf,
    pub mode: Mode,
}

impl Output for Files {
    fn name(&self) -> String {
        "Each message becomes a recording in the folder \"sent\". Nothing goes on the air.".into()
    }

    fn send(&mut self, begins: Ms, _: &str, sound: Vec<f32>) -> Result<()> {
        let rate = SEND_RATE as Ms;
        let period = self.mode.period_of(begins);
        let mut whole = vec![0.0; ((begins - period) * rate / 1000) as usize];
        whole.extend(sound);
        whole.resize(whole.len().max((self.mode.period_ms() * rate / 1000) as usize), 0.0);
        wav::write(&self.folder, period, &whole, SEND_RATE).map(drop)
    }
}

/// Something to send.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// A message, in the mode of now.
    Message(Mode, String),
    /// Several messages next to each other, that share the power. Only a Fox does this.
    Several(Mode, Vec<String>),
    /// The call sign in Morse.
    Morse(String),
    /// A steady tone, for so many seconds.
    Tone(f64),
}

/// Sends something if the switch is on. This is the only place in the program where sound goes out. `level`
/// is how loud, from 0 to 1. The first sample is due at `begins`. If that is over, the sound begins in the
/// middle, so that the rest of it is on time.
pub fn send(switch: &Switch, output: &mut dyn Output, now: Ms, begins: Ms, what: &What, hz: f32, level: f32) -> Result<bool> {
    if !switch.is_on() {
        return Ok(false);
    }
    let wide = if let What::Message(mode, _) = what { mode.wide_hz() } else { 0.0 };
    let hz = output.tone_for(hz, wide) as f64;
    let message = |mode: Mode, text: &str, hz: f64| sound_of(mode, text, hz, SEND_RATE).with_context(|| format!("\"{text}\" does not fit in an {} message", mode.name()));
    let (label, mut sound) = match what {
        What::Message(mode, text) => (text.clone(), message(*mode, text, hz)?),
        What::Several(mode, texts) => {
            let mut all = vec![];
            for (i, text) in texts.iter().enumerate() {
                let one = message(*mode, text, hz + i as f64 * APART_HZ as f64)?;
                all.resize(one.len().max(all.len()), 0.0);
                all.iter_mut().zip(one).for_each(|(a, s)| *a += s / texts.len() as f32);
            }
            (texts.join(" + "), all)
        }
        What::Morse(text) => (text.clone(), morse(text, hz, SEND_RATE)),
        What::Tone(seconds) => ("a tone".into(), steady(*seconds, hz, SEND_RATE)),
    };
    sound.iter_mut().for_each(|s| *s *= level.clamp(0.0, 1.0));
    let late = (now + HANDS_OVER_MS - begins).max(0);
    if late > HANDS_OVER_MS {
        sound.drain(..sound.len().min((late * SEND_RATE as Ms / 1000) as usize));
        output.send(begins + late, &label, sound)?;
    } else {
        output.send(begins, &label, sound)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::{Ask, Decoder, Own};
    use crate::sound::ToRate;

    #[test]
    fn off_at_the_start_and_when_nobody_is_there() {
        let mut s = Switch::default();
        let mut out = Pretend::default();
        let mut cq = |s: &Switch, text: &str| {
            let r = send(s, &mut out, 0, 500, &What::Message(Mode::Ft8, text.into()), 1000.0, 0.5);
            r.map(|sent| (sent, out.got.len()))
        };
        assert!(!s.is_on() && cq(&s, "CQ K1ABC FN42").unwrap() == (false, 0));
        s.set(true, 1000);
        assert_eq!(cq(&s, "CQ K1ABC FN42").unwrap(), (true, 1));
        assert!(!s.left_alone(ALONE_MS));
        s.touched(ALONE_MS);
        assert!(!s.left_alone(2 * ALONE_MS - 1) && s.left_alone(2 * ALONE_MS) && !s.is_on());
        s.touched(3 * ALONE_MS);
        assert!(!s.is_on());
        s.set(true, 5000);
        assert!(s.left_alone(0), "the clock went back");
        // A text that FT8 cannot carry does not go out changed.
        s.set(true, 0);
        assert!(cq(&s, "THIS IS MUCH TOO LONG").is_err());
        assert_eq!(out.got, ["CQ K1ABC FN42"]);
    }

    #[test]
    fn five_messages_at_once() {
        #[derive(Default)]
        struct Keep(Vec<f32>);
        impl Output for Keep {
            fn name(&self) -> String {
                "a test".into()
            }
            fn send(&mut self, _: Ms, _: &str, sound: Vec<f32>) -> Result<()> {
                self.0 = sound;
                Ok(())
            }
        }
        let texts = ["K1ABC RR73; W9XYZ <KH1/KH7Z> -08", "G4ABC KH7Z -14", "PA3XYZ KH7Z RR73", "KH7Z.123456", "CQ KH1/KH7Z"];
        let (mut s, mut out) = (Switch::default(), Keep::default());
        s.set(true, 0);
        let what = What::Several(Mode::Ft8, texts.map(String::from).into());
        assert!(send(&s, &mut out, 0, 500, &what, 400.0, 1.0).unwrap());
        let peak = out.0.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.5..=1.0).contains(&peak), "never more than one message alone: {peak}");
        let mut sound = vec![0.0; 24_000];
        sound.extend(out.0);
        let mut sound = ToRate::new(SEND_RATE).convert(sound);
        sound.resize(Mode::Ft8.samples(), 0.0);
        let found = Own::patient().decode(&sound, &Ask { them: Some("KH1/KH7Z".into()), special: true, ..Ask::default() });
        let mut got: Vec<_> = found.iter().map(|d| (d.hz.round() as i32, d.text.as_str())).collect();
        got.sort();
        println!("{got:?}");
        assert_eq!(got.iter().map(|g| g.1).collect::<Vec<_>>(), texts);
        assert!(got.iter().enumerate().all(|(i, g)| (g.0 - 400 - 60 * i as i32).abs() < 3));
    }

    #[test]
    fn a_sent_file_can_be_decoded() {
        for (mode, name, at) in [(Mode::Ft8, "261228_140530.wav", 30_000), (Mode::Ft4, "261228_140537.wav", 37_500)] {
            let folder = std::env::temp_dir().join(format!("armchaircopy-sent-{}", std::process::id()));
            let mut s = Switch::default();
            s.set(true, 0);
            let begins = crate::time::parse("20261228", "1405").unwrap() + at + mode.starts_ms();
            let what = What::Message(mode, "K1ABC PA0BWL R-12".into());
            assert!(send(&s, &mut Files { folder: folder.clone(), mode }, begins, begins, &what, 1234.0, 0.5).unwrap());
            let (sound, rate) = wav::read(&folder.join(name)).unwrap();
            std::fs::remove_dir_all(&folder).unwrap();
            assert_eq!((rate, sound.len()), (SEND_RATE, mode.period_ms() as usize * 48));
            let mut sound = ToRate::new(rate).convert(sound);
            sound.resize(mode.samples(), 0.0);
            let found = Own::patient().decode(&sound, &Ask { mode, ..Ask::default() });
            println!("{found:?}");
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].text, "K1ABC PA0BWL R-12");
            let late = (mode.starts_ms() as f64 / 1000.0 - 0.5 + if mode == Mode::Ft4 { mode.symbol_s() } else { 0.0 }) as f32;
            assert!((found[0].dt - late).abs() < 0.03 && (found[0].hz - 1234.0).abs() < 1.5);
        }
    }
}
