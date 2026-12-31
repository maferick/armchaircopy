//! Everything the program remembers, kept in `armchaircopy.json` next to it.
//!
//! Whether sending is on is not among it, on purpose.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::contest::{Paper, is_field_day, is_state};
use crate::fox::{FoxRules, MOST_AT_ONCE};
use crate::contact::Rules;
use crate::decoder::Depth;
use crate::mode::Mode;
use crate::places::{self, Place, Region, band_of};
use crate::radio::RadioSettings;
use crate::remote::RemoteSettings;
use crate::pages::Site;
use crate::sound::bell::Bell;
use crate::sound::device::Side;
use crate::packing72::is_power;
use crate::sound::shackpatch::{LineId, Saved, new_id};
use crate::time::{Ms, now};
use crate::update::Looking;
use crate::worked::{self, Counting, Mark};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    #[default]
    Windows,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Dutch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// The user has not chosen yet.
    #[default]
    None,
    ShackPatch,
    Device,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SendTo {
    #[default]
    Pretend,
    Files,
    /// To the interface on this PC.
    Device,
    /// As a line to the PC with the transmitter.
    ShackPatch,
}

/// What the main screen lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum List {
    /// Only the stations that can be answered.
    Callers,
    #[default]
    All,
    /// What is near the place that the user listens to, and everything of the contact.
    Here,
    /// Whom this station worked and whom it tried.
    Contacts,
}

/// Which periods are kept as recordings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    #[default]
    Nothing,
    /// Only periods in which something was decoded.
    Decoded,
    All,
}

/// The text file with every message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Texts {
    #[default]
    Off,
    One,
    Yearly,
    Monthly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    #[default]
    Sea,
    Fire,
    Grey,
    Green,
}

/// The line under the waterfall that shows the strength of every frequency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    #[default]
    Off,
    /// Now.
    Now,
    /// The average of what is in the picture.
    Average,
}

/// How the waterfall looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fall {
    pub colors: Colors,
    /// -1 to 1.
    pub brightness: f32,
    pub contrast: f32,
    /// Takes away the shape that the filter of the radio gives to the noise.
    pub flatten: bool,
    pub from_hz: f32,
    pub to_hz: f32,
    /// Seconds from top to bottom.
    pub seconds: u32,
    pub curve: Curve,
    /// A line and the time at the start of each period.
    pub times: bool,
}

impl Fall {
    /// As it is shown in this mode: enough of a slow one to see a whole period, and of WSPR only its own part.
    pub fn for_mode(&self, mode: Mode) -> Fall {
        let mut f = self.clone();
        if mode.is_slow() {
            f.seconds = f.seconds.max(2 * (mode.period_ms() / 1000) as u32);
        }
        if mode == Mode::Wspr {
            (f.from_hz, f.to_hz) = (1350.0, 1650.0);
        }
        f
    }
}

impl Default for Fall {
    fn default() -> Self {
        Fall { colors: Colors::Sea, brightness: 0.0, contrast: 0.0, flatten: false, from_hz: 0.0, to_hz: 3000.0, seconds: 30, curve: Curve::Off, times: true }
    }
}

/// Telling other programs what happens, in the way of WSJT-X.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Telling {
    pub on: bool,
    /// Where they listen. An address of a group, such as 224.0.0.1, reaches several programs.
    pub host: String,
    pub port: u16,
    /// How many networks a message to a group may cross.
    pub hops: u32,
    /// The networks of this PC that a message to a group goes to, by their names. Empty: Windows chooses.
    pub networks: Vec<String>,
    /// Whether they may ask for something, such as answering a station.
    pub accept: bool,
    /// Whether the window blinks when they do.
    pub blink: bool,
    /// Whether it comes to the front, too.
    pub front: bool,
    /// The name that they see.
    pub name: String,
    /// Every contact in the log also goes here, as one ADIF line.
    pub log_on: bool,
    pub log_host: String,
    pub log_port: u16,
}

