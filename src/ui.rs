//! The window: a sidebar, and one page at a time. Shared drawing pieces live here.
mod rtl;
mod presets;
mod recorder;
mod routing;
mod settings;
mod setup;
mod sounds;
mod voice;
use crate::{apps::Snapshot, command, engine::{Engine, device_names}, fx::Effect, graph::{Graph, Kind, Output, Quality, exe_name, is_browser, is_friends, is_voice_app, listens, same_app, same_file}, icons, pick, lang::{self, t}, soundboard, tr, tray, update};
use eframe::egui::{self, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Key, Label, Layout, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, TextStyle, TextureHandle, UiBuilder, Vec2, pos2, vec2};
use egui_phosphor::regular as ph;
use std::{cell::RefCell, collections::HashMap, fs, path::{Path, PathBuf}, rc::Rc, sync::{Arc, atomic::Ordering::Relaxed, mpsc}, time::{Duration, Instant}};

// Surfaces are told apart by light alone, each a step above what it lies on, so few of them need an outline.
const BG: Color32 = Color32::from_rgb(8, 7, 11);
const SIDE: Color32 = Color32::from_rgb(15, 14, 20);
const CARD: Color32 = Color32::from_rgb(24, 23, 31);
const CARD_OFF: Color32 = Color32::from_rgb(16, 15, 21);
const FIELD: Color32 = Color32::from_rgb(41, 39, 52);
const RAISED: Color32 = Color32::from_rgb(56, 53, 71);
const EDGE: Color32 = Color32::from_rgb(38, 36, 48);
const TEXT: Color32 = Color32::from_rgb(238, 238, 242);
const DIM: Color32 = Color32::from_rgb(166, 166, 176);
const ACCENT: Color32 = Color32::from_rgb(163, 150, 255);
const OFF: Color32 = Color32::from_rgb(128, 128, 140);
const WARN: Color32 = Color32::from_rgb(255, 196, 92);
/// Distance between the arrows on a wire.
const ARROWS: f32 = 34.;
const PICKED: Color32 = Color32::from_rgb(42, 39, 62);
const RED: Color32 = Color32::from_rgb(255, 104, 100);
const GREEN: Color32 = Color32::from_rgb(105, 214, 140);

pub const ICON: &[u8] = include_bytes!("../assets/icon.png");

#[derive(Clone, Copy, PartialEq)]
enum Page { Routing, Voice, Sounds, Recorder, Settings }
/// Whether friends can hear the user's voice, first reason first.
#[derive(Clone, Copy, PartialEq)]
enum MicState { NoCable, RealMic, Muted, Private, NoMic, Testing, NotSent, Sent }
impl MicState {
    fn text(self) -> &'static str { match self { Self::NoCable => t("Set up virtual mic"), Self::RealMic => t("Real mic is in use"), Self::Muted => t("You are muted"), Self::Private => t("Talking in private"), Self::NoMic => t("Mic not working"), Self::Testing => t("Testing: nobody hears you"), Self::NotSent => t("Your mic is not sent"), Self::Sent => t("Your mic is on") } }
}
/// Notices someone who talks while muted: a second and a half of speech within four. Once for each time they mute.
#[derive(Default)]
struct Talk { from: u32, since: Option<Instant>, told: bool }
impl Talk {
    fn while_muted(&mut self, muted: bool, spoken: u32, now: Instant) -> bool {
        if !muted { *self = Self::default(); return false; }
        if self.since.is_none_or(|t| now - t > Duration::from_secs(4)) { (self.from, self.since) = (spoken, Some(now)); }
        let yes = !self.told && spoken.wrapping_sub(self.from) >= 150;
        self.told |= yes;
        yes
    }
}
/// What a chosen folder is for.
#[derive(Clone, Copy, PartialEq)]
enum Pick { Sounds, Recordings }

pub struct App {
    engine: Engine, graph: Graph, logo: Option<TextureHandle>, file: PathBuf, music: PathBuf, page: Page, snap: Arc<Snapshot>,
    dirty: Option<Instant>, drag: Option<routing::End>, phase: f32, note: Option<(String, Instant)>,
    /// The window that adds a program is open, and it adds one to talk to alone.
    adding: bool, alone: bool,
    /// The mic each running program was given, and the process it was given through.
    own_mics: HashMap<String, (Vec<u32>, String)>,
    /// Every wire the map has made room for.
    known_wires: std::collections::HashSet<(Id, Id)>, search: String, rename: Option<(Id, String)>,
    icons: HashMap<String, Option<TextureHandle>>, icon_budget: u8,
    src_level: HashMap<u32, f32>, out_level: [f32; 3], mic_level: [f32; 2],
    mics: Vec<String>, phones: Vec<String>, takes: Vec<recorder::Take>, heard: Instant,
    /// Since when the mic is missing, whether the user was told, and the last one that worked.
    mic_gone: Option<Instant>, mic_told: bool, mic_name: String, into_told: bool, guess_told: bool, minimized: bool,
    picking: Option<(Pick, mpsc::Receiver<PathBuf>)>, sounds: Vec<PathBuf>, sound_search: String, tab: voice::Tab,
    /// Where the window was, and if it filled the screen.
    place: Option<(Rect, bool)>,
    /// What each filter goes back to when it is switched on again.
    last_clean: [f32; 5],
    /// The preset being named, the one picked but not in use yet, and what Undo brings back, newest last.
    /// What the next key press will do, and whether every key was let go first.
    catching: Option<(String, bool)>,
    /// The before and after video that is being made.
    video: Option<mpsc::Receiver<Result<PathBuf, String>>>, sign: bool, talk: Talk,
    /// The first-steps window is open; how much speech there had been when it opened.
    setup: Option<u32>,
    /// Which part of Settings is open, and whether to show the Discord steps there.
    part: usize,
    steps: bool,
    editing: Option<presets::Edit>, picked_preset: String, back: Vec<(presets::Back, Instant)>,
}

