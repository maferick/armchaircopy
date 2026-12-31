//! What the slow modes have of their own: the choice of one, the panel of WSPR, and their settings.

use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{Align, Button, ComboBox, DragValue, Layout, Slider, Ui, vec2};

use armchaircopy::config::{Beacon, Config};
use armchaircopy::mode::Mode;
use armchaircopy::places;
use armchaircopy::remote::act::Act;
use armchaircopy::station::Station;
use armchaircopy::time::hms;

use super::contact::{Kind, card, wide};
use super::settings::{muted, named, tick};
use super::theme::*;
use super::words::{rich, tr};
use super::{Page, Window, field_line, small};

/// The power that WSPR can tell, in dBm.
const POWERS: [u32; 19] = [0, 3, 7, 10, 13, 17, 20, 23, 27, 30, 33, 37, 40, 43, 47, 50, 53, 57, 60];

fn about(mode: Mode) -> &'static str {
    match mode {
        Mode::Jt65(_) => "Contacts in periods of a minute. For weak signals, also by the moon.",
        Mode::Jt9(_) => "Contacts in periods of a minute. For the weakest signals on the low bands.",
        Mode::Jt4(_) => "Contacts in periods of a minute. For the highest bands, where a signal gets smeared out.",
        Mode::Wspr => "No contacts. Shows how far your signal goes, and whom you can hear.",
        _ => "",
    }
}

/// The same power in watts: "5 W" or "200 mW".
pub fn watts(dbm: u32) -> String {
    let mw = 10f64.powf(dbm as f64 / 10.0);
    // As everybody writes it: 37 dBm is 5 W.
    let step = 10f64.powf(mw.log10().floor());
    let round = (mw / step).round() * step;
    if round >= 1000.0 { format!("{} W", round / 1000.0) } else { format!("{round} mW") }
}

fn power(ui: &mut Ui, b: &mut Beacon) {
    let name = |dbm| format!("{} ({dbm} dBm)", watts(dbm));
    ComboBox::from_id_salt("beacon power").selected_text(tr(name(b.dbm))).width(130.0).show_ui(ui, |ui| {
        for p in POWERS {
            ui.selectable_value(&mut b.dbm, p, tr(name(p)));
        }
    });
}

fn part(ui: &mut Ui, b: &mut Beacon) {
    ui.add(Slider::new(&mut b.percent, 0..=100).step_by(5.0).suffix(tr(" %")));
}

