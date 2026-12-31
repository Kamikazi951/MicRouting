//! Mic filters, and a private preview to hear them.
use super::*;
use crate::{dsp::CleanSettings, engine::Preview};

const FILTERS: [(&str, &str, &str); 5] = [
    (ph::FAN, "Background noise", "Fan, hiss, keyboard and touching the mic"),
    (ph::WIND, "Breath and keys", "Lowers the mic when you are not talking"),
    (ph::VIBRATE, "Pops and rumble", "Air hitting the mic and desk bumps"),
    (ph::HOUSE, "Room echo", "Makes an empty room sound closer"),
    (ph::SPEAKER_HIGH, "Auto volume", "Raises a quiet voice, holds back a loud one"),
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tab { Filters, Tone, Effects }
/// A name, what it sounds like, the four tones, the automatic volume and the warmth.
const STYLES: [(&str, &str, &str, [f32; 4], f32, f32); 5] = [
    (ph::USER, "Plain", "Your voice as it is", [0.; 4], 0., 0.),
    (ph::MICROPHONE_STAGE, "Radio host", "Deep, close and clear", [8., -5., 6., 5.], 1., 0.8),
    (ph::FLAME, "Warm", "Soft and full", [7., 1., -3., -5.], 0.8, 1.),
    (ph::CHAT_CIRCLE, "Clear", "Easy to follow in a game", [-6., -5., 8., 4.], 0.9, 0.),
    (ph::SUN, "Bright", "Light, with more air", [-3., -3., 4., 9.], 0.8, 0.),
];
/// The styles were much weaker before 0.4.0. Whoever chose one gets it as it sounds now.
pub(super) fn renew(c: &mut CleanSettings) {
    const OLD: [([f32; 4], f32); 4] = [([6., -2.5, 4., 3.], 0.9), ([4., 1.5, -1., -2.], 0.6), ([-2., -3., 5., 2.], 0.7), ([-1., -1.5, 2.5, 6.], 0.5)];
    if c.rich == 0. && let Some(i) = OLD.iter().position(|o| *o == (c.tone, c.even)) { (c.tone, c.even, c.rich) = (STYLES[i + 1].3, STYLES[i + 1].4, STYLES[i + 1].5); }
}
const TONES: [(&str, &str); 4] = [("Bass", "How deep you sound"), ("Body", "Lower it if you sound boxy"), ("Clarity", "Easier to follow words"), ("Air", "Sparkle and S sounds")];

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
        header(ui, t("Voice"), t("Only your mic changes here, never your apps or sounds."));
        let before = self.graph.clean;
        let mut c = before;
        ui.horizontal_top(|ui| {
            if let Some(i) = segments(ui, &[(ph::SLIDERS_HORIZONTAL, t("Filters"), self.tab == Tab::Filters), (ph::EQUALIZER, t("Tone"), self.tab == Tab::Tone), (ph::MASK_HAPPY, t("Effects"), self.tab == Tab::Effects)]) { self.tab = [Tab::Filters, Tab::Tone, Tab::Effects][i]; }
            if self.tab != Tab::Filters { return; }
            ui.add_space(8.);
            let sets = [CleanSettings::NATURAL, CleanSettings::CLEAN, CleanSettings::NOISY_ROOM].map(|s| CleanSettings { tone: c.tone, even: c.even, rich: c.rich, ..s }); // the tone is a choice of its own
            let sets = [sets[0], sets[1], sets[2], CleanSettings::OFF]; // but "All off" means all
            if let Some(i) = segments(ui, &[(ph::LEAF, t("Natural"), c == sets[0]), (ph::SPARKLE, t("Clean"), c == sets[1]), (ph::FAN, t("Noisy room"), c == sets[2]), (ph::PROHIBIT, t("All off"), c == sets[3])]) { c = sets[i]; }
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
        let now = STYLES.iter().find(|s| (s.3, s.4, s.5) == (c.tone, c.even, c.rich)).map(|s| s.1);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let w = (ui.available_width() - 32.) / 5.;
            for (icon, name, about, tone, even, rich) in STYLES { if style(ui, w, icon, t(name), now == Some(name)).on_hover_text(t(about)).clicked() { (c.tone, c.even, c.rich) = (tone, even, rich); } }
        });
        curve(ui, &c.tone, self.mic_level[1], STYLES.iter().find(|s| Some(s.1) == now).map_or(t("Your own mix"), |s| t(s.2)));
        ui.add_space(4.);
        for ((name, about), v) in TONES.into_iter().zip(&mut c.tone) {
            let value = if *v == 0. { "0 dB".into() } else { format!("{v:+.1} dB") };
            row(ui, t(name), t(about), value, |ui, width| {
                let mut k = (*v + 12.) / 24.;
                if slide_from(ui, &mut k, 1., width, 0.5).on_hover_text(t("Double-click for the middle")).double_clicked() { k = 0.5; }
                *v = (k * 48.).round() / 2. - 12.;
            });
        }
        row(ui, t("Warmth"), t("Makes a thin mic bigger"), if c.rich == 0. { t("Off").into() } else { format!("{:.0}%", c.rich * 100.) }, |ui, width| { slide(ui, &mut c.rich, 1., width); });
        ui.add_space(9.);
        self.filter(ui, 4, &mut c.even);
    }
    fn effects(&mut self, ui: &mut egui::Ui) {
        ui.label(bold(t("Change your voice"), 16.));
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        let size = vec2((ui.available_width() - 16.) / 3., 104.);
        for row in EFFECTS.chunks(3) {
            ui.horizontal(|ui| for &(icon, name, about, e) in row {
                let (name, about) = (t(name), t(about));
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
        ui.label(dim(t("Goes back to Normal when MicRouting starts again, so you never join a call as a robot by accident.")));
    }
    fn filter(&mut self, ui: &mut egui::Ui, i: usize, v: &mut f32) {
        let (icon, name, about) = (FILTERS[i].0, t(FILTERS[i].1), t(FILTERS[i].2));
        let raised = if i == 4 && *v > 0. { self.engine.shared.raised.get().round() } else { 0. };
        let about = if raised > 0. { RichText::new(tr!("Raising you {} dB now", raised)).small().color(ACCENT) } else if raised < 0. { RichText::new(tr!("Holding you back {} dB now", -raised)).small().color(ACCENT) } else { dim(about) };
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
        glyph(ui, Rect::from_min_size(row.min, Vec2::splat(34.)), icon, if *v > 0. { ACCENT } else { OFF });
        at(ui, Rect::from_min_max(row.min + vec2(44., -2.), pos2(row.right() - 50., row.bottom())), ("filter", i), Layout::top_down(Align::Min), |ui| { ui.spacing_mut().item_spacing.y = 0.; ui.label(bold(name, 14.5)); ui.add(Label::new(about).truncate()); });
        let mut on = *v > 0.;
        if at(ui, row, ("fswitch", i), Layout::right_to_left(Align::Center), |ui| toggle(ui, &mut on, name)).changed() { if on { *v = self.last_clean[i]; } else { self.last_clean[i] = *v; *v = 0.; } }
        ui.horizontal(|ui| {
            let width = row.width() - 100.;
            ui.add_space(36.);
            slide(ui, v, 1., width);
            ui.label(dim(if *v == 0. { t("Off").into() } else { format!("{:.0}%", *v * 100.) }));
        });
    }
    fn make_video(&mut self) {
        let ((tx, rx), sides, folder, sign) = (mpsc::channel(), self.engine.preview_sides(), self.rec_folder(), self.sign);
        self.video = Some(rx);
        std::thread::spawn(move || {
            let _ = wasapi::initialize_mta().ok();
            let (before, after) = sides();
            let path = folder.join(format!("{} before and after.mp4", stamp()));
            let _ = tx.send(fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|()| crate::video::save(&path, &before, &after, sign)).map(|()| path));
        });
    }
    pub(super) fn video_ready(&mut self) {
        let Some(got) = self.video.as_ref().map(|rx| rx.try_recv()) else { return };
        if got == Err(mpsc::TryRecvError::Empty) { return; }
        self.video = None;
        match got {
            Ok(Ok(p)) => { self.say(tr!("Video saved: {}", p.display())); let _ = std::os::windows::process::CommandExt::raw_arg(&mut std::process::Command::new("explorer.exe"), format!("/select,\"{}\"", p.display())).spawn(); }
            Ok(Err(why)) => self.say(why),
            Err(_) => self.say(t("The video could not be made.")),
        }
    }
    fn preview(&mut self, ui: &mut egui::Ui) {
        let sh = self.engine.shared.clone();
        ui.label(bold(t("Hear yourself"), 16.));
        ui.label(dim(t("Your mic"))); meter(ui, self.mic_level[0], true);
        ui.label(dim(t("After changes"))); meter(ui, self.mic_level[1], true);
        ui.add_space(8.);
        let live = self.engine.listen;
        let wide = vec2(ui.available_width(), 38.);
        let b = Button::new(RichText::new(if live { tr!("{}  Stop listening", ph::STOP) } else { tr!("{}  Listen live", ph::HEADPHONES) }).color(BG)).fill(if live { RED } else { ACCENT });
        if ui.add_enabled_ui(live || self.mic_live(), |ui| ui.add_sized(wide, b).on_disabled_hover_text(t("No mic connected."))).inner.clicked() { self.engine.preview_stop(); self.listen(!live); }
        if live && self.headphones_silent() { ui.label(warn(t("No sound? Choose your headphones in Settings."))); }
        else { ui.label(dim(if live { t("Talk and move the sliders. You hear yourself a moment late.") } else { t("Use headphones, not speakers.") })); }
        ui.add_space(8.);
        ui.label(bold(t("Or record and compare"), 14.5));
        let p = self.engine.preview();
        let wide = vec2(ui.available_width(), 38.);
        match p {
            Preview::Recording => { ui.add_sized(wide, Label::new(RichText::new(format!("Talk now… {:.0}", (5. - self.engine.preview_progress() * 5.).ceil())).size(17.).color(RED))); }
            Preview::Playing => { if ui.add_sized(wide, Button::new(tr!("{}  Stop", ph::STOP))).clicked() { self.engine.preview_stop(); } }
            Preview::Ready => { if ui.add_sized(wide, Button::new(tr!("{}  Play", ph::PLAY))).clicked() { self.listen(false); self.engine.preview_play(); } }
            Preview::Empty => { if ui.add_enabled_ui(self.mic_live(), |ui| ui.add_sized(wide, Button::new(tr!("{}  Record 5 seconds", ph::RECORD))).on_disabled_hover_text(t("No mic connected."))).inner.clicked() { self.engine.preview_record(); } }
        }
        ui.add(egui::ProgressBar::new(if p == Preview::Empty { 0. } else { self.engine.preview_progress() }).desired_height(5.).fill(ACCENT));
        if matches!(p, Preview::Ready | Preview::Playing) {
            let mut b = sh.preview_before.load(Relaxed);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b, true, t("Before"));
                ui.selectable_value(&mut b, false, t("After"));
                if p == Preview::Ready && ui.button(t("Record again")).clicked() { self.engine.preview_record(); }
            });
            sh.preview_before.store(b, Relaxed);
            let b = Button::new(if self.video.is_some() { t("Making the video…").into() } else { tr!("{}  Save as a video", ph::VIDEO_CAMERA) });
            if ui.add_enabled_ui(self.video.is_none(), |ui| ui.add_sized(vec2(ui.available_width(), 38.), b)).inner.on_hover_text(t("Ten seconds, before and then after, ready to post. It stays on your PC until you share it.")).clicked() { self.make_video(); }
            ui.checkbox(&mut self.sign, dim(t("With \"Made with MicRouting\"")));
        }
        if sh.preview_failed.load(Relaxed) { ui.label(warn(t("Could not play. Choose your headphones in Settings."))); }
        let sent = self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Discord) > 0.);
        if self.engine.testing { ui.label(warn(t("Friends do not hear you while you test."))); }
        else if p == Preview::Playing { ui.label(dim(t("Only you hear this."))); }
        else if sent { ui.label(dim(t("Friends hear this voice now. Listening live or recording here stops that until you finish."))); }
        ui.label(dim(t("Loud breath? Put the mic a little to the side of your mouth.")));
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
/// A name and what it does on the left, its slider beside it.
fn row(ui: &mut egui::Ui, name: &str, about: &str, value: String, slider: impl FnOnce(&mut egui::Ui, f32)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    at(ui, Rect::from_min_size(r.min, vec2(156., 38.)), (name, 0), Layout::top_down(Align::Min), |ui| { ui.spacing_mut().item_spacing.y = 0.; ui.label(bold(name, 14.5)); ui.add(Label::new(dim(about)).truncate()); });
    at(ui, Rect::from_min_max(pos2(r.left() + 164., r.top()), r.max), (name, 1), Layout::left_to_right(Align::Center), |ui| { slider(ui, r.width() - 164. - 64.); ui.label(dim(value)); });
}
/// What the tone controls do from deep to high. It glides to a new style, and glows with your voice.
fn curve(ui: &mut egui::Ui, tone: &[f32; 4], level: f32, about: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 92.), Sense::hover());
    let tone: [f32; 4] = std::array::from_fn(|i| glide(ui, ("tone", i), tone[i] * 20.) / 20.);
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 12., FIELD);
    let middle = r.center().y + 8.;
    p.text(r.min + vec2(12., 8.), Align2::LEFT_TOP, about, FontId::proportional(12.), DIM);
    p.hline(r.shrink(12.).x_range(), middle, Stroke::new(1., OFF));
    let line: Vec<_> = (0..=80).map(|i| {
        let t = i as f32 / 80.;
        pos2(egui::lerp(r.left() + 12. ..=r.right() - 12., t), middle - crate::dsp::tone_at(&tone, 50. * 320f32.powf(t)) * 2.6)
    }).collect();
    let glow = ACCENT.gamma_multiply(0.14 + 0.4 * ((20. * level.max(1e-6).log10() + 50.) / 50.).clamp(0., 1.));
    let mut fill = egui::Mesh::default(); // one shape, or the seams between small ones show
    for (i, q) in line.iter().enumerate() {
        fill.colored_vertex(*q, glow);
        fill.colored_vertex(pos2(q.x, middle), glow);
        if i > 0 { let k = i as u32 * 2; fill.add_triangle(k - 2, k - 1, k); fill.add_triangle(k - 1, k, k + 1); }
    }
    p.add(fill);
    p.add(egui::Shape::line(line, Stroke::new(2.5, ACCENT)));
}

#[test]
fn an_old_style_becomes_the_new_one_and_an_own_mix_stays() {
    let mut c = CleanSettings { tone: [6., -2.5, 4., 3.], even: 0.9, ..CleanSettings::NATURAL };
    renew(&mut c);
    assert_eq!((c.tone, c.even, c.rich, c.noise), (STYLES[1].3, STYLES[1].4, STYLES[1].5, CleanSettings::NATURAL.noise));
    let own = CleanSettings { tone: [6., 0., 4., 3.], ..c };
    let mut c = own;
    renew(&mut c);
    assert_eq!(c, own);
}
