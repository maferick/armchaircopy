//! The settings screen: pages on the left, and a search that looks through all of them.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Align, Button, DragValue, Id, Label, Layout, RichText, ScrollArea, Sense, Slider, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;

use armchaircopy::clock::Verdict;
use armchaircopy::config::{Band, Colors, Config, Curve, Keep, LONGEST_TEXT, Language, List, MOST_MACROS, MOST_PLACES, Look, SendTo, SourceKind, Texts};
use armchaircopy::contact::{Respond, Turn, is_wanted};
use armchaircopy::network::{is_group, networks};
use armchaircopy::decoder::{Depth, tones_of};
use armchaircopy::engine::{Fetch, Getting, is_copy_name};
use armchaircopy::log::PROPAGATION;
use armchaircopy::message::{is_call, is_locator, is_whole_call};
use armchaircopy::mode::Mode;
use armchaircopy::places::{self, Place, Region, bands, read_frequency};
use armchaircopy::radio::fetched::{self, Hamlib};
use armchaircopy::radio::hamlib::{self, Model};
use armchaircopy::radio::{BEFORE_MS, Handshake, KeyBy, PRETEND, PROGRAMS, RadioMode, SoundFrom, Split};
use armchaircopy::pages::Site;
use armchaircopy::sound::bell::{Around, Silent};
use armchaircopy::sound::device::{Side, names};
use armchaircopy::sound::play;
use armchaircopy::sound::shackpatch::{LineId, View as StationView};
use armchaircopy::station::Station;
use armchaircopy::time::{Ms, moment, read_moment};
use armchaircopy::worked::{self, Kind};

use super::files::Pick;
use super::menu::{EXAMPLE, KEYS};
use super::theme::*;
use super::update::versions;
use armchaircopy::update::release::TRIAL;
use super::words::{rich, tr};
use super::remote::{Whose, whose};
use super::{Do, View, Window, field_line, files, lamps, remote, slow, small, special};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Station,
    Sound,
    Sending,
    Contacts,
    Special,
    Radio,
    Remote,
    Frequencies,
    Log,
    Colours,
    Programs,
    Look,
    Program,
}

impl Page {
    pub const ALL: [(Page, &str, &str); 13] = [
        (Page::Station, icon::USER, "Your station"),
        (Page::Sound, icon::EAR, "Listening"),
        (Page::Sending, icon::BROADCAST, "Sending"),
        (Page::Contacts, icon::CHATS, "Contacts"),
        (Page::Special, icon::TROPHY, "Contest, expedition"),
        (Page::Radio, icon::RADIO, "Radio"),
        (Page::Remote, icon::LAPTOP, "Remote control"),
        (Page::Frequencies, icon::WAVE_SINE, "Frequencies"),
        (Page::Log, icon::NOTEBOOK, "Log"),
        (Page::Colours, icon::PALETTE, "What is new"),
        (Page::Programs, icon::SHARE_NETWORK, "Other programs"),
        (Page::Look, icon::EYE, "Look"),
        (Page::Program, icon::GEAR, "This program"),
    ];
}

type Show = fn(&mut Window, &mut Ui, &Station, &mut Config);

/// A piece of the settings, with the words that somebody may look for besides what is on the screen.
/// The words of WSJT-X are among them.
pub struct Group {
    page: Page,
    pub title: &'static str,
    words: &'static str,
    show: Show,
}

const fn g(page: Page, title: &'static str, words: &'static str, show: Show) -> Group {
    Group { page, title, words, show }
}

pub const GROUPS: [Group; 59] = [
    g(Page::Station, "Your station", "my call sign grid locator iaru region", Window::your_station),
    g(Page::Station, "Somebody else at the radio", "operator op call guest", operator),
    g(Page::Station, "Several sets of settings", "configurations switch clone copy rename delete reset portable contest", sets),
    g(Page::Sound, "Sound of the radio", "audio input soundcard device left right shackpatch microphone line", Window::sound),
    g(Page::Sound, "A sound when somebody calls you", "alert alarm bell beep ring notify notification audible warning speaker loudspeaker headphones audio output device", bell),
    g(Page::Sound, "Start", "monitor off at startup", start),
    g(Page::Sound, "How hard to look for messages", "decode depth fast normal deep decoder", depth),
    g(Page::Sound, "Deep decode (experimental)", "second later pass weak late messages clock phase repeats experiment", deeper),
    g(Page::Sound, "Slow modes", "jt65 jt9 jt4 f tol f low f high single decode averaging clear avg erase wspr hashtable auto clear deep search narrow", slow::looking),
    g(Page::Sound, "Keep recordings", "save all decoded wav directory folder", recordings),
    g(Page::Sound, "Listen to a recording", "open wav play file example download samples", Window::recording),
    g(Page::Sending, remote::SENDING, "audio output soundcard device pretend practice shackpatch power pwr level loudness", Window::sending),
    g(Page::Sending, "Your place in the waterfall", "tx frequency hold tx freq offset hz", place),
    g(Page::Sending, "Safety", "watchdog timer disable tx after 73 stop after this contact one last double-click call sets tx enable", safety),
    g(Page::Sending, "Your call sign in Morse", "cw id after 73 interval", morse),
    g(Page::Sending, "WSPR", "beacon tx pct percent next power dbm prefer type 1 messages band hopping schedule bands", slow::wspr),
    g(Page::Contacts, "How a contact goes", "auto seq sequence call 1st cq again repeat goes on keep calling until stop max dist none rr73 rrr tx1 even odd tries directed cq dx na pota warn question", contacts),
    g(Page::Contacts, "Whom you call", "cq dx test directed", cq_for),
    g(Page::Contacts, "Your own texts", "macros free text tx5", macros),
    g(Page::Contacts, "F1 to F6", "alternate f1-f6 bindings keys function", function_keys),
    g(Page::Special, "What you do", "special operating activity hound fox superfox na vhf eu vhf arrl field day rtty roundup ww digi arrl digi contest expedition pileup", special::activity),
    g(Page::Special, "In a contest", "field day exchange fd exch rtty roundup exchange ru exch tx serial number reset cabrillo log contest", special::in_a_contest),
    g(Page::Special, "The form for the makers of the contest", "export cabrillo log location category operator transmitter power assisted band claimed score operators club name address", special::paper),
    g(Page::Special, "When you call an expedition", "hound rx all freqs show otp messages url verify superfox", special::calling),
    g(Page::Special, "When you are the expedition", "fox nslots nlist more cqs allow dupes free text msg", special::being),
    g(Page::Special, "Show that you are the real one", "otp seed interval verify code superfox key", special::proving),
    g(Page::Radio, "Your radio", "rig cat control hamlib com port serial baud speed test cat flrig rigctld", Window::radio),
    g(Page::Radio, "The cable", "data bits stop bits handshake force control lines dtr rts high low", cable),
    g(Page::Radio, "What makes the radio transmit", "ptt method vox cat dtr rts test ptt transmit audio source rear front", Window::keying),
    g(Page::Radio, "Mode and tones", "usb data pkt mode split operation rig fake it", mode_and_split),
    g(Page::Radio, "Small things", "poll interval monitor returns to last used frequency tx delay sequencer amplifier extra radio checks experimental verify", radio_small),
    g(Page::Remote, remote::THERE, "remote control laptop vpn network join code steer lan internet away far", remote::there),
    g(Page::Remote, remote::HERE, "remote control laptop vpn network add code address ip lan internet allow remove silent station", remote::here),
    g(Page::Frequencies, "Where the modes are", "working frequencies table band khz mhz reset start end date load merge save as file expedition", Window::places),
    g(Page::Frequencies, "Your bands", "station information antenna offset transverter description", Window::your_bands),
    g(Page::Frequencies, "When the dial of the radio is off", "frequency calibration slope intercept ppm freqcal measure solve wwv", calibration),
    g(Page::Log, "When a contact is complete", "prompt me to log qso automatically power comments", logging),
    g(Page::Log, "Your old log", "import adif wsjtx_log.adi rescan log4om", old_log),
    g(Page::Log, "Always in the log", "tx power comments propagation mode retain op call", always),
    g(Page::Log, "For older logging programs", "convert mode to rtty db reports to comments", older),
    g(Page::Log, "All messages in a text file", "all.txt split yearly monthly disable writing", texts),
    g(Page::Colours, "Colours", "highlighting dxcc continent zone grid call cq lotw show new worked before log b4 grey", colours),
    g(Page::Colours, "What counts as new", "highlight by mode only grid fields extra dxcc wae", counting),
    g(Page::Colours, "Countries and Logbook of the World", "cty.dat country file lotw user csv download days since upload", Window::lists),
    g(Page::Programs, "Tell other programs what happens", "udp server port multicast ttl gridtracker jtalert log4om accept requests network outgoing interfaces", telling),
    g(Page::Programs, "Send each contact to a logging program", "secondary udp server n1mm adif broadcast", second),
    g(Page::Programs, "PSK Reporter", "spotting internet reporting service tcp ip", spots),
    g(Page::Programs, "The page of a station", "qrz hamqth qrzcq lookup look up callbook website browser internet link account", station_page),
    g(Page::Programs, "WSPRnet", "upload spots internet reporting wspr", slow::wsprnet),
    g(Page::Look, "Colours and size", "font theme dark light", look),
    g(Page::Look, "Language", "taal nederlands dutch english translation", language),
    g(Page::Look, "The main screen", "list opens with start startup first default begin calling now all messages near you band activity rx frequency active stations waterfall while sending transmitting freeze stands still full duplex deep decode tick", main_screen),
    g(Page::Look, "Lists", "decoded text font miles distance blank line period tail newest country principal prefix highlight dx call grid in message", lists_look),
    g(Page::Look, "Waterfall", "palette gain zero flatten start hz bins speed spectrum cumulative current n avg timestamp", waterfall),
    g(Page::Program, "A second radio", "rig name second copy instance two radios", copies),
    g(Page::Program, "Clock", "time server ntp sync dt", Window::clock),
    g(Page::Program, "Newer versions", "update upgrade release new version download github check automatic privacy", versions),
    g(Page::Program, "Keys", "keyboard shortcuts mouse commands", keys),
    g(Page::Program, "About", "version licence help user guide manual", about),
];