impl Default for Telling {
    fn default() -> Self {
        Telling {
            on: true,
            host: "127.0.0.1".into(),
            port: 2237,
            hops: 1,
            networks: vec![],
            accept: false,
            blink: true,
            front: false,
            name: "Armchair Copy".into(),
            log_on: false,
            log_host: "127.0.0.1".into(),
            log_port: 2333,
        }
    }
}

/// What the program knows about one band of this station.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Band {
    pub antenna: String,
    /// For a transverter: this much is added for the radio. In Hz.
    pub offset: i64,
    /// How loud messages are on this band, and how loud the tone for tuning is.
    pub level: Option<f32>,
    pub tune_level: Option<f32>,
}

/// What goes in the log besides the contact itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Logging {
    /// Shows a form first. Otherwise a contact goes in by itself.
    pub ask: bool,
    pub power: String,
    pub comment: String,
    pub propagation: String,
    pub reports_in_comment: bool,
    /// Writes RTTY instead of the name of the mode, for programs that do not know it.
    pub as_rtty: bool,
}

/// The settings with a name that are not in use now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aside {
    pub name: String,
    pub settings: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub call: String,
    /// Four or six characters, or empty.
    pub locator: String,
    /// Where a program on the network says that this station is now. Not kept.
    #[serde(skip)]
    pub visiting: String,
    /// Who is at the radio, if that is somebody else.
    pub operator: String,
    pub region: Region,

    pub source: SourceKind,
    pub device: String,
    pub side: Side,
    pub listen_at_start: bool,
    pub mode: Mode,
    pub band: String,
    /// What the dial of the radio says, in Hz.
    pub dial: u64,
    pub depth: Depth,
    /// Looks a second time in every period, for what is weaker still. An experiment.
    pub deeper: bool,
    pub keep: Keep,
    /// Folder for the recordings. Empty: next to the program.
    pub recordings: String,
    pub texts: Texts,

    pub send_to: SendTo,
    /// For ShackPatch: the PC with the transmitter, by its id.
    pub send_pc: Option<String>,
    /// For the interface on this PC: its playback device.
    pub play_device: String,
    pub play_side: Side,
    /// How loud, from 0 to 1.
    pub send_level: f32,
    pub tune_level: f32,
    /// Another level on every band.
    pub levels_by_band: bool,
    pub bands: BTreeMap<String, Band>,
    /// Lowest tone of what this station sends.
    pub send_hz: f32,
    /// Stays there. Otherwise it goes to the place of a station that is answered.
    pub hold: bool,
    /// The place in the waterfall that the user listens to.
    pub listen_hz: f32,
    pub rules: Rules,
    pub beacon: Beacon,
    /// In the slow modes: look only so many Hz around the place that the user listens to. 0: everywhere.
    pub look_near_hz: u32,
    /// A contest counts from here.
    pub contest_since: Ms,
    /// The next contact of the contest gets a number that is this much higher than the count of this program.
    pub numbers_more: i64,
    pub paper: Paper,
    pub fox: FoxRules,
    /// What the station got to prove that it is the real one, in a form that only this PC can read.
    pub proof_key: String,
    /// A Hound asks this address whether the expedition is the real one.
    pub proof_ask: bool,
    pub proof_url: String,
    /// A Hound also wants to see what the others say.
    pub hear_hounds: bool,
    /// Sending goes off when nobody touched the program for so many minutes. 0: never.
    pub alone_min: u32,
    pub off_after_bye: bool,
    /// A question first when the CQ is for others, such as "CQ DX".
    pub ask_directed: bool,
    /// Where the page of a station is that the user wants to see.
    pub site: Site,
    /// A click on a station also switches sending on.
    pub click_sends: bool,
    pub macros: Vec<String>,
    pub morse_after_bye: bool,
    /// The call sign in Morse every so many minutes. 0: never.
    pub morse_every_min: u32,
    /// F1 to F6 choose a message, as in contest programs.
    pub keys_send: bool,

    pub logging: Logging,
    pub marks: Vec<Mark>,
    pub counting: Counting,
    pub lotw_days: u32,

    pub telling: Telling,
    /// Tells PSK Reporter which stations are heard here.
    pub spots: bool,
    pub spots_by_tcp: bool,

    pub places: Vec<Place>,
    /// How much the dial of the radio is off: parts per million, and Hz.
    pub off_ppm: f32,
    pub off_hz: f32,
    pub radio: RadioSettings,
    /// At the start, the radio goes to the last frequency. Otherwise the program follows the radio.
    pub radio_goes_back: bool,

    /// The sound when somebody calls.
    pub bell: Bell,
    pub ask_time_server: bool,
    /// Whether there is a newer version of the program.
    pub updates: Looking,
    /// Steering this PC from another one, or another one from here.
    pub remote: RemoteSettings,
    pub look: Look,
    /// How large everything on the screen is. 1 is normal.
    pub size: f32,
    /// How large the text of the messages is.
    pub text_size: f32,
    pub miles: bool,
    /// PA instead of Netherlands.
    pub short_countries: bool,
    pub show_country: bool,
    pub period_lines: bool,
    pub newest_on_top: bool,
    /// The list that the program opens with.
    pub first_list: List,
    /// The waterfall goes on while this station sends. Otherwise it stands still.
    pub fall_goes_on: bool,
    /// The tick for the deep decode is on the main screen too.
    pub show_deep: bool,
    /// Marks the station of now, and its locator, in every message.
    pub mark_call: bool,
    pub mark_grid: bool,
    pub language: Language,
    pub fall: Fall,
    /// How high the waterfall is, in points of the normal size. 0: as high as is usual.
    pub fall_high: f32,

    /// This program's id in a ShackPatch station.
    pub id: String,
    pub station: Option<Saved>,
    pub line: Option<LineId>,

    /// The name of these settings, and the others.
    pub name: String,
    pub others: Vec<Aside>,
}

