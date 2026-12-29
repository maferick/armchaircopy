//! Finds Hamlib, starts its rigctld, and talks to it. Written from Hamlib's own manual of rigctld and tried
//! with version 4.7.2.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use super::{Handshake, KeyBy, PRETEND, PROGRAMS, RadioMode, RadioSettings, SoundFrom};

pub const NO_WINDOW: u32 = 0x0800_0000;
const ANSWER: Duration = Duration::from_secs(3);

/// Hamlib as it comes out of its zip file, in the folder of this program.
pub fn find(folder: &Path) -> Option<PathBuf> {
    let exe = |f: PathBuf| Some(f.join("bin").join("rigctld.exe")).filter(|p| p.is_file());
    let mut inside: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).collect();
    // The newest one, if there are several.
    inside.sort();
    inside.into_iter().rev().find_map(|f| {
        f.file_name()?.to_str()?.to_lowercase().starts_with("hamlib").then(|| exe(f.clone()))?.or_else(|| {
            // Windows likes to unpack a folder into a folder of the same name.
            std::fs::read_dir(&f).ok()?.flatten().find_map(|e| exe(e.path()))
        })
    })
}

/// A radio that Hamlib knows.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: u32,
    pub name: String,
}

pub fn models(rigctld: &Path) -> Result<Vec<Model>> {
    let out = Command::new(rigctld).arg("-l").stdin(Stdio::null()).creation_flags(NO_WINDOW).output().context("cannot start Hamlib")?;
    Ok(read_models(&String::from_utf8_lossy(&out.stdout)))
}

fn read_models(text: &str) -> Vec<Model> {
    let mut lines = text.lines();
    let Some((maker, model, version)) = lines.find_map(|l| Some((l.find("Mfg")?, l.find("Model")?, l.find("Version")?))) else {
        return vec![];
    };
    let mut all: Vec<Model> = lines
        .filter_map(|l| {
            let id = l.get(..maker)?.trim().parse().ok()?;
            Some(Model { id, name: format!("{} {}", l.get(maker..model)?.trim(), l.get(model..version)?.trim()) })
        })
        // The others below 1000 are programs and not radios.
        .filter(|m| m.id > 1000 || m.id == PRETEND)
        .collect();
    all.extend(PROGRAMS.map(|(id, name, _)| Model { id, name: name.into() }));
    all.sort_by_key(|m| (m.id == PRETEND, PROGRAMS.iter().any(|p| p.0 == m.id), m.name.to_lowercase()));
    all
}

/// The serial ports that Windows knows. Reads a list, and opens none of them.
pub fn ports() -> Vec<String> {
    use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumValueW, RegOpenKeyExW};
    use windows::core::{PWSTR, w};
    let mut all = vec![];
    // SAFETY: every buffer goes with its own size, and the key is closed after the last use.
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("HARDWARE\\DEVICEMAP\\SERIALCOMM"), None, KEY_READ, &mut key).is_err() {
            return all;
        }
        for i in 0.. {
            let (mut name, mut data) = ([0u16; 256], [0u8; 128]);
            let (mut name_len, mut data_len) = (name.len() as u32, data.len() as u32);
            let found = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut name_len, None, None, Some(data.as_mut_ptr()), Some(&mut data_len));
            if found.is_err() {
                break;
            }
            let wide: Vec<u16> = data[..data_len as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            all.push(String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string());
        }
        let _ = RegCloseKey(key);
    }
    all.sort_by_key(|p| (p.len(), p.clone()));
    all
}

/// Windows wants the long form from COM10 on, and knows it for all.
fn device(port: &str) -> String {
    if port.to_uppercase().starts_with("COM") { format!(r"\\.\{port}") } else { port.into() }
}

