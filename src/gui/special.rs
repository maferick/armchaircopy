//! Everything for contests and expeditions: the settings, the panel and the list of the Fox, and how it goes.

use eframe::egui::{self, Align, Button, DragValue, Label, Layout, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::{Config, PROOF_URL};
use armchaircopy::contest::{Activity, Paper, is_field_day, is_state};
use armchaircopy::fox::{MOST_AT_ONCE, Order, code_at};
use armchaircopy::log::Entry;
use armchaircopy::message::report;
use armchaircopy::mode::Mode;
use armchaircopy::remote::act::Act;
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, hms, moment, now};

use super::contact::{Kind, card, wide};
use super::files::Pick;
use super::settings::{Page, choose, muted, named, tick, typed};
use super::theme::*;
use super::words::{rich, tr};
use super::{Window, field_line, small};

const ALL: [Activity; 9] = [
    Activity::Normal,
    Activity::Hound,
    Activity::Fox,
    Activity::WwDigi,
    Activity::ArrlDigi,
    Activity::NaVhf,
    Activity::EuVhf,
    Activity::FieldDay,
    Activity::Roundup,
];

/// What each one is, in one line.
fn about(a: Activity) -> &'static str {
    match a {
        Activity::Normal => "Reports and locators, as on every day.",
        Activity::Hound => "You call an expedition that answers several stations at once.",
        Activity::Fox => "You are that expedition.",
        Activity::WwDigi => "Stations give their locator. CQ WW.",
        Activity::ArrlDigi | Activity::NaVhf => "Stations give their locator. CQ TEST.",
        Activity::EuVhf => "A report, a number and the whole locator. CQ TEST.",
        Activity::FieldDay => "Your class and section, such as 1D DX. CQ FD.",
        Activity::Roundup => "A report with your state, or with a number. CQ RU. Before, it was called RTTY Roundup.",
    }
}

/// Something else than normal contacts, or back. Expeditions like this are only in FT8.
pub fn begin(c: &mut Config, a: Activity) {
    c.rules.activity = a;
    if matches!(a, Activity::Hound | Activity::Fox) {
        c.set_mode(Mode::Ft8);
    }
}

pub fn activity(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let color = pal(ui.ctx()).muted;
    let mut now = c.rules.activity;
    ticks(ui, |ui| {
        egui::Grid::new("activities").num_columns(2).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
            for a in ALL {
                ui.radio_value(&mut now, a, tr(a.name()));
                ui.label(rich(about(a)).font(body(13.0)).color(color));
                ui.end_row();
            }
        });
    });
    if now != c.rules.activity {
        begin(c, now);
    }
    if now == Activity::EuVhf && c.here().len() < 6 {
        small(ui, "For this contest your locator needs six characters. Fill that in under Your station.", pal(ui.ctx()).warn_text);
    }
}

pub fn in_a_contest(w: &mut Window, ui: &mut Ui, s: &Station, c: &mut Config) {
    named(ui, "Field Day", |ui| {
        let right = |t: &str| is_field_day(&t.to_uppercase());
        if !typed(ui, "field day", &mut c.rules.field_day, 90.0, "1D DX", right) {
            muted(ui, "Such as 2A EMA");
        }
        c.rules.field_day.make_ascii_uppercase();
        muted(ui, "Transmitters, class and section. Outside America: 1D DX.");
    });
    named(ui, "FT Roundup", |ui| {
        typed(ui, "state", &mut c.rules.state, 90.0, "DX", |t| is_state(&t.to_uppercase()));
        c.rules.state.make_ascii_uppercase();
        muted(ui, "Your state or province. DX sends a number instead.");
    });
    named(ui, "Next number", |ui| {
        let was = s.sequence.number as i64;
        let mut n = was;
        ui.add_enabled(c.rules.activity.is_contest(), DragValue::new(&mut n).range(1..=7999));
        c.numbers_more += n - was;
        muted(ui, "It goes up with each contact in the log.");
    });
    let since = if c.contest_since == 0 { "The count has no beginning yet: every contact of this contest is in it.".into() } else { format!("Counting since {} UTC.", moment(c.contest_since, false)) };
    muted(ui, since);
    let again = "Click once more. Nothing goes out of your log.";
    w.twice(ui, "Begin a new contest", again.into(), |e, now| e.change(|c| (c.contest_since, c.numbers_more) = (now, 0)));
}

