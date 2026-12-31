//! The panel on the right: the switch for sending, and the contact in progress.

use eframe::egui::{self, Align, Button, Color32, Label, Layout, RichText, Stroke, Ui, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::contact::{Respond, Step, Turn};
use armchaircopy::decoder::tones_of;
use armchaircopy::log::{Entry, PROPAGATION};
use armchaircopy::message::{is_call, is_whole_call, report};
use armchaircopy::{pages, place};
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, hms, moment, read_moment};

use super::special::sent_and_got;
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, Extra, Window, field_line, small};
use armchaircopy::remote::act::Act;

pub fn card<R>(ui: &mut Ui, fill: Color32, edge: Color32, show: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(8.0).inner_margin(14.0);
    frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            show(ui)
        })
        .inner
}

/// What the log says about a station.
pub struct Before {
    /// The call sign, until when, and how long the log was.
    of: (String, Ms, usize),
    /// When it was, and the bands.
    pub found: Option<(Ms, Vec<String>)>,
}

/// The contact in the form for the log, and its times while somebody types them.
pub struct Form {
    /// Which contact it is, whatever is changed in the form.
    of: (String, Ms),
    entry: Entry,
    began: String,
    ended: String,
}

impl Form {
    fn new(e: &Entry) -> Form {
        Form { of: (e.call.clone(), e.began), entry: e.clone(), began: moment(e.began, true), ended: moment(e.ended, true) }
    }

    /// Takes over the times that were typed. False if they cannot be right.
    fn take_times(&mut self) -> bool {
        for (text, at) in [(&self.began, &mut self.entry.began), (&self.ended, &mut self.entry.ended)] {
            let Some(new) = read_moment(text) else { return false };
            if moment(*at, true) != moment(new, true) {
                *at = new;
            }
        }
        self.entry.began <= self.entry.ended
    }
}

/// What a button is for: the one thing to do now, going on the air, or something else.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Main,
    Air,
    Other,
}

pub fn wide(ui: &mut Ui, kind: Kind, enabled: bool, text: String, key: &str) -> bool {
    let (fill, ink) = match kind {
        Kind::Main => (Some(RING), Some(ON_BRASS)),
        Kind::Air => (Some(RED), Some(Color32::WHITE)),
        Kind::Other => (None, None),
    };
    let (font, height) = if kind == Kind::Other { (strong(15.0), 34.0) } else { (strong(19.0), 52.0) };
    let paint = |t: RichText| if let Some(i) = ink.filter(|_| enabled) { t.color(i) } else { t };
    let mut button = Button::new(paint(rich(text).font(font))).min_size(vec2(ui.available_width(), height));
    button = button.shortcut_text(paint(rich(key).font(body(13.0))));
    if let Some(f) = fill.filter(|_| enabled) {
        button = button.fill(f);
    }
    ui.add_enabled(enabled, button).clicked()
}

