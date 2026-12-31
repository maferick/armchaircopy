//! The stations that can be answered now, large enough to read from a chair.

use eframe::egui::{self, Align2, Label, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::callers::Caller;
use armchaircopy::station::Station;
use armchaircopy::worked::Kind;

use super::theme::*;
use super::words::{rich, tr};
use super::heard::{LATE, country, mark};
use super::{Do, Window};

const ROW: f32 = 50.0;

/// From one bar for what can only just be decoded to five for a loud signal.
fn bars(snr: f32) -> i32 {
    1 + [-18.0, -12.0, -5.0, 3.0].iter().filter(|l| snr >= **l).count() as i32
}

impl Window {
    pub fn callers(&mut self, ui: &mut Ui, s: &Station, all: &[Caller]) {
        let c = pal(ui.ctx());
        if all.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                let heard = s.periods.iter().any(|p| !p.heard.is_empty());
                if self.left_out > 0 {
                    ui.label(rich("Nobody new is calling now").font(strong(20.0)));
                    let n = self.left_out;
                    let text = if n == 1 { "1 other station calls. Take the tick at \"Only new\" away to see it.".into() } else { format!("{n} other stations call. Take the tick at \"Only new\" away to see them.") };
                    ui.add(Label::new(rich(text).font(body(16.0)).color(c.muted)));
                    return;
                }
                let text = if heard { "Nobody is calling now" } else { "No messages yet" };
                ui.label(rich(text).font(strong(20.0)));
                let text = if heard { "You can call CQ yourself, or wait for the next period.".into() } else { format!("They appear at the end of each period of {}.", s.set.mode.period_text()) };
                ui.add(Label::new(rich(text).font(body(16.0)).color(c.muted)));
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, ROW, all.len(), |ui, range| {
            for k in &all[range] {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                let selected = self.selected.as_ref().is_some_and(|(_, h)| h.message.from() == Some(&k.call));
                self.caller(ui, rect.shrink2(vec2(0.0, 2.5)), k, s, selected, r.hovered());
                let r = if k.heard.late { r.on_hover_text(tr(LATE)) } else { r };
                if r.clicked() || r.double_clicked() {
                    self.selected = Some((k.at, k.heard.clone()));
                }
                if r.double_clicked() && !s.recording && s.sequence.step().is_none() {
                    self.todo.push(Do::Answer(k.at, k.heard.clone()));
                }
            }
        });
    }

    fn caller(&self, ui: &Ui, rect: Rect, k: &Caller, s: &Station, selected: bool, hovered: bool) {
        let c = pal(ui.ctx());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, if hovered { c.hover } else { c.row });
        if k.calls_me {
            p.rect_filled(rect, 6.0, AMBER.gamma_multiply(0.30));
            p.rect_filled(Rect::from_min_size(rect.min, vec2(5.0, rect.height())), 3.0, AMBER);
        }
        if selected {
            p.rect_stroke(rect, 6.0, Stroke::new(2.0, RING), egui::StrokeKind::Inside);
        }
        let y = rect.center().y;
        let ink = if k.known && !k.calls_me { c.muted } else { c.ink };
        p.text(pos2(rect.left() + 18.0, y), Align2::LEFT_CENTER, tr(&k.call), strong(22.0), ink);
        let place = match (&k.far, &k.grid) {
            (Some(far), _) => far.clone(),
            (None, Some(g)) => g.clone(),
            (None, None) => String::new(),
        };
        let x = rect.left() + 0.24 * rect.width();
        match country(&k.heard, &s.set) {
            Some(name) => {
                // As much of the name as fits.
                let text = p.layout_no_wrap(tr(name), body(15.0), c.ink);
                let room = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.left() + 0.44 * rect.width(), rect.bottom()));
                p.with_clip_rect(room).galley(pos2(x, y - 19.0), text, c.ink);
                p.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(place), body(14.0), c.muted);
            }
            None => _ = p.text(pos2(x, y), Align2::LEFT_CENTER, tr(place), body(17.0), c.muted),
        }

        // How strong, as on a telephone.
        let left = rect.left() + 0.45 * rect.width();
        let n = bars(k.heard.snr);
        for i in 0..5 {
            let high = 6.0 + i as f32 * 4.0;
            let at = Rect::from_min_max(pos2(left + i as f32 * 8.0, y + 11.0 - high), pos2(left + i as f32 * 8.0 + 5.0, y + 11.0));
            p.rect_filled(at, 1.0, if i < n { LAMP } else { c.off });
        }
        p.text(pos2(left + 50.0, y), Align2::LEFT_CENTER, tr(format!("{:+.0} dB", k.heard.snr)), body(15.0), c.muted);

        if k.heard.late {
            p.text(pos2(left + 112.0, y), Align2::CENTER_CENTER, icon::CLOCK, body(15.0), c.muted);
        }

        // Every station is silent in the period after its call.
        let ago = (s.set.mode.period_of(self.now()) - k.at - s.set.mode.period_ms()) / 1000;
        if ago > s.set.mode.period_ms() / 1000 && !s.recording {
            p.text(pos2(rect.left() + 0.64 * rect.width(), y), Align2::LEFT_CENTER, tr(format!("{ago} s ago")), body(14.0), c.muted);
        }
        // New countries and so on, if the user wants to see those.
        let marked = mark(&k.heard, k.known, &s.set).filter(|(kind, _)| !matches!(kind, Kind::Cq | Kind::CallsYou));
        let news = marked.filter(|(kind, _)| !kind.names().1.is_empty());
        if let Some((_, color)) = marked {
            let at = Rect::from_min_size(rect.min + vec2(0.0, 0.0), vec2(5.0, rect.height()));
            p.rect_filled(at, 3.0, color);
        }
        let (text, font, color) = match () {
            _ if k.calls_me => ("Calls you".into(), strong(18.0), c.ink),
            _ if let Some((kind, _)) = news => {
                let text = kind.names().1;
                let mut first = text.chars();
                let text = first.next().map(|c| c.to_uppercase().collect::<String>() + first.as_str()).unwrap_or_default();
                (k.wanted.as_ref().map_or(text.clone(), |w| format!("{text}, calls {w} only")), strong(15.0), c.ink)
            }
            _ if k.known => (format!("{}  in your log", icon::CHECK), body(15.0), c.muted),
            _ => (k.wanted.as_ref().map_or("Calls CQ".into(), |w| format!("Calls {w} only")), body(15.0), c.good_text),
        };
        p.text(pos2(rect.right() - 14.0, y), Align2::RIGHT_CENTER, tr(text), font, color);
    }
}
