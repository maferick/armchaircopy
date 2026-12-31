//! Pictures of the screens with pretend data, drawn without a window: `armchaircopy --pictures <folder>`.
//!
//! The sound is made here, and really goes through the decoder and the waterfall. The call signs are the
//! ones that the published description of FT8 uses as examples.

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

use armchaircopy::config::{Beacon, Colors, Config, Curve, Fall, Language, Look, SendTo, SourceKind};
use armchaircopy::contact::Heard;
use armchaircopy::contest::Activity;
use armchaircopy::decoder::{Ask, Decode, Decoder, Deeper, Depth, LookAgain, RATE, best};
use armchaircopy::engine::{Engine, Options};
use armchaircopy::station::Second;
use armchaircopy::history::{Attempt, History, Said};
use armchaircopy::log::{Entry, Log};
use armchaircopy::sending::Output;
use armchaircopy::radio::fetched::Hamlib;
use armchaircopy::radio::hamlib::Model;
use armchaircopy::radio::{KeyBy, RadioSettings, Split};
use armchaircopy::sound::bell::Bell;
use armchaircopy::sound::shackpatch::{LineId, Net, Pc, PcLine, Setup, Station, ToShackPatch, View as StationView};
use armchaircopy::mode::{Mode, Wide};
use armchaircopy::remote::guest::{Far, Found, Line, Steer, View as GuestView};
use armchaircopy::remote::host::{Line as Seen, View as HostView};
use armchaircopy::remote::picture::Around;
use armchaircopy::remote::{Remote, RemoteSettings};
use armchaircopy::station::Steered;
use armchaircopy::update::Looking;
use armchaircopy::time::{Ms, parse};
use armchaircopy::tones::sound_of;

use super::painter::Painter;
use super::settings::Page;
use super::remote::Pretend;
use super::{Extra, List, View, Window, theme};

const SIZE: [usize; 2] = [1240, 800];

/// Text, frequency, dB, seconds late.
type Signal = (&'static str, f32, f32, f32);

/// The same band every time, period by period.
const BAND: [&[Signal]; 4] = [
    &[
        ("CQ K1ABC FN42", 742.0, -9.0, 0.1),
        ("G4ABC W9XYZ -14", 1105.0, -12.0, 0.2),
        ("CQ DX GM4ABC IO85", 1893.0, 3.0, 0.1),
        ("KA1ABC G4ABC/P R-08", 2320.0, -15.0, 0.3),
        ("W9XYZ KA1ABC 73", 402.0, -2.0, 0.0),
    ],
    &[("W9XYZ G4ABC R-17", 1105.0, -8.0, 0.2), ("CQ PA3XYZ AA11", 2611.0, 6.0, 0.1), ("G4ABC/P KA1ABC RR73", 2320.0, -5.0, 0.1)],
    &[
        ("CQ K1ABC FN42", 742.0, -9.0, 0.1),
        ("G4ABC W9XYZ RR73", 1105.0, -11.0, 0.2),
        ("CQ DX GM4ABC IO85", 1893.0, 2.0, 0.1),
        ("PA3XYZ KA1ABC FN42", 2611.0, -13.0, 0.4),
    ],
    &[("W9XYZ G4ABC 73", 1105.0, -7.0, 0.2), ("KA1ABC PA3XYZ -11", 2611.0, 5.0, 0.1), ("CQ G4ABC/P IO91", 1402.0, -16.0, 0.0)],
];

/// What only the deep decode finds, in the first and the third period.
const WEAK: [&[Signal]; 2] = [
    &[("CQ G4ABC/P IO91", 1402.0, -21.8, 0.2), ("GM4ABC PA3XYZ AA11", 2150.0, -22.0, 0.1), ("CQ KA1ABC FN42", 2680.0, -22.0, 0.3)],
    &[("CQ G4ABC/P IO91", 1402.0, -21.8, 0.2), ("CQ KA1ABC FN42", 2680.0, -22.0, 0.3), ("PA3XYZ GM4ABC -20", 2150.0, -22.0, 0.1)],
];

/// The same band with more on it: before, between, and when K1ABC answers and JA1XYZ calls too.
const BUSY: [&[Signal]; 3] = [
    &[
        ("CQ K1ABC FN42", 742.0, -9.0, 0.1),
        ("G4ABC W9XYZ -14", 1105.0, -12.0, 0.2),
        ("CQ DX GM4ABC IO85", 1893.0, 3.0, 0.1),
        ("KA1ABC G4ABC/P R-08", 2320.0, -14.0, 0.3),
        ("CQ JA1XYZ PM95", 402.0, -16.0, 0.2),
        ("W9XYZ PA3XYZ AA11", 1402.0, -6.0, 0.0),
    ],
    &[
        ("W9XYZ G4ABC R-17", 1105.0, -8.0, 0.2),
        ("G4ABC/P KA1ABC RR73", 2320.0, -5.0, 0.1),
        ("CQ PA3XYZ AA11", 2611.0, 6.0, 0.1),
        ("JA1XYZ W9XYZ EN37", 1750.0, -12.0, 0.1),
        ("CQ G4ABC/P IO91", 620.0, -15.0, 0.3),
    ],
    &[
        ("PA0BWL K1ABC -13", 742.0, -9.0, 0.1),
        ("G4ABC W9XYZ RR73", 1105.0, -11.0, 0.2),
        ("CQ DX GM4ABC IO85", 1893.0, 2.0, 0.1),
        ("KA1ABC G4ABC/P 73", 2320.0, -13.0, 0.4),
        ("PA0BWL JA1XYZ PM95", 402.0, -16.0, 0.2),
        ("W9XYZ PA3XYZ -08", 1402.0, -6.0, 0.0),
    ],
];

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        // The sum of a few even numbers is close enough to real noise.
        (0..4)
            .map(|_| {
                self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (self.0 >> 8) as f32 / (1 << 24) as f32 - 0.5
            })
            .sum::<f32>()
            * 1.73
    }
}

