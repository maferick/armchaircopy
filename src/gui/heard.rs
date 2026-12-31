//! The list of messages, period by period.

use std::collections::VecDeque;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align2, Color32, FontId, Label, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::contact::Heard;
use armchaircopy::message::{Message, Says, same_station};
use armchaircopy::place;
use armchaircopy::station::{Period, Station};
use armchaircopy::time::{Ms, hms};
use armchaircopy::worked::Kind;

use super::slow::watts;
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, List, Window};


/// Why a message came later than the others.
pub const LATE: &str = "The deep decode found this a little later than the others, so an answer can go out one round later.";

enum Row<'a> {
    /// A new period: its start, how many messages there were, and whether this station was sending.
    Period(Ms, usize, bool),
    Heard(Ms, &'a Heard),
    Sent(&'a str),
}

/// Right edges of the numbers, and where the text starts.
const COLUMNS: [(f32, &str); 3] = [(44.0, "dB"), (100.0, "DT"), (152.0, "Hz")];
const TEXT: f32 = 172.0;

/// What can be marked about a message, by the first line of the user's list that fits. `known`: its station is in the log for
/// this band.
pub fn mark(h: &Heard, known: bool, config: &Config) -> Option<(Kind, Color32)> {
    let m = config.marks.iter().find(|m| m.on && (h.kinds.contains(&m.kind) || known && m.kind == Kind::InLog))?;
    Some((m.kind, Color32::from_rgb(m.color[0], m.color[1], m.color[2])))
}

/// The country, as the user wants it.
pub fn country(h: &Heard, config: &Config) -> Option<String> {
    let c = h.country.as_ref().filter(|_| config.show_country)?;
    Some(if config.short_countries { c.prefix.clone() } else { c.name.clone() })
}

/// The station that the user is busy with or has chosen, and its locator.
struct Now {
    call: String,
    grid: Option<String>,
}

/// A message, with the station of now marked in it.
fn text_with_marks(text: &str, font: FontId, ink: Color32, now: Option<&Now>, config: &Config) -> LayoutJob {
    let plain = TextFormat { font_id: font, color: ink, ..TextFormat::default() };
    let marked = TextFormat { background: RING.gamma_multiply(0.45), ..plain.clone() };
    let mut job = LayoutJob::default();
    for word in text.split_inclusive(' ') {
        let bare = word.trim_end();
        let fits = now.is_some_and(|n| {
            let grid = n.grid.as_deref().and_then(|g| g.get(..4));
            config.mark_call && same_station(bare.trim_matches(['<', '>']), &n.call) || config.mark_grid && grid == Some(bare)
        });
        job.append(bare, 0.0, if fits { marked.clone() } else { plain.clone() });
        job.append(&word[bare.len()..], 0.0, plain.clone());
    }
    job
}

impl Window {
    pub fn heard(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let held = self.held.take();
        self.messages(ui, s, held.as_ref().map_or(&s.periods, |h| &h.periods), config);
        self.held = held;
    }

    /// The keys up and down choose another message, from the chosen one. Without one: the first of the newest period.
    /// Gives the row, to bring it in sight.
    fn walk_to(&mut self, rows: &[Row], newest_on_top: bool) -> Option<usize> {
        let by = std::mem::take(&mut self.walk);
        let all: Vec<(usize, Ms, &Heard)> = rows.iter().enumerate().filter_map(|(i, r)| if let Row::Heard(at, h) = r { Some((i, *at, *h)) } else { None }).collect();
        let newest = if newest_on_top { all.first() } else { all.last() }.filter(|_| by != 0)?.1;
        let now = self.selected.as_ref().and_then(|(at, h)| all.iter().position(|a| a.1 == *at && a.2.text == h.text));
        let to = match now {
            Some(i) => i.saturating_add_signed(by as isize).min(all.len() - 1),
            None => all.iter().position(|a| a.1 == newest)?,
        };
        let (row, at, h) = all[to];
        self.selected = Some((at, h.clone()));
        Some(row)
    }

    fn messages(&mut self, ui: &mut Ui, s: &Station, periods: &VecDeque<Period>, config: &Config) {
        let c = pal(ui.ctx());
        let high = config.text_size + 12.0;
        let head = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover()).0;
        for (x, name) in COLUMNS {
            ui.painter().text(pos2(head.left() + x, head.center().y), Align2::RIGHT_CENTER, tr(name), body(13.0), c.muted);
        }
        ui.painter().text(pos2(head.left() + TEXT, head.center().y), Align2::LEFT_CENTER, tr("Message"), body(13.0), c.muted);

        // In WSPR there is nobody to answer, so all messages are there.
        let contacts = s.set.mode.has_contacts();
        let (all, only_cq) = (self.list == List::All || !contacts, self.only_cq && contacts);
        let with = s.sequence.with().map(|w| w.call.as_str());
        let wide = s.set.mode.wide_hz();
        let wanted = |h: &Heard| match () {
            _ if h.kinds.contains(&Kind::CallsYou) => true,
            _ if all => !only_cq || h.kinds.contains(&Kind::Cq),
            _ => (h.hz - config.listen_hz).abs() <= wide || with.is_some_and(|w| h.message.from().is_some_and(|f| same_station(f, w))),
        };
        let chosen = || self.selected.as_ref().and_then(|(_, h)| Some(Now { call: h.message.from()?.into(), grid: grid_of(h).map(Into::into) }));
        let of_now = s.sequence.with().map(|w| Now { call: w.call.clone(), grid: w.grid.clone() }).or_else(chosen);
        let mut rows = vec![];
        for p in periods {
            let heard: Vec<&Heard> = p.heard.iter().filter(|h| wanted(h)).collect();
            if !all && heard.is_empty() && p.sent.is_empty() {
                continue;
            }
            let mut these = vec![];
            if config.period_lines {
                these.push(Row::Period(p.at, heard.len(), !p.sent.is_empty()));
            }
            these.extend(p.sent.iter().map(|t| Row::Sent(t)));
            these.extend(heard.into_iter().map(|h| Row::Heard(p.at, h)));
            rows.push(these);
        }
        if config.newest_on_top {
            rows.reverse();
        }
        let rows: Vec<Row> = rows.into_iter().flatten().collect();
        let walked = self.walk_to(&rows, config.newest_on_top);
        if rows.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(rich(if all { "No messages yet" } else { "Nothing near you yet" }).font(strong(17.0)));
                let text = format!("They appear at the end of each period of {}.", s.set.mode.period_text());
                ui.add(Label::new(rich(text).color(c.muted)));
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).stick_to_bottom(!config.newest_on_top).show_rows(ui, high, rows.len(), |ui, range| {
            if let Some(i) = walked {
                let top = ui.min_rect().top() + (i as f32 - range.start as f32) * high;
                ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), top), vec2(1.0, high)), None);
            }
            for row in &rows[range] {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
                match row {
                    Row::Period(at, n, sent) => period(ui, rect, *at, *n, *sent),
                    Row::Sent(text) => sent(ui, rect, text, config),
                    Row::Heard(at, h) => {
                        let selected = self.selected.as_ref().is_some_and(|(a, x)| a == at && x.text == h.text);
                        message(ui, rect, h, s, config, of_now.as_ref(), selected, r.hovered());
                        let r = if h.late { r.on_hover_text(tr(LATE)) } else { r };
                        if r.clicked() || r.double_clicked() {
                            self.selected = Some((*at, (*h).clone()));
                        }
                        if r.double_clicked() && !s.recording {
                            self.todo.push(Do::Answer(*at, (*h).clone()));
                        }
                        let hz = h.hz;
                        r.context_menu(|ui| {
                            if ui.button(tr(format!("Listen at {hz:.0} Hz"))).clicked() {
                                self.change(move |c| c.listen_hz = hz);
                                ui.close();
                            }
                            if ui.button(tr(format!("Send at {hz:.0} Hz"))).clicked() {
                                self.change(move |c| c.send_hz = hz);
                                ui.close();
                            }
                            if ui.button(tr("Copy the message")).clicked() {
                                ui.ctx().copy_text(h.text.clone());
                                ui.close();
                            }
                        });
                    }
                }
            }
        });
    }
}

