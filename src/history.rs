//! Every station that this one called or answered, also when nothing came of it, and what went back and forth.
//! It is a file of its own. The log has only the contacts that were made, and nothing here ever goes in it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};

use crate::log::Entry;
use crate::message::same_station;
use crate::time::Ms;

/// So many of the newest are read at the start. The others stay in the file.
const MOST: usize = 5000;
/// The form for the log can change when a contact began. It is the same one if it is not further off than this.
pub const NEAR_MS: Ms = 10 * 60_000;
/// Another copy of the program can be writing. That takes a moment.
const WAITS: Duration = Duration::from_millis(500);

const MAKE: &str = "
    CREATE TABLE IF NOT EXISTS contacts (
        id INTEGER PRIMARY KEY,
        call TEXT NOT NULL,
        grid TEXT,
        band TEXT NOT NULL,
        mode TEXT NOT NULL,
        began INTEGER NOT NULL,
        ended INTEGER NOT NULL,
        sent INTEGER NOT NULL,
        received INTEGER,
        times INTEGER NOT NULL,
        answered INTEGER NOT NULL,
        busy_with TEXT,
        complete INTEGER NOT NULL,
        logged INTEGER NOT NULL,
        messages TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS contacts_began ON contacts (began);
    PRAGMA user_version = 1;";

/// One message between the two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    /// The period.
    pub at: Ms,
    pub ours: bool,
    pub text: String,
}

/// Something that was, or could have been, a contact.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    /// Its place in the file. 0: it is not there.
    pub id: i64,
    pub call: String,
    pub grid: Option<String>,
    pub band: String,
    pub mode: String,
    pub began: Ms,
    pub ended: Ms,
    /// How strong they are here, and we are there.
    pub sent: i32,
    pub received: Option<i32>,
    /// How many messages of ours went out.
    pub times: u32,
    /// They said something to this station.
    pub answered: bool,
    /// They were in contact with this one instead.
    pub busy_with: Option<String>,
    pub complete: bool,
    /// It is in the log, or it was once.
    pub logged: bool,
    pub messages: Vec<Said>,
}

impl Attempt {
    pub fn new(call: &str, band: &str, mode: &str, began: Ms) -> Attempt {
        Attempt {
            id: 0,
            call: call.into(),
            grid: None,
            band: band.into(),
            mode: mode.into(),
            began,
            ended: began,
            sent: 0,
            received: None,
            times: 0,
            answered: false,
            busy_with: None,
            complete: false,
            logged: false,
            messages: vec![],
        }
    }

    /// Whether this became that contact in the log.
    pub fn is(&self, e: &Entry) -> bool {
        self.is_near(e) && (self.complete || self.logged)
    }

    pub fn is_near(&self, e: &Entry) -> bool {
        self.band == e.band && (self.began - e.began).abs() < NEAR_MS && same_station(&self.call, &e.call)
    }

    fn read(r: &Row) -> rusqlite::Result<Attempt> {
        Ok(Attempt {
            id: r.get(0)?,
            call: r.get(1)?,
            grid: r.get(2)?,
            band: r.get(3)?,
            mode: r.get(4)?,
            began: r.get(5)?,
            ended: r.get(6)?,
            sent: r.get(7)?,
            received: r.get(8)?,
            times: r.get(9)?,
            answered: r.get(10)?,
            busy_with: r.get(11)?,
            complete: r.get(12)?,
            logged: r.get(13)?,
            messages: serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default(),
        })
    }
}

/// All of them, the oldest first.
#[derive(Default)]
pub struct History {
    path: Option<PathBuf>,
    /// Open since the first one was read or written.
    file: Option<Connection>,
    /// Goes up when somebody else wrote in the file.
    version: i64,
    pub all: Vec<Attempt>,
    /// Counts the changes, so that a window knows when to look again.
    pub changes: u64,
}

fn version(file: &Connection) -> rusqlite::Result<i64> {
    file.query_row("PRAGMA data_version", [], |r| r.get(0))
}

impl History {
    /// Opens the file. One that is not there yet is made with the first attempt.
    pub fn open(path: &Path) -> Result<History> {
        let mut h = History { path: Some(path.into()), ..History::default() };
        if path.exists() {
            let read = |h: &mut History| -> Result<()> {
                h.connect()?;
                h.read()
            };
            read(&mut h).with_context(|| format!("cannot read {}", path.display()))?;
        }
        Ok(h)
    }

    /// As [`Self::open`]. A damaged file is put aside, and a new one begins. Then the second one says what happened.
    pub fn open_or_begin(path: &Path) -> (History, Option<String>) {
        let why = match History::open(path) {
            Ok(h) => return (h, None),
            Err(e) => e,
        };
        let damaged = why.downcast_ref::<rusqlite::Error>().and_then(|e| e.sqlite_error_code()).is_some_and(|c| {
            matches!(c, rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
        });
        let aside = path.with_extension("damaged.db");
        if damaged && std::fs::rename(path, &aside).is_ok() {
            let h = History { path: Some(path.into()), ..History::default() };
            return (h, Some(format!("The list of contacts was damaged. It is kept as {}, and a new one begins. Your log is not touched.", aside.display())));
        }
        // It works without the file, but nothing is kept.
        (History::default(), Some(format!("{why:#}.")))
    }

    fn connect(&mut self) -> Result<Option<&Connection>> {
        let Some(path) = self.path.as_ref().filter(|_| self.file.is_none()) else { return Ok(self.file.as_ref()) };
        let file = Connection::open(path)?;
        file.busy_timeout(WAITS)?;
        // Only in a new file: this counts as a change for the other copies.
        if file.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == 0 {
            file.execute_batch(MAKE)?;
        }
        self.version = version(&file)?;
        Ok(Some(self.file.insert(file)))
    }

    fn read(&mut self) -> Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        let mut q = file.prepare("SELECT id, call, grid, band, mode, began, ended, sent, received, times, answered, busy_with, complete, logged, messages FROM contacts ORDER BY began DESC, id DESC LIMIT ?1")?;
        let mut all = q.query_map([MOST as i64], Attempt::read)?.collect::<rusqlite::Result<Vec<_>>>()?;
        all.reverse();
        self.all = all;
        self.changes += 1;
        Ok(())
    }