/// What the station does in WSPR.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Beacon {
    /// In how many of the periods it sends, out of a hundred.
    pub percent: u32,
    /// The power that others see, in dBm.
    pub dbm: u32,
    /// Every second time with the locator of six characters.
    pub exact: bool,
    /// Tells WSPRnet which stations are heard here.
    pub report: bool,
    /// Another band in every period: these, one after the other. The radio has to be linked.
    pub hop: bool,
    pub bands: Vec<String>,
    /// Sending goes off when nobody touched the program for so many minutes. 0: never.
    pub alone_min: u32,
}

impl Default for Beacon {
    fn default() -> Self {
        Beacon { percent: 20, dbm: 37, exact: false, report: false, hop: false, bands: vec![], alone_min: 60 }
    }
}

impl Beacon {
    /// The band for this period. Everybody who hops can have the same one, because it goes by the clock.
    pub fn band_at(&self, period: Ms) -> Option<&str> {
        let bands: Vec<&String> = self.bands.iter().filter(|_| self.hop).collect();
        let n = period.div_euclid(Mode::Wspr.period_ms()).rem_euclid(bands.len().max(1) as Ms);
        bands.get(n as usize).map(|b| b.as_str())
    }
}

/// Where expeditions leave their codes, and where WSJT-X asks for them too.
pub const PROOF_URL: &str = "https://www.9dx.cc";
/// So many characters fit in a text of the settings, and so many texts and frequencies in their lists.
pub const LONGEST_TEXT: usize = 200;
pub const MOST_MACROS: usize = 50;
pub const MOST_PLACES: usize = 500;
pub const LOWEST_SEND_HZ: f32 = 200.0;
pub const HIGHEST_SEND_HZ: f32 = 2900.0;
/// WSPR has only this part of the band, and a signal is 6 Hz wide.
pub const LOWEST_BEACON_HZ: f32 = 1405.0;
pub const HIGHEST_BEACON_HZ: f32 = 1589.0;
/// These belong to this PC and not to one set of settings.
const COMMON: [&str; 10] = ["updates", "remote", "id", "station", "line", "look", "size", "language", "bell", "others"];