fn arguments(s: &RadioSettings, port: u16) -> Vec<String> {
    // Only for programs on this PC: rigctld has no password.
    let mut a: Vec<String> = ["-T", "127.0.0.1", "-t", &port.to_string(), "-m", &s.model.to_string()].map(String::from).into();
    if s.model != PRETEND {
        a.extend(["-r".into(), device(&s.port)]);
    }
    if s.model != PRETEND && !s.is_program() {
        let on = |b: Option<bool>| b.map(|b| if b { "ON" } else { "OFF" }.to_string());
        let handshake = match s.handshake {
            Handshake::Usual => None,
            Handshake::None => Some("None"),
            Handshake::XonXoff => Some("XONXOFF"),
            Handshake::Hardware => Some("Hardware"),
        };
        let more = [
            ("data_bits", s.data_bits.map(|b| b.to_string())),
            ("stop_bits", s.stop_bits.map(|b| b.to_string())),
            ("serial_handshake", handshake.map(String::from)),
            // The wire that switches the radio cannot also be fixed.
            ("dtr_state", on(s.dtr).filter(|_| s.key_by != KeyBy::Dtr || !s.key_port.is_empty())),
            ("rts_state", on(s.rts).filter(|_| s.key_by != KeyBy::Rts || !s.key_port.is_empty())),
        ];
        let more: Vec<String> = more.into_iter().filter_map(|(k, v)| Some(format!("{k}={}", v?))).collect();
        if !more.is_empty() {
            a.extend(["-C".into(), more.join(",")]);
        }
        if let Some(v) = s.speed {
            a.extend(["-s".into(), v.to_string()]);
        }
        let wire = match s.key_by {
            KeyBy::Rts => Some("RTS"),
            KeyBy::Dtr => Some("DTR"),
            KeyBy::Vox | KeyBy::Command => None,
        };
        if let Some(w) = wire {
            a.extend(["-P".into(), w.into(), "-p".into(), device(if s.key_port.is_empty() { &s.port } else { &s.key_port })]);
        }
    }
    a
}

/// A running rigctld, and the line to it.
pub struct Rig {
    child: Child,
    to: TcpStream,
    from: BufReader<TcpStream>,
}

