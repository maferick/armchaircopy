//! Transmitting by a wire of the serial port, RTS or DTR. Nothing here has a serial port, so this program also plays
//! rigctld, and says over the network when its wire goes up and down. That shows what the guard does. What Windows and
//! a real port do with the wire is not tested here.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use armchaircopy::radio::guard::Work;
use armchaircopy::radio::{KeyBy, RadioSettings};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(at) = args.iter().position(|a| a == "-P") {
        return rigctld(&args, &args[at + 1]);
    }
    // Asked for by a tool that wants a list of tests.
    if args.iter().any(|a| a == "--list") {
        return;
    }
    for (key_by, wire) in [(KeyBy::Rts, "RTS"), (KeyBy::Dtr, "DTR")] {
        for plain in [false, true] {
            a_message(key_by, wire, plain);
            println!("test by the wire {wire}, extra checks {} ... ok", if plain { "off" } else { "on" });
        }
    }
    println!("test result: ok. 4 passed; 0 failed");
}

fn after<'a>(args: &'a [String], what: &str) -> &'a str {
    &args[args.iter().position(|a| a == what).unwrap() + 1]
}

/// As much of rigctld as the guard uses.
fn rigctld(args: &[String], wire: &str) {
    let mut radio = TcpStream::connect(after(args, "-r")).unwrap();
    writeln!(radio, "{wire} on {}", after(args, "-p")).unwrap();
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, after(args, "-t").parse().unwrap())).unwrap();
    let (mut to, _) = door.accept().unwrap();
    let mut up = false;
    for line in BufReader::new(to.try_clone().unwrap()).lines().map_while(Result::ok) {
        let answer = match line.as_str() {
            "f" => {
                writeln!(radio, "asked").unwrap();
                "14074000".into()
            }
            "t" => (up as u8).to_string(),
            "T 0" | "T 1" => {
                if up != (line == "T 1") {
                    up = !up;
                    writeln!(radio, "{}", if up { "up" } else { "down" }).unwrap();
                }
                "RPRT 0".into()
            }
            _ => "RPRT 0".into(),
        };
        writeln!(to, "{answer}").unwrap();
    }
}

/// What the radio at the other end of the wire sees, and when.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<(Instant, String)>>>);

impl Seen {
    fn count(&self, what: &str) -> usize {
        self.0.lock().unwrap().iter().filter(|(_, l)| l == what).count()
    }

    fn until(&self, what: &str, times: usize) -> Instant {
        let start = Instant::now();
        while self.count(what) < times {
            assert!(start.elapsed() < Duration::from_secs(20), "no {what} {times}: {:?}", self.0.lock().unwrap());
            std::thread::sleep(Duration::from_millis(2));
        }
        self.0.lock().unwrap().iter().filter(|(_, l)| l == what).nth(times - 1).unwrap().0
    }
}

fn guard(settings: &RadioSettings) -> Child {
    let work = serde_json::to_string(&Work { settings: settings.clone(), rigctld: std::env::current_exe().unwrap() }).unwrap();
    Command::new(env!("CARGO_BIN_EXE_armchaircopy")).args(["--radio-guard", &work]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap()
}

fn a_message(key_by: KeyBy, wire: &str, plain: bool) {
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = door.local_addr().unwrap().to_string();
    let seen = Seen::default();
    let to = seen.clone();
    std::thread::spawn(move || {
        for s in door.incoming().map_while(Result::ok) {
            for line in BufReader::new(s).lines().map_while(Result::ok) {
                to.0.lock().unwrap().push((Instant::now(), line));
            }
            // Its process is gone, and Windows closed the port.
            to.0.lock().unwrap().push((Instant::now(), "closed".into()));
        }
    });
    let settings = RadioSettings { model: 2029, port, key_by, key_port: "COM250".into(), plain, ..RadioSettings::default() };
    let mut g = guard(&settings);
    let mut input = g.stdin.take().unwrap();
    seen.until(&format!(r"{wire} on \\.\COM250"), 1);
    seen.until("asked", 1);
    let begin = Instant::now();
    writeln!(input, "transmit 300 2300 0").unwrap();
    let up = seen.until("up", 1);
    let asked = seen.count("asked");
    std::thread::sleep(Duration::from_millis(1300));
    let during = seen.count("asked") - asked;
    assert!(if plain { during == 0 } else { (1..=4).contains(&during) }, "asked {during} times during the message");
    let down = seen.until("down", 1);
    let (up, down) = ((up - begin).as_millis(), (down - begin).as_millis());
    assert!(up.abs_diff(300) < 150 && down.abs_diff(2300) < 150, "{up} to {down} ms");
    // The program is gone.
    writeln!(input, "transmit 0 9000 0").unwrap();
    seen.until("up", 2);
    let gone = Instant::now();
    drop(input);
    assert!(seen.until("down", 2) - gone < Duration::from_millis(500));
    seen.until("closed", 1);
    assert!(g.wait().unwrap().success());
    // The guard is ended in Task Manager: rigctld ends with it, and that closes the port.
    let mut g = guard(&settings);
    let mut input = g.stdin.take().unwrap();
    seen.until("asked", seen.count("asked") + 1);
    writeln!(input, "transmit 0 9000 0").unwrap();
    seen.until("up", 3);
    let gone = Instant::now();
    g.kill().unwrap();
    assert!(seen.until("closed", 2) - gone < Duration::from_secs(1));
    let _ = g.wait();
}
