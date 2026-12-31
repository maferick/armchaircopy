//! The waterfall, with the scale above it.

use eframe::egui::{self, Align2, Color32, ColorImage, CornerRadius, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};

use armchaircopy::config::{Config, Curve, Fall};
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, hms};
use armchaircopy::waterfall::{BIN_HZ, BINS, PER_SECOND};

use super::theme::*;
use super::words::tr;
use super::{Page, Window};

/// So many rows at most go to the graphics card. A longer picture puts some together.
const MOST_ROWS: usize = 360;

#[derive(Default)]
pub struct Texture {
    handle: Option<TextureHandle>,
    made: Option<(u64, Fall)>,
}

/// The part of the frequencies that is shown.
fn shown(f: &Fall) -> std::ops::Range<usize> {
    let from = (f.from_hz / BIN_HZ) as usize;
    from..((f.to_hz / BIN_HZ) as usize).clamp(from + 10, BINS)
}

impl Texture {
    /// Newest at the top, like in other programs for digital modes.
    fn update(&mut self, ctx: &egui::Context, s: &Station) -> &TextureHandle {
        let (w, f) = (&s.waterfall, &s.set.fall.for_mode(s.set.mode));
        if self.handle.is_none() || self.made.as_ref().is_none_or(|(n, was)| *n != w.made || was != f) {
            self.made = Some((w.made, f.clone()));
            let colors = fall_colors(f);
            let part = shown(f);
            let whole = f.seconds as usize * PER_SECOND;
            let together = whole.div_ceil(MOST_ROWS);
            let mut image = ColorImage::filled([part.len(), whole / together], colors[0]);
            // Rows are put together by their number and not by their place, or a slow picture would shimmer.
            let mut groups: std::collections::BTreeMap<std::cmp::Reverse<u64>, Vec<&[u8]>> = Default::default();
            for (n, row) in (0..w.made).rev().zip(w.rows.iter().rev()).take(whole) {
                groups.entry(std::cmp::Reverse(n / together as u64)).or_default().push(&row.levels[part.clone()]);
            }
            for (rows, line) in groups.values().zip(image.pixels_mut().chunks_exact_mut(part.len())) {
                for (i, p) in line.iter_mut().enumerate() {
                    let sum: usize = rows.iter().map(|r| r[i] as usize).sum();
                    *p = colors[sum / rows.len()];
                }
            }
            match &mut self.handle {
                Some(h) => h.set(image, TextureOptions::LINEAR),
                h => *h = Some(ctx.load_texture("waterfall", image, TextureOptions::LINEAR)),
            }
        }
        self.handle.as_ref().expect("it was made above")
    }
}

/// The list keeps at least this much, with what is above it.
const LIST: f32 = 224.0;
const LEAST: f32 = 110.0;
/// Of the room for the waterfall and the list together.
const USUAL: f32 = 0.356;
const GRIP: f32 = 14.0;

/// How high the waterfall is with its scale. `kept`: what the user made of it, or 0.
pub fn high(room: f32, kept: f32) -> f32 {
    let usual = (room * USUAL).clamp(LEAST, 360.0);
    (if kept > 0.0 { kept } else { usual }).clamp(LEAST, (room - LIST).max(LEAST))
}

impl Window {
    /// The height of now. The setting is in points of the normal size, so that another size of the letters changes
    /// nothing about it.
    pub fn fall_high(&self, ui: &Ui, config: &Config) -> f32 {
        // The mouse can go far above the waterfall, and that is not the usual height.
        let kept = self.pull.map_or(config.fall_high / ui.ctx().zoom_factor(), |p| p.max(1.0));
        high(ui.available_height(), kept)
    }