/// Text being typed, and what was looked up when the screen opened.
#[derive(Default)]
pub struct Draft {
    pub loaded: bool,
    pub code: String,
    pub recording: String,
    pub devices: Vec<String>,
    pub outputs: Vec<String>,
    /// The playback device that Windows uses, and those of the radios of the other copies of the program.
    usual_output: Option<String>,
    radios: Vec<String>,
    /// The networks of this PC, with the address there.
    pub networks: Vec<(String, String)>,
    /// The place in the list whose dates are being typed, and those.
    dates: Option<(usize, String, String)>,
    new_copy: String,
    copies: Vec<String>,
    pub ports: Vec<String>,
    /// Whether Hamlib is there, and the radios that it knows. None: that is being looked up.
    pub hamlib: Option<Hamlib>,
    pub models: Vec<Model>,
    looking: Option<Receiver<(Hamlib, Vec<Model>)>>,
    /// The Hamlib that was put there last, when it was looked up.
    hamlibs: u64,
    search: String,
    /// What somebody looks for in the settings.
    pub find: String,
    /// The station to measure the dial with, in kHz.
    steady: String,
    new_place: String,
    new_macro: String,
    /// Steering another PC: which one was chosen, the address that was typed, whether that one counts, and the code.
    pub station: Option<String>,
    pub address: String,
    pub by_address: Option<bool>,
    pub remote_code: String,
    /// Where a remote can find this PC, and whether that is through a VPN.
    pub addresses: Vec<(std::net::Ipv4Addr, bool)>,
    /// For pictures: how it goes with remote control.
    pub remote: Option<remote::Pretend>,
    /// For pictures: what ShackPatch would say.
    pub pretend: Option<StationView>,
}

pub fn muted(ui: &mut Ui, text: impl AsRef<str>) {
    let c = pal(ui.ctx());
    small(ui, text, c.muted);
}

/// A field that changes the setting when somebody is done typing, and only if it is right.
/// Returns whether what is in it now is right.
pub fn typed(ui: &mut Ui, name: &str, value: &mut String, width: f32, hint: &str, right: impl Fn(&str) -> bool) -> bool {
    let id = Id::unique(("typed", name));
    let kept = ui.data(|d| d.get_temp::<String>(id));
    let mut text = kept.clone().unwrap_or_else(|| value.clone());
    let r = ui.add(TextEdit::singleline(&mut text).id(id.with("box")).desired_width(width).char_limit(LONGEST_TEXT).hint_text(tr(hint)));
    let good = right(text.trim());
    if r.lost_focus() {
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if good && !escape {
            *value = text.trim().to_string();
        }
        if good || escape {
            ui.data_mut(|d| d.remove::<String>(id));
            return good;
        }
    }
    if r.has_focus() || kept.is_some() && !good {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    good
}

fn anything(_: &str) -> bool {
    true
}

pub fn named<R>(ui: &mut Ui, name: &str, show: impl FnOnce(&mut Ui) -> R) -> R {
    field_line(ui, |ui| {
        let start = ui.cursor().left();
        ui.label(tr(name));
        ui.add_space((start + 150.0 - ui.cursor().left()).max(0.0));
        show(ui)
    })
}

/// A few choices next to each other.
pub fn choose<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str)]) {
    ticks(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (v, text) in all {
                ui.radio_value(now, *v, tr(*text));
            }
        })
    });
}

fn below<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str)]) {
    ticks(ui, |ui| {
        for (v, text) in all {
            ui.radio_value(now, *v, tr(*text));
        }
    });
}

pub fn tick(ui: &mut Ui, now: &mut bool, text: &str) {
    ticks(ui, |ui| ui.checkbox(now, tr(text)));
}

fn percent(ui: &mut Ui, level: &mut f32) -> bool {
    let mut p = *level * 100.0;
    ui.add(Slider::new(&mut p, 0.0..=100.0).step_by(1.0).max_decimals(0).suffix(tr(" %")));
    let changed = (p / 100.0 - *level).abs() > 0.001;
    if changed {
        *level = p / 100.0;
    }
    changed
}

fn propagation(ui: &mut Ui, now: &mut String) {
    let shown = PROPAGATION.iter().find(|(k, _)| k == now).map_or("Not known", |(_, n)| n);
    egui::ComboBox::from_id_salt("always propagation").selected_text(tr(shown)).width(170.0).show_ui(ui, |ui| {
        ui.selectable_value(now, String::new(), tr("Not known"));
        for (k, name) in PROPAGATION {
            ui.selectable_value(now, k.into(), tr(name));
        }
    });
}

impl Window {
    /// Looks up what there is to choose from, once for each time that the screen opens.
    pub fn load(&mut self) {
        if !self.draft.loaded {
            let pretend = self.draft.pretend.take();
            let mut d = Draft { loaded: true, find: std::mem::take(&mut self.draft.find), remote: self.draft.remote.take(), ..Draft::default() };
            d.addresses = d.remote.as_ref().map_or_else(|| if pretend.is_some() { vec![] } else { remote::look_up() }, |r| r.addresses.clone());
            if pretend.is_some() {
                d.pretend = pretend;
                d.networks = vec![("Ethernet".into(), "10.0.0.5".into()), ("Wi-Fi".into(), "10.0.1.5".into())];
                d.outputs = vec!["Speakers (Realtek Audio)".into(), "USB Audio CODEC".into()];
                d.usual_output = d.outputs.first().cloned();
                (d.hamlib, d.models) = (std::mem::take(&mut self.draft.hamlib), std::mem::take(&mut self.draft.models));
            } else {
                (d.devices, d.outputs, d.ports) = (names(), play::names(), hamlib::ports());
                (d.usual_output, d.radios) = (play::usual(), self.own.radios());
                d.networks = networks().into_iter().filter(|(_, ip)| !ip.is_loopback()).map(|(n, ip)| (n, ip.to_string())).collect();
                d.hamlibs = self.own.hamlibs.load(Relaxed);
                let (to, from) = channel();
                let engine = self.own.clone();
                // Reading all of Hamlib and asking for its radios takes a moment.
                std::thread::spawn(move || {
                    let found = engine.hamlib();
                    let models = if let Hamlib::Whole(rigctld) = &found { hamlib::models(rigctld).unwrap_or_default() } else { vec![] };
                    // Whole, and yet it does not start.
                    let found = if models.len() <= PROGRAMS.len() && found != Hamlib::Missing { Hamlib::Damaged } else { found };
                    to.send((found, models))
                });
                d.looking = Some(from);
            }
            d.copies = self.own.other_copies();
            self.draft = d;
        }
    }

    /// Lets a piece of the screen change a copy, and takes over what changed.
    pub fn edit(&mut self, ui: &mut Ui, s: &Station, config: &Config, show: Show) {
        let mut new = config.clone();
        show(self, ui, s, &mut new);
        if new != *config {
            let old = config.clone();
            self.change(move |c| c.take_over(&old, &new));
        }
    }

