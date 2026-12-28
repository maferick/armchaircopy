//! Pictures of the screens with pretend data, drawn without a window: `armchaircopy --pictures <folder>`.
//!
//! The sound is made here, and really goes through the decoder and the waterfall. The call signs are the
//! ones that the published description of FT8 uses as examples.

use std::path::Path;

use anyhow::{Context as _, Result};
use eframe::egui::{Context, Pos2, RawInput, Rect, vec2};

use armchaircopy::config::{Colors, Config, Curve, Fall, Language, Look, SendTo, SourceKind};
use armchaircopy::contact::Heard;
use armchaircopy::decoder::{Ask, Decoder, Depth, RATE, best};
use armchaircopy::engine::{Engine, Options};
use armchaircopy::log::{Entry, Log};
use armchaircopy::sending::Output;
use armchaircopy::radio::hamlib::Model;
use armchaircopy::radio::{KeyBy, RadioSettings, Split};
use armchaircopy::sound::shackpatch::{LineId, Net, Pc, PcLine, Setup, Station, ToShackPatch, View as StationView};
use armchaircopy::mode::Mode;
use armchaircopy::time::{Ms, parse};
use armchaircopy::tones::sound_of;

use super::painter::Painter;
use super::settings::Page;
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

/// Says what the real one says, but opens no device.
struct Interface;

impl Output for Interface {
    fn name(&self) -> String {
        "Goes to \"USB Audio CODEC\" on this PC.".into()
    }

    fn send(&mut self, _: Ms, _: &str, _: Vec<f32>) -> Result<()> {
        Ok(())
    }
}

struct Studio {
    window: Window,
    decoder: Box<dyn Decoder>,
    noise: Noise,
    folder: std::path::PathBuf,
    language: Language,
    start: Ms,
}

impl Studio {
    fn new(folder: &Path, language: Language) -> Studio {
        // Never run, so it touches no sound and no network. The settings file is never written.
        let engine = Engine::new(Options { config: folder.join("no-such-settings.json"), test: true, test_port: 47_000, exe: None, spot_server: None });
        let start = parse("20261228", "140500").expect("a real time");
        let mut window = Window::new(engine);
        window.stopped_at = Some(start);
        window.welcome = false;
        let c = Config { locator: "AA00aa".into(), source: SourceKind::ShackPatch, look: Look::Dark, dial: 14_074_000, send_hz: 1560.0, language, ..Config::default() };
        window.engine.lock().follow(&c);
        window.engine.pretend(c);
        window.engine.lock().clock.server_says(start, 0.02);
        Studio { window, decoder: best(), noise: Noise(99), folder: folder.into(), language, start }
    }

    /// Puts one period of the band through the program. All stations are `off` seconds later than they should be.
    fn hear(&mut self, at: Ms, signals: &[Signal], off: f32) {
        let mut sound: Vec<f32> = (0..Mode::Ft8.samples()).map(|_| self.noise.next() * 0.01).collect();
        for (text, hz, snr, late) in signals {
            let volume = 0.01 * (2.0 * 10f32.powf(snr / 10.0) * 2500.0 / 6000.0).sqrt();
            let first = ((Mode::Ft8.starts_ms() as f32 / 1000.0 + late + off) * RATE as f32) as usize;
            let tones = sound_of(Mode::Ft8, text, *hz as f64, RATE).expect("a text that can be sent");
            sound[first..].iter_mut().zip(tones).for_each(|(s, t)| *s += t * volume);
        }
        let ask = Ask { mode: Mode::Ft8, depth: Depth::Deep, from_hz: 100.0, to_hz: 3000.0, me: "PA0BWL".into(), them: None };
        let heard: Vec<Heard> = self.decoder.decode(&sound, &ask).into_iter().map(Heard::new).collect();
        let mut s = self.window.engine.lock();
        for (i, piece) in sound.chunks(1200).enumerate() {
            s.waterfall.push(piece, at + (i as Ms + 1) * 100);
        }
        s.level_db = Some(-32.0);
        s.heard(at, heard, at + 14_300);
    }

