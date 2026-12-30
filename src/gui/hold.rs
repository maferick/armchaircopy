//! The list holds still while the mouse moves over it, so that a click lands on the station that was meant. What comes
//! in meanwhile waits, and is there as soon as the mouse is away or lies still.

use std::collections::VecDeque;

use eframe::egui::{Rect, Ui};
use egui_phosphor::regular as icon;

use armchaircopy::callers::Caller;
use armchaircopy::fox::Hound;
use armchaircopy::station::{Period, Station};

use super::theme::*;
use super::words::rich;
use super::{List, View, Window};

/// It lets go when the mouse did nothing for so many seconds.
const LETS_GO_S: f32 = 4.0;

/// The list as it was when the mouse came over it.
pub struct Held {
    list: List,
    pub callers: Vec<Caller>,
    pub periods: VecDeque<Period>,
    pub hounds: Vec<Hound>,
    /// How many were tried.
    tried: usize,
    /// How many wait to be shown.
    pub new: usize,
}

fn messages(all: &VecDeque<Period>) -> usize {
    all.iter().map(|p| p.heard.len()).sum()
}

impl Window {
    /// Whether the mouse is at work over the list.
    fn is_pointing(&self, ui: &Ui, s: &Station) -> bool {
        let still = ui.input(|i| i.pointer.time_since_last_movement().min(i.pointer.time_since_last_click()).min(i.time_since_last_scroll()));
        let over = |r: Rect| ui.input(|i| i.pointer.latest_pos().is_some_and(|p| r.contains(p)));
        self.view == View::Main && still < LETS_GO_S && self.list_at.is_some_and(over) && !s.periods.is_empty()
    }

    /// Holds the list, or lets go of it. `callers` are those of now.
    pub fn hold(&mut self, ui: &Ui, s: &Station, callers: &[Caller]) {
        if !self.is_pointing(ui, s) {
            self.held = None;
            return;
        }
        let list = self.list;
        let shows_callers = list == List::Callers && s.set.mode.has_contacts();
        // Another source of sound or another mode begins with an empty list.
        let past = list == List::Contacts && s.set.mode.has_contacts();
        let same = |h: &Held| h.list == list && (shows_callers || past || h.periods.back().is_some_and(|p| p.mode == s.set.mode && s.periods.iter().any(|x| x.at == p.at)));
        if !self.held.as_ref().is_some_and(same) {
            let periods = if shows_callers || past { VecDeque::new() } else { s.periods.clone() };
            let hounds = if s.is_fox() { s.fox.list().into_iter().cloned().collect() } else { vec![] };
            self.held = Some(Held { list, callers: callers.to_vec(), periods, hounds, tried: s.history.all.len(), new: 0 });
        }
        if let Some(h) = &mut self.held {
            h.new = match () {
                _ if s.is_fox() && shows_callers => s.fox.list().iter().filter(|c| !h.hounds.iter().any(|o| o.call == c.call)).count(),
                _ if shows_callers => callers.iter().filter(|c| !h.callers.iter().any(|o| o.call == c.call)).count(),
                _ if past => s.history.all.len().saturating_sub(h.tried),
                _ => messages(&s.periods).saturating_sub(messages(&h.periods)),
            };
        }
    }

    /// A few quiet words next to the names of the lists.
    pub fn says_it_holds(&self, ui: &mut Ui) {
        let Some(h) = &self.held else { return };
        let text = match h.new {
            _ if ui.available_width() < 330.0 => icon::PAUSE.to_string(),
            0 => format!("{}  holds still", icon::PAUSE),
            n => format!("{}  holds still, {n} new", icon::PAUSE),
        };
        ui.label(rich(text).font(body(13.0)).color(pal(ui.ctx()).muted));
    }
}