fn period(ui: &Ui, rect: Rect, at: Ms, n: usize, sent: bool) {
    let c = pal(ui.ctx());
    let y = rect.center().y + 2.0;
    let time = ui.painter().text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, tr(hms(at)), strong(13.0), c.muted);
    let text = match n {
        0 if sent => "you were sending".into(),
        0 => "nothing heard".into(),
        1 => "1 message".into(),
        n => format!("{n} messages"),
    };
    let count = ui.painter().text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, tr(text), body(13.0), c.muted);
    ui.painter().hline(time.right() + 8.0..=count.left() - 8.0, y, Stroke::new(1.0, c.edge));
}

/// A coloured row with a bar in front.
pub fn tint(ui: &Ui, rect: Rect, color: Color32, strength: f32) {
    let rect = rect.shrink2(vec2(0.0, 1.0));
    ui.painter().rect_filled(rect, 4.0, color.gamma_multiply(strength));
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, rect.height())), 2.0, color);
}

fn sent(ui: &Ui, rect: Rect, text: &str, config: &Config) {
    let c = pal(ui.ctx());
    tint(ui, rect, RED, 0.16);
    let y = rect.center().y;
    ui.painter().text(pos2(rect.left() + COLUMNS[2].0, y), Align2::RIGHT_CENTER, tr("You sent"), body(14.0), c.red_text);
    ui.painter().text(pos2(rect.left() + TEXT, y), Align2::LEFT_CENTER, tr(text), strong(config.text_size + 1.0), c.ink);
}

