//! Whom this station worked and whom it tried, in one list with the newest at the top.

use std::collections::HashSet;

use eframe::egui::{self, Align, Align2, Color32, Label, Layout, ScrollArea, Sense, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::contact::Heard;
use armchaircopy::history::Said;
use armchaircopy::message::same_station;
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, hms, ymd};

use super::special::sent_and_got;
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, Window};

const ROW: f32 = 28.0;
/// A station that was heard so long ago, or so many periods, may still be there.
const STILL_THERE: Ms = 5 * 60_000;
const PERIODS: Ms = 5;

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Day,
    Time,
    Station,
    Country,
    Band,
    Mode,
    How,
}

/// Where each column starts, as part of the width. A small window has no room for all.
const WIDE: [(f32, Column); 7] = [
    (0.035, Column::Day),
    (0.15, Column::Time),
    (0.24, Column::Station),
    (0.37, Column::Country),
    (0.55, Column::Band),
    (0.62, Column::Mode),
    (0.69, Column::How),
];
const NARROW: [(f32, Column); 5] = [(0.045, Column::Day), (0.21, Column::Time), (0.34, Column::Station), (0.52, Column::Band), (0.62, Column::How)];
const NARROWEST: [(f32, Column); 3] = [(0.065, Column::Day), (0.31, Column::Station), (0.53, Column::How)];

impl Column {
    fn name(self) -> &'static str {
        match self {
            Column::Day => "Date",
            Column::Time => "UTC",
            Column::Station => "Station",
            Column::Country => "Country",
            Column::Band => "Band",
            Column::Mode => "Mode",
            Column::How => "How it went",
        }
    }
}

/// How it went.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    Logged,
    /// A whole contact, but it is not in the log.
    Whole,
    /// They answered. With the report that they gave, if they did.
    Halfway(Option<i32>),
    /// Called so many times.
    Silent(u32),
    Busy(String),
}

impl How {
    fn text(&self) -> (String, String) {
        match self {
            How::Logged => ("In your log".into(), String::new()),
            How::Whole => ("Complete, not in your log".into(), String::new()),
            How::Halfway(Some(r)) => ("Not finished".into(), format!("they gave you {r:+03}")),
            How::Halfway(None) => ("Not finished".into(), "they answered".into()),
            How::Silent(1) => ("No answer".into(), "called once".into()),
            How::Silent(n) => ("No answer".into(), format!("called {n} times")),
            How::Busy(with) => ("No answer".into(), format!("in contact with {with}")),
        }
    }

    fn color(&self, c: &Palette) -> Color32 {
        match self {
            How::Logged => c.good_text,
            How::Whole | How::Halfway(_) => c.warn_text,
            How::Silent(_) | How::Busy(_) => c.muted,
        }
    }
}

pub struct Line {
    began: Ms,
    pub call: String,
    grid: Option<String>,
    band: String,
    mode: String,
    pub how: How,
    /// The reports or what else was exchanged: ours and theirs.
    reports: Option<[String; 2]>,
    messages: Vec<Said>,
}

/// The list as it was last made.
#[derive(Default)]
pub struct Past {
    /// What it was made of.
    of: Option<(u64, (usize, u64), String)>,
    pub lines: Vec<Line>,
    /// How many there are without the search.
    all: usize,
    pub find: String,
    /// The one whose messages are shown.
    open: Option<(String, Ms)>,
}

impl Past {
    fn update(&mut self, s: &Station) {
        let of = (s.history.changes, s.log.size(), self.find.trim().to_string());
        if self.of.as_ref() == Some(&of) {
            return;
        }
        let mut lines = vec![];
        let mut found = HashSet::new();
        // Which contacts of the log are near in time. There can be thousands, so not all are looked at each time.
        let mut by_time: Vec<usize> = (0..s.log.entries.len()).collect();
        by_time.sort_by_key(|i| s.log.entries[*i].began);
        for a in &s.history.all {
            let from = by_time.partition_point(|i| s.log.entries[*i].began < a.began - armchaircopy::history::NEAR_MS);
            let near = by_time[from..].iter().take_while(|i| s.log.entries[**i].began < a.began + armchaircopy::history::NEAR_MS);
            let entry = near.filter(|i| !found.contains(*i) && a.is(&s.log.entries[**i])).min_by_key(|i| (s.log.entries[**i].began - a.began).abs()).copied();
            found.extend(entry);
            let how = match () {
                _ if entry.is_some() => How::Logged,
                _ if a.complete => How::Whole,
                _ if a.answered => How::Halfway(a.received),
                _ if let Some(with) = &a.busy_with => How::Busy(with.clone()),
                _ => How::Silent(a.times),
            };
            let reports = match entry {
                Some(i) => Some(sent_and_got(&s.log.entries[i])),
                None => a.complete.then(|| [format!("{:+03}", a.sent), a.received.map(|r| format!("{r:+03}")).unwrap_or_default()]),
            };
            let grid = entry.and_then(|i| s.log.entries[i].grid.clone()).or_else(|| a.grid.clone());
            lines.push(Line { began: a.began, call: a.call.clone(), grid, band: a.band.clone(), mode: a.mode.clone(), how, reports, messages: a.messages.clone() });
        }
        for (_, e) in s.log.entries.iter().enumerate().filter(|(i, _)| !found.contains(i)) {
            let (call, grid) = (e.call.clone(), e.grid.clone());
            lines.push(Line { began: e.began, call, grid, band: e.band.clone(), mode: e.mode.clone(), how: How::Logged, reports: Some(sent_and_got(e)), messages: vec![] });
        }
        self.all = lines.len();
        lines.retain(|l| l.call.contains(&of.2));
        lines.sort_by_key(|l| std::cmp::Reverse(l.began));
        (self.lines, self.of) = (lines, Some(of));
    }

