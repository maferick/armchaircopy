//! The contacts that were made.

use eframe::egui::{Align2, Label, Rect, ScrollArea, Sense, Ui, pos2, vec2};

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

/// The same, for a narrow window: which cell, and where it starts.
const NARROW: [(usize, f32); 7] = [(0, 0.01), (1, 0.17), (2, 0.31), (4, 0.49), (5, 0.59), (6, 0.69), (7, 0.85)];
const NARROWEST: [(usize, f32); 5] = [(0, 0.01), (2, 0.23), (4, 0.47), (6, 0.59), (7, 0.80)];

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
        // In a low window the score of a contest would leave no room for the log: there the two move together.
        if config.rules.activity.is_contest() && ui.available_height() < 400.0 {
            ScrollArea::vertical().id_salt("score and log").auto_shrink(false).show(ui, |ui| {
                self.contest_score(ui, s, config);
                lines(ui, s, true);
            });
        } else {
            self.contest_score(ui, s, config);
            lines(ui, s, false);
        }
    }
}

/// The contacts. As part of something that moves already, they all take their room.
fn lines(ui: &mut Ui, s: &Station, moves: bool) {
    let c = pal(ui.ctx());
    let n = s.log.entries.len();
    if n == 0 {
        return;
    }
    ui.add_space(4.0);
    let head = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover()).0;
    let columns: Vec<(usize, f32)> = match head.width() {
        w if w > 620.0 => COLUMNS.iter().map(|c| c.0).enumerate().collect(),
        w if w > 480.0 => NARROW.into(),
        _ => NARROWEST.into(),
    };
    for (k, x) in &columns {
        ui.painter().text(pos2(head.left() + x * head.width(), head.center().y), Align2::LEFT_CENTER, tr(COLUMNS[*k].1), body(13.0), c.muted);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let line = |ui: &Ui, rect: Rect, i: usize| {
        let e = &s.log.entries[n - 1 - i];
        if i.is_multiple_of(2) {
            ui.painter().rect_filled(rect, 4.0, c.row);
        }
        let [sent, got] = sent_and_got(e);
        let grid = e.grid.clone().unwrap_or_default();
        let cells = [ymd(e.began), hms(e.began), e.call.clone(), grid, e.band.clone(), e.mode.clone(), sent, got];
        for &(k, x) in &columns {
            let at = pos2(rect.left() + x * head.width(), rect.center().y);
            ui.painter().text(at, Align2::LEFT_CENTER, tr(&cells[k]), if k == 2 { strong(16.0) } else { body(15.0) }, c.ink);
        }
    };
    if moves {
        let all = ui.allocate_exact_size(vec2(ui.available_width(), n as f32 * ROW), Sense::hover()).0;
        let seen = ui.clip_rect();
        let first = ((seen.top() - all.top()) / ROW).max(0.0) as usize;
        let last = ((seen.bottom() - all.top()) / ROW).max(0.0).ceil() as usize;
        for i in first..last.min(n) {
            line(ui, Rect::from_min_size(all.min + vec2(0.0, i as f32 * ROW), vec2(all.width(), ROW)), i);
        }
        return;
    }
    ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, n, |ui, range| {
        for i in range {
            let rect = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover()).0;
            line(ui, rect, i);
        }
    });
}