/// The locator that a station gives in this message.
fn grid_of(h: &Heard) -> Option<&str> {
    match &h.message {
        Message::Cq { grid, .. } => grid.as_deref(),
        Message::To { says: Says::Grid(g), .. } => Some(g),
        Message::Beacon { grid, .. } => grid.as_deref(),
        _ => None,
    }
}

#[expect(clippy::too_many_arguments)]
fn message(ui: &Ui, rect: Rect, h: &Heard, s: &Station, config: &Config, now: Option<&Now>, selected: bool, hovered: bool) {
    let c = pal(ui.ctx());
    let p = ui.painter();
    let for_me = h.kinds.contains(&Kind::CallsYou);
    let cq = h.kinds.contains(&Kind::Cq);
    if hovered {
        p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, c.hover);
    }
    // Nobody makes a contact in WSPR, so there it says nothing.
    let known = s.set.mode.has_contacts() && h.message.from().is_some_and(|f| s.log.has(f, &config.band));
    let marked = mark(h, known, config);
    if let Some((kind, color)) = marked {
        let strength = if kind == Kind::CallsYou { 0.34 } else { 0.18 };
        tint(ui, rect, color, strength);
    }
    let mut ink = c.ink;
    if let Some([back, front]) = h.message.from().and_then(|f| s.painted.get(f)) {
        let color = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        if let Some(b) = back {
            p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, color(*b));
        }
        ink = front.map_or(ink, color);
    }
    if selected {
        p.rect_stroke(rect.shrink2(vec2(1.0, 1.5)), 4.0, Stroke::new(1.5, RING), egui::StrokeKind::Inside);
    }
    let y = rect.center().y;
    let numbers = [format!("{:+.0}", h.snr), format!("{:+.1}", h.dt), format!("{:.0}", h.hz)];
    for ((x, _), text) in COLUMNS.into_iter().zip(numbers) {
        p.text(pos2(rect.left() + x, y), Align2::RIGHT_CENTER, tr(text), body(14.0), c.muted);
    }
    if h.late {
        p.text(pos2(rect.left() + (COLUMNS[2].0 + TEXT) / 2.0, y), Align2::CENTER_CENTER, icon::CLOCK, body(14.0), c.muted);
    }
    let size = config.text_size + 2.0;
    let font: FontId = if for_me || cq { strong(size) } else { body(size) };
    let text = p.layout_job(text_with_marks(&h.text, font, ink, now, config));
    let end = rect.left() + TEXT + text.size().x;
    p.galley(pos2(rect.left() + TEXT, y - text.size().y / 2.0), text, ink);
    let news = marked.map(|(k, _)| k.names().1).filter(|t| !t.is_empty());
    let tag = match () {
        _ if let Message::Beacon { dbm, .. } = &h.message => Some((watts(*dbm), c.muted)),
        _ if for_me => Some(("For you".to_string(), c.ink)),
        _ if news.is_some() => Some((news.unwrap_or_default().to_string(), c.ink)),
        _ if known => Some((format!("{} in your log", icon::CHECK), c.muted)),
        _ if cq => Some(("Calls CQ".into(), c.good_text)),
        _ => None,
    };
    if let Some((text, color)) = tag {
        let text = p.layout_no_wrap(tr(text), body(13.0), color);
        let left = rect.right() - 10.0 - text.size().x;
        // The colour of the line says it too, so in a narrow list the message comes first.
        if end + 8.0 <= left {
            p.galley(pos2(left, y - text.size().y / 2.0), text, color);
        }
    }
    // The country and the distance, where there is room.
    if rect.width() > 700.0 {
        let far = grid_of(h).and_then(|g| place::describe(config.here(), g, config.miles));
        let text = [country(h, config), far].into_iter().flatten().collect::<Vec<_>>().join(", ");
        p.text(pos2(rect.left() + 0.56 * rect.width(), y), Align2::LEFT_CENTER, tr(text), body(14.0), c.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_in_the_log_has_a_colour() {
        let mut c = Config::default();
        let with = |kinds: &[Kind]| {
            let mut h = Heard::new(armchaircopy::decoder::Decode { text: "CQ K1ABC FN42".into(), dt: 0.0, hz: 1000.0, snr: 0.0 });
            h.kinds = kinds.to_vec();
            h
        };
        let kind = |c: &Config, kinds: &[Kind], known| mark(&with(kinds), known, c).map(|(k, _)| k);
        assert_eq!(kind(&c, &[Kind::Cq], false), Some(Kind::Cq));
        assert_eq!(kind(&c, &[Kind::Cq], true), Some(Kind::InLog));
        assert_eq!(kind(&c, &[], true), Some(Kind::InLog));
        // Who calls you, and what is new, comes first.
        assert_eq!(kind(&c, &[Kind::CallsYou, Kind::Cq], true), Some(Kind::CallsYou));
        assert_eq!(kind(&c, &[Kind::Country, Kind::Cq], true), Some(Kind::Country));
        c.marks.iter_mut().filter(|m| m.kind == Kind::InLog).for_each(|m| m.on = false);
        assert_eq!((kind(&c, &[Kind::Cq], true), kind(&c, &[], true)), (Some(Kind::Cq), None));
    }

    #[test]
    fn the_station_of_now_is_marked() {
        let now = Now { call: "PJ4/K1ABC".into(), grid: Some("FN42ab".into()) };
        let marked = |text: &str, c: &Config| {
            let job = text_with_marks(text, body(15.0), Color32::WHITE, Some(&now), c);
            assert_eq!(job.text, text);
            let back = |s: &&eframe::egui::text::LayoutSection| s.format.background != Color32::TRANSPARENT;
            job.sections.iter().filter(back).map(|s| job.text[s.byte_range.start.0..s.byte_range.end.0].to_string()).collect::<Vec<_>>()
        };
        let c = Config { call: "PA0BWL".into(), ..Config::default() };
        assert_eq!(marked("CQ K1ABC FN42", &c), ["K1ABC", "FN42"]);
        assert_eq!(marked("<K1ABC> G4ABC -05", &c), ["<K1ABC>"]);
        assert_eq!(marked("CQ K1ABC FN42", &Config { mark_call: false, ..c.clone() }), ["FN42"]);
        assert!(marked("CQ G4ABC IO91", &c).is_empty());
    }
}
