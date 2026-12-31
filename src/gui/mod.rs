//! The window.

mod callers;
mod contact;
mod directed;
mod emblem;
mod files;
mod fit;
mod foot;
mod for_you;
mod guide;
mod heard;
mod hold;
mod logbook;
mod menu;
pub mod measure;
mod pace;
mod past;
mod painter;
pub mod pictures;
mod remote;
mod settings;
mod slow;
mod special;
mod theme;
mod update;
mod waterfall;
mod welcome;
mod words;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use anyhow::{Result, anyhow};
use eframe::egui::{self, Align, Color32, Label, Layout, RichText, Stroke, Ui, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::callers::{Caller, callers, is_here};
use armchaircopy::config::{Config, List, SourceKind};
use armchaircopy::contact::Heard;
use armchaircopy::contest::Activity;
use armchaircopy::engine::{Engine, Options};
use armchaircopy::message::is_whole_call;
use armchaircopy::mode::Mode;
use armchaircopy::places::{self, is_unusual, read_short};
use armchaircopy::remote::act::Act;
use armchaircopy::remote::guest::Steer;
use armchaircopy::station::Station;
use armchaircopy::time::{self, Ms};
use armchaircopy::update::HandOver;
use armchaircopy::update::release::TRIAL;
use fit::Top;
use foot::Light;
use settings::Page;
use theme::*;
use words::{rich, tr};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Main,
    Settings,
    Log,
    Guide,
}

/// The small fields under the contact, that are only there when somebody asks for them.
#[derive(Clone, Copy, PartialEq)]
enum Extra {
    Text,
    Call,
}

type Work = Box<dyn FnOnce(&Arc<Engine>, Ms)>;

/// What the user did. Done after the screen is drawn, because drawing keeps the station locked.
enum Do {
    /// Unless its CQ is for others: then there is a question first.
    Answer(Ms, Heard),
    Anyway(Ms, Heard),
    /// Here, or at the station that this PC steers.
    Act(Act),
    Change(Box<dyn FnOnce(&mut Config)>),
    Play(Vec<PathBuf>),
    Engine(Work),
}

pub struct Window {
    /// The program, or the screen of the station that this PC steers.
    engine: Arc<Engine>,
    /// The program on this PC.
    own: Arc<Engine>,
    /// How it goes with steering, on this screen.
    steer: Option<Steer>,
    view: View,
    page: Page,
    /// The message that was clicked, and its period.
    selected: Option<(Ms, Heard)>,
    /// This station calls others, and the user has to say whether they answer it anyway.
    asking: Option<String>,
    before: Option<contact::Before>,
    list: List,
    /// The keys up and down in a list of messages: so many further. Done when that list is drawn.
    walk: i32,
    /// The line that was clicked in "For you". Its station can be gone from the lists.
    from_line: Option<(Ms, Heard)>,
    /// The choice that was there a moment ago, and the period in which it was made.
    chosen: Option<((Ms, String), Ms)>,
    /// So many contacts had begun a moment ago.
    begun: u64,
    /// The last line there on the last screen.
    newest_line: Option<(Ms, u64)>,
    /// How high the waterfall is while the mouse pulls at it.
    pull: Option<f32>,
    /// The last period on the last screen.
    newest: Option<Ms>,
    /// Whether this station was an expedition on the last screen.
    was_fox: bool,
    only_cq: bool,
    /// Only who has something new for the user, or calls them.
    only_new: bool,
    /// Where the list was on the last screen, and the list as the mouse holds it.
    list_at: Option<egui::Rect>,
    held: Option<hold::Held>,
    /// How many callers that leaves out.
    left_out: usize,
    /// The first start: three questions instead of the main screen.
    welcome: bool,
    draft: settings::Draft,
    fall: waterfall::Texture,
    past: past::Past,
    todo: Vec<Do>,
    /// Where the right button was used in the waterfall.
    clicked_hz: f32,
    extra: Option<Extra>,
    typed: String,
    /// A frequency being typed.
    frequency: String,
    /// The contact in the form for the log.
    form: Option<contact::Form>,
    /// The file that the user picks in a window of Windows.
    picking: Option<(files::Pick, Receiver<Option<PathBuf>>)>,
    /// A first click on something that cannot be undone. The second one does it.
    sure: Option<&'static str>,
    /// For pictures: the time stands still.
    stopped_at: Option<Ms>,
    pace: pace::Pace,
    /// How often it was drawn, up to a few times.
    turns: u8,
}

/// A bar across the window.
fn notice<R>(ui: &mut Ui, show: impl FnOnce(&mut Ui) -> R) {
    let c = pal(ui.ctx());
    egui::Frame::new()
        .fill(c.notice)
        .stroke(Stroke::new(1.0, c.notice_edge))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            show(ui)
        });
}

/// A line with a text field in it. The words before it stand at the same height.
fn field_line<R>(ui: &mut Ui, show: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal(show).inner
    })
    .inner
}

fn small(ui: &mut Ui, text: impl AsRef<str>, color: Color32) {
    ui.add(Label::new(rich(text).font(body(13.0)).color(color)).wrap());
}

/// A row of lamps for how loud something is: from -80 dB to the most there can be.
fn lamps(ui: &mut Ui, db: f32, n: i32) {
    let c = pal(ui.ctx());
    let lit = ((db + 80.0) / 80.0 * n as f32).round() as i32;
    let (rect, _) = ui.allocate_exact_size(vec2(n as f32 * 7.0 - 2.0, 12.0), egui::Sense::hover());
    for i in 0..n {
        let at = egui::Rect::from_min_size(rect.min + vec2(i as f32 * 7.0, 0.0), vec2(5.0, 12.0));
        ui.painter().rect_filled(at, 1.0, if i < lit { if i == n - 1 { AMBER } else { LAMP } } else { c.off });
    }
}

fn mhz(hz: u64) -> String {
    let khz = format!("{:.4}", hz as f64 / 1e6);
    khz.strip_suffix('0').unwrap_or(&khz).to_string()
}

fn dial_text(config: &Config, unit: bool) -> String {
    format!("{}   {}{}", config.band, mhz(config.dial), if unit { " MHz" } else { "" })
}

/// Nearly nobody uses this mode on this frequency. An expedition is always somewhere else.
fn on_an_unusual_place(config: &Config) -> bool {
    let away = matches!(config.rules.activity, Activity::Hound | Activity::Fox);
    !away && is_unusual(&config.places, config.mode, config.dial)
}

impl Window {
    pub fn new(engine: Arc<Engine>) -> Window {
        let c = engine.config();
        let welcome = c.locator.is_empty() && c.source == SourceKind::None;
        Window {
            own: engine.clone(),
            engine,
            steer: None,
            view: View::Main,
            page: Page::Station,
            selected: None,
            asking: None,
            before: None,
            list: c.first_list,
            walk: 0,
            from_line: None,
            chosen: None,
            begun: 0,
            newest_line: None,
            pull: None,
            newest: None,
            was_fox: false,
            only_cq: false,
            only_new: false,
            list_at: None,
            held: None,
            left_out: 0,
            welcome,
            draft: settings::Draft::default(),
            fall: waterfall::Texture::default(),
            past: past::Past::default(),
            todo: vec![],
            clicked_hz: 1500.0,
            extra: None,
            typed: String::new(),
            frequency: String::new(),
            form: None,
            picking: None,
            sure: None,
            stopped_at: None,
            pace: pace::Pace::default(),
            turns: 0,
        }
    }

    /// The name of a screen, and the way back.
    fn title(&mut self, ui: &mut Ui, text: &str) {
        ui.horizontal(|ui| {
            if ui.button(tr(format!("{}  Back", icon::ARROW_LEFT))).clicked() {
                self.view = View::Main;
            }
            ui.add_space(6.0);
            ui.label(rich(text).font(strong(20.0)));
        });
    }

    fn now(&self) -> Ms {
        self.stopped_at.unwrap_or_else(|| self.engine.now())
    }

    fn change(&mut self, f: impl FnOnce(&mut Config) + 'static) {
        self.todo.push(Do::Change(Box::new(f)));
    }

    /// Something for the engine to do.
    fn work(&mut self, f: impl FnOnce(&Arc<Engine>, Ms) + 'static) {
        self.todo.push(Do::Engine(Box::new(f)));
    }

    /// Something that the user wants from the station.
    fn want(&mut self, act: Act) {
        self.todo.push(Do::Act(act));
    }

    fn open_settings(&mut self, page: Page) {
        self.draft.loaded = false;
        (self.view, self.page) = (View::Settings, page);
    }