fn pick(ui: &mut Ui, id: &str, now: &mut String, all: &[(&str, &str)]) {
    let shown = all.iter().find(|(k, _)| k == now).map_or(now.as_str(), |(_, n)| n).to_string();
    egui::ComboBox::from_id_salt(id).selected_text(tr(shown)).width(170.0).show_ui(ui, |ui| {
        for (k, name) in all {
            ui.selectable_value(now, k.to_string(), tr(name));
        }
    });
}

const BANDS: [(&str, &str); 11] = [
    ("ALL", "All bands"),
    ("160M", "160m"),
    ("80M", "80m"),
    ("40M", "40m"),
    ("20M", "20m"),
    ("15M", "15m"),
    ("10M", "10m"),
    ("6M", "6m"),
    ("2M", "2m"),
    ("432", "70cm"),
    ("1.2G", "23cm"),
];

pub fn paper(w: &mut Window, ui: &mut Ui, s: &Station, c: &mut Config) {
    muted(ui, "The makers of a contest want your contacts in a file of the kind Cabrillo. This goes on top of it. It stays on this PC until you send the file yourself.");
    let usual = c.rules.activity.usual_id();
    let p: &mut Paper = &mut c.paper;
    let any = |_: &str| true;
    named(ui, "Name of the contest", |ui| {
        typed(ui, "contest name", &mut p.contest, 170.0, usual, any);
        muted(ui, "As the makers write it");
    });
    named(ui, "Section or state", |ui| typed(ui, "location", &mut p.location, 170.0, "DX", any));
    named(ui, "Operators", |ui| pick(ui, "operator", &mut p.operator, &[("SINGLE-OP", "One"), ("MULTI-OP", "More than one"), ("CHECKLOG", "Not for a place in the list")]));
    named(ui, "Transmitters", |ui| pick(ui, "radios", &mut p.radios, &[("ONE", "One"), ("TWO", "Two"), ("LIMITED", "Limited"), ("UNLIMITED", "Any number"), ("SWL", "Only listening")]));
    named(ui, "Power", |ui| pick(ui, "power", &mut p.power, &[("HIGH", "High"), ("LOW", "Low"), ("QRP", "Very low (QRP)")]));
    named(ui, "Help from others", |ui| pick(ui, "assisted", &mut p.assisted, &[("NON-ASSISTED", "None"), ("ASSISTED", "Yes, such as PSK Reporter")]));
    named(ui, "Bands", |ui| pick(ui, "bands", &mut p.band, &BANDS));
    named(ui, "Claimed score", |ui| typed(ui, "score", &mut p.score, 170.0, "what this program counts", any));
    for (name, value) in [("Call signs", &mut p.operators), ("Club", &mut p.club), ("Your name", &mut p.name), ("Street", &mut p.street), ("Town and country", &mut p.town)] {
        named(ui, name, |ui| typed(ui, name, value, 260.0, "", any));
    }
    let n = s.in_contest().len();
    if ui.add_enabled(n > 0, Button::new(tr("Save the file for the makers..."))).clicked() {
        w.pick_file(Pick::SaveContest);
    }
    muted(ui, format!("Contacts in this contest: {n}."));
}

pub fn calling(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    muted(ui, "An expedition answers below 1000 Hz, and you call above that. Your report goes out by itself where the expedition answered you.");
    tick(ui, &mut c.hear_hounds, "Also show who else is calling, above 1000 Hz");
    // That is something that the station PC asks.
    if w.far().is_some() {
        return;
    }
    tick(ui, &mut c.proof_ask, "Check on the internet whether the expedition is the real one");
    if c.proof_ask {
        named(ui, "Address", |ui| {
            let right = |t: &str| t.is_empty() || t.starts_with("https://") || t.starts_with("http://127.0.0.1:");
            typed(ui, "proof address", &mut c.proof_url, 260.0, PROOF_URL, right);
            if c.proof_url.is_empty() {
                c.proof_url = PROOF_URL.into();
            }
        });
    }
    muted(ui, "Some expeditions send a code now and then. The program asks this address whether it is right, with only their call sign, the time and the code.");
    muted(ui, "Many expeditions use SuperFox now. This program cannot read that: you see nothing of it. Use another program for those.");
}

