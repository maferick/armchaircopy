//! The log of contacts, in the ADIF format that other logging programs read (adif.org).
//!
//! The file only grows: each contact is added at the end, and nothing that is in it is ever changed.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::contact::Contact;
use crate::message::{base, report, same_station};
use crate::mode::Mode;
use crate::time::{Ms, clock, date, parse};

/// One line of the log.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub call: String,
    pub grid: Option<String>,
    pub sent: String,
    pub received: String,
    pub band: String,
    pub mode: String,
    /// Where this station sent: the dial of the radio and the tone together. In Hz, 0 if nobody knows.
    pub hz: u64,
    pub began: Ms,
    pub ended: Ms,
    pub name: String,
    pub power: String,
    pub comment: String,
    /// The way that the signal went, in the letters of ADIF.
    pub propagation: String,
    /// Who was at the radio, if that is not the station itself.
    pub operator: String,
    /// What went back and forth in a contest.
    pub exchange_sent: String,
    pub exchange_received: String,
    /// The name of the contest for others.
    pub contest: String,
    /// Which contest it was for this program, or Fox.
    pub activity: String,
}

/// The ways that ADIF knows for a signal to travel.
pub const PROPAGATION: [(&str, &str); 19] = [
    ("AS", "Aircraft scatter"),
    ("AUE", "Aurora-E"),
    ("AUR", "Aurora"),
    ("BS", "Back scatter"),
    ("ECH", "EchoLink"),
    ("EME", "Earth-Moon-Earth"),
    ("ES", "Sporadic E"),
    ("F2", "F2 reflection"),
    ("FAI", "Field aligned irregularities"),
    ("GWAVE", "Ground wave"),
    ("INTERNET", "Internet"),
    ("ION", "Ionoscatter"),
    ("LOS", "Line of sight"),
    ("MS", "Meteor scatter"),
    ("RPT", "Repeater"),
    ("RS", "Rain scatter"),
    ("SAT", "Satellite"),
    ("TEP", "Trans-equatorial"),
    ("TR", "Tropospheric ducting"),
];

pub struct Log {
    path: Option<PathBuf>,
    /// How long the file was when this program last read or wrote it.
    length: u64,
    pub entries: Vec<Entry>,
    worked: HashSet<(String, String)>,
}

fn field(name: &str, value: &str) -> String {
    // ADIF counts characters and only knows ASCII in these fields.
    let value: String = value.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
    if value.is_empty() { String::new() } else { format!("<{name}:{}>{value} ", value.len()) }
}

fn day_and_time(at: Ms) -> (String, String) {
    let ((y, mo, d), (h, m, s)) = (date(at), clock(at));
    (format!("{y:04}{mo:02}{d:02}"), format!("{h:02}{m:02}{s:02}"))
}

impl Entry {
    pub fn of(c: &Contact, band: &str, mode: Mode, hz: u64) -> Entry {
        Entry {
            call: c.call.clone(),
            grid: c.grid.clone(),
            sent: if c.exchange.is_some() { String::new() } else { report(c.sent) },
            received: c.received.map(report).unwrap_or_default(),
            band: band.into(),
            mode: mode.name().into(),
            hz,
            began: c.began,
            ended: c.ended,
            exchange_sent: c.exchange.as_ref().map(|(sent, _)| sent.clone()).unwrap_or_default(),
            exchange_received: c.exchange.as_ref().map(|(_, got)| got.clone()).unwrap_or_default(),
            ..Entry::default()
        }
    }

    /// One line in the format of ADIF.
    pub fn adif(&self, me: &str, my_grid: &str) -> String {
        let ((day, on), (day_off, off)) = (day_and_time(self.began), day_and_time(self.ended));
        let mhz = if self.hz > 0 { format!("{:.6}", self.hz as f64 / 1e6) } else { String::new() };
        // For ADIF, FT4 is a kind of MFSK, and JT65B is a kind of JT65.
        let (mode, submode) = match Mode::from_name(&self.mode) {
            Some(Mode::Ft4) => ("MFSK", "FT4"),
            Some(m) if m.family() != self.mode => (m.family(), self.mode.as_str()),
            _ => (self.mode.as_str(), ""),
        };
        let fields = [
            ("CALL", self.call.as_str()),
            ("GRIDSQUARE", self.grid.as_deref().unwrap_or("")),
            ("MODE", mode),
            ("SUBMODE", submode),
            ("RST_SENT", &self.sent),
            ("RST_RCVD", &self.received),
            ("QSO_DATE", &day),
            ("TIME_ON", &on),
            ("QSO_DATE_OFF", &day_off),
            ("TIME_OFF", &off),
            ("BAND", &self.band),
            ("FREQ", &mhz),
            ("STATION_CALLSIGN", me),
            ("MY_GRIDSQUARE", my_grid),
            ("NAME", &self.name),
            ("TX_PWR", &self.power),
            ("COMMENT", &self.comment),
            ("PROP_MODE", &self.propagation),
            ("OPERATOR", &self.operator),
            ("STX_STRING", &self.exchange_sent),
            ("SRX_STRING", &self.exchange_received),
            ("CONTEST_ID", &self.contest),
            // ADIF leaves room for what only one program knows.
            ("APP_ARMCHAIRCOPY_ACTIVITY", &self.activity),
        ];
        fields.iter().map(|(n, v)| field(n, v)).collect::<String>() + "<EOR>\n"
    }
}

