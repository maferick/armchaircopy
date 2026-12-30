//! A short sound when somebody calls, and where it may be heard.
//!
//! With an interface that switches the radio by sound, everything that lands on it goes on the air. So this sound
//! never goes to a device that is known to belong to a radio, and the program does not choose one by itself that
//! may belong to one. Then it stays silent, and the settings say why.

use std::f64::consts::TAU;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use super::device::Side;
use super::play::{self, Playback};
use crate::sending::{Output, SEND_RATE};
use crate::time::now;

/// What the settings say about it. Off until the user turns it on: the program cannot always know which device ends up at
/// a radio, so a sound that could reach the air is for the operator to choose.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bell {
    pub on: bool,
    /// The playback device. Empty: the usual one of Windows, or another one that is not of the radio.
    pub device: String,
    /// Also for a station that is in the log on this band.
    pub known: bool,
}

/// The playback devices of this PC, and what is known about the radio.
#[derive(Clone, Debug, Default)]
pub struct Around {
    pub outputs: Vec<String>,
    /// The one that Windows uses for everything.
    pub usual: Option<String>,
    /// These carry sound to a radio: the one of these settings, of the other sets, and of the other copies of the program.
    pub radios: Vec<String>,
    /// Where the sound of the radio comes in. The box with that one may also go out to the radio.
    pub ear: String,
}

/// Why nothing is heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Silent {
    /// The user chose this one, and it carries sound to the radio.
    Radio(String),
    /// Every device is that of the radio, or may be it.
    OnlyRadio,
    Gone(String),
    NoDevice,
}

/// Parts of the names of interfaces for radios, and of cables between programs. Without spaces, in small letters.
const LIKE_A_RADIO: [&str; 16] = [
    "usbaudiocodec", "usbaudiodevice", "usbpnp", "signalink", "microham", "digirig", "rigblaster", "flexradio", "dax", "icom", "yaesu", "kenwood", "scu-17", "cable",
    "voicemeeter", "virtual",
];

/// The name without the number that this program gives to the second device of the same name. Which one is the second can
/// change when a cable goes in or out.
fn plain(name: &str) -> &str {
    name.rsplit_once(" #").filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(n, _)| n)
}

/// The box that a device is in: "USB Audio CODEC" of "Speakers (USB Audio CODEC)".
fn in_box(name: &str) -> &str {
    let name = plain(name);
    name.split_once('(').and_then(|(_, rest)| rest.strip_suffix(')')).unwrap_or(name)
}

impl Around {
    pub fn is_radio(&self, name: &str) -> bool {
        self.radios.iter().any(|r| plain(r) == plain(name))
    }

    /// Nobody said so, but it looks like one.
    fn may_be_radio(&self, name: &str) -> bool {
        let small: String = in_box(name).to_lowercase().split_whitespace().collect();
        let same = |other: &str| !other.is_empty() && in_box(other) == in_box(name);
        self.is_radio(name) || same(&self.ear) || self.radios.iter().any(|r| same(r)) || LIKE_A_RADIO.iter().any(|l| small.contains(l))
    }

    /// The device for the sound. This is the only place that decides it.
    pub fn device_for(&self, bell: &Bell) -> Result<&str, Silent> {
        if !bell.device.is_empty() {
            let there = self.outputs.iter().find(|o| **o == bell.device);
            return match there {
                _ if self.is_radio(&bell.device) => Err(Silent::Radio(bell.device.clone())),
                Some(d) => Ok(d),
                None => Err(Silent::Gone(bell.device.clone())),
            };
        }
        let usual = self.usual.iter().filter(|u| self.outputs.contains(u));
        let found = usual.chain(&self.outputs).find(|o| !self.may_be_radio(o));
        found.map(|d| d.as_str()).ok_or(if self.outputs.is_empty() { Silent::NoDevice } else { Silent::OnlyRadio })
    }
}

/// Two soft notes, a fifth apart, that die away like a small bell.
pub fn chime() -> Vec<f32> {
    let rate = SEND_RATE as f64;
    let length = 0.95;
    let note = |t: f64, hz: f64| {
        if t < 0.0 {
            return 0.0;
        }
        let begin = (t / 0.012).min(1.0);
        let wave = (TAU * hz * t).sin() + 0.2 * (TAU * 2.0 * hz * t).sin() * (-9.0 * t).exp();
        begin * begin * (3.0 - 2.0 * begin) * (-5.0 * t).exp() * wave
    };
    let end = |t: f64| ((length - t) / 0.08).clamp(0.0, 1.0);
    (0..(length * rate) as usize).map(|i| i as f64 / rate).map(|t| (0.22 * end(t) * (note(t, 523.25) + note(t - 0.17, 783.99))) as f32).collect()
}

/// What can make this sound. A test has a pretend one, so that nothing is ever heard there.
pub trait Speaker: Send {
    /// The playback devices, and the usual one of Windows. Opens none of them.
    fn outputs(&mut self) -> (Vec<String>, Option<String>);
    fn play(&mut self, device: &str, sound: Vec<f32>) -> Result<()>;
}

