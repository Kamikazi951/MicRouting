//! Devices, the virtual mic and names: things set once.
use super::*;

/// Hands the saved keys to Windows.
pub(super) fn bind(g: &Graph) { tray::set_keys(g.keys.iter().map(|k| { let (c, i) = command::does(&k.does).unwrap_or((tray::Choice::Sound, 0)); (k.mods, k.key, c, i) }).collect()); }
/// `--preset Music night` as a person would say it.
fn action_name(does: &str) -> String {
    let (what, name) = does.split_once(' ').unwrap_or((does, ""));
    match what { "--mute" => t("Mute or unmute my mic").into(), "--record" => t("Start or stop recording").into(), "--save-last" => t("Save the last 30 seconds").into(), "--stop-sounds" => t("Stop all sounds").into(), "--preset" => tr!("Preset: {}", name), "--voice" => tr!("Voice: {}", t(name)), _ => tr!("Sound: {}", name) }
}

impl App {
    /// While a key is being chosen, the ones in use do nothing.
    pub(super) fn catch(&mut self, what: Option<(String, bool)>) {
        if self.catching.is_none() && what.is_none() { return; }
        self.catching = what;
        if self.catching.is_some() { tray::set_keys(vec![]); } else { bind(&self.graph); }
    }
    fn catch_key(&mut self, ui: &mut egui::Ui) {
        let Some((does, ready)) = self.catching.clone() else { return };
        ui.label(RichText::new(tr!("{}  Press the key for \"{}\". Esc cancels.", ph::KEYBOARD, action_name(&does))).color(ACCENT));
        ui.ctx().request_repaint_after(Duration::from_millis(20));
        match tray::pressed() {
            None => self.catching = Some((does, true)),
            Some(_) if !ready => {}
            Some((0, 0x1b)) => self.catch(None),
            Some((mods, key)) => match tray::key_refused(mods, key) {
                Some(why) => { self.say(why); self.catching = Some((does, false)); }
                None => {
                    self.graph.keys.retain(|k| k.does != does && (k.mods, k.key) != (mods, key));
                    self.graph.keys.push(crate::graph::Hotkey { does, mods, key });
                    self.catch(None);
                    self.changed();
                }
            },
        }
    }
    /// Everything a key or a deck button can do; gives the one that was chosen.
    fn actions(&self, ui: &mut egui::Ui) -> Option<String> {
        let mut pick = None;
        ui.horizontal(|ui| {
            for (icon, name, args) in [(ph::MICROPHONE_SLASH, t("Mute"), "--mute"), (ph::RECORD, t("Record"), "--record"), (ph::CLOCK_COUNTER_CLOCKWISE, t("Last 30 s"), "--save-last"), (ph::STOP, t("Stop sounds"), "--stop-sounds")] { if ui.button(format!("{icon}  {name}")).clicked() { pick = Some(args.to_string()); } }
        });
        ui.horizontal(|ui| {
            let sounds = self.graph.board().map_or(vec![], |b| command::sound_names(&soundboard::list(Path::new(b.1))));
            for (icon, what, flag, names) in [(ph::STACK, t("Preset"), "--preset", self.graph.presets.iter().map(|p| p.name.clone()).collect::<Vec<_>>()), (ph::MASK_HAPPY, t("Voice"), "--voice", crate::fx::EFFECTS.map(|e| format!("{e:?}")).into()), (ph::MUSIC_NOTES, t("Sound"), "--sound", sounds)] {
                ui.add_enabled_ui(!names.is_empty(), |ui| menu(ui, format!("{icon}  {what}  {}", ph::CARET_DOWN), |ui| egui::ScrollArea::vertical().max_height(300.).show(ui, |ui| for n in &names { let r = ui.button(if flag == "--voice" { t(n) } else { n }); if r.gained_focus() { r.scroll_to_me(None); } if r.clicked() { pick = Some(format!("{flag} {n}")); ui.close(); } })));
            }
        });
        pick
    }
    pub(super) fn settings(&mut self, ui: &mut egui::Ui) {
        header(ui, t("Settings"), t("Set these once, then forget them."));
        if let Some(i) = segments(ui, &[(ph::MICROPHONE, t("Sound"), self.part == 0), (ph::KEYBOARD, t("Hotkeys"), self.part == 1), (ph::GEAR_SIX, t("App"), self.part == 2), (ph::INFO, t("About"), self.part == 3)]) { self.part = i; self.catch(None); }
        ui.add_space(6.);
        egui::ScrollArea::vertical().id_salt(self.part).auto_shrink(false).show(ui, |ui| {
            let sh = self.engine.shared.clone();
            let ok = sh.cable.load(Relaxed);
            let cable = self.cable_name();
            if self.part == 0 {
            panel(ui, |ui| {
                row(ui, 32., |ui| {
                    ui.label(bold(t("Virtual mic"), 16.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(tr!("{}  Check my setup", ph::LIST_CHECKS)).clicked() { self.open_setup(); });
                });
                if ok { ui.label(RichText::new(tr!("{}  The virtual mic is ready.", ph::CHECK_CIRCLE)).color(ACCENT)); }
                else {
                    ui.label(RichText::new(tr!("{}  VB-CABLE is missing. It is the free virtual mic that Discord listens to.", ph::WARNING)).color(WARN));
                    if ui.add(primary(tr!("{}  Open the VB-CABLE page", ph::ARROW_SQUARE_OUT))).clicked() { open("https://vb-audio.com/Cable/"); }
                }
                if ok {
                    let (all, calls) = (sh.is_default.load(Relaxed), sh.is_default_for_calls.load(Relaxed));
                    ui.horizontal(|ui| {
                        let mut on = all && calls;
                        if toggle(ui, &mut on, t("Use it in every program")).changed() { self.use_everywhere(on); }
                        ui.label(t("Use it in every program"));
                    });
                    ui.label(dim(t("Sets it as Default Device and Default Communication Device in Windows. Games, browsers and calls then get your cleaned voice by themselves. They also get the apps and sounds you wire to it. When you quit MicRouting, your real mic takes its place back.")));
                    if all != calls { ui.label(warn(if all { t("Now calls use another mic. Switch this on to fix it.") } else { t("Now only calls use it. Switch this on for every program.") })); }
                    if sh.default_failed.load(Relaxed) { ui.label(warn(t("Windows did not accept this. Set it by hand: Sound settings, Recording, Set as Default Device."))); }
                    ui.add_space(4.);
                }
                // Out of the way once a program listens.
                let show = std::mem::take(&mut self.steps).then_some(true);
                egui::CollapsingHeader::new(t("Steps for Discord and OBS")).default_open(self.snap.listeners.is_empty()).open(show).show(ui, |ui| {
                    ui.label(dim(t("In Discord, open Settings, then Voice & Video:")));
                    egui::Grid::new("steps").num_columns(2).spacing([24., 8.]).show(ui, |ui| for (what, value) in [(t("Input Device"), cable.as_str()), (t("Output Device"), t("your headphones")), (t("Noise Suppression"), t("None, or Discord will cut your sound effects")), (t("Input Mode"), t("Voice Activity, or hold your key while a sound plays"))] {
                        ui.label(RichText::new(what).color(DIM)); ui.label(bold(value, 14.5)); ui.end_row();
                    });
                    ui.label(dim(tr!("In OBS, no plugin is needed: open Settings, then Audio, and choose {} as Mic/Auxiliary Audio.", cable)));
                });
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Devices"), 16.));
                egui::Grid::new("devices").num_columns(3).spacing([18., 10.]).show(ui, |ui| {
                    ui.label(tr!("{}  Microphone", ph::MICROPHONE));
                    self.device_menu(ui, true);
                    if !self.mic_live() { ui.label(warn(if self.mic_blocked() { t("No sound") } else { t("Not connected") })); }
                    ui.end_row();
                    ui.label(tr!("{}  Headphones", ph::HEADPHONES));
                    self.device_menu(ui, false);
                    if self.headphones_silent() { ui.label(warn(t("No sound here. Choose your headphones."))); }
                    ui.end_row();
                });
                if !self.mic_live() && self.mic_blocked() {
                    ui.label(warn(t("Windows shows this mic but gives no sound from it. Another program may keep it for itself, or mic access is off.")));
                    if ui.button(tr!("{}  Check mic access in Windows", ph::ARROW_SQUARE_OUT)).on_hover_text(t("Both \"Microphone access\" and \"Let desktop apps access your microphone\" must be on.")).clicked() { open("ms-settings:privacy-microphone"); }
                }
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Names"), 16.));
                ui.label(dim(t("Leave a name empty to use the one from Windows. Names you type here show only in MicRouting. To rename an app or your mic, double-click its name in Routing.")));
                let mut names = self.graph.output_names.clone();
                egui::Grid::new("names").num_columns(2).spacing([18., 10.]).show(ui, |ui| for (i, (icon, n)) in [ph::MICROPHONE_STAGE, ph::HEADPHONES].into_iter().zip(&mut names).enumerate() {
                    ui.label(RichText::new(icon).size(19.).color(DIM));
                    ui.add(TextEdit::singleline(n).hint_text(self.windows_name(i)).char_limit(40).desired_width(240.).margin(vec2(10., 6.)));
                    ui.end_row();
                });
                if names != self.graph.output_names { self.graph.output_names = names; self.changed(); }
                if ui.button(tr!("{}  Rename devices in Windows", ph::ARROW_SQUARE_OUT)).on_hover_text(t("Click a device there, then Rename. Discord shows the new name.")).clicked() { open("ms-settings:sound"); }
            });
            }
            if self.part == 1 {
            panel(ui, |ui| {
                ui.label(bold(t("Hotkeys"), 16.));
                ui.label(t("Work while another program is in front, also in most games. Choose what the key does, then press it."));
                if let Some(does) = self.actions(ui) { self.catch(Some((does, false))); }
                self.catch_key(ui);
                let mut gone = None;
                for (i, k) in self.graph.keys.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.);
                        egui::Frame::new().fill(FIELD).corner_radius(8).inner_margin(vec2(10., 4.)).show(ui, |ui| ui.label(bold(tray::key_name(k.mods, k.key), 14.)));
                        ui.label(action_name(&k.does));
                        if ui.button(ph::TRASH).on_hover_text(t("Remove this hotkey")).clicked() { gone = Some(i); }
                        if self.catching.is_none() && !tray::key_works(i) { ui.label(warn(t("Another program uses this key. Choose a different one."))); }
                    });
                }
                if let Some(i) = gone { self.graph.keys.remove(i); if self.catching.is_none() { bind(&self.graph); } self.changed(); }
                ui.horizontal(|ui| {
                    if toggle(ui, &mut self.graph.alerts, t("Tell me when I talk while muted")).changed() { self.changed(); }
                    ui.label(t("Tell me when I talk while muted"));
                });
                ui.label(dim(t("A soft beep in your headphones and a note, when a program is listening. A mute key also answers with a tone. MicRouting cannot see a mute made inside Discord or OBS.")));
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Stream Deck and OpenDeck"), 16.));
                ui.label(t("One small plugin for both. Its buttons show when you are muted, recording or using a voice."));
                if ui.button(tr!("{}  Get the plugin", ph::ARROW_SQUARE_OUT)).clicked() { open("https://github.com/Kamikazi951/MicRouting/releases/latest/download/MicRouting.streamDeckPlugin"); }
                ui.label(dim(t("Stream Deck: open the file. OpenDeck: Plugins, then Install from file. MicRouting must be running.")));
                ui.collapsing(t("Without the plugin"), |ui| {
                    ui.label(t("Choose what the button does. The command is copied; paste it in your deck."));
                    if let Some(args) = self.actions(ui) {
                        if args.contains(command::ODD) { self.say(t("A command cannot carry this name. Rename it without signs like ( ) & %.")); }
                        else { ui.ctx().copy_text(command::line(&args)); self.say(t("Copied. Now paste it in your deck.")); }
                    }
                    ui.label(dim(t("OpenDeck: add Run Command, paste it in Key down, and tick Show on key. Stream Deck: add System, then Open, and paste it.")));
                });
            });
            }
            if self.part == 2 {
            panel(ui, |ui| {
                ui.label(bold(t("Language"), 16.));
                self.language_menu(ui);
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Always ready"), 16.));
                ui.horizontal(|ui| {
                    let mut on = tray::starts_with_windows();
                    if toggle(ui, &mut on, t("Start with Windows")).changed() && !tray::start_with_windows(on) { self.say(t("Windows did not allow this change.")); }
                    ui.label(t("Start with Windows, quietly beside the clock"));
                });
                ui.label(dim(t("Closing the window keeps your mic working. If you quit, programs that use the virtual mic hear silence.")));
                if ui.button(tr!("{}  Quit MicRouting", ph::POWER)).clicked() { tray::quit(); }
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Recordings"), 16.));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::FOLDER).size(19.).color(DIM));
                    let at = self.rec_folder().display().to_string();
                    ui.label(short(&at, 60)).on_hover_text(&at);
                    if ui.button(t("Change folder")).clicked() { self.pick(Pick::Recordings); }
                    if !self.graph.recordings.is_empty() && ui.button(t("Use Music")).clicked() { self.graph.recordings.clear(); self.changed(); }
                });
                let all = [Quality::Small, Quality::Standard, Quality::High];
                let now = self.graph.quality;
                if let Some(i) = segments(ui, &[(ph::MICROPHONE, t("Small"), now == all[0]), (ph::DISC, t("Standard"), now == all[1]), (ph::DIAMOND, t("High"), now == all[2])]) { self.graph.quality = all[i]; self.changed(); }
                ui.label(dim(match self.graph.quality {
                    Quality::Small => t("One channel, 16-bit. Good for voices. About 350 MB an hour."),
                    Quality::Standard => t("Stereo, 16-bit, like a CD. About 700 MB an hour."),
                    Quality::High => t("Stereo, 24-bit, for editing later. About 1 GB an hour."),
                }));
                if self.engine.recording().is_some() { ui.label(dim(t("A change here starts with the next recording."))); }
            });
            ui.add_space(6.);
            panel(ui, |ui| {
                ui.label(bold(t("Presets"), 16.));
                ui.horizontal(|ui| {
                    if toggle(ui, &mut self.graph.one_click, t("One click switches the preset")).changed() { self.changed(); }
                    ui.label(t("One click switches the preset"));
                });
                ui.label(dim(if self.graph.one_click { t("In Routing, a click on a preset uses it at once.") } else { t("In Routing, a click only picks a preset. \"Set as active\" uses it.") }));
            });
            }
            if self.part == 3 {
            panel(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(l) = &self.logo { ui.image((l.id(), Vec2::splat(52.))); }
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        ui.label(bold(format!("MicRouting {}", update::NOW), 18.));
                        let (text, c) = match update::state() {
                            update::State::Unknown => (t("Not checked yet.").into(), DIM),
                            update::State::Looking => (t("Looking for a new version...").into(), DIM),
                            update::State::Offline => (t("GitHub did not answer. Check your internet.").into(), WARN),
                            update::State::Latest => (tr!("{}  You have the newest version.", ph::CHECK_CIRCLE), GREEN),
                            update::State::Found(r) => (tr!("Version {} is ready to install.", r.version), ACCENT),
                            update::State::Loading(r, _) => (tr!("Getting version {}.", r.version), DIM),
                            update::State::Installing => (t("Installing. It opens again by itself.").into(), DIM),
                        };
                        ui.label(RichText::new(text).color(c));
                    });
                });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if matches!(update::state(), update::State::Unknown | update::State::Offline | update::State::Latest) && ui.button(tr!("{}  Check now", ph::ARROWS_CLOCKWISE)).clicked() { update::look(); }
                    self.update_button(ui);
                    if ui.button(tr!("{}  What is new", ph::ARROW_SQUARE_OUT)).clicked() { open("https://github.com/Kamikazi951/MicRouting/releases"); }
                });
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    if toggle(ui, &mut self.graph.updates, t("Look for new versions by itself")).changed() { self.changed(); }
                    ui.label(t("Look for new versions by itself"));
                });
                ui.label(dim(t("When MicRouting starts, then every 6 hours. One look is about 10 KB. It asks GitHub for the newest version number and sends nothing about you. Nothing is installed until you click Update.")));
            });
            }
        });
    }
}
