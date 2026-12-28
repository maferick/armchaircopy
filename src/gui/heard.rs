//! The list of messages, period by period.

use eframe::egui::{self, Align2, Color32, FontId, Label, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::contact::Heard;
use armchaircopy::message::same_station;
use armchaircopy::place;
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, hms};
use armchaircopy::worked::Kind;

use super::theme::*;
use super::{Do, List, Window};


enum Row<'a> {
    /// A new period: its start, how many messages there were, and whether this station was sending.
    Period(Ms, usize, bool),
    Heard(Ms, &'a Heard),
    Sent(&'a str),
}

/// Right edges of the numbers, and where the text starts.
const COLUMNS: [(f32, &str); 3] = [(44.0, "dB"), (100.0, "DT"), (152.0, "Hz")];
const TEXT: f32 = 172.0;

/// What can be marked about a message, by the first line of the user's list that fits.
pub fn mark(h: &Heard, config: &Config) -> Option<(Kind, Color32)> {
    let m = config.marks.iter().find(|m| m.on && h.kinds.contains(&m.kind))?;
    Some((m.kind, Color32::from_rgb(m.color[0], m.color[1], m.color[2])))
}

/// The country, as the user wants it.
pub fn country(h: &Heard, config: &Config) -> Option<String> {
    let c = h.country.as_ref().filter(|_| config.show_country)?;
    Some(if config.short_countries { c.prefix.clone() } else { c.name.clone() })
}

impl Window {
    pub fn heard(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let c = pal(ui.ctx());
        let high = config.text_size + 12.0;
        let head = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover()).0;
        for (x, name) in COLUMNS {
            ui.painter().text(pos2(head.left() + x, head.center().y), Align2::RIGHT_CENTER, name, body(13.0), c.muted);
        }
        ui.painter().text(pos2(head.left() + TEXT, head.center().y), Align2::LEFT_CENTER, "Message", body(13.0), c.muted);

        let (all, only_cq) = (self.list == List::All, self.only_cq);
        let with = s.sequence.with().map(|w| w.call.as_str());
        let wide = s.set.mode.wide_hz();
        let wanted = |h: &Heard| match () {
            _ if h.kinds.contains(&Kind::CallsYou) => true,
            _ if all => !only_cq || h.kinds.contains(&Kind::Cq),
            _ => (h.hz - config.listen_hz).abs() <= wide || with.is_some_and(|w| h.message.from().is_some_and(|f| same_station(f, w))),
        };
        let mut rows = vec![];
        for p in &s.periods {
            let heard: Vec<&Heard> = p.heard.iter().filter(|h| wanted(h)).collect();
            if !all && heard.is_empty() && p.sent.is_none() {
                continue;
            }
            let mut these = vec![];
            if config.period_lines {
                these.push(Row::Period(p.at, heard.len(), p.sent.is_some()));
            }
            these.extend(p.sent.as_deref().map(Row::Sent));
            these.extend(heard.into_iter().map(|h| Row::Heard(p.at, h)));
            rows.push(these);
        }
        if config.newest_on_top {
            rows.reverse();
        }
        let rows: Vec<Row> = rows.into_iter().flatten().collect();
        if rows.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(if all { "No messages yet" } else { "Nothing near you yet" }).font(strong(17.0)));
                let text = format!("They appear at the end of each period of {}.", s.set.mode.period_text());
                ui.add(Label::new(RichText::new(text).color(c.muted)));
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).stick_to_bottom(!config.newest_on_top).show_rows(ui, high, rows.len(), |ui, range| {
            for row in &rows[range] {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
                match row {
                    Row::Period(at, n, sent) => period(ui, rect, *at, *n, *sent),
                    Row::Sent(text) => sent(ui, rect, text, config),
                    Row::Heard(at, h) => {
                        let selected = self.selected.as_ref().is_some_and(|(a, x)| a == at && x.text == h.text);
                        message(ui, rect, h, s, config, selected, r.hovered());
                        if r.clicked() || r.double_clicked() {
                            self.selected = Some((*at, (*h).clone()));
                        }
                        if r.double_clicked() && !s.recording {
                            self.todo.push(Do::Answer(*at, (*h).clone()));
                        }
                        let hz = h.hz;
                        r.context_menu(|ui| {
                            if ui.button(format!("Listen at {hz:.0} Hz")).clicked() {
                                self.change(move |c| c.listen_hz = hz);
                                ui.close();
                            }
                            if ui.button(format!("Send at {hz:.0} Hz")).clicked() {
                                self.change(move |c| c.send_hz = hz);
                                ui.close();
                            }
                            if ui.button("Copy the message").clicked() {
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
    let time = ui.painter().text(pos2(rect.left() + 4.0, y), Align2::LEFT_CENTER, hms(at), strong(13.0), c.muted);
    let text = match n {
        0 if sent => "you were sending".into(),
        0 => "nothing heard".into(),
        1 => "1 message".into(),
        n => format!("{n} messages"),
    };
    let count = ui.painter().text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, text, body(13.0), c.muted);
    ui.painter().hline(time.right() + 8.0..=count.left() - 8.0, y, Stroke::new(1.0, c.edge));
}

/// A coloured row with a bar in front.
fn tint(ui: &Ui, rect: Rect, color: Color32, strength: f32) {
    let rect = rect.shrink2(vec2(0.0, 1.0));
    ui.painter().rect_filled(rect, 4.0, color.gamma_multiply(strength));
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, rect.height())), 2.0, color);
}

fn sent(ui: &Ui, rect: Rect, text: &str, config: &Config) {
    let c = pal(ui.ctx());
    tint(ui, rect, RED, 0.16);
    let y = rect.center().y;
    ui.painter().text(pos2(rect.left() + COLUMNS[2].0, y), Align2::RIGHT_CENTER, "You sent", body(14.0), c.red_text);
    ui.painter().text(pos2(rect.left() + TEXT, y), Align2::LEFT_CENTER, text, strong(config.text_size + 1.0), c.ink);
}

fn message(ui: &Ui, rect: Rect, h: &Heard, s: &Station, config: &Config, selected: bool, hovered: bool) {
    let c = pal(ui.ctx());
    let p = ui.painter();
    let for_me = h.kinds.contains(&Kind::CallsYou);
    let cq = h.kinds.contains(&Kind::Cq);
    if hovered {
        p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 4.0, c.hover);
    }
    let marked = mark(h, config);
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
        p.text(pos2(rect.left() + x, y), Align2::RIGHT_CENTER, text, body(14.0), c.muted);
    }
    let size = config.text_size + 2.0;
    let font: FontId = if for_me || cq { strong(size) } else { body(size) };
    p.text(pos2(rect.left() + TEXT, y), Align2::LEFT_CENTER, &h.text, font, ink);
    let known = h.message.from().is_some_and(|f| s.log.has(f, &config.band));
    let news = marked.map(|(k, _)| k.names().1).filter(|t| !t.is_empty());
    let tag = match () {
        _ if for_me => Some(("For you".to_string(), c.ink)),
        _ if news.is_some() => Some((news.unwrap_or_default().to_string(), c.ink)),
        _ if known => Some((format!("{} in your log", icon::CHECK), c.muted)),
        _ if cq => Some(("Calls CQ".into(), c.good_text)),
        _ => None,
    };
    if let Some((text, color)) = tag {
        p.text(pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, text, body(13.0), color);
    }
    // The country and the distance, where there is room.
    if rect.width() > 700.0 {
        let grid = match &h.message {
            armchaircopy::message::Message::Cq { grid, .. } => grid.as_deref(),
            _ => None,
        };
        let far = grid.and_then(|g| place::describe(config.here(), g, config.miles));
        let text = [country(h, config), far].into_iter().flatten().collect::<Vec<_>>().join(", ");
        p.text(pos2(rect.left() + 0.56 * rect.width(), y), Align2::LEFT_CENTER, text, body(14.0), c.muted);
    }
}
