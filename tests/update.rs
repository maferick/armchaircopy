//! Getting a newer version, without the internet and without a window. The server is a pretend GitHub on this PC. The
//! programs, old and new, are copies of this very file with a few words at the end that say how they behave.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use armchaircopy::config::Config;
use armchaircopy::engine::{Engine, Options, settings_of};
use armchaircopy::time::{Ms, now};
use armchaircopy::update::release::{TRIAL, Version};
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
    let tests: [(&str, Test); 11] = [
        ("a newer version is found, and the same one is not", found),
        ("nothing is asked against the wish of the user, twice a day, or during a contact", asked),
        ("what is not right is not put in place", refused),
        ("not during a contact, and not while sending is on", busy),
        ("an update, and the old program is gone after it", updated),
        ("a new version without a window, and the old one is back", came_back),
        ("a user who clicks again gets the old one back too", clicked_again),
        ("another copy did the update already", done_already),
        ("another copy is busy with it, or older still", other_copy),
        ("one copy runs the new version, and the other cannot", two_copies),
        ("sent on to another address, a good one and a wrong one", sent_on),
    ];
    for (name, test) in tests {
        test(&bytes);
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed; 0 failed", tests.len());
}

/// What a pretend program does when it starts. It goes the same way as the real one, and only its window is pretended.
/// The first argument is the pretend GitHub, and the second the name of a second copy or nothing.
fn behave(version: &str, how: &str) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        return println!("armchaircopy {version}{TRIAL}");
    }
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    if args == ["helper"] {
        // Nobody can remove this file as long as it runs.
        let _held = fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(folder.join("helper.txt"));
        return std::thread::sleep(Duration::from_secs(12));
    }
    let note = |text: String| {
        let mut f = fs::OpenOptions::new().append(true).create(true).open(folder.join("notes.txt")).unwrap();
        writeln!(f, "{text}").unwrap();
    };
    let settings = settings_of(&folder, &args[1]);
    // A box waits until somebody clicks it.
    let tell = |text: &str| {
        note(format!("box: {text}"));
        std::thread::sleep(Duration::from_secs(60));
    };
    let window = || {
        let mut helper = Command::new(std::env::current_exe()?);
        helper.arg("helper");
        let started = || until("the helper", || fs::remove_file(folder.join("helper.txt")).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound));
        match how {
            "dies" => {
                // It left the settings in a form that the old one does not know.
                fs::write(&settings, "{\"call\":\"K1ABC\"}")?;
                std::process::exit(3)
            }
            "hangs" => {
                note("hangs".into());
                std::thread::sleep(Duration::from_secs(60));
            }
            "no-window" => {
                note(format!("no window, second try {}", args.contains(&"--opengl".to_string())));
                anyhow::bail!("no window");
            }
            "with-helper" => {
                helper.spawn()?;
                started();
                std::thread::sleep(Duration::from_secs(60));
            }
            "with-guard" => {
                armchaircopy::update::start_outliving(&mut helper, 0)?;
                started();
                std::thread::sleep(Duration::from_secs(60));
            }
            "fussy" if !args[1].is_empty() => anyhow::bail!("not with these settings"),
            _ => {}
        }
        let e = engine(&settings, Some(args[0].clone()));
        let state = e.updates.state.lock().unwrap().clone();
        note(format!("{how}{} starts, updated {}, stage {:?}", args[1], state.updated, state.stage));
        e.updates.is_up();
        let there = |name: &str| folder.join(name).exists();
        if how != "old" || state.stage != Stage::Idle {
            // Time to clean up what the old one left. With a second copy it may have to stay longer.
            match how {
                "fussy" => until("the word to stop", || there("stop")),
                _ => until("the end of the old program", || !there("armchaircopy.old.exe")),
            }
            e.shut_down();
            note(format!("{how}{} ends", args[1]));
            return Ok(None);
        }
        if !args[1].is_empty() {
            until("the word to go", || there("go"));
        }
        e.updates.install();
        until("the update", || e.close.load(Relaxed));
        e.shut_down();
        let mut new = e.updates.hand_over(&settings).unwrap();
        new.patience = Duration::from_secs(4);
        Ok(Some(new))
    };
    let opengl = args.last().is_some_and(|a| a == "--opengl");
    if armchaircopy::start::open(&settings, false, opengl, window, tell).is_err() {
        std::process::exit(1);
    }
}

fn engine(settings: &Path, server: Option<String>) -> Arc<Engine> {
    let exe = Some(settings.with_file_name("armchaircopy.exe"));
    let e = Engine::new(Options { config: settings.into(), test: true, test_port: 47_000, exe, spot_server: None, wspr_server: None, update_server: server });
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
    /// Says that the files are at another address, at the same port.
    away: Option<&'static str>,
}