    /// The line under the waterfall that makes it higher or lower.
    pub fn grip(&mut self, ui: &mut Ui, now: f32) {
        let c = pal(ui.ctx());
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), GRIP), Sense::click_and_drag());
        let held = r.hovered() || r.dragged();
        let bar = Rect::from_center_size(rect.center(), vec2(52.0, 4.0));
        ui.painter().rect_filled(bar, 2.0, if held { RING } else { c.off });
        if r.dragged() {
            // Beyond the limits it does not go on, but the mouse may come back.
            self.pull = Some(self.pull.unwrap_or(now) + r.drag_delta().y);
        }
        if r.drag_stopped() {
            self.pull = None;
            let kept = now * ui.ctx().zoom_factor();
            self.change(move |c| c.fall_high = kept);
        }
        if r.double_clicked() {
            self.pull = None;
            self.change(|c| c.fall_high = 0.0);
        }
        r.on_hover_cursor(egui::CursorIcon::ResizeVertical).on_hover_text(tr("Drag this for a taller or lower waterfall. A double click puts the usual height back."));
    }

    pub fn waterfall(&mut self, ui: &mut Ui, s: &Station, config: &Config, height: f32) {
        let c = pal(ui.ctx());
        let mode = config.mode;
        let f = &config.fall.for_mode(mode);
        let (whole, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        let (scale, fall) = whole.split_top_bottom_at_y(whole.top() + 26.0);
        let wide = f.to_hz - f.from_hz;
        let x_of = |hz: f32| fall.left() + (hz - f.from_hz) / wide * fall.width();
        let id = self.fall.update(ui.ctx(), s).id();
        let p = ui.painter().with_clip_rect(whole);
        p.rect_filled(fall, 0.0, fall_colors(f)[0]);
        p.image(id, fall, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

        let step = if wide > 1500.0 { 500 } else if wide > 400.0 { 200 } else { 50 };
        for hz in (0..=5000).step_by(step).filter(|hz| (f.from_hz..f.to_hz).contains(&(*hz as f32))) {
            let x = x_of(hz as f32);
            let first = x - fall.left() < 12.0;
            if !first {
                p.vline(x, fall.y_range(), Stroke::new(1.0, Color32::from_white_alpha(18)));
            }
            let (text, align) = if first { (format!("{hz} Hz"), Align2::LEFT_CENTER) } else { (hz.to_string(), Align2::CENTER_CENTER) };
            p.text(pos2(x, scale.top() + 9.0), align, tr(text), body(13.0), c.muted);
        }
        if f.times {
            self.times(ui, s, fall, f);
        }
        self.curve(ui, s, fall, f);
        // Where the other station is, and where this one sends.
        let mark = |hz: f32, color: Color32| {
            let at = Rect::from_x_y_ranges(x_of(hz)..=x_of(hz + mode.wide_hz()), scale.bottom() - 7.0..=scale.bottom());
            p.rect_filled(at, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, color);
            for x in [at.left(), at.right()] {
                p.vline(x, fall.y_range(), Stroke::new(1.0, color));
            }
        };
        if mode.has_contacts() || self.selected.is_some() {
            mark(s.sequence.with().map(|w| w.hz).or(self.selected.as_ref().map(|(_, h)| h.hz)).unwrap_or(config.listen_hz), LAMP);
        }
        mark(s.send_hz(), RED);
        if s.is_fox() {
            // Room for the other messages.
            (1..s.set.fox.at_once).for_each(|i| mark(s.send_hz() + i as f32 * armchaircopy::fox::APART_HZ, RED));
        }
        p.rect_stroke(fall, 0.0, Stroke::new(1.0, c.edge), StrokeKind::Inside);

        let hz_at = |x: f32| config.in_range(((x - fall.left()) / fall.width() * wide + f.from_hz - mode.wide_hz() / 2.0).round());
        if let Some(at) = r.interact_pointer_pos() {
            if r.clicked() {
                let (hz, keys) = (hz_at(at.x), ui.input(|i| i.modifiers));
                self.change(move |c| {
                    if !keys.shift {
                        c.send_hz = hz;
                    }
                    if keys.shift || keys.ctrl {
                        c.listen_hz = hz;
                    }
                });
            } else if r.secondary_clicked() {
                self.clicked_hz = hz_at(at.x);
            }
        }
        let hz = self.clicked_hz;
        r.context_menu(|ui| {
            let mut one = |text: String, change: fn(&mut Config, f32)| {
                if ui.button(tr(text)).clicked() {
                    self.change(move |c| change(c, hz));
                    ui.close();
                }
            };
            one(format!("Send at {hz:.0} Hz"), |c, hz| c.send_hz = hz);
            one(format!("Listen at {hz:.0} Hz"), |c, hz| c.listen_hz = hz);
            one("Both here".into(), |c, hz| (c.send_hz, c.listen_hz) = (hz, hz));
            one("Send where you listen".into(), |c, _| c.send_hz = c.listen_hz);
            one("Listen where you send".into(), |c, _| c.listen_hz = c.send_hz);
            ui.separator();
            if ui.button(tr("Colours and speed of the waterfall")).clicked() {
                self.open_settings(Page::Look);
                ui.close();
            }
        });
        r.on_hover_text(tr("Red is where you send, green is the other station. Click to send at another place. The right button shows more."));
    }

    /// A line and the time where a period starts.
    fn times(&self, ui: &Ui, s: &Station, fall: Rect, f: &Fall) {
        let mode = s.set.mode;
        let Some(newest) = s.waterfall.rows.back().map(|r| r.at) else { return };
        let per_ms = fall.height() / (f.seconds as f32 * 1000.0);
        let step = 1000 / PER_SECOND as Ms;
        // A line for each one, but not on top of each other.
        let mut last = fall.top();
        // How much time is not in the picture, because it stood still.
        let mut missing = 0;
        let rows = &s.waterfall.rows;
        for (row, before) in rows.iter().rev().zip(rows.iter().rev().skip(1)) {
            let still = Some(row.at - before.at - step).filter(|m| *m > 2 * step).unwrap_or(0);
            let began = missing;
            missing += still;
            let at = mode.period_of(row.at);
            if at <= before.at {
                continue;
            }
            let from = if still > 0 { at.max(row.at - step) } else { at };
            let y = fall.top() + (newest - began - from) as f32 * per_ms;
            if y > fall.bottom() - 1.0 {
                return;
            }
            if y - 20.0 > last {
                last = y;
                let p = ui.painter();
                p.hline(fall.x_range(), y, Stroke::new(1.0, Color32::from_white_alpha(70)));
                let text = p.layout_no_wrap(tr(hms(at)), body(12.0), Color32::from_white_alpha(200));
                let place = Rect::from_min_size(pos2(fall.left() + 6.0, y - 17.0), text.size());
                p.rect_filled(place.expand2(vec2(3.0, 0.0)), 2.0, Color32::from_black_alpha(150));
                p.galley(place.min, text, Color32::WHITE);
            }
        }
    }

    /// How strong every frequency is, as a line at the bottom.
    fn curve(&self, ui: &Ui, s: &Station, fall: Rect, f: &Fall) {
        let n = match f.curve {
            Curve::Off => return,
            Curve::Now => PER_SECOND / 2,
            Curve::Average => f.seconds as usize * PER_SECOND,
        };
        let rows: Vec<_> = s.waterfall.rows.iter().rev().take(n).collect();
        if rows.is_empty() {
            return;
        }
        let high = (fall.height() * 0.4).min(90.0);
        let part = shown(f);
        let per = part.len() as f32 / fall.width();
        let strength = |x: usize| {
            let bins = part.start + (x as f32 * 2.0 * per) as usize..(part.start + ((x + 1) as f32 * 2.0 * per) as usize + 1).min(BINS);
            // The strongest of what falls on one point, averaged over time.
            rows.iter().map(|r| r.levels[bins.clone()].iter().copied().max().unwrap_or(0) as f32).sum::<f32>() / rows.len() as f32 / 255.0
        };
        let line: Vec<_> = (0..(fall.width() / 2.0) as usize).map(|x| pos2(fall.left() + x as f32 * 2.0, fall.bottom() - 2.0 - strength(x) * high)).collect();
        // Dark around it, so that it can be seen on any colour.
        ui.painter().add(Shape::line(line.clone(), Stroke::new(4.0, Color32::from_black_alpha(170))));
        ui.painter().add(Shape::line(line, Stroke::new(1.5, Color32::WHITE)));
    }
}