    /// One frame.
    pub fn draw(&mut self, ui: &mut Ui) {
        let dropped = ui.input(|i| i.raw.dropped_files.first().and_then(|f| Some(f.path().to_path_buf()).filter(|p| p.is_file())));
        if let Some(p) = dropped {
            self.todo.push(Do::Play(vec![p]));
        }
        if let Some((what, answer)) = self.picking.as_ref().and_then(|(what, p)| Some((*what, p.try_recv().ok()?))) {
            self.picking = None;
            if let Some(p) = answer {
                self.picked(what, p);
            }
        }
        self.follow_remote();
        let c = pal(ui.ctx());
        let bar = |x, y| egui::Frame::new().fill(c.panel).inner_margin(egui::Margin::symmetric(x, y));
        let engine = self.engine.clone();
        let config = engine.config();
        words::speak(config.language);
        if self.welcome {
            {
                let s = engine.lock();
                egui::CentralPanel::default().frame(bar(18, 18)).show(ui, |ui| self.first_start(ui, &s, &config));
            }
            for t in std::mem::take(&mut self.todo) {
                self.act(ui.ctx(), t);
            }
            return;
        }
        {
            let s = engine.lock();
            let mut callers = callers(&s, self.now());
            let all = callers.len();
            // With an empty log everybody is new.
            if self.only_new && !s.log.entries.is_empty() {
                let new = |c: &Caller| s.set.marks.iter().any(|m| m.on && m.kind.is_new() && c.heard.kinds.contains(&m.kind));
                callers.retain(|c| c.calls_me || new(c));
            }
            self.left_out = all - callers.len();
            // An expedition works from the list of its callers.
            if s.is_fox() && !self.was_fox {
                self.list = List::Callers;
            }
            self.was_fox = s.is_fox();
            self.hold(ui, &s, &callers);
            self.follow_selected(&s, &callers);
            // What the user sees counts, for the keys too.
            let held = self.held.as_ref().map(|h| h.callers.clone());
            let callers = held.unwrap_or(callers);
            self.keys(ui, &s, &callers);
            egui::Panel::top("header")
                .exact_size(56.0)
                .show_separator_line(false)
                .frame(bar(18, 8))
                .show(ui, |ui| self.header(ui, &s, &config));
            if self.has_band(&s) {
                egui::Panel::top("remote").exact_size(54.0).show_separator_line(false).frame(bar(18, 4)).show(ui, |ui| self.band(ui, &s));
            }
            egui::Panel::bottom("footer").exact_size(40.0).frame(bar(18, 4)).show(ui, |ui| self.footer(ui, &s, &config));
            // The switch for sending is there in every view.
            let wide = (ui.available_width() * 0.306).clamp(336.0, 380.0);
            egui::Panel::right("contact")
                .exact_size(wide)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(c.panel).inner_margin(egui::Margin { left: 4, right: 18, top: 4, bottom: 10 }))
                .show(ui, |ui| self.contact(ui, &s, &config));
            egui::CentralPanel::default().frame(bar(18, 4)).show(ui, |ui| {
                self.banners(ui, &s, &config);
                match self.view {
                    View::Main => self.main(ui, &s, &config, &callers),
                    View::Settings => self.settings(ui, &s, &config),
                    View::Log => self.logbook(ui, &s, &config),
                    View::Guide => self.guide(ui, &config),
                }
            });
        }
        // Somebody is here, so sending does not have to go off by itself.
        if ui.input(|i| i.pointer.any_click() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) {
            engine.touched(self.now());
        }
        for t in std::mem::take(&mut self.todo) {
            self.act(ui.ctx(), t);
        }
    }

    fn act(&mut self, ctx: &egui::Context, what: Do) {
        if let Do::Answer(at, h) = &what
            && self.asks_first(*at, h)
        {
            return;
        }
        let (e, now) = (&self.engine, self.now());
        match what {
            Do::Answer(at, h) | Do::Anyway(at, h) => {
                self.asking = None;
                e.act(Act::answer(at, &h), now);
            }
            Do::Act(a) => {
                if a == Act::Live {
                    self.selected = None;
                }
                e.act(a, now);
            }
            Do::Change(f) => {
                e.change(f);
                let c = e.config();
                set_look(ctx, c.look, c.size);
            }
            // The sound is that of the station.
            Do::Play(_) if self.steer.is_some() => e.lock().say(now, "First stop steering. Then you can play a recording here."),
            Do::Play(p) => {
                (self.selected, self.view) = (None, View::Main);
                e.play(p);
            }
            Do::Engine(f) => f(e, now),
        }
        ctx.request_repaint();
    }

    fn header(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let now = self.now();
        let lost = self.is_lost();
        let radio = self.engine.radio_view().filter(|_| !lost).map(|r| match (&r.trouble, &r.careful) {
            (Some(_), _) => ("Radio does not answer", c.warn_text, r.trouble),
            (None, Some(_)) => ("Look at the radio", c.warn_text, r.careful),
            (None, None) => ("Radio linked", c.good_text, None),
        });
        let call = if config.call.is_empty() { "No call sign yet" } else { &config.call };
        let copy = self.engine.copy_name();
        let slow = if config.mode.is_slow() { config.mode.name() } else { "Slow" };
        let dial = dial_text(config, true);
        ui.horizontal_centered(|ui| {
            let top = Top::new(ui, &fit::Texts {
                call,
                special: Some(config.rules.activity).filter(|a| *a != Activity::Normal).map(|a| a.name()),
                locator: config.here(),
                copy: &copy,
                modes: Mode::QUICK.iter().map(|m| m.name()).chain([slow]).collect(),
                dial: &dial,
                warns: on_an_unusual_place(config),
                radio: radio.as_ref().map(|r| r.0),
            });
            ui.spacing_mut().item_spacing.x = fit::between(&top);
            ui.spacing_mut().button_padding.x = fit::padding(&top);
            ui.label(rich(call).font(strong(24.0)));
            if !self.special(ui, config) && top.locator && !config.here().is_empty() {
                ui.label(rich(config.here()).font(body(16.0)).color(c.muted));
            }
            if !copy.is_empty() && top.copy > 24.0 {
                let hint = "The name of this copy of the program";
                let shown = rich(&copy).font(strong(16.0)).color(c.warn_text);
                if top.copy.is_finite() {
                    ui.scope(|ui| {
                        ui.set_max_width(top.copy);
                        ui.add(Label::new(shown).truncate()).on_hover_text(tr(&copy)).on_hover_text(tr(hint));
                    });
                } else {
                    ui.label(shown).on_hover_text(tr(hint));
                }
            }
            ui.add_space(fit::between(&top));
            ui.scope(|ui| {
                if lost {
                    ui.disable();
                }
                ui.spacing_mut().item_spacing.x = 2.0;
                for m in Mode::QUICK {
                    let r = ui.add(egui::Button::new(rich(m.name()).font(strong(16.0))).selected(config.mode == m));
                    if r.on_hover_text(tr(format!("Periods of {}", m.period_text()))).clicked() {
                        self.want(Act::Mode(m));
                    }
                }
                self.slow_modes(ui, config);
            });
            ui.scope(|ui| {
                if lost {
                    ui.disable();
                }
                self.dial(ui, config, &top);
            });
            if let Some((text, color, why)) = radio {
                let shown = if top.radio { rich(text).font(body(13.0)) } else { RichText::new(icon::RADIO).font(body(18.0)) };
                let mut label = ui.label(shown.color(color));
                if !top.radio {
                    label = label.on_hover_text(tr(text));
                }
                if let Some(why) = why {
                    label.on_hover_text(tr(why));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.menu(ui, s, config);
                for (view, mark, name) in [(View::Settings, icon::GEAR, "Settings"), (View::Log, icon::NOTEBOOK, "Log")] {
                    let text = if top.names { format!("{mark}  {name}") } else { mark.into() };
                    let mut r = ui.add(egui::Button::new(tr(text)).selected(self.view == view));
                    if !top.names {
                        r = r.on_hover_text(tr(name));
                    }
                    if r.clicked() {
                        self.draft.loaded = false;
                        self.view = if self.view == view { View::Main } else { view };
                    }
                }
                ui.add_space(fit::between(&top));
                self.period_clock(ui, s, now, &top);
            });
        });
    }

    /// The band and the frequency.
    fn dial(&mut self, ui: &mut Ui, config: &Config, top: &Top) {
        let c = pal(ui.ctx());
        let now = self.now();
        let mut chosen = None;
        egui::ComboBox::from_id_salt("band").selected_text(tr(dial_text(config, top.mhz))).width(fit::dial_width(top)).height(480.0).show_ui(ui, |ui| {
            for p in places::of(&config.places, config.mode, config.region, now) {
                let band = places::band_of(p.hz).unwrap_or("");
                let note = if p.note.is_empty() { String::new() } else { format!("   {}", p.note) };
                if ui.selectable_label(p.hz == config.dial, tr(format!("{band}   {}{note}", mhz(p.hz)))).clicked() {
                    chosen = Some(p.hz);
                }
            }
            ui.separator();
            ui.label(rich("Another frequency in MHz, or a band").font(body(13.0)).color(c.muted));
            let r = ui.add(egui::TextEdit::singleline(&mut self.frequency).hint_text(tr("14.074")).desired_width(110.0));
            if r.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(hz) = read_short(&self.frequency, config.dial, |b| places::on_band(&config.places, config.mode, config.region, b, now))
            {
                chosen = Some(hz);
                self.frequency.clear();
                ui.close();
            }
        });
        if let Some(hz) = chosen {
            self.want(Act::Frequency(hz));
        }
        if on_an_unusual_place(config) {
            ui.label(RichText::new(icon::WARNING).font(body(18.0)).color(c.warn_text)).on_hover_text(tr(format!("Nearly nobody uses {} on this frequency.", config.mode.name())));
        }
    }

    /// The time in UTC, and how far the period is.
    fn period_clock(&self, ui: &mut Ui, s: &Station, now: Ms, top: &Top) {
        let c = pal(ui.ctx());
        if top.utc {
            ui.label(rich("UTC").font(body(13.0)).color(c.muted));
        }
        let clock = ui.add(Label::new(rich(time::hms(now)).font(strong(24.0))));
        let mode = s.set.mode;
        let (rect, r) = if top.bar > 0.0 {
            ui.allocate_exact_size(vec2(top.bar, 10.0), egui::Sense::hover())
        } else {
            let under = egui::Rect::from_min_size(clock.rect.left_bottom(), vec2(clock.rect.width(), 4.0));
            (under, ui.interact(under.expand(3.0), ui.scope_id().with("period"), egui::Sense::hover()))
        };
        r.on_hover_text(tr(format!("The period of {}. Messages appear at its end.", mode.period_text())));
        let p = ui.painter();
        p.rect_filled(rect, 5.0, c.off);
        let done = (now - mode.period_of(now)) as f32 / mode.period_ms() as f32;
        let mut full = rect;
        full.set_width((rect.width() * done).max(rect.height()));
        p.rect_filled(full, 5.0, if s.on_air.is_some() && !self.is_lost() { RED } else { RING });
    }

    /// Things that need the user's attention.
    fn banners(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        self.update_line(ui, s, config);
        let c = pal(ui.ctx());
        if let Some([what, how]) = s.clock_warning(self.now()).filter(|_| !self.is_lost()) {
            let what = self.far().map_or(what.clone(), |name| what.replacen("this PC", name, 1));
            notice(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::CLOCK).font(body(30.0)).color(c.warn_text));
                    ui.vertical(|ui| {
                        ui.add(Label::new(rich(what).font(strong(17.0)).color(c.warn_text)).wrap());
                        ui.add(Label::new(tr(how)).wrap());
                    });
                });
            });
            ui.add_space(4.0);
        }
        if s.recording {
            notice(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("This is a recording. Nothing in it can be answered."));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(tr("Back to live sound")).clicked() {
                            self.want(Act::Live);
                        }
                        if self.steer.is_none() && ui.button(tr("Next recording")).on_hover_text(tr("The next one in the same folder")).clicked() {
                            self.next_recording(false);
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
        let missing = match () {
            _ if self.steer.is_some() => s.trouble.clone(),
            _ if s.recording || self.view == View::Settings || !self.engine.is_listening() => None,
            _ if config.source == SourceKind::None || config.source == SourceKind::Device && config.device.is_empty() => {
                Some("Choose where the sound of the radio comes from.".to_string())
            }
            _ if !is_whole_call(&config.call) || config.here().is_empty() => Some("Fill in your call sign and locator.".to_string()),
            _ => s.trouble.clone(),
        };
        if let Some(text) = missing {
            notice(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.steer.is_none() && ui.button(tr("Open settings")).clicked() {
                            let page = if config.here().is_empty() { Page::Station } else { Page::Sound };
                            self.open_settings(page);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(tr(text)).wrap()));
                    });
                });
            });
            ui.add_space(4.0);
        }
    }

    fn footer(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        ui.horizontal_centered(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let listening = self.engine.is_listening();
                let far = self.far().map(String::from);
                if self.is_lost() {
                    ui.label(rich(format!("No line to {}", far.unwrap_or_default())).color(c.red_text));
                    return self.footer_left(ui, s, config);
                }
                let ear = if listening { icon::EAR } else { icon::EAR_SLASH };
                let hint = if listening { "Listening. Click to stop, and to let go of the sound device." } else { "Not listening. Click to start." };
                if far.is_none() && ui.add(egui::Button::new(tr(ear)).selected(listening)).on_hover_text(tr(hint)).clicked() {
                    self.work(move |e, _| e.listen(!listening));
                }
                let source = s.trouble.is_none() && (config.source != SourceKind::None || s.recording);
                let (text, light) = foot::sound(listening || s.recording, source, s.level_db);
                let hint = "How loud the sound of the radio is at its loudest. 0 dB is the most there can be, and further below 0 is softer. The program needs it between -75 and -1 dB.";
                let r = ui.label(rich(text).color(light.color(c))).on_hover_text(tr(hint));
                // The lamps stay where they are when the number gets shorter.
                ui.add_space((if light == Light::Good { 88.0 } else { 0.0 } - r.rect.width()).max(0.0));
                if let Some(db) = s.level_db {
                    lamps(ui, db, 12);
                }
                ui.add_space(16.0);
                if !s.recording {
                    let (now, clock) = (self.now(), &s.clock);
                    let (text, light) = foot::clock(clock.fast(now), clock.verdict(now), far.as_deref());
                    let hint = "How many seconds the clock is off: + is fast, - is slow. Up to half a second is fine for these modes.";
                    ui.label(rich(text).color(light.color(c))).on_hover_text(tr(hint));
                }
                self.footer_left(ui, s, config);
            });
        });
    }

    /// The tick for the deep decode, and what there is to tell.
    fn footer_left(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    // The same tick as in the settings. It has its place here, so that a note never moves it.
                    let tick = self.view == View::Main && config.mode == Mode::Ft8 && config.show_deep;
                    if tick {
                        let mut on = config.deeper;
                        let hint = "Looks a second time for very weak messages in FT8. Those get a small clock in front.";
                        if ticks(ui, |ui| ui.add_enabled(!self.is_lost(), egui::Checkbox::new(&mut on, tr("Deep decode (experimental)")))).on_hover_text(tr(hint)).changed() {
                            self.change(move |c| c.deeper = on);
                        }
                        ui.add_space(4.0);
                    }
                    // A minute is enough to read it.
                    if let Some((_, text)) = s.note.as_ref().filter(|(at, _)| (0..60_000).contains(&(self.now() - at))) {
                        ui.add(Label::new(tr(text)).truncate());
                    } else if let Some(l) = &s.second {
                        let cut_short = !l.whole && !l.out_of_time;
                        let text = match l.new {
                            0 if tick && cut_short => "stopped, because the next period began".into(),
                            n if tick && cut_short => format!("{n} more, then stopped for the next period"),
                            0 if tick => "nothing more".into(),
                            n if tick => format!("{n} more"),
                            0 if cut_short => "Deep decode: stopped, because the next period began".into(),
                            n if cut_short => format!("Deep decode: {n} more, then stopped for the next period"),
                            0 => "Deep decode: nothing more".into(),
                            n => format!("Deep decode: {n} more"),
                        };
                        ui.add(Label::new(rich(text).color(c.muted)).truncate());
                    }
                });
    }

    fn main(&mut self, ui: &mut Ui, s: &Station, config: &Config, callers: &[Caller]) {
        let height = self.fall_high(ui, config);
        let lost = self.is_lost();
        ui.scope(|ui| {
            if lost {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            self.waterfall(ui, s, config, height);
        });
        // It is of this PC, so it works without a line as well.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.grip(ui, height);
        });
        if lost {
            self.seen_until(ui);
            ui.disable();
        } else {
            self.above_the_list(ui, s, config);
        }
        self.list_at = Some(ui.available_rect_before_wrap());
        match self.list {
            _ if !config.mode.has_contacts() => self.heard(ui, s, config),
            List::Callers if s.is_fox() => self.fox_list(ui, s, config),
            List::Callers => self.callers(ui, s, callers),
            List::Contacts => self.past(ui, s, config),
            _ => self.heard(ui, s, config),
        }
    }

    /// Which list it is, and your place in the waterfall.
    fn above_the_list(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let contacts = config.mode.has_contacts();
        let names = [(List::Callers, "Calling now"), (List::All, "All messages"), (List::Here, "Near you"), (List::Contacts, "Contacts")];
        let fits = fit::lists(ui, &names.map(|n| n.1));
        let (letters, pad, gap) = fit::LISTS[fits];
        let buttons = |w: &mut Window, ui: &mut Ui| {
            ui.spacing_mut().button_padding.x = pad;
            ui.spacing_mut().item_spacing.x = gap;
            for (list, text) in names {
                let text = rich(text).font(strong(letters));
                let r = ui.add(egui::Button::new(text).selected(w.list == list));
                let r = match list {
                    List::Here => r.on_hover_text(tr("Messages at the place that you listen to, and everything of your contact")),
                    List::Contacts => r.on_hover_text(tr("Whom you worked and whom you called, and how it went")),
                    _ => r,
                };
                if r.clicked() {
                    w.list = list;
                }
            }
        };
        let own_line = contacts && fits == fit::LISTS.len() - 1;
        if own_line {
            ui.horizontal(|ui| buttons(self, ui));
        }
        ui.horizontal(|ui| {
            if !contacts {
                ui.label(rich("Whom you hear").font(strong(17.0)));
            }
            if contacts && !own_line {
                ui.scope(|ui| buttons(self, ui));
            }
            if self.list == List::All && contacts {
                ticks(ui, |ui| ui.checkbox(&mut self.only_cq, tr("Only CQ")));
            }
            if self.list == List::Callers && !s.is_fox() && contacts {
                let hint = "Only stations with something new for you, by the list in Settings, What is new. Whoever calls you is always there.";
                ticks(ui, |ui| ui.checkbox(&mut self.only_new, tr("Only new")).on_hover_text(tr(hint)));
            }
            self.says_it_holds(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.list == List::Contacts && contacts {
                    return self.find_past(ui);
                }
                // Nobody is answered in WSPR, so nothing is followed.
                let lock = if config.hold || !contacts { icon::LOCK_SIMPLE } else { icon::LOCK_SIMPLE_OPEN };
                let hint = if !contacts { "In WSPR you always send here." } else if config.hold { "You always send here. Click to let it follow the station that you answer." } else { "It follows the station that you answer. Click to keep it here." };
                if ui.add_enabled(contacts, egui::Button::new(tr(lock))).on_hover_text(tr(hint)).clicked() {
                    self.change(|c| c.hold = !c.hold);
                }
                let mut hz = s.send_hz();
                let r = ui.add(egui::DragValue::new(&mut hz).range(config.send_range()).max_decimals(0).suffix(tr(" Hz")));
                if r.on_hover_text(tr("Drag it, or click and type")).changed() {
                    self.change(move |c| c.send_hz = hz);
                }
                // A small window has no room for it.
                if ui.available_width() > 84.0 {
                    ui.label(rich("You send at").font(body(13.0)).color(pal(ui.ctx()).muted));
                }
            });
        });
    }

    /// The chosen station may have called again, and then its newest message counts. Whoever calls this
    /// station is chosen without a click, but never in the middle of something else.
    fn follow_selected(&mut self, s: &Station, callers: &[Caller]) {
        let in_callers = self.list == List::Callers && self.selected.as_ref().is_none_or(|x| self.from_line.as_ref() != Some(x));
        let newest = s.periods.back().map(|p| p.at);
        let came = std::mem::replace(&mut self.newest, newest) != newest;
        // A contact began, with this station or with another one. What was chosen before that is done.
        if std::mem::replace(&mut self.begun, s.sequence.begun) != s.sequence.begun {
            (self.selected, self.from_line) = (None, None);
        }
        if let Some((at, h)) = &self.selected {
            // Somebody who is gone can still be in the list that the mouse holds.
            let held = self.held.iter().flat_map(|h| &h.callers);
            let now = callers.iter().chain(held).find(|c| h.message.from() == Some(&c.call));
            // Among all messages it stays where the user put it, until that station calls again.
            if now.map_or(in_callers, |c| if in_callers { c.at != *at } else { came && c.at > *at }) {
                self.selected = now.map(|c| (c.at, c.heard.clone()));
            }
        }
        // Nor does it stay when that station is gone.
        let period = if s.recording { newest.unwrap_or(0) } else { s.set.mode.period_of(self.now()) };
        let is = self.selected.as_ref().map(|(at, h)| (*at, h.text.clone()));
        if self.chosen.as_ref().map(|c| &c.0) != is.as_ref() {
            self.chosen = is.map(|is| (is, period));
        }
        if let (Some((_, h)), Some((_, since))) = (&self.selected, &self.chosen)
            && h.message.from().is_some_and(|from| !is_here(s, from, *since, self.now()))
        {
            (self.selected, self.from_line) = (None, None);
        }
        if self.selected.is_none() && !s.is_fox() && s.sequence.step().is_none() && !s.recording {
            self.selected = callers.iter().find(|c| c.calls_me).map(|c| (c.at, c.heard.clone()));
        }
    }

    /// One key, one meaning. The keys with Alt, Ctrl and F1 to F12 are those of WSJT-X.
    fn keys(&mut self, ui: &Ui, s: &Station, callers: &[Caller]) {
        use egui::Key;
        self.usual_keys(ui, s);
        if ui.ctx().memory(|m| m.focused().is_some()) {
            return;
        }
        let key = |k| ui.input(|i| i.key_pressed(k) && i.modifiers.is_none());
        if key(Key::Escape) {
            let goes_on = s.sequence.step().is_some() || s.on_air.is_some() || s.fox.on;
            // What was asked of the station a moment ago is not on this screen yet.
            if goes_on || self.steer.is_some() {
                self.want(Act::Stop);
            }
            if goes_on {
            } else if self.asking.is_some() {
                // Only the question goes away.
            } else if self.view != View::Main {
                self.view = View::Main;
            } else {
                self.selected = None;
            }
            self.asking = None;
        }
        if key(Key::S) {
            self.sending_key(s);
        }
        if self.view != View::Main {
            return;
        }
        if key(Key::M) {
            self.list = if self.list == List::Callers { List::All } else { List::Callers };
        }
        if s.is_fox() {
            if key(Key::Enter) && s.fox.on {
                let next = s.set.fox.at_once as usize;
                self.want(Act::FoxPick(next));
            }
            if key(Key::C) && !s.recording {
                self.want(Act::CallCq);
            }
            return;
        }
        if self.list == List::Callers && !callers.is_empty() {
            let i = callers.iter().position(|c| self.selected.as_ref().is_some_and(|(_, h)| h.message.from() == Some(&c.call)));
            let to = match i {
                _ if key(Key::ArrowDown) => Some(i.map_or(0, |i| (i + 1).min(callers.len() - 1))),
                _ if key(Key::ArrowUp) => Some(i.map_or(0, |i| i.saturating_sub(1))),
                _ => None,
            };
            if let Some(c) = to.map(|i| &callers[i]) {
                self.selected = Some((c.at, c.heard.clone()));
            }
        }
        if self.list != List::Callers {
            self.walk = i32::from(key(Key::ArrowDown)) - i32::from(key(Key::ArrowUp));
        }
        if s.sequence.step().is_none() && !s.recording {
            // A key that is held down does not answer the question by itself.
            let again = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::Enter, repeat: true, .. })));
            if key(Key::Enter)
                && !again
                && let Some((at, h)) = self.selected.clone()
            {
                let asked = self.asking.is_some() && self.asking.as_deref() == h.message.from();
                self.todo.push(if asked { Do::Anyway(at, h) } else { Do::Answer(at, h) });
            }
            if key(Key::C) && !s.set.here().is_empty() {
                self.want(Act::CallCq);
            }
        }
    }
}