    pub fn settings(&mut self, ui: &mut Ui, s: &Station, config: &Config) {
        self.load();
        ui.horizontal(|ui| {
            self.title(ui, "Settings");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = format!("{}  Search the settings", icon::MAGNIFYING_GLASS);
                ui.add(TextEdit::singleline(&mut self.draft.find).id(Id::unique("find")).hint_text(tr(hint)).desired_width(240.0));
            });
        });
        ui.add_space(4.0);
        let wanted: Vec<String> = self.draft.find.to_lowercase().split_whitespace().map(String::from).collect();
        // Without room for the names, the marks are enough.
        let names = ui.available_width() > 480.0;
        egui::Panel::left("pages").exact_size(if names { 182.0 } else { 52.0 }).resizable(false).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| {
            for (page, icon, name) in Page::ALL {
                let on = self.page == page && wanted.is_empty();
                let text = if names { format!("{icon}  {name}") } else { icon.into() };
                let text = rich(text).font(if on { strong(16.0) } else { body(16.0) });
                let button = egui::Button::new(text).selected(on).frame(on).min_size(vec2(if names { 163.0 } else { 38.0 }, 32.0)).wrap_mode(egui::TextWrapMode::Extend).right_text("");
                let mut r = ui.add(button);
                if !names {
                    r = r.on_hover_text(tr(name));
                }
                if r.clicked() {
                    self.page = page;
                    self.draft.find.clear();
                }
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            // What is too wide for a narrow window can be moved to the side.
            let room = ui.available_width() - 12.0;
            ScrollArea::both().id_salt(self.page as usize).auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(room.min(620.0));
                let (mut found, mut left_out) = (false, false);
                let mut groups: Vec<&Group> = GROUPS.iter().collect();
                if config.remote.allow {
                    // On the station PC its own part comes first, and it steers no other PC until somebody wants that.
                    let at = |t| GROUPS.iter().position(|g| g.title == t).unwrap_or(0);
                    groups.swap(at(remote::HERE), at(remote::THERE));
                    groups.retain(|g| g.title != remote::THERE || config.remote.station.is_some());
                }
                for g in groups {
                    let page = Page::ALL.iter().find(|(p, ..)| *p == g.page).map_or("", |(_, _, n)| n);
                    // The English words can be found in every language.
                    let all = format!("{page} {} {} {} {}", g.title, g.words, tr(page), tr(g.title)).to_lowercase();
                    let fits = if wanted.is_empty() { g.page == self.page } else { wanted.iter().all(|w| all.contains(w)) };
                    if !fits {
                        continue;
                    }
                    let whose = if self.far().is_some() { whose(g.title) } else { Whose::Mine };
                    if whose == Whose::Not {
                        left_out = true;
                        continue;
                    }
                    found = true;
                    let name = if whose == Whose::Theirs && g.title == remote::SENDING { "Loudness" } else { g.title };
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        // Each on its own: together they can look like another text.
                        let text = if wanted.is_empty() { tr(name).to_string() } else { format!("{}: {}", tr(page), tr(name)) };
                        ui.label(RichText::new(text).font(strong(17.0)));
                        if let Some(far) = self.far() {
                            ui.add_space(4.0);
                            remote::tag(ui, whose, far);
                        }
                    });
                    let known = whose == Whose::Mine || !self.is_lost();
                    ui.push_id(g.title, |ui| ui.add_enabled_ui(known, |ui| self.edit(ui, s, config, g.show)));
                }
                if left_out {
                    self.rest_is_there(ui, found);
                } else if !found {
                    ui.add_space(20.0);
                    muted(ui, "Nothing in the settings has that name. The names that WSJT-X uses can be found too.");
                }
                ui.add_space(20.0);
            });
        });
    }

    pub fn your_station(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        let c = pal(ui.ctx());
        let right = |t: &str| is_whole_call(&t.to_uppercase());
        if !named(ui, "Call sign", |ui| typed(ui, "call", &mut config.call, 130.0, "PA0BWL", right)) && !config.call.is_empty() {
            small(ui, "This is not a call sign yet.", c.warn_text);
        }
        config.call.make_ascii_uppercase();
        if config.call.is_empty() {
            muted(ui, "Without it nothing is sent, and nothing is reported.");
        }
        if !named(ui, "Locator", |ui| typed(ui, "locator", &mut config.locator, 130.0, "AA00aa", |t| t.is_empty() || is_locator(t))) {
            small(ui, "A locator is two letters and two digits, and perhaps two more letters.", c.warn_text);
        } else if config.locator.is_empty() {
            muted(ui, "Needed for calling CQ. Four characters are sent.");
        }
        if self.welcome {
            return;
        }
        named(ui, "Part of the world", |ui| {
            let shown = Region::ALL.iter().find(|(r, _)| *r == config.region).map_or("", |(_, n)| n);
            egui::ComboBox::from_id_salt("region").selected_text(tr(shown)).width(170.0).show_ui(ui, |ui| {
                for (r, name) in Region::ALL {
                    ui.selectable_value(&mut config.region, r, tr(name));
                }
            });
        });
        muted(ui, "Decides which frequencies are in the list, because band plans differ.");
    }

    pub fn sound(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        ticks(ui, |ui| {
            ui.radio_value(&mut config.source, SourceKind::ShackPatch, tr("From ShackPatch, over the network"));
            ui.radio_value(&mut config.source, SourceKind::Device, tr("From a recording device on this PC"));
        });
        ui.add_space(4.0);
        match config.source {
            SourceKind::None => muted(ui, "Choose one of these. With ShackPatch no virtual cable is needed."),
            SourceKind::ShackPatch => self.shackpatch(ui, config),
            SourceKind::Device => {
                if self.draft.devices.is_empty() {
                    self.no_device(ui, "Windows finds no recording device on this PC.");
                }
                if !self.draft.devices.is_empty() || !config.device.is_empty() {
                    pick(ui, "device", &mut config.device, "Choose a device", self.draft.devices.iter().map(|d| (d.clone(), d.clone())));
                }
                choose(ui, &mut config.side, &[(Side::Both, "Both sides"), (Side::Left, "Left"), (Side::Right, "Right")]);
            }
        }
    }

    fn no_device(&mut self, ui: &mut Ui, text: &str) {
        let c = pal(ui.ctx());
        small(ui, text, c.warn_text);
        muted(ui, "Plug in the cable of the radio or its interface, and look again. Still nothing? Then see in the sound settings of Windows whether the device is turned off.");
        if ui.button(tr("Look again")).clicked() {
            self.draft.loaded = false;
        }
    }

    fn recording(&mut self, ui: &mut Ui, _: &Station, _: &mut Config) {
        ui.horizontal(|ui| {
            if ui.button(tr("Open...")).clicked() {
                self.open_recording();
            }
            ui.add(TextEdit::singleline(&mut self.draft.recording).id(Id::unique("recording")).hint_text(tr("or type where it is")).desired_width(300.0));
            let path = self.draft.recording.trim().trim_matches('"').to_string();
            if ui.add_enabled(!path.is_empty(), egui::Button::new(tr("Play"))).clicked() {
                self.todo.push(Do::Play(vec![PathBuf::from(path)]));
            }
        });
        field_line(ui, |ui| {
            ui.label(tr("Or an example of"));
            for m in Mode::ALL {
                if ui.button(tr(m.family())).on_hover_text(tr(EXAMPLE)).clicked() {
                    self.work(move |e, _| e.play_sample(m));
                }
            }
        });
        muted(ui, "You can also drop a WAV file on this window. Its name tells the time, as in 261228_140530.wav.");
    }

    fn shackpatch(&mut self, ui: &mut Ui, config: &mut Config) {
        let c = pal(ui.ctx());
        let Some(v) = self.draft.pretend.clone().or_else(|| self.engine.shackpatch().map(|s| s.view())) else {
            muted(ui, "Not running while a recording plays.");
            return;
        };
        if v.is_member {
            let was = config.line.clone().or(v.taking.clone());
            let mut line = was.clone();
            for pc in &v.pcs {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon::DESKTOP).font(body(18.0)).color(c.muted));
                    ui.label(rich(&pc.name).font(strong(16.0)));
                    let (text, color) = if pc.linked { ("linked", c.good_text) } else { ("not there now", c.warn_text) };
                    ui.label(rich(text).font(body(13.0)).color(color));
                });
                for l in &pc.lines {
                    let id = LineId { pc: pc.id.clone(), label: l.label.clone() };
                    ui.horizontal(|ui| {
                        // The colour of the cord, as on ShackPatch's own screen.
                        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(rect.shrink2(vec2(8.0, 0.0)), 3.0, cord_color(l.color));
                        ticks(ui, |ui| ui.radio_value(&mut line, Some(id), rich(&l.name).font(body(16.0))));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(20.0);
                            lamps(ui, l.level_db, 8);
                        });
                    });
                }
                if pc.linked && pc.lines.is_empty() {
                    small(ui, format!("Nothing is sent here yet. In ShackPatch on {}, put a cord from the radio to this program.", pc.name), c.warn_text);
                }
            }
            if line != was {
                config.line = line;
            }
            if ui.button(tr("Leave this station")).on_hover_text(tr("To come back, you need a code from ShackPatch again.")).clicked() {
                self.work(|e, _| {
                    if let Some(s) = e.shackpatch() {
                        s.leave();
                    }
                });
            }
            return;
        }
        ui.add(Label::new(tr("On a PC with ShackPatch, open Settings and click \"Add a PC\". Then type the code that it shows.")).wrap());
        match v.showing_code.first() {
            None => muted(ui, if v.nearby > 0 { "ShackPatch is nearby, but shows no code yet." } else { "Looking for ShackPatch on your network..." }),
            Some((id, name)) => {
                field_line(ui, |ui| {
                    ui.label(tr(format!("Code on {name}")));
                    let code = &mut self.draft.code;
                    let r = ui.add(TextEdit::singleline(code).id(Id::unique("code")).char_limit(7).desired_width(80.0).hint_text(tr("123456")));
                    code.retain(|c| c.is_ascii_digit());
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let clicked = ui.add_enabled(code.len() == 6 && !v.joining, egui::Button::new(tr("Join"))).clicked();
                    if (clicked || enter) && code.len() == 6 {
                        let (code, id) = (std::mem::take(code), id.clone());
                        self.work(move |e, _| {
                            if let Some(s) = e.shackpatch() {
                                s.join(&id, &code);
                            }
                        });
                    }
                });
            }
        }
        if let Some(why) = v.refused {
            small(ui, why, c.warn_text);
        }
        muted(ui, "If Windows asks whether this program may use your network, allow it.");
    }

    fn sending(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        if self.far().is_some() {
            return loudness(ui, config);
        }
        below(
            ui,
            &mut config.send_to,
            &[
                (SendTo::Pretend, "Practice only, nothing goes out"),
                (SendTo::Files, "Practice, and keep a recording of each message"),
                (SendTo::ShackPatch, "Through ShackPatch, to the PC with the transmitter"),
                (SendTo::Device, "To the interface on this PC"),
            ],
        );
        match config.send_to {
            SendTo::Pretend => {}
            SendTo::Files => muted(ui, "The recordings go in the folder \"sent\", next to the program."),
            SendTo::ShackPatch => self.send_through_shackpatch(ui, config),
            SendTo::Device => {
                if self.draft.outputs.is_empty() {
                    self.no_device(ui, "Windows finds no playback device on this PC.");
                }
                if !self.draft.outputs.is_empty() || !config.play_device.is_empty() {
                    pick(ui, "play", &mut config.play_device, "Choose a device", self.draft.outputs.iter().map(|d| (d.clone(), d.clone())));
                }
                choose(ui, &mut config.play_side, &[(Side::Both, "Both sides"), (Side::Left, "Left"), (Side::Right, "Right")]);
                muted(ui, "Choose the interface of the radio, not your speakers. The program never picks one by itself.");
            }
        }
        if matches!(config.send_to, SendTo::ShackPatch | SendTo::Device) {
            loudness(ui, config);
        }
        muted(ui, "Sending is always off when the program starts.");
    }

    fn send_through_shackpatch(&mut self, ui: &mut Ui, config: &mut Config) {
        let c = pal(ui.ctx());
        let v = self.draft.pretend.clone().or_else(|| self.engine.shackpatch().map(|s| s.view())).unwrap_or_default();
        if !v.is_member {
            small(ui, "Join your ShackPatch station first.", c.warn_text);
            self.shackpatch(ui, config);
            return;
        }
        let mut pc = config.send_pc.clone().unwrap_or_default();
        pick(ui, "send pc", &mut pc, "Choose the PC", v.pcs.iter().map(|p| (p.id.clone(), p.name.clone())));
        config.send_pc = Some(pc).filter(|p| !p.is_empty());
        if let Some(pc) = &config.send_pc {
            let name = v.name_of(pc);
            muted(ui, format!("In ShackPatch on {name}, put a cord from \"FT8 to send\" to the transmitter, and arm it there. This program cannot arm it."));
        }
    }

    /// Says whether Hamlib is there and whole, and has a button to get it if not.
    pub fn has_hamlib(&mut self, ui: &mut Ui) -> bool {
        let c = pal(ui.ctx());
        if self.draft.hamlibs != self.engine.hamlibs.load(Relaxed) && self.draft.looking.is_none() {
            self.draft.loaded = false;
            self.load();
        }
        if let Some(Ok((found, all))) = self.draft.looking.as_ref().map(|l| l.try_recv()) {
            (self.draft.hamlib, self.draft.models, self.draft.looking) = (Some(found), all, None);
        }
        match self.draft.hamlib {
            Some(Hamlib::Whole(_)) => return true,
            None => {
                muted(ui, "Looking for Hamlib…");
                return false;
            }
            Some(Hamlib::Missing) => {}
            Some(Hamlib::Damaged) => small(ui, "Hamlib is there, but something in it is missing or changed. Get it again.", c.warn_text),
        }
        muted(ui, "To read and set the frequency of a radio on this PC, the program needs Hamlib. That is a free library for some 300 radios. Without it, you turn the knob yourself.");
        let getting = self.engine.getting();
        ui.horizontal(|ui| {
            let text = if getting == Getting::Busy { "Fetching Hamlib…" } else { "Get Hamlib" };
            if ui.add_enabled(getting != Getting::Busy, Button::new(tr(text))).on_hover_text(tr(fetched::URL)).clicked() {
                self.work(|e, _| e.get_hamlib(fetched::URL.into()));
            }
            small(ui, "3 MB, from its makers on GitHub. The program checks it and puts it next to itself.", c.muted);
        });
        if let Getting::Failed(why) = getting {
            small(ui, format!("Not fetched: {why}."), c.warn_text);
        }
        false
    }

    fn radio(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        let c = pal(ui.ctx());
        if !self.has_hamlib(ui) {
            return;
        }
        let r = &mut config.radio;
        let was = r.model;
        named(ui, "Radio", |ui| {
            let shown = if r.model == 0 { "No radio".to_string() } else { r.name.clone() };
            egui::ComboBox::from_id_salt("radio").selected_text(tr(shown)).width(260.0).height(320.0).show_ui(ui, |ui| {
                ui.add(TextEdit::singleline(&mut self.draft.search).id(Id::unique("search")).hint_text(tr("Type a part of the name")));
                ui.selectable_value(&mut r.model, 0, tr("No radio"));
                let wanted = self.draft.search.to_lowercase();
                let programs = PROGRAMS.iter().map(|(id, name, _)| (*id, name.to_string()));
                let radios = self.draft.models.iter().filter(|m| !PROGRAMS.iter().any(|(id, ..)| *id == m.id)).map(|m| (m.id, m.name.clone()));
                for (id, name) in programs.chain(radios).filter(|(_, n)| n.to_lowercase().contains(&wanted)) {
                    if ui.selectable_value(&mut r.model, id, tr(&name)).clicked() {
                        r.name = name;
                    }
                }
            });
        });
        if r.model != was {
            // A port is not an address.
            r.port = PROGRAMS.iter().find(|(id, ..)| *id == r.model).map_or(String::new(), |(_, _, at)| at.to_string());
        }
        if r.is_program() {
            named(ui, "Its address", |ui| typed(ui, "address", &mut r.port, 180.0, "127.0.0.1:4532", |t| t.contains(':')));
        } else if r.model != 0 && r.model != PRETEND {
            named(ui, "Port", |ui| {
                port(ui, "port", &mut r.port, "Choose", &self.draft.ports);
                ui.label(tr("Speed"));
                let shown = r.speed.map_or("Usual".into(), |s| s.to_string());
                egui::ComboBox::from_id_salt("speed").selected_text(tr(shown)).width(90.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut r.speed, None, tr("Usual"));
                    for v in [1200, 2400, 4800, 9600, 19_200, 38_400, 57_600, 115_200] {
                        ui.selectable_value(&mut r.speed, Some(v), tr(v.to_string()));
                    }
                });
            });
        }
        if r.model == 0 {
            muted(ui, "Without a radio here you turn the knob yourself, and tell the program the band.");
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Test the link")).clicked() {
                self.work(|e, now| {
                    let text = match e.radio().map(|r| r.view()) {
                        None => "There is no link yet. Choose the radio and its port.".into(),
                        Some(v) => match (v.trouble, v.frequency) {
                            (Some(t), _) => format!("The radio does not answer: {t}."),
                            (None, Some(hz)) => format!("The radio answers. It is on {:.4} MHz.", hz as f64 / 1e6),
                            (None, None) => "The radio is linked, but did not tell its frequency yet.".into(),
                        },
                    };
                    e.lock().say(now, text);
                });
            }
            if let Some(v) = self.engine.radio().map(|r| r.view()) {
                let (text, color) = match (v.trouble.map(|t| format!("Does not answer: {t}")).or(v.careful), v.frequency) {
                    (Some(t), _) => (t, c.warn_text),
                    (None, Some(hz)) => (format!("Linked, on {:.4} MHz", hz as f64 / 1e6), c.good_text),
                    (None, None) => ("Linked".into(), c.good_text),
                };
                ui.add(Label::new(rich(text).color(color)).wrap());
            }
        });
    }

    fn keying(&mut self, ui: &mut Ui, s: &Station, config: &mut Config) {
        let c = pal(ui.ctx());
        let r = &mut config.radio;
        if r.model == 0 {
            muted(ui, "Your interface does it when it hears sound (VOX), or ShackPatch does it on the other PC. Choose a radio above for the other ways.");
            return;
        }
        choose(ui, &mut r.key_by, &[(KeyBy::Vox, "The sound (VOX)"), (KeyBy::Command, "A command"), (KeyBy::Rts, "RTS"), (KeyBy::Dtr, "DTR")]);
        if matches!(r.key_by, KeyBy::Rts | KeyBy::Dtr) {
            named(ui, "On port", |ui| port(ui, "key port", &mut r.key_port, "The same port", &self.draft.ports));
        }
        if r.key_by == KeyBy::Command {
            named(ui, "Sound comes in at", |ui| choose(ui, &mut r.sound, &[(SoundFrom::Usual, "Usual"), (SoundFrom::Rear, "The rear"), (SoundFrom::Front, "The front")]));
        }
        if r.key_by == KeyBy::Vox {
            return;
        }
        let on = s.switch.is_on();
        let button = ui.add_enabled(on, egui::Button::new(tr("Test transmitting")));
        let button = button.on_disabled_hover_text(tr("Turn sending on first, at the right"));
        if button.on_hover_text(tr("The radio transmits for one second, without sound")).clicked() {
            self.work(|e, now| e.lock().try_key(now));
        }
        small(ui, "Use a dummy load first, and set the radio's own time limit for transmitting.", c.warn_text);
    }

    fn places(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        let mut gone = None;
        let mut main = None;
        egui::Grid::new("places").num_columns(8).spacing(vec2(12.0, 3.0)).striped(true).show(ui, |ui| {
            for name in ["Mode", "Band", "MHz", "Region", "Note", "First", "Dates", ""] {
                muted(ui, name);
            }
            ui.end_row();
            for (i, p) in config.places.iter_mut().enumerate() {
                let band = places::band_of(p.hz).unwrap_or("");
                ui.label(tr(p.mode.family()));
                ui.label(tr(band));
                ui.label(rich(format!("{:.4}", p.hz as f64 / 1e6)).font(strong(15.0)));
                egui::ComboBox::from_id_salt(("region", i)).selected_text(tr(Region::ALL.iter().find(|(r, _)| *r == p.region).map_or("", |(r, n)| if *r == Region::All { "All" } else { n }))).width(120.0).show_ui(ui, |ui| {
                    for (r, name) in Region::ALL {
                        ui.selectable_value(&mut p.region, r, tr(if r == Region::All { "All" } else { name }));
                    }
                });
                ui.scope(|ui| {
                    ui.set_min_width(120.0);
                    typed(ui, &format!("note {} {}", p.mode.name(), p.hz), &mut p.note, 100.0, "", anything);
                });
                if ui.add(egui::Button::new(icon::STAR).selected(p.main)).on_hover_text(tr("The first choice on this band")).clicked() {
                    main = Some((p.mode, band, if p.main { 0 } else { p.hz }));
                }
                self.dates(ui, i, p);
                if ui.button(icon::X).on_hover_text(tr("Take it out of the list")).clicked() {
                    gone = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some((mode, band, hz)) = main {
            for p in config.places.iter_mut().filter(|p| p.mode == mode && places::band_of(p.hz) == Some(band)) {
                p.main = p.hz == hz;
            }
        }
        if let Some(i) = gone.filter(|_| config.places.len() > 1) {
            config.places.remove(i);
        }
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.draft.new_place).id(Id::unique("new place")).hint_text(tr("14.074")).desired_width(90.0));
            let hz = read_frequency(&self.draft.new_place);
            ui.label(tr("add for"));
            for mode in Mode::ALL {
                if ui.add_enabled(hz.is_some() && config.places.len() < MOST_PLACES, egui::Button::new(tr(mode.family()))).clicked()
                    && let Some(hz) = hz
                {
                    config.places.push(Place::new(mode, hz));
                    places::sort(&mut config.places);
                    self.draft.new_place.clear();
                }
            }
            if ui.button(tr("Back to the usual list")).clicked() {
                config.places = places::usual();
            }
        });
        ui.horizontal(|ui| {
            for (what, text, hint) in [
                (Pick::SavePlaces, "Save as a file...", "For another PC, or to keep. Another FT8 program may read it too."),
                (Pick::Places, "Open a file...", "Its frequencies take the place of this list"),
                (Pick::MorePlaces, "Add from a file...", "Only what is not in this list yet"),
            ] {
                if ui.button(tr(text)).on_hover_text(tr(hint)).clicked() {
                    self.pick_file(what);
                }
            }
        });
    }

    /// The button for the first and last day of a place, and the two fields that it opens.
    fn dates(&mut self, ui: &mut Ui, i: usize, p: &mut Place) {
        let text = |t: Option<Ms>| t.map(|t| moment(t, false)).unwrap_or_default();
        let hint = match (p.from, p.until) {
            (None, None) => "Only shown on some days, as for an expedition".into(),
            (from, None) => format!("Shown from {}", text(from)),
            (None, until) => format!("Shown until {}", text(until)),
            (from, until) => format!("Shown from {} until {}", text(from), text(until)),
        };
        let r = ui.add(egui::Button::new(icon::CALENDAR_BLANK).selected(p.from.or(p.until).is_some())).on_hover_text(tr(hint));
        if r.clicked() {
            self.draft.dates = Some((i, text(p.from), text(p.until)));
        }
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            let Some((_, from, until)) = self.draft.dates.as_mut().filter(|(n, ..)| *n == i) else { return };
            ui.set_width(330.0);
            muted(ui, "Only shown between these moments, in UTC. Leave a field empty for no limit.");
            for (name, text, at) in [("From", from, &mut p.from), ("Until", until, &mut p.until)] {
                named(ui, name, |ui| ui.add(TextEdit::singleline(text).hint_text(tr("2026-12-28 14:00")).desired_width(150.0)));
                match read_moment(text) {
                    _ if text.trim().is_empty() => *at = None,
                    Some(t) => *at = Some(t),
                    None => small(ui, "Write it like 2026-12-28 or 2026-12-28 14:00.", pal(ui.ctx()).warn_text),
                }
            }
        });
    }

    fn your_bands(&mut self, ui: &mut Ui, _: &Station, config: &mut Config) {
        muted(ui, "The antenna is for your own notes, and PSK Reporter gets it too. With a transverter, fill in how much the radio is higher (+) or lower (-) than the real frequency.");
        egui::Grid::new("bands").num_columns(3).spacing(vec2(14.0, 3.0)).striped(true).show(ui, |ui| {
            for name in ["Band", "Antenna", "Transverter, MHz"] {
                muted(ui, name);
            }
            ui.end_row();
            for b in bands() {
                let mut band = config.bands.get(b).cloned().unwrap_or_default();
                let was = band.clone();
                ui.label(tr(b));
                typed(ui, &format!("antenna {b}"), &mut band.antenna, 170.0, "", anything);
                let mut mhz = band.offset as f64 / 1e6;
                if ui.add(DragValue::new(&mut mhz).speed(0.0).range(-1300.0..=1300.0).max_decimals(4)).changed() {
                    band.offset = (mhz * 1e6).round() as i64;
                }
                ui.end_row();
                if band != was {
                    if band == Band::default() {
                        config.bands.remove(b);
                    } else {
                        config.bands.insert(b.into(), band);
                    }
                }
            }
        });
    }

    fn lists(&mut self, ui: &mut Ui, s: &Station, config: &mut Config) {
        ui.label(tr(format!("The program knows {} countries.", s.countries.count)));
        if ui.button(tr("Get the newest list of countries")).on_hover_text(tr(Fetch::Countries.url())).clicked() {
            self.work(|e, _| e.fetch(Fetch::Countries, Fetch::Countries.url().into()));
        }
        ui.add_space(4.0);
        let n = s.lotw.len();
        ui.label(tr(if n == 0 { "There is no list of Logbook of the World users yet.".into() } else { format!("{n} stations use the Logbook of the World.") }));
        if ui.button(tr("Get the list of Logbook of the World users")).on_hover_text(tr(Fetch::Lotw.url())).clicked() {
            self.work(|e, _| e.fetch(Fetch::Lotw, Fetch::Lotw.url().into()));
        }
        named(ui, "Active within", |ui| ui.add(DragValue::new(&mut config.lotw_days).range(1..=3650).suffix(tr(" days"))));
        muted(ui, "These come from the internet when you click, and never by themselves.");
    }

    fn clock(&mut self, ui: &mut Ui, s: &Station, config: &mut Config) {
        let c = pal(ui.ctx());
        tick(ui, &mut config.ask_time_server, "Check the clock over the internet");
        let (text, color) = match s.clock.verdict(self.now()) {
            Verdict::Good => ("The clock of this PC is right.", c.good_text),
            Verdict::Off(_) => ("The clock of this PC is wrong.", c.warn_text),
            Verdict::Unknown => ("Not checked yet.", c.muted),
        };
        small(ui, text, color);
        muted(ui, "It asks the time server that Windows uses too. The stations you hear are used as well.");
    }
}

