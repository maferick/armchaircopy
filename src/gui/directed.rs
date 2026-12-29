//! The question before an answer to a CQ that is for others.

use eframe::egui::Ui;

use armchaircopy::contact::Heard;
use armchaircopy::directed::{CONTINENTS, For, not_for};
use armchaircopy::message::Message;
use armchaircopy::station::Station;
use armchaircopy::time::Ms;

use super::contact::{Kind, card, wide};
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, Window, small};

/// The word in this CQ, and for whom it is, if that is probably not this station.
fn ask(s: &Station, h: &Heard) -> Option<(String, For)> {
    let Message::Cq { wanted: Some(w), from, .. } = &h.message else { return None };
    if s.sequence.is_hound() || s.is_fox() {
        return None;
    }
    Some((w.clone(), not_for(&s.set.call, w, from, &s.countries, s.set.rules.activity)?))
}

impl Window {
    /// Whether the answer has to wait for a question. Then it is on the screen now.
    pub fn asks_first(&mut self, at: Ms, h: &Heard) -> bool {
        let ask = self.engine.config().ask_directed && ask(&self.engine.lock(), h).is_some();
        self.asking = h.message.from().filter(|_| ask).map(String::from);
        if ask {
            self.selected = Some((at, h.clone()));
        }
        ask
    }

    /// The question, as long as its station is the chosen one and still calls others.
    pub fn question(&mut self, ui: &mut Ui, s: &Station) -> bool {
        let of = self.selected.clone().filter(|(_, h)| self.asking.is_some() && h.message.from() == self.asking.as_deref());
        let Some(((at, h), (word, whom))) = of.and_then(|x| Some((x.clone(), ask(s, &x.1)?))) else {
            self.asking = None;
            return false;
        };
        let c = pal(ui.ctx());
        let who = h.message.from().unwrap_or_default();
        card(ui, c.notice, c.notice_edge, |ui| {
            ui.label(rich(who).font(strong(26.0)));
            ui.label(rich(format!("calls \"CQ {word}\"")).font(strong(17.0)));
            let text = match &whom {
                For::Dx { same_country: true } => "Mostly that is for stations far away, and this one is in your own country. The word has no fixed meaning.".into(),
                For::Dx { .. } => "Mostly that is for stations far away, and this one is on your own continent. The word has no fixed meaning.".into(),
                For::Continent(x) => {
                    let name = CONTINENTS.iter().find(|(k, _)| k == x).map_or("", |(_, n)| n);
                    format!("That is for stations in {}.", tr(name))
                }
                For::Country(name) => format!("Probably that is for stations in {}.", tr(name)),
                For::State(None) => "Probably that is for one state or province in North America.".into(),
                For::State(Some(name)) => format!("Probably that is for one state or province in North America, or for {}.", tr(name)),
                For::Park => "The station is in a park or in nature, for a program that counts those. Mostly everybody may answer.".into(),
                For::Summit => "The station is on a mountain, for a program that counts those. Mostly everybody may answer.".into(),
                For::Island => "The station is on an island, for a program that counts those. Mostly everybody may answer.".into(),
                For::LowPower => "The station has little power. Mostly everybody may answer.".into(),
                For::Contest => "The station is in a contest that you did not choose. The messages are other ones there. You choose it in Settings, Contest, expedition.".into(),
                For::Elsewhere => format!("Mostly that says where it listens: at {word} kHz of this band, and not here."),
                For::Unclear => "This program does not know for whom that is.".into(),
            };
            small(ui, text, c.ink);
            ui.add_space(4.0);
            if wide(ui, Kind::Main, true, "Answer anyway".into(), "Enter") {
                self.todo.push(Do::Anyway(at, h.clone()));
            }
            if wide(ui, Kind::Other, true, "Not now".into(), "Esc") {
                self.asking = None;
            }
            small(ui, "In Settings, Contacts you can turn this question off.", c.muted);
        });
        ui.add_space(4.0);
        true
    }
}