impl Published {
    fn new(version: &str, program: Vec<u8>) -> Published {
        Published { tag: format!("v{version}"), draft: false, before: false, program, sums: None, cut: None, away: None }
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

/// What was asked there, with all its lines.
type Asked = Arc<Mutex<Vec<String>>>;

struct Pretend {
    url: String,
    has: Arc<Mutex<Option<Published>>>,
    asked: Asked,
    /// The same, at two other addresses of this PC. The program may go to the first one, and not to the other.
    there: Asked,
    elsewhere: Asked,
}

/// The one where GitHub sends us on to is this in a test. The other one is just as real, and answers too.
const THERE: &str = "127.0.0.2";
const ELSEWHERE: &str = "127.0.0.3";

fn pretend(p: Option<Published>) -> Pretend {
    let doors = || {
        let one = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = one.local_addr().ok()?.port();
        Some((one, TcpListener::bind((THERE, port)).ok()?, TcpListener::bind((ELSEWHERE, port)).ok()?, port))
    };
    let (one, there, elsewhere, port) = (0..20).find_map(|_| doors()).unwrap();
    let has = Arc::new(Mutex::new(p));
    let serve = |door: TcpListener, main: bool| {
        let (has, asked) = (has.clone(), Asked::default());
        let theirs = asked.clone();
        std::thread::spawn(move || {
            for mut s in door.incoming().flatten() {
                answer(&mut s, has.lock().unwrap().clone(), &theirs, main, port);
            }
        });
        asked
    };
    Pretend { url: format!("http://127.0.0.1:{port}"), asked: serve(one, true), there: serve(there, false), elsewhere: serve(elsewhere, false), has }
}

fn answer(s: &mut TcpStream, p: Option<Published>, asked: &Asked, main: bool, port: u16) {
    let (mut text, mut b) = (vec![], [0; 4000]);
    while !text.windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut b) {
            Ok(n) if n > 0 => text.extend_from_slice(&b[..n]),
            _ => break,
        }
    }
    let text = String::from_utf8_lossy(&text).into_owned();
    asked.lock().unwrap().push(text.clone());
    let path = text.split(' ').nth(1).unwrap_or_default().to_string();
    let is = |x: &str| p.as_ref().is_some_and(|p| path == format!("/releases/download/{}/{x}", p.tag));
    if let Some(host) = p.as_ref().and_then(|p| p.away).filter(|_| main && path != "/releases/latest") {
        let _ = s.write_all(format!("HTTP/1.1 302 X\r\nLocation: http://{host}:{port}{path}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        return;
    }
    let (code, body, cut) = match &p {
        Some(p) if main && path == "/releases/latest" => (200, p.answer().into_bytes(), None),
        Some(p) if is("SHA256SUMS.txt") => (200, p.list().into_bytes(), None),
        Some(p) if is("armchaircopy.exe") => (200, p.program.clone(), p.cut),
        _ => (404, b"{}".to_vec(), None),
    };
    let _ = s.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
    let _ = s.write_all(&body[..cut.unwrap_or(body.len())]);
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
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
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
    let count = |name: &str, up: bool, change: fn(&mut Config), before: fn(&Engine)| {
        let folder = folder(name, own, change);
        let server = pretend(Some(Published::new("99.0.0", vec![0; 2 << 20])));
        let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
        before(&e);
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
            (s.spawn(|| count("day", true, |c| c.updates.last = now() - DAY, |_| ())), found),
            (s.spawn(|| count("today", true, |c| c.updates.last = now() - DAY / 2, |_| ())), nothing.clone()),
            (s.spawn(|| count("off", true, |c| c.updates = Looking { on: false, last: 0, newest: None }, |_| ())), nothing.clone()),
            (s.spawn(|| count("first", true, |c| (c.updates.last, c.locator) = (0, String::new()), |_| ())), nothing.clone()),
            (s.spawn(|| count("sending", true, |c| c.updates.last = 0, |e| e.lock().set_sending(true, now()))), nothing.clone()),
            (s.spawn(|| count("contact", true, |c| c.updates.last = 0, |e| e.lock().call("K1ABC", None, now()))), nothing.clone()),
            (s.spawn(|| count("window", false, |c| c.updates.last = 0, |_| ())), nothing),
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
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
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
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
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

/// GitHub sends every download on to another address. One of these is allowed, and the other is not.
fn sent_on(own: &[u8]) {
    let folder = folder("sent-on", own, |_| {});
    let server = pretend(Some(Published { away: Some(ELSEWHERE), ..Published::new("99.0.0", program(own, "99.0.0", "good")) }));
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
    let install = || {
        e.updates.install();
        until("an end", || matches!(e.updates.state.lock().unwrap().stage, Stage::Refused(_) | Stage::Restarting));
        e.updates.state.lock().unwrap().stage.clone()
    };
    assert_eq!(install(), Stage::Refused(Why::NoAnswer));
    assert_eq!(server.elsewhere.lock().unwrap().len(), 0, "nobody went there");
    // Not because nobody is there: it does answer.
    let mut s = TcpStream::connect(server.url.replace("http://127.0.0.1", ELSEWHERE)).unwrap();
    s.write_all(b"GET /releases/download/v99.0.0/SHA256SUMS.txt HTTP/1.1\r\n\r\n").unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    assert!(text.starts_with("HTTP/1.1 200") && text.contains("armchaircopy.exe") && server.elsewhere.lock().unwrap().len() == 1);
    // The other one is as good as GitHub's own.
    server.has.lock().unwrap().as_mut().unwrap().away = Some(THERE);
    assert_eq!(install(), Stage::Restarting);
    let there = server.there.lock().unwrap().clone();
    assert!(there.len() == 2 && there[0].contains("SHA256SUMS.txt") && there[1].contains("armchaircopy.exe"));
    e.shut_down();
    // It holds the new program.
    drop(e.updates.hand_over(e.settings_file()));
    fs::remove_dir_all(folder).unwrap();
}

fn other_copy(own: &[u8]) {
    let folder = folder("other", own, |_| {});
    let server = pretend(Some(Published::new("99.0.0", program(own, "99.0.0", "good"))));
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
    // A copy that fetches it now, and one that still runs an older version than this.
    for name in ["armchaircopy.new.exe", "armchaircopy.old.exe"] {
        until("the start", || !folder.join("armchaircopy.new.exe").exists());
        let theirs = fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(folder.join(name)).unwrap();
        e.updates.install();
        until("no", || matches!(e.updates.state.lock().unwrap().stage, Stage::Refused(_)));
        assert_eq!(e.updates.state.lock().unwrap().stage, Stage::Refused(Why::OtherCopy), "{name}");
        drop(theirs);
        fs::remove_file(folder.join(name)).unwrap();
        e.updates.set_stage(Stage::Idle);
    }
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}

fn start(folder: &Path, server: &Pretend, copy: &str) -> Child {
    Command::new(folder.join("armchaircopy.exe")).args([&server.url, copy]).spawn().unwrap()
}

fn notes(folder: &Path) -> Vec<String> {
    fs::read_to_string(folder.join("notes.txt")).unwrap_or_default().lines().map(String::from).collect()
}

/// Starts the old program in this folder and waits until it is over. Gives what the programs wrote down.
fn whole(folder: &Path, server: &Pretend, last: &str) -> Vec<String> {
    assert!(start(folder, server, "").wait().unwrap().success());
    until(last, || notes(folder).iter().any(|n| n == last));
    let mut all = notes(folder);
    all.sort();
    all
}

fn remove(folder: &Path) {
    // The last program may still be closing.
    until("an empty folder", || fs::remove_dir_all(folder).is_ok() || !folder.exists());
}

const OLD: &str = "old starts, updated false, stage Idle";
const BACK: &str = "old starts, updated false, stage Refused(CameBack(Version([99, 0, 0])))";

fn updated(own: &[u8]) {
    let folder = folder("updated", own, |_| {});
    let new = program(own, "99.0.0", "good");
    let server = pretend(Some(Published { away: Some(THERE), ..Published::new("99.0.0", new.clone()) }));
    assert_eq!(whole(&folder, &server, "good ends"), ["good ends", "good starts, updated true, stage Idle", OLD]);
    assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == new);
    assert!(!folder.join("armchaircopy.old.exe").exists() && !folder.join("armchaircopy.new.exe").exists());
    let (c, _) = Config::load(&folder.join("armchaircopy.json"));
    assert_eq!((c.call.as_str(), c.updates.newest.as_deref()), ("PA0BWL", Some("99.0.0")));
    remove(&folder);
}

/// In every way in which a window can stay away. Nobody clicks anything, and no box may wait for that.
fn came_back(own: &[u8]) {
    let one = |how: &'static str, more: &[&str]| {
        let folder = folder(how, own, |_| {});
        let old = fs::read(folder.join("armchaircopy.exe")).unwrap();
        let server = pretend(Some(Published::new("99.0.0", program(own, "99.0.0", how))));
        let mut right = [more, &["old ends", OLD, BACK]].concat();
        right.sort();
        assert_eq!(whole(&folder, &server, "old ends"), right, "{how}");
        assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == old, "{how}");
        assert!(!folder.join("armchaircopy.old.exe").exists() && !folder.join("armchaircopy.new.exe").exists());
        assert_eq!(Config::load(&folder.join("armchaircopy.json")).0.call, "PA0BWL");
        // What it started is ended with it, except the guard of the radio: that one ends when it is done.
        let helper = folder.join("helper.txt");
        match how {
            "with-helper" => fs::remove_file(helper).unwrap(),
            "with-guard" => assert!(fs::remove_file(helper).is_err()),
            _ => assert!(!helper.exists()),
        }
        remove(&folder);
    };
    std::thread::scope(|s| {
        s.spawn(|| one("dies", &[]));
        s.spawn(|| one("hangs", &["hangs"]));
        s.spawn(|| one("no-window", &["no window, second try false", "no window, second try true"]));
        s.spawn(|| one("with-helper", &[]));
        s.spawn(|| one("with-guard", &[]));
    });
}

/// The user sees nothing for a while, and clicks the icon again. That one shows a box, which nobody clicks away.
fn clicked_again(own: &[u8]) {
    let folder = folder("clicked", own, |_| {});
    let old = fs::read(folder.join("armchaircopy.exe")).unwrap();
    let server = pretend(Some(Published::new("99.0.0", program(own, "99.0.0", "hangs"))));
    let mut first = start(&folder, &server, "");
    let noted = |text: &str| notes(&folder).iter().any(|n| n.starts_with(text));
    until("the new one", || noted("hangs"));
    let mut second = start(&folder, &server, "");
    until("the box", || noted("box: Armchair Copy is open already."));
    until("the old one", || noted("old ends"));
    assert!(first.wait().unwrap().success() && second.try_wait().unwrap().is_none(), "the box is still there");
    assert!(noted(BACK) && fs::read(folder.join("armchaircopy.exe")).unwrap() == old);
    second.kill().unwrap();
    second.wait().unwrap();
    remove(&folder);
}

/// One copy runs the new version well. The second one does not come up with it, and gets the old one back. The first goes on.
fn two_copies(own: &[u8]) {
    let folder = folder("two", own, |_| {});
    fs::copy(folder.join("armchaircopy.json"), settings_of(&folder, "Hall")).unwrap();
    let old = fs::read(folder.join("armchaircopy.exe")).unwrap();
    let new = program(own, "99.0.0", "fussy");
    let server = pretend(Some(Published::new("99.0.0", new.clone())));
    let noted = |text: &str| notes(&folder).iter().any(|n| n == text);
    let mut second = start(&folder, &server, "Hall");
    until("the second copy", || noted("oldHall starts, updated false, stage Idle"));
    let mut first = start(&folder, &server, "");
    until("the new one", || noted("fussy starts, updated true, stage Idle"));
    assert!(first.wait().unwrap().success() && fs::read(folder.join("armchaircopy.exe")).unwrap() == new);
    let fetched = server.questions();
    fs::write(folder.join("go"), "").unwrap();
    until("the second copy again", || noted("oldHall ends"));
    assert!(second.wait().unwrap().success() && noted("oldHall starts, updated false, stage Refused(CameBack(Version([99, 0, 0])))"));
    assert_eq!(server.questions(), fetched + 1, "it is not fetched twice");
    assert!(fs::read(folder.join("armchaircopy.exe")).unwrap() == old && !noted("fussy ends"));
    fs::write(folder.join("stop"), "").unwrap();
    until("the first copy", || noted("fussy ends"));
    assert!(!notes(&folder).iter().any(|n| n.starts_with("box")));
    remove(&folder);
}

fn done_already(own: &[u8]) {
    let folder = folder("already", own, |_| {});
    let new = program(own, "99.0.0", "good");
    let server = pretend(Some(Published::new("99.0.0", new.clone())));
    let e = engine(&settings_of(&folder, ""), Some(server.url.clone()));
    fs::write(folder.join("armchaircopy.exe"), &new).unwrap();
    e.updates.install();
    until("the update", || e.close.load(Relaxed));
    // In the moment before the window closes, sending cannot be turned on any more.
    e.lock().set_sending(true, now());
    assert!(!e.lock().switch.is_on() && e.lock().note.as_ref().unwrap().1.contains("new version"));
    // Only asked for the version, and fetched nothing.
    assert_eq!(server.questions(), 1);
    assert!(e.updates.hand_over(e.settings_file()).is_some());
    e.shut_down();
    fs::remove_dir_all(folder).unwrap();
}
