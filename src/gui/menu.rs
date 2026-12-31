//! Everything that is needed now and then: the menu at the top right, and the keys of WSJT-X.

use eframe::egui::{self, Key, Modifiers, Ui};
use egui_phosphor::regular as icon;

use armchaircopy::config::Config;
use armchaircopy::contact::{Step, Turn};
use armchaircopy::mode::Mode;
use armchaircopy::places::{self, band_of};
use armchaircopy::remote::act::Act;
use armchaircopy::station::Station;
use armchaircopy::time::Ms;

use super::files::Pick;
use super::settings::Page;
use super::theme::*;
use super::words::{rich, tr};
use super::{Do, Extra, View, Window, files};

/// The keys, and what they do. The settings show this list.
pub const KEYS: [(&str, &str); 35] = [
    ("Up, Down", "Choose a station"),
    ("Enter", "Answer the chosen station"),
    ("C", "Call CQ"),
    ("S, Alt+N", "Sending on or off"),
    ("Esc", "Stop at once"),
    ("Alt+H", "Stop at once, and sending off"),
    ("M", "All messages, or only who is calling"),
    ("Alt+M", "Start listening"),
    ("Alt+S", "Stop listening"),
    ("Alt+1 to Alt+6", "Send that message now, if there is time left"),
    ("Ctrl+1 to Ctrl+6", "Send that message next"),
    ("Alt+R", "Next message: RR73"),
    ("Ctrl+R", "Next message: RRR"),
    ("Ctrl+F", "Send a text of your own"),
    ("Ctrl+L", "Call a station of your choice"),
    ("Alt+T", "Tone for tuning, on or off"),
    ("Alt+Q", "Put the contact in the log"),
    ("Alt+C", "Who gets the answer after your CQ: next choice"),
    ("Ctrl+E", "Call CQ in even periods"),
    ("Shift+E", "Call CQ in odd periods"),
    ("Alt+D", "Decode the last period again"),
    ("Alt+E", "Empty the list of messages"),
    ("F2", "Settings"),
    ("F1, F3, F5", "This list"),
    ("F4", "Forget the station of now"),
    ("Ctrl+O", "Open a recording"),
    ("F6", "Next recording in the folder"),
    ("Shift+F6", "All other recordings in the folder"),
    ("F11, F12", "Listen 1 Hz lower or higher"),
    ("Ctrl+F11, F12", "Listen and send 1 Hz lower or higher"),
    ("Shift+F11, F12", "Send 60 Hz lower or higher (90 Hz in FT4, 10 Hz in WSPR)"),
    ("Ctrl+Shift+F11, F12", "Dial 2 kHz lower or higher"),
    ("Page Up, Page Down", "Next band up or down"),
    ("Alt+G", "Start the contact again from its first message"),
    ("Alt+O", "Who is at the radio"),
];

/// What the examples are.
pub const EXAMPLE: &str = "A recording of a busy band, from the makers of these modes. The first time it is fetched from the internet.";