impl App {
    pub fn new(file: PathBuf, music: PathBuf) -> Self {
        if tray::starts_with_windows() { tray::start_with_windows(true); } // the program may have been moved
        let new = !file.exists();
        let mut graph = Graph::load(&file);
        graph.setting_up |= new;
        let setup = graph.setting_up.then_some(0);
        voice::renew(&mut graph.clean);
        for p in &mut graph.presets { voice::renew(&mut p.clean); }
        let mut engine = Engine::start();
        engine.sync(&graph);
        if graph.default_mic { engine.set_default_mic(true, String::new()); }
        settings::bind(&graph);
        lang::set(&graph.language);
        Self { snap: engine.apps.get(), engine, graph, logo: None, file, music, page: Page::Routing, dirty: None, drag: None, phase: 0., note: None, adding: false, alone: false, own_mics: Default::default(), known_wires: Default::default(), search: String::new(), rename: None,
            icons: HashMap::new(), icon_budget: 0, src_level: HashMap::new(), out_level: [0.; 3], mic_level: [0.; 2],
            mics: device_names(wasapi::Direction::Capture), phones: device_names(wasapi::Direction::Render), takes: vec![], heard: Instant::now(), mic_gone: None, mic_told: false, mic_name: String::new(), into_told: false, guess_told: false, minimized: false, picking: None, sounds: vec![], sound_search: String::new(), tab: voice::Tab::Filters, place: None, catching: None, video: None, sign: true, talk: Talk::default(), setup, part: 0, steps: false, last_clean: [1., 0.7, 0.6, 0.3, 0.7], editing: None, picked_preset: String::new(), back: vec![] }
    }
    /// A new window opens where the last one was.
    pub fn viewport(&self) -> egui::ViewportBuilder {
        let v = egui::ViewportBuilder::default().with_title("MicRouting").with_icon(eframe::icon_data::from_png_bytes(ICON).unwrap_or_default()).with_inner_size([1060., 730.]).with_min_inner_size([940., 560.]);
        self.place.map_or(v.clone(), |(r, max)| v.with_position(r.min).with_inner_size(r.size()).with_maximized(max))
    }
    fn dress(&mut self, ctx: &egui::Context) {
        ctx.set_fonts(fonts());
        ctx.add_plugin(rtl::Mirror::default());
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            for (k, size) in [(TextStyle::Small, 13.), (TextStyle::Body, 14.5), (TextStyle::Button, 14.5)] { s.text_styles.insert(k, FontId::proportional(size)); }
            s.interaction.selectable_labels = false; // so a card can be dragged by its text
            s.visuals.panel_fill = BG;
            s.visuals.window_fill = CARD;
            s.visuals.window_stroke = Stroke::new(1., EDGE);
            s.visuals.override_text_color = Some(TEXT);
            s.visuals.selection.bg_fill = Color32::from_rgb(92, 80, 180);
            s.visuals.slider_trailing_fill = true;
            s.visuals.extreme_bg_color = FIELD;
            for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.open] { w.corner_radius = CornerRadius::same(11); w.bg_stroke = Stroke::NONE; }
            s.visuals.widgets.hovered.weak_bg_fill = RAISED;
            s.visuals.widgets.active.weak_bg_fill = RAISED;
            s.visuals.widgets.open.weak_bg_fill = RAISED;
            s.visuals.window_corner_radius = CornerRadius::same(18);
            s.visuals.menu_corner_radius = CornerRadius::same(14);
            s.spacing.window_margin = 16.into();
            if !tray::animations() { s.animation_time = 0.; }
            s.visuals.widgets.inactive.weak_bg_fill = FIELD;
            s.visuals.widgets.inactive.bg_fill = FIELD;
            s.spacing.item_spacing = vec2(8., 8.);
            s.spacing.button_padding = vec2(12., 6.);
        });
        let i = eframe::icon_data::from_png_bytes(ICON).unwrap_or_default();
        self.logo = Some(ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba), egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }));
        self.go(self.page); // its lists may be old
    }
    /// The window goes away; the mic, the wires and a recording go on.
    fn undress(&mut self) {
        self.stop_testing();
        self.catch(None);
        self.alone = false;
        (self.adding, self.drag, self.rename, self.logo, self.minimized, self.editing) = (false, None, None, None, false, None);
        self.icons.clear();
        if self.engine.recording().is_some() && !tray::quitting() { tray::tell(t("Still recording"), t("Right-click this icon to stop and save.")); }
        else if !self.graph.told_tray && !tray::quitting() && tray::ready() { self.graph.told_tray = true; tray::tell(t("MicRouting is still working"), t("Your mic goes on. Click this icon to open the window, right-click it to quit.")); }
        self.dirty = None;
        let _ = self.graph.save(&self.file);
    }
    fn real_mic(&self) -> String { self.graph.mic().and_then(|s| match &s.kind { Kind::Mic { device } => Some(device.clone()), _ => None }).unwrap_or_default() }
    fn mic_in_use(&self) -> String { self.graph.mic().and_then(|m| self.engine.slot(m.id)).map(|s| s.device.lock().unwrap().clone()).unwrap_or_default() }
    fn mic_flag(&self, f: impl Fn(&crate::engine::Slot) -> bool) -> bool { self.graph.mic().and_then(|m| self.engine.slot(m.id)).is_some_and(f) }
    fn mic_guessed(&self) -> bool { self.mic_flag(|s| s.guessed.load(Relaxed)) }
    /// The mic is there, but Windows gives no sound from it.
    fn mic_blocked(&self) -> bool { self.mic_flag(|s| s.failed.load(Relaxed)) }
    /// With our virtual mic as the Windows default, "Automatic" could no longer tell the headset from a webcam.
    fn pin_mic(&mut self) { if self.graph.pin_mic(&self.mic_in_use()) { self.changed(); } }
    fn use_everywhere(&mut self, on: bool) {
        if on { self.pin_mic(); }
        self.graph.default_mic = on;
        self.engine.set_default_mic(on, self.real_mic());
        self.changed();
        if on && !self.real_mic().is_empty() { self.say(tr!("Every program now uses your virtual mic. Your real mic stays: {}.", self.real_mic())); }
    }
    pub fn finish(&mut self) {
        // With us gone the virtual mic is silent, so programs that use the default get the real mic back.
        let sh = &self.engine.shared;
        self.graph.default_mic = sh.is_default.load(Relaxed) || sh.is_default_for_calls.load(Relaxed);
        if self.graph.default_mic { if !self.mic_guessed() { self.pin_mic(); } let _ = self.engine.set_default_mic(false, self.real_mic()).join(); }
        // shortcut: only for programs that are open; one that is closed now stays silent until MicRouting runs again.
        // When the PC shuts down and we start with it again, they keep it: Discord may open its mic before we see it.
        let back = tray::pc_ends() && tray::starts_with_windows();
        let gone: Vec<_> = self.snap.apps.iter().filter(|a| !back && self.own_mics.get(&a.exe).is_some_and(|m| !m.1.is_empty())).map(|a| self.engine.own_mic(a.own.clone(), None)).collect();
        for t in gone { let _ = t.join(); }
        let _ = self.graph.save(&self.file);
        self.engine.stop_recording();
        tray::stop();
        crate::engine::close();
        if let Some(rx) = self.video.take() { let _ = rx.recv_timeout(Duration::from_secs(5)); } // or half a video stays behind
        tray::finished();
    }
    fn mic_state(&self) -> MicState {
        let Some(m) = self.graph.mic() else { return MicState::NotSent };
        if !self.engine.shared.cable.load(Relaxed) { MicState::NoCable }
        else if !self.snap.missing_out.is_empty() { MicState::RealMic } // our mute and our tests do not reach that program
        else if !m.on { if self.unmuted().is_some() { MicState::RealMic } else { MicState::Muted } }
        else if self.talking().is_some() { MicState::Private }
        else if !self.mic_live() { MicState::NoMic }
        else if self.engine.testing { MicState::Testing }
        else if self.graph.gain(m.id, Output::Discord) == 0. { MicState::NotSent }
        else { MicState::Sent }
    }
    /// A program that has the real mic open now, so the mute here does not reach it.
    fn unmuted(&self) -> Option<String> { self.snap.missing_out.first().cloned().or_else(|| self.on_real_mic("")) }
    /// A program people talk in, other than `but`, that has the real mic open, such as a call in WhatsApp.
    fn on_real_mic(&self, but: &str) -> Option<String> {
        let u = self.snap.mic_users.iter().find(|u| !u.cable && !same_file(&u.exe, but) && (listens(&u.exe) || is_browser(&u.exe) || self.graph.input(&u.exe).is_some()))?;
        Some(self.graph.input(&u.exe).map_or_else(|| crate::apps::nice_name(&u.exe), |i| i.name.clone()))
    }
    /// The program the user talks to alone right now.
    fn talking(&self) -> Option<String> { self.engine.apps.talking.lock().unwrap().clone() }
    /// Each program that hears the user gets its mic, once for each time it opens or the choice changes.
    fn give_own_mics(&mut self) {
        if self.graph.inputs.is_empty() { return; }
        // A mic that is gone now is given when it is back, not another one instead.
        let (snap, mic, sh) = (self.snap.clone(), if self.mic_live() { self.mic_in_use() } else { String::new() }, self.engine.shared.clone());
        // With the virtual mic as the default for all, nothing has to be set, and nothing stays behind in Windows. Friends'
        // programs get it all the same: a new headset can become the default, and then they would hear a private talk.
        let (cable, all) = (sh.cable.load(Relaxed), sh.is_default.load(Relaxed) && sh.is_default_for_calls.load(Relaxed));
        let before = self.graph.inputs.len();
        let (engine, given) = (&self.engine, &mut self.own_mics);
        self.graph.inputs.retain(|i| {
            // Off or not, it keeps the virtual mic: the usual one could be the real mic, which hears the user.
            let want = if i.gone || i.cable && all && !is_friends(&i.exe) { "" } else if i.cable { crate::engine::CABLE } else { &mic };
            if !i.gone && if i.cable { !cable } else { mic.is_empty() } { return true; }
            let mut open = false;
            for a in snap.apps.iter().filter(|a| same_file(&a.exe, &i.exe) && !a.own.is_empty()) {
                open = true;
                if given.get(&a.exe).is_some_and(|(pids, had)| had == want && a.own.iter().all(|p| pids.contains(p))) { continue; }
                given.insert(a.exe.clone(), (a.own.clone(), want.into()));
                engine.own_mic(a.own.clone(), Some(want.into()).filter(|m: &String| !m.is_empty()));
            }
            !(i.gone && open)
        });
        if self.graph.inputs.len() != before { self.changed(); }
    }
    fn effect_name(&self) -> String { t(&format!("{:?}", self.graph.effect)).into() }
    /// Each language by its own name, so everybody finds theirs.
    fn language_menu(&mut self, ui: &mut egui::Ui) {
        let now = lang::code(&self.graph.language);
        let name = |code: &str| lang::LANGS.iter().find(|l| l.0 == code).map_or("", |l| l.1);
        let mut pick = None;
        menu(ui, format!("{}  {}  {}", ph::TRANSLATE, name(now), ph::CARET_DOWN), |ui| for l in &lang::LANGS { if ui.selectable_label(l.0 == now, l.1).clicked() { pick = Some(l.0); ui.close(); } });
        let Some(code) = pick else { return };
        self.graph.language = code.into();
        lang::set(code);
        ui.ctx().set_fonts(fonts());
        self.changed();
    }
    fn mute_mic(&mut self) { for s in &mut self.graph.sources { if matches!(s.kind, Kind::Mic { .. }) { s.on = !s.on; } } self.changed(); }
    fn seen(&self) -> bool { self.logo.is_some() && !self.minimized }
    /// Tells the user something that happened by itself, wherever they are looking.
    fn notify(&mut self, title: &str, s: &str) { if self.seen() { self.say(format!("{title}. {s}")); } else { tray::tell(title, s); } }
    /// What must go on with the window minimised or gone. Runs at least once a second.
    pub fn background(&mut self) {
        self.snap = self.engine.apps.get();
        while let Some((what, i)) = tray::chosen() { match what {
            tray::Choice::StopRecording | tray::Choice::Record if self.engine.recording().is_some() => self.stop_record(),
            tray::Choice::StopRecording => {}
            tray::Choice::Record => self.start_record(),
            tray::Choice::SaveLast => { let ok = self.save_last(); if !ok { tray::missing(); } if self.graph.alerts { self.engine.beep(if ok { [780., 1040.] } else { [350., 350.] }); } }
            tray::Choice::StopSounds => self.engine.stop_sounds(),
            tray::Choice::NormalVoice => { self.graph.effect = Effect::Normal; self.changed(); }
            tray::Choice::Voice => { self.graph.effect = command::next_voice(self.graph.effect, i); self.changed(); }
            tray::Choice::Update => self.update(),
            // The falling tone means that nobody hears the user, so it is left out when that is not true.
            tray::Choice::Mute => { self.mute_mic(); let on = self.graph.mic().is_some_and(|m| m.on); if self.graph.alerts && self.graph.mic().is_some() && (on || self.unmuted().is_none()) { self.engine.beep(if on { [520., 780.] } else { [520., 350.] }); } }
            // The menu says which one it means, so choosing it twice changes nothing more.
            tray::Choice::MuteOn | tray::Choice::MuteOff => if self.graph.mic().is_some_and(|m| m.on == (what == tray::Choice::MuteOn)) { self.mute_mic(); },
            tray::Choice::Preset => match self.graph.presets.iter().find(|p| command::key(&p.name) == i).map(|p| p.name.clone()) { Some(n) => self.use_preset(&n), None => tray::missing() },
            tray::Choice::Sound => match command::find_sound(&self.graph.board().map_or(vec![], |b| soundboard::list(Path::new(b.1))), i) { Some(p) => self.engine.toggle_sound(p), None => tray::missing() },
        } }
        if self.engine.recording().is_some_and(|r| r.error.lock().unwrap().is_some()) { self.stop_record(); } // a full disk or an unplugged drive
        if let Some(p) = self.engine.broken_sound() { self.say(tr!("Could not play {}. Save it as MP3 and try again.", sounds::sound_name(&p))); }
        let sh = self.engine.shared.clone();
        if sh.is_default.load(Relaxed) && self.mic_live() {
            if !self.mic_guessed() { self.pin_mic(); }
            else if !self.guess_told { self.guess_told = true; self.notify(t("Check your mic"), &tr!("MicRouting uses {}. If that is the wrong one, choose yours in Settings.", self.mic_in_use())); }
        }
        // A dead mic is invisible to Discord: the virtual one stays there, silent.
        let using = self.mic_in_use();
        let wanted = self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Discord) > 0.);
        if self.mic_live() {
            if self.mic_told { self.notify(t("Your mic is back"), t("Friends hear you again.")); }
            else if !self.mic_name.is_empty() && self.mic_name != using && self.real_mic().is_empty() { self.notify(t("Your mic changed"), &tr!("Now using {}.", using)); }
            (self.mic_gone, self.mic_told, self.mic_name) = (None, false, using);
        } else if !wanted { (self.mic_gone, self.mic_told) = (None, false); }
        else {
            let since = *self.mic_gone.get_or_insert_with(Instant::now);
            // Bluetooth and USB mics can be late when Windows starts.
            if !self.mic_told && since.elapsed() > Duration::from_secs(if self.mic_name.is_empty() { 20 } else { 3 }) { self.mic_told = true; if self.mic_blocked() { self.notify(t("Your mic gives no sound"), t("Friends cannot hear you. MicRouting's Settings page shows what to check.")); } else { self.notify(t("Your mic is not connected"), t("Friends cannot hear you.")); } }
        }
        self.keep_late_friends();
        self.give_own_mics();
        // Muting here is easy to forget; Discord's own mute has its own sign.
        // So is a Discord that was turned off yesterday. Someone who talks to one program alone means to be unheard.
        let muted = self.graph.alerts && !self.engine.testing && self.talking().is_none() && (self.graph.mic().is_some_and(|m| !m.on) || self.graph.cut().is_some()) && !self.snap.listeners.is_empty();
        if self.talk.while_muted(muted, sh.spoken.load(Relaxed), Instant::now()) {
            self.engine.beep([350., 350.]);
            let title = self.graph.cut().filter(|_| self.graph.mic().is_some_and(|m| m.on)).map_or_else(|| t("You are muted").to_string(), |i| tr!("{} is off", i.name));
            self.notify(&title, &tr!("{} cannot hear you.", self.snap.listeners.join(t(" and "))));
        }
        update::RECORDING.store(self.engine.recording().is_some(), Relaxed);
        if self.graph.updates { update::regularly(); }
        let newer = if let update::State::Found(r) = update::state() { Some(r.version) } else { None };
        if let Some(v) = newer.as_ref().filter(|v| **v != self.graph.told_update) {
            self.graph.told_update = v.clone();
            self.dirty = Some(Instant::now());
            self.notify(&tr!("MicRouting {} is ready", v), if self.seen() { t("Click Update when you are not in a call.") } else { t("Right-click this icon and choose Update when you are not in a call.") });
        }
        if let Some(why) = update::failed() { self.notify(t("The update did not work"), &why); }
        let into = sh.pc_into_cable.load(Relaxed);
        if into && !self.into_told && !self.seen() { tray::tell(t("Friends hear all your PC's sound"), t("Click this icon to fix it.")); }
        self.into_told = into;
        let state = self.mic_state();
        let effect = self.graph.effect != Effect::Normal;
        let mut tip = vec![];
        if self.engine.recording().is_some() { tip.push(t("Recording").to_string()); }
        if effect { tip.push(tr!("{} voice", self.effect_name())); }
        if state != MicState::Sent { tip.push(state.text().into()); }
        tray::set(tray::State { tip: tip.join(", "), recording: self.engine.recording().is_some(), sounds: self.engine.any_sound(), effect: self.graph.effect, muted: self.graph.mic().map(|m| !m.on), real_mic: state == MicState::RealMic, private: state == MicState::Private, presets: self.graph.presets.iter().map(|p| p.name.clone()).collect(), preset: self.graph.preset.clone(), update: newer });
        if self.dirty.is_some_and(|d| d.elapsed() > Duration::from_millis(500)) {
            self.dirty = None;
            if let Err(e) = self.graph.save(&self.file) { self.say(tr!("Could not save settings: {}", e)); }
        }
    }
    /// The installer closes this copy, so nothing may be lost by that.
    fn update(&mut self) {
        if self.engine.recording().is_some() { self.notify(t("Stop the recording first"), t("Then update.")); return; }
        update::install(if self.seen() { "--open" } else { "--hidden" });
    }
    fn stop_testing(&mut self) { self.engine.preview_stop(); self.listen(false); if self.engine.testing { self.engine.testing = false; self.engine.sync(&self.graph); } }
    fn changed(&mut self) { self.engine.sync(&self.graph); self.dirty = Some(Instant::now()); }
    fn say(&mut self, s: impl Into<String>) { self.note = Some((s.into(), Instant::now())); }
    fn go(&mut self, p: Page) { self.page = p; self.part = 0; self.rename = None; if p == Page::Recorder { self.takes = recorder::takes(&self.rec_folder()); } if p == Page::Sounds { self.list_sounds(); } if p != Page::Voice { self.stop_testing(); } self.catch(None); }
    fn rec_folder(&self) -> PathBuf { if self.graph.recordings.is_empty() { self.music.clone() } else { self.graph.recordings.clone().into() } }
    fn list_sounds(&mut self) { self.sounds = self.graph.board().map_or(vec![], |b| soundboard::list(Path::new(b.1))); }
    fn pick(&mut self, what: Pick) { if self.picking.is_none() { self.picking = Some((what, pick::folder())); } }
    fn picked(&mut self) {
        let Some((what, rx)) = &self.picking else { return };
        let (what, got) = (*what, rx.try_recv());
        if got == Err(mpsc::TryRecvError::Empty) { return; }
        self.picking = None;
        let Ok(p) = got else { return };
        let p = p.to_string_lossy().into_owned();
        match what { Pick::Sounds => { self.graph.set_board(&p); self.list_sounds(); } Pick::Recordings => self.graph.recordings = p }
        self.changed();
    }
    fn listen(&mut self, on: bool) { if self.engine.listen != on { self.engine.listen = on; self.engine.sync(&self.graph); } }
    fn connect(&mut self, from: u32, to: Output) {
        match self.graph.connect(from, to) {
            Err(why) => self.say(why),
            Ok(()) => {
                self.changed();
                let browser = self.graph.source(from).is_some_and(|s| matches!(&s.kind, Kind::App { exe } if is_browser(exe)));
                if to == Output::Headphones && self.graph.board().is_none_or(|b| b.0 != from) { self.say(t("You will hear your own mic. Use headphones, not speakers.")); }
                else if browser && to == Output::Discord { self.say(t("Friends hear every tab of this browser. This switches off when MicRouting restarts.")); }
            }
        }
    }

    /// Reads every meter once per frame; levels fall smoothly after a peak.
    fn tick(&mut self, dt: f32) {
        let fall = 0.86f32.powf(dt.min(0.5) / 0.033);
        let take = |m: &crate::engine::F32| { let p = m.get(); m.set(0.); p };
        for s in &self.graph.sources {
            let p = self.engine.slot(s.id).map_or(0., |x| take(&x.peak)) * s.volume;
            let l = self.src_level.entry(s.id).or_default();
            *l = p.max(*l * fall);
        }
        self.phase = (self.phase + dt.min(0.2) * 60.) % ARROWS; // arrows run 60 points a second
        let sh = &self.engine.shared;
        for (l, m) in self.out_level.iter_mut().zip(&sh.out_peak) { *l = take(m).max(*l * fall); }
        for (l, m) in self.mic_level.iter_mut().zip([&sh.raw_peak, &sh.clean_peak]) { *l = m.get().max(*l * fall); }
        if self.out_level[2] > 0.001 { self.heard = Instant::now(); }
    }

    /// Double-click a name to change it. True when it changed.
    fn name(&mut self, ui: &mut egui::Ui, id: Id, name: &mut String, width: f32) -> bool {
        if let Some((_, text)) = self.rename.as_mut().filter(|r| r.0 == id) {
            let r = ui.add(TextEdit::singleline(text).desired_width(width).char_limit(40));
            r.request_focus();
            if ui.input(|i| i.key_pressed(Key::Escape)) { self.rename = None; }
            else if r.lost_focus() || r.clicked_elsewhere() || ui.input(|i| i.key_pressed(Key::Enter)) {
                let t = text.trim().to_string();
                self.rename = None;
                if !t.is_empty() && t != *name { *name = t; return true; }
            }
            return false;
        }
        let r = ui.add(Label::new(bold(t(name), 15.)).truncate().sense(Sense::click()));
        if r.on_hover_text(t("Double-click to rename")).double_clicked() { self.rename = Some((id, name.clone())); }
        false
    }

    /// The icon inside a program's own file, kept after the first read.
    fn texture(&mut self, ctx: &egui::Context, exe: &str) -> Option<TextureHandle> {
        if let Some(t) = self.icons.get(exe) { return t.clone(); }
        if self.icon_budget == 0 { ctx.request_repaint(); return None; } // a few per frame, so a long list never stutters
        self.icon_budget -= 1;
        let t = icons::load(exe).map(|px| ctx.load_texture(exe, egui::ColorImage::from_rgba_unmultiplied([icons::SIZE; 2], &px), egui::TextureOptions::LINEAR));
        self.icons.insert(exe.into(), t.clone());
        t
    }
    fn app_icon(&mut self, ui: &egui::Ui, r: Rect, exe: &str, on: bool) {
        // After an update the saved path is gone, so read the one that is running.
        let path = self.snap.apps.iter().find(|a| same_app(&a.exe, exe)).map_or(exe, |a| &a.exe).to_string();
        let mut t = self.texture(ui.ctx(), &path);
        // The sound player inside OpenDeck has no icon of its own.
        if t.is_none() && exe.to_lowercase().contains("opendeck") && let Some(a) = self.snap.apps.iter().find(|a| exe_name(&a.exe).eq_ignore_ascii_case("opendeck.exe")) { let p = a.exe.clone(); t = self.texture(ui.ctx(), &p); }
        match t {
            Some(t) => { ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), if on { Color32::WHITE } else { Color32::from_white_alpha(90) }); }
            None => glyph(ui, r, ph::APP_WINDOW, if on { TEXT } else { OFF }),
        }
    }
    fn source_icon(&mut self, ui: &egui::Ui, r: Rect, kind: &Kind, on: bool) {
        match kind { Kind::Mic { .. } => glyph(ui, r, ph::MICROPHONE, if on { ACCENT } else { OFF }), Kind::App { exe } => self.app_icon(ui, r, exe, on), Kind::Sounds { .. } => glyph(ui, r, ph::MUSIC_NOTES, if on { ACCENT } else { OFF }) }
    }

    /// Mic and headphones menus list what is plugged in at the moment they open.
    fn device_menu(&mut self, ui: &mut egui::Ui, mic: bool) {
        let mut now = if mic { self.graph.sources.iter().find_map(|s| match &s.kind { Kind::Mic { device } => Some(device.clone()), _ => None }).unwrap_or_default() } else { self.graph.headphones.clone() };
        let before = now.clone();
        let default = if mic { t("Automatic") } else { t("Windows default output") };
        let title = format!("{}  {}", if now.is_empty() { default.into() } else { short(&now, 40) }, ph::CARET_DOWN);
        let r = menu(ui, title, |ui| {
            if ui.selectable_label(now.is_empty(), default).clicked() { now.clear(); ui.close(); }
            for d in if mic { &self.mics } else { &self.phones } { if ui.selectable_label(now == *d, d).clicked() { now = d.clone(); ui.close(); } }
        });
        if r.clicked() { if mic { self.mics = device_names(wasapi::Direction::Capture); } else { self.phones = device_names(wasapi::Direction::Render); } }
        if now == before { return; }
        if mic { for s in &mut self.graph.sources { if let Kind::Mic { device } = &mut s.kind { *device = now.clone(); } } } else { self.graph.headphones = now; }
        self.changed();
    }
    fn output_name(&self, i: usize) -> String {
        let mine = self.graph.output_names[i].trim();
        if !mine.is_empty() { return mine.into(); }
        self.windows_name(i)
    }
    /// "MicRouting (VB-Audio Virtual Cable)" is named MicRouting, as in the Windows Sound window.
    fn windows_name(&self, i: usize) -> String { match i { 0 => { let n = self.cable_name(); n.split(" (").next().unwrap_or(&n).into() } 1 => t("My headphones").into(), _ => t("Recorder").into() } }
    fn cable_name(&self) -> String { let n = self.engine.shared.cable_name.lock().unwrap().clone(); if n.is_empty() { "CABLE Output".into() } else { n } }
    fn mic_live(&self) -> bool { self.graph.sources.iter().any(|s| matches!(s.kind, Kind::Mic { .. }) && self.engine.slot(s.id).is_some_and(|x| x.live.load(Relaxed))) }
    fn headphones_silent(&self) -> bool { (self.engine.listen || self.graph.sources.iter().any(|s| self.graph.gain(s.id, Output::Headphones) > 0.)) && !self.engine.shared.headphones_ok.load(Relaxed) }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| { ui.add_space(4.); if let Some(l) = &self.logo { ui.image((l.id(), Vec2::splat(28.))); } ui.label(bold("MicRouting", 16.)); });
        ui.add_space(16.);
        let rec = self.engine.recording().map(|r| clock(r.started.elapsed().as_secs()));
        let y = glide(ui, "page light", self.page as u8 as f32 * 44.);
        ui.painter().rect_filled(Rect::from_min_size(ui.cursor().min + vec2(0., y), vec2(ui.available_width(), 40.)), 12., PICKED);
        for (p, icon, name) in [(Page::Routing, ph::FLOW_ARROW, t("Routing")), (Page::Voice, ph::MICROPHONE, t("Voice")), (Page::Sounds, ph::MUSIC_NOTES, t("Soundboard")), (Page::Recorder, ph::RECORD, t("Recorder")), (Page::Settings, ph::GEAR_SIX, t("Settings"))] {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::click());
            let on = self.page == p;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            if !on && resp.hovered() { ui.painter().rect_filled(r, 12., CARD); }
            focus_ring(ui, &resp, r);
            let c = if on { ACCENT } else { DIM };
            ui.painter().text(r.left_center() + vec2(12., 0.), Align2::LEFT_CENTER, icon, FontId::proportional(19.), if p == Page::Recorder && rec.is_some() { RED } else { c });
            ui.painter().text(r.left_center() + vec2(42., 0.), Align2::LEFT_CENTER, name, if on { bold_font(14.5) } else { FontId::proportional(14.5) }, if on { TEXT } else { DIM });
            if let Some(t) = rec.as_ref().filter(|_| p == Page::Recorder) { ui.painter().text(r.right_center() - vec2(8., 0.), Align2::RIGHT_CENTER, t, FontId::proportional(13.), RED); }
            if p == Page::Voice && self.graph.effect != Effect::Normal { ui.painter().text(r.right_center() - vec2(8., 0.), Align2::RIGHT_CENTER, self.effect_name(), FontId::proportional(13.), ACCENT); }
            if resp.clicked() { self.go(p); }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            // Always in sight, so nobody has to go and look for an update.
            let version = match update::state() { update::State::Latest => tr!("{}  Up to date", update::NOW), update::State::Looking => tr!("{}  Checking...", update::NOW), _ => tr!("Version {}", update::NOW) };
            ui.spacing_mut().button_padding = vec2(2., 2.);
            if ui.add(Button::new(RichText::new(version).size(12.).color(OFF)).frame(false)).on_hover_text(t("About MicRouting and its updates")).clicked() { self.go(Page::Settings); self.part = 3; }
            ui.spacing_mut().button_padding = vec2(12., 6.);
            let state = self.mic_state();
            let (icon, c) = if state == MicState::Sent { (ph::CHECK_CIRCLE, DIM) } else if state == MicState::Private { (ph::LOCK_SIMPLE, GREEN) } else { (ph::WARNING, WARN) };
            ui.spacing_mut().button_padding.x = 2.;
            if ui.add(Button::new(RichText::new(format!("{icon} {}", state.text())).size(12.5).color(c)).frame(false)).clicked() { if matches!(state, MicState::NoCable | MicState::NoMic) { self.open_setup(); } else { self.go(Page::Routing); } }
            if let Some(on) = self.graph.mic().map(|m| m.on) {
                let b = Button::new(RichText::new(if on { tr!("{}  Mute my mic", ph::MICROPHONE) } else { tr!("{}  Unmute my mic", ph::MICROPHONE_SLASH) }).color(if on { TEXT } else { BG })).corner_radius(9);
                if ui.add_sized(vec2(ui.available_width(), 36.), if on { b } else { b.fill(WARN) }).on_hover_text(t("Silent in every program that uses the virtual mic, and in recordings. Muting in Discord mutes only Discord.")).clicked() { self.mute_mic(); }
            }
            self.update_button(ui);
        });
    }
}

