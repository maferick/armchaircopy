//! Getting a newer version, without the internet and without a window. The server is a pretend GitHub on this PC. The
//! programs, old and new, are copies of this very file with a few words at the end that say how they behave.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use armchaircopy::config::Config;
use armchaircopy::engine::{Engine, Options};
use armchaircopy::time::{Ms, now};
use armchaircopy::update::release::Version;
use armchaircopy::update::{Looked, Looking, Stage, Why};

const MARK: &str = "\nA PRETEND PROGRAM: ";
const DAY: Ms = 24 * 60 * 60 * 1000;

fn main() {
    let bytes = fs::read(std::env::current_exe().unwrap()).unwrap();
    let end = String::from_utf8_lossy(&bytes[bytes.len() - 60..]).into_owned();
    if let Some((_, how)) = end.split_once(MARK) {
        let (version, how) = how.trim().split_once(' ').unwrap();
        return behave(version, how);
    }
    if std::env::args().any(|a| a == "--list") {
        return;
    }
    type Test = fn(&[u8]);
    let tests: [(&str, Test); 7] = [
        ("a newer version is found, and the same one is not", found),
        ("nothing is asked when the user does not want it, or twice a day", asked),
        ("what is not right is not put in place", refused),
        ("not during a contact, and not while sending is on", busy),
        ("an update, and the old program is gone after it", updated),
        ("a new version without a window, and the old one is back", came_back),
        ("another copy did the update already", done_already),
    ];
    for (name, test) in tests {
        test(&bytes);
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed; 0 failed", tests.len());
}

/// What a pretend program does when it starts.
fn behave(version: &str, how: &str) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        return println!("armchaircopy {version}");
    }
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let note = |text: String| {
        let mut f = fs::OpenOptions::new().append(true).create(true).open(folder.join("notes.txt")).unwrap();
        writeln!(f, "{text}").unwrap();
    };
    match how {
        "dies" => {
            // It left the settings in a form that the old one does not know.
            fs::write(folder.join("armchaircopy.json"), "{\"call\":\"K1ABC\"}").unwrap();
            std::process::exit(3)
        }
        "hangs" => std::thread::sleep(Duration::from_secs(60)),
        _ => {}
    }
    let e = engine(&folder, Some(args[0].clone()));
    let state = e.updates.state.lock().unwrap().clone();
    note(format!("{how} starts, updated {}, stage {:?}", state.updated, state.stage));
    e.updates.is_up();
    if how == "good" || state.stage != Stage::Idle {
        // Time to clean up what the old one left.
        until("the end of the old program", || !folder.join("armchaircopy.old.exe").exists());
        e.shut_down();
        return note(format!("{how} ends"));
    }
    e.updates.install();
    until("the update", || e.close.load(Relaxed));
    e.shut_down();
    let mut new = e.updates.hand_over(e.settings_file()).unwrap();
    drop(e);
    new.patience = Duration::from_secs(4);
    let went = new.go().unwrap();
    note(format!("handed over: {went}"));
}

fn engine(folder: &Path, server: Option<String>) -> Arc<Engine> {
    let exe = Some(folder.join("armchaircopy.exe"));
    let e = Engine::new(Options { config: folder.join("armchaircopy.json"), test: true, test_port: 47_000, exe, spot_server: None, wspr_server: None, update_server: server });
    e.run();
    e
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(40), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn program(own: &[u8], version: &str, how: &str) -> Vec<u8> {
    [own, format!("{MARK}{version} {how}").as_bytes()].concat()
}

/// What the pretend GitHub has.
#[derive(Clone)]
struct Published {
    tag: String,
    draft: bool,
    before: bool,
    program: Vec<u8>,
    /// None: the right one.
    sums: Option<String>,
    /// Ends after so many bytes of the program.
    cut: Option<usize>,
    /// Says that the program is somewhere else.
    away: bool,
}

impl Published {
    fn new(version: &str, program: Vec<u8>) -> Published {
        Published { tag: format!("v{version}"), draft: false, before: false, program, sums: None, cut: None, away: false }
    }

    fn list(&self) -> String {
        let sum: String = Sha256::digest(&self.program).iter().map(|b| format!("{b:02x}")).collect();
        self.sums.clone().unwrap_or(format!("{}  armchaircopy-setup.exe\n{sum}  armchaircopy.exe\n", "0".repeat(64)))
    }

    fn answer(&self) -> String {
        let (tag, draft, before, size) = (&self.tag, self.draft, self.before, self.program.len());
        format!(
            r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{before},"body":"words that nobody shows","assets":[
            {{"name":"SHA256SUMS.txt","size":170}},{{"name":"armchaircopy.exe","size":{size}}}]}}"#
        )
    }
}

