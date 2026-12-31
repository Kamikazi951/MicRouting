//! One-click recording, what goes into it, and the files made so far.
use super::*;

pub struct Take { pub path: PathBuf, name: String, secs: u64 }
/// Newest first.
pub fn takes(folder: &Path) -> Vec<Take> {
    let mut v: Vec<Take> = fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "wav"))
        .map(|e| Take { path: e.path(), name: e.path().file_stem().unwrap_or_default().to_string_lossy().into(), secs: hound::WavReader::open(e.path()).map_or(0, |w| (w.duration() / w.spec().sample_rate.max(1)).into()) }).collect();
    v.sort_by(|a, b| b.name.cmp(&a.name));
    v
}

impl App {
    /// With nothing chosen, records the whole talk: the voice app that is open and the user's own voice.
    pub(super) fn start_record(&mut self) {
        if update::state() == update::State::Installing { return self.say("MicRouting is updating. Record when it opens again."); }
        if !self.choose_sources() { return; }
        let (inside, silent, _) = self.in_recording();
        if inside.is_empty() && silent.is_empty() { return self.say("What you chose to record is switched off or at 0% in Routing."); }
        self.heard = Instant::now();
        match self.engine.record(&self.rec_folder(), &stamp(), self.graph.quality) {
            Err(e) => self.say(format!("Could not record: {e}")),
            Ok(()) if !silent.is_empty() => self.say(format!("Recording, but {} is not connected now.", silent.join(" and "))),
            Ok(()) => self.say(format!("Recording {}. Tell your friends first.", inside.join(" and "))),
        }
    }
    /// False when there is nothing to choose from.
    fn choose_sources(&mut self) -> bool {
        if !self.graph.wires.iter().any(|w| w.to == Output::Recorder && w.on) {
            let call = self.snap.apps.iter().filter(|a| a.has_audio && is_voice_app(&a.exe)).max_by_key(|a| a.playing).cloned();
            if call.is_none() && !self.mic_live() { self.say("Nothing to record yet. Switch on a sound under What to record."); return false; }
            if let Some(a) = call { let id = self.graph.add_app(&a.exe, &a.name); self.record_source(id, true); }
            if let Some(m) = self.graph.mic().map(|m| m.id) { self.record_source(m, true); }
        }
        true
    }
    /// Discord may open long after the switch was set. A wire that is there but off means the user said no.
    pub(super) fn keep_late_friends(&mut self) {
        if !self.graph.keep_last || self.engine.recording().is_some() { return; }
        for a in self.snap.clone().apps.iter().filter(|a| a.has_audio && is_voice_app(&a.exe)) {
            if self.graph.kept.iter().any(|k| same_app(k, &a.exe)) { continue; }
            self.graph.kept.push(a.exe.clone());
            self.dirty = Some(Instant::now());
            let id = self.graph.add_app(&a.exe, &a.name);
            if !self.graph.wires.iter().any(|w| w.from == id && w.to == Output::Recorder) { self.record_source(id, true); }
        }
    }
    /// The moment that just happened, as a file. True when it worked.
    pub(super) fn save_last(&mut self) -> bool {
        if !self.graph.keep_last { self.notify("Nothing was kept", "Switch on \"Keep the last 30 seconds\" in Recorder first."); return false; }
        let to = self.rec_folder();
        match self.engine.save_last(&to, &stamp()) {
            Ok(secs) => { self.takes = takes(&to); self.notify(&format!("Saved the last {secs} seconds"), &to.display().to_string()); true }
            Err(why) => { self.notify("Could not save the last seconds", &why); false }
        }
    }
    /// What goes into the file, what was chosen but gives no sound now, and the voices that are here but not chosen.
    fn in_recording(&self) -> (Vec<String>, Vec<String>, Vec<String>) {
        let open = |exe: &str| self.snap.apps.iter().any(|a| a.has_audio && same_app(&a.exe, exe));
        let (mut inside, mut silent, mut missing) = (vec![], vec![], vec![]);
        for s in &self.graph.sources {
            if self.graph.gain(s.id, Output::Recorder) > 0. { if self.engine.slot(s.id).is_some_and(|x| x.live.load(Relaxed)) { &mut inside } else { &mut silent }.push(s.name.clone()); }
            else if match &s.kind { Kind::Mic { .. } => true, Kind::App { exe } => is_voice_app(exe) && open(exe), _ => false } { missing.push(s.name.clone()); }
        }
        missing.extend(self.snap.apps.iter().filter(|a| a.has_audio && is_voice_app(&a.exe) && !self.has_card(&a.exe)).map(|a| a.name.clone()));
        (inside, silent, missing)
    }
    pub(super) fn stop_record(&mut self) {
        let why = self.engine.recording().and_then(|r| r.error.lock().unwrap().clone());
        let Some(file) = self.engine.stop_recording() else { return };
        self.takes = takes(&self.rec_folder());
        // The folder may have been changed in Settings since this one began.
        let folder = file.parent().unwrap_or(&file).display().to_string();
        match why { Some(why) => self.notify("Recording stopped", &format!("{why}. What came before is saved.")), None => self.notify("Recording saved", &folder) }
    }
    fn record_source(&mut self, id: u32, on: bool) {
        if !on { for w in &mut self.graph.wires { if w.from == id && w.to == Output::Recorder { w.on = false; } } return self.changed(); }
        // Voice apps can only go to the recorder, so switching their card on sends nothing to friends.
        if let Some(s) = self.graph.sources.iter_mut().find(|s| s.id == id && matches!(&s.kind, Kind::App { exe } if is_voice_app(exe))) { s.on = true; if s.volume == 0. { s.volume = 1.; } }
        self.connect(id, Output::Recorder);
    }