    /// Reads it again if another copy of the program wrote something. Gives whether there was anything.
    pub fn look_again(&mut self) -> bool {
        if self.file.is_none() && self.path.as_ref().is_some_and(|p| p.exists()) {
            return self.connect().is_ok() && self.read().is_ok();
        }
        let Some(now) = self.file.as_ref().and_then(|f| version(f).ok()).filter(|v| *v != self.version) else { return false };
        let ok = self.read().is_ok();
        if ok {
            self.version = now;
        }
        ok
    }

    /// Lets go of the file, for good: the program stops.
    pub fn close(&mut self) {
        (self.path, self.file) = (None, None);
    }

    /// It stays in the list even if it could not be written, so that the window still shows it.
    pub fn add(&mut self, mut a: Attempt) -> Result<()> {
        let written = self.write(&a);
        a.id = *written.as_ref().unwrap_or(&0);
        let i = self.all.partition_point(|b| b.began <= a.began);
        self.all.insert(i, a);
        self.changes += 1;
        written.map(|_| ()).context("the list of contacts is not saved")
    }

    fn write(&mut self, a: &Attempt) -> Result<i64> {
        let messages = serde_json::to_string(&a.messages)?;
        let Some(file) = self.connect()? else { return Ok(0) };
        file.execute(
            "INSERT INTO contacts (call, grid, band, mode, began, ended, sent, received, times, answered, busy_with, complete, logged, messages) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![a.call, a.grid, a.band, a.mode, a.began, a.ended, a.sent, a.received, a.times, a.answered, a.busy_with, a.complete, a.logged, messages],
        )?;
        Ok(file.last_insert_rowid())
    }

    /// This one went in the log, perhaps long after it ended.
    pub fn went_in_log(&mut self, e: &Entry) -> Result<()> {
        let near = self.all.iter_mut().filter(|a| a.is_near(e) && !a.logged);
        let Some(a) = near.min_by_key(|a| (!a.complete, (a.began - e.began).abs())) else { return Ok(()) };
        a.logged = true;
        self.changes += 1;
        if let Some(file) = &self.file {
            file.execute("UPDATE contacts SET logged = 1 WHERE id = ?1", [a.id]).context("the list of contacts is not saved")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Ms = 1_798_466_700_000;

    fn attempt(call: &str, began: Ms) -> Attempt {
        let said = |ours, text: &str| Said { at: began, ours, text: text.into() };
        Attempt {
            grid: Some("FN42".into()),
            times: 2,
            received: Some(-18),
            answered: true,
            messages: vec![said(false, "CQ K1ABC FN42"), said(true, "K1ABC PA0BWL AA00")],
            ..Attempt::new(call, "20m", "FT8", began)
        }
    }

    fn folder(name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("armchaircopy-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).unwrap();
        f
    }

    #[test]
    fn what_was_tried_is_there_after_a_restart() {
        let folder = folder("again");
        let path = folder.join("contacts.db");
        let mut h = History::open(&path).unwrap();
        assert!(!path.exists(), "nothing is made before there is something to keep");
        // The second one began earlier, so it comes first.
        h.add(attempt("K1ABC", T)).unwrap();
        h.add(attempt("W9XYZ", T - 60_000)).unwrap();
        let mut other = History::open(&path).unwrap();
        assert_eq!(other.all, h.all);
        assert_eq!(h.all.iter().map(|a| a.call.as_str()).collect::<Vec<_>>(), ["W9XYZ", "K1ABC"]);
        // Two copies of the program share it.
        assert!(!h.look_again() && !other.look_again());
        other.add(attempt("G4ABC", T + 60_000)).unwrap();
        assert!(h.look_again() && !h.look_again());
        assert_eq!(other.all, h.all);
        // The user put it in the log, and changed the time a little.
        let e = Entry { call: "K1ABC".into(), band: "20m".into(), began: T + 30_000, ..Entry::default() };
        h.went_in_log(&e).unwrap();
        assert!(h.all[1].is(&e) && !h.all[0].logged && !h.all[2].logged);
        assert!(other.look_again());
        assert_eq!(other.all, h.all);
        drop((h, other));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_kept_and_a_new_one_begins() {
        let folder = folder("damaged");
        let path = folder.join("contacts.db");
        std::fs::write(&path, "this was never a list of contacts, and it is long enough to look at.".repeat(40)).unwrap();
        let (mut h, says) = History::open_or_begin(&path);
        assert!(says.unwrap().contains("damaged"));
        assert!(folder.join("contacts.damaged.db").exists() && !path.exists());
        h.add(attempt("K1ABC", T)).unwrap();
        drop(h);
        let (h, says) = History::open_or_begin(&path);
        assert!(says.is_none() && h.all.len() == 1);
        drop(h);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