struct Pretend {
    url: String,
    has: Arc<Mutex<Option<Published>>>,
    /// Every question, with all its lines.
    asked: Arc<Mutex<Vec<String>>>,
}

fn pretend(p: Option<Published>) -> Pretend {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", door.local_addr().unwrap());
    let (has, asked) = (Arc::new(Mutex::new(p)), Arc::new(Mutex::new(vec![])));
    let (h, a) = (has.clone(), asked.clone());
    std::thread::spawn(move || {
        for mut s in door.incoming().flatten() {
            let (mut text, mut b) = (vec![], [0; 4000]);
            while !text.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut b) {
                    Ok(n) if n > 0 => text.extend_from_slice(&b[..n]),
                    _ => break,
                }
            }
            let text = String::from_utf8_lossy(&text).into_owned();
            a.lock().unwrap().push(text.clone());
            let path = text.split(' ').nth(1).unwrap_or_default().to_string();
            let p: Option<Published> = h.lock().unwrap().clone();
            let there = |x: &str| p.as_ref().is_some_and(|p| path == format!("/releases/download/{}/{x}", p.tag));
            if p.as_ref().is_some_and(|p| p.away) && there("armchaircopy.exe") {
                // Nobody lives there. It should not even be tried.
                let _ = s.write_all(b"HTTP/1.1 302 X\r\nLocation: http://127.0.0.1:9/armchaircopy.exe\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let (code, body, cut) = match &p {
                Some(p) if path == "/releases/latest" => (200, p.answer().into_bytes(), None),
                Some(p) if there("SHA256SUMS.txt") => (200, p.list().into_bytes(), None),
                Some(p) if there("armchaircopy.exe") => (200, p.program.clone(), p.cut),
                _ => (404, b"{}".to_vec(), None),
            };
            let _ = s.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = s.write_all(&body[..cut.unwrap_or(body.len())]);
        }
    });
    Pretend { url, has, asked }
}