pub fn being(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let f = &mut c.fox;
    named(ui, "Answer at once", |ui| {
        let all: Vec<(u32, String)> = (1..=MOST_AT_ONCE).map(|n| (n, n.to_string())).collect();
        choose(ui, &mut f.at_once, &all.iter().map(|(n, t)| (*n, t.as_str())).collect::<Vec<_>>());
    });
    muted(ui, "They share your power: with two at once each is four times weaker, and with five 25 times.");
    named(ui, "Callers in the list", |ui| ui.add(DragValue::new(&mut f.show).range(5..=200)));
    tick(ui, &mut f.more_cqs, "Call CQ more often, about every fourth time");
    tick(ui, &mut f.again, "Also answer stations that are in the log on this band");
    named(ui, "A text of your own", |ui| {
        let right = |t: &str| t.is_empty() || armchaircopy::decoder::tones_of(Mode::Ft8, &t.to_uppercase()).is_some();
        typed(ui, "fox text", &mut f.text, 170.0, "QSY 14095 KHZ", right);
        f.text.make_ascii_uppercase();
    });
    ui.add_enabled_ui(!f.text.is_empty(), |ui| tick(ui, &mut f.send_text, "Send it every time, as one of the messages"));
}

pub fn proving(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    muted(ui, "A pirate can use the call sign of an expedition, but does not know its key. With a key, a code goes out now and then that callers can check.");
    named(ui, "Your key", |ui| {
        if c.proof_key.is_empty() {
            let mut key = String::new();
            typed(ui, "proof key", &mut key, 260.0, "letters A to Z and digits 2 to 7", |t| t.is_empty() || code_at(t, 0).is_some());
            if !key.is_empty() {
                c.proof_key = armchaircopy::secret::protect(key.as_bytes()).unwrap_or_default();
            }
        } else {
            ui.label(tr("Kept, in a form that only this PC can read"));
            if ui.button(tr("Remove")).clicked() {
                (c.proof_key, c.fox.prove) = (String::new(), false);
            }
        }
    });
    ui.add_enabled_ui(!c.proof_key.is_empty(), |ui| {
        tick(ui, &mut c.fox.prove, "Send the code");
        named(ui, "Once in every", |ui| ui.add(DragValue::new(&mut c.fox.prove_every).range(1..=20).suffix(tr(" times"))));
    });
}

fn done(s: &Station, now: Ms) -> (usize, usize) {
    let ours = || s.log.entries.iter().filter(|e| e.activity == Activity::Fox.name());
    (ours().count(), ours().filter(|e| e.ended > now - 3_600_000).count())
}

impl Window {
    /// Shows in every screen that something special goes on. A click leads to it.
    pub fn special(&mut self, ui: &mut Ui, config: &Config) -> bool {
        let a = config.rules.activity;
        if a == Activity::Normal {
            return false;
        }
        let idle = matches!(a, Activity::Hound | Activity::Fox) && config.mode != Mode::Ft8 || config.mode.is_slow();
        let text = rich(a.name()).font(strong(15.0)).color(ON_BRASS);
        let hint = if idle { "This does not work in the mode of now. You make normal contacts." } else { "You do not make normal contacts now. Click to change that." };
        if ui.add(Button::new(text).fill(if idle { AMBER.gamma_multiply(0.5) } else { AMBER })).on_hover_text(tr(hint)).clicked() {
            self.open_settings(Page::Special);
        }
        true
    }