/// Says what the real one says, but opens no device. Whether it can be heard on the air.
struct Interface(bool);

impl Output for Interface {
    fn name(&self) -> String {
        "Goes to \"USB Audio CODEC\" on this PC.".into()
    }

    fn on_air(&self) -> bool {
        self.0
    }

    fn send(&mut self, _: Ms, _: &str, _: Vec<f32>) -> Result<()> {
        Ok(())
    }
}

struct Studio {
    window: Window,
    decoder: Box<dyn Decoder>,
    deeper: Deeper,
    noise: Noise,
    folder: std::path::PathBuf,
    language: Language,
    start: Ms,
    /// The size of everything, for a look at all screens in another one.
    size: Option<f32>,
    /// A click before the picture is taken, for a menu that has to be open.
    click: Option<Pos2>,
    /// The mouse is here in the picture, and this is heard after it came there.
    meanwhile: Option<(Pos2, Ms, Vec<Heard>)>,
}

impl Studio {
    fn new((folder, size): (&Path, Option<f32>), language: Language) -> Studio {
        // Never run, so it touches no sound and no network. The settings file is never written.
        let engine = Engine::new(Options { config: folder.join("no-such-settings.json"), test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server: None });
        let start = parse("20261228", "140500").expect("a real time");
        engine.lock().history = History::default();
        let mut window = Window::new(engine);
        window.stopped_at = Some(start);
        window.welcome = false;
        let c = Config { call: "PA0BWL".into(), locator: "AA00aa".into(), source: SourceKind::ShackPatch, look: Look::Dark, dial: 14_074_000, send_hz: 1560.0, language, ..Config::default() };
        window.engine.lock().follow(&c);
        window.engine.pretend(c);
        window.engine.lock().clock.server_says(start, 0.12);
        Studio { window, decoder: best(), deeper: Deeper::new(), noise: Noise(99), folder: folder.into(), language, start, size, click: None, meanwhile: None }
    }

    /// Puts one period of the band through the program. All stations are `off` seconds later than they should be.
    fn hear(&mut self, at: Ms, signals: &[Signal], off: f32) {
        let mode = self.window.engine.config().mode;
        let mut sound: Vec<f32> = (0..mode.samples()).map(|_| self.noise.next() * 0.01).collect();
        for (text, hz, snr, late) in signals {
            let volume = 0.01 * (2.0 * 10f32.powf(snr / 10.0) * 2500.0 / 6000.0).sqrt();
            let first = ((mode.starts_ms() as f32 / 1000.0 + late + off) * RATE as f32) as usize;
            let tones = sound_of(mode, text, *hz as f64, RATE).expect("a text that can be sent");
            sound[first..].iter_mut().zip(tones).for_each(|(s, t)| *s += t * volume);
        }
        let deeper = self.window.engine.config().deeper;
        let ask = {
            let s = self.window.engine.lock();
            let special = s.set.rules.activity != Activity::Normal;
            let them = s.sequence.with().map(|w| w.call.clone());
            let from_hz = if mode == Mode::Wspr { 1400.0 } else { 100.0 };
            Ask { mode, depth: Depth::Deep, from_hz, to_hz: if mode == Mode::Wspr { 1600.0 } else { 3000.0 }, me: "PA0BWL".into(), them, special, deeper, ..Ask::default() }
        };
        let heard: Vec<Heard> = self.decoder.decode(&sound, &ask).into_iter().map(|d| Heard::in_mode(d, mode)).collect();
        let mut s = self.window.engine.lock();
        for (i, piece) in sound.chunks(1200).enumerate() {
            s.waterfall.push(piece, at + (i as Ms + 1) * 100);
        }
        s.level_db = Some(-32.0);
        s.heard(at, heard, at + mode.decode_at());
        if let Some(rest) = self.decoder.rest() {
            let (late, whole) = self.deeper.all(rest, &|| false);
            let new = s.heard_late(at, late.into_iter().map(|l| Heard::new(l.decode)).collect(), at + mode.decode_at() + 500);
            s.second = Some(Second { at, new, took: std::time::Duration::from_millis(1100), whole, out_of_time: false });
        }
    }

    fn set(&self, c: Config) {
        let c = Config { language: self.language, ..c };
        self.window.engine.lock().follow(&c);
        self.window.engine.pretend(c);
    }