impl App {
    /// Only there when there is something to install.
    fn update_button(&mut self, ui: &mut egui::Ui) {
        let (text, ready) = match update::state() {
            update::State::Found(r) => (tr!("{}  Update to {}", ph::ARROW_CIRCLE_DOWN, r.version), true),
            update::State::Loading(_, n) => (tr!("Downloading {} MB", n >> 20), false),
            update::State::Installing => (t("Installing").into(), false),
            _ => return,
        };
        ui.add_enabled_ui(ready, |ui| if ui.add_sized(vec2(ui.available_width().min(144.), 36.), primary(text).corner_radius(9)).on_hover_text(t("Installs by itself and opens again. Friends do not hear you for a few seconds.")).clicked() { self.update(); });
    }
}

/// One window on the app. The app itself stays when the window closes.
pub struct Window(Rc<RefCell<App>>);
impl Window { pub fn new(app: Rc<RefCell<App>>, ctx: &egui::Context) -> Self { app.borrow_mut().dress(ctx); Self(app) } }
impl eframe::App for Window {
    /// Runs also while minimised, when `ui` does not.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut app = self.0.borrow_mut();
        app.minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        if app.minimized { app.stop_testing(); ctx.request_repaint_after(Duration::from_millis(200)); } // a Stream Deck button should not wait a second
        if app.minimized || !ctx.input(|i| i.focused) { app.catch(None); } // the hotkeys must not stay off, and keys pressed elsewhere are none of our business
        app.background();
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) { self.0.borrow_mut().frame(ui); }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.0.borrow_mut().undress(); }
}
impl App {
    /// Installing VB-CABLE often makes it the Windows output. Never fixed by itself: speakers could echo.
    fn pc_warning(&mut self, ui: &mut egui::Ui) {
        if !self.engine.shared.pc_into_cable.load(Relaxed) { return; }
        egui::Frame::new().fill(CARD).stroke(Stroke::new(1.5, RED)).corner_radius(12).inner_margin(14.).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold(tr!("{}  Windows sends all your PC's sound to your friends", ph::WARNING), 16.).color(RED));
            ui.label(t("This often happens after installing VB-CABLE. Choose where you want to hear your PC."));
            self.fix_output(ui);
        });
        ui.add_space(10.);
    }
    fn fix_output(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        let r = menu(ui, format!("{}  {}  {}", ph::HEADPHONES, t("Choose my headphones"), ph::CARET_DOWN), |ui| for d in &self.phones { if ui.button(d).clicked() { pick = Some(d.clone()); ui.close(); } });
        if r.clicked() { self.phones = device_names(wasapi::Direction::Render); }
        if let Some(d) = pick { self.engine.set_default_output(d); }
        if self.engine.shared.output_failed.load(Relaxed) { ui.label(warn(t("Windows did not accept this. In Sound settings, choose your headphones as output."))); }
    }
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ctx.input(|i| { let v = i.viewport(); let max = v.maximized == Some(true); if v.minimized != Some(true) && let (Some(o), Some(n)) = (v.outer_rect, v.inner_rect) { self.place = Some((if max { self.place.map_or(Rect::from_min_size(o.min, vec2(1060., 730.)), |p| p.0) } else { Rect::from_min_size(o.min, n.size()) }, max)); } });
        self.snap = self.engine.apps.get();
        self.picked();
        self.video_ready();
        // Trying out a voice goes to nobody else; minimising the window ends the try.
        let testing = self.engine.listen || self.engine.preview() == crate::engine::Preview::Recording;
        if testing != self.engine.testing { self.engine.testing = testing; self.engine.sync(&self.graph); }
        self.icon_budget = 4;
        self.tick(ctx.input(|i| i.stable_dt));
        egui::Panel::left("nav").exact_size(168.).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(SIDE).inner_margin(12.)).show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(20.)).show(ui, |ui| { self.pc_warning(ui); match self.page {
            Page::Routing => self.routing(ui),
            Page::Voice => self.voice(ui),
            Page::Sounds => self.sounds_page(ui),
            Page::Recorder => self.recorder(ui),
            Page::Settings => self.settings(ui),
        } });
        // A dialog dims the page and keeps clicks off it.
        if self.adding || self.editing.is_some() || self.setup.is_some() {
            let all = ctx.viewport_rect();
            ui.painter().rect_filled(all, 0., Color32::from_black_alpha(150));
            ui.interact(all, Id::unique("dimmed"), Sense::click_and_drag());
        }
        if self.adding { self.add_window(&ctx); }
        self.preset_window(&ctx);
        self.setup_window(&ctx);
        if let Some((text, _)) = self.note.as_ref().filter(|n| n.1.elapsed() < Duration::from_secs(7)) {
            egui::Area::new(Id::unique("note")).anchor(Align2::CENTER_BOTTOM, vec2(84., -18.)).order(egui::Order::Foreground).interactable(false).show(&ctx, |ui| {
                egui::Frame::new().fill(PICKED).stroke(Stroke::new(1., ACCENT)).corner_radius(10).inner_margin(vec2(16., 10.)).show(ui, |ui| ui.add(Label::new(text.as_str()).extend()));
            });
        }
        // Draw only as often as something moves: slower behind a game, hardly at all when minimised.
        let (hidden, front) = ctx.input(|i| (i.viewport().minimized == Some(true), i.focused));
        let moving = self.src_level.values().chain(&self.out_level).any(|l| *l > 0.002);
        ctx.request_repaint_after(Duration::from_millis(if hidden { 1000 } else if !moving { 100 } else if front { 33 } else { 66 }));
    }
}

