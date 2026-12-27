//! Mic filters, and a private preview to hear them.
use super::*;
use crate::{dsp::CleanSettings, engine::Preview};

const FILTERS: [(&str, &str, &str); 5] = [
    (ph::FAN, "Background noise", "Fan, hiss, keyboard and touching the mic"),
    (ph::WIND, "Breath and keys", "Lowers the mic when you are not talking"),
    (ph::VIBRATE, "Pops and rumble", "Air hitting the mic and desk bumps"),
    (ph::HOUSE, "Room echo", "Makes an empty room sound closer"),
    (ph::SPEAKER_HIGH, "Auto volume", "Lifts a quiet voice, holds back a loud one"),
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tab { Filters, Tone, Effects }
/// A name, what it sounds like, the four tones and the automatic volume.
const STYLES: [(&str, &str, &str, [f32; 4], f32); 5] = [
    (ph::USER, "Plain", "Your voice as it is", [0.; 4], 0.),
    (ph::MICROPHONE_STAGE, "Radio host", "Deep, close and clear", [6., -2.5, 4., 3.], 0.9),
    (ph::FLAME, "Warm", "Soft and full", [4., 1.5, -1., -2.], 0.6),
    (ph::CHAT_CIRCLE, "Clear", "Easy to follow in a game", [-2., -3., 5., 2.], 0.7),
    (ph::SUN, "Bright", "Light, with more air", [-1., -1.5, 2.5, 6.], 0.5),
];
const TONES: [(&str, &str); 4] = [("Bass", "Depth and warmth"), ("Body", "Less of it sounds less boxy"), ("Clarity", "Words are easier to follow"), ("Air", "Sparkle, and the S sounds")];

const EFFECTS: [(&str, &str, &str, Effect); 9] = [
    (ph::USER, "Normal", "Just your cleaned voice", Effect::Normal),
    (ph::ARROW_DOWN, "Deep", "A lower voice", Effect::Deep),
    (ph::GHOST, "Monster", "Very low and big", Effect::Monster),
    (ph::ARROW_UP, "High", "A higher voice", Effect::High),
    (ph::BALLOON, "Chipmunk", "Tiny and fast", Effect::Chipmunk),
    (ph::ROBOT, "Robot", "One flat machine tone", Effect::Robot),
    (ph::PLANET, "Alien", "Not from this planet", Effect::Alien),
    (ph::RADIO, "Radio", "An old walkie-talkie", Effect::Radio),
    (ph::MOUNTAINS, "Echo", "A mountain shout", Effect::Echo),
];

impl App {
    pub(super) fn voice(&mut self, ui: &mut egui::Ui) {
        header(ui, "Voice", "Only your mic changes here, never your apps or sounds.");
        let before = self.graph.clean;
        let mut c = before;
        ui.horizontal_top(|ui| {
            if let Some(i) = segments(ui, &[(ph::SLIDERS_HORIZONTAL, "Filters", self.tab == Tab::Filters), (ph::EQUALIZER, "Tone", self.tab == Tab::Tone), (ph::MASK_HAPPY, "Effects", self.tab == Tab::Effects)]) { self.tab = [Tab::Filters, Tab::Tone, Tab::Effects][i]; }
            if self.tab != Tab::Filters { return; }
            ui.add_space(8.);
            let sets = [CleanSettings::NATURAL, CleanSettings::CLEAN, CleanSettings::NOISY_ROOM].map(|s| CleanSettings { tone: c.tone, even: c.even, ..s }); // the tone is a choice of its own
            let sets = [sets[0], sets[1], sets[2], CleanSettings::OFF]; // but "All off" means all
            if let Some(i) = segments(ui, &[(ph::LEAF, "Natural", c == sets[0]), (ph::SPARKLE, "Clean", c == sets[1]), (ph::FAN, "Noisy room", c == sets[2]), (ph::PROHIBIT, "All off", c == sets[3])]) { c = sets[i]; }
        });
        ui.add_space(6.);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (w, side) = (ui.available_width(), 300.);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                ui.allocate_ui_with_layout(vec2(w - side - 16., 0.), Layout::top_down(Align::Min), |ui| panel(ui, |ui| match self.tab { Tab::Effects => self.effects(ui), Tab::Tone => self.tone(ui, &mut c), Tab::Filters =>
                    for (i, v) in [&mut c.noise, &mut c.breath, &mut c.rumble, &mut c.echo].into_iter().enumerate() { if i > 0 { ui.add_space(9.); } self.filter(ui, i, v); }
                }));
                ui.allocate_ui_with_layout(vec2(side, 0.), Layout::top_down(Align::Min), |ui| panel(ui, |ui| self.preview(ui)));
            });
            if c != before { self.graph.clean = c; self.changed(); }
        });
    }
    fn tone(&mut self, ui: &mut egui::Ui, c: &mut CleanSettings) {
        let now = STYLES.iter().find(|s| s.3 == c.tone && s.4 == c.even).map(|s| s.1);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let w = (ui.available_width() - 32.) / 5.;
            for (icon, name, about, tone, even) in STYLES { if style(ui, w, icon, name, now == Some(name)).on_hover_text(about).clicked() { (c.tone, c.even) = (tone, even); } }
        });
        ui.label(dim(STYLES.iter().find(|s| Some(s.1) == now).map_or("Your own mix", |s| s.2)));
        ui.add_space(6.);
        for ((name, about), v) in TONES.into_iter().zip(&mut c.tone) {
            ui.horizontal(|ui| {
                ui.label(bold(name, 14.5));
                ui.label(dim(about));
            });
            ui.horizontal(|ui| {
                let width = ui.available_width() - 64.;
                let mut k = (*v + 12.) / 24.;
                if slide_from(ui, &mut k, 1., width, 0.5).on_hover_text("Double-click for the middle").double_clicked() { k = 0.5; }
                *v = (k * 48.).round() / 2. - 12.;
                ui.label(dim(if *v == 0. { "0 dB".into() } else { format!("{v:+.1} dB") }));
            });
            ui.add_space(3.);
        }
        ui.add_space(6.);
        self.filter(ui, 4, &mut c.even);
    }
    fn effects(&mut self, ui: &mut egui::Ui) {
        ui.label(bold("Change your voice", 16.));
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        let size = vec2((ui.available_width() - 16.) / 3., 104.);
        for row in EFFECTS.chunks(3) {
            ui.horizontal(|ui| for &(icon, name, about, e) in row {
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                let on = self.graph.effect == e;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                ui.painter().rect_filled(r, 14., if on { ACCENT } else if resp.hovered() { RAISED } else { FIELD });
                let c = |other| if on { BG } else { other };
                focus_ring(ui, &resp, r);
                ui.painter().text(r.center() - vec2(0., 24.), Align2::CENTER_CENTER, icon, FontId::proportional(26.), c(TEXT));
                ui.painter().text(r.center() + vec2(0., 10.), Align2::CENTER_CENTER, name, bold_font(14.5), c(TEXT));
                ui.painter().text(r.center() + vec2(0., 31.), Align2::CENTER_CENTER, about, FontId::proportional(11.5), c(DIM));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.graph.effect = e; self.engine.sync(&self.graph); }
            });
        }
        ui.label(dim("Goes back to Normal when MicRouting starts again, so you never join a call as a robot by accident."));
    }
    fn filter(&mut self, ui: &mut egui::Ui, i: usize, v: &mut f32) {
        let (icon, name, about) = FILTERS[i];
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        glyph(ui, Rect::from_min_size(row.min, Vec2::splat(34.)), icon, if *v > 0. { ACCENT } else { OFF });
        at(ui, Rect::from_min_max(row.min + vec2(44., -2.), pos2(row.right() - 50., row.bottom())), ("filter", i), Layout::top_down(Align::Min), |ui| { ui.spacing_mut().item_spacing.y = 0.; ui.label(bold(name, 14.5)); ui.add(Label::new(dim(about)).truncate()); });
        let mut on = *v > 0.;
        if at(ui, row, ("fswitch", i), Layout::right_to_left(Align::Center), |ui| toggle(ui, &mut on, name)).changed() { if on { *v = self.last_clean[i]; } else { self.last_clean[i] = *v; *v = 0.; } }
        ui.horizontal(|ui| {
            let width = row.width() - 100.;
            ui.add_space(36.);
            slide(ui, v, 1., width);
            ui.label(dim(if *v == 0. { "Off".into() } else { format!("{:.0}%", *v * 100.) }));
        });
    }
    fn preview(&mut self, ui: &mut egui::Ui) {
        let sh = self.engine.shared.clone();
        ui.label(bold("Hear yourself", 16.));
        ui.label(dim("Your mic")); meter(ui, self.mic_level[0], true);
        ui.label(dim("After changes")); meter(ui, self.mic_level[1], true);
        ui.add_space(8.);
        let live = self.engine.listen;
        let wide = vec2(ui.available_width(), 38.);
        let b = Button::new(RichText::new(if live { format!("{}  Stop listening", ph::STOP) } else { format!("{}  Listen live", ph::HEADPHONES) }).color(BG)).fill(if live { RED } else { ACCENT });
        if ui.add_enabled_ui(live || self.mic_live(), |ui| ui.add_sized(wide, b).on_disabled_hover_text("No mic connected.")).inner.clicked() { self.engine.preview_stop(); self.listen(!live); }
        if live && self.headphones_silent() { ui.label(warn("No sound? Choose your headphones in Settings.")); }
        else { ui.label(dim(if live { "Talk and move the sliders. You hear yourself a moment late." } else { "Use headphones, not speakers." })); }
        ui.add_space(8.);
        ui.label(bold("Or record and compare", 14.5));
        let p = self.engine.preview();
        let wide = vec2(ui.available_width(), 38.);
        match p {
            Preview::Recording => { ui.add_sized(wide, Label::new(RichText::new(format!("Talk now… {:.0}", (5. - self.engine.preview_progress() * 5.).ceil())).size(17.).color(RED))); }
            Preview::Playing => { if ui.add_sized(wide, Button::new(format!("{}  Stop", ph::STOP))).clicked() { self.engine.preview_stop(); } }
            Preview::Ready => { if ui.add_sized(wide, Button::new(format!("{}  Play", ph::PLAY))).clicked() { self.listen(false); self.engine.preview_play(); } }
            Preview::Empty => { if ui.add_enabled_ui(self.mic_live(), |ui| ui.add_sized(wide, Button::new(format!("{}  Record 5 seconds", ph::RECORD))).on_disabled_hover_text("No mic connected.")).inner.clicked() { self.engine.preview_record(); } }
        }
        ui.add(egui::ProgressBar::new(if p == Preview::Empty { 0. } else { self.engine.preview_progress() }).desired_height(5.).fill(ACCENT));
        if matches!(p, Preview::Ready | Preview::Playing) {
            let mut b = sh.preview_before.load(Relaxed);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b, true, "Before");
                ui.selectable_value(&mut b, false, "After");
                if p == Preview::Ready && ui.button("Record again").clicked() { self.engine.preview_record(); }
            });
            sh.preview_before.store(b, Relaxed);
        }
        if sh.preview_failed.load(Relaxed) { ui.label(warn("Could not play. Choose your headphones in Settings.")); }
        let sent = self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Discord) > 0.);
        if self.engine.testing { ui.label(warn("Friends do not hear you while you test.")); }
        else if p == Preview::Playing { ui.label(dim("Only you hear this.")); }
        else if sent { ui.label(dim("Friends hear this voice now. Listening live or recording here stops that until you finish.")); }
        ui.label(dim("Loud breath? Put the mic a little to the side of your mouth."));
    }
}

fn style(ui: &mut egui::Ui, w: f32, icon: &str, name: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 72.), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    ui.painter().rect_filled(r, 14., if on { ACCENT } else if resp.hovered() { RAISED } else { FIELD });
    focus_ring(ui, &resp, r);
    let c = if on { BG } else { TEXT };
    ui.painter().text(r.center() - vec2(0., 11.), Align2::CENTER_CENTER, icon, FontId::proportional(23.), c);
    ui.painter().text(r.center() + vec2(0., 17.), Align2::CENTER_CENTER, name, if on { bold_font(13.) } else { FontId::proportional(13.) }, c);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
