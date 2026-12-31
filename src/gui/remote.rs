//! Steering another PC, and being steered: the bar at the top, and the page in the settings.

use std::net::Ipv4Addr;
use std::sync::Arc;

use eframe::egui::{self, Align, Button, Color32, DragValue, Frame, Id, Label, Layout, Margin, RichText, Sense, Stroke, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::remote::act::Act;
use armchaircopy::remote::guest::{self, Line};
use armchaircopy::remote::host;
use armchaircopy::remote::{SILENCE_S, addresses};
use armchaircopy::station::Station;
use armchaircopy::time::hms;

use super::settings::{Page, muted, tick};
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, View, Window, field_line, small};

/// What the page shows, when it is not asked from the program: for pictures.
#[derive(Clone, Default)]
pub struct Pretend {
    pub host: host::View,
    pub guest: guest::View,
    pub addresses: Vec<(Ipv4Addr, bool)>,
}

/// In the settings, while this PC steers another one: these belong to this PC.
pub const MINE: [&str; 13] = [
    "A sound when somebody calls you", "F1 to F6", "The page of a station", "Colours", "Colours and size", "Language", "The main screen", "Lists", "Waterfall", "Newer versions",
    "Keys", "About", HERE,
];
/// And these are of the station, and can be changed from here.
pub const THEIRS: [&str; 15] = [
    "How hard to look for messages", "Deep decode (experimental)", "Slow modes", SENDING, "Your place in the waterfall", "WSPR", "How a contact goes",
    "Whom you call", "Your own texts", "What you do", "In a contest", "The form for the makers of the contest", "When you call an expedition", "When you are the expedition", "Where the modes are",
];
pub const HERE: &str = "Let another PC steer this one";
pub const THERE: &str = "Steer another PC from here";
/// On a remote only the loudness is left of it.
pub const SENDING: &str = "Where your sound goes";

/// Whose a part of the settings is, on the screen of a remote.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Whose {
    Mine,
    Theirs,
    /// Only at the station PC itself.
    Not,
}

pub fn whose(title: &str) -> Whose {
    match title {
        _ if title == THERE || MINE.contains(&title) => Whose::Mine,
        _ if THEIRS.contains(&title) => Whose::Theirs,
        _ => Whose::Not,
    }
}

/// Next to every heading in the settings of a remote: which PC this changes.
pub fn tag(ui: &mut Ui, whose: Whose, far: &str) {
    let c = pal(ui.ctx());
    let (fill, edge, ink, text) = match whose {
        Whose::Theirs => (c.notice, c.notice_edge, c.ink, format!("{}  Changes {far}", icon::BROADCAST)),
        _ => (Color32::TRANSPARENT, c.edge, c.muted, format!("{}  Only this PC", icon::LAPTOP)),
    };
    let frame = Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(6.0).inner_margin(Margin::symmetric(8, 2));
    frame.show(ui, |ui| ui.label(rich(text).font(body(13.0)).color(ink)));
}

