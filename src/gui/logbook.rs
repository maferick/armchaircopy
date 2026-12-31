//! The contacts that were made.

use eframe::egui::{Align2, Label, ScrollArea, Sense, Ui, pos2, vec2};

use armchaircopy::config::Config;
use armchaircopy::station::Station;
use armchaircopy::time::{hms, ymd};

use super::special::sent_and_got;
use super::theme::*;
use super::words::tr;
use super::{Window, small};

const ROW: f32 = 28.0;
/// Where each column starts, as part of the width.
const COLUMNS: [(f32, &str); 8] = [
    (0.01, "Date"),
    (0.15, "Time (UTC)"),
    (0.29, "Station"),
    (0.46, "Locator"),
    (0.58, "Band"),
    (0.67, "Mode"),
    (0.77, "Sent"),
    (0.87, "Received"),
];

impl Window {
    pub fn logbook(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        self.title(ui, "Log");
        let n = s.log.entries.len();
        let many = match n {
            0 if config.logging.ask => "No contacts yet. When a contact is complete, a form shows it for the log.".into(),
            0 => "No contacts yet. A contact is added here by itself when it is complete.".into(),
            1 => "1 contact".into(),
            n => format!("{n} contacts, the newest at the top"),
        };
        ui.add(Label::new(tr(many)).wrap());
        if self.far().is_none() && ui.button(tr("Take over another log...")).on_hover_text(tr("For example from another FT8 program. The other file stays as it is.")).clicked() {
            self.pick_log();
        }
        if let Some(p) = s.log.path() {
            small(ui, format!("Kept in {}. Other logging programs can read this file (ADIF).", p.display()), c.muted);
        }
        self.contest_score(ui, s, config);
        if n == 0 {
            return;
        }
        ui.add_space(4.0);
        let head = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover()).0;
        for (x, name) in COLUMNS {
            ui.painter().text(pos2(head.left() + x * head.width(), head.center().y), Align2::LEFT_CENTER, tr(name), body(13.0), c.muted);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, n, |ui, range| {
            for i in range {
                let e = &s.log.entries[n - 1 - i];
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                if i % 2 == 0 {
                    ui.painter().rect_filled(rect, 4.0, c.row);
                }
                let [sent, got] = sent_and_got(e);
                let grid = e.grid.clone().unwrap_or_default();
                let cells = [ymd(e.began), hms(e.began), e.call.clone(), grid, e.band.clone(), e.mode.clone(), sent, got];
                for (k, text) in cells.into_iter().enumerate() {
                    let at = pos2(rect.left() + COLUMNS[k].0 * head.width(), rect.center().y);
                    ui.painter().text(at, Align2::LEFT_CENTER, tr(text), if k == 2 { strong(16.0) } else { body(15.0) }, c.ink);
                }
            }
        });
    }
}