impl Pretend {
    fn questions(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

/// A folder with an old program and settings.
fn folder(name: &str, own: &[u8], change: impl FnOnce(&mut Config)) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("armchaircopy-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("armchaircopy.exe"), program(own, env!("CARGO_PKG_VERSION"), "old")).unwrap();
    // It looked already today, so it only does what the test asks for.
    let mut c = Config { call: "PA0BWL".into(), locator: "AA00".into(), updates: Looking { last: now(), ..Looking::default() }, ..Config::default() };
    change(&mut c);
    c.save(&folder.join("armchaircopy.json")).unwrap();
    folder
}

fn found(own: &[u8]) {
    let folder = folder("found", own, |_| {});
    let server = pretend(None);
    let e = engine(&folder, Some(server.url.clone()));
    let look = |p: Option<Published>| {
        *server.has.lock().unwrap() = p;
        e.updates.look();
        until("the answer", || e.updates.state.lock().unwrap().looked != Some(Looked::Busy));
        (e.updates.state.lock().unwrap().looked, e.config().updates.newest)
    };
    let new = |v: &str| Published::new(v, vec![0; 2 << 20]);
    let nothing = (Some(Looked::Newest), None);
    assert_eq!(look(None), nothing);
    assert_eq!(look(Some(new("99.0.0"))), (None, Some("99.0.0".into())));
    assert_eq!(e.config().updates.newer(), Version::parse("99.0.0"));
    assert_eq!(look(Some(new(env!("CARGO_PKG_VERSION")))), nothing);
    assert_eq!(look(Some(new("0.4.1"))), nothing);
    assert_eq!(look(Some(new("99.0.0-beta"))), (Some(Looked::NoAnswer), None));
    assert_eq!(look(Some(Published { draft: true, ..new("99.0.0") })), (Some(Looked::NoAnswer), None));
    assert_eq!(look(Some(Published { before: true, ..new("99.0.0") })), (Some(Looked::NoAnswer), None));
    // It says which program it is, and nothing about who asks.
    let asked = server.asked.lock().unwrap().concat();
    assert!(asked.contains(concat!("User-Agent: ArmchairCopy/", env!("CARGO_PKG_VERSION"), "\r\n")));
    let name = std::env::var("USERNAME").unwrap_or("PA0BWL".into());
    assert!(!asked.contains("PA0BWL") && !asked.contains("AA00") && !asked.contains(&name) && !asked.contains("Cookie"), "{asked}");
    // Only the questions. No program was fetched.
    assert_eq!(asked.matches("GET ").count(), asked.matches("GET /releases/latest ").count());
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}

fn asked(own: &[u8]) {
    let count = |name: &str, up: bool, change: fn(&mut Config)| {
        let folder = folder(name, own, change);
        let server = pretend(Some(Published::new("99.0.0", vec![0; 2 << 20])));
        let e = engine(&folder, Some(server.url.clone()));
        if up {
            e.updates.is_up();
        }
        std::thread::sleep(Duration::from_millis(6500));
        let newest = e.config().updates.newest;
        assert_eq!(e.updates.state.lock().unwrap().stage, Stage::Idle);
        e.shut_down();
        assert_eq!(fs::read_dir(&folder).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "exe")).count(), 1, "nothing is fetched by itself");
        fs::remove_dir_all(folder).unwrap();
        (server.questions(), newest)
    };
    let found = (1, Some("99.0.0".to_string()));
    let nothing = (0, None);
    std::thread::scope(|s| {
        let all = [
            (s.spawn(|| count("day", true, |c| c.updates.last = now() - DAY)), found),
            (s.spawn(|| count("today", true, |c| c.updates.last = now() - DAY / 2)), nothing.clone()),
            (s.spawn(|| count("off", true, |c| c.updates = Looking { on: false, last: 0, newest: None })), nothing.clone()),
            (s.spawn(|| count("first", true, |c| (c.updates.last, c.locator) = (0, String::new()))), nothing.clone()),
            (s.spawn(|| count("window", false, |c| c.updates.last = 0)), nothing),
        ];
        for (t, right) in all {
            assert_eq!(t.join().unwrap(), right);
        }
    });
}

fn refused(own: &[u8]) {
    let folder = folder("refused", own, |_| {});
    let before = fs::read(folder.join("armchaircopy.exe")).unwrap();
    let server = pretend(None);
    let e = engine(&folder, Some(server.url.clone()));
    let good = Published::new("99.0.0", program(own, "99.0.0", "good"));
    let mut changed = good.program.clone();
    changed[own.len() / 2] ^= 1;
    for (what, p, why) in [
        ("gone", None, Why::Gone),
        ("the same version", Some(Published { tag: format!("v{}", env!("CARGO_PKG_VERSION")), ..good.clone() }), Why::Gone),
        ("a draft", Some(Published { draft: true, ..good.clone() }), Why::NoAnswer),
        ("a wrong check sum", Some(Published { sums: Some(good.list()), program: changed, ..good.clone() }), Why::WrongSum),
        ("no check sum", Some(Published { sums: Some("nothing".into()), ..good.clone() }), Why::NotWhole),
        ("a broken download", Some(Published { cut: Some(good.program.len() / 3), ..good.clone() }), Why::CutOff),
        ("a program somewhere else", Some(Published { away: true, ..good.clone() }), Why::CutOff),
        ("something far too small", Some(Published { program: b"small".into(), ..good.clone() }), Why::NotWhole),
        ("no program at all", Some(Published::new("99.0.0", vec![7; 2 << 20])), Why::DoesNotRun),
        ("a program that says another version", Some(Published { program: program(own, "98.0.0", "good"), ..good.clone() }), Why::DoesNotRun),
    ] {
        *server.has.lock().unwrap() = p;
        e.updates.install();
        until(what, || matches!(e.updates.state.lock().unwrap().stage, Stage::Refused(_)));
        assert_eq!(e.updates.state.lock().unwrap().stage, Stage::Refused(why), "{what}");
        assert!(!e.close.load(Relaxed) && e.updates.hand_over(e.settings_file()).is_none(), "{what}");
        assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == before, "{what}");
        assert!(!folder.join("armchaircopy.new.exe").exists() && !folder.join("armchaircopy.old.exe").exists(), "{what}");
    }
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}

