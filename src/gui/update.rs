//! What the window says about a newer version of the program. It never fetches one by itself.

use eframe::egui::{Align, Button, Label, Layout, Ui};

use armchaircopy::config::Config;
use armchaircopy::station::Station;
use armchaircopy::update::release::{Version, page};
use armchaircopy::update::{Looked, Stage, State, Why, is_free};

use super::settings::{muted, tick};
use super::words::tr;
use super::{Window, notice};

fn reason(why: Why) -> String {
    match why {
        Why::Busy => "First finish the contact and turn sending off. Then click Update again.".into(),
        Why::NoAnswer => "GitHub does not answer now. Try it again later.".into(),
        Why::Gone => "That version is not there any more.".into(),
        Why::NotWhole => "That version has no program with a check sum, so it was not fetched.".into(),
        Why::CutOff => "The new version did not come in whole. Nothing changed. Try it again later.".into(),
        Why::WrongSum => "What came in is not what it should be, so it was thrown away. Nothing changed.".into(),
        Why::DoesNotRun => "The new version does not run on this PC. Nothing changed.".into(),
        Why::Locked => "The program cannot write in its own folder, so it cannot update itself. Fetch the new version yourself.".into(),
        Why::NoSecondName => "The disk or the network folder that the program is on cannot keep the old version during an update. That is so with some USB sticks. Fetch the new version yourself.".into(),
        Why::OtherCopy => "Another copy of the program is getting the new version now, or is still an older version. Close that copy, and click Update again.".into(),
        Why::CameBack(v) => format!("Version {v} did not start on this PC, so the old one is back."),
    }
}

/// A new page is no help for these.
fn page_helps(why: Why) -> bool {
    !matches!(why, Why::Busy | Why::NoAnswer | Why::OtherCopy)
}

impl Window {
    /// One line, when there is something to say. Not during a contact, unless the user just asked for it.
    pub fn update_line(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        // Both PCs need the same version, so not halfway.
        if self.steer.is_some() {
            return;
        }
        let state: State = self.own.updates.state.lock().unwrap().clone();
        let own = Version::own();
        let v = config.updates.newer();
        let to = v.unwrap_or(own);
        let text = match &state.stage {
            Stage::Asking => format!("Getting version {to}..."),
            Stage::Getting(percent) => format!("Getting version {to}: {percent}%"),
            Stage::Checking => format!("Checking version {to}..."),
            Stage::Restarting => format!("Starting version {to}..."),
            Stage::Refused(why) => reason(*why),
            Stage::Idle if !is_free(s) => return,
            Stage::Idle if state.updated => format!("Armchair Copy is now version {own}."),
            Stage::Idle if v.is_none() || state.later => return,
            Stage::Idle => format!("Version {to} is out."),
        };
        notice(ui, |ui| {
            // From right to left, so the last button comes first.
            ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                match state.stage {
                    Stage::Refused(why) => {
                        if ui.button(tr("Close")).clicked() {
                            self.own.updates.set_stage(Stage::Idle);
                        }
                        if page_helps(why) && ui.button(tr("Download page")).clicked() {
                            self.open(page(v));
                        }
                    }
                    Stage::Idle if state.updated => {
                        if ui.button(tr("Close")).clicked() {
                            self.own.updates.state.lock().unwrap().updated = false;
                        }
                        if ui.button(tr("See what is new")).clicked() {
                            self.open(page(Some(own)));
                        }
                    }
                    Stage::Idle => {
                        if ui.button(tr("Later")).clicked() {
                            self.own.updates.state.lock().unwrap().later = true;
                        }
                        if ui.button(tr("Update")).on_hover_text(tr("Fetches it, checks it, and starts it. That takes a moment. Your settings and your log stay.")).clicked() {
                            self.own.updates.install();
                        }
                        if ui.button(tr("See what is new")).on_hover_text(tr("Opens the page of this version in your browser")).clicked() {
                            self.open(page(v));
                        }
                    }
                    _ => {}
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(tr(text)).wrap()));
            }));
        });
        ui.add_space(4.0);
    }

    fn open(&mut self, address: String) {
        self.work(move |e, _| e.open_page(address));
    }

    /// Says that the window is there. The first screens may still wait for the graphics card.
    pub fn follow_update(&mut self, ui: &Ui) {
        if self.turns < 5 {
            self.turns += 1;
            ui.ctx().request_repaint();
        } else if self.turns == 5 {
            self.turns += 1;
            self.own.updates.is_up();
            if !self.engine.is_test() {
                armchaircopy::update::tell_windows();
            }
        }
    }
}

pub fn versions(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let was = c.updates.on;
    tick(ui, &mut c.updates.on, "Look once a day whether there is a newer version");
    if was && !c.updates.on {
        c.updates.newest = None;
    }
    muted(ui, "It then asks GitHub, where this program is published, and nothing else. GitHub sees the internet address of your connection and the version of this program, and not your call sign. Nothing is fetched until you click Update.");
    let looked = w.own.updates.state.lock().unwrap().looked;
    ui.horizontal(|ui| {
        if ui.add_enabled(looked != Some(Looked::Busy), Button::new(tr("Look now"))).clicked() {
            w.own.updates.look();
        }
        let text = match looked {
            Some(Looked::Busy) => "Looking...".to_string(),
            Some(Looked::Newest) => "This is the newest version.".into(),
            Some(Looked::NoAnswer) => "GitHub does not answer now.".into(),
            None => c.updates.newer().map_or(String::new(), |v| format!("Version {v} is out.")),
        };
        ui.label(tr(text));
    });
    if ui.button(tr("See what is new")).on_hover_text(tr("Opens the page of this version in your browser")).clicked() {
        w.open(page(Some(c.updates.newer().unwrap_or(Version::own()))));
    }
}