    /// The choice in the menu.
    pub fn special_menu(&mut self, ui: &mut Ui, config: &Config) {
        ui.menu_button(tr("Contest or expedition"), |ui| {
            for a in ALL {
                if ui.add(Button::new(tr(a.name())).selected(config.rules.activity == a)).on_hover_text(tr(about(a))).clicked() {
                    self.change(move |c| begin(c, a));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(tr("More about this...")).clicked() {
                self.open_settings(Page::Special);
                ui.close();
            }
        });
    }

    /// What an expedition said to prove itself.
    pub fn proof(&self, ui: &mut Ui, s: &Station) {
        let c = pal(ui.ctx());
        let Some((_, call, right)) = s.proof.as_ref().filter(|(at, ..)| self.now() - at < 30 * 60_000) else { return };
        let (text, color) = match right {
            Some(true) => (format!("{call} is the real one: its code is right."), c.good_text),
            Some(false) => (format!("Careful: the code of {call} is wrong. This may be somebody else."), c.warn_text),
            None => (format!("Nobody could say whether the code of {call} is right."), c.muted),
        };
        small(ui, text, color);
    }

    /// The panel of the Fox, in the place of one contact.
    pub fn fox(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let (f, on) = (&s.fox, s.switch.is_on());
        let busy = s.on_usual_place();
        card(ui, c.row, c.edge, |ui| {
            ui.label(rich(if f.on { "The expedition is on" } else { "You are the expedition" }).font(strong(20.0)));
            if busy {
                small(ui, "This is the normal frequency of FT8. An expedition may not be here. Choose another one at the top.", c.warn_text);
            } else if !f.on {
                small(ui, "You call CQ, pick who is answered, and the rest goes by itself. You send in even periods, between 300 and 900 Hz.", c.muted);
            }
            let (all, hour) = done(s, self.now());
            small(ui, format!("Contacts as Fox: {all}. In the last hour: {hour}."), c.muted);
            let there = !self.is_lost();
            ui.add_space(4.0);
            if !f.on {
                if wide(ui, Kind::Main, !s.recording && !busy && there, "Begin with CQ".into(), "C") {
                    self.want(Act::CallCq);
                }
            } else {
                if !on && wide(ui, Kind::Air, self.may_turn_on(), "Turn sending on".into(), "S") {
                    self.want(Act::Sending(true));
                }
                let next = config.fox.at_once as usize;
                if wide(ui, Kind::Main, f.calling() > 0 && there, format!("Answer the next {next}"), "Enter") {
                    self.want(Act::FoxPick(next));
                }
                if wide(ui, Kind::Other, true, "Stop, and forget who was next".into(), "Esc") {
                    self.want(Act::Stop);
                }
            }
            ui.add_enabled_ui(there, |ui| self.fox_choices(ui, config));
        });
        ui.add_space(4.0);
        let mut drop = None;
        if !f.working.is_empty() {
            card(ui, c.row, c.edge, |ui| {
                small(ui, "In contact", c.muted);
                for w in &f.working {
                    let state = match () {
                        _ if w.complete => (format!("{}  in the log", icon::CHECK), c.good_text),
                        _ if let Some(r) = w.received => (format!("says {}. RR73 is next", report(r)), c.ink),
                        _ => (format!("report sent {} of 3 times", w.reports), c.muted),
                    };
                    line(ui, &w.hound.call, &state.0, state.1, &mut drop);
                }
            });
            ui.add_space(4.0);
        }
        if !f.line.is_empty() {
            card(ui, c.row, c.edge, |ui| {
                small(ui, "Next in line", c.muted);
                for h in &f.line {
                    line(ui, &h.call, &format!("{} dB", report(h.db)), c.muted, &mut drop);
                }
            });
            ui.add_space(4.0);
        }
        if let Some(call) = drop {
            self.want(Act::FoxDrop(call));
        }
    }

    fn fox_choices(&mut self, ui: &mut Ui, config: &Config) {
        let c = pal(ui.ctx());
        let mut f = config.fox.clone();
        field_line(ui, |ui| {
            ui.label(rich("CQ for").font(body(13.0)).color(c.muted));
            let shown = if f.wanted.is_empty() { "everybody" } else { &f.wanted }.to_string();
            egui::ComboBox::from_id_salt("fox wanted").selected_text(tr(shown)).width(84.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut f.wanted, String::new(), tr("everybody"));
                for w in ["EU", "NA", "SA", "AS", "AF", "OC", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"] {
                    ui.selectable_value(&mut f.wanted, w.into(), tr(w));
                }
            })
            .response
            .on_hover_text(tr("A continent, or the digit in the call sign. Others that call are not listed."));
            ui.label(rich("At once").font(body(13.0)).color(c.muted));
            ui.add(DragValue::new(&mut f.at_once).range(1..=MOST_AT_ONCE));
        });
        if f != config.fox {
            self.change(move |c| c.fox = f);
        }
    }