impl Default for Config {
    fn default() -> Self {
        Config {
            // Empty, so that nobody sends or reports under the call sign of somebody else.
            call: String::new(),
            locator: String::new(),
            visiting: String::new(),
            operator: String::new(),
            region: Region::One,
            source: SourceKind::None,
            device: String::new(),
            side: Side::Both,
            listen_at_start: true,
            mode: Mode::Ft8,
            band: "20m".into(),
            dial: 0,
            depth: Depth::Deep,
            deeper: false,
            keep: Keep::Nothing,
            recordings: String::new(),
            texts: Texts::Off,
            send_to: SendTo::Pretend,
            send_pc: None,
            play_device: String::new(),
            play_side: Side::Both,
            send_level: 0.5,
            tune_level: 0.5,
            levels_by_band: false,
            bands: BTreeMap::new(),
            send_hz: 1500.0,
            hold: true,
            listen_hz: 1500.0,
            rules: Rules::default(),
            beacon: Beacon::default(),
            look_near_hz: 0,
            contest_since: 0,
            numbers_more: 0,
            paper: Paper::default(),
            fox: FoxRules::default(),
            proof_key: String::new(),
            proof_ask: false,
            proof_url: PROOF_URL.into(),
            hear_hounds: false,
            alone_min: 10,
            off_after_bye: false,
            ask_directed: true,
            site: Site::default(),
            click_sends: false,
            macros: vec!["TNX 73 GL".into()],
            morse_after_bye: false,
            morse_every_min: 0,
            keys_send: false,
            logging: Logging::default(),
            marks: worked::usual(),
            counting: Counting::default(),
            lotw_days: 365,
            telling: Telling::default(),
            spots: false,
            spots_by_tcp: false,
            places: places::usual(),
            off_ppm: 0.0,
            off_hz: 0.0,
            radio: RadioSettings::default(),
            radio_goes_back: false,
            bell: Bell::default(),
            ask_time_server: true,
            updates: Looking::default(),
            remote: RemoteSettings::default(),
            look: Look::Windows,
            size: 1.0,
            text_size: 15.0,
            miles: false,
            short_countries: false,
            show_country: true,
            period_lines: true,
            newest_on_top: false,
            first_list: List::All,
            fall_goes_on: false,
            show_deep: true,
            mark_call: true,
            mark_grid: true,
            language: Language::English,
            fall: Fall::default(),
            fall_high: 0.0,
            id: new_id(),
            station: None,
            line: None,
            name: "Standard".into(),
            others: vec![],
        }
    }
}

/// The folder that the program is in. The log and the recordings go there too.
pub fn folder() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot find the program's own folder")?;
    Ok(exe.parent().context("the program has no folder")?.into())
}

impl Config {
    fn fresh() -> Config {
        let mut c = Config::default();
        c.repair();
        c
    }