fn loudness(ui: &mut Ui, config: &mut Config) {
    let (mut level, mut tune) = (config.level(), config.tuning_level());
    if named(ui, "Loudness", |ui| percent(ui, &mut level)) {
        config.set_level(level);
    }
    if named(ui, "Loudness of the tone", |ui| percent(ui, &mut tune)) {
        config.set_tuning_level(tune);
    }
    tick(ui, &mut config.levels_by_band, "Remember the loudness for every band");
}

fn port(ui: &mut Ui, id: &str, now: &mut String, none: &str, all: &[String]) {
    egui::ComboBox::from_id_salt(id).selected_text(tr(if now.is_empty() { none.to_string() } else { now.clone() })).width(110.0).show_ui(ui, |ui| {
        ui.selectable_value(now, String::new(), tr(none));
        for p in all {
            ui.selectable_value(now, p.clone(), tr(p));
        }
    });
}

fn operator(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "Call sign of the operator", |ui| typed(ui, "operator", &mut c.operator, 130.0, "", |t| t.is_empty() || is_call(&t.to_uppercase())));
    c.operator.make_ascii_uppercase();
    muted(ui, "Goes in the log with each contact. Leave it empty when that is you.");
}

fn sets(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    muted(ui, "For example one for home and one for portable. Each has its own settings; the log is shared.");
    named(ui, "In use now", |ui| {
        let others: Vec<String> = c.others.iter().map(|o| o.name.clone()).collect();
        let was = c.name.clone();
        typed(ui, "set name", &mut c.name, 150.0, "", |t| t == was || !t.is_empty() && !others.iter().any(|o| o == t));
        if ui.button(tr("Make a copy")).clicked() {
            let name = (2..).map(|n| format!("{} {n}", c.name)).find(|n| c.is_free(n)).unwrap_or_default();
            w.change(move |c| c.copy_as(&name));
        }
        if ui.button(tr("As at the first start")).on_hover_text(tr("Everything in this set except your call sign and locator")).clicked() {
            if w.sure == Some("reset") {
                w.sure = None;
                w.change(Config::reset);
            } else {
                w.sure = Some("reset");
            }
        }
    });
    if w.sure == Some("reset") {
        small(ui, "Click once more to put all these settings back.", pal(ui.ctx()).warn_text);
    }
    for i in 0..c.others.len() {
        let mut name = c.others[i].name.clone();
        ui.horizontal(|ui| {
            let taken: Vec<String> = c.others.iter().map(|o| o.name.clone()).chain([c.name.clone()]).filter(|n| *n != name).collect();
            typed(ui, &format!("other set {i}"), &mut name, 150.0, "", |t| !t.is_empty() && !taken.iter().any(|o| o == t));
            if ui.button(tr("Use this")).clicked() {
                let name = c.others[i].name.clone();
                w.change(move |c| _ = c.switch_to(&name));
                w.draft.loaded = false;
            }
            if ui.button(tr("Copy the settings of now into it")).clicked() {
                let name = c.others[i].name.clone();
                w.change(move |c| {
                    c.others.retain(|o| o.name != name);
                    c.copy_as(&name);
                });
            }
            if ui.button(icon::TRASH).on_hover_text(tr("Click twice to delete it")).clicked() {
                if w.sure == Some("set") {
                    let name = c.others[i].name.clone();
                    w.change(move |c| c.others.retain(|o| o.name != name));
                    w.sure = None;
                } else {
                    w.sure = Some("set");
                }
            }
        });
        c.others[i].name = name;
    }
}

