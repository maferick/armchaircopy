//! ShackPatch itself on one side, Armchair Copy without its window on the other, and 127.0.0.1 between them.
//!
//! On ShackPatch's side everything runs that runs in the real program: the code to join with, the
//! encryption, the lines, the cords, the buffer and the switch of the transmitter. Only its window is not
//! there, and its sound devices are the pretend ones that it has for tests.

include!(concat!(env!("OUT_DIR"), "/shackpatch.rs"));

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use app::board::Board;
use app::config::{Config as ShackConfig, Dest, PretendInput, Source as ShackSource, TestSettings};
use armchaircopy::config::{Config, SendTo, SourceKind};
use armchaircopy::decoder::{Ask, best};
use armchaircopy::engine::{Engine, Options};
use armchaircopy::sound::ToRate;
use armchaircopy::sound::shackpatch::{SENT_LINE, View};
use armchaircopy::sound::wav;
use armchaircopy::mode::Mode;
use armchaircopy::time::{Ms, hms, now};
use shackpatch::packetizer::Packetizer;
use shackpatch::resample::Resampler;

// ShackPatch's `send` and `recv` commands want these from its main.rs. The test does not use them.
pub struct SendArgs {
    pub to: String,
    pub source: Source,
    pub frame_ms: u32,
    pub gain_db: f32,
    pub duration_s: Option<f64>,
    pub tone_clock_ppm: f64,
}
pub enum Source {
    Capture(String),
    Loopback(String),
    Program(String),
    Tone(f64),
}
pub struct RecvArgs {
    pub listen: String,
    pub sink: Sink,
    pub buffer_ms: f64,
    pub duration_s: Option<f64>,
}
pub enum Sink {
    Device(String),
    Wav(PathBuf),
    Null,
}

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-material/wsjtx-samples/210703_133430.wav");
const CODE: &str = "271828";
const PERIOD_MS: Ms = 15_000;
const PERIOD: usize = 180_000;

fn period_of(t: Ms) -> Ms {
    Mode::Ft8.period_of(t)
}

fn until(what: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(seconds), "waited too long for {what}");
        sleep(Duration::from_millis(2));
    }
}

struct Both {
    folder: PathBuf,
    radio: Arc<Board>,
    threads: Vec<std::thread::JoinHandle<()>>,
    ft8: Arc<Engine>,
    /// Armchair Copy, as ShackPatch knows it.
    ft8_id: String,
}