fn busy(own: &[u8]) {
    let folder = folder("busy", own, |_| {});
    let server = pretend(Some(Published::new("99.0.0", program(own, "99.0.0", "good"))));
    let e = engine(&folder, Some(server.url.clone()));
    let refused = || {
        e.updates.install();
        until("no", || e.updates.state.lock().unwrap().stage == Stage::Refused(Why::Busy));
        e.updates.set_stage(Stage::Idle);
    };
    e.lock().set_sending(true, now());
    refused();
    e.lock().set_sending(false, now());
    e.lock().call("K1ABC", None, now());
    refused();
    assert_eq!(server.questions(), 0);
    e.lock().stop(now());
    // Sending goes on while the program comes in.
    e.updates.install();
    until("the download", || server.questions() == 3);
    e.lock().set_sending(true, now());
    until("no", || e.updates.state.lock().unwrap().stage == Stage::Refused(Why::Busy));
    assert!(!e.close.load(Relaxed) && !folder.join("armchaircopy.new.exe").exists() && !folder.join("armchaircopy.old.exe").exists());
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}

/// Starts the old program in this folder and waits until it is over. Gives what the programs wrote down.
fn whole(folder: &Path, server: &Pretend, last: &str) -> Vec<String> {
    let mut old = Command::new(folder.join("armchaircopy.exe")).arg(&server.url).spawn().unwrap();
    assert!(old.wait().unwrap().success());
    let notes = || fs::read_to_string(folder.join("notes.txt")).unwrap_or_default();
    until(last, || notes().contains(last));
    notes().lines().map(String::from).collect()
}

fn remove(folder: &Path) {
    // The last program may still be closing.
    until("an empty folder", || fs::remove_dir_all(folder).is_ok() || !folder.exists());
}

fn updated(own: &[u8]) {
    let folder = folder("updated", own, |_| {});
    let new = program(own, "99.0.0", "good");
    let server = pretend(Some(Published::new("99.0.0", new.clone())));
    let mut notes = whole(&folder, &server, "good ends");
    notes.sort();
    assert_eq!(notes, ["good ends", "good starts, updated true, stage Idle", "handed over: true", "old starts, updated false, stage Idle"]);
    assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == new);
    assert!(!folder.join("armchaircopy.old.exe").exists() && !folder.join("armchaircopy.new.exe").exists());
    let (c, _) = Config::load(&folder.join("armchaircopy.json"));
    assert_eq!((c.call.as_str(), c.updates.newest.as_deref()), ("PA0BWL", Some("99.0.0")));
    remove(&folder);
}

fn came_back(own: &[u8]) {
    for how in ["dies", "hangs"] {
        let folder = folder(how, own, |_| {});
        let old = fs::read(folder.join("armchaircopy.exe")).unwrap();
        let server = pretend(Some(Published::new("99.0.0", program(own, "99.0.0", how))));
        let mut notes = whole(&folder, &server, "old ends");
        notes.sort();
        let back = "old starts, updated false, stage Refused(CameBack(Version([99, 0, 0])))";
        assert_eq!(notes, ["handed over: false", "old ends", "old starts, updated false, stage Idle", back], "{how}");
        assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == old, "{how}");
        assert!(!folder.join("armchaircopy.old.exe").exists() && !folder.join("armchaircopy.new.exe").exists());
        assert_eq!(Config::load(&folder.join("armchaircopy.json")).0.call, "PA0BWL");
        remove(&folder);
    }
}

fn done_already(own: &[u8]) {
    let folder = folder("already", own, |_| {});
    let new = program(own, "99.0.0", "good");
    let server = pretend(Some(Published::new("99.0.0", new.clone())));
    let e = engine(&folder, Some(server.url.clone()));
    fs::write(folder.join("armchaircopy.exe"), &new).unwrap();
    e.updates.install();
    until("the update", || e.close.load(Relaxed));
    // Only asked for the version, and fetched nothing.
    assert_eq!(server.questions(), 1);
    assert!(e.updates.hand_over(e.settings_file()).is_some());
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}
