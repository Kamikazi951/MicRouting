//! What is connected to what. The window edits this; the engine follows it.
use crate::{dsp::CleanSettings, fx::Effect, lang::t};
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
    #[serde(default)] pub pos: Option<[f32; 2]>,
    /// Friends hear it more quietly while the user talks.
    #[serde(default)] pub duck: bool }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire { pub from: u32, pub to: Output, pub on: bool }
/// A key that works everywhere, also inside a game. `does` is what a Stream Deck button would send, such as `--mute`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hotkey { pub does: String, /** Windows' own numbers: Alt 1, Ctrl 2, Shift 4, Windows 8. */ pub mods: u32, pub key: u32 }

/// A saved setup: who is wired where, how loud, and how the mic sounds. Devices, names and places on the map are shared by all presets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset { pub name: String,
    /// One of the names in `ui::presets::ICONS`; anything else shows the first. The deck plugin reads it from the saved file.
    #[serde(default)] pub icon: String,
    pub sources: Vec<Source>, pub wires: Vec<Wire>, pub clean: CleanSettings, pub effect: Effect,
    #[serde(default)] pub inputs: Vec<Input> }

/// A program that hears the user, from one mic at a time. From the virtual mic (`cable`) it hears what friends hear.
/// From the real mic the talk is private: friends do not hear the user while it listens. Only friends can be off, see
/// `Graph::cut`: no other program can be made deaf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input { pub exe: String, #[serde(default)] pub name: String, pub on: bool,
    /// From the virtual mic.
    #[serde(default)] pub cable: bool,
    #[serde(default)] pub pos: Option<[f32; 2]>,
    /// Taken off the map while closed; its own mic setting is given back when it opens next.
    #[serde(default)] pub gone: bool }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Graph {
    /// The language on screen; empty means the one of Windows.
    pub language: String,
    #[serde(alias = "private")] pub inputs: Vec<Input>,
    /// False in files from before 0.7.0, where one card both gave and took sound.
    #[serde(default)] pub split: bool,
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
    pub presets: Vec<Preset>,
    /// Name of the preset in use; empty means none.
    pub preset: String,
    /// A click on a preset switches at once; otherwise it only picks it, and "Set as active" switches.
    pub one_click: bool,
    /// Ask GitHub for a newer version at the start and every six hours.
    pub updates: bool,
    pub keys: Vec<Hotkey>,
    /// Tell the user when they talk while muted, and answer a mute key with a tone.
    pub alerts: bool,
    /// The newest version the user was told about, so each one is announced once.
    pub told_update: String,
    /// Keep the last 30 seconds of the recorder in memory, ready to be saved.
    pub keep_last: bool,
    /// Voice apps already added to them, so one the user takes out stays out.
    pub kept: Vec<String>,
    /// A new user who has not been through the first check with a virtual mic installed.
    pub setting_up: bool,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            language: String::new(),
            inputs: vec![],
            split: true,
            sources: vec![Source { id: 1, kind: Kind::Mic { device: String::new() }, name: "Microphone".into(), on: true, volume: 1., pos: None, duck: false }],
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
            presets: vec![],
            preset: String::new(),
            one_click: true,
            updates: true,
            keys: vec![],
            alerts: true,
            told_update: String::new(),
            keep_last: false,
            kept: vec![],
            setting_up: false,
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
/// Any copy of a program counts, by its file name. Only for talking in private, where a wrong match can only make
/// friends hear less, never more: Claude alone runs from several folders.
pub fn same_file(a: &str, b: &str) -> bool { exe_name(a).eq_ignore_ascii_case(exe_name(b)) }
/// Where friends are, whoever else is in the room: a talk that is private must not go there either.
pub fn is_friends(exe: &str) -> bool { ["discord", "vesktop", "legcord"].iter().any(|n| exe_name(exe).to_lowercase().starts_with(n)) }
/// Programs whose sound is your friends' voices.
pub fn is_voice_app(exe: &str) -> bool {
    let n = exe_name(exe).to_lowercase();
    ["discord", "teamspeak", "ts3client", "zoom", "ms-teams", "teams", "skype", "telegram", "whatsapp", "mumble", "signal", "vesktop", "legcord", "slack", "webex", "viber", "element.exe", "wechat", "weixin", "line.exe", "kakaotalk", "guilded", "microuting"].iter().any(|v| n.starts_with(v))
}
/// Programs people talk to. Their card on the map hears the user; what they say themselves is for the recorder.
pub fn listens(exe: &str) -> bool { is_voice_app(exe) || ["claude", "chatgpt", "codex", "code.exe", "code - ", "cursor"].iter().any(|n| exe_name(exe).to_lowercase().starts_with(n)) }