fn lamp(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

impl Window {
    /// The PC that this one steers now, by its name.
    pub fn far(&self) -> Option<&str> {
        self.steer.as_ref().map(|s| s.name.as_str())
    }

    /// Nothing is heard of it, so nobody here knows how things are there.
    pub fn is_lost(&self) -> bool {
        self.steer.as_ref().is_some_and(|s| matches!(s.line, Line::Lost(_)))
    }

    /// The screen is that of the PC that is steered, or that of this one.
    pub fn follow_remote(&mut self) {
        let mirror = self.own.guest.mirror();
        self.steer = mirror.as_ref().and_then(|_| self.own.guest.steer());
        let to = mirror.filter(|_| self.steer.is_some()).unwrap_or_else(|| self.own.clone());
        if Arc::ptr_eq(&to, &self.engine) {
            return;
        }
        let began = Arc::ptr_eq(&self.engine, &self.own);
        self.engine = to;
        (self.selected, self.asking, self.before, self.newest, self.held, self.form) = (None, None, None, None, None, None);
        (self.from_line, self.newest_line, self.pull) = (None, None, None);
        (self.extra, self.sure, self.draft.loaded) = (None, None, false);
        (self.fall, self.past) = Default::default();
        if began {
            self.view = View::Main;
        } else if Arc::ptr_eq(&self.engine, &self.own) && self.own.guest.view().said.is_some() {
            // Not by the user, and there it says why.
            self.open_settings(Page::Remote);
        }
    }

    /// Whether there is a bar for remote control at the top.
    pub fn has_band(&self, s: &Station) -> bool {
        self.steer.is_some() || s.steered.is_some()
    }

    pub fn band(&mut self, ui: &mut Ui, s: &Station) {
        let c = pal(ui.ctx());
        let (fill, edge) = if self.is_lost() { (c.bad, c.bad_edge) } else { (c.notice, c.notice_edge) };
        let frame = Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).corner_radius(8.0).inner_margin(Margin::symmetric(12, 6));
        frame.show(ui, |ui| {
            // From right to left, so that a small window cuts the least important words.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (what, more) = if let Some(steer) = self.steer.clone() {
                    if ui.button(tr("Stop steering")).clicked() {
                        self.own.guest.end();
                    }
                    ui.add_space(4.0);
                    let (text, color, light) = match steer.line {
                        Line::Good => ("Line is good".to_string(), c.good_text, LAMP),
                        Line::Slow(ms) => {
                            let n = (ms + 500) / 1000;
                            let old = if n < 2 { "1 second".into() } else { format!("{n} seconds") };
                            (format!("Line is slow: what you see is {old} old"), c.warn_text, AMBER)
                        }
                        Line::Lost(_) => ("No line".into(), c.red_text, RED),
                    };
                    ui.label(rich(text).font(body(14.0)).color(color));
                    lamp(ui, light);
                    ui.add_space(8.0);
                    let name = &steer.name;
                    match steer.line {
                        Line::Good => (format!("You are steering {name}"), "Its radio, its log, its Contacts list.".to_string()),
                        Line::Slow(_) => (format!("You are steering {name}"), String::new()),
                        Line::Lost(ms) => {
                            (format!("No line to {name} for {} seconds", ms / 1000), format!("Trying again. {name} turns sending off by itself after {} seconds of silence.", steer.silence_s))
                        }
                    }
                } else if let Some(who) = &s.steered {
                    if ui.button(tr("Stop remote control")).clicked() {
                        self.work(|e, _| e.stop_remote());
                    }
                    ui.add_space(4.0);
                    (format!("{} is steering this PC", who.name), "Everything works here too. A stop from either side counts at once.".to_string())
                } else {
                    return;
                };
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(rich(what).font(strong(17.0)));
                    if !more.is_empty() {
                        ui.add_space(4.0);
                        let color = if self.is_lost() { c.ink } else { c.muted };
                        ui.add(Label::new(rich(more).font(body(14.0)).color(color)).truncate());
                    }
                });
            });
        });
    }

    /// The switch for sending in words, while this PC steers and the station did not say yet how it is. None: it did.
    pub fn sending_unknown(&mut self, ui: &mut Ui, s: &Station, config: &Config) -> Option<()> {
        let c = pal(ui.ctx());
        let steer = self.steer.clone()?;
        let (name, stopping, lost) = (&steer.name, steer.stopping.sending, self.is_lost());
        let was_on = s.switch.is_on();
        let title = match () {
            _ if lost => "Sending: not known",
            _ if stopping => "Stopping...",
            _ if steer.starting && !was_on => "Turning on...",
            _ => return None,
        };
        super::contact::card(ui, c.row, c.edge, |ui| {
            ui.horizontal(|ui| {
                ui.label(rich(title).font(strong(20.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if lost {
                        ui.add_enabled(false, Button::new(tr("Turn on")));
                    } else if ui.button(tr("Turn off")).clicked() {
                        self.todo.push(Do::Act(Act::Sending(false)));
                    }
                });
            });
            if lost {
                small(ui, format!("This PC cannot reach {name} now, so it does not say on or off."), c.muted);
            }
            if stopping {
                small(ui, format!("This PC tells {name} to stop, until it says that it did."), c.ink);
            } else if !lost {
                small(ui, format!("{name} did not answer yet."), c.muted);
            }
            // To turn it off is always possible, whatever is known.
            if lost && was_on && !stopping && ui.button(tr("Turn off")).clicked() {
                self.todo.push(Do::Act(Act::Sending(false)));
            }
            self.loudness(ui, s, config, false);
        });
        Some(())
    }

    /// Whether a click here can turn sending on. At the station PC it always can.
    pub fn may_turn_on(&self) -> bool {
        self.steer.as_ref().is_none_or(|s| s.may_send) && !self.is_lost()
    }

    /// The key for sending on or off. When nobody knows how it is, it means off.
    pub fn sending_key(&mut self, s: &Station) {
        let unknown = self.is_lost() || self.steer.as_ref().is_some_and(|x| x.starting || x.stopping.sending);
        self.todo.push(Do::Act(Act::Sending(!unknown && !s.switch.is_on())));
    }
}