/// The contacts in an ADIF text. Fields that this program does not know are skipped.
pub fn read(text: &str) -> Vec<Entry> {
    records(text).into_iter().map(|(e, _)| e).collect()
}

/// Each contact with its own piece of the text.
fn records(text: &str) -> Vec<(Entry, &str)> {
    let mut out = vec![];
    let mut fields: Vec<(String, String)> = vec![];
    let mut rest = text;
    let mut from = 0;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|e| start + e) else { break };
        let tag = rest[start + 1..end].to_uppercase();
        rest = &rest[end + 1..];
        match tag.as_str() {
            "EOH" => {
                fields.clear();
                from = text.len() - rest.len();
            }
            "EOR" => {
                let piece = text[from..text.len() - rest.len()].trim();
                from = text.len() - rest.len();
                let get = |n: &str| fields.iter().find(|(f, _)| f == n).map_or("", |(_, v)| v.as_str());
                let at = |day: &str, time: &str| parse(get(day), get(time));
                if let (call, Some(began)) = (get("CALL"), at("QSO_DATE", "TIME_ON"))
                    && !call.is_empty()
                {
                    let e = Entry {
                        call: call.to_uppercase(),
                        grid: Some(get("GRIDSQUARE")).filter(|g| !g.is_empty()).map(Into::into),
                        sent: get("RST_SENT").into(),
                        received: get("RST_RCVD").into(),
                        band: get("BAND").to_lowercase(),
                        mode: if get("SUBMODE").is_empty() { get("MODE") } else { get("SUBMODE") }.to_uppercase(),
                        hz: get("FREQ").parse::<f64>().map_or(0, |mhz| (mhz * 1e6).round() as u64),
                        began,
                        ended: at("QSO_DATE_OFF", "TIME_OFF").unwrap_or(began),
                        name: get("NAME").into(),
                        power: get("TX_PWR").into(),
                        comment: get("COMMENT").into(),
                        propagation: get("PROP_MODE").into(),
                        operator: get("OPERATOR").into(),
                        exchange_sent: get("STX_STRING").into(),
                        exchange_received: get("SRX_STRING").into(),
                        contest: get("CONTEST_ID").into(),
                        activity: get("APP_ARMCHAIRCOPY_ACTIVITY").into(),
                    };
                    out.push((e, piece));
                }
                fields.clear();
            }
            _ => {
                let mut parts = tag.split(':');
                let (Some(name), Some(n)) = (parts.next(), parts.next().and_then(|n| n.trim().parse::<usize>().ok())) else { continue };
                let Some(value) = rest.get(..n) else { continue };
                fields.push((name.into(), value.trim().into()));
                rest = &rest[n..];
            }
        }
    }
    out
}

pub const HEAD: &str = "Contacts of an FT8 station\n<ADIF_VER:5>3.1.4 <PROGRAMID:13>Armchair Copy <EOH>\n";