    fn is_open(&self, l: &Line) -> bool {
        self.open.as_ref().is_some_and(|(call, at)| *call == l.call && *at == l.began)
    }
}

/// What the station said last, if that is not long ago.
fn last_heard<'a>(s: &'a Station, call: &str, now: Ms) -> Option<(Ms, &'a Heard)> {
    let until = now - STILL_THERE.max(PERIODS * s.set.mode.period_ms());
    let of = |p: &'a armchaircopy::station::Period| Some((p.at, p.heard.iter().find(|h| h.message.from().is_some_and(|f| same_station(f, call)))?));
    s.periods.iter().rev().take_while(|p| p.at >= until || s.recording).find_map(of)
}

enum Row<'a> {
    Line(&'a Line),
    Said(&'a Said),
    /// About a contact of which only the log is known.
    Known(&'a Line),
    Now(Option<(Ms, &'a Heard)>),
}

impl Window {
    /// The field above the list.
    pub fn find_past(&mut self, ui: &mut Ui) {
        if !self.past.find.is_empty() && ui.button(tr(icon::X)).on_hover_text(tr("Show all stations again")).clicked() {
            self.past.find.clear();
        }
        let wide = (ui.available_width() - 8.0).clamp(60.0, 170.0);
        ui.add(egui::TextEdit::singleline(&mut self.past.find).id(egui::Id::unique("find a station")).hint_text(tr("Find a call sign")).char_limit(12).desired_width(wide));
        self.past.find.make_ascii_uppercase();
    }

    /// While the mouse is at work over the list it stays as it is.
    pub fn past(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let searched = self.past.of.as_ref().is_none_or(|of| of.2 != self.past.find.trim());
        if self.held.is_none() || searched {
            self.past.update(s);
        }
        if self.past.lines.is_empty() {
            ui.add_space(24.0);
            let (title, text) = match self.past.all {
                0 => ("No contacts yet", "Every station that you work or call gets a line here, also when it does not answer."),
                _ => ("Not found", "You did not work or call a station with this in its call sign."),
            };
            ui.vertical_centered(|ui| {
                ui.label(rich(title).font(strong(17.0)));
                ui.add(Label::new(rich(text).color(c.muted)).wrap());
            });
            return;
        }
        let columns: &[(f32, Column)] = match ui.available_width() {
            w if w > 700.0 => &WIDE,
            w if w > 430.0 => &NARROW,
            _ => &NARROWEST,
        };
        let head = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover()).0;
        for (x, column) in columns {
            ui.painter().text(pos2(head.left() + x * head.width(), head.center().y), Align2::LEFT_CENTER, tr(column.name()), body(13.0), c.muted);
        }
        let now = self.now();
        let mut rows = vec![];
        for l in &self.past.lines {
            rows.push(Row::Line(l));
            if self.past.is_open(l) {
                rows.extend(l.messages.iter().map(Row::Said));
                if l.messages.is_empty() {
                    rows.push(Row::Known(l));
                }
                rows.push(Row::Now(last_heard(s, &l.call, now)));
            }
        }
        let (mut opened, mut chosen, mut answer) = (None, None, None);
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("past").auto_shrink(false).show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                let click = matches!(row, Row::Line(..) | Row::Now(Some(_)));
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), if click { Sense::click() } else { Sense::hover() });
                let y = rect.center().y;
                let inside = pos2(rect.left() + columns[1].0 * head.width(), y);
                // Everything below an open one stands together.
                if !matches!(row, Row::Line(..)) {
                    ui.painter().rect_filled(rect, 0.0, c.row);
                }
                if click && r.hovered() {
                    ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, c.hover);
                }
                match row {
                    Row::Line(l) => {
                        let open = self.past.is_open(l);
                        if r.clicked() {
                            opened = Some((!open).then(|| (l.call.clone(), l.began)));
                            chosen = (!open).then(|| last_heard(s, &l.call, now).map(|(at, h)| (at, h.clone())));
                        }
                        let caret = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
                        ui.painter().text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, caret, body(13.0), c.muted);
                        cells(ui, rect, columns, l, s, config);
                    }
                    Row::Said(m) => {
                        ui.painter().text(pos2(rect.left() + columns[0].0 * head.width(), y), Align2::LEFT_CENTER, tr(hms(m.at)), body(14.0), c.muted);
                        let (who, color) = if m.ours { ("You sent", c.red_text) } else { ("You got", c.good_text) };
                        ui.painter().text(inside, Align2::LEFT_CENTER, tr(who), body(14.0), color);
                        let at = pos2(rect.left() + columns[2].0 * head.width(), y);
                        ui.painter().text(at, Align2::LEFT_CENTER, tr(&m.text), if m.ours { strong(15.0) } else { body(15.0) }, c.ink);
                    }
                    Row::Known(l) => {
                        let [sent, got] = l.reports.clone().unwrap_or_default();
                        let text = match &l.grid {
                            Some(g) => format!("You sent {sent} and got {got}. Locator {g}."),
                            None => format!("You sent {sent} and got {got}."),
                        };
                        ui.painter().text(inside, Align2::LEFT_CENTER, tr(text), body(14.0), c.ink);
                    }
                    Row::Now(None) => {
                        ui.painter().text(inside, Align2::LEFT_CENTER, tr("You do not hear this station now."), body(14.0), c.muted);
                    }
                    Row::Now(Some((at, h))) => {
                        let text = format!("Heard at {}: {}", hms(*at), h.text);
                        ui.painter().text(inside, Align2::LEFT_CENTER, tr(text), strong(15.0), c.good_text);
                        if r.clicked() || r.double_clicked() {
                            chosen = Some(Some((*at, (*h).clone())));
                        }
                        if r.double_clicked() && !s.recording {
                            answer = Some((*at, (*h).clone()));
                        }
                    }
                }
            }
        });
        if let Some(o) = opened {
            self.past.open = o;
        }
        // The panel on the right offers to answer it. Of somebody who is not there, it offers nothing.
        if let Some(choice) = chosen {
            self.selected = choice;
        }
        if let Some((at, h)) = answer {
            self.todo.push(Do::Answer(at, h));
        }
    }
}