    fn set(&self, c: Config) {
        let c = Config { language: self.language, ..c };
        self.window.engine.lock().follow(&c);
        self.window.engine.pretend(c);
    }

    fn picture(&mut self, name: &str) -> Result<()> {
        let ctx = Context::default();
        theme::apply(&ctx, self.window.engine.config().look, 1.0);
        self.window.fall = Default::default();
        let mut painter = Painter::default();
        let input = |time| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SIZE[0] as f32, SIZE[1] as f32))),
            time: Some(time),
            focused: true,
            ..RawInput::default()
        };
        // Some sizes are only known after the first frame.
        for i in 0..4 {
            let mut out = ctx.run_ui(input(i as f64), |ui| self.window.draw(ui));
            painter.update(&mut out);
        }
        let mut out = ctx.run_ui(input(5.0), |ui| self.window.draw(ui));
        painter.update(&mut out);
        let image = painter.draw(&ctx, out, SIZE, 1.0);
        let path = self.folder.join(format!("{name}{}.png", if self.language == Language::Dutch { "-dutch" } else { "" }));
        let file = std::fs::File::create(&path).with_context(|| format!("cannot write {}", path.display()))?;
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), SIZE[0] as u32, SIZE[1] as u32);
        png.set_color(png::ColorType::Rgb);
        let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
        png.write_header()?.write_image_data(&bytes)?;
        Ok(())
    }
}

/// Draws every screen, in two languages.
pub fn make(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    screens(folder, Language::English)?;
    screens(folder, Language::Dutch)
}

fn screens(folder: &Path, language: Language) -> Result<()> {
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
    let light = Config { look: Look::Light, ..s.window.engine.config() };
    s.set(light);
    s.picture("main-light")?;
    s.set(Config { look: Look::Dark, ..s.window.engine.config() });
    s.window.list = List::All;
    s.picture("all-messages")?;
    // The form for the log, and a line with the strength.
    s.window.list = List::Callers;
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
    s.window.draft.hamlib = Some("hamlib".into());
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
    s.window.draft.find.clear();
    s.window.page = Page::Sound;
    (s.window.draft.loaded, s.window.draft.pretend) = (
        false,
        Some(StationView { nearby: 1, showing_code: vec![("radio".into(), "RADIO-PC".into())], ..StationView::default() }),
    );
    s.picture("settings-join")?;
    let radio = RadioSettings { model: 3073, name: "Icom IC-7300".into(), port: "COM3".into(), key_by: KeyBy::Command, split: Split::Fake, ..RadioSettings::default() };
    s.window.engine.lock().output = Box::new(Interface);
    let c = Config { source: SourceKind::Device, device: "USB Audio CODEC".into(), send_to: SendTo::Device, play_device: "USB Audio CODEC".into(), radio, ..s.window.engine.config() };
    s.set(c);
    s.window.draft.pretend = Some(StationView::default());
    (s.window.draft.loaded, s.window.draft.hamlib) = (false, Some("hamlib".into()));
    s.window.page = Page::Radio;
    s.picture("settings-radio")?;

    // The first start: nothing is filled in yet.
    let mut s = Studio::new(folder, language);
    s.set(Config { look: Look::Dark, source: SourceKind::ShackPatch, ..Config::default() });
    s.window.welcome = true;
    s.window.draft.pretend = Some(StationView { nearby: 1, showing_code: vec![("radio".into(), "RADIO-PC".into())], ..StationView::default() });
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

    let mut s = Studio::new(folder, language);
    s.window.engine.lock().log = log();
    s.window.view = View::Log;
    s.picture("log")?;
    s.window.view = View::Guide;
    s.picture("guide")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::words::tests::all_missed;
    use super::*;

    #[test]
    fn every_screen_can_be_drawn() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-pictures-{}", std::process::id()));
        make(&folder).unwrap();
        let names = [
            "main",
            "main-light",
            "all-messages",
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
            "settings-join",
            "settings-radio",
            "first-start",
            "clock-warning",
            "contact-sending-off",
            "contact-sending-on",
            "log",
            "guide",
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