fn start(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.listen_at_start, "Listen as soon as the program starts");
}

fn bell(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let warn = pal(ui.ctx()).warn_text;
    tick(ui, &mut c.bell.on, "Play a short sound when somebody calls you");
    // The speakers are those of this PC, also while it steers another one.
    let own = if w.far().is_some() { w.own.config() } else { c.clone() };
    let radios = own.radios().into_iter().chain(w.draft.radios.iter().cloned()).collect();
    let around = Around { outputs: w.draft.outputs.clone(), usual: w.draft.usual_output.clone(), radios, ear: own.device.clone() };
    ui.add_enabled_ui(c.bell.on, |ui| {
        let now = c.bell.device.clone();
        let all = around.outputs.iter().filter(|o| **o == now || !around.is_radio(o)).map(|o| (o.clone(), o.clone()));
        named(ui, "Play it on", |ui| pick(ui, "bell", &mut c.bell.device, "", [(String::new(), "The program chooses".to_string())].into_iter().chain(all)));
        match around.device_for(&c.bell) {
            Ok(d) => {
                if c.bell.device.is_empty() {
                    muted(ui, format!("Now that is \"{d}\"."));
                }
                ui.horizontal(|ui| {
                    if ui.button(tr("Play it once")).clicked() {
                        w.own.ring();
                    }
                    small(ui, "Do not do this if that device goes to a radio.", pal(ui.ctx()).muted);
                });
            }
            Err(why) => small(
                ui,
                match why {
                    Silent::Radio(d) => format!("It stays silent: \"{d}\" carries your sound to the radio, so this would go on the air. Choose another one."),
                    Silent::OnlyRadio => "It stays silent: every device here is that of the radio, or looks like it, and then this would go on the air. Do you have speakers or headphones? Choose them here.".into(),
                    Silent::Gone(d) => format!("It stays silent: \"{d}\" is not there now."),
                    Silent::NoDevice => "It stays silent: this PC has no device to play sound on.".into(),
                },
                warn,
            ),
        }
        tick(ui, &mut c.bell.known, "Also for a station that is in your log already on this band");
    });
    muted(ui, "It never goes to the device that you chose for sending. Is your radio on this PC in another way, such as through ShackPatch? Then look whether this is not its device.");
}

