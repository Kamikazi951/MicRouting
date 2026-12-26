//! Mic filters, and a private preview to hear them.
use super::*;
use crate::{dsp::CleanSettings, engine::Preview};

const FILTERS: [(&str, &str, &str); 5] = [
    (ph::FAN, "Background noise", "Fan, hiss, street and part of the keyboard"),
    (ph::WIND, "Breath and keys", "Lowers the mic when you are not talking"),
    (ph::VIBRATE, "Pops and rumble", "Air hitting the mic and desk bumps"),
    (ph::HOUSE, "Room echo", "Makes an empty room sound closer"),
    (ph::EQUALIZER, "Even volume", "Quiet and loud words come closer together"),
];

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
        ui.horizontal(|ui| for (tab, name) in [(false, format!("{}  Filters", ph::SLIDERS_HORIZONTAL)), (true, format!("{}  Effects", ph::MASK_HAPPY))] { if ui.add(chip(name, self.effects == tab)).clicked() { self.effects = tab; } });
        ui.add_space(6.);
        let before = self.graph.clean;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut c = before;
            if !self.effects { ui.horizontal(|ui| for (icon, n, p) in [(ph::LEAF, "Natural", CleanSettings::NATURAL), (ph::SPARKLE, "Clean", CleanSettings::CLEAN), (ph::FAN, "Noisy room", CleanSettings::NOISY_ROOM), (ph::PROHIBIT, "All off", CleanSettings::OFF)] {
                if ui.add(Button::new(format!("{icon}  {n}")).selected(c == p).min_size(vec2(112., 34.)).corner_radius(10)).clicked() { c = p; }
            });
            ui.add_space(6.); }
            let (w, side) = (ui.available_width(), 300.);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.;
                ui.allocate_ui_with_layout(vec2(w - side - 16., 0.), Layout::top_down(Align::Min), |ui| panel(ui, |ui| if self.effects { self.effects(ui) } else {
                    for (i, v) in [&mut c.noise, &mut c.breath, &mut c.rumble, &mut c.echo, &mut c.even].into_iter().enumerate() { if i > 0 { ui.add_space(9.); } self.filter(ui, i, v); }
                }));
                ui.allocate_ui_with_layout(vec2(side, 0.), Layout::top_down(Align::Min), |ui| panel(ui, |ui| self.preview(ui)));
            });
            if c != before { self.graph.clean = c; self.changed(); }
        });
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
                ui.painter().rect(r, 11., if on { PICKED } else if resp.hovered() { FIELD } else { SIDE }, Stroke::new(1., if on { ACCENT } else { EDGE }), StrokeKind::Inside);
                focus_ring(ui, &resp, r);
                ui.painter().text(r.center() - vec2(0., 24.), Align2::CENTER_CENTER, icon, FontId::proportional(26.), if on { ACCENT } else { DIM });
                ui.painter().text(r.center() + vec2(0., 10.), Align2::CENTER_CENTER, name, bold_font(14.5), TEXT);
                ui.painter().text(r.center() + vec2(0., 31.), Align2::CENTER_CENTER, about, FontId::proportional(11.5), DIM);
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