/// For a test run and for pictures: there is nothing to hear it with.
pub struct Nothing;

impl Speaker for Nothing {
    fn outputs(&mut self) -> (Vec<String>, Option<String>) {
        (vec![], None)
    }

    fn play(&mut self, _: &str, _: Vec<f32>) -> Result<()> {
        bail!("a test run makes no sound")
    }
}

pub struct ThisPc;

impl Speaker for ThisPc {
    fn outputs(&mut self) -> (Vec<String>, Option<String>) {
        (play::names(), play::usual())
    }

    /// Opens the device only for this moment.
    fn play(&mut self, device: &str, sound: Vec<f32>) -> Result<()> {
        let mut out = Playback::new(device, Side::Both);
        let limit = Instant::now() + Duration::from_secs(2);
        while let Some(why) = out.trouble() {
            if Instant::now() > limit {
                bail!(why);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let lasts = Duration::from_secs_f64(sound.len() as f64 / SEND_RATE as f64);
        out.send(now() + 100, "", sound)?;
        std::thread::sleep(lasts + Duration::from_millis(400));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADIO: &str = "Speakers (Rig 7000)";
    const OWN: &str = "Speakers (Realtek(R) Audio)";
    const SCREEN: &str = "MONITOR (NVIDIA High Definition Audio)";

    fn around(outputs: &[&str], usual: &str, radios: &[&str], ear: &str) -> Around {
        let all = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Around { outputs: all(outputs), usual: Some(usual.into()).filter(|u: &String| !u.is_empty()), radios: all(radios), ear: ear.into() }
    }

    fn chosen(device: &str) -> Bell {
        Bell { device: device.into(), ..Bell::default() }
    }

    #[test]
    fn never_to_the_radio() {
        // The usual one, and another one when Windows made that of the radio the usual one.
        assert_eq!(around(&[RADIO, OWN], OWN, &[RADIO], "").device_for(&chosen("")), Ok(OWN));
        assert_eq!(around(&[RADIO, OWN], RADIO, &[RADIO], "").device_for(&chosen("")), Ok(OWN));
        // Only the one of the radio, chosen by the user or not.
        assert_eq!(around(&[RADIO], RADIO, &[RADIO], "").device_for(&chosen("")), Err(Silent::OnlyRadio));
        assert_eq!(around(&[RADIO, OWN], OWN, &[RADIO], "").device_for(&chosen(RADIO)), Err(Silent::Radio(RADIO.into())));
        // Two of the same: nobody can say for certain which is which.
        let two = format!("{RADIO} #2");
        for (radio, other) in [(RADIO, two.as_str()), (&two, RADIO)] {
            let a = around(&[RADIO, &two], other, &[radio], "");
            assert_eq!(a.device_for(&chosen("")), Err(Silent::OnlyRadio));
            assert_eq!(a.device_for(&chosen(other)), Err(Silent::Radio(other.into())));
        }
        // The radio may be the second one in another set of settings.
        assert_eq!(around(&[SCREEN, RADIO], RADIO, &["", RADIO], "").device_for(&chosen("")), Ok(SCREEN));
    }

    #[test]
    fn not_by_itself_to_what_may_be_a_radio() {
        // The user did not say yet where the sound for the radio goes.
        for name in ["Speakers (USB Audio CODEC )", "Speakers (USB AUDIO  CODEC)", "CABLE Input (VB-Audio Virtual Cable)", "Speakers (2- USB Audio Device)", "DAX Audio TX (FlexRadio)"] {
            assert_eq!(around(&[name], name, &[], "").device_for(&chosen("")), Err(Silent::OnlyRadio), "{name}");
            assert_eq!(around(&[name, OWN], name, &[], "").device_for(&chosen("")), Ok(OWN), "{name}");
            // The user knows better.
            assert_eq!(around(&[name], name, &[], "").device_for(&chosen(name)), Ok(name), "{name}");
        }
        // The radio comes in at the same box.
        let a = around(&["Speakers (Rig 7000)"], RADIO, &[], "Microphone (Rig 7000)");
        assert_eq!(a.device_for(&chosen("")), Err(Silent::OnlyRadio));
        assert_eq!(in_box("Speakers (Realtek(R) Audio) #2"), "Realtek(R) Audio");
    }

    #[test]
    fn nothing_else_when_the_device_is_gone() {
        assert_eq!(around(&[OWN], OWN, &[], "").device_for(&chosen(SCREEN)), Err(Silent::Gone(SCREEN.into())));
        assert_eq!(around(&[], "", &[], "").device_for(&chosen("")), Err(Silent::NoDevice));
        assert!(Nothing.play(OWN, chime()).is_err());
    }

    #[test]
    fn short_and_calm() {
        let c = chime();
        assert_eq!(c.len(), 45_600);
        let most = c.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.15..0.4).contains(&most), "{most}");
        // No click at the start or at the end.
        assert!(c[0] == 0.0 && c.last().unwrap().abs() < 1e-3 && c.windows(2).all(|w| (w[1] - w[0]).abs() < 0.06));
    }
}