fn depth(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    below(
        ui,
        &mut c.depth,
        &[
            (Depth::Fast, "Fast, for a slow PC"),
            (Depth::Normal, "Normal"),
            (Depth::Deep, "Deep: finds the most, and takes a little longer"),
        ],
    );
}

fn deeper(_: &mut Window, ui: &mut Ui, s: &Station, c: &mut Config) {
    tick(ui, &mut c.deeper, "Look a second time for very weak messages");
    muted(ui, "This is an experiment, and only for FT8. The messages that you always get come at the same moment as without it. A little later a few more can join them, with a small clock in front. An answer to those can go out one round later.");
    muted(ui, "Late messages never go to PSK Reporter or to other programs, only to your list and your text file.");
    muted(ui, "It works when the PC has time to spare, and the likeliest messages come first. It stops after 8 seconds, or when the next period needs the decoder.");
    if let Some(l) = s.second.as_ref().filter(|_| c.deeper) {
        let seconds = format!("{:.1}", l.took.as_secs_f32());
        ui.label(rich(match l.whole {
            false => format!("Last time it was stopped after {seconds} seconds."),
            true => format!("Last time it took {seconds} seconds."),
        }));
    }
}

fn recordings(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    choose(ui, &mut c.keep, &[(Keep::Nothing, "Nothing"), (Keep::Decoded, "Periods with messages"), (Keep::All, "Every period")]);
    named(ui, "Folder", |ui| {
        typed(ui, "recordings", &mut c.recordings, 300.0, "next to the program", anything);
    });
    ui.horizontal(|ui| {
        if ui.add_enabled(w.engine.recordings().is_dir(), egui::Button::new(tr("Open the folder"))).clicked() {
            files::show(&w.engine.recordings());
        }
        muted(ui, "One period of FT8 is 360 kB, so a whole day is 2 GB.");
    });
}

fn place(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let range = c.send_range();
    named(ui, "You send at", |ui| ui.add(Slider::new(&mut c.send_hz, range.clone()).step_by(1.0).suffix(tr(" Hz"))));
    named(ui, "You listen at", |ui| ui.add(Slider::new(&mut c.listen_hz, range).step_by(1.0).suffix(tr(" Hz"))));
    tick(ui, &mut c.hold, "Always send at your own place, whoever you answer");
}

fn safety(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let mut goes_off = c.alone_min > 0;
    field_line(ui, |ui| {
        tick(ui, &mut goes_off, "Sending goes off when nobody touched the program for");
        let mut min = if c.alone_min == 0 { 10 } else { c.alone_min };
        ui.add_enabled(goes_off, DragValue::new(&mut min).range(1..=99).suffix(tr(" min")));
        c.alone_min = if goes_off { min } else { 0 };
    });
    tick(ui, &mut c.off_after_bye, "Sending goes off after each contact");
    muted(ui, "For one time, there is a tick with your contact on the main screen.");
    tick(ui, &mut c.click_sends, "A double-click on a station also turns sending on");
}

fn morse(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.morse_after_bye, "After each contact");
    let mut on = c.morse_every_min > 0;
    field_line(ui, |ui| {
        tick(ui, &mut on, "Every");
        let mut min = if c.morse_every_min == 0 { 10 } else { c.morse_every_min };
        ui.add_enabled(on, DragValue::new(&mut min).range(1..=60).suffix(tr(" min")));
        c.morse_every_min = if on { min } else { 0 };
    });
    muted(ui, "Some countries ask for this. Most do not.");
}

fn contacts(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let r = &mut c.rules;
    tick(ui, &mut r.auto, "Go on by itself when the other station answers");
    named(ui, "After your CQ, answer", |ui| {
        let shown = Respond::ALL.iter().find(|(x, _)| *x == r.respond).map_or("", |(_, n)| n);
        egui::ComboBox::from_id_salt("respond").selected_text(tr(shown)).width(180.0).show_ui(ui, |ui| {
            for (x, name) in Respond::ALL {
                ui.selectable_value(&mut r.respond, x, tr(name));
            }
        });
    });
    named(ui, "Call CQ in", |ui| choose(ui, &mut r.turn, &[(Turn::Next, "The next period"), (Turn::Even, "Even periods"), (Turn::Odd, "Odd periods")]));
    named(ui, "Stop without an answer", |ui| {
        ui.label(tr("after"));
        ui.add(DragValue::new(&mut r.tries).range(1..=60).suffix(tr(" times")));
        ui.label(tr("and a CQ after"));
        ui.add(DragValue::new(&mut r.cq_tries).range(1..=240).suffix(tr(" times")));
    });
    named(ui, "Call a station", |ui| choose(ui, &mut r.keep_calling, &[(true, "Until I stop"), (false, &format!("After {} times", r.tries))]));
    tick(ui, &mut r.cq_goes_on, "After a contact the CQ goes on");
    let mut rr73 = !r.rrr;
    tick(ui, &mut rr73, "End with RR73, one message shorter than RRR and 73");
    r.rrr = !rr73;
    tick(ui, &mut r.skip_locator, "Answer a CQ with the report at once, without your locator");
    tick(ui, &mut c.ask_directed, "Ask first when a CQ is for others, such as CQ DX or CQ NA");
}

fn cq_for(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "CQ is for", |ui| {
        typed(ui, "wanted", &mut c.rules.wanted, 90.0, "everybody", |t| is_wanted(&t.to_uppercase()));
        c.rules.wanted.make_ascii_uppercase();
        muted(ui, "Up to four letters, such as DX or POTA, or three digits.");
    });
}

fn macros(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    muted(ui, "Texts of at most 13 characters that you can pick under \"Send a text\".");
    let (mut gone, mut up, n) = (None, None, c.macros.len());
    for (i, m) in c.macros.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let right = |t: &str| tones_of(Mode::Ft8, &t.to_uppercase()).is_some();
            if !typed(ui, &format!("macro {i}"), m, 170.0, "", right) {
                small(ui, "too long, or a sign that FT8 does not have", pal(ui.ctx()).warn_text);
            }
            m.make_ascii_uppercase();
            if ui.add_enabled(i > 0, egui::Button::new(icon::ARROW_UP)).clicked() {
                up = Some(i);
            }
            if ui.add_enabled(i + 1 < n, egui::Button::new(icon::ARROW_DOWN)).clicked() {
                up = Some(i + 1);
            }
            if ui.button(icon::X).clicked() {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = up {
        c.macros.swap(i, i - 1);
    }
    if let Some(i) = gone {
        c.macros.remove(i);
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut w.draft.new_macro).id(Id::unique("new macro")).hint_text(tr("TNX 73 GL")).desired_width(170.0));
        w.draft.new_macro.make_ascii_uppercase();
        let text = w.draft.new_macro.trim().to_string();
        let fits = !text.is_empty() && c.macros.len() < MOST_MACROS && tones_of(Mode::Ft8, &text).is_some();
        if ui.add_enabled(fits, egui::Button::new(tr("Add"))).clicked() {
            c.macros.push(text);
            w.draft.new_macro.clear();
        }
    });
}

fn function_keys(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.keys_send, "F1 to F6 choose your next message, as in contest programs");
}