    /// Everybody who calls the Fox. A click puts somebody in the line.
    pub fn fox_list(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let mut f = config.fox.clone();
        let narrow = ui.available_width() < 480.0;
        let calling = rich(format!("Calling now: {}", s.fox.calling())).font(body(13.0)).color(c.muted);
        field_line(ui, |ui| {
            let shown = Order::ALL.iter().find(|(o, _)| *o == f.order).map_or("", |(_, n)| n);
            egui::ComboBox::from_id_salt("fox order").selected_text(tr(shown)).width(if narrow { 130.0 } else { 200.0 }).truncate().show_ui(ui, |ui| {
                for (o, name) in Order::ALL {
                    ui.selectable_value(&mut f.order, o, tr(name));
                }
            });
            ui.label(rich("Not stronger than").font(body(13.0)).color(c.muted));
            ui.add(DragValue::new(&mut f.most_db).range(-15..=30).suffix(tr(" dB")));
            if !narrow {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(calling.clone()));
            }
        });
        if narrow {
            ui.label(calling);
        }
        if f != config.fox {
            self.change(move |c| c.fox = f);
        }
        let held = self.held.as_ref().map(|h| h.hounds.clone());
        let all = held.as_ref().map_or_else(|| s.fox.list(), |h| h.iter().collect());
        if all.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(rich("Nobody is calling now").font(strong(20.0)));
                ui.add(Label::new(rich("Whoever calls you above 1000 Hz appears here.").font(body(16.0)).color(c.muted)));
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, 34.0, all.len(), |ui, range| {
            for i in range {
                let h = all[i];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                let r = r.on_hover_text(tr("Click to put this station in the line. With the right button it goes first."));
                let p = ui.painter();
                let row = rect.shrink2(vec2(0.0, 1.5));
                p.rect_filled(row, 5.0, if r.hovered() { c.hover } else { c.row });
                if (i as u32) < config.fox.at_once {
                    // These are the ones for the large button.
                    p.rect_filled(egui::Rect::from_min_size(row.min, vec2(4.0, row.height())), 2.0, RING);
                }
                let far = match (h.km, config.miles) {
                    (0.0, _) => String::new(),
                    (km, true) => format!("{:.0} mi", km / 1.609344),
                    (km, false) => format!("{km:.0} km"),
                };
                let country = s.countries.of(&h.call, false).map(|c| c.name.clone()).unwrap_or_default();
                let waits = format!("since {}", &hms(h.since)[..5]);
                let db = format!("{} dB", report(h.db));
                let grid = h.grid.clone().unwrap_or_default();
                // Where each one starts, as part of the width. Without room, the country and the locator go.
                let at = if narrow { [0.02, 1.0, 1.0, 0.33, 0.56, 0.76] } else { [0.02, 0.22, 0.46, 0.56, 0.72, 0.86] };
                let cells = [(h.call.clone(), strong(18.0), c.ink), (country, body(14.0), c.muted), (grid, body(14.0), c.muted), (far, body(14.0), c.muted), (db, strong(15.0), c.ink), (waits, body(13.0), c.muted)];
                for (k, (text, font, color)) in cells.into_iter().enumerate().filter(|(k, _)| at[*k] < 1.0) {
                    let next = at[k + 1..].iter().find(|x| **x < 1.0).unwrap_or(&1.0);
                    super::fit::cut(ui, pos2(rect.left() + at[k] * rect.width(), rect.center().y), (next - at[k]) * rect.width() - 6.0, &text, font, color);
                }
                if r.clicked() || r.secondary_clicked() {
                    let (call, first) = (h.call.clone(), r.secondary_clicked());
                    self.want(Act::FoxTake { call, first });
                }
            }
        });
    }

    /// How the contest goes, above the log.
    pub fn contest_score(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let a = config.rules.activity;
        if !a.is_contest() {
            return;
        }
        let k = s.score(self.now());
        card(ui, c.row, LAMP, |ui| {
            const FILE: &str = "Save the file for the makers...";
            const NEW: &str = "New contest, and the form...";
            let button = |ui: &Ui, text| super::fit::text_width(ui, text, body(16.0)) + 40.0;
            let beside = ui.available_width() > super::fit::text_width(ui, a.name(), strong(19.0)) + button(ui, FILE) + button(ui, NEW);
            let mut buttons = |ui: &mut Ui| {
                if ui.add_enabled(k.contacts > 0, Button::new(tr(FILE))).clicked() {
                    self.pick_file(Pick::SaveContest);
                }
                if ui.button(tr(NEW)).clicked() {
                    self.open_settings(Page::Special);
                }
            };
            if beside {
                ui.horizontal(|ui| {
                    ui.label(rich(a.name()).font(strong(19.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), buttons);
                });
            } else {
                ui.label(rich(a.name()).font(strong(19.0)));
                ui.horizontal_wrapped(|ui| buttons(ui));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = if ui.available_width() < 560.0 { 16.0 } else { 26.0 };
                let mut one = |value: String, name: &str| {
                    let wide = super::fit::text_width(ui, name, body(13.0)).max(super::fit::text_width(ui, &value, strong(24.0))) + 1.0;
                    ui.allocate_ui_with_layout(vec2(wide, 43.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(rich(value).font(strong(24.0)));
                        small(ui, name, c.muted);
                    });
                };
                one(k.contacts.to_string(), "contacts");
                one(k.last_hour.to_string(), "in the last hour");
                one(k.band_changes.to_string(), "band changes in that hour");
                if let Some(points) = k.points {
                    one(points.to_string(), "points");
                }
                if let Some(times) = k.times {
                    one(times.to_string(), if a == Activity::Roundup { "states and countries" } else { "fields" });
                }
                if let Some(total) = k.total() {
                    one(total.to_string(), "score");
                }
            });
            let text = match a {
                Activity::NaVhf => "The points of this contest are not counted here. The makers count them from your file.",
                _ => "Our own count, to see how it goes. The makers of the contest count again from your file.",
            };
            small(ui, text, c.muted);
            if k.twice > 0 {
                small(ui, format!("Twice on the same band: {}. Those count once.", k.twice), c.muted);
            }
        });
        ui.add_space(4.0);
    }
}

/// What a contact says besides reports.
pub fn sent_and_got(e: &Entry) -> [String; 2] {
    let one = |report: &str, exchange: &str| if exchange.is_empty() { report.to_string() } else { exchange.to_string() };
    [one(&e.sent, &e.exchange_sent), one(&e.received, &e.exchange_received)]
}

fn line(ui: &mut Ui, call: &str, state: &str, color: egui::Color32, drop: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.label(rich(call).font(strong(16.0)));
        ui.label(rich(state).font(body(13.0)).color(color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button(icon::X).on_hover_text(tr("Do not answer this station")).clicked() {
                *drop = Some(call.into());
            }
        });
    });
}

/// The file for the makers of the contest of now.
pub fn contest_file(s: &Station) -> String {
    let id = s.contest_id();
    let id = if id.is_empty() { s.set.rules.activity.name().to_uppercase().replace(' ', "-") } else { id };
    armchaircopy::contest::cabrillo(&s.set.paper, &id, &s.set.call, s.set.here(), s.score(now()).total(), &s.in_contest())
}