impl Rig {
    pub fn start(rigctld: &Path, s: &RadioSettings) -> Result<Rig> {
        // Windows picks a port that is free, so another program with Hamlib is no trouble.
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port();
        let mut child = Command::new(rigctld)
            .args(arguments(s, port))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .spawn()
            .context("Hamlib does not start")?;
        super::guard::goes_with_us(&child);
        let limit = Instant::now() + Duration::from_secs(10);
        let to = loop {
            match TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(200)) {
                Ok(s) => break s,
                Err(_) if matches!(child.try_wait(), Ok(None)) && Instant::now() < limit => std::thread::sleep(Duration::from_millis(30)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    bail!("the radio cannot be reached");
                }
            }
        };
        to.set_nodelay(true)?;
        to.set_read_timeout(Some(ANSWER))?;
        to.set_write_timeout(Some(ANSWER))?;
        let from = BufReader::new(to.try_clone()?);
        let mut rig = Rig { child, to, from };
        // Or Hamlib repeats what it believes itself, and not what the radio says. One that does not know this goes on.
        rig.says("\\set_cache 0")?;
        Ok(rig)
    }

    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        // Whatever comes over the line, it cannot fill the memory.
        let n = self.from.by_ref().take(500).read_line(&mut line).context("the radio does not answer")?;
        if n == 0 {
            bail!("Hamlib stopped");
        }
        Ok(line.trim().into())
    }

    /// Asks something. None: the answer is no. After an error, the line cannot be trusted any more: an answer may
    /// still come.
    fn says(&mut self, question: &str) -> Result<Option<String>> {
        writeln!(self.to, "{question}").context("Hamlib stopped")?;
        let answer = self.line()?;
        match answer.strip_prefix("RPRT ") {
            Some("0") | None => Ok(Some(answer)),
            // No answer in time, an error on the line, half an answer, or a line that is taken.
            Some("-5" | "-6" | "-7" | "-8" | "-13" | "-14") => bail!("the radio does not answer"),
            Some(_) => Ok(None),
        }
    }

    fn ask(&mut self, question: &str) -> Result<String> {
        self.says(question)?.context("the radio says no")
    }

    pub fn frequency(&mut self) -> Result<u64> {
        let hz: f64 = self.ask("f")?.parse().context("the radio gives a strange frequency")?;
        Ok(hz as u64)
    }

    /// Whether the radio went there. When `sure`, the radio is asked, and told again if it is somewhere else.
    pub fn tune(&mut self, hz: u64, sure: bool) -> Result<bool> {
        let order = format!("F {hz}");
        if !sure {
            return self.ask(&order).map(|_| true);
        }
        for _ in 0..3 {
            if self.says(&order)?.is_none() {
                return Ok(false);
            }
            for _ in 0..3 {
                // Some radios go in steps of 10 or 100 Hz.
                if self.frequency()?.abs_diff(hz) <= 100 {
                    return Ok(true);
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
        Ok(false)
    }

    pub fn transmit(&mut self, on: bool, sound: SoundFrom) -> Result<()> {
        let how = match sound {
            _ if !on => "T 0",
            SoundFrom::Usual => "T 1",
            SoundFrom::Front => "T 2",
            SoundFrom::Rear => "T 3",
        };
        self.ask(how).map(drop)
    }

    pub fn set_mode(&mut self, mode: RadioMode) -> Result<()> {
        match mode {
            RadioMode::Leave => Ok(()),
            // -1: with the filter as it is. With 0, Hamlib chooses another one.
            RadioMode::Usb => self.ask("M USB -1").map(drop),
            RadioMode::Data => self.ask("M PKTUSB -1").map(drop),
        }
    }

    /// Transmits somewhere else than it receives, or not any more.
    pub fn split(&mut self, transmit_at: Option<u64>) -> Result<()> {
        match transmit_at {
            Some(hz) => {
                self.ask("S 1 VFOB")?;
                self.ask(&format!("I {hz}")).map(drop)
            }
            None => self.ask("S 0 VFOA").map(drop),
        }
    }

    /// None: the answer is a refusal. This radio cannot tell, or not now.
    pub fn transmits(&mut self) -> Result<Option<bool>> {
        Ok(self.says("t")?.map(|t| t != "0"))
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_radios() {
        let text = " Rig #  Mfg                    Model                   Version         Status      Macro\n\
                    \x20    1  Hamlib                 Dummy                   20240709.0      Stable      RIG_MODEL_DUMMY\n\
                    \x20    4  FLRig                  FLRig                   20260130.0      Stable      RIG_MODEL_FLRIG\n\
                    \x20 3073  Icom                   IC-7300                 20250517.14     Stable      RIG_MODEL_IC7300\n\
                    \x20 1035  Yaesu                  FT-991                  20241118.18     Stable      RIG_MODEL_FT991\n";
        let all: Vec<_> = read_models(text).into_iter().map(|m| (m.id, m.name)).collect();
        assert_eq!(all, [(3073, "Icom IC-7300".into()), (1035, "Yaesu FT-991".into()), (4, "FLRig".into()), (2, PROGRAMS[0].1.into()), (1, "Hamlib Dummy".into())]);
        assert!(read_models("something else").is_empty());
    }

    #[test]
    fn only_this_pc_can_reach_it() {
        let mut s = RadioSettings { model: 3073, port: "COM12".into(), speed: Some(19200), key_by: KeyBy::Rts, ..Default::default() };
        let a = arguments(&s, 50_000).join(" ");
        assert_eq!(a, r"-T 127.0.0.1 -t 50000 -m 3073 -r \\.\COM12 -s 19200 -P RTS -p \\.\COM12");
        s.key_by = KeyBy::Command;
        assert!(!arguments(&s, 50_000).contains(&"-P".to_string()));
        let mut s = RadioSettings { data_bits: Some(8), stop_bits: Some(2), handshake: Handshake::None, dtr: Some(true), rts: Some(false), ..s };
        (s.key_by, s.key_port) = (KeyBy::Rts, "COM4".into());
        let a = arguments(&s, 50_000).join(" ");
        assert!(a.ends_with(r"-C data_bits=8,stop_bits=2,serial_handshake=None,dtr_state=ON,rts_state=OFF -s 19200 -P RTS -p \\.\COM4"), "{a}");
        s.key_port.clear();
        assert!(!arguments(&s, 50_000).join(" ").contains("rts_state"));
        s = RadioSettings { model: 4, port: "127.0.0.1:12345".into(), ..s };
        assert_eq!(arguments(&s, 50_000)[6..], ["-r", "127.0.0.1:12345"]);
    }

    #[test]
    fn hamlib_is_found_next_to_the_program() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-hamlib-{}", std::process::id()));
        assert_eq!(find(&folder), None);
        let bin = folder.join("hamlib-w64-4.7.2").join("hamlib-w64-4.7.2").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(find(&folder), None);
        std::fs::write(bin.join("rigctld.exe"), "").unwrap();
        assert_eq!(find(&folder), Some(bin.join("rigctld.exe")));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