    fn picture(&mut self, name: &str) -> Result<()> {
        let ctx = Context::default();
        // The window stays as large as it is, so at a smaller size there is more on it.
        let size = self.size.unwrap_or(self.window.engine.config().size);
        theme::apply(&ctx, self.window.engine.config().look, size);
        self.window.fall = Default::default();
        let mut painter = Painter::default();
        let input = |time| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIZE[0] as f32, SIZE[1] as f32) / size)),
            time: Some(time),
            focused: true,
            ..RawInput::default()
        };
        // Some sizes are only known after the first frame.
        for i in 0..4 {
            let mut out = ctx.run_ui(input(i as f64), |ui| self.window.draw(ui));
            painter.update(&mut out);
        }
        if let Some(pos) = self.click.take() {
            let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            for (i, event) in [Event::PointerMoved(pos), button(true), button(false), Event::PointerGone].into_iter().enumerate() {
                let mut out = ctx.run_ui(RawInput { events: vec![event], ..input(4.0 + 0.1 * i as f64) }, |ui| self.window.draw(ui));
                painter.update(&mut out);
            }
        }
        if let Some((pos, at, heard)) = self.meanwhile.take() {
            let mut out = ctx.run_ui(RawInput { events: vec![Event::PointerMoved(pos)], ..input(4.5) }, |ui| self.window.draw(ui));
            painter.update(&mut out);
            self.window.engine.lock().heard(at, heard, at + 14_000);
        }
        let mut out = ctx.run_ui(input(5.0), |ui| self.window.draw(ui));
        painter.update(&mut out);
        let mut out = ctx.run_ui(input(5.5), |ui| self.window.draw(ui));
        painter.update(&mut out);
        let image = painter.draw(&ctx, out, SIZE, size);
        let path = self.folder.join(format!("{name}{}.png", if self.language == Language::Dutch { "-dutch" } else { "" }));
        let file = std::fs::File::create(&path).with_context(|| format!("cannot write {}", path.display()))?;
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), SIZE[0] as u32, SIZE[1] as u32);
        png.set_color(png::ColorType::Rgb);
        let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
        png.write_header()?.write_image_data(&bytes)?;
        Ok(())
    }
}

impl Studio {
    /// A contact on a busier band, while a second station calls.
    fn busy_band(&mut self) -> Result<()> {
        let (t, period) = (self.start, Mode::Ft8.period_ms());
        let mut s = Studio::new((&self.folder, self.size), self.language);
        let ours = |s: &Studio, i: Ms| s.window.engine.lock().tick(t + i * period + 100);
        s.hear(t, BUSY[0], 0.0);
        s.hear(t + period, BUSY[1], 0.0);
        s.hear(t + 2 * period, BUSY[0], 0.0);
        {
            let mut st = s.window.engine.lock();
            st.set_sending(true, t);
            let h = st.periods[2].heard.iter().find(|h| h.text == "CQ K1ABC FN42").context("the decoder missed the CQ")?.clone();
            st.answer(t + 2 * period, &h, t + 3 * period - 500);
        }
        ours(&s, 3);
        s.hear(t + 3 * period, BUSY[1], 0.0);
        s.hear(t + 4 * period, BUSY[2], 0.0);
        ours(&s, 5);
        s.window.stopped_at = Some(t + 5 * period + 6000);
        s.picture("for-you")?;
        s.set(Config { size: super::settings::SIZES[0].0, ..s.window.engine.config() });
        s.picture("main-compact")?;

        // A station that is called while it is in contact with somebody else.
        let mut s = Studio::new((&self.folder, self.size), self.language);
        s.hear(t, BUSY[0], 0.0);
        {
            let mut st = s.window.engine.lock();
            st.set_sending(true, t);
            let h = st.periods[0].heard.iter().find(|h| h.text == "CQ K1ABC FN42").context("the decoder missed the CQ")?.clone();
            st.answer(t, &h, t + period - 500);
        }
        let works_another = [&[("W9XYZ K1ABC -12", 742.0, -9.0, 0.1)], &BUSY[2][1..]].concat();
        for i in [1, 3, 5] {
            s.window.engine.lock().tick(t + i * period + 100);
            s.hear(t + i * period, BUSY[1], 0.0);
            s.hear(t + (i + 1) * period, &works_another, 0.0);
        }
        s.window.engine.lock().tick(t + 7 * period + 100);
        s.window.stopped_at = Some(t + 7 * period + 6000);
        s.picture("calling-on")
    }
}

/// Draws every screen, in two languages.
pub fn make(folder: &Path, size: Option<f32>) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    screens((folder, size), Language::English)?;
    screens((folder, size), Language::Dutch)
}

