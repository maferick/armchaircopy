//! "For you", in the panel on the right: what others said to this station, and what it sent. It stays when the lists go on.

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align, Align2, Button, FontId, Layout, Margin, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::for_you::{Is, Said};
use armchaircopy::message::same_station;
use armchaircopy::remote::act::Act;
use armchaircopy::station::Station;
use armchaircopy::time::hms;

use super::heard::{LATE, tint};
use super::theme::*;
use super::words::{rich, tr};
use super::{Window, small};

/// Lower than this it cannot be read. Then the panel scrolls.
pub const LEAST: f32 = 116.0;
const ROW: f32 = 25.0;
/// Right edge of the strength, and where the text starts.
const DB: f32 = 112.0;
const TEXT: f32 = 120.0;

/// The text in one line, cut off where the room ends.
fn cut(ui: &Ui, text: &str, font: FontId, color: egui::Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(tr(text), font, color);
    job.wrap = TextWrapping::truncate_at_width(room);
    ui.painter().layout_job(job)
}

impl Window {
    /// All of the rest of the panel.
    pub fn for_you(&mut self, ui: &mut Ui, s: &Station, high: f32) {
        let c = pal(ui.ctx());
        let frame = egui::Frame::new().fill(c.row).stroke(Stroke::new(1.0, c.edge)).corner_radius(8.0).inner_margin(Margin { left: 8, right: 8, top: 8, bottom: 6 });
        frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.set_height(high - 16.0);
            if self.is_lost() {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.spacing_mut().button_padding = vec2(8.0, 2.0);
                ui.spacing_mut().interact_size.y = 22.0;
                ui.label(rich("For you").font(strong(16.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let empty = Button::new(rich("Empty").font(body(13.0)));
                    if ui.add_enabled(!s.for_you.lines.is_empty(), empty).on_hover_text(tr("Takes these lines away. The big list and the log stay as they are.")).clicked() {
                        self.want(Act::Empty);
                    }
                });
            });
            if s.for_you.lines.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    small(ui, "Who calls you, and what you send, is kept here.", c.muted);
                });
                return;
            }
            self.lines(ui, s);
        });
    }

    fn lines(&mut self, ui: &mut Ui, s: &Station) {
        let lines = &s.for_you.lines;
        let with = s.sequence.with().map(|w| w.call.as_str());
        // A new line comes in sight, unless somebody is reading here.
        let newest = lines.back().map(|l| (l.said.at, l.number));
        let to_newest = newest != self.newest_line && !ui.rect_contains_pointer(ui.available_rect_before_wrap());
        if to_newest || ui.input(|i| i.pointer.latest_pos().is_none()) {
            self.newest_line = newest;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("for you").auto_shrink(false).stick_to_bottom(true).show_rows(ui, ROW, lines.len(), |ui, range| {
            if to_newest {
                let top = ui.min_rect().top() + (lines.len() as f32 - 1.0 - range.start as f32) * ROW;
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), top), vec2(1.0, ROW)), Some(Align::BOTTOM));
            }
            for i in range {
                let l = &lines[i];
                let is = s.for_you.what(i, with, self.now(), s.set.mode.period_ms());
                self.line(ui, s, &l.said, is, l.who.as_deref().unwrap_or_default(), with.is_some());
            }
        });
    }

    fn line(&mut self, ui: &mut Ui, s: &Station, said: &Said, is: Is, who: &str, busy: bool) {
        let c = pal(ui.ctx());
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if is == Is::Sent { Sense::hover() } else { Sense::click() });
        let (color, strength) = match is {
            Is::Sent => (RED, 0.16),
            Is::Contact => (AMBER, 0.28),
            Is::Other | Is::Waits => (SKY, 0.24),
        };
        if r.hovered() && is != Is::Sent {
            ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, c.hover);
        }
        tint(ui, rect, color, strength);
        let chosen = is != Is::Sent && self.selected.as_ref().is_some_and(|(at, h)| *at == said.at && h.text == said.text);
        if chosen {
            ui.painter().rect_stroke(rect.shrink2(vec2(1.0, 1.5)), 4.0, Stroke::new(1.5, RING), egui::StrokeKind::Inside);
        }
        let y = rect.center().y;
        let mut right = rect.right() - 6.0;
        let mut answer = false;
        if is == Is::Waits && !s.recording {
            let next = s.next.as_ref().is_some_and(|n| n.heard().message.from().is_some_and(|f| same_station(f, who)));
            let hint = match () {
                _ if next => format!("{who} is answered as soon as this contact is done. Click to take that back."),
                _ if busy => format!("Answers {who} as soon as this contact is done."),
                _ => format!("Answers {who} now."),
            };
            let text = if next { format!("{}  Next", icon::CHECK) } else { "Answer".into() };
            let text = cut(ui, &text, body(13.0), c.ink, 90.0);
            let place = Rect::from_min_max(pos2(right - text.size().x - 12.0, rect.top() + 3.0), pos2(right, rect.bottom() - 3.0));
            ui.scope(|ui| {
                ui.spacing_mut().button_padding = vec2(5.0, 0.0);
                ui.spacing_mut().interact_size.y = place.height();
                answer = ui.put(place, Button::new(text).selected(next)).on_hover_text(tr(hint)).clicked();
            });
            right = place.left() - 4.0;
            if answer {
                self.want(Act::Next((!next).then(|| said.clone())));
            }
        }
        let p = ui.painter();
        p.text(pos2(rect.left() + 9.0, y), Align2::LEFT_CENTER, tr(hms(said.at)), body(13.0), c.muted);
        let size = 15.0;
        let text = cut(ui, &said.text, strong(size), c.ink, f32::INFINITY);
        // A narrow panel has no room for everything. The strength is in the big list as well.
        let wide = rect.left() + TEXT + text.size().x <= right;
        let from = if wide || is == Is::Sent { TEXT } else { TEXT - 50.0 };
        if from == TEXT {
            let (what, color) = if is == Is::Sent { ("You sent".to_string(), c.red_text) } else { (format!("{:+.0} dB", said.snr), c.muted) };
            p.text(pos2(rect.left() + DB, y), Align2::RIGHT_CENTER, tr(what), body(13.0), color);
        }
        let text = cut(ui, &said.text, strong(size), c.ink, right - rect.left() - from);
        ui.painter().galley(pos2(rect.left() + from, y - text.size().y / 2.0), text, c.ink);
        let r = if said.late { r.on_hover_text(tr(LATE)) } else { r };
        if !answer && (r.clicked() || r.double_clicked()) {
            self.selected = Some((said.at, said.heard()));
            self.from_line = self.selected.clone();
        }
        if r.double_clicked() && is == Is::Waits && !s.recording {
            self.want(Act::Next(Some(said.clone())));
        }
    }
}