/// Windows' own font, read from this PC, with the icon font behind it.
/// A font of Windows, looked at where it is on the disk: the Chinese one alone would fill 20 MB. Kept for the whole run,
/// since a window can open again.
fn font_file(name: &str) -> Option<&'static [u8]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::{CloseHandle, HANDLE}, System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY}};
    static OPEN: std::sync::Mutex<Vec<(String, &'static [u8])>> = std::sync::Mutex::new(vec![]);
    let mut open = OPEN.lock().unwrap();
    if let Some(f) = open.iter().find(|f| f.0 == name) { return Some(f.1); }
    let file = fs::File::open(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("Fonts").join(name)).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    // SAFETY: the view is read-only, as long as the file, and never closed. Windows does not let a mapped file be cut short.
    let bytes: &'static [u8] = unsafe {
        let map = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(map); // the view keeps it
        if view.Value.is_null() { return None; }
        std::slice::from_raw_parts(view.Value.cast(), len)
    };
    open.push((name.into(), bytes));
    Some(bytes)
}
fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, file: &str, index: u32, weight: Option<f32>| {
        let Some(b) = font_file(file) else { return false };
        let mut d = FontData::from_static(b);
        d.index = index;
        if let Some(w) = weight { d.tweak.coords.push("wght", w); }
        f.font_data.insert(name.into(), d.into()).is_none()
    };
    // Letters of other languages come from the fonts below, whatever the language on screen: a program or a sound can be
    // named in any of them. Japanese and Chinese write some signs differently, so the one in use comes first.
    let (ja, rtl) = (lang::code_now() == "ja", lang::rtl());
    let mut plain = vec![("segoe", add("segoe", "segoeui.ttf", 0, None))];
    let mut strong = vec![("semibold", add("semibold", "seguisb.ttf", 0, None))];
    // Its look without Arabic letters. The words are then drawn one by one, which is what `rtl` counts on.
    if rtl {
        for (v, n, w) in [(&mut plain, "spaces", None), (&mut strong, "spaces bold", Some(600.))] { let ok = add(n, "SegUIVar.ttf", 0, w) || add(n, if w.is_some() { "trebucbd.ttf" } else { "trebuc.ttf" }, 0, None); v.insert(0, (n, ok)); }
    }
    let mut far = [("chinese", "msyh.ttc", 1), ("japanese", "YuGothM.ttc", 1), ("korean", "malgun.ttf", 0)];
    if ja { far.swap(0, 1); }
    let far: Vec<_> = far.into_iter().map(|(n, file, i)| (n, add(n, file, i, None))).collect();
    let own = f.families[&FontFamily::Proportional].clone();
    let list = |v: &[(&str, bool)]| v.iter().filter(|x| x.1).map(|x| x.0.to_string()).collect::<Vec<_>>();
    f.families.insert(FontFamily::Proportional, [list(&plain), own].concat());
    egui_phosphor::add_to_fonts(&mut f, egui_phosphor::Variant::Regular);
    f.families.get_mut(&FontFamily::Proportional).unwrap().extend(list(&far));
    f.families.insert(FontFamily::Name("bold".into()), [list(&strong), f.families[&FontFamily::Proportional].clone()].concat());
    f
}
fn bold_font(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
fn bold(s: impl Into<String>, size: f32) -> RichText { RichText::new(s).font(bold_font(size)) }
fn dim(s: impl Into<String>) -> RichText { RichText::new(s).small().color(DIM) }
fn warn(s: impl Into<String>) -> RichText { RichText::new(s).small().color(WARN) }
fn header(ui: &mut egui::Ui, title: &str, about: &str) {
    ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.; ui.label(bold(title, 22.)); ui.label(RichText::new(about).color(DIM)); });
    ui.add_space(12.);
}
fn primary(text: impl Into<String>) -> Button<'static> { Button::new(RichText::new(text).color(BG)).fill(ACCENT) }
/// A few choices side by side in one container. Gives the one that was clicked.
/// egui leaves 2 px around a line of a menu. The corners follow those of the menu: its 14 less its margin of 6.
fn menu_style(s: &mut egui::Style) {
    egui::containers::menu::menu_style(s);
    s.spacing.button_padding = vec2(10., 5.);
    s.spacing.item_spacing.y = 2.;
    let w = &mut s.visuals.widgets;
    for w in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] { w.corner_radius = CornerRadius::same(8); }
}
fn menu<R>(ui: &mut egui::Ui, label: impl Into<egui::WidgetText>, add: impl FnOnce(&mut egui::Ui) -> R) -> Response {
    let r = ui.button(label.into());
    egui::Popup::menu(&r).gap(4.).style(menu_style).show(add);
    r
}
fn segments(ui: &mut egui::Ui, items: &[(&str, &str, bool)]) -> Option<usize> {
    let mut hit = None;
    egui::Frame::new().fill(CARD).corner_radius(14).inner_margin(4.).show(ui, |ui| ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        for (i, (icon, name, on)) in items.iter().enumerate() {
            let b = Button::new(RichText::new(format!("{icon}  {name}")).color(if *on { BG } else { TEXT })).min_size(vec2(96., 34.)).corner_radius(11);
            let r = ui.add(b.fill(if *on { ACCENT } else { CARD }));
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, *on, *name));
            if r.clicked() && !on { hit = Some(i); }
        }
    }));
    hit
}
fn card(ui: &egui::Ui, r: Rect, on: bool, edge: Color32) { ui.painter().rect(r, CornerRadius::same(16), if on { CARD } else { CARD_OFF }, Stroke::new(1., edge), StrokeKind::Inside); }
fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new().fill(CARD).corner_radius(18).inner_margin(18.).show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }).inner
}
/// A child area at a fixed place, for cards laid out by hand.
fn at<R>(ui: &mut egui::Ui, r: Rect, salt: impl egui::AsIdSalt, layout: Layout, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(salt).layout(layout), add).inner
}
fn glyph(ui: &egui::Ui, r: Rect, icon: &str, c: Color32) {
    ui.painter().rect_filled(r, 9., FIELD);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(r.height() * 0.6), c);
}
/// Moves towards `to`, fast at first and softly at the end. At once when Windows is set to show no animations.
fn glide(ui: &egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, to: f32) -> f32 {
    let (id, dt) = (Id::unique(id), ui.input(|i| i.stable_dt).min(0.05));
    let from = ui.data(|d| d.get_temp::<f32>(id)).filter(|_| ui.style().animation_time > 0.).unwrap_or(to);
    let now = to + (from - to) * (-20. * dt).exp();
    let now = if (now - to).abs() < 0.5 { to } else { ui.ctx().request_repaint(); now };
    ui.data_mut(|d| d.insert_temp(id, now));
    now
}
/// One line of controls, all centred on each other.
fn row<R>(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::left_to_right(Align::Center), |ui| { ui.set_min_size(vec2(ui.available_width(), height)); add(ui) }).inner
}
/// The top of a dialog. True when it should close.
fn title(ui: &mut egui::Ui, text: &str) -> bool {
    row(ui, 32., |ui| {
        ui.label(bold(text, 18.));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Button::new(RichText::new(ph::X).size(17.).color(DIM)).frame_when_inactive(false)).on_hover_text(t("Close")).clicked()).inner
    })
}
/// What a list shows while there is nothing in it.
fn empty(ui: &mut egui::Ui, icon: &str, what: &str, about: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(28.);
        ui.label(RichText::new(icon).size(38.).color(OFF));
        ui.label(bold(what, 15.5));
        ui.label(dim(about));
        ui.add_space(16.);
    });
}
fn focus_ring(ui: &egui::Ui, resp: &Response, r: Rect) { if resp.has_focus() { ui.painter().rect_stroke(r.expand(2.), 10., Stroke::new(1.5, TEXT), StrokeKind::Outside); } }
fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(40., 22.), Sense::click());
    if resp.clicked() { *on = !*on; resp.mark_changed(); }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.1);
    ui.painter().rect_filled(r, 11., if *on { ACCENT } else { Color32::from_rgb(62, 62, 71) });
    ui.painter().circle_filled(pos2(egui::lerp(r.left() + 11. ..=r.right() - 11., t), r.center().y), 8., if *on { BG } else { DIM });
    focus_ring(ui, &resp, r);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// A thick bar from 0 to `max`, in whole percents. A mark shows 100% when it can go further.