/// The station: who may steer this PC.
pub fn here(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let p = pal(ui.ctx());
    let r = &mut c.remote;
    tick(ui, &mut r.allow, "Allow remote control of this PC");
    if !r.allow {
        if r.station.is_none() {
            muted(ui, "Off at first. It can only be turned on here, at this PC.");
        }
        return;
    }
    muted(ui, "Off at first. It can only be turned on here, at this PC.");
    ui.add_space(4.0);
    tick(ui, &mut r.may_send, "A remote may also turn sending on");
    muted(ui, "Without this tick a remote can look along and prepare, and the transmitter stays with this PC.");
    ui.add_space(4.0);
    field_line(ui, |ui| {
        ui.label(tr("Sending goes off when the remote is silent for"));
        ui.add(DragValue::new(&mut r.silence_s).range(SILENCE_S.0..=SILENCE_S.1).suffix(tr(" s")));
    });
    let v = w.draft.remote.as_ref().map_or_else(|| w.own.host.view(), |p| p.host.clone());
    if let Some(why) = &v.trouble {
        small(ui, why, p.warn_text);
    }
    head(ui, "Remotes");
    let mut gone = None;
    for x in &r.remotes {
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            ui.label(RichText::new(&x.name).font(strong(16.0)));
            let line = v.lines.iter().find(|(id, _)| *id == x.id).map_or(host::Line::Away, |(_, l)| *l);
            let (text, color, light) = match line {
                host::Line::Away => ("not there now", p.muted, p.off),
                host::Line::There => ("there now", p.good_text, LAMP),
                host::Line::Good => ("steering now, line is good", p.good_text, LAMP),
                host::Line::Slow => ("steering now, line is slow", p.warn_text, AMBER),
                host::Line::Silent => ("silent now", p.red_text, RED),
            };
            ui.add_space(4.0);
            lamp(ui, light);
            ui.label(rich(text).font(body(14.0)).color(color));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("Remove")).on_hover_text(tr("It cannot steer this PC any more. To come back, it needs a new code.")).clicked() {
                    gone = Some(x.id.clone());
                }
            });
        });
    }
    if let Some(id) = gone {
        r.remotes.retain(|x| x.id != id);
    }
    ui.add_space(2.0);
    if ui.button(tr("Add a remote")).clicked() {
        w.own.host.add();
    }
    if let Some((code, left)) = &v.code {
        ui.horizontal(|ui| {
            ui.set_min_height(42.0);
            ui.label(rich("Code for the remote").color(p.muted));
            let (a, b) = code.split_at(code.len().min(3));
            Frame::new().fill(p.row).stroke(Stroke::new(1.0, p.edge)).corner_radius(6.0).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| ui.label(RichText::new(format!("{a} {b}")).font(strong(26.0))));
            let left = match left {
                61.. => "good for two minutes, and for one remote".to_string(),
                _ => format!("good for {left} more seconds, and for one remote"),
            };
            muted(ui, left);
        });
    }
    if let Some(said) = &v.said {
        small(ui, said, p.ink);
    }
    head(ui, "Where a remote finds this PC");
    muted(ui, "On your home network it finds this PC by itself. Through a VPN, type one of these addresses there.");
    ui.horizontal_wrapped(|ui| {
        for (ip, vpn) in &w.draft.addresses {
            Frame::new().fill(p.row).stroke(Stroke::new(1.0, p.edge)).corner_radius(5.0).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| ui.label(RichText::new(ip.to_string()).font(body(16.0))));
            muted(ui, if *vpn { "VPN" } else { "home network" });
            ui.add_space(8.0);
        }
        if w.draft.addresses.is_empty() {
            small(ui, "This PC is on no network now.", p.warn_text);
        }
    });
}

fn head(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    ui.label(rich(text).font(strong(17.0)));
}