/// One browser card carries every tab.
pub fn is_browser(exe: &str) -> bool { ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe"].iter().any(|b| exe_name(exe).eq_ignore_ascii_case(b)) }

impl Graph {
    pub fn source(&self, id: u32) -> Option<&Source> { self.sources.iter().find(|s| s.id == id) }
    pub fn input(&self, exe: &str) -> Option<&Input> { self.inputs.iter().find(|i| !i.gone && same_file(&i.exe, exe)) }
    /// Why this program may not get that mic, if it may not.
    pub fn deaf(&self, exe: &str, cable: bool) -> Option<&'static str> {
        if !cable { return is_friends(exe).then(|| t("Your friends are there. Connect it from the virtual mic.")); }
        self.sources.iter().any(|s| matches!(&s.kind, Kind::App { exe: e } if same_file(e, exe)) && self.plays(s.id)).then(|| t("It plays into this mic already. Remove that wire first."))
    }
    /// Gives a program a mic; it has one at a time.
    pub fn hear(&mut self, exe: &str, name: &str, cable: bool) -> Result<(), &'static str> {
        if let Some(why) = self.deaf(exe, cable) { return Err(why); }
        match self.inputs.iter_mut().find(|i| same_file(&i.exe, exe)) {
            Some(i) if !i.gone => (i.cable, i.on) = (cable, true),
            old => { let new = Input { exe: exe.into(), name: name.into(), on: true, cable, pos: None, gone: false }; match old { Some(i) => *i = new, None => self.inputs.push(new) } }
        }
        Ok(())
    }
    /// The friends that are cut off from the virtual mic. There is one virtual mic for all, so it stays silent for
    /// everybody meanwhile: friends never hear what the user turned off.
    pub fn cut(&self) -> Option<&Input> { self.inputs.iter().find(|i| i.cable && !i.on && !i.gone) }
    /// Takes the card away; the program's usual mic is given back when it is next seen.
    pub fn unhear(&mut self, exe: &str) {
        // A second card of it, hidden and with nothing to do, must not appear in its place.
        let idle = self.sources.iter().find(|s| matches!(&s.kind, Kind::App { exe: e } if same_file(e, exe)) && self.idle(s)).map(|s| s.id);
        for i in &mut self.inputs { if same_file(&i.exe, exe) { i.gone = true; } }
        if let Some(id) = idle { self.remove(id); }
    }
    /// There is a wire from it to friends, on or off.
    fn plays(&self, id: u32) -> bool { self.wires.iter().any(|w| w.from == id && w.to == Output::Discord) }
    /// Whether a source has a card on the map. A program that hears the user has one card there, for that. A browser can
    /// have both: music for friends, and a talk they do not hear.
    pub fn shown(&self, s: &Source) -> bool { match &s.kind { Kind::App { exe } => self.plays(s.id) || !(listens(exe) || self.input(exe).is_some()), _ => true } }
    pub fn add_app(&mut self, exe: &str, name: &str) -> u32 {
        if let Some(s) = self.sources.iter().find(|s| matches!(&s.kind, Kind::App { exe: e } if same_app(e, exe))) { return s.id; }
        self.add(Kind::App { exe: exe.into() }, name)
    }
    fn add(&mut self, kind: Kind, name: &str) -> u32 {
        let id = self.sources.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.sources.push(Source { id, kind, name: name.into(), on: true, volume: 1., pos: None, duck: false });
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
            (Kind::App { exe }, Output::Discord) if is_voice_app(exe) => Some(t("Your friends would hear themselves.")),
            (Kind::App { exe }, Output::Discord) if self.input(exe).is_some_and(|i| i.cable) => Some(t("It hears this mic, so it would hear itself.")),
            (Kind::App { .. }, Output::Headphones) => Some(t("You already hear this app.")),
            _ => None,
        }
    }
    pub fn connect(&mut self, from: u32, to: Output) -> Result<(), &'static str> {
        if self.source(from).is_none() { return Err(t("This source is gone.")); }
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
        let before = self.wires.clone();
        let Self { wires, sources, .. } = &mut self;
        for w in wires { if w.to == Output::Discord && sources.iter().any(|s| s.id == w.from && matches!(&s.kind, Kind::App { exe } if is_browser(exe))) { w.on = false; } }
        // Otherwise "Save" would write our own caution into the preset.
        if self.wires != before || self.presets.iter().any(|p| p.name == self.preset && p.effect != Effect::Normal) { self.preset.clear(); }
        self
    }
    /// The setup as it is now, ready to be kept.
    pub fn as_preset(&self, name: &str) -> Preset { Preset { name: name.into(), icon: String::new(), sources: self.sources.clone(), wires: self.wires.clone(), clean: self.clean, effect: self.effect, inputs: self.inputs.iter().filter(|i| !i.gone).cloned().collect() } }
    /// Keeps the setup under this name, over an older one with the same name.
    pub fn save_preset(&mut self, name: &str) {
        let p = self.as_preset(name);
        match self.presets.iter_mut().find(|p| p.name == name) { Some(old) => *old = Preset { icon: std::mem::take(&mut old.icon), ..p }, None => self.presets.push(p) }
        self.preset = name.into();
    }
    /// Switches to a setup. Cards it does not know stay, without wires, so nothing it did not ask for reaches anyone.
    /// It never touches the mute of the mic: a muted user must not go live by changing the preset.
    pub fn apply(&mut self, p: &Preset) {
        let mut ids = vec![];
        // What is recorded is chosen on its own page, not here: a click on a preset must not change it unseen.
        // One that is on the map now does change: the setup before may have turned its card down or off.
        let on_map = |exe: &str| self.sources.iter().any(|x| matches!(&x.kind, Kind::App { exe: e } if same_app(e, exe)) && self.shown(x));
        let unseen: Vec<u32> = p.sources.iter().filter(|s| matches!(&s.kind, Kind::App { exe } if is_voice_app(exe) || (listens(exe) || self.input(exe).is_some()) && !on_map(exe) && !p.wires.iter().any(|w| w.from == s.id && w.to == Output::Discord))).map(|s| s.id).collect();
        for s in p.sources.iter().filter(|s| !unseen.contains(&s.id)) {
            let same = |k: &Kind| match (k, &s.kind) { (Kind::App { exe: a }, Kind::App { exe: b }) => same_app(a, b), (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b) };
            let id = self.sources.iter().find(|x| same(&x.kind)).map(|x| x.id).unwrap_or_else(|| self.add(s.kind.clone(), &s.name));
            ids.push((s.id, id));
            let Some(x) = self.sources.iter_mut().find(|x| x.id == id) else { continue };
            (x.volume, x.duck) = (s.volume, s.duck);
            if !matches!(x.kind, Kind::Mic { .. }) { x.on = s.on; }
        }
        let kept: Vec<Wire> = self.wires.iter().filter(|w| w.to == Output::Recorder).cloned().collect();
        self.wires = p.wires.iter().filter(|w| w.to != Output::Recorder).filter_map(|w| Some(Wire { from: ids.iter().find(|i| i.0 == w.from)?.1, ..w.clone() })).chain(kept).collect();
        // Only the ones it knows: a private talk it was saved without must not reach friends by a click on a preset.
        for i in self.inputs.iter_mut().filter(|i| i.cable) { i.on = true; } // it was saved while they heard friends' mix
        for i in &p.inputs {
            if self.deaf(&i.exe, i.cable).is_some() { continue; }
            match self.inputs.iter_mut().find(|x| same_file(&x.exe, &i.exe)) {
                Some(x) if !x.gone && !x.cable => {} // like the mute, a private talk is only ended by the user
                Some(x) => (x.on, x.cable, x.gone) = (i.on, i.cable, false),
                None => self.inputs.push(i.clone()),
            }
        }
        // Music it brings back wins over a call that program was once wired to.
        for exe in self.inputs.iter().filter(|i| i.cable && self.deaf(&i.exe, true).is_some()).map(|i| i.exe.clone()).collect::<Vec<_>>() { self.unhear(&exe); }
        (self.clean, self.effect, self.preset) = (p.clean, p.effect, p.name.clone());
        *self = std::mem::take(self).tidy(); // a hand-edited preset follows the same rules
    }
    /// True when switching to this preset now would change nothing.
    pub fn follows(&self, p: &Preset) -> bool {
        let me = self.clone().tidy();
        let mut g = me.clone();
        g.apply(p);
        let on = |g: &Self| { let mut v: Vec<_> = g.wires.iter().filter(|w| w.on).map(|w| (w.from, w.to as u8)).collect(); v.sort(); v };
        let ears = |g: &Self| { let mut v: Vec<_> = g.inputs.iter().filter(|i| !i.gone && !(i.cable && i.on && is_friends(&i.exe))).map(|i| (exe_name(&i.exe).to_lowercase(), i.on, i.cable)).collect(); v.sort(); v };
        (&g.sources, g.clean, g.effect, on(&g), ears(&g)) == (&me.sources, me.clean, me.effect, on(&me), ears(&me))
    }
    /// Loudness of a source in an output. Sound passes only if both the source and the wire are on.
    pub fn gain(&self, id: u32, to: Output) -> f32 {
        let wired = self.wires.iter().any(|w| w.from == id && w.to == to && w.on) && (to != Output::Discord || self.cut().is_none());
        self.source(id).filter(|s| s.on && wired).map_or(0., |s| s.volume)
    }
    /// Before 0.7.0 one card did both. Friends, and programs that already had a mic of their own, now have a card that
    /// hears the user.
    fn split_cards(&mut self) {
        for s in self.sources.clone() {
            let Kind::App { exe } = &s.kind else { continue };
            match self.inputs.iter_mut().find(|i| !i.gone && same_file(&i.exe, exe)) {
                // Not in the old place: that was left of the virtual mic, and it now belongs on its right.
                Some(i) => i.name = s.name.clone(),
                None if is_friends(exe) => self.inputs.push(Input { exe: exe.clone(), name: s.name.clone(), on: true, cable: true, pos: None, gone: false }),
                None => continue, // which mic it has is not known, and must not change by itself
            }
            if !listens(exe) { continue; }
            self.wires.retain(|w| w.from != s.id || w.to != Output::Discord);
            for p in &mut self.presets {
                let ids: Vec<u32> = p.sources.iter().filter(|x| matches!(&x.kind, Kind::App { exe: e } if same_file(e, exe))).map(|x| x.id).collect();
                p.wires.retain(|w| !ids.contains(&w.from) || w.to != Output::Discord);
            }
        }
    }
    /// A hand-edited or old file may hold wires the rules refuse, or odd numbers.
    fn tidy(mut self) -> Self {
        let mut names = std::collections::HashSet::new();
        self.inputs.retain(|i| (i.cable || !is_friends(&i.exe)) && names.insert(exe_name(&i.exe).to_lowercase()));
        if !std::mem::replace(&mut self.split, true) { self.split_cards(); }
        let music: Vec<String> = self.sources.iter().filter(|s| self.plays(s.id)).filter_map(|s| match &s.kind { Kind::App { exe } => Some(exe.clone()), _ => None }).collect();
        for i in &mut self.inputs {
            if i.name.is_empty() { i.name = crate::apps::nice_name(&i.exe); }
            // A private wire that was off: friends hear too, unless it plays to them, which then stays its only job.
            if !i.on && !is_friends(&i.exe) { (i.on, i.cable, i.gone) = (true, true, i.gone || music.iter().any(|e| same_file(e, &i.exe))); }
        }
        let mut wires = std::mem::take(&mut self.wires);
        wires.retain(|w| self.source(w.from).is_some() && self.refusal(w.from, w.to).is_none());
        self.wires = wires;
        // Off the map there is no switch on a card, only the one of the recorder.
        for id in self.sources.iter().filter(|s| !s.on && !self.shown(s)).map(|s| s.id).collect::<Vec<_>>() {
            for w in self.wires.iter_mut().filter(|w| w.from == id) { w.on = false; }
            for s in self.sources.iter_mut().filter(|s| s.id == id) { s.on = true; }
        }
        for s in &mut self.sources { s.volume = if s.volume.is_finite() { s.volume.clamp(0., 2.) } else { 1. }; }
        for (n, old) in self.output_names.iter_mut().zip(["Discord mic", "Headphones", "Recorder"]) { if n == old { n.clear(); } } // saved by 0.1.0 as if chosen
        let ok = |p: [f32; 2]| p.iter().all(|v| (0. ..=4000.).contains(v));
        for p in self.sources.iter_mut().map(|s| &mut s.pos).chain(self.inputs.iter_mut().map(|i| &mut i.pos)).chain(&mut self.output_pos) { *p = p.filter(|p| ok(*p)); }
        let c = &mut self.clean;
        for v in [&mut c.noise, &mut c.breath, &mut c.rumble, &mut c.echo, &mut c.even, &mut c.rich] { *v = if v.is_finite() { v.clamp(0., 1.) } else { 0. }; }
        for v in &mut c.tone { *v = if v.is_finite() { v.clamp(-12., 12.) } else { 0. }; }
        self
    }
    /// Neither on the map nor recorded.
    fn idle(&self, s: &Source) -> bool { !self.shown(s) && !self.wires.iter().any(|w| w.from == s.id) }
    /// Only at the start: switching presets needs the names and places of such cards.
    fn drop_idle(mut self) -> Self {
        let idle: Vec<u32> = self.sources.iter().filter(|s| self.idle(s)).map(|s| s.id).collect();
        self.sources.retain(|s| !idle.contains(&s.id));
        self
    }
    /// A missing file gives defaults; a damaged one is kept beside it as `.bad`.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read(path) else { return Self::default() };
        serde_json::from_slice::<Self>(&text).map(|g| g.tidy().drop_idle().rest_browsers()).unwrap_or_else(|_| {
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
    #[test]
    fn a_preset_brings_its_setup_back_and_nothing_else() {
        let mut g = Graph::default();
        let (c, p) = (g.add_app(r"C:\x\chrome.exe", "Chrome"), g.add_app(r"C:\x\player.exe", "Player"));
        g.connect(c, Output::Discord).unwrap();
        (g.sources[1].volume, g.sources[1].duck) = (0.4, true);
        g.save_preset("Music");
        assert!(g.follows(&g.presets[0].clone()));
        // Another setup: Chrome is removed, the player and a new app reach friends, the mic is muted.
        g.remove(c);
        g.connect(p, Output::Discord).unwrap();
        let n = g.add_app(r"C:\x\new.exe", "New");
        g.connect(n, Output::Discord).unwrap();
        g.sources[0].on = false;
        g.effect = Effect::Robot;
        g.save_preset("Fun");
        let music = g.presets[0].clone();
        assert!(!g.follows(&music));
        g.apply(&music);
        assert!(g.follows(&music) && g.preset == "Music" && g.effect == Effect::Normal);
        let c = g.sources.iter().find(|s| s.name == "Chrome").unwrap().id;
        assert_eq!([c, p, n].map(|i| g.gain(i, Output::Discord)), [0.4, 0., 0.]);
        assert!(g.source(c).unwrap().duck && !g.sources[0].on, "a muted mic stays muted");
        g.apply(&g.presets[1].clone());
        assert_eq!(([c, p, n].map(|i| g.gain(i, Output::Discord)), g.effect), ([0., 1., 1.], Effect::Robot));
        g.save_preset("Fun");
        assert_eq!(g.presets.len(), 2);
        for id in [p, n] { g.connect(id, Output::Recorder).unwrap(); }
        g.wires.last_mut().unwrap().on = false; // the user said no to this one
        for with_mic in [false, true] {
            let mut to = music.clone();
            if with_mic { to.wires.push(Wire { from: 1, to: Output::Recorder, on: true }); }
            g.apply(&to);
            assert!(g.follows(&to) && [1, p, n].map(|i| g.gain(i, Output::Recorder)) == [0., 1., 0.] && g.wires.iter().any(|w| w.from == n && w.to == Output::Recorder), "what is recorded stays the user's choice");
        }
    }
    #[test]
    fn a_preset_cannot_bring_back_an_unsafe_wire() {
        let mut g = Graph::default();
        let d = g.add_app(r"C:\x\Discord.exe", "Discord");
        g.save_preset("A");
        g.presets[0].wires.push(Wire { from: d, to: Output::Discord, on: true });
        g.presets[0].sources[0].volume = 90.;
        g.apply(&g.presets[0].clone());
        assert_eq!((g.gain(d, Output::Discord), g.sources[0].volume), (0., 2.));
    }
    #[test]
    fn friends_turned_off_hear_nothing_and_a_preset_brings_them_back() {
        let mut g = Graph::default();
        g.wires.push(Wire { from: 1, to: Output::Recorder, on: true });
        g.save_preset("Normal");
        let normal = g.presets[0].clone();
        g.hear(r"C:\x\Discord.exe", "Discord", true).unwrap();
        g.hear(r"C:\a\WhatsApp.Root.exe", "WhatsApp", false).unwrap();
        assert!(g.cut().is_none() && g.gain(1, Output::Discord) == 1.);
        g.inputs[0].on = false;
        assert_eq!((g.cut().map(|i| i.name.as_str()), g.gain(1, Output::Discord), g.gain(1, Output::Recorder)), (Some("Discord"), 0., 1.));
        assert!(!g.follows(&normal));
        g.apply(&normal);
        assert!(g.cut().is_none() && g.gain(1, Output::Discord) == 1. && g.inputs.len() == 2);
    }
    #[test]
    fn a_program_has_one_mic_and_friends_never_get_the_private_one() {
        let mut g = Graph::default();
        let (claude, discord) = (r"C:\a\claude.exe", r"C:\x\Discord.exe");
        assert!(g.hear(discord, "Discord", false).is_err() && g.hear(discord, "Discord", true).is_ok());
        g.hear(claude, "Claude", true).unwrap();
        g.save_preset("Open");
        g.inputs[1].pos = Some([5., 6.]);
        g.hear(r"D:\b\Claude.exe", "Other", false).unwrap();
        assert_eq!(g.inputs[1], Input { exe: claude.into(), name: "Claude".into(), on: true, cable: false, pos: Some([5., 6.]), gone: false });
        // A click on a preset never lets friends into a private talk, but can start one.
        g.save_preset("Claude");
        let (open, private) = (g.presets[0].clone(), g.presets[1].clone());
        g.apply(&open);
        assert!(g.input("claude.exe").is_some_and(|i| !i.cable) && g.follows(&open));
        g.unhear(r"D:\b\Claude.exe");
        assert!(g.input("claude.exe").is_none() && g.inputs.len() == 2 && !g.follows(&private), "its own mic is still to be given back");
        g.apply(&open);
        assert!(g.input("claude.exe").is_some_and(|i| i.cable) && !g.follows(&private));
        g.apply(&private);
        assert!(g.input("claude.exe").is_some_and(|i| !i.cable && i.name == "Claude") && g.follows(&private));
        // A preset saved without the private talk leaves it as it is.
        let plain = Preset { inputs: vec![], ..private };
        g.apply(&plain);
        assert!(g.input("claude.exe").is_some());
    }
    #[test]
    fn a_program_never_hears_itself() {
        let mut g = Graph::default();
        let (exe, name) = (r"C:\x\chrome.exe", "Chrome");
        let c = g.add_app(exe, name);
        g.connect(c, Output::Discord).unwrap();
        g.save_preset("Music");
        assert!(g.hear(exe, name, true).is_err() && g.hear(exe, name, false).is_ok());
        assert!(g.shown(g.source(c).unwrap()), "music for friends and a talk they do not hear");
        g.wires.retain(|w| w.from != c);
        assert!(!g.shown(g.source(c).unwrap()) && g.hear(exe, name, true).is_ok());
        assert!(g.connect(c, Output::Discord).is_err() && g.connect(c, Output::Recorder).is_ok());
        g.wires.push(Wire { from: c, to: Output::Discord, on: true });
        g = g.tidy();
        assert!(g.gain(c, Output::Discord) == 0. && g.gain(c, Output::Recorder) == 1.);
        g.apply(&g.presets[0].clone());
        assert!(g.gain(c, Output::Discord) == 1. && g.input(exe).is_none(), "the music that was asked for comes back");
    }
    #[test]
    fn old_cards_become_what_they_were_used_for() {
        let f = dir("i").join("settings.json");
        let mut g = Graph { split: false, ..Default::default() };
        let ids = [("Discord", r"C:\x\Discord.exe"), ("My Claude", r"C:\x\claude.exe"), ("WhatsApp", r"C:\x\WhatsApp.Root.exe"), ("Zoom", r"C:\x\Zoom.exe"), ("Chrome", r"C:\x\chrome.exe"), ("Game", r"C:\x\game.exe")].map(|(n, e)| g.add_app(e, n));
        let [discord, claude, _, zoom, chrome, game] = ids;
        for (from, to) in [(discord, Output::Recorder), (claude, Output::Discord), (zoom, Output::Recorder), (chrome, Output::Discord)] { g.wires.push(Wire { from, to, on: true }); }
        g.sources[1].pos = Some([700., 20.]);
        for exe in ["claude.exe", "chrome.exe", "Discord.exe", r"C:\w\skype.exe"] { g.inputs.push(Input { exe: exe.into(), name: String::new(), on: true, cable: false, pos: None, gone: false }); }
        g.inputs.push(Input { exe: "whatsapp.root.exe".into(), name: String::new(), on: false, cable: false, pos: None, gone: false });
        g.save_preset("Old");
        g.save(&f).unwrap();
        fs::write(&f, fs::read_to_string(&f).unwrap().replacen("\"inputs\": [\n    {", "\"private\": [\n    {", 1)).unwrap(); // its first name
        assert!(fs::read_to_string(&f).unwrap().contains("private"));
        let mut g = Graph::load(&f);
        let mut ears: Vec<_> = g.inputs.iter().map(|i| (i.name.as_str(), i.cable, i.on)).collect();
        ears.sort();
        assert_eq!(ears, [("Chrome", false, true), ("Discord", true, true), ("My Claude", false, true), ("Skype", false, true), ("WhatsApp", true, true)], "friends never keep the private mic");
        assert_eq!(g.sources.iter().map(|s| (s.id, g.shown(s))).collect::<Vec<_>>(), [(1, true), (discord, false), (zoom, false), (chrome, true), (game, true)]);
        assert!(g.gain(discord, Output::Recorder) == 1. && g.gain(zoom, Output::Recorder) == 1. && g.gain(claude, Output::Discord) == 0.);
        g.save(&f).unwrap();
        g = Graph::load(&f);
        g.unhear("discord.exe");
        g = g.tidy();
        assert!(g.inputs.len() == 5 && g.input("discord.exe").is_none(), "only once");
        let old = g.presets[0].clone();
        g.apply(&old);
        assert!(g.follows(&old) && g.source(claude).is_none());
        // As 0.6.1 left it: no word about who hears.
        let mut g = Graph { split: false, ..Default::default() };
        let d = g.add_app(r"C:\x\Discord.exe", "Friends");
        (g.sources[1].pos, g.split) = (Some([0., 240.]), false);
        g.save_preset("Old");
        let g = g.tidy().drop_idle();
        assert!(g.source(d).is_none() && g.input("discord.exe").is_some_and(|i| i.cable && i.on && i.name == "Friends" && i.pos.is_none()) && g.follows(&g.presets[0]));
    }
    #[test]
    fn a_preset_leaves_what_is_only_recorded_alone() {
        let mut g = Graph::default();
        let (claude, chrome) = (g.add_app(r"C:\x\claude.exe", "Claude"), g.add_app(r"C:\x\chrome.exe", "Chrome"));
        g.connect(claude, Output::Recorder).unwrap();
        g.save_preset("A");
        for s in g.sources.iter_mut().filter(|s| s.id == claude) { s.volume = 0.4; }
        let a = g.presets[0].clone();
        assert!(g.follows(&a), "its loudness is not on the map");
        g.apply(&a);
        assert_eq!(g.gain(claude, Output::Recorder), 0.4);
        // A card keeps its place and name while another preset hides it, and hiding one is no change to save.
        g.hear(r"C:\x\chrome.exe", "Chrome", false).unwrap();
        g.save_preset("Talk");
        assert!(!g.shown(g.source(chrome).unwrap()) && g.follows(&g.presets[1]));
        g.connect(chrome, Output::Discord).unwrap();
        g.save_preset("Music");
        for s in g.sources.iter_mut().filter(|s| s.id == chrome) { (s.pos, s.name) = (Some([30., 40.]), "Songs".into()); }
        for p in [1, 2] { g.apply(&g.presets[p].clone()); }
        assert!(g.source(chrome).is_some_and(|s| s.pos == Some([30., 40.]) && s.name == "Songs") && g.gain(chrome, Output::Discord) == 1.);
        // What another preset did to its card does not stay in the recording.
        g.connect(chrome, Output::Recorder).unwrap();
        for s in g.sources.iter_mut().filter(|s| s.id == chrome) { (s.on, s.volume) = (false, 0.2); }
        g.save_preset("Quiet");
        for p in ["Talk", "Quiet", "Talk"] { let p = g.presets.iter().find(|q| q.name == p).unwrap().clone(); g.apply(&p); }
        assert_eq!((g.gain(chrome, Output::Discord), g.gain(chrome, Output::Recorder)), (0., 1.));
        // Switched off and then hidden is no change to save; taken off the map, nothing appears in its place.
        g.wires.retain(|w| w.from != chrome);
        for s in g.sources.iter_mut().filter(|s| s.id == chrome) { s.on = false; }
        g.save_preset("Talk");
        assert!(g.follows(&g.presets.iter().find(|p| p.name == "Talk").unwrap().clone()));
        let mut bare = g.clone();
        bare.unhear("chrome.exe");
        assert!(bare.source(chrome).is_none() && bare.input("chrome.exe").is_none());
        g.apply(&g.presets.iter().find(|p| p.name == "Music").unwrap().clone());
        // A private wire that was off beside music for friends: the music stays.
        g.inputs[0].on = false;
        let g = g.tidy();
        assert!(g.gain(chrome, Output::Discord) == 1. && g.input("chrome.exe").is_none());
        assert!(listens("Code.exe") && listens("Code - Insiders.exe") && !listens("CodeVein-Win64-Shipping.exe"));
    }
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
        g.save_preset("Music");
        g.save(&f).unwrap();
        let mut g = Graph::load(&f);
        assert_eq!((g.preset.as_str(), g.presets[0].wires.iter().all(|w| w.on)), ("", true), "saving now must not lose the browser");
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