fn slide(ui: &mut egui::Ui, v: &mut f32, max: f32, width: f32) -> Response { slide_from(ui, v, max, width, 0.) }
/// `zero` is where the coloured part starts.
fn slide_from(ui: &mut egui::Ui, v: &mut f32, max: f32, width: f32, zero: f32) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(width, 18.), Sense::click_and_drag());
    let mut to = *v;
    if let Some(p) = resp.interact_pointer_pos() { to = (p.x - r.left() - 9.) / (r.width() - 18.) * max; }
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        ui.input(|i| to += 0.05 * (i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32));
    }
    let to = (to.clamp(0., max) * 100.).round() / 100.;
    if (to - *v).abs() > 0.005 { *v = to; resp.mark_changed(); }
    resp.widget_info(|| egui::WidgetInfo::slider(true, (*v * 100.) as f64, ""));
    let x = |v: f32| r.left() + 9. + (r.width() - 18.) * v / max;
    // Follows the hand at once, but glides when a style or a preset moves it.
    if resp.dragged() || resp.clicked() { ui.data_mut(|d| d.insert_temp(Id::unique(resp.id), *v * 1000.)); }
    let v = glide(ui, resp.id, *v * 1000.) / 1000.;
    ui.painter().rect_filled(r, 9., FIELD);
    if v != zero { let (a, b) = (x(v.min(zero)) - 9., x(v.max(zero)) + 9.); ui.painter().rect_filled(Rect::from_min_max(pos2(a, r.min.y), pos2(b, r.max.y)), 9., ACCENT.gamma_multiply(if resp.hovered() || resp.dragged() { 0.95 } else { 0.8 })); }
    if zero > 0. { ui.painter().circle_filled(pos2(x(zero), r.center().y), 2., DIM); }
    if max > 1. { ui.painter().circle_filled(pos2(x(1.), r.center().y), 2., if v > 1.04 { BG } else { DIM }); }
    ui.painter().circle_filled(pos2(x(v), r.center().y), 6., TEXT);
    focus_ring(ui, &resp, r);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// -60 dB to 0 dB, left to right. Green, so it never looks like a bar you can move.