impl Both {
    /// Starts both, and lets Armchair Copy join with the code that ShackPatch shows.
    fn new(name: &str, port: u16, change: impl FnOnce(&mut Config, String)) -> Both {
        let folder = std::env::temp_dir().join(format!("armchaircopy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("out")).unwrap();
        let test = TestSettings {
            pretend_inputs: vec![PretendInput { name: "Radio".into(), level_db: -90.0, ..PretendInput::default() }],
            pretend_outputs: vec!["Transmitter".into()],
            code: Some(CODE.into()),
            record_to: Some(folder.join("out")),
            ..TestSettings::default()
        };
        let mut config = ShackConfig::default();
        (config.name, config.port, config.test) = (Some("RADIO-PC".into()), port, Some(test));
        let radio_id = config.network_id();
        let here = std::net::Ipv4Addr::LOCALHOST.into();
        let (radio, threads) = Board::start(folder.join("shackpatch.json"), config, here, None);
        radio.start_station("Test").unwrap();

        let path = folder.join("armchaircopy.json");
        let mut c = Config { call: "PA0BWL".into(), locator: "AA00aa".into(), ..Config::default() };
        change(&mut c, radio_id.clone());
        c.save(&path).unwrap();
        let ft8 = Engine::new(Options { config: path, test: true, test_port: port, exe: None, spot_server: None, wspr_server: None });
        ft8.run();
        let both = Both { folder, radio, threads, ft8, ft8_id: c.id };
        assert!(!both.view().is_member);
        both.radio.add_pc().unwrap();
        until("the code", 15, || !both.view().showing_code.is_empty());
        assert_eq!(both.view().showing_code, [(radio_id.clone(), "RADIO-PC".to_string())]);
        both.ft8.shackpatch().unwrap().join(&radio_id, "000000");
        until("the refusal of a wrong code", 15, || both.view().refused.is_some());
        both.ft8.shackpatch().unwrap().join(&radio_id, CODE);
        until("the link", 20, || both.view().pcs.iter().any(|p| p.linked));
        let seen = both.radio.link_view().members;
        assert!(seen.len() == 1 && seen[0].id == both.ft8_id && seen[0].name.starts_with("Armchair Copy on "));
        both
    }

    fn view(&self) -> View {
        self.ft8.shackpatch().unwrap().view()
    }

    fn end(self) -> PathBuf {
        self.ft8.shut_down();
        self.radio.shut_down(self.threads);
        self.folder
    }
}

fn sleep_until(t: Ms) {
    while now() < t {
        sleep(Duration::from_millis((t - now()).clamp(1, 5) as u64));
    }
}

/// A recording goes in at the point where ShackPatch has the sound of its cord ready for the network, and
/// comes out as messages in the list.
#[test]
fn both_ways_a_line_is_decoded() {
    let both = Both::new("receive", 47_311, |c, _| c.source = SourceKind::ShackPatch);
    let radio = ShackSource::Capture("Radio".into());
    both.radio.patch(radio.clone(), Dest::Pc(both.ft8_id.clone())).unwrap();
    let line = (both.ft8_id.clone(), radio.label());
    until("the cord", 10, || both.radio.sending.lock().unwrap().contains_key(&line));
    until("the line", 10, || both.view().taking.is_some());
    assert_eq!(both.view().lines().map(|(p, l)| (p.name.as_str(), l.name.as_str())).collect::<Vec<_>>(), [("RADIO-PC", "Radio")]);
    // ShackPatch's pretend input only knows tones, so the recording takes the place of it. The number of the
    // stream is told to the other side by ShackPatch, like any other.
    let stream = 0x5757_0001;
    both.radio.sending.lock().unwrap().insert(line, stream);

    let (sound, rate) = wav::read(Path::new(SAMPLE)).unwrap();
    let mut resampler = Resampler::new(rate, 48_000);
    let mut from = sound.into_iter();
    let sound: Vec<f32> = (0..15 * 48_000).map(|_| resampler.next(|| from.next().unwrap_or(0.0))).collect();
    let period = period_of(now() + 6000) + PERIOD_MS;
    let mut z = Packetizer::new(stream, 480, 0.0);
    let mut sent = 0;
    // The line of a radio is always there, so this one runs for a while before the period starts.
    const BEFORE: i64 = 500;
    let quiet = vec![0.0; BEFORE as usize * 480];
    for (i, piece) in quiet.chunks(480).chain(sound.chunks(480)).enumerate() {
        // The last sample of a piece exists when the piece is over.
        sleep_until(period + (i as Ms + 1 - BEFORE) * 10);
        piece.iter().for_each(|s| z.push(*s, |p| sent += both.radio.net.send_audio(&both.ft8_id, p) as u32));
    }
    assert_eq!(sent, 2000);
    let list = |both: &Both| -> Vec<String> {
        let s = both.ft8.lock();
        s.periods.iter().filter(|p| p.at == period).flat_map(|p| &p.heard).map(|h| format!("{:+.0} dB {:+.1} s  {}", h.snr, h.dt, h.text)).collect()
    };
    until("the messages", 20, || !list(&both).is_empty());
    let found = list(&both);
    println!("Through ShackPatch, period {}:\n{}", hms(period), found.join("\n"));
    // Ten milliseconds earlier or later already changes what this decoder makes of the two weakest, so the
    // comparison is with what it finds in the file at every start around here.
    let file = decoder_sound(Path::new(SAMPLE));
    let direct = |ms: usize| -> Vec<String> {
        let mut late = vec![0.0; ms * 12];
        late.extend(&file[..PERIOD - ms * 12]);
        best().decode(&late, &deep()).into_iter().map(|d| d.text).collect()
    };
    let around: Vec<Vec<String>> = (0..=6).map(|i| direct(i * 10)).collect();
    let texts: Vec<&str> = found.iter().map(|f| f.split_once("  ").unwrap().1).collect();
    let always = around[0].iter().filter(|t| around.iter().all(|a| a.contains(t)));
    let missing: Vec<_> = always.clone().filter(|t| !texts.contains(&t.as_str())).collect();
    assert!(always.count() >= 6 && missing.is_empty(), "lost on the way: {missing:?}");
    assert!(texts.iter().all(|t| around.iter().flatten().any(|a| a == t)), "made up on the way");
    let folder = both.end();
    std::fs::remove_dir_all(folder).unwrap();
}

fn deep() -> Ask {
    Ask { depth: armchaircopy::decoder::Depth::Deep, ..Ask::default() }
}

fn decoder_sound(path: &Path) -> Vec<f32> {
    let (sound, rate) = wav::read(path).unwrap();
    let mut sound = ToRate::new(rate).convert(sound);
    sound.resize(PERIOD, 0.0);
    sound
}

/// What Armchair Copy sends comes out at the transmitter of ShackPatch, but only while that is armed.
#[test]
fn both_ways_an_armed_transmitter_gets_our_messages() {
    let both = Both::new("send", 47_321, |c, radio| (c.send_to, c.send_pc, c.send_hz) = (SendTo::ShackPatch, Some(radio), 1234.0));
    let transmitter = Dest::Playback("Transmitter".into());
    both.radio.set_transmitter(&transmitter, true);
    until("our line", 10, || both.radio.link_view().members[0].lines.iter().any(|l| l.label == SENT_LINE));
    both.radio.patch(ShackSource::Line(both.ft8_id.clone(), SENT_LINE.into()), transmitter.clone()).unwrap();
    let recording = || std::fs::read_dir(both.folder.join("out")).unwrap().next().map(|f| f.unwrap().path());
    until("the output", 10, || recording().is_some());
    let (began, file) = (now(), recording().unwrap());
    assert!(both.radio.armed().is_empty());

    until("the link for sending", 10, || both.ft8.shackpatch().unwrap().can_send());
    // Off, so nothing goes out.
    both.ft8.lock().call_cq(now());
    assert!(!both.ft8.lock().switch.is_on());
    both.ft8.lock().set_sending(true, now());
    assert!(both.ft8.lock().switch.is_on());
    let next = |after: Ms| {
        let mut at = 0;
        until("a message to go out", 40, || {
            at = both.ft8.lock().on_air.as_ref().map_or(0, |a| Mode::Ft8.period_of(a.since));
            at > after
        });
        at
    };
    // Sending is on here, but the transmitter there is safe.
    let safe = next(0);
    sleep_until(safe + PERIOD_MS);
    assert!(both.radio.armed().is_empty(), "nothing here can arm it");
    both.radio.arm(&transmitter);
    assert_eq!(both.radio.armed().len(), 1);
    let armed = next(safe);
    sleep_until(armed + PERIOD_MS);
    // The third one is stopped halfway.
    let stopped = next(armed);
    sleep_until(stopped + 5000);
    both.ft8.lock().set_sending(false, now());
    sleep_until(stopped + PERIOD_MS);
    // Our program goes away, and the transmitter does not stay open for whoever comes back.
    both.ft8.shut_down();
    until("the transmitter to become safe", 20, || both.radio.armed().is_empty());
    let folder = both.end();

    let (sound, rate) = wav::read(&file).unwrap();
    assert_eq!(rate, 48_000);
    let part = |from: Ms, to: Ms| &sound[(from - began) as usize * 48..(to - began) as usize * 48];
    let loudest = |s: &[f32]| s.iter().fold(0f32, |m, s| m.max(s.abs()));
    assert_eq!(loudest(part(safe, safe + 14_500)), 0.0, "a safe transmitter stays silent");
    let mut sound_12 = ToRate::new(rate).convert(part(armed, armed + PERIOD_MS).to_vec());
    sound_12.resize(PERIOD, 0.0);
    let heard = best().decode(&sound_12, &deep());
    println!("At the transmitter, period {}: {heard:?}", hms(armed));
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].text, "CQ PA0BWL AA00");
    assert!((heard[0].hz - 1234.0).abs() < 1.0 && heard[0].dt.abs() < 0.15, "{heard:?}");
    let level = loudest(part(armed + 2000, armed + 10_000));
    assert!((level - 0.5).abs() < 0.01, "{level}");
    assert!(loudest(part(stopped + 4000, stopped + 4900)) > 0.4);
    assert_eq!(loudest(part(stopped + 5200, stopped + 14_000)), 0.0, "off means off, also halfway");
    std::fs::remove_dir_all(folder).unwrap();
}