fn screens(folder: (&Path, Option<f32>), language: Language) -> Result<()> {
    let past = |call: &str, grid: &str, band: &str, day: &str, clock: &str, sent: &str, received: &str| Entry {
        call: call.into(),
        grid: Some(grid.into()),
        sent: sent.into(),
        received: received.into(),
        band: band.into(),
        mode: "FT8".into(),
        began: parse(day, clock).unwrap_or_default(),
        ended: parse(day, clock).unwrap_or_default() + 75_000,
        ..Entry::default()
    };
    let log = || {
        Log::in_memory(vec![
            past("G4ABC", "IO91", "20m", "20261226", "190115", "-07", "-12"),
            past("PA3XYZ", "AA11", "80m", "20261226", "201530", "+04", "+08"),
            past("W9XYZ", "EN37", "20m", "20261227", "143000", "-16", "-19"),
            past("GM4ABC", "IO85", "20m", "20261227", "150245", "-03", "-10"),
            past("KA1ABC", "FN42", "30m", "20261228", "080715", "-11", "-05"),
        ])
    };

    // The band, with a message for this station.
    let mut s = Studio::new(folder, language);
    let t = s.start;
    s.window.engine.lock().log = log();
    s.window.engine.lock().compare_again();
    for (i, signals) in BAND.iter().enumerate() {
        s.hear(t + i as Ms * Mode::Ft8.period_ms(), signals, 0.0);
    }
    let last = [&BAND[0][..1], &[("PA0BWL W9XYZ EN37", 1560.0, -11.0, 0.1)], &BAND[0][2..]].concat();
    s.hear(t + 4 * Mode::Ft8.period_ms(), &last, 0.0);
    s.window.stopped_at = Some(t + 5 * Mode::Ft8.period_ms() + 1700);
    s.picture("main")?;
    // Scotland calls for stations far away.
    let far = s.window.engine.lock().periods.iter().rev().find_map(|p| Some((p.at, p.heard.iter().find(|h| h.text == "CQ DX GM4ABC IO85")?.clone()))).context("nobody calls DX")?;
    let was = s.window.selected.take();
    ensure!(s.window.asks_first(far.0, &far.1), "there is no question");
    s.picture("cq-for-others")?;
    (s.window.selected, s.window.asking) = (was, None);
    // The mouse is over the list, so what comes in waits.
    let heard = |text: &str, snr| Heard::new(Decode { text: text.into(), dt: 0.1, hz: 1700.0, snr });
    s.meanwhile = Some((pos2(300.0, 480.0), t + 5 * Mode::Ft8.period_ms(), vec![heard("CQ JA1XYZ PM95", -7.0), heard("PA0BWL KA1ABC FN42", -12.0)]));
    s.window.stopped_at = Some(t + 6 * Mode::Ft8.period_ms() + 1700);
    s.picture("list-holds")?;
    s.window.engine.lock().periods.pop_back();
    s.window.stopped_at = Some(t + 5 * Mode::Ft8.period_ms() + 1700);
    s.window.held = None;
    let light = Config { look: Look::Light, ..s.window.engine.config() };
    s.set(light);
    s.picture("main-light")?;
    s.set(Config { look: Look::Dark, ..s.window.engine.config() });
    s.window.list = List::Callers;
    s.picture("calling-now")?;
    // Whom this station worked and tried, with one of them open.
    {
        let mut station = s.window.engine.lock();
        let mode = Mode::Ft8.period_ms();
        let mut tried = |call: &str, ago: Ms, times, received, busy: Option<&str>| {
            let at = Mode::Ft8.period_of(t - ago * 60_000);
            let mut a = Attempt { times, received, answered: received.is_some(), busy_with: busy.map(Into::into), ..Attempt::new(call, "20m", "FT8", at) };
            if received.is_some() {
                let said = [(false, format!("CQ {call} FN42")), (true, format!("{call} PA0BWL AA00")), (false, format!("PA0BWL {call} -18")), (true, format!("{call} PA0BWL R-09")), (true, format!("{call} PA0BWL R-09"))];
                let when = [0, 1, 2, 3, 5];
                a.messages = said.into_iter().zip(when).map(|((ours, text), n)| Said { at: at + n * mode, ours, text }).collect();
            }
            station.history.add(a)
        };
        tried("JA1XYZ", 190, 6, None, None)?;
        tried("G4ABC/P", 24, 2, None, Some("KA1ABC"))?;
        tried("K1ABC", 6, 3, Some(-18), None)?;
    }
    s.window.list = List::Contacts;
    // The first line.
    s.click = Some(pos2(300.0, 412.0));
    let was = s.window.selected.clone();
    s.picture("contacts")?;
    s.window.selected = was;
    s.window.list = List::Callers;
    let c = s.window.engine.config();
    s.set(Config { updates: Looking { newest: Some("9.9.9".into()), ..Looking::default() }, ..c.clone() });
    s.picture("new-version")?;
    s.window.view = View::Settings;
    s.window.draft.find = "newer version".into();
    s.picture("settings-new-version")?;
    s.window.view = View::Main;
    s.window.draft.find.clear();
    s.set(c);
    s.window.list = List::All;
    // The same evening with the deep decode.
    let mut d = Studio::new(folder, language);
    d.window.engine.lock().log = log();
    d.window.engine.lock().compare_again();
    d.set(Config { deeper: true, ..d.window.engine.config() });
    for i in [1, 2, 3, 4] {
        let weak = if i % 2 == 0 { WEAK[i / 2 - 1] } else { &[] };
        d.hear(t + i as Ms * Mode::Ft8.period_ms(), &[BAND[i % 4], weak].concat(), 0.0);
    }
    d.window.stopped_at = Some(t + 5 * Mode::Ft8.period_ms() + 1700);
    d.picture("deep-messages")?;
    d.window.view = View::Settings;
    d.window.draft.find = "late messages".into();
    d.picture("deep-setting")?;
    // The form for the log, and a line with the strength.
    let c = s.window.engine.config();
    s.set(Config { fall: Fall { curve: Curve::Average, colors: Colors::Fire, seconds: 60, ..Fall::default() }, ..c });
    let now = s.window.now();
    let e = Entry { power: "50".into(), ended: now - 5000, ..past("GM4ABC", "IO85", "20m", "20261228", "140530", "+03", "-07") };
    s.window.engine.lock().to_log = Some(e);
    s.window.extra = Some(Extra::Text);
    s.window.typed = "TNX 73 GL".into();
    s.picture("log-form")?;

    // Settings, just joined to a ShackPatch station.
    let mut s = Studio::new(folder, language);
    let line = |label: &str, name: &str, color, level_db| PcLine { label: label.into(), name: name.into(), color: Some(color), level_db };
    let lines = vec![line("a", "Radio receive", 1, -30.0), line("b", "Web receiver", 2, -48.0)];
    let radio_pc = Pc { id: "radio".into(), name: "RADIO-PC".into(), linked: true, lines };
    s.window.view = View::Settings;
    let model = |id, name: &str| Model { id, name: name.into() };
    s.window.draft.hamlib = Some(Hamlib::Whole("hamlib".into()));
    s.window.draft.models = vec![model(3073, "Icom IC-7300"), model(1035, "Yaesu FT-991")];
    s.window.draft.pretend = Some(StationView {
        is_member: true,
        pcs: vec![radio_pc],
        taking: Some(LineId { pc: "radio".into(), label: "a".into() }),
        ..StationView::default()
    });
    let c = Config { send_to: SendTo::ShackPatch, send_pc: Some("radio".into()), ..s.window.engine.config() };
    s.set(c);
    // Made but not started, so it uses no network.
    let setup = Setup { id: "ft8".into(), name: "Armchair Copy".into(), member: None, line: None, send_to: None };
    s.window.engine.lock().output = Box::new(ToShackPatch(Station::new(setup, Net::inside(47_000))));
    s.window.engine.lock().level_db = Some(-32.0);
    s.window.page = Page::Sound;
    s.picture("settings")?;
    s.window.draft.loaded = false;
    s.window.page = Page::Sending;
    s.picture("settings-sending")?;
    for (page, name) in [
        (Page::Station, "settings-station"),
        (Page::Contacts, "settings-contacts"),
        (Page::Frequencies, "settings-frequencies"),
        (Page::Log, "settings-log"),
        (Page::Colours, "settings-new"),
        (Page::Programs, "settings-programs"),
        (Page::Look, "settings-look"),
        (Page::Program, "settings-keys"),
    ] {
        s.window.page = page;
        s.picture(name)?;
    }
    s.window.draft.find = "watchdog".into();
    s.picture("settings-search")?;
    s.window.draft.find = "bell".into();
    s.picture("settings-bell")?;
    s.window.draft.find.clear();
    s.window.page = Page::Sound;
    (s.window.draft.loaded, s.window.draft.pretend) = (
        false,
        Some(StationView { nearby: 1, showing_code: vec![("radio".into(), "RADIO-PC".into())], ..StationView::default() }),
    );
    s.picture("settings-join")?;
    let radio = RadioSettings { model: 3073, name: "Icom IC-7300".into(), port: "COM3".into(), key_by: KeyBy::Command, split: Split::Fake, ..RadioSettings::default() };
    s.window.engine.lock().output = Box::new(Interface(false));
    let c = Config { source: SourceKind::Device, device: "USB Audio CODEC".into(), send_to: SendTo::Device, play_device: "USB Audio CODEC".into(), radio, ..s.window.engine.config() };
    s.set(c);
    s.window.draft.pretend = Some(StationView::default());
    (s.window.draft.loaded, s.window.draft.hamlib) = (false, Some(Hamlib::Whole("hamlib".into())));
    s.window.page = Page::Radio;
    s.picture("settings-radio")?;
    // And without Hamlib.
    s.window.draft.hamlib = Some(Hamlib::Missing);
    s.picture("settings-hamlib")?;
    // The user wants the sound of a caller on the interface of the radio.
    let c = s.window.engine.config();
    s.set(Config { bell: Bell { on: true, device: "USB Audio CODEC".into(), ..Bell::default() }, ..c });
    s.window.draft.find = "bell".into();
    s.picture("settings-bell-silent")?;

    // The first start: nothing is filled in yet.
    let mut s = Studio::new(folder, language);
    s.set(Config { look: Look::Dark, source: SourceKind::ShackPatch, ..Config::default() });
    s.window.welcome = true;
    s.window.draft.pretend = Some(StationView { nearby: 1, showing_code: vec![("radio".into(), "RADIO-PC".into())], ..StationView::default() });
    s.window.draft.hamlib = Some(Hamlib::Missing);
    s.picture("first-start")?;

    // Every station seems late by the same time: this PC is fast.
    let mut s = Studio::new(folder, language);
    s.window.engine.lock().clock.clear();
    for (i, signals) in BAND.iter().enumerate() {
        s.hear(t + i as Ms * Mode::Ft8.period_ms(), signals, 1.4);
    }
    s.window.stopped_at = Some(t + 4 * Mode::Ft8.period_ms() + 2200);
    s.picture("clock-warning")?;

    // Halfway a contact. Sending was on, and was switched off just now.
    let mut s = Studio::new(folder, language);
    s.hear(t, BAND[0], 0.0);
    {
        let mut st = s.window.engine.lock();
        st.set_sending(true, t);
        let h = st.periods[0].heard.iter().find(|h| h.text == "CQ K1ABC FN42").context("the decoder missed the CQ")?.clone();
        st.answer(t, &h, t + 14_500);
        st.tick(t + Mode::Ft8.period_ms() + 100);
    }
    s.hear(t + Mode::Ft8.period_ms(), BAND[1], 0.0);
    s.hear(t + 2 * Mode::Ft8.period_ms(), &[&BAND[2][1..], &[("PA0BWL K1ABC -13", 742.0, -9.0, 0.1)]].concat(), 0.0);
    s.window.stopped_at = Some(t + 2 * Mode::Ft8.period_ms() + 14_600);
    s.window.engine.lock().set_sending(false, t);
    s.picture("contact-sending-off")?;
    {
        let mut st = s.window.engine.lock();
        st.set_sending(true, t + 3 * Mode::Ft8.period_ms() - 100);
        st.tick(t + 3 * Mode::Ft8.period_ms() + 100);
    }
    s.window.stopped_at = Some(t + 3 * Mode::Ft8.period_ms() + 6000);
    s.picture("contact-sending-on")?;
    s.busy_band()?;

    // An expedition that answers several stations at once, seen from both sides.
    let period = Mode::Ft8.period_ms();
    let away = |activity| {
        let s = Studio::new(folder, language);
        let mut c = Config { dial: 14_095_000, ..s.window.engine.config() };
        c.rules.activity = activity;
        s.set(c);
        s
    };
    let mut s = away(Activity::Hound);
    s.hear(t, &[("CQ KH1/KH7Z", 420.0, -9.0, 0.1), ("K1ABC RR73; W9XYZ <KH1/KH7Z> -08", 360.0, -8.0, 0.1)], 0.0);
    s.window.engine.lock().answer(t, &Heard::new(Decode { text: "CQ KH1/KH7Z".into(), dt: 0.1, hz: 420.0, snr: -9.0 }), t + 14_500);
    s.window.engine.lock().set_sending(true, t + 14_600);
    s.window.engine.lock().tick(t + period + 100);
    s.hear(t + period, &[("KH7Z K1ABC FN42", 1310.0, -12.0, 0.1), ("KH7Z G4ABC IO91", 2130.0, -6.0, 0.1)], 0.0);
    s.hear(t + 2 * period, &[("W9XYZ RR73; PA0BWL <KH1/KH7Z> -14", 360.0, -8.0, 0.1), ("G4ABC KH7Z -11", 420.0, -9.0, 0.1), ("KH7Z.314159", 480.0, -9.0, 0.1)], 0.0);
    s.window.engine.lock().proof = Some((t + 2 * period, "KH7Z".into(), Some(true)));
    s.window.engine.lock().tick(t + 3 * period + 100);
    s.window.stopped_at = Some(t + 3 * period + 5000);
    s.picture("expedition-call")?;
    let mut s = away(Activity::Fox);
    s.window.engine.lock().log = Log::in_memory(vec![]);
    s.window.engine.lock().call_cq(t - 1);
    s.window.engine.lock().set_sending(true, t);
    let calls = [
        ("PA0BWL K1ABC FN42", 1240.0, -9.0, 0.1),
        ("PA0BWL W9XYZ EN37", 1420.0, -14.0, 0.1),
        ("PA0BWL G4ABC IO91", 1610.0, 1.0, 0.1),
        ("PA0BWL JA1XYZ PM95", 1830.0, -17.0, 0.1),
        ("PA0BWL GM4ABC IO85", 2010.0, -3.0, 0.1),
        ("PA0BWL KA1ABC FN42", 2260.0, -11.0, 0.1),
        ("PA0BWL PA3XYZ AA11", 2520.0, 4.0, 0.1),
    ];
    for i in 0..3 {
        s.window.engine.lock().tick(t + 2 * i * period + 100);
        let answers = [("PA0BWL PA3XYZ R-02", 2520.0, 4.0, 0.1), ("PA0BWL G4ABC R-07", 1610.0, 1.0, 0.1)];
        s.hear(t + (2 * i + 1) * period, &if i == 1 { [&calls[..2], &answers, &calls[3..6]].concat() } else { calls.to_vec() }, 0.0);
        s.window.engine.lock().fox_pick([4, 1, 0][i as usize], t + (2 * i + 1) * period + 14_500);
    }
    s.window.stopped_at = Some(t + 5 * period + 14_600);
    s.picture("expedition-be")?;

    // A contact in a slow mode, and WSPR.
    let slow = |mode| {
        let s = Studio::new(folder, language);
        let mut c = s.window.engine.config();
        c.set_mode(mode);
        c.send_hz = 1560.0;
        s.set(c);
        s.window.engine.lock().log = log();
        s.window.engine.lock().compare_again();
        s
    };
    let mode = Mode::Jt65(Wide::A);
    let (mut s, period) = (slow(mode), mode.period_ms());
    s.hear(t, &[("CQ K1ABC FN42", 742.0, -19.0, 0.1), ("G4ABC W9XYZ -14", 1105.0, -12.0, 0.2), ("CQ DX GM4ABC IO85", 1893.0, -7.0, 0.1)], 0.0);
    {
        let mut st = s.window.engine.lock();
        st.set_sending(true, t);
        let h = st.periods[0].heard.iter().find(|h| h.text == "CQ K1ABC FN42").context("the decoder missed the CQ")?.clone();
        st.answer(t, &h, t + 53_500);
        st.tick(t + period + 100);
    }
    s.hear(t + period, &[("W9XYZ G4ABC R-17", 1105.0, -8.0, 0.2)], 0.0);
    s.hear(t + 2 * period, &[("PA0BWL K1ABC -13", 742.0, -20.0, 0.1), ("G4ABC W9XYZ RRR", 1105.0, -11.0, 0.2), ("CQ DX GM4ABC IO85", 1893.0, -7.0, 0.1)], 0.0);
    s.window.engine.lock().tick(t + 3 * period + 100);
    s.window.stopped_at = Some(t + 3 * period + 21_000);
    s.picture("jt65")?;
    s.click = Some(pos2(294.0, 29.0));
    s.picture("slow-modes")?;
    let (mut s, period) = (slow(Mode::Wspr), Mode::Wspr.period_ms());
    let c = s.window.engine.config();
    s.set(Config { beacon: Beacon { report: true, ..Beacon::default() }, ..c });
    for (i, signals) in [
        &[("K1ABC FN42 37", 1431.0, -24.0, 0.3), ("G4ABC IO91 23", 1466.0, -11.0, 0.1), ("W9XYZ EN37 30", 1537.0, -21.0, 0.2)][..],
        &[("GM4ABC IO85 37", 1512.0, -5.0, 0.1), ("JA1XYZ PM95 40", 1574.0, -26.0, 0.4)],
        &[("K1ABC FN42 37", 1431.0, -23.0, 0.3), ("KA1ABC FN42 33", 1492.0, -18.0, 0.0), ("G4ABC IO91 23", 1466.0, -12.0, 0.1), ("W9XYZ EN37 30", 1537.0, -22.0, 0.2)],
    ]
    .into_iter()
    .enumerate()
    {
        s.hear(t - 60_000 + i as Ms * period, signals, 0.0);
    }
    let now = t - 60_000 + 3 * period + 4000;
    s.window.stopped_at = Some(now);
    s.window.engine.lock().set_sending(true, now);
    s.picture("wspr")?;
    s.window.view = View::Settings;
    s.window.draft.pretend = Some(StationView::default());
    s.window.draft.find = "wspr".into();
    s.picture("settings-wspr")?;

    // A contest, with its score above the log.
    let mut s = Studio::new(folder, language);
    let mut c = s.window.engine.config();
    c.rules.activity = Activity::Roundup;
    s.set(c);
    let exchange = [("K1ABC", "FN42", "579 MA"), ("W9XYZ", "EN37", "559 WI"), ("G4ABC", "IO91", "579 0013"), ("GM4ABC", "IO85", "569 0007"), ("KA1ABC", "FN42", "559 MA"), ("K1ABC", "FN42", "579 MA")];
    let all = exchange.iter().enumerate().map(|(i, (call, grid, got))| {
        let began = t - (exchange.len() - i) as Ms * 11 * 60_000;
        let band = if i == 5 { "40m" } else { "20m" };
        Entry { exchange_sent: format!("569 {:04}", i + 1), exchange_received: got.to_string(), activity: Activity::Roundup.name().into(), began, ended: began + 60_000, ..past(call, grid, band, "20261228", "120000", "", "") }
    });
    s.window.engine.lock().log = Log::in_memory(all.collect());
    s.window.engine.lock().compare_again();
    s.window.view = View::Log;
    s.picture("contest")?;
    s.window.view = View::Settings;
    s.window.draft.pretend = Some(StationView::default());
    s.window.page = Page::Special;
    s.picture("settings-contest")?;

    let mut s = Studio::new(folder, language);
    s.window.engine.lock().log = log();
    s.window.view = View::Log;
    s.picture("log")?;
    s.window.view = View::Guide;
    s.picture("guide")?;

    // Remote control: the station PC, and the laptop that steers it.
    let addresses = vec![([192, 168, 1, 20].into(), false), ([10, 8, 0, 2].into(), true)];
    let laptop = Remote { id: "laptop".into(), name: "LAPTOP".into(), ..Remote::default() };
    let radio_pc = Remote { id: "radio".into(), name: "RADIO-PC".into(), ..Remote::default() };
    let mut s = Studio::new(folder, language);
    s.window.stopped_at = Some(t + 5 * Mode::Ft8.period_ms() + 1700);
    let allowed = RemoteSettings { allow: true, may_send: true, remotes: vec![laptop], ..RemoteSettings::default() };
    s.set(Config { remote: allowed, ..s.window.engine.config() });
    (s.window.view, s.window.page) = (View::Settings, Page::Remote);
    s.window.draft.pretend = Some(StationView::default());
    let host = HostView { code: Some(("483920".into(), 118)), lines: vec![("laptop".into(), Seen::Good)], ..HostView::default() };
    s.window.draft.remote = Some(Pretend { host, addresses, ..Pretend::default() });
    s.picture("remote-allow")?;
    let mut s = Studio::new(folder, language);
    s.window.stopped_at = Some(t + 5 * Mode::Ft8.period_ms() + 1700);
    s.set(Config { remote: RemoteSettings { station: Some(radio_pc), ..RemoteSettings::default() }, ..s.window.engine.config() });
    (s.window.view, s.window.page) = (View::Settings, Page::Remote);
    let found = Found { id: "radio".into(), name: "RADIO-PC".into(), version: env!("CARGO_PKG_VERSION").into(), adding: true, address: ([192, 168, 1, 20], 47_040).into(), typed: false, at: 0 };
    let guest = GuestView { found: vec![found], there: true, ..GuestView::default() };
    s.window.draft.remote = Some(Pretend { guest, ..Pretend::default() });
    (s.window.draft.loaded, s.window.draft.remote_code) = (true, "483920".into());
    s.picture("remote-join")?;

    let mut s = Studio::new(folder, language);
    s.window.engine.lock().log = log();
    s.window.engine.lock().compare_again();
    for (i, signals) in BAND.iter().enumerate() {
        s.hear(t + i as Ms * Mode::Ft8.period_ms(), signals, 0.0);
    }
    s.hear(t + 4 * Mode::Ft8.period_ms(), &last, 0.0);
    let now = t + 5 * Mode::Ft8.period_ms() + 1700;
    s.window.stopped_at = Some(now);
    s.window.list = List::All;
    s.window.engine.lock().set_sending(true, now);
    s.window.engine.lock().output = Box::new(Interface(true));
    s.window.engine.lock().steered = Some(Steered { name: "LAPTOP".into(), turn: 1, heard: now, limit_ms: 15_000 });
    s.window.engine.lock().sending_by = Some("LAPTOP".into());
    s.picture("remote-steered")?;
    // The same screen on the laptop.
    let own = s.window.own.clone();
    let mirror = Engine::mirror(&own);
    mirror.pretend(own.config());
    std::mem::swap(&mut *mirror.lock(), &mut *own.lock());
    {
        let mut m = mirror.lock();
        (m.steered, m.sending_by) = (None, None);
        m.output = Box::new(Far { name: "Goes to the radio on RADIO-PC.".into(), on_air: true });
    }
    let around = Around { on_air: true, listening: true, ..Around::default() };
    let steer = Steer { name: "RADIO-PC".into(), line: Line::Good, now, seen: now, stopping: Default::default(), starting: false, may_send: true, silence_s: 15 };
    own.guest.pretend(mirror.clone(), steer.clone(), around.clone());
    s.picture("remote-steering")?;
    (s.window.view, s.window.page) = (View::Settings, Page::Sound);
    s.window.draft.pretend = Some(StationView::default());
    s.picture("remote-settings")?;
    s.window.view = View::Main;
    own.guest.pretend(mirror.clone(), Steer { line: Line::Slow(2000), ..steer.clone() }, around.clone());
    s.picture("remote-slow-line")?;
    own.guest.pretend(mirror, Steer { line: Line::Lost(6000), seen: now - 6000, ..steer }, around);
    s.picture("remote-no-line")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::words::tests::all_missed;
    use super::*;

    #[test]
    fn every_screen_can_be_drawn() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-pictures-{}", std::process::id()));
        make(&folder, None).unwrap();
        let names = [
            "main",
            "main-light",
            "list-holds",
            "cq-for-others",
            "calling-now",
            "contacts",
            "new-version",
            "settings-new-version",
            "deep-messages",
            "deep-setting",
            "log-form",
            "settings",
            "settings-sending",
            "settings-station",
            "settings-contacts",
            "settings-frequencies",
            "settings-log",
            "settings-new",
            "settings-programs",
            "settings-look",
            "settings-keys",
            "settings-search",
            "settings-bell",
            "settings-join",
            "settings-radio",
            "settings-hamlib",
            "settings-bell-silent",
            "first-start",
            "clock-warning",
            "contact-sending-off",
            "contact-sending-on",
            "for-you",
            "main-compact",
            "calling-on",
            "log",
            "guide",
            "expedition-call",
            "expedition-be",
            "contest",
            "jt65",
            "slow-modes",
            "wspr",
            "settings-wspr",
            "settings-contest",
            "remote-allow",
            "remote-join",
            "remote-steering",
            "remote-settings",
            "remote-steered",
            "remote-no-line",
            "remote-slow-line",
        ];
        for n in names.iter().flat_map(|n| [n.to_string(), format!("{n}-dutch")]) {
            assert!(std::fs::metadata(folder.join(format!("{n}.png"))).unwrap().len() > 20_000, "{n}");
        }
        // Nothing on the Dutch screens is English, apart from names, messages and signs.
        let names_only = |t: &String| ["United States", "England", "Scotland", "Netherlands", "Radio receive", "Web receiver"].contains(&t.as_str()) || !t.split(' ').any(|w| w.len() > 2 && w.bytes().all(|b| b.is_ascii_lowercase()));
        let missed: Vec<String> = all_missed().into_iter().filter(|t| !names_only(t)).collect();
        assert!(missed.is_empty(), "{missed:#?}");
        // Drawing pictures leaves no settings or log behind.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2 * names.len());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