fn meter(ui: &mut egui::Ui, level: f32, on: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.), Sense::hover());
    ui.painter().rect_filled(r, 2.5, FIELD);
    let k = ((20. * level.max(1e-6).log10() + 60.) / 60.).clamp(0., 1.);
    if k > 0. { ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * k, 5.)), 2.5, if !on { OFF } else if level > 0.85 { WARN } else { GREEN }); }
}
fn short(s: &str, n: usize) -> String { if s.chars().count() <= n { s.into() } else { s.chars().take(n - 1).chain(['…']).collect() } }
fn clock(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
/// Opens a file, folder, web page or Windows settings page, always at the user's click.
fn open(what: impl AsRef<std::ffi::OsStr>) { let _ = std::process::Command::new("explorer.exe").arg(what).spawn(); }
fn stamp() -> String {
    // SAFETY: returns a plain struct by value.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton::Primary};
    struct Hand { ctx: egui::Context, app: App, t: f64, wide: f32 }
    impl Hand {
        fn frame(&mut self, events: Vec<Event>) {
            self.t += 0.02;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.wide, 730.))), time: Some(self.t), events, ..Default::default() };
            self.ctx.clone().run_ui(input, |ui| self.app.frame(ui)).textures_delta.clear();
        }
        fn click(&mut self, x: f32, y: f32) {
            let pos = pos2(x, y);
            let button = |pressed| Event::PointerButton { pos, button: Primary, pressed, modifiers: Modifiers::NONE };
            for e in [vec![], vec![Event::PointerMoved(pos)], vec![button(true)], vec![button(false)], vec![]] { self.frame(e); }
        }
    }
    #[test]
    fn talking_while_muted_is_told_once_and_a_cough_is_not_speech() {
        let (mut t, start) = (Talk::default(), Instant::now());
        let mut go = |muted, spoken, s: u64| t.while_muted(muted, spoken, start + Duration::from_secs(s));
        assert!(!go(false, 900, 0) && !go(true, 900, 1) && !go(true, 940, 2)); // a cough
        assert!(!go(true, 980, 6) && !go(true, 1020, 9)); // coughs far apart never add up
        assert!(!go(true, 1100, 11) && go(true, 1300, 12) && !go(true, 1900, 14));
        assert!(!go(false, 1900, 15) && !go(true, 1900, 16) && go(true, 2100, 18));
    }
    /// Starts the engine, which opens the virtual cable, so run by hand: cargo test -- --ignored a_dialog_keeps
    #[test]
    #[ignore]
    fn a_dialog_keeps_clicks_off_the_page_and_settings_has_its_parts() {
        let dir = std::env::temp_dir().join(format!("microuting-dialog-{}", std::process::id()));
        Graph { told_tray: true, ..Default::default() }.save(&dir.join("settings.json")).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(dir.join("settings.json"), dir.clone());
        app.dress(&ctx);
        app.setup = None;
        let mut h = Hand { ctx, app, t: 0., wide: 1060. };
        h.app.adding = true;
        h.click(80., 256.); // Settings in the sidebar, under the dimmed page
        assert!(h.app.page == Page::Routing && h.app.adding);
        h.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        h.frame(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
        assert!(!h.app.adding);
        h.click(80., 256.);
        for (x, part) in [(340., 1), (440., 2), (540., 3), (240., 0)] { h.click(x, 112.); assert_eq!(h.app.part, part); }
        h.click(340., 112.);
        h.app.go(Page::Settings); // from a card in Routing: devices and the steps are in the first part
        assert_eq!(h.app.part, 0);
    }
    /// Starts the engine, which opens the virtual cable, so run by hand: cargo test -- --ignored wires_are_pulled
    #[test]
    #[ignore]
    fn wires_are_pulled_from_either_end_into_programs() {
        use routing::Spot;
        let dir = std::env::temp_dir().join(format!("microuting-wires-{}", std::process::id()));
        let mut g = Graph { told_tray: true, ..Default::default() };
        let (claude, discord) = (r"C:\none\claude.exe", r"C:\none\Discord.exe");
        let p = g.add_app(r"C:\none\player.exe", "Player");
        g.hear(claude, "Claude", true).unwrap();
        g.hear(discord, "Discord", true).unwrap();
        for (s, p) in g.sources.iter_mut().zip([[0., 0.], [0., 200.]]) { s.pos = Some(p); }
        for (i, p) in g.inputs.iter_mut().zip([[800., 200.], [800., 350.]]) { i.pos = Some(p); }
        (g.output_pos[0], g.output_pos[1]) = (Some([400., 0.]), Some([400., 350.]));
        g.save(&dir.join("settings.json")).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(dir.join("settings.json"), dir.clone());
        app.dress(&ctx);
        app.setup = None;
        let mut h = Hand { ctx, app, t: 0., wide: 1600. };
        h.frame(vec![]);
        // Where a card, or the switch on a wire, is now.
        let card = |h: &Hand, s: Spot| h.ctx.read_response(Id::unique(("card", s.id()))).unwrap().rect;
        let knob = |h: &Hand, a: Spot, b: Spot| h.ctx.read_response(Id::unique(("wire", a.id(), b.id()))).unwrap().rect.center();
        let gives = |r: Rect| pos2(r.right(), r.center().y + 3.5);
        let takes = |r: Rect| pos2(r.left(), r.center().y + 3.5);
        let pull = |h: &mut Hand, a: Pos2, b: Pos2| {
            let button = |pos, pressed| Event::PointerButton { pos, button: Primary, pressed, modifiers: Modifiers::NONE };
            for e in [vec![], vec![Event::PointerMoved(a)], vec![button(a, true)], vec![Event::PointerMoved(a.lerp(b, 0.5))], vec![Event::PointerMoved(b)], vec![button(b, false)], vec![]] { h.frame(e); }
        };
        let got = |h: &Hand, exe: &str| h.app.graph.input(exe).map(|i| (i.on, i.cable)).unwrap();
        let (mic, player, main, ears, friends) = (Spot::Source(1), Spot::Source(p), Spot::Out(0), Spot::ear(claude), Spot::ear(discord));
        let at = |h: &Hand, s: Spot| card(h, s);
        let (a, b) = (gives(at(&h, mic)), at(&h, ears).center());
        pull(&mut h, a, b); // anywhere on the card
        assert_eq!(got(&h, claude), (true, false));
        let (a, b) = (gives(at(&h, main)), takes(at(&h, ears)));
        pull(&mut h, a, b);
        assert_eq!(got(&h, claude), (true, true));
        let (a, b) = (takes(at(&h, ears)), gives(at(&h, mic)));
        pull(&mut h, a, b); // from its other end
        assert_eq!(got(&h, claude), (true, false));
        let (a, b) = (gives(at(&h, mic)), takes(at(&h, friends)));
        pull(&mut h, a, b);
        assert_eq!(got(&h, discord), (true, true), "a private talk must not go to friends too");
        assert!(h.app.note.as_ref().is_some_and(|n| n.0.starts_with("Your friends are there")));
        // One program straight into another cannot work.
        let (a, b) = (gives(at(&h, player)), at(&h, ears).center());
        pull(&mut h, a, b);
        assert!(h.app.graph.wires.iter().all(|w| w.from == 1) && h.app.note.as_ref().is_some_and(|n| n.0.starts_with("Send it to the virtual mic")));
        let (a, b) = (gives(at(&h, player)), at(&h, main).center());
        pull(&mut h, a, b);
        assert_eq!(h.app.graph.gain(p, Output::Discord), 1.);
        // A wire held back by its card says so and stays on.
        h.app.graph.sources[1].on = false;
        let k = knob(&h, player, main);
        h.click(k.x, k.y);
        assert!(h.app.graph.wires.iter().any(|w| w.from == p && w.on) && h.app.note.as_ref().is_some_and(|n| n.0.starts_with("Player is off.")));
        h.app.graph.sources[1].on = true;
        h.click(k.x, k.y);
        assert!(h.app.graph.wires.iter().any(|w| w.from == p && !w.on));
        // One switch on the card says who else hears; its wire has none, since nothing can make Claude deaf.
        assert!(h.ctx.read_response(Id::unique(("wire", mic.id(), ears.id()))).is_none());
        for private in [false, true] {
            let c = at(&h, ears);
            h.click(c.left() + 34., c.bottom() - 21.);
            assert_eq!((got(&h, claude), h.app.engine.apps.private.lock().unwrap().len()), ((true, !private), private as usize));
        }
        // The wire to Discord goes off and on, and so does the switch on its card.
        let k = knob(&h, main, friends);
        let c = at(&h, friends);
        for (x, y) in [(k.x, k.y), (c.left() + 34., c.bottom() - 21.)] {
            h.click(x, y);
            assert_eq!((got(&h, discord), h.app.graph.gain(1, Output::Discord)), ((false, true), 0.));
            assert!(h.app.note.as_ref().is_some_and(|n| n.0.starts_with("Discord hears nothing now")));
            h.click(x, y);
            assert_eq!((got(&h, discord), h.app.graph.gain(1, Output::Discord)), ((true, true), 1.));
        }
    }
    /// Starts the engine, which opens the virtual cable, so run by hand: cargo test -- --ignored presets_switch
    #[test]
    #[ignore]
    fn presets_switch_save_rename_and_undo() {
        let dir = std::env::temp_dir().join(format!("microuting-presets-{}", std::process::id()));
        let mut g = Graph { sources: vec![], wires: vec![], told_tray: true, ..Default::default() };
        let id = g.add_app(r"C:\none\player.exe", "Player");
        g.save(&dir.join("settings.json")).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::new(dir.join("settings.json"), dir.clone());
        app.dress(&ctx);
        let mut h = Hand { ctx, app, t: 0., wide: 1060. };
        h.frame(vec![]);
        let volume = |h: &Hand| h.app.graph.source(id).unwrap().volume;
        let make = |h: &mut Hand, name: &str| {
            h.app.editing = Some(presets::Edit { was: None, name: String::new(), icon: "music".into() });
            h.frame(vec![]);
            h.frame(vec![]);
            h.frame(vec![Event::Text(name.into())]);
            h.frame(vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
            h.frame(vec![]);
        };
        make(&mut h, "One");
        assert_eq!((h.app.graph.presets.len(), h.app.graph.preset.as_str()), (1, "One"));
        h.app.graph.sources[0].volume = 0.3;
        make(&mut h, "one"); // the same name in small letters is refused
        assert_eq!(h.app.graph.presets.len(), 1);
        h.app.editing = None;
        make(&mut h, "Two");
        assert_eq!((h.app.graph.presets.len(), volume(&h)), (2, 0.3));
        h.click(240., 118.); // the first preset
        assert_eq!((h.app.graph.preset.as_str(), volume(&h), h.app.back.len()), ("One", 1., 0));
        h.app.graph.sources[0].volume = 0.6; // a change nobody saved
        h.app.use_preset("Two");
        h.app.use_preset("Two"); // a double click must not lose it
        assert_eq!((volume(&h), h.app.back.len()), (0.3, 1));
        h.app.undo();
        assert_eq!((h.app.graph.preset.as_str(), volume(&h)), ("One", 0.6));
        // A deleted preset comes back even after a switch, and brings no wire or volume with it.
        h.app.delete_preset("One");
        h.app.use_preset("Two");
        h.app.graph.sources[0].volume = 0.7;
        h.app.undo();
        assert_eq!((h.app.graph.preset.as_str(), volume(&h)), ("", 0.6));
        h.app.graph.sources[0].volume = 0.7;
        h.app.undo();
        assert_eq!((h.app.graph.preset.as_str(), h.app.graph.presets[0].name.as_str(), volume(&h)), ("One", "One", 0.7));
        // Saving over a preset can be undone too; what is heard now stays.
        h.app.save_as("One");
        h.app.undo();
        assert_eq!((h.app.graph.presets[0].sources[0].volume, volume(&h)), (1., 0.7));
        // After a switch and a new name, that undo mends the saved preset and leaves the one in use alone.
        h.app.save_as("One");
        h.app.use_preset("Two");
        h.app.finish_edit(presets::Edit { was: Some("One".into()), name: "Uno".into(), icon: "star".into() });
        h.app.undo();
        let p = &h.app.graph.presets[0];
        assert_eq!((h.app.graph.preset.as_str(), volume(&h), p.name.as_str(), p.icon.as_str(), p.sources[0].volume), ("Two", 0.3, "Uno", "star", 1.));
        h.app.delete_preset("Uno");
        make(&mut h, "uno");
        h.app.undo();
        assert_eq!(h.app.graph.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Uno 2", "Two", "uno"]);
        h.app.delete_preset("uno");
        h.app.back.clear();
        h.app.finish_edit(presets::Edit { was: Some("Uno 2".into()), name: "One".into(), icon: "music".into() });
        h.app.use_preset("One");
        let rename = |to: &str| presets::Edit { was: Some("One".into()), name: to.into(), icon: "game".into() };
        h.app.finish_edit(rename("two"));
        assert!(h.app.editing.take().is_some(), "a name that is taken is refused");
        h.app.finish_edit(rename(" Ga&me "));
        assert_eq!(h.app.graph.presets[0].icon, "game");
        assert_eq!((h.app.graph.preset.as_str(), h.app.graph.presets[0].name.as_str()), ("Game", "Game"));
        h.app.graph.preset = "Two".into();
        h.app.graph.one_click = false;
        h.click(240., 118.); // now a click only picks
        assert_eq!((h.app.graph.preset.as_str(), h.app.picked_preset.as_str()), ("Two", "Game"));
        // A private talk that only the preset started goes away with it.
        h.app.graph.hear(r"C:\none\claude.exe", "Claude", false).unwrap();
        h.app.save_as("Work");
        h.app.graph.unhear("claude.exe");
        h.app.graph.preset.clear();
        h.app.use_preset("Work");
        assert!(h.app.graph.input("claude.exe").is_some_and(|i| !i.cable));
        h.app.undo();
        assert!(h.app.graph.input("claude.exe").is_none());
    }
    /// Opens the virtual cable and sends silence, so run by hand: cargo test -- --ignored a_recording_goes_on
    #[test]
    #[ignore]
    fn every_page_opens_and_a_recording_goes_on_without_a_window() {
        let dir = std::env::temp_dir().join(format!("microuting-ui-{}", std::process::id()));
        let (sounds, rec) = (dir.join("sounds"), dir.join("rec"));
        fs::create_dir_all(&sounds).unwrap();
        let mut w = hound::WavWriter::create(sounds.join("a.wav"), hound::WavSpec { channels: 1, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int }).unwrap();
        for i in 0..44100 * 2 { w.write_sample(((i as f32 * 300. * std::f32::consts::TAU / 44100.).sin() * 9000.) as i16).unwrap(); }
        w.finalize().unwrap();
        let mut g = Graph { sources: vec![], wires: vec![], recordings: rec.to_string_lossy().into(), quality: Quality::High, told_tray: true, ..Default::default() };
        g.set_board(&sounds.to_string_lossy());
        for w in &mut g.wires { w.on = false; } // nothing reaches friends or the headphones
        g.wires.push(crate::graph::Wire { from: 1, to: Output::Recorder, on: true });
        g.save(&dir.join("settings.json")).unwrap();
        let _ = wasapi::initialize_mta().ok();
        let ctx = egui::Context::default();
        let mut app = App::new(dir.join("settings.json"), dir.clone());
        app.dress(&ctx);
        let mut h = Hand { ctx, app, t: 0., wide: 1060. };
        for (y, p) in [(124., Page::Voice), (168., Page::Sounds), (256., Page::Settings), (80., Page::Routing), (212., Page::Recorder)] { h.click(80., y); assert!(h.app.page == p, "sidebar at {y}"); }
        h.click(396., 206.);
        assert!(h.app.engine.recording().is_some());
        h.click(80., 168.);
        h.click(288., 242.);
        assert!(h.app.engine.sound_playing(&sounds.join("a.wav")));
        std::thread::sleep(Duration::from_millis(700));
        h.app.undress(); // the window closes in the middle of the sound
        std::thread::sleep(Duration::from_millis(2300));
        h.ctx = egui::Context::default();
        h.app.dress(&h.ctx.clone());
        assert!(!h.app.engine.sound_playing(&sounds.join("a.wav")));
        h.click(80., 212.);
        h.click(396., 206.);
        assert!(h.app.engine.recording().is_none() && h.app.takes.len() == 1);
        let mut w = hound::WavReader::open(&h.app.takes[0].path).unwrap();
        let x: Vec<f32> = w.samples::<i32>().step_by(2).map(|v| v.unwrap() as f32 / 8_388_608.).collect();
        let (first, last) = (x.iter().position(|v| v.abs() > 0.01).unwrap(), x.iter().rposition(|v| v.abs() > 0.01).unwrap());
        let step = x[..last - 4].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        println!("recorded {:.2} s, sound from {:.2} to {:.2} s, biggest step {step:.4}", x.len() as f32 / 48000., first as f32 / 48000., last as f32 / 48000.);
        assert!((last - first).abs_diff(96000) < 100 && step < 0.02, "the sound was cut or clicked");
    }
}