impl Log {
    /// Opens the log. A file that is not there yet is made with the first contact.
    pub fn open(path: &Path) -> Result<Log> {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).with_context(|| format!("cannot read the log {}", path.display())),
        };
        let length = std::fs::metadata(path).map_or(0, |m| m.len());
        let mut log = Log { path: Some(path.into()), length, ..Log::in_memory(read(&text)) };
        log.entries.sort_by_key(|e| e.began);
        Ok(log)
    }

    pub fn in_memory(entries: Vec<Entry>) -> Log {
        let worked = entries.iter().map(|e| (base(&e.call).to_string(), e.band.clone())).collect();
        Log { path: None, length: 0, entries, worked }
    }

    /// On the screen of a remote: these are the contacts of the station.
    pub fn show(&mut self, entries: Vec<Entry>) {
        *self = Log::in_memory(entries);
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Another one after every change: how many contacts, and how long the file is.
    pub fn size(&self) -> (usize, u64) {
        (self.entries.len(), self.length)
    }

    /// When the last contact with this station began, and all the bands, if there was one before this time.
    pub fn before(&self, call: &str, until: Ms) -> Option<(Ms, Vec<String>)> {
        let mut last = None;
        let mut bands: Vec<String> = vec![];
        for e in self.entries.iter().filter(|e| e.began < until && same_station(&e.call, call)) {
            last = last.max(Some(e.began));
            if !e.band.is_empty() && !bands.contains(&e.band) {
                bands.push(e.band.clone());
            }
        }
        Some((last?, bands))
    }

    /// Whether there was a contact with this station on this band.
    pub fn has(&self, call: &str, band: &str) -> bool {
        self.worked.contains(&(base(call).to_string(), band.to_string()))
    }

    /// The locator that this station gave in the last contact.
    pub fn grid_of(&self, call: &str) -> Option<&str> {
        self.entries.iter().rev().filter(|e| base(&e.call) == base(call)).find_map(|e| e.grid.as_deref())
    }

    /// Whether somebody else wrote in the file, such as a second copy of this program.
    pub fn changed_outside(&self) -> bool {
        self.path.as_ref().is_some_and(|p| std::fs::metadata(p).map_or(0, |m| m.len()) != self.length)
    }

    /// Reads the file again, after another program changed it.
    pub fn again(&mut self) -> Result<()> {
        if let Some(p) = self.path.clone() {
            *self = Log::open(&p)?;
        }
        Ok(())
    }

    /// Begins a new log. The old one stays in the folder, with the time in its name.
    pub fn put_aside(&mut self, now: Ms) -> Result<PathBuf> {
        let path = self.path.clone().context("there is no log file")?;
        let (day, time) = day_and_time(now);
        let to = path.with_file_name(format!("armchaircopy-log-until-{day}-{time}.adi"));
        std::fs::rename(&path, &to).with_context(|| format!("cannot move {}", path.display()))?;
        *self = Log { path: Some(path), ..Log::in_memory(vec![]) };
        Ok(to)
    }

    /// The contact stays in the list even if it could not be written, so that the window still shows it.
    pub fn add(&mut self, e: Entry, me: &str, my_grid: &str) -> Result<()> {
        let line = e.adif(me, my_grid);
        self.worked.insert((base(&e.call).to_string(), e.band.clone()));
        self.entries.push(e);
        self.write(&line).context("the contact is not saved")
    }

    /// Takes over the contacts of another log that are not in this one yet, just as they are written there.
    /// Gives how many.
    pub fn take_over(&mut self, text: &str) -> Result<usize> {
        let mut lines = String::new();
        let mut new = vec![];
        for (e, piece) in records(text) {
            let same = |x: &&Entry| x.call == e.call && x.band == e.band && x.mode == e.mode && (x.began - e.began).abs() < 60_000;
            if !self.entries.iter().chain(&new).any(|x| same(&x)) {
                lines += piece;
                lines.push('\n');
                new.push(e);
            }
        }
        if new.is_empty() {
            return Ok(0);
        }
        self.write(&lines)?;
        let n = new.len();
        self.worked.extend(new.iter().map(|e| (base(&e.call).to_string(), e.band.clone())));
        self.entries.extend(new);
        self.entries.sort_by_key(|e| e.began);
        Ok(n)
    }

    fn write(&mut self, line: &str) -> Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let write = || -> std::io::Result<bool> {
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(path)?;
            let new = f.metadata()?.len() == 0;
            f.write_all((if new { HEAD.to_string() } else { String::new() } + line).as_bytes())?;
            f.sync_all()?;
            Ok(new)
        };
        let new = write().with_context(|| format!("cannot write {}", path.display()))?;
        // Only what was written here: anything more came from somebody else, and has to be read.
        self.length += (line.len() + if new { HEAD.len() } else { 0 }) as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Entry {
        let began = parse("20261228", "235930").unwrap();
        let c = Contact { call: "K1ABC".into(), grid: Some("FN42".into()), sent: -12, received: Some(5), hz: 1000.0, began, ended: began + 60_000, exchange: None, number: 1 };
        Entry::of(&c, "20m", Mode::Ft8, 14_075_500)
    }

    #[test]
    fn written_as_adif() {
        assert_eq!(
            entry().adif("PA0BWL", "AA00"),
            "<CALL:5>K1ABC <GRIDSQUARE:4>FN42 <MODE:3>FT8 <RST_SENT:3>-12 <RST_RCVD:3>+05 <QSO_DATE:8>20261228 <TIME_ON:6>235930 \
             <QSO_DATE_OFF:8>20261229 <TIME_OFF:6>000030 <BAND:3>20m <FREQ:9>14.075500 <STATION_CALLSIGN:6>PA0BWL <MY_GRIDSQUARE:4>AA00 <EOR>\n"
        );
    }

    #[test]
    fn grows_and_reads_back() {
        let path = std::env::temp_dir().join(format!("armchaircopy-log-{}.adi", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut log = Log::open(&path).unwrap();
        assert!(log.entries.is_empty() && !path.exists());
        log.add(entry(), "PA0BWL", "AA00").unwrap();
        log.add(Entry { call: "PJ4/G4ABC".into(), grid: None, ..entry() }, "PA0BWL", "AA00").unwrap();
        let again = Log::open(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(again.entries, log.entries);
        assert_eq!(text.matches("<EOH>").count(), 1);
        assert_eq!((again.grid_of("K1ABC/P"), again.grid_of("G4ABC")), (Some("FN42"), None));
        assert!(again.has("K1ABC/P", "20m") && again.has("G4ABC", "20m") && !again.has("K1ABC", "40m"));
    }

    #[test]
    fn everything_that_can_be_filled_in() {
        let e = Entry {
            mode: "FT4".into(),
            name: "Bob".into(),
            power: "50".into(),
            comment: "nice signal".into(),
            propagation: "ES".into(),
            operator: "PA3XYZ".into(),
            exchange_sent: "AA00".into(),
            exchange_received: "FN42".into(),
            ..entry()
        };
        let text = e.adif("PA0BWL", "AA00");
        assert!(text.contains("<MODE:4>MFSK <SUBMODE:3>FT4 ") && text.contains("<PROP_MODE:2>ES "));
        assert_eq!(read(&text), [e]);
    }

    #[test]
    fn two_programs_with_one_log() {
        let path = std::env::temp_dir().join(format!("armchaircopy-two-{}.adi", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (mut a, mut b) = (Log::open(&path).unwrap(), Log::open(&path).unwrap());
        a.add(entry(), "PA0BWL", "AA00").unwrap();
        assert!(!a.changed_outside() && b.changed_outside());
        b.again().unwrap();
        assert!(b.has("K1ABC", "20m") && !b.changed_outside());
        // Also when both write before they look.
        a.add(Entry { call: "W9XYZ".into(), ..entry() }, "PA0BWL", "AA00").unwrap();
        b.add(Entry { call: "G4ABC".into(), ..entry() }, "PA0BWL", "AA00").unwrap();
        assert!(a.changed_outside() && b.changed_outside());
        a.again().unwrap();
        b.again().unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(a.entries.len() == 3 && a.entries == b.entries);
    }

    #[test]
    fn a_new_log_keeps_the_old_one() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-aside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut log = Log::open(&folder.join("log.adi")).unwrap();
        log.add(entry(), "PA0BWL", "AA00").unwrap();
        let old = log.put_aside(entry().ended).unwrap();
        assert!(log.entries.is_empty() && !log.has("K1ABC", "20m"));
        assert_eq!(Log::open(&old).unwrap().entries, [entry()]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn takes_over_another_log() {
        let path = std::env::temp_dir().join(format!("armchaircopy-over-{}.adi", std::process::id()));
        let mut log = Log::open(&path).unwrap();
        log.add(entry(), "PA0BWL", "AA00").unwrap();
        // One contact that is there already, one new one with a field of its own, and that one again.
        let new = "<call:5>W9XYZ <band:3>40m <mode:3>FT8 <qso_date:8>20240229 <time_on:4>0915 <app_x_y:3>abc <eor>";
        let other = format!("{HEAD}{}{new}\n{new}\n", entry().adif("PA0BWL", "AA00"));
        assert_eq!((log.take_over(&other).unwrap(), log.take_over(&other).unwrap()), (1, 0));
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(text.contains(new) && text.matches("<EOH>").count() == 1);
        assert_eq!(read(&text).len(), 2);
        assert!(log.has("W9XYZ", "40m") && log.entries[0].call == "W9XYZ");
    }

    #[test]
    fn reads_what_other_programs_write() {
        let text = "Exported <b>x\n<adif_ver:5>3.0.5\n<eoh>\n<call:5:S>w9xyz <band:3>40M <mode:3>ft8 <qso_date:8>20240229 <time_on:4>0915 \
                    <comment:9>a <b> cde <eor>\n<call:5>NODAY <eor> <call:99>broken";
        let e = read(text);
        assert_eq!(e.len(), 1);
        assert_eq!((e[0].call.as_str(), e[0].band.as_str(), e[0].began), ("W9XYZ", "40m", parse("20240229", "0915").unwrap()));
    }
}