impl Window {
    /// The screen, and when the next one comes: the clock and the bar of the period move by themselves.
    fn paced(&mut self, ui: &mut Ui) {
        let next = self.pace.next(self.now(), self.engine.is_busy());
        self.draw(ui);
        ui.ctx().request_repaint_after(next);
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.paced(ui);
        self.follow_update(ui);
        // Another program asked for something.
        if self.own.attention.swap(false, Relaxed) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        if self.own.front.swap(false, Relaxed) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.own.close.swap(false, Relaxed) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Until the window closes. Then a newer version may wait to take over.
pub fn run(o: Options, opengl: bool) -> Result<Option<HandOver>> {
    let engine = Engine::new(o);
    let (look, size) = (engine.config().look, engine.config().size);
    let copy = engine.copy_name();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if copy.is_empty() { "Armchair Copy".into() } else { format!("Armchair Copy - {copy}") } + TRIAL)
            .with_app_id("armchaircopy")
            .with_icon(theme::icon())
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([960.0, 600.0]),
        renderer: if opengl { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        centered: true,
        ..Default::default()
    };
    let e = engine.clone();
    let result = eframe::run_native(
        "Armchair Copy",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx, look, size);
            let window = Window::new(e.clone());
            window.pace.follow(&cc.egui_ctx, &e);
            // Only now, so that a failed start of the window leaves nothing running.
            e.run();
            Ok(Box::new(window))
        }),
    );
    engine.shut_down();
    // The threads get a moment to say goodbye to ShackPatch.
    std::thread::sleep(Duration::from_millis(100));
    result.map_err(|e| anyhow!("cannot open the window: {e}"))?;
    Ok(engine.updates.hand_over(engine.settings_file()))
}

