//! The first start: three questions, and then there is something to see.

use eframe::egui::{self, Button, Label, ScrollArea, Stroke, Ui, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::{Config, SourceKind};
use armchaircopy::message::{is_locator, is_whole_call};
use armchaircopy::radio::fetched::Hamlib;
use armchaircopy::station::Station;

use super::theme::*;
use super::words::{rich, tr};
use super::settings::{language, muted};
use super::{Window, small};

fn question(ui: &mut Ui, n: u32, done: bool, text: &str) {
    let c = pal(ui.ctx());
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
        let (fill, mark) = if done { (LAMP, icon::CHECK.to_string()) } else { (c.off, n.to_string()) };
        ui.painter().circle_filled(rect.center(), 14.0, fill);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, tr(mark), strong(16.0), c.ink);
        ui.label(rich(text).font(strong(19.0)));
    });
}

impl Window {
    pub fn first_start(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        self.load();
        let c = pal(ui.ctx());
        let wide = 620.0f32.min(ui.available_width());
        let side = (ui.available_width() - wide) / 2.0;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    ui.add_space(12.0);
                    self.edit(ui, s, config, language);
                    ui.add_space(4.0);
                    ui.label(rich("Welcome to Armchair Copy").font(strong(30.0)));
                    ui.add(Label::new(rich("Two things to fill in, and then you can listen. Nothing is sent before you switch it on.").font(body(17.0)).color(c.muted)).wrap());
                    ui.add_space(6.0);
                    egui::Frame::new().fill(c.row).stroke(Stroke::new(1.0, c.edge)).corner_radius(8.0).inner_margin(20.0).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let who = is_whole_call(&config.call) && is_locator(&config.locator);
                        let sound = s.level_db.is_some();
                        question(ui, 1, who, "Who and where are you?");
                        self.edit(ui, s, config, Window::your_station);
                        question(ui, 2, sound, "Where does the sound of the radio come from?");
                        self.edit(ui, s, config, Window::sound);
                        let hamlib = matches!(self.draft.hamlib, Some(Hamlib::Whole(_)));
                        question(ui, 3, hamlib, "Is the radio connected to this PC? (may be done later)");
                        if self.has_hamlib(ui) {
                            muted(ui, "Hamlib is there, so the program can read and set the frequency. Choose your radio later, in Settings, Radio.");
                        }
                        ui.add_space(14.0);
                        let ready = who && config.source != SourceKind::None;
                        let start = Button::new(rich("Start listening").font(strong(19.0)).color(ON_BRASS)).fill(RING);
                        ui.horizontal(|ui| {
                            let clicked = ui.add_enabled(ready, start.min_size(vec2(200.0, 48.0))).clicked();
                            if clicked || ui.button(tr("Later")).on_hover_text(tr("Everything can be filled in under Settings as well.")).clicked() {
                                (self.welcome, self.draft.loaded) = (false, false);
                            }
                        });
                        if let Some(t) = s.trouble.as_ref().filter(|_| config.source == SourceKind::Device) {
                            small(ui, t.clone(), c.warn_text);
                        }
                    });
                });
            });
        });
    }
}