fn cells(ui: &mut Ui, rect: egui::Rect, columns: &[(f32, Column)], l: &Line, s: &Station, config: &Config) {
    let c = pal(ui.ctx());
    for (i, (x, column)) in columns.iter().enumerate() {
        let left = rect.left() + x * rect.width();
        let right = columns.get(i + 1).map_or(rect.right(), |n| rect.left() + n.0 * rect.width());
        let place = egui::Rect::from_min_max(pos2(left, rect.top()), pos2(right - 6.0, rect.bottom()));
        let one = |ui: &mut Ui, text: &str, font, color| {
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center)));
            ui.add(Label::new(rich(text).font(font).color(color)).selectable(false).truncate());
        };
        match column {
            Column::Day => one(ui, &ymd(l.began), body(14.0), c.muted),
            Column::Time => one(ui, &hms(l.began)[..5], body(14.0), c.muted),
            Column::Station => one(ui, &l.call, strong(16.0), c.ink),
            Column::Country => {
                let country = s.countries.of(&l.call, true).map(|k| if config.short_countries { k.prefix.clone() } else { k.name.clone() });
                one(ui, &country.unwrap_or_default(), body(14.0), c.muted);
            }
            Column::Band => one(ui, &l.band, body(14.0), c.ink),
            Column::Mode => one(ui, &l.mode, body(14.0), c.ink),
            Column::How => {
                let (how, why) = l.how.text();
                let more = match &l.reports {
                    Some([sent, got]) => format!("{sent} / {got}"),
                    None => why,
                };
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center)));
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(Label::new(rich(&how).font(strong(14.0)).color(l.how.color(c))).selectable(false).truncate());
                ui.add(Label::new(rich(&more).font(body(13.0)).color(c.muted)).selectable(false).truncate());
            }
        }
    }
}
