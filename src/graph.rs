//! What is connected to what. The window edits this; the engine follows it.
use crate::{dsp::CleanSettings, fx::Effect};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Output { Discord, Headphones, Recorder }
pub const OUTPUTS: [Output; 3] = [Output::Discord, Output::Headphones, Output::Recorder];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Device name; empty means the Windows default mic.
    Mic { device: String },
    /// Full path of the program.
    App { exe: String },
    /// The soundboard: every sound played from this folder.
    Sounds { folder: String },
}
/// How recordings are stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality { Small, #[default] Standard, High }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source { pub id: u32, pub kind: Kind, pub name: String, pub on: bool, pub volume: f32,
    /// Where the card was dragged to; none means laid out for the user.
    #[serde(default)] pub pos: Option<[f32; 2]> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire { pub from: u32, pub to: Output, pub on: bool }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    pub sources: Vec<Source>,
    pub wires: Vec<Wire>,
    /// Names the user gave; empty means the name Windows shows.
    pub output_names: [String; 3],
    pub output_pos: [Option<[f32; 2]>; 3],
    /// Headphones device name; empty means the Windows default output.
    pub headphones: String,
    pub clean: CleanSettings,
    /// Never saved: nobody wants to join tomorrow's call as a robot by accident.
    #[serde(skip)] pub effect: Effect,
    /// Where recordings go; empty means Music\MicRouting.
    pub recordings: String,
    /// Our virtual mic was the Windows default when we last ran, so take that place again.
    pub default_mic: bool,
    pub quality: Quality,
    /// The note about living beside the clock was shown.
    pub told_tray: bool,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            sources: vec![Source { id: 1, kind: Kind::Mic { device: String::new() }, name: "Microphone".into(), on: true, volume: 1., pos: None }],
            wires: vec![Wire { from: 1, to: Output::Discord, on: true }],
            output_names: Default::default(),
            output_pos: [None; 3],
            headphones: String::new(),
            clean: CleanSettings::default(),
            effect: Effect::Normal,
            recordings: String::new(),
            default_mic: false,
            quality: Quality::Standard,
            told_tray: false,
        }
    }
}

pub fn exe_name(exe: &str) -> &str { exe.rsplit(['\\', '/']).next().unwrap_or(exe) }
/// Same program, even after an update that renames its version folder (Discord, Store apps).
/// A bare file name is not enough: another program's `player.exe` must never reach friends.
pub fn same_app(a: &str, b: &str) -> bool {
    let stable = |p: &str| p.to_lowercase().split(['\\', '/']).map(|part| {
        let version = part.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit());
        if version { part.replace(|c: char| c == '.' || c.is_ascii_digit(), "") } else { part.into() }
    }).collect::<Vec<_>>();
    a.eq_ignore_ascii_case(b) || (exe_name(a).eq_ignore_ascii_case(exe_name(b)) && stable(a) == stable(b))
}
/// Programs whose sound is your friends' voices.
pub fn is_voice_app(exe: &str) -> bool {
    let n = exe_name(exe).to_lowercase();
    ["discord", "teamspeak", "ts3client", "zoom", "ms-teams", "teams", "skype", "telegram", "whatsapp", "mumble", "signal", "vesktop", "legcord", "slack", "webex", "viber", "element.exe", "microuting"].iter().any(|v| n.starts_with(v))
}