impl Window {
    pub fn contact(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        self.switch(ui, s, config);
        ui.add_space(4.0);
        let room = ui.available_height();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let top = ui.cursor().top();
            if s.to_log.is_some() || self.form.is_some() {
                self.log_form(ui, s);
            }
            if !config.mode.has_contacts() {
                self.beacon(ui, s, config);
            } else if s.is_fox() {
                self.fox(ui, s, config);
            } else if !self.question(ui, s) || s.sequence.step().is_some() {
                self.progress(ui, s, config);
            }
            self.extras(ui, s, config);
            // An expedition has the list of its callers, and in WSPR nobody calls.
            if config.mode.has_contacts() && !s.is_fox() {
                let used = ui.cursor().top() - top;
                self.for_you(ui, s, (room - used - 2.0).max(super::for_you::LEAST));
            }
        });
    }

    /// The loudness of what goes out, or of the tone while that is on. The same setting as under Sending.
    pub fn loudness(&mut self, ui: &mut Ui, s: &Station, config: &Config, on: bool) {
        let c = pal(ui.ctx());
        field_line(ui, |ui| {
            if self.is_lost() {
                ui.disable();
            }
            let tuning = s.on_air.as_ref().is_some_and(|a| a.tuning);
            ui.label(rich(if tuning { "Loudness of the tone" } else { "Loudness" }).font(body(13.0)).color(if on { Color32::WHITE } else { c.muted }));
            if on {
                // Grey does not show on red.
                let w = &mut ui.visuals_mut().widgets;
                w.inactive.bg_fill = Color32::from_black_alpha(110);
                w.inactive.fg_stroke.color = Color32::WHITE;
                w.inactive.weak_bg_fill = c.panel;
            }
            let was = if tuning { config.tuning_level() } else { config.level() };
            let mut percent = was * 100.0;
            ui.spacing_mut().slider_width = (ui.available_width() - 66.0).max(60.0);
            ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).step_by(1.0).max_decimals(0).suffix(tr(" %")));
            let level = percent / 100.0;
            if (level - was).abs() > 0.001 {
                self.change(move |c| if tuning { c.set_tuning_level(level) } else { c.set_level(level) });
            }
        });
    }

    /// What is needed now and then: a tone, a text, or a station that did not call.
    fn extras(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        ui.add_space(2.0);
        if self.is_lost() {
            ui.disable();
        }
        ui.horizontal_wrapped(|ui| {
            // Four in a row.
            ui.style_mut().text_styles.insert(egui::TextStyle::Button, body(14.0));
            ui.spacing_mut().button_padding.x = 7.0;
            ui.spacing_mut().item_spacing.x = 5.0;
            let tuning = s.on_air.as_ref().is_some_and(|a| a.tuning);
            let r = ui.add_enabled(s.switch.is_on() || tuning, Button::new(tr(if tuning { "Stop tone" } else { "Tone" })).selected(tuning));
            let r = r.on_hover_text(tr("A steady tone to tune an antenna with. It stops by itself after 12 seconds."));
            if r.on_disabled_hover_text(tr("Turn sending on first")).clicked() {
                self.tune(s);
            }
            for (extra, text) in [(Extra::Text, "Send a text"), (Extra::Call, "Call a station")] {
                // The Fox only answers, and WSPR has nothing to say.
                if extra == Extra::Call && s.is_fox() || !config.mode.has_contacts() {
                    continue;
                }
                if ui.add(Button::new(tr(text)).selected(self.extra == Some(extra))).clicked() {
                    self.extra = (self.extra != Some(extra)).then_some(extra);
                    self.typed.clear();
                }
            }
            if config.mode.has_contacts() {
                self.who_hears_me(ui, config, "Who hears me");
            }
        });
        if let Some(text) = &s.free {
            small(ui, format!("\"{text}\" goes out once, instead of your next message."), c.muted);
        }
        let Some(extra) = self.extra.filter(|_| config.mode.has_contacts()) else { return };
        let hint = if extra == Extra::Text { "TNX 73 GL" } else { "K1ABC" };
        let (mut go, mut picked) = (false, None);
        field_line(ui, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.typed).hint_text(tr(hint)).char_limit(34).desired_width(170.0));
            go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            self.typed.make_ascii_uppercase();
            let text = self.typed.trim();
            let fits = if extra == Extra::Text { tones_of(config.mode, text).is_some() } else { is_call(text) };
            go = (go | ui.add_enabled(fits, Button::new(tr(if extra == Extra::Text { "Send" } else { "Call" }))).clicked()) && fits;
            if extra == Extra::Text {
                ui.menu_button(icon::CARET_DOWN, |ui| {
                    for m in &config.macros {
                        if ui.button(tr(m)).clicked() {
                            picked = Some(m.clone());
                            ui.close();
                        }
                    }
                });
            }
        });
        if let Some(p) = picked {
            self.typed = p;
        }
        let long = !self.typed.trim().is_empty() && extra == Extra::Text && tones_of(config.mode, self.typed.trim()).is_none();
        small(ui, if extra == Extra::Text { "At most 13 letters, digits and + - . / ?" } else { "For a station that you heard in another way" }, if long { c.warn_text } else { c.muted });
        if go {
            let text = std::mem::take(&mut self.typed).trim().to_string();
            self.extra = None;
            self.want(if extra == Extra::Text { Act::Say(text) } else { Act::Call(text) });
        }
    }

    /// The way to the map of PSK Reporter, with everybody who heard this station.
    pub fn who_hears_me(&mut self, ui: &mut Ui, config: &Config, text: &str) {
        let address = pages::who_hears(&config.call).filter(|_| is_whole_call(&config.call));
        let r = ui.add_enabled(address.is_some(), Button::new(tr(text)));
        let hint = "Opens the map of PSK Reporter in your browser, with every station that heard you in the last hour and told that website. It sees your call sign then.";
        if r.on_hover_text(tr(hint)).on_disabled_hover_text(tr("Fill in your call sign first")).clicked()
            && let Some(a) = address
        {
            self.work(move |e, _| e.open_page(a));
        }
    }

    /// A contact that waits for the user before it goes in the log.
    fn log_form(&mut self, ui: &mut Ui, s: &Station) {
        let c = pal(ui.ctx());
        // A newer contact takes the place of an older one.
        if let Some(e) = s.to_log.as_ref().filter(|e| self.form.as_ref().is_none_or(|f| (&f.of.0, f.of.1) != (&e.call, e.began))) {
            self.form = Some(Form::new(e));
        }
        let Some(form) = &mut self.form else { return };
        let right = form.take_times();
        let Form { entry: e, began, ended, .. } = form;
        let mut done = None;
        card(ui, c.row, LAMP, |ui| {
            ui.label(rich(format!("{} for your log", e.call)).font(strong(19.0)));
            small(ui, format!("{}  {}", e.band, e.mode), c.muted);
            egui::Grid::new("log form").num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
                let mut grid = e.grid.clone().unwrap_or_default();
                let mut line = |name: &str, text: &mut String| {
                    ui.label(rich(name).color(c.muted));
                    ui.add(egui::TextEdit::singleline(text).desired_width(170.0));
                    ui.end_row();
                };
                line("Began (UTC)", began);
                line("Ended (UTC)", ended);
                line("Name", &mut e.name);
                line("Locator", &mut grid);
                line("You sent", &mut e.sent);
                line("You got", &mut e.received);
                line("Your power (W)", &mut e.power);
                line("Comment", &mut e.comment);
                line("Operator", &mut e.operator);
                if !e.exchange_sent.is_empty() || !e.exchange_received.is_empty() {
                    line("Contest, sent", &mut e.exchange_sent);
                    line("Contest, got", &mut e.exchange_received);
                }
                e.grid = Some(grid.trim().to_string()).filter(|g| !g.is_empty());
                ui.label(rich("Way of travel").color(c.muted));
                let now = PROPAGATION.iter().find(|(k, _)| *k == e.propagation).map_or("Not known", |(_, n)| n);
                egui::ComboBox::from_id_salt("propagation").selected_text(tr(now)).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut e.propagation, String::new(), tr("Not known"));
                    for (k, name) in PROPAGATION {
                        ui.selectable_value(&mut e.propagation, k.into(), tr(name));
                    }
                });
                ui.end_row();
            });
            if !right {
                small(ui, "A time looks like 2026-12-28 14:05:30, and the end comes after the start.", c.warn_text);
            }
            let there = !self.steer.as_ref().is_some_and(|s| matches!(s.line, armchaircopy::remote::guest::Line::Lost(_)));
            if wide(ui, Kind::Main, right && there, "Put it in the log".into(), "") {
                done = Some(true);
            }
            if wide(ui, Kind::Other, there, "Do not log it".into(), "") {
                done = Some(false);
            }
        });
        ui.add_space(4.0);
        let Some(keep) = done else { return };
        let Some(Form { entry: e, .. }) = self.form.take() else { return };
        self.want(Act::Log(keep.then(|| Box::new(e))));
        if keep {
            // The same power and so on next time.
            self.change(|_| ());
        }
    }

    /// The call sign, the way to its page, and whether it is in the log since before this time.
    pub fn who(&mut self, ui: &mut Ui, s: &Station, call: &str, grid: &str, until: Ms) {
        let c = pal(ui.ctx());
        ui.horizontal(|ui| {
            ui.label(rich(call).font(strong(26.0)));
            ui.label(rich(grid).font(body(16.0)).color(c.muted));
            let site = s.set.site;
            if let Some(address) = site.page_of(call) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.button(tr(format!("{}  Page", icon::ARROW_SQUARE_OUT)));
                    if r.on_hover_text(tr(format!("Opens the page of this station on {} in your browser", site.name()))).clicked() {
                        self.work(move |e, _| e.open_page(address));
                    }
                });
            }
        });
        // A long log is not read again for every screen.
        let of = (call.to_string(), until, s.log.entries.len());
        if self.before.as_ref().is_none_or(|b| b.of != of) {
            self.before = Some(Before { of, found: s.log.before(call, until) });
        }
        if let Some(Before { found: Some((last, bands)), .. }) = &self.before {
            let day = &moment(*last, false)[..10];
            small(ui, if bands.is_empty() { format!("Worked before, last on {day}.") } else { format!("Worked before, last on {day}: {}", bands.join(", ")) }, c.good_text);
        }
    }

    /// For whom a CQ is, and when it goes out.
    fn cq_choices(&mut self, ui: &mut Ui, config: &Config) {
        let was = config.rules.clone();
        let mut rules = was.clone();
        field_line(ui, |ui| {
            let c = pal(ui.ctx());
            // With a bar next to it there is a little less room.
            if ui.available_width() < 300.0 {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.spacing_mut().button_padding.x = 6.0;
            }
            let everybody = if rules.activity.cq().is_empty() || config.mode.is_slow() { "everybody" } else { rules.activity.cq() };
            ui.label(rich("CQ for").font(body(13.0)).color(c.muted));
            let shown = if rules.wanted.is_empty() { everybody } else { &rules.wanted }.to_string();
            egui::ComboBox::from_id_salt("wanted").selected_text(tr(shown)).width(72.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut rules.wanted, String::new(), tr(everybody));
                // The slow modes have room for two letters.
                for w in ["DX", "EU", "NA", "SA", "AS", "AF", "OC", "TEST", "POTA", "SOTA"].into_iter().filter(|w| w.len() == 2 || !config.mode.is_slow()) {
                    ui.selectable_value(&mut rules.wanted, w.into(), tr(w));
                }
            });
            ui.label(rich("in").font(body(13.0)).color(c.muted));
            let turns = [(Turn::Next, "next period"), (Turn::Even, "even periods"), (Turn::Odd, "odd periods")];
            let shown = turns.iter().find(|(t, _)| *t == rules.turn).map_or("", |(_, n)| n);
            egui::ComboBox::from_id_salt("turn").selected_text(tr(shown)).width(84.0).show_ui(ui, |ui| {
                for (t, name) in turns {
                    ui.selectable_value(&mut rules.turn, t, tr(name));
                }
            });
        });
        if rules != was {
            self.change(move |c| (c.rules.wanted, c.rules.turn) = (rules.wanted, rules.turn));
        }
    }

    fn switch(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        if self.sending_unknown(ui, s, config).is_some() {
            return;
        }
        let on = s.switch.is_on();
        let (fill, edge, ink) = if on { (RED, RED, Color32::WHITE) } else { (c.row, c.edge, c.ink) };
        card(ui, fill, edge, |ui| {
            ui.horizontal(|ui| {
                let title = match () {
                    _ if s.on_air.is_some() && s.output.on_air() => "On the air now",
                    _ if s.on_air.is_some() => "Practice: sending now",
                    _ if on && s.output.on_air() => "Sending is on",
                    _ if on => "Practice: sending is on",
                    _ => "Sending is off",
                };
                ui.label(rich(title).font(strong(20.0)).color(ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.add_enabled(on || self.may_turn_on(), Button::new(tr(if on { "Turn off" } else { "Turn on" })));
                    if r.clicked() {
                        self.want(Act::Sending(!on));
                    }
                });
            });
            let to = match &s.sending_by {
                Some(who) if on => format!("Turned on from {who}. {}", s.output.name()),
                _ => s.output.name(),
            };
            small(ui, to, if on { ink } else { c.muted });
            if !on && !self.may_turn_on() {
                small(ui, format!("Only somebody at {} can turn it on. There is a tick for that in its settings, Remote control.", self.far().unwrap_or_default()), c.warn_text);
            }
            // Every key and click starts this again, so it only shows when it matters.
            let left = s.switch.goes_off().map(|t| (t - self.now()).max(0)).filter(|l| *l < 3 * 60_000);
            if s.last_one {
                small(ui, "Goes off after this contact.", ink);
            }
            if let Some(ms) = left {
                small(ui, format!("Goes off in {}:{:02}. Any key or click keeps it on.", ms / 60_000, ms / 1000 % 60), ink);
            }
            self.loudness(ui, s, config, on);
        });
    }

    fn progress(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let lost = self.is_lost();
        let ready = !s.recording && is_whole_call(&config.call) && !lost;
        let on = s.switch.is_on() && !lost;
        let Some(now) = s.sequence.step() else {
            // What was just finished, for two minutes.
            if let Some(e) = s.log.entries.last().filter(|e| (0..120_000).contains(&(self.now() - e.ended))) {
                card(ui, c.row, LAMP, |ui| {
                    ui.label(rich(format!("{}  {} is in your log", icon::CHECK, e.call)).font(strong(17.0)).color(c.good_text));
                    let [sent, got] = sent_and_got(e);
                    small(ui, format!("You sent {sent} and got {got}, at {}.", hms(e.ended)), c.muted);
                });
            }
            let chosen = self.selected.clone().and_then(|(at, h)| Some((h.message.from()?.to_string(), at, h)));
            let can_call = ready && !config.here().is_empty();
            let hound = s.sequence.is_hound();
            if hound {
                self.proof(ui, s);
            }
            if let Some((who, at, h)) = chosen {
                card(ui, c.row, c.edge, |ui| {
                    small(ui, "Chosen", c.muted);
                    ui.scope(|ui| {
                        if lost {
                            ui.disable();
                        }
                        self.who(ui, s, &who, "", Ms::MAX);
                        small(ui, h.text.clone(), c.muted);
                    });
                    ui.add_space(4.0);
                    if wide(ui, Kind::Main, ready, if hound { format!("Call {who}") } else { format!("Answer {who}") }, "Enter") {
                        self.todo.push(Do::Answer(at, h));
                    }
                    if !hound && wide(ui, Kind::Other, can_call, "Call CQ instead".into(), "C") {
                        self.want(Act::CallCq);
                    }
                });
            } else if hound {
                card(ui, c.row, c.edge, |ui| {
                    ui.label(rich("You call an expedition").font(strong(17.0)));
                    small(ui, "Click it in the list as soon as it calls CQ, or type its call sign below. You only see what is said below 1000 Hz.", c.muted);
                    small(ui, "Nothing there? It may use SuperFox. This program cannot read that.", c.muted);
                    ui.add_space(4.0);
                    if wide(ui, Kind::Main, ready, "Call a station".into(), "Ctrl+L") {
                        self.extra = Some(Extra::Call);
                    }
                });
            } else {
                card(ui, c.row, c.edge, |ui| {
                    ui.label(rich("No contact now").font(strong(17.0)));
                    small(ui, "Click a station in the list to answer it, or call CQ yourself.", c.muted);
                    ui.add_space(4.0);
                    if wide(ui, Kind::Main, can_call, "Call CQ".into(), "C") {
                        self.want(Act::CallCq);
                    }
                    ui.add_enabled_ui(!lost, |ui| self.cq_choices(ui, config));
                });
            }
            return;
        };
        card(ui, c.row, c.edge, |ui| {
            match s.sequence.with() {
                None => {
                    ui.label(rich("Calling CQ").font(strong(20.0)));
                    let text = match config.rules.respond {
                        Respond::Strongest => "The strongest station that answers is taken.",
                        Respond::Farthest => "The farthest station that answers is taken.",
                        Respond::Ask => "Whoever answers appears in the list. You choose.",
                    };
                    small(ui, text, c.muted);
                    // Who answers can be chosen while the CQ goes on.
                    if let Some((at, h)) = self.selected.clone().filter(|(_, h)| h.kinds.contains(&armchaircopy::worked::Kind::CallsYou)) {
                        let who = h.message.from().unwrap_or_default().to_string();
                        if wide(ui, Kind::Main, ready, format!("Answer {who}"), "") {
                            self.todo.push(Do::Answer(at, h));
                        }
                    }
                }
                Some(w) => {
                    self.who(ui, s, &w.call, w.grid.as_deref().unwrap_or(""), w.began);
                    if let Some(way) = w.grid.as_deref().and_then(|g| place::describe_way(config.here(), g, config.miles)) {
                        small(ui, way, c.muted);
                    }
                    let theirs = match (&w.exchange, w.received) {
                        (Some((_, got)), _) => got.clone(),
                        (_, Some(r)) => format!("{} dB", report(r)),
                        _ => "not yet".into(),
                    };
                    let contest = config.rules.activity.is_contest() && !config.mode.is_slow();
                    egui::Grid::new("reports").num_columns(2).spacing(vec2(16.0, 2.0)).show(ui, |ui| {
                        ui.label(rich("You hear them at").color(c.muted));
                        let mut db = w.sent;
                        let value = egui::DragValue::new(&mut db).range(-30..=30).suffix(tr(" dB")).custom_formatter(|n, _| report(n as i32));
                        if ui.add_enabled(!lost, value).on_hover_text(tr("The report that you give. Drag it, or click and type.")).changed() {
                            self.want(Act::Report(db));
                        }
                        ui.end_row();
                        ui.label(rich(if contest { "They gave you" } else { "They hear you at" }).color(c.muted));
                        ui.label(rich(theirs).font(strong(15.0)));
                        ui.end_row();
                    });
                }
            }
            ui.add_space(6.0);
            // Whoever called CQ sends other messages than whoever answered.
            let called = matches!(now, Step::Cq | Step::Report | Step::RogerBye);
            let steps = if called { [Step::Cq, Step::Report, Step::RogerBye] } else { [Step::Answer, Step::RReport, Step::Bye] };
            let hound = s.sequence.is_hound();
            // An expedition needs no goodbye.
            for step in steps.into_iter().filter(|step| !hound || *step != Step::Bye) {
                let done = step < now;
                let text = if step == Step::Report && now == Step::Cq { "(the report)".into() } else { s.sequence.text_at(step) };
                let text = if step == Step::RogerBye && now == Step::Cq { if config.mode.is_slow() { "(RRR)" } else { "(RR73)" }.into() } else { text };
                ui.horizontal(|ui| {
                    let (mark, color) = match () {
                        _ if done => (icon::CHECK, c.good_text),
                        _ if step == now => (icon::ARROW_RIGHT, c.ink),
                        _ => (icon::DOT_OUTLINE, c.muted),
                    };
                    ui.label(rich(mark).font(body(16.0)).color(color));
                    let font = if step == now { strong(16.0) } else { body(16.0) };
                    let text = rich(text).font(font).color(if step == now { c.ink } else { c.muted });
                    let can = s.sequence.with().is_some() && step != now && !lost;
                    let r = ui.add(Label::new(text).truncate().sense(if can { egui::Sense::click() } else { egui::Sense::hover() }));
                    if can && r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tr("Click to send this message next.")).clicked() {
                        self.want(Act::Choose { step, at_once: false });
                    }
                });
            }
            if hound {
                small(ui, "The contact is complete when RR73 comes.", c.muted);
                self.proof(ui, s);
            }
            ui.add_space(6.0);
            let most = s.sequence.most_tries();
            let tries = s.sequence.tries();
            let text = match s.sends_next_at(self.now()) {
                _ if lost => String::new(),
                _ if s.sequence.is_complete() && s.to_log.is_none() => "This contact is complete and in the log.".into(),
                _ if !s.switch.is_on() => "Nothing goes out, because sending is off.".into(),
                _ if !config.rules.auto && tries > 0 && now != Step::Cq => "Click the message that has to go out next.".into(),
                Some(at) if tries == 0 => format!("Goes out at {}.", hms(at)),
                Some(at) if s.calls_on() => format!("Sent {tries} times. Next at {}.", hms(at)),
                Some(at) => format!("Sent {tries} of at most {most} times. Next at {}.", hms(at)),
                None => String::new(),
            };
            ui.add(Label::new(tr(text)).wrap());
            if let (true, Some(w), Some(with)) = (s.calls_on(), s.sequence.with(), s.sequence.busy_with()) {
                small(ui, format!("{} is in contact with {with}. You keep calling.", w.call), c.muted);
            }
            if let Some(who) = s.next.as_ref().and_then(|n| n.heard().message.from().map(String::from)) {
                small(ui, format!("After this contact {who} is answered."), c.muted);
            }
            ui.add_space(4.0);
            if !on && !lost && !s.sequence.is_complete() && wide(ui, Kind::Air, ready && self.may_turn_on(), "Turn sending on".into(), "S") {
                self.want(Act::Sending(true));
            }
            let what = if now == Step::Cq || s.calls_on() { "Stop calling" } else { "Stop this contact" };
            if wide(ui, if on { Kind::Main } else { Kind::Other }, true, what.into(), "Esc") {
                self.want(Act::Stop);
            }
            // Without sending there is nothing to end, and the settings can say it for every contact.
            if on && !config.off_after_bye {
                let mut last = s.last_one;
                let text = if now == Step::Cq { "Stop after the next contact" } else { "Stop after this contact" };
                let hint = "The contact is finished, and then sending goes off. Only this time. For every contact, it is in Settings, Sending, Safety.";
                ticks(ui, |ui| ui.checkbox(&mut last, tr(text)).on_hover_text(tr(hint)));
                if last != s.last_one {
                    self.want(Act::LastOne(last));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_in_the_form() {
        let at = read_moment("2026-12-28 14:05:30").unwrap();
        let mut f = Form::new(&Entry { began: at + 7, ended: at + 60_007, ..Entry::default() });
        assert!(f.take_times());
        assert_eq!((f.entry.began, f.entry.ended), (at + 7, at + 60_007), "nothing was typed, so nothing changes");
        f.began = "2026-12-28 14:04".into();
        assert!(f.take_times());
        assert_eq!(f.entry.began, at - 90_000);
        f.ended = "2026-12-28 14:0".into();
        assert!(!f.take_times());
        f.ended = "2026-12-28 14:00:00".into();
        assert!(!f.take_times(), "it cannot end before it begins");
    }
}