impl Window {
    /// The modes with a long period share one button, because few people need them.
    pub fn slow_modes(&mut self, ui: &mut Ui, config: &Config) {
        let slow = config.mode.is_slow();
        let text = rich(if slow { config.mode.name() } else { "Slow" }).font(strong(16.0));
        let button = MenuButton::from_button(Button::new(text).selected(slow));
        let (r, _) = button.ui(ui, |ui| {
            ui.set_width(330.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().button_padding = vec2(8.0, 4.0);
                for m in Mode::ALL.into_iter().filter(|m| m.is_slow()) {
                    let on = config.mode.family() == m.family();
                    if ui.add(Button::new(rich(m.family()).font(strong(16.0))).selected(on).min_size(vec2(330.0, 26.0))).clicked() {
                        if !on {
                            self.want(Act::Mode(m));
                        }
                        ui.close();
                    }
                    ui.indent(m.family(), |ui| small(ui, about(m), pal(ui.ctx()).muted));
                }
                let widths = config.mode.widths();
                if widths.len() > 1 {
                    ui.separator();
                    small(ui, "How far the tones are apart. Both stations need the same one. A is usual on short wave.", pal(ui.ctx()).muted);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for m in widths {
                            let letter = m.name().chars().last().map(String::from).unwrap_or_default();
                            if ui.add(Button::new(tr(letter)).selected(m == config.mode).min_size(vec2(32.0, 28.0))).clicked() {
                                self.want(Act::Mode(m));
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        r.on_hover_text(tr("The modes with periods of a minute or more: JT65, JT9, JT4 and WSPR"));
    }

    /// WSPR, in the place of a contact.
    pub fn beacon(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let lost = self.is_lost();
        let on = s.switch.is_on() && !lost;
        let mut b = config.beacon.clone();
        card(ui, c.row, c.edge, |ui| {
            ui.label(rich("How far do you get?").font(strong(20.0)));
            small(ui, "Now and then this goes out. Whoever hears it can report it. The list shows whom you hear yourself.", c.muted);
            ui.add_space(4.0);
            let text = s.beacon_text(0);
            match &text {
                Some(t) => _ = ui.label(rich(t).font(strong(22.0))),
                None => small(ui, "Fill in your call sign and locator.", c.warn_text),
            }
            ui.add_space(4.0);
            if lost {
                ui.disable();
            }
            field_line(ui, |ui| {
                ui.label(rich("Your power").color(c.muted));
                power(ui, &mut b);
            });
            field_line(ui, |ui| {
                ui.label(rich("Part of the time").color(c.muted));
                ui.spacing_mut().slider_width = 90.0;
                part(ui, &mut b);
            });
            ui.add_space(6.0);
            let next = s.sends_next_at(self.now());
            let text = match next {
                _ if lost => String::new(),
                _ if !on => "Nothing goes out, because sending is off.".into(),
                _ if s.on_air.is_some() => String::new(),
                Some(at) => format!("Goes out at {}.", hms(at)),
                None => "Nothing goes out, because the part is 0 %.".into(),
            };
            ui.label(tr(text));
            ui.add_space(4.0);
            let ready = !s.recording && s.beacon_text(0).is_some();
            if !on {
                if wide(ui, Kind::Air, ready && self.may_turn_on(), "Turn sending on".into(), "S") {
                    self.want(Act::Sending(true));
                }
            } else if s.on_air.is_some() || s.beacon_next {
                if wide(ui, Kind::Main, true, "Stop".into(), "Esc") {
                    self.want(Act::Stop);
                }
            } else if wide(ui, Kind::Main, ready, "Send in the next period".into(), "") {
                self.want(Act::BeaconNext);
            }
        });
        ui.add_space(4.0);
        card(ui, c.row, c.edge, |ui| {
            let (text, color) = if b.report { ("WSPRnet hears from you whom you hear.", c.good_text) } else { ("Nobody else sees whom you hear: reports to WSPRnet are off.", c.muted) };
            small(ui, text, color);
            if let Some(band) = b.band_at(s.set.mode.period_of(self.now()) + s.set.mode.period_ms()) {
                small(ui, format!("Another band in every period. Next: {band}."), c.muted);
            }
            if ui.button(tr("Settings for WSPR")).clicked() {
                self.open_settings(Page::Sending);
                self.draft.find = "WSPR".into();
            }
        });
        if b != config.beacon {
            self.change(move |c| c.beacon = b);
        }
    }
}

/// The settings of WSPR.
pub fn wspr(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let all: Vec<String> = {
        let bands = places::of(&c.places, Mode::Wspr, c.region, w.now()).into_iter().filter_map(|p| places::band_of(p.hz)).map(String::from);
        let mut all: Vec<String> = bands.collect();
        all.dedup();
        all
    };
    let exact = c.here().len() == 6;
    let b = &mut c.beacon;
    named(ui, "Send in", |ui| {
        part(ui, b);
        muted(ui, "of the periods. Which ones is by chance, so that you also hear who sends when you do.");
    });
    named(ui, "Your power", |ui| power(ui, b));
    ui.add_enabled_ui(exact, |ui| tick(ui, &mut b.exact, "Every second time with your locator in six characters"));
    let mut goes_off = b.alone_min > 0;
    // Whatever is there for safety is set at the station.
    let here = w.far().is_none();
    ui.add_enabled_ui(here, |ui| field_line(ui, |ui| {
        tick(ui, &mut goes_off, "Sending in WSPR goes off when nobody touched the program for");
        let mut min = if b.alone_min == 0 { 60 } else { b.alone_min };
        ui.add_enabled(goes_off, DragValue::new(&mut min).range(10..=1440).suffix(tr(" min")));
        b.alone_min = if goes_off { min } else { 0 };
    }));
    tick(ui, &mut b.hop, "Another band in every period, one after the other:");
    ui.add_enabled_ui(b.hop, |ui| {
        ui.horizontal_wrapped(|ui| {
            for band in &all {
                let on = b.bands.contains(band);
                if ui.add(Button::new(tr(band)).selected(on)).clicked() {
                    // In the order of the list, whatever is clicked first.
                    b.bands = all.iter().filter(|x| if *x == band { !on } else { b.bands.contains(x) }).cloned().collect();
                }
            }
        });
    });
    muted(ui, "This needs a radio that is linked. Only choose bands that your antenna is made for.");
}

pub fn wsprnet(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.beacon.report, "Tell WSPRnet which stations you hear in WSPR");
    muted(ui, "That is a free website with a map of who hears whom. It gets your call sign, your locator, your power and the stations that you hear, and shows them to everybody.");
    muted(ui, "It is off until you turn it on. Recordings are never reported, and nothing is when the clock is wrong.");
}

/// Where the slow modes look, and what they remember.
pub fn looking(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let mut near = c.look_near_hz > 0;
    field_line(ui, |ui| {
        tick(ui, &mut near, "In JT65, JT9 and JT4 only look near the place where you listen, up to");
        let mut hz = if c.look_near_hz == 0 { 100 } else { c.look_near_hz };
        ui.add_enabled(near, DragValue::new(&mut hz).range(10..=1000).suffix(tr(" Hz")));
        c.look_near_hz = if near { hz } else { 0 };
    });
    muted(ui, "Weak messages that come back are added up, period after period, until they can be read. Call signs that were heard before help too.");
    if ui.button(tr("Forget what was heard before")).clicked() {
        w.want(Act::Forget);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_as_everybody_writes_it() {
        assert_eq!([0, 7, 23, 30, 37, 40, 47, 53].map(watts), ["1 mW", "5 mW", "200 mW", "1 W", "5 W", "10 W", "50 W", "200 W"]);
    }
}