/// One browser card carries every tab.
pub fn is_browser(exe: &str) -> bool { ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe"].iter().any(|b| exe_name(exe).eq_ignore_ascii_case(b)) }

impl Graph {
    pub fn source(&self, id: u32) -> Option<&Source> { self.sources.iter().find(|s| s.id == id) }
    pub fn add_app(&mut self, exe: &str, name: &str) -> u32 {
        if let Some(s) = self.sources.iter().find(|s| matches!(&s.kind, Kind::App { exe: e } if same_app(e, exe))) { return s.id; }
        self.add(Kind::App { exe: exe.into() }, name)
    }
    fn add(&mut self, kind: Kind, name: &str) -> u32 {
        let id = self.sources.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.sources.push(Source { id, kind, name: name.into(), on: true, volume: 1., pos: None });
        id
    }
    /// The soundboard's card, if a folder was chosen.
    pub fn board(&self) -> Option<(u32, &str)> { self.sources.iter().find_map(|s| match &s.kind { Kind::Sounds { folder } => Some((s.id, folder.as_str())), _ => None }) }
    /// Friends and the user both hear a new soundboard; a new folder keeps the wires.
    pub fn set_board(&mut self, to: &str) {
        for s in &mut self.sources { if let Kind::Sounds { folder } = &mut s.kind { *folder = to.into(); return; } }
        let id = self.add(Kind::Sounds { folder: to.into() }, "Soundboard");
        self.wires.extend([Output::Discord, Output::Headphones].map(|to| Wire { from: id, to, on: true }));
    }
    pub fn remove(&mut self, id: u32) {
        self.sources.retain(|s| s.id != id);
        self.wires.retain(|w| w.from != id);
    }
    /// Why this wire is not allowed, if it is not.
    pub fn refusal(&self, from: u32, to: Output) -> Option<&'static str> {
        match (&self.source(from)?.kind, to) {
            (Kind::App { exe }, Output::Discord) if is_voice_app(exe) => Some("Your friends would hear themselves."),
            (Kind::App { .. }, Output::Headphones) => Some("You already hear this app."),
            _ => None,
        }
    }
    pub fn connect(&mut self, from: u32, to: Output) -> Result<(), &'static str> {
        if self.source(from).is_none() { return Err("This source is gone."); }
        if let Some(why) = self.refusal(from, to) { return Err(why); }
        match self.wires.iter_mut().find(|w| w.from == from && w.to == to) {
            Some(w) => w.on = true,
            None => self.wires.push(Wire { from, to, on: true }),
        }
        Ok(())
    }
    pub fn mic(&self) -> Option<&Source> { self.sources.iter().find(|s| matches!(s.kind, Kind::Mic { .. })) }
    /// Turns "Automatic" into the mic in use, so it stays the same one. True when it changed.
    pub fn pin_mic(&mut self, using: &str) -> bool {
        for s in &mut self.sources { if let Kind::Mic { device } = &mut s.kind && device.is_empty() && !using.is_empty() { *device = using.into(); return true; } }
        false
    }
    /// A song shared yesterday must not mean that friends hear every tab today.
    fn rest_browsers(mut self) -> Self {
        let Self { wires, sources, .. } = &mut self;
        for w in wires { if w.to == Output::Discord && sources.iter().any(|s| s.id == w.from && matches!(&s.kind, Kind::App { exe } if is_browser(exe))) { w.on = false; } }
        self
    }
    /// Loudness of a source in an output. Sound passes only if both the source and the wire are on.
    pub fn gain(&self, id: u32, to: Output) -> f32 {
        let wired = self.wires.iter().any(|w| w.from == id && w.to == to && w.on);
        self.source(id).filter(|s| s.on && wired).map_or(0., |s| s.volume)
    }
    /// A hand-edited or old file may hold wires the rules refuse, or odd numbers.
    fn tidy(mut self) -> Self {
        let mut wires = std::mem::take(&mut self.wires);
        wires.retain(|w| self.source(w.from).is_some() && self.refusal(w.from, w.to).is_none());
        self.wires = wires;
        for s in &mut self.sources { s.volume = if s.volume.is_finite() { s.volume.clamp(0., 2.) } else { 1. }; }
        for (n, old) in self.output_names.iter_mut().zip(["Discord mic", "Headphones", "Recorder"]) { if n == old { n.clear(); } } // saved by 0.1.0 as if chosen
        let ok = |p: [f32; 2]| p.iter().all(|v| (0. ..=4000.).contains(v));
        for p in self.sources.iter_mut().map(|s| &mut s.pos).chain(&mut self.output_pos) { *p = p.filter(|p| ok(*p)); }
        let c = &mut self.clean;
        for v in [&mut c.noise, &mut c.breath, &mut c.rumble, &mut c.echo, &mut c.even] { *v = if v.is_finite() { v.clamp(0., 1.) } else { 0. }; }
        self
    }
    /// A missing file gives defaults; a damaged one is kept beside it as `.bad`.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read(path) else { return Self::default() };
        serde_json::from_slice::<Self>(&text).map(|g| g.tidy().rest_browsers()).unwrap_or_else(|_| {
            let _ = fs::rename(path, path.with_extension("json.bad"));
            Self::default()
        })
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(d) = path.parent() { fs::create_dir_all(d)?; }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(n: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("microuting-test-{}-{n}", std::process::id())) }
    #[test]
    fn sound_needs_source_and_wire_on() {
        let mut g = Graph::default();
        assert_eq!(g.gain(1, Output::Discord), 1.);
        assert_eq!(g.gain(1, Output::Headphones), 0.);
        g.wires[0].on = false;
        assert_eq!(g.gain(1, Output::Discord), 0.);
        g.wires[0].on = true;
        g.sources[0].on = false;
        assert_eq!(g.gain(1, Output::Discord), 0.);
    }
    #[test]
    fn an_updated_app_is_still_the_same_app() {
        assert!(same_app(r"C:\L\Discord\app-1.0.9275\Discord.exe", r"c:\l\Discord\app-1.0.9300\Discord.exe"));
        assert!(!same_app(r"C:\a\player.exe", r"C:\b\player.exe"));
        assert!(!same_app(r"C:\L\app-1.0.1\Discord.exe", r"C:\L\app-1.0.1\Update.exe"));
    }
    #[test]
    fn unsafe_wires_are_refused() {
        let mut g = Graph::default();
        let d = g.add_app(r"C:\x\Discord.exe", "Discord");
        let p = g.add_app(r"C:\x\player.exe", "Sounds");
        assert_eq!(g.connect(d, Output::Discord), Err("Your friends would hear themselves."));
        assert_eq!(g.connect(p, Output::Headphones), Err("You already hear this app."));
        assert_eq!(g.connect(d, Output::Recorder), Ok(()));
        assert_eq!(g.connect(p, Output::Discord), Ok(()));
        assert_eq!(g.connect(p, Output::Discord), Ok(()));
        assert_eq!(g.wires.len(), 3);
        assert_eq!(g.add_app(r"c:\X\PLAYER.exe", "again"), p);
        g.remove(p);
        assert_eq!(g.wires.len(), 2);
    }
    #[test]
    fn settings_survive_and_bad_files_are_kept() {
        let f = dir("a").join("settings.json");
        let mut g = Graph::default();
        g.add_app("a.exe", "A");
        g.save(&f).unwrap();
        g.set_board("C:/sounds");
        g.set_board("C:/other");
        g.save(&f).unwrap();
        assert_eq!(Graph::load(&f), g);
        let id = g.board().unwrap().0;
        assert_eq!((g.board().unwrap().1, g.gain(id, Output::Discord), g.gain(id, Output::Headphones)), ("C:/other", 1., 1.));
        fs::write(&f, "{ nope").unwrap();
        assert_eq!(Graph::load(&f), Graph::default());
        assert!(f.with_extension("json.bad").exists());
    }
    #[test]
    fn a_browser_rests_after_a_restart_and_a_mic_is_pinned_once() {
        let f = dir("c").join("settings.json");
        let mut g = Graph::default();
        let (c, p) = (g.add_app(r"C:\x\chrome.exe", "Chrome"), g.add_app(r"C:\x\player.exe", "Sounds"));
        for (id, to) in [(c, Output::Discord), (c, Output::Recorder), (p, Output::Discord)] { g.connect(id, to).unwrap(); }
        g.save(&f).unwrap();
        let mut g = Graph::load(&f);
        assert_eq!([g.gain(c, Output::Discord), g.gain(c, Output::Recorder), g.gain(p, Output::Discord)], [0., 1., 1.]);
        assert!(!g.pin_mic("") && g.pin_mic("Headset") && !g.pin_mic("Webcam"));
        assert_eq!(g.mic().unwrap().kind, Kind::Mic { device: "Headset".into() });
    }
    #[test]
    fn a_file_cannot_bring_back_an_unsafe_wire() {
        let f = dir("b").join("settings.json");
        let mut g = Graph::default();
        let d = g.add_app("Discord.exe", "Discord");
        g.wires.push(Wire { from: d, to: Output::Discord, on: true });
        g.wires.push(Wire { from: 99, to: Output::Discord, on: true });
        g.sources[0].volume = 50.;
        g.sources[0].pos = Some([-9e9, 5.]);
        g.output_pos[1] = Some([700., 20.]);
        g.save(&f).unwrap();
        let g = Graph::load(&f);
        assert_eq!((g.wires.len(), g.sources[0].volume), (1, 2.));
        assert_eq!((g.sources[0].pos, g.output_pos[1]), (None, Some([700., 20.]))); // a card can never be lost off the map
    }
}