fn cable(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let r = &mut c.radio;
    if r.model == 0 || r.model == PRETEND || r.is_program() {
        muted(ui, "Only for a radio on a serial port.");
        return;
    }
    muted(ui, "\"Usual\" is right for nearly every radio.");
    named(ui, "Data bits", |ui| choose(ui, &mut r.data_bits, &[(None, "Usual"), (Some(7), "7"), (Some(8), "8")]));
    named(ui, "Stop bits", |ui| choose(ui, &mut r.stop_bits, &[(None, "Usual"), (Some(1), "1"), (Some(2), "2")]));
    named(ui, "Handshake", |ui| {
        choose(ui, &mut r.handshake, &[(Handshake::Usual, "Usual"), (Handshake::None, "None"), (Handshake::XonXoff, "XON/XOFF"), (Handshake::Hardware, "Hardware")])
    });
    let wires = [(None, "Usual"), (Some(true), "Always on"), (Some(false), "Always off")];
    named(ui, "DTR", |ui| choose(ui, &mut r.dtr, &wires));
    named(ui, "RTS", |ui| choose(ui, &mut r.rts, &wires));
}

fn mode_and_split(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let r = &mut c.radio;
    if r.model == 0 {
        muted(ui, "For this the program needs a link with the radio. Set the radio to USB, or USB data, yourself.");
        return;
    }
    named(ui, "Set the radio to", |ui| choose(ui, &mut r.mode, &[(RadioMode::Leave, "Leave it"), (RadioMode::Usb, "USB"), (RadioMode::Data, "USB data")]));
    ui.add_space(4.0);
    ui.label(tr("Keep your tones between 1500 and 2000 Hz"));
    below(
        ui,
        &mut r.split,
        &[
            (Split::None, "No"),
            (Split::Radio, "Yes, with the split of the radio"),
            (Split::Fake, "Yes, by moving the radio while it sends"),
        ],
    );
    muted(ui, "Low tones can make the radio send their overtones too. With this your signal is clean wherever you send.");
    if r.split != Split::None && r.key_by == KeyBy::Vox {
        small(ui, "With VOX the radio cannot be moved in time. Choose another way to transmit.", pal(ui.ctx()).warn_text);
    }
}

fn radio_small(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "Ask for the frequency", |ui| {
        let mut every = c.radio.ask_every.max(1);
        if ui.add(DragValue::new(&mut every).range(1..=60).prefix(tr("every ")).suffix(tr(" s"))).changed() {
            c.radio.ask_every = every;
        }
    });
    named(ui, "Transmit before the sound", |ui| {
        let mut before = c.radio.before_ms.unwrap_or(BEFORE_MS);
        if ui.add(DragValue::new(&mut before).range(0..=500).suffix(tr(" ms"))).changed() {
            c.radio.before_ms = Some(before);
        }
    });
    muted(ui, "A power amplifier may need more time to switch.");
    tick(ui, &mut c.radio_goes_back, "At the start, set the radio to the frequency of last time");
    let mut more = !c.radio.plain;
    tick(ui, &mut more, "Extra radio checks (experimental)");
    c.radio.plain = !more;
    muted(ui, "Looks whether the radio really went to the new frequency, and tells it again if not. Asks the radio twice a second during your message, so that you hear of trouble within a few seconds. Turn it off if your radio does odd things while it transmits.");
}

fn calibration(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "Off by", |ui| {
        ui.add(DragValue::new(&mut c.off_ppm).range(-100.0..=100.0).speed(0.01).max_decimals(3).suffix(tr(" ppm")));
        ui.label(tr("and"));
        ui.add(DragValue::new(&mut c.off_hz).range(-1000.0..=1000.0).speed(0.1).max_decimals(1).suffix(tr(" Hz")));
    });
    muted(ui, "Only for a radio that the program is linked with. Most modern radios need nothing here.");
    let (points, result, busy) = {
        let m = w.engine.calibration.lock().unwrap();
        (m.points.clone(), m.result(), m.is_busy())
    };
    named(ui, "Measure it", |ui| {
        ui.add(TextEdit::singleline(&mut w.draft.steady).id(Id::unique("steady")).hint_text(tr("10000")).desired_width(80.0));
        ui.label(tr("kHz"));
        let hz = w.draft.steady.trim().replace(',', ".").parse::<f64>().ok().map(|k| (k * 1000.0).round() as u64).filter(|hz| (100_000..500_000_000).contains(hz));
        let text = if busy { "Measuring..." } else { "Measure" };
        if ui.add_enabled(hz.is_some() && !busy, egui::Button::new(tr(text))).clicked()
            && let Some(hz) = hz
        {
            w.work(move |e, _| e.measure_dial(hz));
        }
    });
    muted(ui, "Type the frequency of a station that is exactly right, such as a time station on 5000, 10000 or 15000 kHz. The radio goes there in upper sideband, and sending goes off. It takes ten seconds. Two or three far apart give the best result.");
    for p in &points {
        let off = p.set - p.really;
        let khz = p.station as f64 / 1000.0;
        ui.label(tr(if off < 0.0 { format!("{khz} kHz: the radio is {:.1} Hz higher than it says", -off) } else { format!("{khz} kHz: the radio is {off:.1} Hz lower than it says") }));
    }
    if let Some((ppm, hz)) = result {
        ui.horizontal(|ui| {
            if ui.button(tr("Use this")).clicked() {
                (c.off_ppm, c.off_hz) = (ppm as f32, hz as f32);
                w.engine.calibration.lock().unwrap().points.clear();
            }
            if ui.button(tr("Forget it")).clicked() {
                w.engine.calibration.lock().unwrap().points.clear();
            }
        });
    }
}

fn logging(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    below(ui, &mut c.logging.ask, &[(false, "It goes in the log by itself"), (true, "Show a form first, to add a name or a comment")]);
}

fn old_log(w: &mut Window, ui: &mut Ui, _: &Station, _: &mut Config) {
    if ui.button(tr("Take over another log...")).clicked() {
        w.pick_log();
    }
    muted(ui, "Any ADIF file, such as the log of WSJT-X. Then the program knows whom you worked before. The other file stays as it is.");
}

fn always(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let l = &mut c.logging;
    named(ui, "Your power, in watts", |ui| typed(ui, "power", &mut l.power, 70.0, "", |t| t.bytes().all(|b| b.is_ascii_digit() || b == b'.')));
    named(ui, "Comment", |ui| typed(ui, "comment", &mut l.comment, 260.0, "", anything));
    named(ui, "Way of travel", |ui| propagation(ui, &mut l.propagation));
    tick(ui, &mut l.reports_in_comment, "Also put the mode and the reports in the comment");
}

fn older(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.logging.as_rtty, "Write RTTY instead of FT8 or FT4");
    muted(ui, "Only for a program that does not know these modes.");
}

fn texts(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    choose(ui, &mut c.texts, &[(Texts::Off, "No"), (Texts::One, "One file"), (Texts::Yearly, "A file for each year"), (Texts::Monthly, "For each month")]);
    muted(ui, "Every message with its time, frequency and strength, in the same lines as the file ALL.TXT of WSJT-X.");
    if ui.button(tr("Open the folder with the log")).clicked() {
        files::show(&w.engine.folder());
    }
}

fn colours(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    muted(ui, "What fits first, from the top, gives a message its colour. New is compared with your log.");
    let (mut up, n) = (None, c.marks.len());
    for (i, m) in c.marks.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            if ui.add_enabled(i > 0, egui::Button::new(icon::ARROW_UP).small()).clicked() {
                up = Some(i);
            }
            if ui.add_enabled(i + 1 < n, egui::Button::new(icon::ARROW_DOWN).small()).clicked() {
                up = Some(i + 1);
            }
            ui.color_edit_button_srgb(&mut m.color);
            tick(ui, &mut m.on, m.kind.names().0);
        });
    }
    if let Some(i) = up {
        c.marks.swap(i, i - 1);
    }
    ui.horizontal(|ui| {
        if ui.button(tr("Back to the usual colours")).clicked() {
            c.marks = worked::usual();
        }
        if ui.button(tr("Only who calls you and who calls CQ")).clicked() {
            c.marks.iter_mut().for_each(|m| m.on = matches!(m.kind, Kind::CallsYou | Kind::Cq | Kind::Sent));
        }
    });
}

fn counting(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let n = &mut c.counting;
    tick(ui, &mut n.by_mode, "Count FT8 and FT4 apart");
    tick(ui, &mut n.fields_only, "Only the first two letters of a locator count");
    tick(ui, &mut n.extra_countries, "Also the countries that count only for some European awards");
    tick(ui, &mut n.also_73, "Also mark stations that are ending a contact");
}

fn is_host(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
}

