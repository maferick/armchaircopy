//! What goes at the top when there is little room: a small window, or everything in a large size.

use eframe::egui::{self, FontId, Ui};
use egui_phosphor::regular as icon;

use super::theme::*;
use super::words::tr;

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(tr(text), font, pal(ui.ctx()).ink).size().x
}

/// A text on one line, cut to the room there is.
pub fn cut(ui: &Ui, at: egui::Pos2, room: f32, text: &str, font: FontId, color: egui::Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(tr(text), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let text = ui.painter().layout_job(job);
    ui.painter().galley(at - egui::vec2(0.0, text.size().y / 2.0), text, color);
}

/// The top bar. What matters least goes first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Top {
    /// How wide the bar of the period is. 0: a thin one, under the time.
    pub bar: f32,
    pub locator: bool,
    pub utc: bool,
    /// Words about the radio, or only a mark with the words in its hover text.
    pub radio: bool,
    /// The names of the log and the settings next to their marks.
    pub names: bool,
    pub mhz: bool,
    /// So much room for the name of this copy of the program.
    pub copy: f32,
    /// Less room between things and in the buttons.
    pub tight: bool,
}

/// The texts that are there now.
pub struct Texts<'a> {
    pub call: &'a str,
    pub special: Option<&'a str>,
    pub locator: &'a str,
    pub copy: &'a str,
    pub modes: Vec<&'a str>,
    pub dial: &'a str,
    pub warns: bool,
    pub radio: Option<&'a str>,
}

/// The button for the band is at least this wide.
pub fn dial_width(t: &Top) -> f32 {
    if t.mhz { 148.0 } else { 104.0 }
}

pub fn padding(t: &Top) -> f32 {
    if t.tight { 6.0 } else { 11.0 }
}

pub fn between(t: &Top) -> f32 {
    if t.tight { 5.0 } else { 8.0 }
}

impl Top {
    pub fn new(ui: &Ui, texts: &Texts) -> Top {
        let mut t = Top { copy: f32::INFINITY, bar: 110.0, locator: true, utc: true, radio: true, names: true, mhz: true, tight: false };
        let steps: [fn(&mut Top); 7] = [
            |t| t.bar = 60.0,
            |t| t.locator = false,
            |t| t.utc = false,
            |t| t.radio = false,
            |t| t.names = false,
            |t| t.bar = 0.0,
            |t| (t.mhz, t.tight) = (false, true),
        ];
        for step in steps {
            if t.width(ui, texts) <= ui.available_width() {
                return t;
            }
            step(&mut t);
        }
        let over = t.width(ui, texts) - ui.available_width();
        if over > 0.0 {
            t.copy = (text_width(ui, texts.copy, strong(16.0)) - over).max(0.0);
        }
        t
    }

    fn width(&self, ui: &Ui, x: &Texts) -> f32 {
        let (gap, pad) = (between(self), 2.0 * padding(self));
        let w = |text: &str, font| text_width(ui, text, font);
        let mut all = w(x.call, strong(24.0)) + 2.0 * gap;
        match x.special {
            Some(name) => all += w(name, strong(15.0)) + pad + gap,
            None if self.locator && !x.locator.is_empty() => all += w(x.locator, body(16.0)) + gap,
            None => (),
        }
        if !x.copy.is_empty() {
            all += w(x.copy, strong(16.0)) + gap;
        }
        all += x.modes.iter().map(|m| w(m, strong(16.0)) + pad + 2.0).sum::<f32>() + gap;
        all += (w(x.dial, body(15.0)) + pad + 24.0).max(dial_width(self)) + gap;
        if x.warns {
            all += w(icon::WARNING, body(18.0)) + gap;
        }
        if let Some(text) = x.radio {
            all += if self.radio { w(text, body(13.0)) } else { w(icon::RADIO, body(18.0)) } + gap;
        }
        // From here on it is the right side.
        let button = |ic: &str, name: &str| w(&if self.names && !name.is_empty() { format!("{ic}  {name}") } else { ic.into() }, body(15.0)) + pad + gap;
        all += button(icon::LIST, "") + button(icon::GEAR, "Settings") + button(icon::NOTEBOOK, "Log") + gap;
        all += w("00:00:00", strong(24.0)) + 6.0 + gap;
        if self.utc {
            all += w("UTC", body(13.0)) + gap;
        }
        all + if self.bar > 0.0 { self.bar + gap } else { 0.0 }
    }
}

/// The names of the lists, with the letters, the room in a button and between them. The last one has a line of its own.
pub const LISTS: [(f32, f32, f32); 3] = [(17.0, 11.0, 8.0), (15.0, 7.0, 6.0), (15.0, 6.0, 4.0)];

/// Which one of those fits. It is the same for every list, so that no button moves when somebody clicks it.
pub fn lists(ui: &Ui, names: &[&str]) -> usize {
    let width = |(size, pad, gap): (f32, f32, f32)| {
        let buttons: f32 = names.iter().map(|n| text_width(ui, n, strong(size)) + 2.0 * pad + gap).sum();
        let tick = text_width(ui, "Only CQ", body(15.0)).max(text_width(ui, "Only new", body(15.0))) + 26.0 + gap;
        // The mark of a list that holds still, the place in the waterfall and its lock.
        let rest = 15.0 + gap + text_width(ui, "3000 Hz", body(15.0)) + 26.0 + gap + 37.0;
        buttons + tick + rest
    };
    LISTS[..2].iter().position(|l| width(*l) <= ui.available_width()).unwrap_or(2)
}