/// A line in the menu, with its key.
fn item(ui: &mut Ui, text: &str, key: &str, on: bool) -> bool {
    let clicked = ui.add_enabled(on, egui::Button::new(tr(text)).shortcut_text(key)).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

impl Window {
    pub fn next_recording(&mut self, all: bool) {
        let mut next = self.engine.after_the_last();
        if !all {
            next.truncate(1);
        }
        if next.is_empty() {
            self.work(|e, now| e.lock().say(now, "There is no next recording in that folder."));
        } else {
            self.todo.push(Do::Play(next));
        }
    }

    pub fn open_recording(&mut self) {
        self.picking = Some((Pick::Recording, files::pick(Pick::Recording, &self.engine.recordings())));
    }

    pub fn pick_file(&mut self, what: Pick) {
        self.picking = Some((what, files::pick(what, &self.engine.folder())));
    }

    pub fn pick_log(&mut self) {
        let folder = files::old_log_folder().unwrap_or_else(|| self.engine.folder());
        self.picking = Some((Pick::Log, files::pick(Pick::Log, &folder)));
    }

    /// What was picked is there.
    pub fn picked(&mut self, what: Pick, path: std::path::PathBuf) {
        match what {
            Pick::Recording => self.todo.push(Do::Play(vec![path])),
            Pick::SavePlaces => self.work(move |e, now| {
                let said = match files::save_as(&path, ".qrg.json", &places::to_text(&e.config().places, now)) {
                    Ok(p) => format!("The frequencies are in {}.", p.display()),
                    Err(e) => format!("Not saved: {e:#}."),
                };
                e.lock().say(now, said);
            }),
            Pick::SaveContest => self.work(move |e, now| {
                let mut s = e.lock();
                let said = match files::save_as(&path, ".log", &super::special::contest_file(&s)) {
                    Ok(p) => format!("The contest file is {}. Look at it before you send it to the makers.", p.display()),
                    Err(e) => format!("Not saved: {e:#}."),
                };
                s.say(now, said);
            }),
            Pick::Places | Pick::MorePlaces => self.work(move |e, now| {
                let text = std::fs::read(&path).map_err(anyhow::Error::from);
                let said = match text.and_then(|b| places::from_text(&String::from_utf8_lossy(&b))) {
                    Ok((all, skipped)) => {
                        let mut n = all.len();
                        e.change(|c| if what == Pick::Places { c.places = all } else { n = places::merge(&mut c.places, all) });
                        let what = if what == Pick::Places { format!("The list now has the {n} frequencies of that file.") } else { format!("{n} frequencies were added.") };
                        if skipped > 0 { format!("{what} {skipped} for other modes were left out.") } else { what }
                    }
                    Err(e) => format!("Not taken over: {e:#}."),
                };
                e.lock().say(now, said);
            }),
            Pick::Log => self.work(move |e, now| {
                let text = std::fs::read(&path);
                let mut s = e.lock();
                let said = match text.map_err(anyhow::Error::from).and_then(|b| s.log.take_over(&String::from_utf8_lossy(&b))) {
                    Ok(0) => "There is nothing in that file that is not in your log already.".into(),
                    Ok(n) => format!("{n} contacts were taken over in your log."),
                    Err(e) => format!("Not taken over: {e:#}."),
                };
                s.compare_again();
                s.say(now, said);
            }),
        }
    }

    pub fn usual_keys(&mut self, ui: &Ui, s: &Station) {
        let ctrl_shift = Modifiers { ctrl: true, command: true, shift: true, ..Modifiers::NONE };
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let key = |m: Modifiers, k: Key| ui.input(|i| i.key_pressed(k) && i.modifiers.matches_exact(m));
        let (alt, shift, none) = (Modifiers::ALT, Modifiers::SHIFT, Modifiers::NONE);
        if key(alt, Key::N) {
            self.sending_key(s);
        }
        if key(alt, Key::H) {
            self.want(Act::Stop);
            self.want(Act::Sending(false));
        }
        // The sound is that of the station, while this PC steers one.
        if key(alt, Key::M) && self.steer.is_none() {
            self.work(|e, _| e.listen(true));
        }
        if key(alt, Key::S) && self.steer.is_none() {
            self.work(|e, _| e.listen(false));
        }
        if key(alt, Key::T) {
            self.tune(s);
        }
        if key(alt, Key::D) || key(shift, Key::D) && ui.ctx().memory(|m| m.focused().is_none()) {
            self.want(Act::DecodeAgain);
        }
        if key(alt, Key::E) {
            self.want(Act::Erase);
        }
        if key(alt, Key::Q) {
            self.want(Act::LogNow);
        }
        if key(alt, Key::C) {
            self.change(|c| c.rules.respond = c.rules.respond.next());
        }
        if key(alt, Key::G) {
            self.want(Act::Choose { step: Step::Answer, at_once: false });
        }
        if key(alt, Key::O) {
            self.open_settings(Page::Station);
        }
        if key(alt, Key::R) || key(ctrl, Key::R) {
            let rrr = key(ctrl, Key::R);
            self.change(move |c| c.rules.rrr = rrr);
            self.want(Act::Choose { step: Step::RogerBye, at_once: false });
        }
        if key(ctrl, Key::E) {
            self.change(|c| c.rules.turn = Turn::Even);
        }
        if key(shift, Key::E) && ui.ctx().memory(|m| m.focused().is_none()) {
            self.change(|c| c.rules.turn = Turn::Odd);
        }
        if key(ctrl, Key::F) {
            (self.view, self.extra) = (View::Main, Some(Extra::Text));
        }
        if key(ctrl, Key::L) {
            (self.view, self.extra) = (View::Main, Some(Extra::Call));
        }
        if key(ctrl, Key::O) && self.steer.is_none() {
            self.open_recording();
        }
        let steps = [Step::Answer, Step::Report, Step::RReport, Step::RogerBye, Step::Bye, Step::Cq];
        for (i, n) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
            let step = steps[i];
            if key(alt, n) || key(ctrl, n) || s.set.keys_send && key(none, [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6][i]) {
                let at_once = key(alt, n);
                self.want(Act::Choose { step, at_once });
            }
        }
        if !s.set.keys_send {
            if key(none, Key::F2) {
                self.open_settings(self.page);
            }
            if key(none, Key::F1) || key(none, Key::F3) || key(none, Key::F5) {
                self.open_settings(Page::Program);
            }
            if key(none, Key::F4) {
                self.selected = None;
                self.want(Act::Stop);
            }
            if key(none, Key::F6) {
                self.next_recording(false);
            }
        }
        if key(shift, Key::F6) {
            self.next_recording(true);
        }
        for (k, way) in [(Key::F11, -1.0f32), (Key::F12, 1.0)] {
            if key(none, k) || key(ctrl, k) {
                let both = key(ctrl, k);
                self.change(move |c| {
                    c.listen_hz = c.in_range(c.listen_hz + way);
                    if both {
                        c.send_hz = c.in_range(c.send_hz + way);
                    }
                });
            }
            if key(shift, k) {
                self.change(move |c| {
                    let step = match c.mode {
                        Mode::Ft4 => 90.0,
                        Mode::Wspr => 10.0,
                        _ => 60.0,
                    };
                    c.send_hz = c.in_range(c.send_hz + way * step);
                });
            }
            if key(ctrl_shift, k) {
                self.want(Act::Frequency(s.set.dial.saturating_add_signed(way as i64 * 2000)));
            }
        }
        for (k, up) in [(Key::PageUp, true), (Key::PageDown, false)] {
            if key(none, k) && self.view == View::Main {
                let all = places::of(&s.set.places, s.set.mode, s.set.region, self.now());
                let other = |p: &&&armchaircopy::places::Place| band_of(p.hz) != Some(&s.set.band) && (p.hz > s.set.dial) == up;
                let next = if up { all.iter().find(other) } else { all.iter().rev().find(other) };
                if let Some(hz) = next.map(|p| p.hz) {
                    self.want(Act::Frequency(hz));
                }
            }
        }
    }

    pub fn tune(&mut self, s: &Station) {
        let on = !s.on_air.as_ref().is_some_and(|a| a.tuning);
        self.want(Act::Tune(on));
    }

    /// A line in the menu that asks once more before it does something that cannot be undone.
    pub fn twice(&mut self, ui: &mut Ui, name: &'static str, again: String, f: impl FnOnce(&std::sync::Arc<armchaircopy::engine::Engine>, Ms) + 'static) {
        let sure = self.sure == Some(name);
        let text = if sure { rich(again).color(pal(ui.ctx()).warn_text) } else { rich(name) };
        if ui.button(text).clicked() {
            if sure {
                self.sure = None;
                self.work(f);
                ui.close();
            } else {
                self.sure = Some(name);
            }
        }
    }

    pub fn menu(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        let r = ui.menu_button(icon::LIST, |ui| {
            // It stays open after a click, so that a second one can say yes.
            ui.set_min_width(230.0);
            // While this PC steers another one, the sound and the files are at that PC.
            let own = self.steer.is_none();
            if own && item(ui, "Open a recording...", "Ctrl+O", true) {
                self.open_recording();
            }
            let more = !self.engine.after_the_last().is_empty();
            if own {
            ui.menu_button(tr("Listen to an example"), |ui| {
                for m in Mode::ALL {
                    if ui.button(tr(m.family())).on_hover_text(tr(EXAMPLE)).clicked() {
                        self.work(move |e, _| e.play_sample(m));
                        ui.close();
                    }
                }
            });
            }
            if own && item(ui, "Next recording", "F6", more) {
                self.next_recording(false);
            }
            if own && item(ui, "All other recordings in that folder", "Shift+F6", more) {
                self.next_recording(true);
            }
            if item(ui, "Decode the last period again", "Alt+D", !self.is_lost()) {
                self.want(Act::DecodeAgain);
            }
            if item(ui, "Empty the list of messages", "Alt+E", !self.is_lost()) {
                self.want(Act::Erase);
            }
            ui.separator();
            ui.add_enabled_ui(!self.is_lost(), |ui| self.special_menu(ui, config));
            if item(ui, "Put this contact in the log", "Alt+Q", s.sequence.with().is_some() && !self.is_lost()) {
                self.want(Act::LogNow);
            }
            if own {
                self.files_menu(ui, config);
            }
            ui.separator();
            if item(ui, "Guide", "", true) {
                self.view = View::Guide;
            }
            if item(ui, "Keys", "F1", true) {
                self.open_settings(Page::Program);
            }
        });
        if r.inner.is_none() {
            self.sure = None;
        }
    }

    /// What there is to do with the log and the other files of this PC.
    fn files_menu(&mut self, ui: &mut Ui, config: &Config) {
            if item(ui, "Take over another log...", "", true) {
                self.pick_log();
            }
            if item(ui, "Read the log file again", "", true) {
                self.work(|e, now| {
                    let mut s = e.lock();
                    let text = match s.log.again() {
                        Ok(()) => format!("{} contacts in the log.", s.log.entries.len()),
                        Err(e) => format!("{e:#}."),
                    };
                    s.compare_again();
                    s.say(now, text);
                });
            }
            if item(ui, "Open the folder with the log", "", true) {
                files::show(&self.engine.folder());
            }
            if item(ui, "Open the folder with the recordings", "", self.engine.recordings().is_dir()) {
                files::show(&self.engine.recordings());
            }
            ui.menu_button(tr("Clean up"), |ui| {
                self.twice(ui, "Forget what was heard before", "Click again: then weak signals take longer".into(), |e, _| e.forget());
                self.twice(ui, "Begin a new log", "Click again: the old log stays in the folder".into(), |e, now| {
                    let mut s = e.lock();
                    let text = match s.log.put_aside(now) {
                        Ok(p) => format!("A new log began. The old one is {}.", p.display()),
                        Err(e) => format!("{e:#}."),
                    };
                    s.compare_again();
                    s.say(now, text);
                });
                self.twice(ui, "Delete all recordings", "Click again to delete them for good".into(), |e, now| {
                    let n = files::delete_recordings(&e.recordings());
                    e.lock().say(now, format!("{n} recordings are gone."));
                });
                if let Some(p) = self.engine.texts_path(self.now()).filter(|p| p.is_file()) {
                    self.twice(ui, "Delete the text file with all messages", "Click again to delete it for good".into(), move |e, now| {
                        let gone = std::fs::remove_file(&p).is_ok();
                        e.lock().say(now, if gone { "The text file is gone." } else { "The text file could not be deleted." });
                    });
                }
            });
            if !config.others.is_empty() {
                ui.separator();
                ui.menu_button(tr(format!("Settings in use: {}", config.name)), |ui| {
                    for o in &config.others {
                        if ui.button(tr(format!("Change to {}", o.name))).clicked() {
                            let name = o.name.clone();
                            self.change(move |c| _ = c.switch_to(&name));
                            self.draft.loaded = false;
                            ui.close();
                        }
                    }
                });
            }
    }
}