    pub(super) fn recorder(&mut self, ui: &mut egui::Ui) {
        header(ui, "Recorder", "Record your friends, your mic or any app. Sound only, no video.");
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let half = (ui.available_width() - 16.) / 2.;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                ui.allocate_ui_with_layout(vec2(half, 0.), Layout::top_down(Align::Min), |ui| { panel(ui, |ui| self.record_panel(ui)); ui.add_space(6.); panel(ui, |ui| self.last_panel(ui)); ui.add_space(6.); panel(ui, |ui| self.what(ui)); });
                ui.allocate_ui_with_layout(vec2(half, 0.), Layout::top_down(Align::Min), |ui| panel(ui, |ui| self.files(ui)));
            });
        });
    }
    fn record_panel(&mut self, ui: &mut egui::Ui) {
        let rec = self.engine.recording().map(|r| r.started.elapsed().as_secs());
        let wide = vec2(ui.available_width(), 44.);
        ui.vertical_centered(|ui| ui.label(bold(clock(rec.unwrap_or(0)), 38.).color(if rec.is_some() { RED } else { DIM })));
        meter(ui, self.out_level[2], true);
        ui.add_space(4.);
        if rec.is_some() {
            if ui.add_sized(wide, Button::new(RichText::new(format!("{}  Stop and save", ph::STOP)).color(BG)).fill(RED)).clicked() { self.stop_record(); }
            if self.heard.elapsed() > Duration::from_secs(4) { ui.label(warn("No sound is reaching the recorder.")); }
            let (inside, silent, missing) = self.in_recording();
            if !inside.is_empty() { ui.label(dim(format!("In this file: {}", inside.join(", ")))); }
            if !silent.is_empty() { ui.label(warn(format!("Chosen, but not connected now: {}", silent.join(", ")))); }
            if !missing.is_empty() { ui.label(warn(format!("NOT in this file: {}", missing.join(", ")))); }
            if self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Recorder) > 0.) { ui.label(dim("Muting in Discord does not stop this recording of your mic.")); }
        } else {
            if ui.add_sized(wide, primary(format!("{}  Record", ph::RECORD))).clicked() { self.start_record(); }
            ui.label(dim("Tell your friends before you record them."));
        }
    }
    fn last_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut on = self.graph.keep_last;
            if toggle(ui, &mut on, "Keep the last 30 seconds").changed() && (!on || self.choose_sources()) { self.graph.keep_last = on; self.graph.kept.clear(); self.changed(); }
            ui.label(bold("Keep the last 30 seconds", 15.));
        });
        if !self.graph.keep_last { ui.label(dim("Something funny just happened? Save it after it happened. Uses about 6 MB more memory.")); return; }
        if ui.add_sized(vec2(ui.available_width(), 38.), Button::new(format!("{}  Save the last 30 seconds", ph::CLOCK_COUNTER_CLOCKWISE))).clicked() { self.save_last(); }
        if self.engine.recording().is_none() { let missing = self.in_recording().2; if !missing.is_empty() { ui.label(warn(format!("Not kept: {}", missing.join(", ")))); } }
        ui.label(dim("Stays in memory until you save. Tell your friends that you keep it. Presets do not change what is recorded while this is on. Set a key for it in Settings."));
    }
    fn what(&mut self, ui: &mut egui::Ui) {
        ui.label(bold("What to record", 16.));
        let mut set = None;
        for s in self.graph.sources.clone() {
            let mut on = self.graph.wires.iter().any(|w| w.from == s.id && w.to == Output::Recorder && w.on);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
                self.source_icon(ui, r, &s.kind, true);
                ui.label(short(&s.name, 24));
                if on && !s.on { ui.label(warn("off in Routing")); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if toggle(ui, &mut on, &format!("Record {}", s.name)).changed() { set = Some((s.id, on)); });
            });
        }
        if let Some((id, on)) = set { self.record_source(id, on); }
        if ui.button(format!("{}  Add an app", ph::PLUS)).clicked() { self.adding = true; }
    }
    fn files(&mut self, ui: &mut egui::Ui) {
        row(ui, 32., |ui| {
            ui.label(bold("Your recordings", 16.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(format!("{}  Open folder", ph::FOLDER_OPEN)).clicked() { let to = self.rec_folder(); if fs::create_dir_all(&to).is_ok() { open(&to); } });
        });
        if !self.graph.recordings.is_empty() && !Path::new(&self.graph.recordings).is_dir() { ui.label(warn("This folder is not there now. Plug in its drive, or choose another one in Settings.")); }
        else if self.takes.is_empty() { empty(ui, ph::WAVEFORM, "Nothing yet", "Your recordings will show up here."); }
        for t in self.takes.iter().take(30) {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ph::FILE_AUDIO).size(20.).color(DIM));
                ui.label(&t.name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(ph::PLAY).on_hover_text("Play").clicked() { open(&t.path); }
                    ui.label(dim(clock(t.secs)));
                });
            });
        }
        if self.takes.len() > 30 { ui.label(dim("Older ones are in the folder.")); }
    }
}