    /// The settings, and a note for the user if they could not be read. Damaged settings are put aside.
    pub fn load(path: &Path) -> (Config, Option<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::fresh(), None),
            Err(e) => return (Config::fresh(), Some(format!("The settings cannot be read: {e}."))),
        };
        match serde_json::from_str::<Config>(&text) {
            Ok(mut c) => {
                c.repair();
                (c, None)
            }
            Err(_) => {
                let aside = path.with_extension("damaged.json");
                let _ = std::fs::rename(path, &aside);
                (Config::fresh(), Some("The settings were damaged. The program starts with new ones.".into()))
            }
        }
    }

    /// Whatever was in the file, the program can work with it.
    pub fn repair(&mut self) {
        let fix = |v: &mut f32, from: f32, to: f32, usual: f32| *v = if v.is_finite() { v.clamp(from, to) } else { usual };
        fix(&mut self.send_hz, LOWEST_SEND_HZ, HIGHEST_SEND_HZ, 1500.0);
        fix(&mut self.listen_hz, LOWEST_SEND_HZ, HIGHEST_SEND_HZ, 1500.0);
        fix(&mut self.send_level, 0.0, 1.0, 0.5);
        fix(&mut self.tune_level, 0.0, 1.0, 0.5);
        fix(&mut self.size, 0.8, 2.0, 1.0);
        fix(&mut self.text_size, 11.0, 28.0, 15.0);
        fix(&mut self.off_ppm, -100.0, 100.0, 0.0);
        fix(&mut self.off_hz, -1000.0, 1000.0, 0.0);
        fix(&mut self.fall_high, 0.0, 4000.0, 0.0);
        fix(&mut self.fall.brightness, -1.0, 1.0, 0.0);
        fix(&mut self.fall.contrast, -1.0, 1.0, 0.0);
        fix(&mut self.fall.from_hz, 0.0, 2500.0, 0.0);
        fix(&mut self.fall.to_hz, self.fall.from_hz + 500.0, 5000.0, 3000.0);
        self.fall.seconds = self.fall.seconds.clamp(15, 240);
        self.rules.tries = self.rules.tries.clamp(1, 60);
        self.remote.silence_s = self.remote.silence_s.clamp(crate::remote::SILENCE_S.0, crate::remote::SILENCE_S.1);
        self.beacon.percent = self.beacon.percent.min(100);
        self.look_near_hz = self.look_near_hz.min(1000);
        if !is_power(self.beacon.dbm) {
            self.beacon.dbm = 37;
        }
        self.rules.cq_tries = self.rules.cq_tries.clamp(1, 240);
        if !is_field_day(&self.rules.field_day) {
            self.rules.field_day = Rules::default().field_day;
        }
        if !is_state(&self.rules.state) {
            self.rules.state = "DX".into();
        }
        self.fox.at_once = self.fox.at_once.clamp(1, MOST_AT_ONCE);
        self.fox.show = self.fox.show.clamp(5, 200);
        self.fox.prove_every = self.fox.prove_every.clamp(1, 20);
        if self.id.is_empty() {
            self.id = new_id();
        }
        // Older settings do not know every mode.
        let missing: Vec<&str> = Mode::ALL.iter().map(|m| m.family()).filter(|f| !self.places.iter().any(|p| p.mode.family() == *f)).collect();
        self.places.extend(places::usual().into_iter().filter(|p| missing.contains(&p.mode.family())));
        places::sort(&mut self.places);
        // A newer version may know more to mark.
        worked::fill_up(&mut self.marks);
        match band_of(self.dial) {
            Some(b) => self.band = b.into(),
            None => self.dial = places::on_band(&self.places, self.mode, self.region, &self.band, now()).unwrap_or(14_074_000),
        }
    }

    /// The playback devices that carry sound to a radio, in these settings and in the sets that are not in use. One that
    /// was chosen before counts too: its cable may still be there.
    pub fn radios(&self) -> Vec<String> {
        let others = self.others.iter().filter_map(|o| o.settings.get("play_device")?.as_str());
        let mut all: Vec<String> = others.chain([self.play_device.as_str()]).filter(|d| !d.is_empty()).map(String::from).collect();
        all.sort();
        all.dedup();
        all
    }

    /// The locator of this moment.
    pub fn here(&self) -> &str {
        if self.visiting.is_empty() { &self.locator } else { &self.visiting }
    }

    /// Another frequency, and with it perhaps another band.
    pub fn set_dial(&mut self, hz: u64) {
        self.dial = hz;
        if let Some(b) = band_of(hz) {
            self.band = b.into();
        }
    }

    /// Another mode, at its own place on the same band.
    pub fn set_mode(&mut self, mode: Mode) {
        if let Some(hz) = places::on_band(&self.places, mode, self.region, &self.band, now()).filter(|_| self.mode != mode) {
            self.dial = hz;
        }
        self.mode = mode;
        if mode == Mode::Wspr {
            // Everybody in the same 200 Hz, so not all in the middle of it.
            let some = (now() / 1000 * 733 + self.call.bytes().map(Ms::from).sum::<Ms>() * 37).rem_euclid(180) as f32;
            self.send_hz = if (LOWEST_BEACON_HZ..=HIGHEST_BEACON_HZ).contains(&self.send_hz) && self.send_hz != 1500.0 { self.send_hz } else { LOWEST_BEACON_HZ + some };
        }
    }

    /// Where something of ours can go in the waterfall.
    pub fn send_range(&self) -> std::ops::RangeInclusive<f32> {
        // A wide signal has to end before the filter of the radio does.
        let highest = (3000.0 - self.mode.wide_hz()).clamp(LOWEST_SEND_HZ, HIGHEST_SEND_HZ);
        if self.mode == Mode::Wspr { LOWEST_BEACON_HZ..=HIGHEST_BEACON_HZ } else { LOWEST_SEND_HZ..=highest }
    }

    /// The nearest place to this one where something of ours can go.
    pub fn in_range(&self, hz: f32) -> f32 {
        hz.clamp(*self.send_range().start(), *self.send_range().end())
    }

    /// How loud a message is on the band of now.
    pub fn level(&self) -> f32 {
        self.bands.get(&self.band).filter(|_| self.levels_by_band).and_then(|b| b.level).unwrap_or(self.send_level)
    }

    pub fn tuning_level(&self) -> f32 {
        self.bands.get(&self.band).filter(|_| self.levels_by_band).and_then(|b| b.tune_level).unwrap_or(self.tune_level)
    }

    pub fn set_level(&mut self, level: f32) {
        self.send_level = level;
        if self.levels_by_band {
            self.bands.entry(self.band.clone()).or_default().level = Some(level);
        }
    }

    pub fn set_tuning_level(&mut self, level: f32) {
        self.tune_level = level;
        if self.levels_by_band {
            self.bands.entry(self.band.clone()).or_default().tune_level = Some(level);
        }
    }

    /// What the radio has to be set to for this frequency, with its transverter and its error.
    pub fn for_radio(&self, hz: u64) -> u64 {
        let offset = band_of(hz).and_then(|b| self.bands.get(b)).map_or(0, |b| b.offset);
        let there = (hz as i64 + offset) as f64;
        (there * (1.0 + self.off_ppm as f64 * 1e-6) + self.off_hz as f64).round().max(0.0) as u64
    }

    /// The other way around: what a frequency of the radio really is.
    pub fn from_radio(&self, hz: u64) -> u64 {
        let there = ((hz as f64 - self.off_hz as f64) / (1.0 + self.off_ppm as f64 * 1e-6)).round() as i64;
        let offset = self.bands.get(&self.band).map_or(0, |b| b.offset);
        // Behind the transverter of this band, or else as it is.
        let behind = u64::try_from(there - offset).ok().filter(|hz| offset != 0 && band_of(*hz) == Some(&self.band));
        behind.unwrap_or(there.max(0) as u64)
    }

    /// Takes over what somebody changed from `old` to `new`, and leaves the rest as it is now.
    pub fn take_over(&mut self, old: &Config, new: &Config) {
        let value = |c: &Config| serde_json::to_value(c).unwrap_or_default();
        let (old, new, mut now) = (value(old), value(new), value(self));
        for (k, v) in new.as_object().into_iter().flatten().filter(|(k, v)| old.get(k) != Some(v)) {
            now[k] = v.clone();
        }
        if let Ok(c) = serde_json::from_value::<Config>(now) {
            *self = Config { visiting: self.visiting.clone(), ..c };
        }
    }

    fn packed(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            COMMON.iter().for_each(|k| drop(o.remove(*k)));
        }
        v
    }

    fn unpacked(&self, mut settings: serde_json::Value, name: &str) -> Option<Config> {
        let common = serde_json::to_value(self).ok()?;
        for k in COMMON {
            settings[k] = common[k].clone();
        }
        let mut c: Config = serde_json::from_value(settings).ok()?;
        c.name = name.into();
        c.repair();
        Some(c)
    }

    /// Whether this name can still be given.
    pub fn is_free(&self, name: &str) -> bool {
        !name.trim().is_empty() && self.name != name.trim() && !self.others.iter().any(|o| o.name == name.trim())
    }

    /// Puts these settings aside and takes the others with that name. False if there are none.
    pub fn switch_to(&mut self, name: &str) -> bool {
        let Some(i) = self.others.iter().position(|o| o.name == name) else { return false };
        let Some(mut new) = self.unpacked(self.others[i].settings.clone(), name) else { return false };
        new.others[i] = Aside { name: self.name.clone(), settings: self.packed() };
        new.others.sort_by(|a, b| a.name.cmp(&b.name));
        *self = new;
        true
    }

    /// Keeps a copy of these settings under another name.
    pub fn copy_as(&mut self, name: &str) {
        if self.is_free(name) {
            self.others.push(Aside { name: name.trim().into(), settings: self.packed() });
            self.others.sort_by(|a, b| a.name.cmp(&b.name));
        }
    }

    /// Everything as it was at the first start, except what belongs to this PC.
    pub fn reset(&mut self) {
        let fresh = Config { call: self.call.clone(), locator: self.locator.clone(), ..Config::default() };
        if let Some(c) = self.unpacked(fresh.packed(), &self.name) {
            *self = c;
        }
    }

    /// Written next to it first, so that a power cut leaves the old settings or the new ones.
    pub fn save(&self, path: &Path) -> Result<()> {
        let part = path.with_extension("part.json");
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::File::create(&part)?;
            f.write_all(&serde_json::to_vec_pretty(self)?)?;
            f.sync_all()?;
            std::fs::rename(&part, path)
        };
        write().with_context(|| format!("cannot save the settings in {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_read_back() {
        let path = std::env::temp_dir().join(format!("armchaircopy-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (mut c, note) = Config::load(&path);
        assert!(note.is_none() && c.call.is_empty() && c.source == SourceKind::None);
        (c.locator, c.source) = ("AA00xx".into(), SourceKind::Device);
        c.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Nothing in it may say that sending is on.
        assert!(!text.contains("sending") && !text.contains("switch") && !text.contains("transmit"));
        let (again, _) = Config::load(&path);
        assert_eq!((again.locator, again.source, again.id), (c.locator, c.source, c.id));
        // Old settings without newer fields, and damaged ones.
        std::fs::write(&path, "{\"call\":\"K1ABC\",\"send_hz\":99999}").unwrap();
        let (old, note) = Config::load(&path);
        assert!(old.call == "K1ABC" && old.send_hz == HIGHEST_SEND_HZ && note.is_none() && !old.id.is_empty());
        // From version 0.2.0, and with something that this version does not know.
        std::fs::write(&path, "{\"call\":\"K1ABC\",\"deeper\":true,\"way\":\"light\"}").unwrap();
        let (old, note) = Config::load(&path);
        assert!(old.call == "K1ABC" && old.deeper && old.first_list == List::All && note.is_none());
        std::fs::write(&path, "{\"call\":\"K1ABC\",\"first_list\":\"callers\"}").unwrap();
        assert_eq!(Config::load(&path).0.first_list, List::Callers);
        std::fs::write(&path, "{\"call\":").unwrap();
        assert!(Config::load(&path).1.is_some() && !path.exists());
        std::fs::remove_file(path.with_extension("damaged.json")).unwrap();
    }

    /// The program cannot always know which device ends up at a radio.
    #[test]
    fn no_sound_for_a_caller_before_the_user_turns_it_on() {
        let path = std::env::temp_dir().join(format!("armchaircopy-bell-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let on = |path: &Path| Config::load(path).0.bell.on;
        assert!(!on(&path), "the first start");
        for old in ["{}", "{\"call\":\"K1ABC\",\"locator\":\"FN42\"}", "{\"call\":\"K1ABC\",\"bell\":{\"device\":\"Speakers\"}}"] {
            std::fs::write(&path, old).unwrap();
            assert!(!on(&path), "{old}");
        }
        // Who turned it on keeps it.
        std::fs::write(&path, "{\"bell\":{\"on\":true}}").unwrap();
        assert!(on(&path));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn several_sets_of_settings() {
        let mut c = Config { call: "PA0BWL".into(), locator: "AA00".into(), look: Look::Dark, ..Config::default() };
        c.repair();
        c.copy_as("Portable");
        c.copy_as("Portable");
        assert!(c.others.len() == 1 && !c.is_free("Portable") && !c.is_free("Standard") && !c.is_free(" "));
        c.band = "40m".into();
        c.look = Look::Light;
        let id = c.id.clone();
        assert!(c.switch_to("Portable") && !c.switch_to("Portable"));
        // The look and the place in ShackPatch belong to the PC.
        assert_eq!((c.name.as_str(), c.band.as_str(), c.look, &c.id), ("Portable", "20m", Look::Light, &id));
        c.call = "PA0BWL/P".into();
        c.reset();
        assert_eq!((c.name.as_str(), c.call.as_str(), c.others.len()), ("Portable", "PA0BWL/P", 1));
        assert!(c.switch_to("Standard"));
        assert_eq!((c.band.as_str(), c.call.as_str()), ("20m", "PA0BWL"));
        assert_eq!(c.others[0].name, "Portable");
    }

    #[test]
    fn settings_of_an_older_version_get_what_is_new() {
        use crate::worked::Kind;
        let mut old = serde_json::to_value(Config { call: "PA0BWL".into(), ..Config::default() }).unwrap();
        old["rules"].as_object_mut().unwrap().retain(|k, _| k != "keep_calling" && k != "cq_goes_on");
        old["rules"]["tries"] = 9.into();
        old["marks"].as_array_mut().unwrap().retain(|m| m["kind"] != "in_log");
        old["marks"][0]["color"] = serde_json::json!([1, 2, 3]);
        let mut c: Config = serde_json::from_value(old).unwrap();
        c.repair();
        assert_eq!((c.rules.keep_calling, c.rules.cq_goes_on, c.rules.tries), (true, true, 9));
        let at = |k| c.marks.iter().position(|m| m.kind == k).unwrap();
        assert!(at(Kind::InLog) + 1 == at(Kind::Cq) && at(Kind::InLog) > at(Kind::CallBand) && c.marks[at(Kind::InLog)].on);
        assert_eq!(c.marks[0].color, [1, 2, 3]);
    }

    #[test]
    fn a_radio_with_a_transverter_and_an_error() {
        let mut c = Config { off_ppm: 1.0, off_hz: 5.0, ..Config::default() };
        assert_eq!((c.for_radio(14_074_000), c.from_radio(14_074_019)), (14_074_019, 14_074_000));
        c.bands.insert("2m".into(), Band { offset: -116_000_000, ..Band::default() });
        (c.off_ppm, c.off_hz, c.band) = (0.0, 0.0, "2m".into());
        assert_eq!((c.for_radio(144_174_000), c.from_radio(28_174_000)), (28_174_000, 144_174_000));
        c.band = "10m".into();
        assert_eq!(c.from_radio(28_074_000), 28_074_000);
    }

    #[test]
    fn only_what_was_changed_is_taken_over() {
        let old = Config::default();
        let new = Config { miles: true, ..old.clone() };
        // Meanwhile somebody turned the knob of the radio.
        let mut now = Config { dial: 7_074_000, band: "40m".into(), ..old.clone() };
        now.take_over(&old, &new);
        assert!(now.miles && now.dial == 7_074_000 && now.band == "40m");
    }

    #[test]
    fn another_mode_has_its_own_place() {
        let mut c = Config::default();
        c.repair();
        assert_eq!(c.dial, 14_074_000);
        c.set_mode(Mode::Ft4);
        assert_eq!(c.dial, 14_080_000);
        c.set_dial(7_047_500);
        assert_eq!(c.band, "40m");
        c.levels_by_band = true;
        c.set_level(0.2);
        c.set_dial(14_080_000);
        assert_eq!(c.level(), 0.2);
        c.set_level(0.8);
        c.set_dial(7_047_500);
        assert_eq!(c.level(), 0.2);
    }
}