/// The remote: which PC to steer.
pub fn there(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let p = pal(ui.ctx());
    ui.add(Label::new(tr("On the station PC, open Settings, Remote control and click \"Add a remote\". Then type the code that it shows.")).wrap());
    ui.add_space(4.0);
    let v = w.draft.remote.as_ref().map_or_else(|| w.own.guest.view(), |p| p.guest.clone());
    // One PC can be found in two ways, and then the network of the house is the better one.
    let near: Vec<_> = v.found.iter().filter(|f| !f.typed).cloned().collect();
    let pick = &mut w.draft.station;
    if !*w.draft.by_address.get_or_insert(false) && pick.as_ref().is_none_or(|id| !near.iter().any(|f| f.id == *id)) {
        *pick = near.first().map(|f| f.id.clone());
    }
    let mut by_address = w.draft.by_address == Some(true);
    for f in &near {
        ui.horizontal(|ui| {
            let on = !by_address && pick.as_deref() == Some(&f.id);
            if ticks(ui, |ui| ui.radio(on, RichText::new(&f.name))).clicked() {
                (*pick, by_address) = (Some(f.id.clone()), false);
            }
            muted(ui, "found on your network");
        });
    }
    if near.is_empty() {
        muted(ui, "Looking for a PC with Armchair Copy on your network...");
    }
    field_line(ui, |ui| {
        ticks(ui, |ui| ui.radio_value(&mut by_address, true, tr("At this address")));
        let r = ui.add(TextEdit::singleline(&mut w.draft.address).id(Id::unique("station address")).hint_text("10.8.0.2").desired_width(130.0));
        if r.has_focus() {
            by_address = true;
        }
        muted(ui, "for a VPN");
    });
    w.draft.by_address = Some(by_address);
    w.own.guest.look_at(if by_address { w.draft.address.trim() } else { "" });
    let chosen = if by_address { v.found.iter().find(|f| f.typed) } else { near.iter().find(|f| w.draft.station.as_deref() == Some(&f.id)) };
    match chosen {
        None if by_address && !w.draft.address.trim().is_empty() => muted(ui, "Nobody answers there now. Is remote control allowed on that PC, and is the VPN on?"),
        None => {}
        Some(f) if !f.adding && !v.joining => {
            if c.remote.station.as_ref().is_none_or(|s| s.id != f.id) {
                muted(ui, format!("{} shows no code now.", f.name));
            }
        }
        Some(f) => {
            field_line(ui, |ui| {
                ui.label(tr(format!("Code on {}", f.name)));
                let code = &mut w.draft.remote_code;
                let r = ui.add(TextEdit::singleline(code).id(Id::unique("remote code")).char_limit(7).desired_width(80.0).hint_text(tr("123456")));
                code.retain(|c| c.is_ascii_digit());
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let clicked = ui.add_enabled(code.len() == 6 && !v.joining, Button::new(tr("Join"))).clicked();
                if (clicked || enter) && code.len() == 6 && !v.joining {
                    w.own.guest.join(f, &std::mem::take(code));
                }
            });
        }
    }
    if let Some(said) = &v.said {
        small(ui, said, p.warn_text);
    }
    let Some(station) = c.remote.station.clone() else { return };
    head(ui, "Joined");
    let name = &station.name;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(RichText::new(name).font(strong(16.0)));
        ui.add_space(4.0);
        let steers = w.far().is_some();
        let (text, color, light) = if v.there || steers && !w.is_lost() { ("there now", p.good_text, LAMP) } else { ("not there now", p.muted, p.off) };
        lamp(ui, light);
        ui.label(rich(text).font(body(14.0)).color(color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr("Leave")).on_hover_text(tr("To come back, you need a new code from that PC.")).clicked() {
                w.own.guest.end();
                (c.remote.station, c.remote.at_start) = (None, false);
            }
            if steers || v.asking {
                if ui.button(tr("Stop steering")).clicked() {
                    w.own.guest.end();
                }
                if !steers {
                    muted(ui, "asking...");
                }
            } else if ui.add(Button::new(rich(format!("Steer {name}")).color(ON_BRASS)).fill(RING)).clicked() {
                w.own.guest.start();
            }
        });
    });
    tick(ui, &mut c.remote.at_start, &format!("Steer {name} as soon as the program starts"));
}

/// What the page needs to know once, when it opens.
pub fn look_up() -> Vec<(Ipv4Addr, bool)> {
    addresses()
}

impl Window {
    /// In the place of the lists, when the line is gone.
    pub fn seen_until(&self, ui: &mut Ui) {
        if let Some(steer) = &self.steer {
            ui.add_space(2.0);
            muted(ui, format!("What you see is from {}.", hms(steer.seen)));
            ui.add_space(2.0);
        }
    }

    /// Under the settings that can be changed from here.
    pub fn rest_is_there(&self, ui: &mut Ui, any: bool) {
        let Some(name) = self.far() else { return };
        ui.add_space(14.0);
        let text = if any { format!("The other settings on this page can only be changed at {name} itself.") } else { format!("These settings can only be changed at {name} itself.") };
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::DESKTOP).font(body(18.0)).color(pal(ui.ctx()).muted));
            muted(ui, text);
        });
    }
}