#[cfg(test)]
mod tests {
    use armchaircopy::remote::guest::Line;
    use eframe::egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};

    use super::*;

    /// The window without a window: what a user does goes in, and the settings and the station come out.
    struct Hands {
        ctx: Context,
        window: Window,
        time: f64,
        step: f64,
        width: f32,
        height: f32,
        size: f32,
        /// The texts on the last screen, and where they are.
        texts: Vec<(String, Rect)>,
    }

    fn read(shape: &egui::Shape, clip: Rect, texts: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Vec(all) => all.iter().for_each(|s| read(s, clip, texts)),
            egui::Shape::Rect(r) if r.rect.height() == 10.0 && r.rect.width() > 30.0 => texts.push(("a bar".into(), r.rect)),
            egui::Shape::Text(t) if clip.contains(t.visual_bounding_rect().center()) => texts.push((t.galley.text().into(), t.visual_bounding_rect().intersect(clip))),
            _ => (),
        }
    }

    impl Hands {
        fn new() -> Hands {
            Hands::opens_with(List::Callers)
        }

        fn opens_with(list: List) -> Hands {
            let config = std::env::temp_dir().join("armchaircopy-hands-never-written.json");
            let engine = Engine::new(Options { config, test: true, test_port: 47_000, exe: None, spot_server: None, wspr_server: None, update_server: None });
            let ctx = Context::default();
            theme::apply(&ctx, armchaircopy::config::Look::Dark, 1.0);
            engine.pretend(Config { call: "PA0BWL".into(), locator: "AA00".into(), dial: 14_074_000, first_list: list, ..Config::default() });
            engine.lock().follow(&engine.config());
            engine.lock().history = Default::default();
            let mut window = Window::new(engine);
            window.welcome = false;
            let mut h = Hands { ctx, window, time: 0.0, step: 0.1, width: 1240.0, height: 800.0, size: 1.0, texts: vec![] };
            (0..3).for_each(|_| h.frame(vec![]));
            h
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += self.step;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, self.height) / self.size)),
                time: Some(self.time),
                focused: true,
                events,
                ..RawInput::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| self.window.draw(ui));
            out.textures_delta.clear();
            self.texts.clear();
            out.shapes.iter().for_each(|s| read(&s.shape, s.clip_rect, &mut self.texts));
        }

        /// Where a text that ends like this is.
        fn find(&self, text: &str) -> Option<Rect> {
            self.texts.iter().find(|(t, _)| t.trim_end().ends_with(text)).map(|(_, r)| *r)
        }

        fn at(&self, text: &str) -> Pos2 {
            self.find(text).unwrap_or_else(|| panic!("no \"{text}\" on the screen: {:?}", self.texts)).center()
        }

        fn press(&mut self, text: &str) {
            let p = self.at(text);
            self.click(p.x, p.y);
        }

        /// Pulls with the mouse, and lets go.
        fn drag(&mut self, from: Pos2, to: Pos2) {
            let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(from)]);
            self.frame(vec![button(from, true)]);
            (1..=4).for_each(|i| self.frame(vec![Event::PointerMoved(from + (to - from) * i as f32 / 4.0)]));
            self.frame(vec![button(to, false)]);
            self.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        }

        fn key(&mut self, modifiers: Modifiers, key: Key) {
            self.frame(vec![Event::ModifiersChanged(modifiers), Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
            self.frame(vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }, Event::ModifiersChanged(Modifiers::NONE)]);
        }

        fn click(&mut self, x: f32, y: f32) {
            let button = |pressed| Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(pos2(x, y))]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![]);
        }

        fn write(&mut self, text: &str) {
            self.frame(vec![Event::Text(text.into())]);
        }

        fn config(&self) -> Config {
            self.window.engine.config()
        }
    }

    const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

    #[test]
    fn the_keys_of_wsjtx() {
        let mut h = Hands::new();
        h.key(Modifiers::NONE, Key::F12);
        h.key(CTRL, Key::F12);
        assert_eq!((h.config().listen_hz, h.config().send_hz), (1502.0, 1501.0));
        h.key(Modifiers::SHIFT, Key::F11);
        assert_eq!(h.config().send_hz, 1441.0);
        h.key(Modifiers::NONE, Key::PageUp);
        assert_eq!((h.config().band.as_str(), h.config().dial), ("17m", 18_100_000));
        h.key(Modifiers { shift: true, ..CTRL }, Key::F11);
        assert_eq!(h.config().dial, 18_098_000);
        h.key(CTRL, Key::R);
        assert!(h.config().rules.rrr);
        // Nothing goes out before sending is on.
        h.key(CTRL, Key::Num6);
        assert!(h.window.engine.lock().sequence.step().is_some() && !h.window.engine.lock().switch.is_on());
        h.key(Modifiers::ALT, Key::N);
        assert!(h.window.engine.lock().switch.is_on());
        h.key(Modifiers::ALT, Key::H);
        let step = h.window.engine.lock().sequence.step();
        assert!(step.is_none() && !h.window.engine.lock().switch.is_on(), "{step:?}");
    }

    #[test]
    fn a_slow_mode_and_its_width() {
        let mut h = Hands::new();
        // The first button in the header that opens something.
        let x = (100..500).step_by(5).map(|x| x as f32).find(|x| {
            h.click(*x, 29.0);
            let open = egui::Popup::is_any_open(&h.ctx);
            h.click(700.0, 700.0);
            open
        });
        let x = x.expect("a button that opens a menu") + 5.0;
        // Whatever is under the pointer in the menu, going down from the button.
        let mut seen = vec![];
        for y in (60..420).step_by(12) {
            h.window.engine.choose_mode(Mode::Ft8);
            h.click(x, 29.0);
            h.click(x + 40.0, y as f32);
            if h.config().mode != Mode::Ft8 && !seen.contains(&h.config().mode) {
                seen.push(h.config().mode);
            }
            // Closes it if it is still open.
            h.click(700.0, 700.0);
        }
        let wanted = Mode::ALL.into_iter().filter(|m| m.is_slow()).collect::<Vec<_>>();
        assert_eq!(seen, wanted);
        // Then WSPR has its own panel, and its button for the next period works only with sending on.
        h.window.engine.choose_mode(Mode::Wspr);
        h.frame(vec![]);
        assert!((1405.0..=1589.0).contains(&h.config().send_hz));
        h.key(Modifiers::NONE, Key::C);
        assert!(h.window.engine.lock().sequence.step().is_none());
        assert_eq!(h.window.engine.lock().note.as_ref().unwrap().1, "There are no contacts in WSPR. It only shows how far a signal goes.");
    }

    #[test]
    fn a_setting_is_found_and_changed() {
        let mut h = Hands::new();
        h.window.draft.pretend = Some(Default::default());
        h.key(Modifiers::NONE, Key::F2);
        assert!(h.window.view == View::Settings);
        // The first field of the first page is the call sign. Nothing changes before it is right.
        h.click(420.0, 154.0);
        h.key(CTRL, Key::A);
        h.write("k1");
        assert_eq!(h.config().call, "PA0BWL");
        h.write("a");
        assert_eq!(h.config().call, "PA0BWL", "it counts when the field is left");
        h.key(CTRL, Key::A);
        h.write("pa0");
        h.click(1000.0, 600.0);
        assert_eq!(h.config().call, "PA0BWL", "half a call sign");
        h.click(420.0, 154.0);
        h.key(CTRL, Key::A);
        h.write("k1abc");
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!(h.config().call, "K1ABC");
        h.click(420.0, 190.0);
        h.key(CTRL, Key::A);
        h.write("zz99");
        h.click(1000.0, 600.0);
        assert_eq!(h.config().locator, "AA00", "not a locator, so it stays as it was");
        // The search, and then the first box on the page.
        h.click(770.0, 75.0);
        h.write("disable tx after 73");
        h.frame(vec![]);
        assert!(!h.config().off_after_bye);
        h.click(300.0, 186.0);
        assert!(h.config().off_after_bye);
    }

    #[test]
    fn the_deep_decode_has_a_tick_on_the_main_screen() {
        let mut h = Hands::new();
        h.window.draft.pretend = Some(Default::default());
        assert!(!h.config().deeper);
        h.click(60.0, 780.0);
        assert!(h.config().deeper && h.window.engine.lock().set.deeper);
        // Enter still means the contact, and not the tick that was clicked.
        h.key(Modifiers::NONE, Key::Enter);
        assert!(h.config().deeper);
        // It is the same one as in the settings, and there it is only on its page.
        h.key(Modifiers::NONE, Key::F2);
        h.click(60.0, 780.0);
        assert!(h.window.view == View::Settings && h.config().deeper);
        h.click(770.0, 75.0);
        h.write("late messages");
        h.frame(vec![]);
        h.click(300.0, 151.0);
        assert!(!h.config().deeper);
        h.window.view = View::Main;
        h.click(60.0, 780.0);
        assert!(h.config().deeper);
        // The other modes have no deep decode, so no tick either.
        for mode in Mode::ALL.into_iter().filter(|m| *m != Mode::Ft8) {
            h.window.engine.choose_mode(mode);
            h.frame(vec![]);
            h.click(60.0, 780.0);
            assert!(h.config().deeper, "{mode:?}");
        }
    }

    #[test]
    fn whom_you_worked_and_tried_is_in_one_list() {
        use armchaircopy::history::Attempt;
        use armchaircopy::log::Entry;
        use past::How;
        let mut h = Hands::new();
        let t = 1_798_466_700_000;
        let tried = |call: &str, minutes: i64| Attempt { times: 2, ..Attempt::new(call, "20m", "FT8", t + minutes * 60_000) };
        let logged = |call: &str, band: &str, minutes: i64| Entry { call: call.into(), band: band.into(), mode: "FT8".into(), sent: "-09".into(), received: "-03".into(), began: t + minutes * 60_000, ended: t + minutes * 60_000 + 75_000, ..Entry::default() };
        {
            let mut s = h.window.engine.lock();
            s.log = armchaircopy::log::Log::in_memory(vec![logged("GM4ABC", "20m", 1), logged("K1ABC", "20m", 30), logged("K1ABC", "40m", 200)]);
            s.history.add(Attempt { answered: true, complete: true, logged: true, ..tried("K1ABC", 30) }).unwrap();
            s.history.add(tried("JA1XYZ", 10)).unwrap();
            s.history.add(Attempt { answered: true, received: Some(-18), ..tried("K1ABC", 20) }).unwrap();
            s.history.add(Attempt { busy_with: Some("G4ABC".into()), ..tried("W9XYZ", 40) }).unwrap();
            s.history.add(Attempt { answered: true, complete: true, ..tried("KA1ABC", 50) }).unwrap();
        }
        h.window.list = List::Contacts;
        h.frame(vec![]);
        let shown = |h: &Hands| h.window.past.lines.iter().map(|l| (l.call.clone(), l.how.clone())).collect::<Vec<_>>();
        let line = |call: &str, how| (call.to_string(), how);
        let all = [
            line("K1ABC", How::Logged),
            line("KA1ABC", How::Whole),
            line("W9XYZ", How::Busy("G4ABC".into())),
            line("K1ABC", How::Logged),
            line("K1ABC", How::Halfway(Some(-18))),
            line("JA1XYZ", How::Silent(2)),
            line("GM4ABC", How::Logged),
        ];
        assert_eq!(shown(&h), all);
        // The search.
        let top = h.window.list_at.unwrap().min;
        h.press("Find a call sign");
        h.write("k1");
        h.frame(vec![]);
        assert_eq!((h.window.past.find.as_str(), shown(&h).len()), ("K1", 3));
        assert_eq!(h.window.list, List::Contacts);
        h.write("zz");
        h.frame(vec![]);
        assert!(shown(&h).is_empty());
        h.window.past.find.clear();
        h.frame(vec![Event::PointerMoved(pos2(600.0, 200.0))]);
        assert_eq!(shown(&h), all);
        // A station that is there now is chosen with a click, and Enter answers it as always.
        let at = Mode::Ft8.period_of(time::now());
        let heard = Heard::new(armchaircopy::decoder::Decode { text: "CQ KA1ABC FN42".into(), dt: 0.1, hz: 900.0, snr: -9.0 });
        h.window.engine.lock().heard(at, vec![heard], at + 14_000);
        h.window.selected = None;
        let first = top.y + 18.0 + 14.0;
        h.click(300.0, first + 28.0);
        assert_eq!(h.window.selected.as_ref().map(|(_, h)| h.text.as_str()), Some("CQ KA1ABC FN42"));
        // One that is not: then there is nobody to answer.
        h.click(300.0, first);
        assert!(h.window.selected.is_none());
        // Whoever is added while the mouse is over the list waits.
        h.window.engine.lock().history.add(tried("G4ABC", 300)).unwrap();
        h.frame(vec![Event::PointerMoved(pos2(301.0, first))]);
        assert_eq!((shown(&h).len(), h.window.held.as_ref().map(|x| x.new)), (7, Some(1)));
        h.frame(vec![Event::PointerMoved(pos2(600.0, 200.0))]);
        assert_eq!(shown(&h)[0], line("G4ABC", How::Silent(2)));
    }

    #[test]
    fn the_tick_for_the_deep_decode_can_go_from_the_main_screen() {
        let mut h = Hands::new();
        h.window.engine.change(|c| c.show_deep = false);
        h.frame(vec![]);
        h.click(60.0, 780.0);
        assert!(!h.config().deeper);
        h.window.engine.change(|c| c.show_deep = true);
        h.frame(vec![]);
        h.click(60.0, 780.0);
        assert!(h.config().deeper);
    }

    #[test]
    fn every_page_of_the_settings_changes_nothing_by_itself() {
        let mut h = Hands::new();
        h.window.draft.pretend = Some(Default::default());
        let was = h.config();
        for (page, ..) in Page::ALL {
            h.window.open_settings(page);
            h.window.draft.pretend = Some(Default::default());
            (0..4).for_each(|_| h.frame(vec![]));
            assert!(h.config() == was, "{page:?}");
        }
    }

    /// This window on the screen of another PC, with this line.
    fn steering(h: &mut Hands, line: Line) -> Arc<Engine> {
        let own = h.window.own.clone();
        let mirror = own.guest.mirror().unwrap_or_else(|| {
            let m = Engine::mirror(&own);
            m.pretend(own.config());
            m.lock().follow(&own.config());
            m
        });
        let now = time::now();
        let steer = Steer { name: "RADIO-PC".into(), line, now, seen: now, stopping: Default::default(), starting: false, may_send: true, silence_s: 15 };
        own.guest.pretend(mirror.clone(), steer, Default::default());
        (0..3).for_each(|_| h.frame(vec![]));
        own.guest.asked();
        mirror
    }

    #[test]
    fn without_a_line_only_a_stop_can_be_asked() {
        let mut h = Hands::new();
        let m = steering(&mut h, Line::Good);
        assert!(Arc::ptr_eq(&h.window.engine, &m) && h.window.view == View::Main);
        let asked = |h: &Hands| h.window.own.guest.asked();
        h.key(Modifiers::NONE, Key::C);
        h.key(Modifiers::NONE, Key::S);
        assert_eq!(asked(&h), [Act::CallCq, Act::Sending(true)]);
        // The button for sending, and the one for CQ under it.
        h.press("Turn on");
        h.press("Call CQ");
        assert_eq!(asked(&h), [Act::Sending(true), Act::CallCq]);
        // The modes at the top.
        h.click(340.0, 28.0);
        assert_eq!(asked(&h), [Act::Mode(Mode::Ft4)]);

        let m = steering(&mut h, Line::Lost(6000));
        for text in ["Turn on", "Call CQ", "Tone", "Send a text", "Call a station", "Who hears me", "Empty"] {
            h.press(text);
        }
        for at in [(340.0, 28.0), (480.0, 28.0), (400.0, 200.0), (60.0, 780.0)] {
            h.click(at.0, at.1);
        }
        let loudness = h.at("Loudness");
        h.click(loudness.x + 90.0, loudness.y);
        assert!(asked(&h).is_empty());
        // A key is refused, and the note says why.
        let was = m.config();
        h.key(Modifiers::NONE, Key::C);
        h.key(CTRL, Key::F12);
        assert!(m.config() == was && m.lock().note.as_ref().unwrap().1 == "There is no line to the station now.");
        asked(&h);
        // The key for sending always means off now, and Esc is asked for as well.
        h.key(Modifiers::NONE, Key::S);
        h.key(Modifiers::NONE, Key::Escape);
        assert_eq!(asked(&h), [Act::Sending(false), Act::Stop]);
        // When it was on, there is a button for it too.
        m.lock().switch.set(true, time::now());
        h.frame(vec![]);
        h.press("Turn off");
        assert_eq!(asked(&h), [Act::Sending(false)]);
        // Nothing of this went to the program on this PC.
        assert!(!h.window.own.lock().switch.is_on() && h.window.own.config().mode == Mode::Ft8);
    }

    /// A period with these messages in it, so many periods ago.
    fn hears(h: &Hands, ago: i64, texts: &[&str]) -> Ms {
        let at = Mode::Ft8.period_of(time::now()) - ago * Mode::Ft8.period_ms();
        let heard = |t: &&str| Heard::new(armchaircopy::decoder::Decode { text: t.to_string(), dt: 0.1, hz: 900.0, snr: -9.0 });
        h.window.engine.lock().heard(at, texts.iter().map(heard).collect(), at + 14_000);
        at
    }

    #[test]
    fn the_lines_for_you_answer_choose_and_go() {
        let mut h = Hands::opens_with(List::All);
        assert!(h.find("Who calls you, and what you send, is kept here.").is_some());
        let at = hears(&h, 2, &["CQ K1ABC FN42", "PA0BWL W9XYZ EN37", "PA0BWL JA1XYZ PM95"]);
        let answers = |h: &Hands| h.texts.iter().filter(|(t, _)| t == "Answer").map(|(_, r)| r.center()).collect::<Vec<_>>();
        let with = |h: &Hands| h.window.engine.lock().sequence.with().map(|w| w.call.clone());
        (0..3).for_each(|_| h.frame(vec![]));
        assert_eq!(answers(&h).len(), 2);

        // A click on a line chooses that station, whatever list is there, and answers nobody.
        for list in [List::All, List::Callers, List::Here, List::Contacts] {
            h.window.list = list;
            h.frame(vec![]);
            for call in ["W9XYZ", "JA1XYZ"] {
                let line = answers(&h)[usize::from(call == "JA1XYZ")];
                h.click(line.x - 100.0, line.y);
                (0..2).for_each(|_| h.frame(vec![]));
                let (when, chosen) = h.window.selected.clone().unwrap();
                assert_eq!((when, chosen.message.from()), (at, Some(call)), "{list:?}");
                assert_eq!(with(&h), None);
            }
        }
        // Without a contact the button answers at once. The other one is for after the contact, and can be taken back.
        let p = answers(&h)[0];
        h.click(p.x, p.y);
        assert_eq!(with(&h).as_deref(), Some("W9XYZ"));
        h.frame(vec![]);
        let next = |h: &Hands| h.window.engine.lock().next.as_ref().map(|n| n.text.clone());
        assert_eq!(answers(&h).len(), 1, "the station of the contact has no button");
        h.press("Answer");
        assert_eq!((with(&h).as_deref(), next(&h).as_deref()), (Some("W9XYZ"), Some("PA0BWL JA1XYZ PM95")));
        h.frame(vec![]);
        assert!(h.find("After this contact JA1XYZ is answered.").is_some());
        h.press("  Next");
        assert_eq!(next(&h), None);
        assert!(!h.window.engine.lock().switch.is_on(), "sending is a button of its own");

        // They stay when the lists are emptied, and go with their own button. That leaves the lists.
        h.window.engine.lock().erase();
        h.frame(vec![]);
        assert!(h.find("PA0BWL JA1XYZ PM95").is_some());
        hears(&h, 1, &["PA0BWL G4ABC IO91"]);
        h.frame(vec![]);
        h.press("Empty");
        h.frame(vec![]);
        let s = h.window.engine.lock();
        assert!(s.for_you.lines.is_empty() && s.periods.len() == 1);
    }

    #[test]
    fn the_newest_line_for_you_stays_in_sight() {
        let mut h = Hands::opens_with(List::All);
        for i in (2..60).rev() {
            hears(&h, i, &[&format!("PA0BWL K{}ABC FN42", i % 10)]);
            h.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        }
        let panel = |h: &Hands| h.find("For you").unwrap().left();
        let last = |h: &Hands, text: &str| h.texts.iter().any(|(t, r)| t == text && r.left() > panel(h));
        (0..3).for_each(|_| h.frame(vec![]));
        assert!(last(&h, "PA0BWL K2ABC FN42") && !last(&h, "PA0BWL K1ABC EN37"));
        // Also after somebody looked further back.
        let over = pos2(1100.0, 700.0);
        h.frame(vec![Event::PointerMoved(over)]);
        h.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, 400.0), source: egui::MouseWheelSource::Wheel, phase: egui::TouchPhase::Move, modifiers: Modifiers::NONE }]);
        (0..20).for_each(|_| h.frame(vec![]));
        hears(&h, 1, &["PA0BWL W9XYZ EN37"]);
        (0..3).for_each(|_| h.frame(vec![]));
        assert!(!last(&h, "PA0BWL W9XYZ EN37"), "it holds still under the mouse");
        h.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]);
        (0..20).for_each(|_| h.frame(vec![]));
        assert!(last(&h, "PA0BWL W9XYZ EN37"));
    }

    #[test]
    fn the_waterfall_can_be_pulled_higher() {
        let mut h = Hands::opens_with(List::All);
        // The buttons of the lists are right under it.
        let below = |h: &Hands| h.at("Calling now").y;
        let grip = |h: &Hands| pos2(430.0, below(h) - 31.0);
        let usual = below(&h);
        let (from, y) = (grip(&h), usual);
        h.drag(from, from + vec2(0.0, 80.0));
        assert!((below(&h) - y - 80.0).abs() < 1.0, "{} after {y}", below(&h));
        let kept = h.config().fall_high;
        assert!(kept > 300.0);
        // It goes on from there, and never so far that there is no list, or no waterfall.
        for far in [2000.0, -2000.0] {
            let from = grip(&h);
            h.drag(from, from + vec2(0.0, far));
            let kept = h.config().fall_high;
            if far > 0.0 { assert!(760.0 - below(&h) > 170.0 && kept > 380.0, "{kept}") } else { assert_eq!(kept, 110.0) }
        }
        // Another size of the letters leaves its height on the screen alone.
        let from = grip(&h);
        h.drag(from, from + vec2(0.0, 150.0));
        let kept = h.config().fall_high;
        assert_eq!(waterfall::high(690.0, kept), kept);
        // Two quick clicks put the usual height back.
        h.step = 0.02;
        let p = grip(&h);
        h.click(p.x, p.y);
        h.click(p.x, p.y);
        h.frame(vec![]);
        assert!(h.config().fall_high == 0.0 && (below(&h) - usual).abs() < 0.1);
        // In a low window the list keeps its room, whatever was chosen.
        assert_eq!(waterfall::high(500.0, 900.0), 276.0);
        assert!(waterfall::high(500.0, 0.0) < 200.0 && waterfall::high(2000.0, 0.0) == 360.0);
    }

    #[test]
    fn the_loudness_is_one_setting() {
        let mut h = Hands::new();
        let slide = |h: &mut Hands, text: &str, part: f32| {
            let r = h.find(text).unwrap();
            h.click(r.right() + 8.0 + part * 200.0, r.center().y);
            h.frame(vec![]);
        };
        // Sending off, on, and with a contact: always there, and the same number in Settings.
        assert_eq!(h.config().level(), 0.5);
        slide(&mut h, "Loudness", 0.2);
        let first = h.config().level();
        assert!(first < 0.4 && h.config().send_level == first, "{first}");
        let shown = |h: &Hands, level: f32| h.texts.iter().filter(|(t, _)| *t == format!("{:.0}", level * 100.0)).count();
        assert_eq!(shown(&h, first), 1);
        h.window.engine.lock().set_sending(true, time::now());
        h.frame(vec![]);
        slide(&mut h, "Loudness", 0.7);
        let second = h.config().level();
        assert!(second > 0.5, "{second}");
        h.window.draft.pretend = Some(Default::default());
        h.window.engine.pretend(Config { send_to: armchaircopy::config::SendTo::ShackPatch, ..h.config() });
        h.window.open_settings(Page::Sending);
        (0..3).for_each(|_| h.frame(vec![]));
        assert_eq!(shown(&h, second), 2, "in the card and on the page");
        h.window.view = View::Main;
        // Each band its own, when the user wants that.
        h.window.engine.change(|c| c.levels_by_band = true);
        h.frame(vec![]);
        slide(&mut h, "Loudness", 0.3);
        let on_20 = h.config().level();
        h.window.engine.choose_frequency(7_074_000);
        h.frame(vec![]);
        slide(&mut h, "Loudness", 0.8);
        assert!(h.config().level() > on_20);
        h.window.engine.choose_frequency(14_074_000);
        assert_eq!(h.config().level(), on_20);
        // While the tone is on, it is about the tone.
        let now = time::now();
        h.window.engine.lock().on_air = Some(armchaircopy::station::OnAir { what: "a tone".into(), since: now, until: now + 60_000, tuning: true });
        h.frame(vec![]);
        slide(&mut h, "Loudness of the tone", 0.1);
        assert!(h.config().tuning_level() < 0.4 && h.config().level() == on_20);
    }

    #[test]
    fn nothing_covers_something_else_in_any_size() {
        let mut h = Hands::opens_with(List::All);
        h.window.engine.lock().level_db = Some(-18.0);
        h.window.engine.lock().clock.server_says(time::now(), 0.1);
        hears(&h, 1, &["PA0BWL W9XYZ EN37"]);
        let entry = |call: &str, sent: &str| armchaircopy::log::Entry { call: call.into(), grid: Some("EN37".into()), band: "20m".into(), mode: "FT8".into(), sent: sent.into(), received: "-13".into(), began: time::now(), ended: time::now(), ..Default::default() };
        h.window.engine.lock().log = armchaircopy::log::Log::in_memory(vec![entry("KA1ABC", "-09"), entry("GM4ABC/P", "+12")]);
        let mut wrong = in_every_size(&mut h);
        h.window.view = View::Log;
        wrong.extend(in_every_size(&mut h));
        for (page, ..) in Page::ALL {
            h.window.open_settings(page);
            h.window.draft.pretend = Some(Default::default());
            wrong.extend(in_every_size(&mut h).into_iter().map(|w| format!("{w} ({page:?})")));
        }
        h.window.view = View::Main;
        // The longest words there are: everything wrong, and the station is another PC.
        let m = steering(&mut h, Line::Good);
        let steer = h.window.own.guest.steer().unwrap();
        for trouble in [None, Some("no answer".to_string())] {
            let radio = armchaircopy::radio::RadioView { trouble, ..Default::default() };
            let around = armchaircopy::remote::picture::Around { radio: Some(radio), ..Default::default() };
            h.window.own.guest.pretend(m.clone(), steer.clone(), around);
            for (level, fast) in [(Some(0.0), Some(2.0)), (Some(-90.0), None), (None, None)] {
                let mut s = m.lock();
                (s.level_db, s.clock) = (level, Default::default());
                if let Some(f) = fast {
                    s.clock.server_says(time::now(), f);
                }
                s.note = Some((time::now(), "JA1XYZ called you during the last contact, and is answered now.".into()));
                drop(s);
                (0..2).for_each(|_| h.frame(vec![]));
                wrong.extend(in_every_size(&mut h));
            }
        }
        assert!(wrong.is_empty(), "{} times:\n{}", wrong.len(), wrong.join("\n"));
    }

    /// The texts that lie over each other in the bars at the top and the bottom, and above the list.
    fn in_every_size(h: &mut Hands) -> Vec<String> {
        let mut wrong = vec![];
        let start = h.config();
        for language in [armchaircopy::config::Language::English, armchaircopy::config::Language::Dutch] {
            for (size, name) in settings::SIZES {
                for (width, height) in [(960.0, 600.0), (1240.0, 800.0), (1920.0, 1040.0)] {
                    for (mode, activity) in [(Mode::Ft8, Activity::Normal), (Mode::Ft8, Activity::Hound), (Mode::Ft8, Activity::Fox), (Mode::Ft8, Activity::FieldDay), (Mode::Jt65(Default::default()), Activity::Normal), (Mode::Wspr, Activity::Normal)] {
                        for list in [List::All, List::Callers, List::Contacts] {
                            let mut c = Config { language, size, mode, first_list: list, ..start.clone() };
                            c.rules.activity = activity;
                            // The longest one.
                            c.set_dial(if mode == Mode::Wspr { 14_095_600 } else { start.dial });
                            h.window.engine.pretend(c);
                            h.window.engine.lock().follow(&h.window.engine.config());
                            if activity == Activity::Fox {
                                let calls = ["PA0BWL K1ABC FN42", "PA0BWL GM4ABC IO85", "PA0BWL JA1XYZ PM95"];
                                let heard = calls.map(|t| Heard::new(armchaircopy::decoder::Decode { text: t.into(), dt: 0.1, hz: 1900.0, snr: -9.0 }));
                                let s = &mut *h.window.engine.lock();
                                s.fox.heard(&heard, Mode::Ft8.period_of(time::now()), &s.countries, |_| false);
                                assert_eq!(s.fox.list().len(), 3);
                            }
                            h.ctx.set_zoom_factor(size);
                            (h.size, h.width, h.height, h.window.list) = (size, width, height, list);
                            (0..3).for_each(|_| h.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))]));
                            let texts: Vec<_> = h.texts.iter().filter(|(t, _)| !t.is_empty()).collect();
                            for (i, (a, x)) in texts.iter().enumerate() {
                                for (b, y) in &texts[i + 1..] {
                                    // The full part of the bar lies on the bar.
                                    if *a != *b && x.expand2(vec2(1.0, -2.0)).intersects(y.expand2(vec2(1.0, -2.0))) {
                                        wrong.push(format!("{name} {width} {language:?} {mode:?} {activity:?} {list:?}: {a} {x:?} and {b} {y:?}"));
                                    }
                                }
                                if x.right() > width / size {
                                    wrong.push(format!("{name} {width} {language:?}: {a} goes off the screen"));
                                }
                            }
                        }
                    }
                }
            }
        }
        words::speak(armchaircopy::config::Language::English);
        h.window.engine.pretend(start);
        wrong
    }

    #[test]
    fn compact_leaves_normal_alone() {
        let places = |h: &Hands| h.texts.clone();
        let mut h = Hands::opens_with(List::All);
        assert_eq!((h.config().size, settings::SIZES[1]), (1.0, (1.0, "Normal")));
        hears(&h, 1, &["PA0BWL W9XYZ EN37"]);
        (0..3).for_each(|_| h.frame(vec![]));
        let normal = places(&h);
        let (size, name) = settings::SIZES[0];
        assert_eq!((size, name), (0.84, "Compact"));
        // Chosen in Settings, it counts at once, and it is one that is kept.
        h.window.draft.pretend = Some(Default::default());
        h.window.open_settings(Page::Look);
        (0..3).for_each(|_| h.frame(vec![]));
        h.press("Compact");
        assert_eq!(h.config().size, size);
        let mut kept = h.config();
        kept.repair();
        assert_eq!(kept.size, size);
        h.size = size;
        h.window.view = View::Main;
        (0..3).for_each(|_| h.frame(vec![]));
        let row = |t: &[(String, Rect)]| t.iter().find(|(t, _)| t == "PA0BWL W9XYZ EN37").unwrap().1.height();
        assert!((h.ctx.zoom_factor() - size).abs() < 0.001);
        assert!(row(&places(&h)) * size < row(&normal) * 0.9, "smaller letters on the glass");
        // And back.
        h.window.change(|c| c.size = 1.0);
        h.frame(vec![]);
        h.size = 1.0;
        (0..4).for_each(|_| h.frame(vec![]));
        let now = places(&h);
        let still = |t: &str| normal.iter().find(|(x, _)| x == t) == now.iter().find(|(x, _)| x == t);
        for text in ["PA0BWL W9XYZ EN37", "Call CQ", "Loudness", "Calling now", "For you", "Empty", "Who hears me"] {
            assert!(still(text), "{text}");
        }
    }

    #[test]
    fn what_can_only_be_set_at_the_station() {
        use remote::{Whose, whose};
        let not: Vec<_> = settings::GROUPS.iter().filter(|g| whose(g.title) == Whose::Not).map(|g| g.title).collect();
        println!("{not:#?}");
        // Nothing that is missing in the settings, by a slip of the pen.
        assert_eq!(settings::GROUPS.len() - not.len(), remote::MINE.len() + 1 + remote::THEIRS.len());
        // Every page can be drawn on a remote, and changes nothing by itself.
        let mut h = Hands::new();
        let m = steering(&mut h, Line::Good);
        let was = (m.config(), h.window.own.config());
        for (page, ..) in Page::ALL {
            h.window.open_settings(page);
            h.window.draft.pretend = Some(Default::default());
            (0..4).for_each(|_| h.frame(vec![]));
            assert!((m.config(), h.window.own.config()) == was && h.window.own.guest.asked().is_empty(), "{page:?}");
        }
    }

    #[test]
    fn only_new_keeps_who_calls_you() {
        use armchaircopy::decoder::Decode;
        use armchaircopy::log::Log;
        let mut h = Hands::new();
        let at = Mode::Ft8.period_of(time::now());
        h.window.stopped_at = Some(at + 14_500);
        {
            let mut s = h.window.engine.lock();
            let old = armchaircopy::log::Entry { call: "G4ABC".into(), band: s.set.band.clone(), mode: "FT8".into(), began: at, ended: at, ..Default::default() };
            s.log = Log::in_memory(vec![old]);
            s.compare_again();
            let all = ["CQ G4ABC IO91", "PA0BWL G4ABC/P IO91", "CQ K1ABC FN42"];
            let heard = all.map(|t| Heard::new(Decode { text: t.into(), dt: 0.0, hz: 1000.0, snr: -5.0 }));
            s.heard(at, heard.into(), at + 14_000);
        }
        h.frame(vec![]);
        assert_eq!(h.window.left_out, 0);
        h.window.only_new = true;
        h.frame(vec![]);
        // England is in the log, and the United States is new. Whoever calls stays, new or not.
        assert_eq!(h.window.left_out, 1);
        // Nobody was worked yet, so everybody is new.
        h.window.engine.lock().log = Log::in_memory(vec![]);
        h.window.engine.lock().compare_again();
        h.frame(vec![]);
        assert_eq!(h.window.left_out, 0);
    }

    /// Puts a period with these messages in the list.
    fn hear(h: &Hands, at: Ms, texts: &[&str]) {
        use armchaircopy::decoder::Decode;
        let heard = texts.iter().map(|t| Heard::new(Decode { text: t.to_string(), dt: 0.0, hz: 1000.0, snr: -5.0 }));
        h.window.engine.lock().heard(at, heard.collect(), at + 14_000);
    }

    #[test]
    fn the_list_holds_still_under_the_mouse() {
        let mut h = Hands::new();
        let at = Mode::Ft8.period_of(time::now());
        let shown = |h: &Hands| h.window.held.as_ref().map(|x| (x.callers.iter().map(|c| c.call.clone()).collect::<Vec<_>>(), x.new));
        let chosen = |h: &Hands| h.window.selected.as_ref().and_then(|(_, h)| h.message.from().map(String::from));
        h.window.stopped_at = Some(at + 14_500);
        hear(&h, at, &["CQ K1ABC FN42"]);
        h.frame(vec![]);
        let list = h.window.list_at.unwrap();
        // The first row, and a station that comes in above it while the mouse is on its way.
        let row = pos2(list.left() + 60.0, list.top() + 20.0);
        h.frame(vec![Event::PointerMoved(row)]);
        assert_eq!(shown(&h), Some((vec!["K1ABC".into()], 0)));
        h.window.stopped_at = Some(at + 29_500);
        hear(&h, at + 15_000, &["PA0BWL W9XYZ EN37", "CQ G4ABC IO91"]);
        h.frame(vec![]);
        assert_eq!(shown(&h), Some((vec!["K1ABC".into()], 2)));
        // Whoever calls is chosen, but the click goes to what is on the screen.
        assert_eq!(chosen(&h).as_deref(), Some("W9XYZ"));
        h.click(row.x, row.y);
        assert_eq!(chosen(&h).as_deref(), Some("K1ABC"));
        // A list that lies still too long would be old.
        (0..45).for_each(|_| h.frame(vec![]));
        assert_eq!(shown(&h), None);
        h.click(row.x, row.y);
        assert_eq!(chosen(&h).as_deref(), Some("W9XYZ"));
        h.frame(vec![Event::PointerMoved(pos2(600.0, 200.0))]);
        assert_eq!(shown(&h), None);
        // The list with all messages too. It is held as it was, and another list is another matter.
        h.window.list = List::All;
        h.frame(vec![Event::PointerMoved(row)]);
        hear(&h, at + 30_000, &["CQ KA1ABC FN42", "CQ GM4ABC IO85"]);
        h.frame(vec![Event::PointerMoved(row + vec2(1.0, 0.0))]);
        let held = |h: &Hands| h.window.held.as_ref().map(|x| (x.periods.len(), x.new));
        assert_eq!(held(&h), Some((2, 2)));
        h.window.engine.lock().erase();
        h.frame(vec![]);
        assert_eq!(held(&h), None);
    }

    #[test]
    fn the_program_opens_with_the_list_of_the_settings() {
        for list in [List::All, List::Callers, List::Here] {
            let mut h = Hands::opens_with(list);
            assert_eq!(h.window.list, list);
            // The setting is for the next start. What the user looks at now stays.
            h.window.engine.change(|c| c.first_list = if list == List::All { List::Here } else { List::All });
            h.frame(vec![]);
            assert_eq!(h.window.list, list);
            // And another list by hand is not kept.
            let was = h.config();
            h.key(Modifiers::NONE, Key::M);
            assert!(h.window.list != list && h.config() == was);
        }
        // An expedition needs the list of its callers, but may look at another one.
        let mut h = Hands::opens_with(List::All);
        h.window.engine.change(|c| special::begin(c, Activity::Fox));
        h.frame(vec![]);
        assert_eq!(h.window.list, List::Callers);
        h.key(Modifiers::NONE, Key::M);
        assert_eq!(h.window.list, List::All);
        assert_eq!(Config::default().first_list, List::All);
    }

    #[test]
    fn the_keys_in_the_list_of_all_messages() {
        for on_top in [false, true] {
            let mut h = Hands::opens_with(List::All);
            h.window.engine.change(|c| c.newest_on_top = on_top);
            let at = Mode::Ft8.period_of(time::now()) - 60_000;
            let chosen = |h: &Hands| h.window.selected.as_ref().map(|(t, h)| (t - at, h.text.clone()));
            let is = |after: Ms, text: &str| Some((after, text.to_string()));
            h.window.stopped_at = Some(at + 29_500);
            h.key(Modifiers::NONE, Key::ArrowDown);
            assert_eq!(chosen(&h), None);
            hear(&h, at, &["CQ K1ABC FN42", "G4ABC W9XYZ -05"]);
            hear(&h, at + 15_000, &["CQ GM4ABC IO85", "CQ KA1ABC FN42"]);
            h.key(Modifiers::NONE, Key::ArrowDown);
            assert_eq!(chosen(&h), is(15_000, "CQ GM4ABC IO85"));
            h.key(Modifiers::NONE, Key::ArrowDown);
            h.key(Modifiers::NONE, Key::ArrowDown);
            assert_eq!(chosen(&h), if on_top { is(0, "CQ K1ABC FN42") } else { is(15_000, "CQ KA1ABC FN42") });
            (0..9).for_each(|_| h.key(Modifiers::NONE, Key::ArrowUp));
            assert_eq!(chosen(&h), if on_top { is(15_000, "CQ GM4ABC IO85") } else { is(0, "CQ K1ABC FN42") });
            // It stays there while others come in, and goes along when that station calls again.
            hear(&h, at + 30_000, &["CQ G4ABC IO91"]);
            h.window.stopped_at = Some(at + 44_500);
            h.frame(vec![]);
            assert_eq!(chosen(&h).map(|c| c.0), Some(if on_top { 15_000 } else { 0 }));
            hear(&h, at + 45_000, &["CQ K1ABC FN42", "CQ GM4ABC IO85"]);
            h.window.stopped_at = Some(at + 59_500);
            h.frame(vec![]);
            assert_eq!(chosen(&h).map(|c| c.0), Some(45_000));
            h.key(Modifiers::NONE, Key::Enter);
            let with = h.window.engine.lock().sequence.with().map(|w| w.call.clone());
            assert_eq!(with.as_deref(), Some(if on_top { "GM4ABC" } else { "K1ABC" }));
        }
    }

    #[test]
    fn a_choice_ends_with_the_contact_and_with_the_station() {
        use armchaircopy::log::Log;
        for list in [List::All, List::Callers] {
            let mut h = Hands::opens_with(list);
            h.window.engine.lock().log = Log::in_memory(vec![]);
            h.window.engine.change(|c| c.rules.cq_goes_on = false);
            let at = Mode::Ft8.period_of(time::now()) - 600_000;
            let chosen = |h: &Hands| h.window.selected.as_ref().and_then(|(_, h)| h.message.from().map(String::from));
            let logged = |h: &Hands| h.window.engine.lock().log.entries.len();
            // Their period with these messages, and then ours, in which the program sends what is due.
            let mut n = 0;
            let mut round = |h: &mut Hands, texts: &[&str]| {
                let t = at + n * 30_000;
                n += 1;
                h.window.stopped_at = Some(t + 14_500);
                hear(h, t, texts);
                h.frame(vec![]);
                h.window.stopped_at = Some(t + 15_500);
                let mut s = h.window.engine.lock();
                if s.sequence.to_send(t + 15_000).is_some() {
                    s.sequence.sent();
                }
                drop(s);
                hear(h, t + 15_000, &[]);
                h.frame(vec![]);
                t
            };
            // A CQ in the list, and Enter.
            let t = round(&mut h, &["CQ K1ABC FN42", "CQ G4ABC IO91"]);
            let pick = |h: &mut Hands, at: Ms, text: &str| {
                let heard = h.window.engine.lock().periods.iter().find(|p| p.at == at).and_then(|p| p.heard.iter().find(|h| h.text == text)).cloned();
                h.window.selected = heard.map(|x| (at, x));
                h.frame(vec![]);
            };
            pick(&mut h, t, "CQ K1ABC FN42");
            assert_eq!(chosen(&h).as_deref(), Some("K1ABC"));
            h.key(Modifiers::NONE, Key::Enter);
            h.frame(vec![]);
            assert!(chosen(&h).is_none() && h.window.engine.lock().sequence.with().is_some_and(|w| w.call == "K1ABC"));
            round(&mut h, &[]);
            round(&mut h, &["PA0BWL K1ABC -10"]);
            let t = round(&mut h, &["PA0BWL K1ABC RR73", "CQ GM4ABC IO85"]);
            assert_eq!((logged(&h), chosen(&h)), (1, None), "{list:?}");
            // What is chosen while a contact runs stays for after it.
            pick(&mut h, t, "CQ GM4ABC IO85");
            round(&mut h, &["CQ GM4ABC IO85"]);
            assert!(h.window.engine.lock().sequence.step().is_none());
            assert_eq!(chosen(&h).as_deref(), Some("GM4ABC"));
            // A CQ of ours, and a caller that it takes. After that contact nobody is chosen: not the first, and not the caller.
            let mut s = h.window.engine.lock();
            s.call_cq(t + 60_000);
            s.sequence.set_even(!Mode::Ft8.is_even(at));
            drop(s);
            round(&mut h, &["CQ GM4ABC IO85"]);
            round(&mut h, &["PA0BWL W9XYZ EN37"]);
            assert_eq!((h.window.engine.lock().sequence.with().map(|w| w.call.clone()).as_deref(), chosen(&h)), (Some("W9XYZ"), None));
            round(&mut h, &["PA0BWL W9XYZ R-07"]);
            round(&mut h, &[]);
            assert!(h.window.engine.lock().sequence.step().is_none());
            assert_eq!((logged(&h), chosen(&h)), (2, None), "{list:?}");
            // Nor does it stay when that station is not heard any more.
            let t = round(&mut h, &["CQ JA1XYZ PM95", "K1ABC VK3ABC QF22"]);
            pick(&mut h, t, if list == List::All { "K1ABC VK3ABC QF22" } else { "CQ JA1XYZ PM95" });
            let who = chosen(&h);
            assert!(who.is_some(), "{list:?}");
            (0..2).for_each(|_| _ = round(&mut h, &[]));
            assert_eq!(chosen(&h), who);
            (0..2).for_each(|_| _ = round(&mut h, &[]));
            assert_eq!(chosen(&h), None, "{list:?}");
        }
    }

    #[test]
    fn a_click_among_all_messages_goes_to_what_is_on_the_screen() {
        let mut h = Hands::opens_with(List::All);
        h.window.engine.change(|c| (c.newest_on_top, c.period_lines) = (true, false));
        let at = Mode::Ft8.period_of(time::now()) - 30_000;
        let chosen = |h: &Hands| h.window.selected.as_ref().map(|(_, h)| h.text.clone());
        h.window.stopped_at = Some(at + 14_500);
        hear(&h, at, &["CQ K1ABC FN42", "CQ G4ABC IO91"]);
        h.frame(vec![]);
        let list = h.window.list_at.unwrap();
        // The first message, and one that comes in above it while the mouse is on its way.
        let row = pos2(list.left() + 200.0, list.top() + 30.0);
        h.frame(vec![Event::PointerMoved(row)]);
        h.window.stopped_at = Some(at + 29_500);
        hear(&h, at + 15_000, &["CQ GM4ABC IO85"]);
        h.click(row.x, row.y);
        assert_eq!(chosen(&h).as_deref(), Some("CQ K1ABC FN42"));
        // The mouse is away for a moment.
        h.frame(vec![Event::PointerMoved(pos2(600.0, 200.0))]);
        h.click(row.x, row.y);
        assert_eq!(chosen(&h).as_deref(), Some("CQ GM4ABC IO85"));
    }

    #[test]
    fn a_caller_in_the_list_of_all_messages() {
        use armchaircopy::station::Event;
        let mut h = Hands::opens_with(List::All);
        let at = Mode::Ft8.period_of(time::now()) - 15_000;
        h.window.stopped_at = Some(at + 14_500);
        h.window.engine.lock().events.clear();
        hear(&h, at, &["CQ K1ABC FN42", "PA0BWL W9XYZ EN37"]);
        // The sound begins with this event, whatever the window shows.
        let calls = h.window.engine.lock().events.iter().filter(|e| matches!(e, Event::Calls(c) if c == "W9XYZ")).count();
        assert_eq!(calls, 1);
        // Whoever calls is chosen, so Enter answers.
        h.frame(vec![]);
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!(h.window.engine.lock().sequence.with().map(|w| w.call.clone()).as_deref(), Some("W9XYZ"));
    }

    #[test]
    fn a_newer_version_waits_for_a_click_and_for_the_contact() {
        use armchaircopy::update::{Stage, Why};
        let mut h = Hands::new();
        let stage = |h: &Hands| h.window.engine.updates.state.lock().unwrap().stage.clone();
        // The buttons stand at the right of the line at the top.
        let click_all = |h: &mut Hands| (0..60).for_each(|i| h.click(890.0 - 4.0 * i as f32, 82.0));
        click_all(&mut h);
        assert_eq!(stage(&h), Stage::Idle);
        h.window.engine.change(|c| c.updates.newest = Some("99.0.0".into()));
        (0..9).for_each(|_| h.frame(vec![]));
        assert_eq!(stage(&h), Stage::Idle, "nothing happens by itself");
        // Not a word about it during a contact.
        h.window.engine.lock().call("K1ABC", None, time::now());
        click_all(&mut h);
        assert_eq!(stage(&h), Stage::Idle);
        assert!(!h.window.engine.updates.state.lock().unwrap().later);
        h.window.engine.lock().stop(time::now());
        h.window.engine.lock().events.clear();
        // From the right: Later comes first, and then the line is gone until the next start.
        click_all(&mut h);
        assert!(h.window.engine.updates.state.lock().unwrap().later && stage(&h) == Stage::Idle);
        h.window.engine.updates.state.lock().unwrap().later = false;
        (0..45).rev().for_each(|i| {
            if stage(&h) == Stage::Idle {
                h.click(890.0 - 4.0 * i as f32, 82.0);
            }
        });
        assert_eq!(stage(&h), Stage::Asking);
        h.window.engine.updates.set_stage(Stage::Refused(Why::Busy));
        click_all(&mut h);
        assert_eq!(stage(&h), Stage::Idle);
        let opened = std::mem::take(&mut *h.window.engine.pages.lock().unwrap());
        assert!(opened.iter().all(|p| p == "https://github.com/maferick/armchaircopy/releases/tag/v99.0.0"), "{opened:?}");
    }

    #[test]
    fn a_question_before_a_cq_for_others() {
        [List::Callers, List::All].into_iter().for_each(asks_in);
    }

    fn asks_in(list: List) {
        let mut h = Hands::opens_with(list);
        let at = Mode::Ft8.period_of(time::now()) - 15_000;
        h.window.stopped_at = Some(at + 14_500);
        let with = |h: &Hands| h.window.engine.lock().sequence.with().map(|w| w.call.clone());
        let step = |h: &Hands| h.window.engine.lock().sequence.step();
        hear(&h, at, &["CQ NA GM4ABC IO85"]);
        h.key(Modifiers::NONE, Key::ArrowDown);
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!((h.window.asking.as_deref(), step(&h)), (Some("GM4ABC"), None));
        // Away with it, and the station is still chosen.
        h.key(Modifiers::NONE, Key::Escape);
        assert!(h.window.asking.is_none() && h.window.selected.is_some() && step(&h).is_none());
        // A key that is held down is no answer.
        let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        [true, true, true, false].into_iter().for_each(|down| h.frame(vec![enter(down)]));
        assert_eq!((h.window.asking.as_deref(), step(&h)), (Some("GM4ABC"), None));
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!((h.window.asking.as_deref(), with(&h).as_deref()), (None, Some("GM4ABC")));
        h.key(Modifiers::NONE, Key::Escape);
        // Now it calls everybody, so the question is gone.
        h.key(Modifiers::NONE, Key::ArrowDown);
        h.key(Modifiers::NONE, Key::Enter);
        assert!(h.window.asking.is_some());
        hear(&h, at + 30_000, &["CQ GM4ABC IO85"]);
        h.window.stopped_at = Some(at + 44_500);
        h.frame(vec![]);
        h.frame(vec![]);
        assert!(h.window.asking.is_none());
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!(with(&h).as_deref(), Some("GM4ABC"));
        h.key(Modifiers::NONE, Key::Escape);
        // The user wants no questions.
        hear(&h, at + 60_000, &["CQ NA GM4ABC IO85"]);
        h.window.stopped_at = Some(at + 74_500);
        h.window.engine.pretend(Config { ask_directed: false, ..h.config() });
        h.window.selected = None;
        h.key(Modifiers::NONE, Key::ArrowDown);
        h.key(Modifiers::NONE, Key::Enter);
        assert_eq!((h.window.asking.as_deref(), with(&h).as_deref()), (None, Some("GM4ABC")));
    }

    #[test]
    fn the_page_of_a_station_opens_only_on_a_click() {
        use armchaircopy::log::Entry;
        use armchaircopy::pages::Site;
        let mut h = Hands::new();
        let at = Mode::Ft8.period_of(time::now()) - 15_000;
        h.window.stopped_at = Some(at + 14_500);
        let past = |band: &str, days: i64| Entry { call: "K1ABC".into(), band: band.into(), began: at - days * 86_400_000, ended: at - days * 86_400_000, ..Entry::default() };
        h.window.engine.lock().log = armchaircopy::log::Log::in_memory(vec![past("20m", 400), past("40m", 3), past("20m", 30)]);
        hear(&h, at, &["CQ PJ4/K1ABC", "CQ W9XYZ EN37"]);
        let opened = |h: &Hands| std::mem::take(&mut *h.window.engine.pages.lock().unwrap());
        // The button is at the right of the call sign, in the panel on the right.
        for (site, address) in [(Site::HamQth, Some("https://www.hamqth.com/K1ABC")), (Site::Qrz, Some("https://www.qrz.com/db/K1ABC")), (Site::None, None)] {
            h.window.engine.change(|c| c.site = site);
            h.window.selected = None;
            h.window.selected = h.window.engine.lock().periods.back().and_then(|p| Some((p.at, p.heard.iter().find(|h| h.message.from() == Some("PJ4/K1ABC"))?.clone())));
            (0..5).for_each(|_| h.frame(vec![]));
            let found = h.window.before.as_ref().unwrap().found.clone();
            assert_eq!(found, Some((at - 3 * 86_400_000, vec!["20m".to_string(), "40m".into()])));
            assert!(opened(&h).is_empty(), "nothing opens by itself");
            // How high it is depends on the text above it. The answer is further down.
            (0..9).for_each(|i| h.click(1175.0, 170.0 + 9.0 * i as f32));
            let mut all = opened(&h);
            all.dedup();
            assert_eq!(all, address.map(String::from).into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn who_hears_me_opens_the_map_only_on_a_click() {
        let mut h = Hands::new();
        let opened = |h: &Hands| std::mem::take(&mut *h.window.engine.pages.lock().unwrap());
        let find = |h: &mut Hands, x: f32, y: std::ops::Range<i32>| {
            y.step_by(14).for_each(|y| h.click(x, y as f32));
            let mut all = opened(h);
            all.dedup();
            all
        };
        (0..5).for_each(|_| h.frame(vec![]));
        assert!(opened(&h).is_empty(), "nothing opens by itself");
        let map = "https://pskreporter.info/pskmap.html#preset&callsign=PA0BWL&txrx=tx&timerange=3600".to_string();
        // Below the contact.
        assert_eq!(find(&mut h, 1150.0, 345..470), std::slice::from_ref(&map));
        // And in the guide, right after the advice. On this screen the whole guide fits.
        (h.window.view, h.height) = (View::Guide, 6000.0);
        h.frame(vec![]);
        assert_eq!(find(&mut h, 90.0, 3000..5900), [map]);
        h.height = 800.0;
        h.window.view = View::Main;
        h.window.engine.pretend(Config { call: String::new(), ..h.config() });
        assert!(find(&mut h, 1150.0, 345..470).is_empty());
    }

    #[test]
    fn being_an_expedition_with_the_keys() {
        use armchaircopy::decoder::Decode;
        let mut h = Hands::new();
        h.window.engine.change(|c| {
            c.mode = Mode::Ft4;
            special::begin(c, Activity::Fox);
            c.fox.at_once = 2;
        });
        assert_eq!(h.config().mode, Mode::Ft8);
        h.key(Modifiers::NONE, Key::C);
        assert!(!h.window.engine.lock().fox.on, "not on the normal frequency");
        h.window.engine.change(|c| c.set_dial(14_095_000));
        h.key(Modifiers::NONE, Key::C);
        let at = Mode::Ft8.period_of(time::now()) / 30_000 * 30_000 + 15_000;
        let all = ["PA0BWL G4ABC IO91", "PA0BWL K1ABC FN42", "PA0BWL W9XYZ EN37"];
        let heard: Vec<Heard> = all.map(|t| Heard::new(Decode { text: t.into(), dt: 0.0, hz: 1500.0, snr: -5.0 })).into();
        h.window.engine.lock().heard(at, heard, at + 14_000);
        h.frame(vec![]);
        h.key(Modifiers::NONE, Key::Enter);
        {
            let s = h.window.engine.lock();
            assert!(s.fox.on && !s.switch.is_on());
            assert_eq!((s.fox.line.len(), s.fox.calling()), (2, 1));
        }
        // A click in the list picks somebody too.
        let texts = |h: &Hands| h.window.engine.lock().fox.line.iter().map(|l| l.call.clone()).collect::<Vec<_>>();
        h.press("W9XYZ");
        assert_eq!(texts(&h), ["G4ABC", "K1ABC", "W9XYZ"]);
        h.key(Modifiers::NONE, Key::Escape);
        assert!(!h.window.engine.lock().fox.on && texts(&h).is_empty());
    }

    #[test]
    fn the_language_changes_at_once() {
        let mut h = Hands::new();
        h.window.engine.change(|c| c.language = armchaircopy::config::Language::Dutch);
        h.frame(vec![]);
        assert_eq!(tr("Settings"), "Instellingen");
        // The English words of WSJT-X still find something.
        h.window.draft.pretend = Some(Default::default());
        h.key(Modifiers::NONE, Key::F2);
        h.window.draft.find = "watchdog".into();
        h.frame(vec![]);
        words::speak(armchaircopy::config::Language::English);
    }
}