fn telling(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let t = &mut c.telling;
    tick(ui, &mut t.on, "For GridTracker, JTAlert, Log4OM and others");
    muted(ui, "It tells them the same as other FT8 programs do, so they need no other settings.");
    ui.add_enabled_ui(t.on, |ui| {
        named(ui, "To address", |ui| {
            typed(ui, "host", &mut t.host, 130.0, "127.0.0.1", is_host);
            ui.label(tr("port"));
            ui.add(DragValue::new(&mut t.port).speed(0.0).range(1..=65535).custom_formatter(|n, _| format!("{n:.0}")));
        });
        muted(ui, "127.0.0.1 is this PC. A group address, such as 224.0.0.1, reaches several programs at once.");
        if is_group(&t.host) {
            muted(ui, "The group is on these networks of this PC. Without a tick, Windows chooses one.");
            // One that is not there now can still be switched off.
            let gone = t.networks.iter().filter(|n| !w.draft.networks.iter().any(|(x, _)| x == *n)).map(|n| (n.clone(), "not there now".to_string()));
            for (name, ip) in w.draft.networks.iter().cloned().chain(gone).collect::<Vec<_>>() {
                let mut on = t.networks.contains(&name);
                tick(ui, &mut on, &format!("{name} ({ip})"));
                t.networks.retain(|n| *n != name);
                if on {
                    t.networks.push(name);
                }
            }
            t.networks.sort();
            named(ui, "Networks to cross", |ui| ui.add(DragValue::new(&mut t.hops).range(0..=255)));
        }
        named(ui, "Known there as", |ui| typed(ui, "known as", &mut t.name, 170.0, "Armchair Copy", |t| !t.is_empty()));
        muted(ui, "If a program does not notice this one, type WSJT-X here.");
        tick(ui, &mut t.accept, "They may ask for something, such as answering a station");
        muted(ui, "They can never turn sending on.");
        ui.add_enabled_ui(t.accept, |ui| tick(ui, &mut t.blink, "Then the program blinks in the taskbar"));
        ui.add_enabled_ui(t.accept, |ui| tick(ui, &mut t.front, "Then the window comes to the front"));
    });
}

fn second(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let t = &mut c.telling;
    tick(ui, &mut t.log_on, "Each new contact in your log also goes to another program");
    ui.add_enabled_ui(t.log_on, |ui| {
        named(ui, "To address", |ui| {
            typed(ui, "log host", &mut t.log_host, 130.0, "127.0.0.1", is_host);
            ui.label(tr("port"));
            ui.add(DragValue::new(&mut t.log_port).speed(0.0).range(1..=65535).custom_formatter(|n, _| format!("{n:.0}")));
        });
    });
}

fn spots(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    tick(ui, &mut c.spots, "Tell PSK Reporter which stations you hear");
    muted(ui, "That is a free website with a map of who hears whom. It gets your call sign, your locator, your antenna and the stations that you hear, and shows them to everybody.");
    ui.add_enabled_ui(c.spots, |ui| tick(ui, &mut c.spots_by_tcp, "Use a steady link (TCP)"));
    muted(ui, "It is off until you turn it on. Recordings are never reported, and nothing is when the clock is wrong.");
}

fn station_page(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    choose(ui, &mut c.site, &Site::ALL);
    muted(ui, "Next to a call sign there is a button that opens the page of that station on this website, in your own browser. Only when you click it. That website then sees which call sign you look up.");
    muted(ui, "HamQTH.com and QRZCQ.com show it without an account. QRZ.com may ask you to log in before it shows everything.");
}

/// How large everything is. The first one is new, and the second one stays what somebody begins with.
pub const SIZES: [(f32, &str); 4] = [(0.84, "Compact"), (1.0, "Normal"), (1.15, "Larger"), (1.35, "Largest")];

fn look(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    choose(ui, &mut c.look, &[(Look::Windows, "Like Windows"), (Look::Light, "Light"), (Look::Dark, "Dark")]);
    choose(ui, &mut c.size, &SIZES);
}

/// Each language by its own name, so that somebody can always find their own.
pub fn language(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    choose(ui, &mut c.language, &[(Language::English, "English"), (Language::Dutch, "Nederlands")]);
}

fn main_screen(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "Opens with", |ui| choose(ui, &mut c.first_list, &[(List::All, "All messages"), (List::Callers, "Calling now"), (List::Here, "Near you")]));
    muted(ui, "On the main screen you choose another list whenever you like. An expedition always begins with its callers.");
    if w.far().is_none() {
        tick(ui, &mut c.fall_goes_on, "The waterfall goes on while you send");
        muted(ui, "Without this it stands still until you are done, so that you can still see what was there.");
    }
    tick(ui, &mut c.show_deep, "Show the tick for the deep decode, at the bottom left");
}

fn lists_look(_: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    named(ui, "Text of the messages", |ui| ui.add(Slider::new(&mut c.text_size, 11.0..=28.0).step_by(1.0)));
    tick(ui, &mut c.show_country, "Show the country");
    tick(ui, &mut c.short_countries, "Short, as PA instead of Netherlands");
    tick(ui, &mut c.miles, "Miles instead of kilometres");
    tick(ui, &mut c.period_lines, "A line between periods");
    tick(ui, &mut c.newest_on_top, "The newest messages at the top");
    tick(ui, &mut c.mark_call, "Mark the station of your contact in every message");
    tick(ui, &mut c.mark_grid, "Mark its locator too");
}

fn waterfall(w: &mut Window, ui: &mut Ui, _: &Station, c: &mut Config) {
    let f = &mut c.fall;
    named(ui, "Colours", |ui| choose(ui, &mut f.colors, &[(Colors::Sea, "Sea"), (Colors::Fire, "Fire"), (Colors::Green, "Green"), (Colors::Grey, "Grey")]));
    named(ui, "Brightness", |ui| ui.add(Slider::new(&mut f.brightness, -1.0..=1.0).step_by(0.05)));
    named(ui, "Contrast", |ui| ui.add(Slider::new(&mut f.contrast, -1.0..=1.0).step_by(0.05)));
    named(ui, "From", |ui| {
        ui.add(DragValue::new(&mut f.from_hz).range(0.0..=2500.0).speed(10.0).max_decimals(0).suffix(tr(" Hz")));
        ui.label(tr("to"));
        ui.add(DragValue::new(&mut f.to_hz).range(500.0..=5000.0).speed(10.0).max_decimals(0).suffix(tr(" Hz")));
        f.to_hz = f.to_hz.max(f.from_hz + 500.0);
    });
    named(ui, "Shows the last", |ui| choose(ui, &mut f.seconds, &[(15, "15 s"), (30, "30 s"), (60, "1 min"), (120, "2 min"), (240, "4 min")]));
    named(ui, "Line with the strength", |ui| choose(ui, &mut f.curve, &[(Curve::Off, "None"), (Curve::Now, "Now"), (Curve::Average, "Average")]));
    if w.far().is_none() {
        tick(ui, &mut f.flatten, "Make the noise even, also at the edges of the filter");
    }
    tick(ui, &mut f.times, "A line and the time at each period");
}

fn copies(w: &mut Window, ui: &mut Ui, _: &Station, _: &mut Config) {
    muted(ui, "Every copy of the program has its own radio, sound and settings. They share the log.");
    let (mut open, now) = (None, w.engine.copy_name());
    if !now.is_empty() {
        ui.label(tr(format!("This copy is called {now}.")));
        if ui.button(tr("Open the first one")).clicked() {
            open = Some(String::new());
        }
    }
    for name in &w.draft.copies {
        if ui.button(tr(format!("Open {name}"))).clicked() {
            open = Some(name.clone());
        }
    }
    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut w.draft.new_copy).id(Id::unique("new copy")).hint_text(tr("a short name")).char_limit(20).desired_width(150.0));
        let name = w.draft.new_copy.trim().to_string();
        let free = is_copy_name(&name) && !w.draft.copies.iter().chain([&now]).any(|n| n.eq_ignore_ascii_case(&name));
        if ui.add_enabled(free, egui::Button::new(tr("Make a copy and open it"))).clicked() {
            open = Some(name);
        }
    });
    if let Some(name) = open {
        w.draft.loaded = false;
        w.work(move |e, now| {
            if let Err(why) = files::open_copy(e, &name) {
                e.lock().say(now, format!("Not opened: {why:#}."));
            }
        });
    }
}

fn keys(_: &mut Window, ui: &mut Ui, _: &Station, _: &mut Config) {
    egui::Grid::new("keys").num_columns(2).spacing(vec2(20.0, 3.0)).striped(true).show(ui, |ui| {
        for (key, what) in KEYS {
            ui.label(rich(key).font(strong(15.0)));
            ui.label(tr(what));
            ui.end_row();
        }
        for (mouse, what) in [
            ("Click in the waterfall", "Send there"),
            ("Shift and click there", "Listen there"),
            ("Ctrl and click there", "Send and listen there"),
            ("Double-click a station", "Answer it"),
            ("Right button", "More to do with a message or a place"),
        ] {
            ui.label(rich(mouse).font(strong(15.0)));
            ui.label(tr(what));
            ui.end_row();
        }
    });
}

fn about(w: &mut Window, ui: &mut Ui, _: &Station, _: &mut Config) {
    muted(ui, format!("Armchair Copy {}, made for PA0BWL. MIT licence.", env!("CARGO_PKG_VERSION")));
    if !TRIAL.is_empty() {
        small(ui, "This is a trial build, only for testing. It was never published.", pal(ui.ctx()).warn_text);
    }
    if ui.button(tr("Read the guide")).clicked() {
        w.view = View::Guide;
    }
    muted(ui, "\"Armchair copy\" is what hams say of a signal so clear that you can lean back in your chair and listen.");
    muted(ui, "All modes are decoded by its own decoders.");
    muted(ui, "The list of countries is by Jim Reisert, AD1C (country-files.com).");
}

/// A list to choose one from: what is kept, and what is shown.
fn pick(ui: &mut Ui, id: &str, now: &mut String, none: &str, all: impl Iterator<Item = (String, String)>) {
    let all: Vec<_> = all.collect();
    let shown = all.iter().find(|(k, _)| k == now).map(|(_, v)| v.clone());
    let shown = shown.unwrap_or_else(|| if now.is_empty() { none.into() } else { format!("{now} (not there now)") });
    egui::ComboBox::from_id_salt(id).selected_text(tr(shown)).width((ui.available_width() - 20.0).min(420.0)).truncate().show_ui(ui, |ui| {
        for (key, name) in all {
            ui.selectable_value(now, key, tr(name));
        }
    });
}
