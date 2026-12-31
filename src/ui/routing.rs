//! Sources on the left, outputs on the right, wires between them.
use super::*;
use crate::graph::OUTPUTS;
use eframe::egui::{Shape, epaint::CubicBezierShape};

const SRC: Vec2 = vec2(290., 106.);
const OUT: Vec2 = vec2(230., 92.);
const PITCH: f32 = 120.;

/// Free places for cards: dragged ones stay put, the rest take the first gap in their column.
fn place(pos: &[Option<[f32; 2]>], size: Vec2, x: f32, top: f32, taken: &mut Vec<Rect>) -> Vec<Rect> {
    pos.iter().map(|p| {
        let r = p.map_or_else(|| (0..).map(|k| Rect::from_min_size(pos2(x, top + k as f32 * PITCH), size)).find(|r| !taken.iter().any(|t| t.intersects(*r))).unwrap(), |p| Rect::from_min_size(p.into(), size));
        if p.is_none() { taken.push(r); }
        r
    }).collect()
}

impl App {
    pub(super) fn routing(&mut self, ui: &mut egui::Ui) {
        let moved = self.graph.sources.iter().any(|s| s.pos.is_some()) || self.graph.output_pos.iter().any(Option::is_some);
        ui.horizontal_top(|ui| {
            header(ui, "Routing", "Drag from a dot to connect. Drag a card to move it.");
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if ui.add(primary(format!("{}  Add an app", ph::PLUS))).clicked() { self.adding = true; }
                if moved && ui.button(format!("{}  Tidy up", ph::SPARKLE)).on_hover_text("Put every card back in line.").clicked() {
                    for s in &mut self.graph.sources { s.pos = None; }
                    self.graph.output_pos = [None; 3];
                    self.changed();
                }
            });
        });
        ui.add_space(6.);
        self.presets(ui);
        if !self.snap.cable_users.is_empty() && !self.engine.shared.pc_into_cable.load(Relaxed) {
            let who = self.snap.cable_users.join(", ");
            ui.add(Label::new(warn(format!("{}  {who} plays straight into the virtual mic, so your friends hear it. In {who}, choose your headphones as output.", ph::WARNING))).wrap());
        }
        if !self.snap.missing_out.is_empty() && self.engine.shared.cable.load(Relaxed) {
            let who = self.snap.missing_out.join(", ");
            ui.add(Label::new(warn(format!("{}  {who} listens to your real mic, so friends do not hear your filters, effects or sounds, and the mute button here does not reach it. In {who}, choose {} as the input device.", ph::WARNING, self.output_name(0)))).wrap());
        }
        ui.add_space(8.);
        let room = ui.available_height() - 46.;
        egui::ScrollArea::both().max_height(room).auto_shrink(false).show(ui, |ui| self.map(ui));
        self.playing_now(ui);
    }
    fn map(&mut self, ui: &mut egui::Ui) {
        let ids: Vec<u32> = self.graph.sources.iter().map(|s| s.id).collect();
        let spots: Vec<_> = self.graph.sources.iter().map(|s| s.pos).collect();
        let view = ui.available_size();
        let mut taken: Vec<Rect> = spots.iter().flatten().map(|p| Rect::from_min_size((*p).into(), SRC)).chain(self.graph.output_pos.iter().flatten().map(|p| Rect::from_min_size((*p).into(), OUT))).collect();
        let src = place(&spots, SRC, 0., 0., &mut taken);
        let out = place(&self.graph.output_pos, OUT, (view.x - OUT.x).max(SRC.x + 120.), 7., &mut taken);
        let far = src.iter().chain(&out).fold(Pos2::ZERO, |m, r| m.max(r.max));
        let (area, _) = ui.allocate_exact_size(view.max(far.to_vec2()), Sense::hover());
        let (src, out): (Vec<Rect>, Vec<Rect>) = (src.iter().map(|r| r.translate(area.min.to_vec2())).collect(), out.iter().map(|r| r.translate(area.min.to_vec2())).collect());
        let from: Vec<Pos2> = src.iter().map(|r| r.right_center()).collect();
        let to = [0, 1, 2].map(|i| out[i].left_center());

        let cards: Vec<Rect> = src.iter().chain(&out).copied().collect();
        self.wires(ui, &from, &to, &cards);
        // Registered before what is on the cards, so buttons and sliders keep working.
        for (i, r) in cards.iter().enumerate() {
            let id = match ids.get(i) { Some(id) => Id::unique(("card", *id)), None => Id::unique(("output card", i - ids.len())) };
            let d = ui.interact(*r, id, Sense::drag());
            if d.drag_started() { // keep the others where they are
                for (s, r) in self.graph.sources.iter_mut().zip(&src) { s.pos = Some((r.min - area.min).into()); }
                for (p, r) in self.graph.output_pos.iter_mut().zip(&out) { *p = Some((r.min - area.min).into()); }
            }
            if !d.dragged() && !d.drag_stopped() { continue; }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let p = if i < ids.len() { &mut self.graph.sources[i].pos } else { &mut self.graph.output_pos[i - ids.len()] };
            let snap = |v: f32| if d.drag_stopped() { (v / 10.).round() * 10. } else { v };
            if let Some([x, y]) = p { *x = snap((*x + d.drag_delta().x).clamp(0., 4000.)); *y = snap((*y + d.drag_delta().y).clamp(0., 4000.)); }
            if d.drag_stopped() { self.changed(); }
        }
        for (r, id) in src.iter().zip(&ids) { self.source_card(ui, *id, *r); }
        for (i, r) in out.iter().enumerate() { self.output_card(ui, i, *r); }
        for (p, &id) in from.iter().zip(&ids) {
            let r = ui.interact(Rect::from_center_size(*p, Vec2::splat(28.)), Id::unique(("port", id)), Sense::drag()).on_hover_text("Drag to an output").on_hover_cursor(egui::CursorIcon::Grab);
            if r.drag_started() { self.drag = Some(id); }
            ui.painter().circle(*p, if r.hovered() { 9. } else { 7. }, ACCENT, Stroke::new(3., BG));
        }
        let mouse = ui.input(|i| i.pointer.interact_pos());
        let aim = mouse.and_then(|m| (0..3).find(|&i| out[i].expand(12.).contains(m)));
        for (i, p) in to.iter().enumerate() { ui.painter().circle(*p, if self.drag.is_some() && aim == Some(i) { 11. } else { 7. }, if self.drag.is_some() { ACCENT } else { DIM }, Stroke::new(3., BG)); }
        if let (Some(id), Some(m)) = (self.drag, mouse) {
            let Some(i) = ids.iter().position(|x| *x == id) else { self.drag = None; return };
            let refused = aim.and_then(|a| self.graph.refusal(id, OUTPUTS[a]));
            ui.painter().add(Shape::line(curve(from[i], aim.map_or(m, |a| to[a])), Stroke::new(3., if refused.is_some() { RED } else { ACCENT })));
            if let Some(why) = refused { ui.painter().text(m + vec2(0., -18.), Align2::CENTER_BOTTOM, why, FontId::proportional(14.), RED); }
            if ui.input(|i| i.pointer.any_released()) { self.drag = None; if let Some(a) = aim { self.connect(id, OUTPUTS[a]); } }
        }
    }
    /// Programs making sound that have no card yet: one click adds them.
    fn playing_now(&mut self, ui: &mut egui::Ui) {
        let fresh: Vec<(String, String)> = self.snap.apps.iter().filter(|a| a.playing && !self.has_card(&a.exe)).take(4).map(|a| (a.exe.clone(), a.name.clone())).collect();
        if fresh.is_empty() { return; }
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.label(dim("Playing now:"));
            for (exe, name) in &fresh {
                let b = ui.add(Button::new(format!("       {}   {}", short(name, 18), ph::PLUS)).min_size(vec2(0., 34.))).on_hover_text("Add it to the map");
                self.app_icon(ui, Rect::from_center_size(b.rect.left_center() + vec2(21., 0.), Vec2::splat(20.)), exe, true);
                if b.clicked() { pick = Some((exe.clone(), name.clone())); }
            }
        });
        if let Some((exe, name)) = pick { self.graph.add_app(&exe, &name); self.changed(); }
    }
    pub(super) fn has_card(&self, exe: &str) -> bool { self.graph.sources.iter().any(|s| matches!(&s.kind, Kind::App { exe: e } if same_app(e, exe))) }

    fn source_card(&mut self, ui: &mut egui::Ui, id: u32, rect: Rect) {
        let Some(mut s) = self.graph.source(id).cloned() else { return };
        let before = s.clone();
        let is_mic = matches!(s.kind, Kind::Mic { .. });
        let (live, failed, opening, paused, mic) = self.engine.slot(id).map_or_else(Default::default, |x| (x.live.load(Relaxed), x.failed.load(Relaxed), x.opening.load(Relaxed), x.paused.lock().unwrap().clone(), x.device.lock().unwrap().clone()));
        let level = self.src_level.get(&id).copied().unwrap_or(0.);
        let on = s.on && live;
        card(ui, rect, on, EDGE);
        let r = rect.shrink2(vec2(14., 13.));
        let icon = Rect::from_min_size(r.min, Vec2::splat(34.));
        self.source_icon(ui, icon, &s.kind, on);
        let mut remove = false;
        at(ui, Rect::from_min_max(pos2(icon.right() + 10., r.top() - 3.), pos2(r.right() - 74., r.top() + 38.)), ("text", id), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            self.name(ui, Id::unique(("name", id)), &mut s.name, 130.);
            let line = |ui: &mut egui::Ui, t: RichText, tip: &str| { let r = ui.add(Label::new(t).truncate()); if !tip.is_empty() { r.on_hover_text(tip); } };
            if is_mic {
                if !s.on && !self.snap.missing_out.is_empty() { line(ui, warn("Muted only in MicRouting"), "Another program listens to your real mic."); }
                else if !s.on { line(ui, warn("Muted: nobody hears you"), "Silent in every program that uses the virtual mic, and in recordings."); }
                else if live && self.graph.effect != Effect::Normal { line(ui, RichText::new(format!("{:?} voice is on", self.graph.effect)).small().color(ACCENT), "Change it in Voice."); }
                else if live { line(ui, dim(mic.as_str()), &mic); } else if failed { line(ui, warn("No sound from this mic"), "See Settings for what to check."); } else { line(ui, warn("Not connected"), "Choose another mic in Settings."); }
            } else if let Some(child) = paused { line(ui, warn(format!("Paused: it opened {child}")), &format!("{child} was opened from here, so its sound would go along. Close {child} and open it from the Start menu.")); }
            else if failed { line(ui, warn("Windows blocks this app"), "Windows does not let other programs hear this app."); }
            else if opening { line(ui, dim("Connecting…"), "Waiting for Windows to share this app's sound."); }
            else if !live { line(ui, dim("Closed"), "Connects by itself when you open it."); }
            else if !self.graph.wires.iter().any(|w| w.from == id) {
                let to = if self.graph.refusal(id, Output::Discord).is_none() { Output::Discord } else { Output::Recorder };
                if ui.add(Button::new(RichText::new(format!("Send to {}", self.output_name(to as usize))).small().color(ACCENT)).frame(false)).clicked() { self.connect(id, to); }
            } else { line(ui, dim(if s.duck { "Lower while you talk" } else if level > 0.003 { "Playing" } else { "Quiet" }), ""); }
        });
        at(ui, Rect::from_min_max(pos2(r.right() - 74., r.top()), pos2(r.right(), r.top() + 30.)), ("switch", id), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(5., 4.);
            let label = format!("{} on", s.name);
            toggle(ui, &mut s.on, &label).on_hover_text(if s.on { "On. Click to silence everywhere." } else { "Off. Click to turn on." });
            ui.menu_button(RichText::new(ph::DOTS_THREE_VERTICAL).size(18.).color(DIM), |ui| {
                if ui.button(format!("{}  Rename", ph::PENCIL_SIMPLE)).clicked() { self.rename = Some((Id::unique(("name", id)), s.name.clone())); ui.close(); }
                for (to, icon) in OUTPUTS.into_iter().zip([ph::MICROPHONE_STAGE, ph::HEADPHONES, ph::RECORD]) {
                    if self.graph.refusal(id, to).is_some() || self.graph.wires.iter().any(|w| w.from == id && w.to == to && w.on) { continue; }
                    if ui.button(format!("{icon}  Connect to {}", self.output_name(to as usize))).clicked() { self.connect(id, to); ui.close(); }
                }
                if is_mic {
                    if ui.button(format!("{}  Filters and effects", ph::SLIDERS_HORIZONTAL)).clicked() { self.go(Page::Voice); ui.close(); }
                    if ui.button(format!("{}  Choose mic", ph::GEAR_SIX)).clicked() { self.go(Page::Settings); ui.close(); }
                    return;
                }
                if self.graph.refusal(id, Output::Discord).is_none() { ui.checkbox(&mut s.duck, "Lower it while I talk").on_hover_text("Friends hear it more quietly while you speak. What you hear does not change."); }
                if matches!(s.kind, Kind::Sounds { .. }) && ui.button(format!("{}  Open soundboard", ph::MUSIC_NOTES)).clicked() { self.go(Page::Sounds); ui.close(); }
                if ui.button(format!("{}  Remove", ph::TRASH_SIMPLE)).clicked() { remove = true; ui.close(); }
            });
        });
        at(ui, Rect::from_min_max(pos2(r.left(), r.top() + 45.), pos2(r.right(), r.top() + 67.)), ("volume", id), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(if s.volume == 0. { ph::SPEAKER_X } else { ph::SPEAKER_HIGH }).size(17.).color(DIM));
            slide(ui, &mut s.volume, 2., 176.).on_hover_text(if matches!(s.kind, Kind::Sounds { .. }) { "How loud every sound is." } else { "How loud others hear it. What you hear does not change." });
            ui.label(dim(format!("{:.0}%", s.volume * 100.)));
        });
        at(ui, Rect::from_min_max(pos2(r.left(), r.bottom() - 5.), r.max), ("meter", id), Layout::top_down(Align::Min), |ui| meter(ui, level, s.on));
        if remove { self.graph.remove(id); self.src_level.remove(&id); self.changed(); }
        else if s != before { if let Some(x) = self.graph.sources.iter_mut().find(|x| x.id == id) { *x = s; } self.changed(); }
    }

    fn output_card(&mut self, ui: &mut egui::Ui, i: usize, rect: Rect) {
        let rec = self.engine.recording().map(|r| r.started.elapsed().as_secs());
        let is_rec = OUTPUTS[i] == Output::Recorder;
        card(ui, rect, true, if is_rec && rec.is_some() { RED } else { EDGE });
        let r = rect.shrink2(vec2(16., 13.));
        let icon = Rect::from_min_size(r.min + vec2(2., 0.), Vec2::splat(34.));
        glyph(ui, icon, [ph::MICROPHONE_STAGE, ph::HEADPHONES, ph::RECORD][i], if is_rec { RED } else { ACCENT });
        at(ui, Rect::from_min_max(pos2(icon.right() + 10., r.top() - 3.), pos2(r.right(), r.top() + 38.)), ("out", i), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let mut name = self.output_name(i);
            if self.name(ui, Id::unique(("oname", i)), &mut name, 130.) { self.graph.output_names[i] = name; self.changed(); }
            let small = |ui: &mut egui::Ui, t: RichText| ui.add(Button::new(t).frame(false).truncate());
            ui.spacing_mut().button_padding = Vec2::ZERO;
            match OUTPUTS[i] {
                Output::Discord => { if self.engine.shared.cable.load(Relaxed) { if small(ui, match self.snap.listeners.as_slice() { [] => dim(crate::engine::CABLE), [one] => RichText::new(format!("{one} is listening")).small().color(ACCENT), many => RichText::new(format!("{} apps are listening", many.len())).small().color(ACCENT) }).on_hover_text(format!("The virtual mic: what Discord, games and calls hear. They list it as {}. Click for the steps.", self.cable_name())).clicked() { self.go(Page::Settings); self.steps = true; } } else if small(ui, warn("Not set up. Click here")).clicked() { self.go(Page::Settings); } }
                Output::Headphones => {
                    let t = if self.headphones_silent() { warn("No sound. Choose one") } else { dim("Only you hear this") };
                    if small(ui, t).on_hover_text(format!("Not a mic: what you wire here plays in your ears. Now: {}. Click to change it.", if self.graph.headphones.is_empty() { "the Windows default output" } else { &self.graph.headphones })).clicked() { self.go(Page::Settings); }
                }
                Output::Recorder => {
                    let t = rec.map_or(RichText::new("Record").small().color(ACCENT), |s| RichText::new(format!("{}  Stop  {}", ph::STOP, clock(s))).small().color(RED));
                    if small(ui, t).clicked() { if rec.is_some() { self.stop_record(); } else { self.start_record(); } }
                }
            }
        });
        let l = self.out_level[i];
        at(ui, Rect::from_min_max(pos2(r.left() + 2., r.bottom() - 9.), r.max), ("ometer", i), Layout::top_down(Align::Min), |ui| meter(ui, l, true));
    }

    fn app_row(&mut self, ui: &mut egui::Ui, exe: &str, name: &str, have: bool) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), if have { Sense::hover() } else { Sense::click() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !have, name));
        if !ui.is_rect_visible(r) { return resp; }
        if resp.hovered() && !have { ui.painter().rect_filled(r, 9., FIELD); }
        focus_ring(ui, &resp, r);
        self.app_icon(ui, Rect::from_center_size(r.left_center() + vec2(20., 0.), Vec2::splat(26.)), exe, !have);
        ui.painter().text(r.left_center() + vec2(44., 0.), Align2::LEFT_CENTER, short(name, 30), FontId::proportional(14.5), if have { OFF } else { TEXT });
        ui.painter().text(r.right_center() - vec2(12., 0.), Align2::RIGHT_CENTER, if have { ph::CHECK } else { ph::PLUS }, FontId::proportional(16.), if have { OFF } else { ACCENT });
        resp
    }
    pub(super) fn add_window(&mut self, ctx: &egui::Context) {
        let (mut open, mut pick, snap) = (true, None, self.snap.clone());
        egui::Window::new("Add an app").title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([400., 460.]).show(ctx, |ui| {
            open = !title(ui, "Add an app");
            ui.add(TextEdit::singleline(&mut self.search).hint_text(format!("{}  Search", ph::MAGNIFYING_GLASS)).desired_width(f32::INFINITY).margin(vec2(10., 8.)));
            let q = self.search.to_lowercase();
            egui::ScrollArea::vertical().max_height(370.).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut section = "";
                for a in snap.apps.iter().filter(|a| if q.is_empty() { a.has_audio } else { a.name.to_lowercase().contains(&q) }) {
                    let title = if a.playing { "Playing sound now" } else if a.has_audio { "Can play sound" } else { "Other open programs" };
                    if title != section { section = title; ui.add_space(6.); ui.label(dim(title)); }
                    let have = self.has_card(&a.exe);
                    if self.app_row(ui, &a.exe, &a.name, have).on_hover_text(&a.exe).clicked() { pick = Some(a.clone()); }
                }
            });
            ui.label(dim("Not here? Play a sound in it, or type its name above."));
        });
        if let Some(a) = pick { self.graph.add_app(&a.exe, &a.name); self.changed(); open = false; }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) { self.adding = false; self.search.clear(); }
    }

    fn wires(&mut self, ui: &mut egui::Ui, from: &[Pos2], to: &[Pos2; 3], cards: &[Rect]) {
        let (mut toggle, mut remove) = (None, None);
        let lines: Vec<(usize, usize, Vec<Pos2>, Pos2)> = self.graph.wires.iter().filter_map(|w| {
            let i = self.graph.sources.iter().position(|s| s.id == w.from)?;
            let o = OUTPUTS.iter().position(|o| *o == w.to)?;
            let pts = curve(from[i], to[o]);
            let mid = pts[[10, 16, 22][o]]; // one column per output, so switches never cover each other
            Some((i, o, pts, mid))
        }).collect();
        // The whole line can be clicked, not only its switch. A switch under the mouse wins over a line.
        let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|_| self.drag.is_none() && ui.rect_contains_pointer(ui.clip_rect())).filter(|m| !cards.iter().any(|r| r.expand(14.).contains(*m)));
        let near = mouse.and_then(|m| lines.iter().enumerate().map(|(k, l)| (k, if l.3.distance(m) < 13. { -1. } else { l.2.windows(2).map(|s| dist(m, s[0], s[1])).fold(f32::MAX, f32::min) })).filter(|x| x.1 < 7.).min_by(|a, b| a.1.total_cmp(&b.1))).map(|x| x.0);
        for (k, (i, o, pts, mid)) in lines.into_iter().enumerate() {
            let (w, s) = (&self.graph.wires[k], &self.graph.sources[i]);
            let on = w.on && s.on;
            let lv = self.src_level.get(&s.id).copied().unwrap_or(0.).sqrt().min(1.);
            let knob = ui.interact(Rect::from_center_size(mid, Vec2::splat(24.)), Id::unique(("wire", w.from, o)), Sense::click());
            let hot = near == Some(k) || knob.has_focus();
            let state = if on { "on" } else if w.on { "blocked" } else { "off" };
            let label = format!("{} to {}: {state}", s.name, self.output_name(o));
            knob.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, w.on, &label));
            if on {
                let sound = lv > 0.055; // about -50 dB: arrows walk only while something really plays
                ui.painter().add(Shape::line(pts.clone(), Stroke::new(if hot { 5. } else { 2.5 }, ACCENT.gamma_multiply(if sound { 0.5 } else { 0.35 }))));
                if sound { for (p, dir) in along(&pts, self.phase) { let side = dir.rot90() * 5.; ui.painter().line(vec![p - dir * 5. + side, p, p - dir * 5. - side], Stroke::new(2.5, ACCENT)); } }
            }
            else { ui.painter().extend(Shape::dashed_line(&pts, Stroke::new(if hot { 4. } else { 2.5 }, OFF), 7., 7.)); }
            ui.painter().circle(mid, 9., if on { ACCENT } else { CARD }, Stroke::new(if hot { 3. } else { 1.5 }, if on { ACCENT } else { OFF }));
            // A tick when on, a bar when off, so it never depends on colour alone.
            if on { ui.painter().line(vec![mid + vec2(-4., 0.), mid + vec2(-1., 3.), mid + vec2(4., -3.)], Stroke::new(2., BG)); }
            else { ui.painter().line_segment([mid - vec2(4., 0.), mid + vec2(4., 0.)], Stroke::new(2., DIM)); }
            let hint = if state == "blocked" { format!("{} is off", s.name) } else { format!("Click to turn {}. Right-click to remove.", if w.on { "off" } else { "on" }) };
            let (left, right) = ui.input(|i| (i.pointer.primary_clicked(), i.pointer.secondary_clicked()));
            if (near == Some(k) && right) || (knob.has_focus() && ui.input(|i| i.key_pressed(Key::Delete))) { remove = Some(k); }
            else if near == Some(k) && left || (knob.has_focus() && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter))) { toggle = Some(k); }
            if near == Some(k) { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); knob.on_hover_text(hint); }
        }
        if let Some(k) = toggle { self.graph.wires[k].on ^= true; self.changed(); }
        if let Some(k) = remove { self.graph.wires.remove(k); self.changed(); }
    }
}

fn curve(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let d = ((b.x - a.x).abs() * 0.5).max(30.);
    let c = CubicBezierShape::from_points_stroke([a, a + vec2(d, 0.), b - vec2(d, 0.), b], false, Color32::TRANSPARENT, Stroke::NONE);
    (0..=32).map(|i| c.sample(i as f32 / 32.)).collect()
}
/// Points every `ARROWS` along a line, starting `phase` in, with the direction of travel.
fn along(pts: &[Pos2], phase: f32) -> Vec<(Pos2, Vec2)> {
    let (mut v, mut next) = (vec![], phase);
    for s in pts.windows(2) {
        let (d, len) = ((s[1] - s[0]).normalized(), s[0].distance(s[1]));
        while next < len { v.push((s[0] + d * next, d)); next += ARROWS; }
        next -= len;
    }
    v
}
fn dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (ab, ap) = (b - a, p - a);
    (p - (a + ab * (ap.dot(ab) / ab.length_sq().max(1e-6)).clamp(0., 1.))).length()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_cards_never_land_on_moved_ones() {
        let at = |x, y| Rect::from_min_size(pos2(x, y), SRC);
        let mut taken = vec![at(20., 30.)];
        let v = place(&[Some([20., 30.]), None, None], SRC, 0., 0., &mut taken);
        assert_eq!(v, [at(20., 30.), at(0., 240.), at(0., 360.)]);
    }
    #[test]
    fn arrows_are_evenly_spaced_across_bends() {
        let v = along(&[pos2(0., 0.), pos2(50., 0.), pos2(50., 60.)], 10.);
        assert_eq!(v.iter().map(|a| a.0).collect::<Vec<_>>(), [pos2(10., 0.), pos2(44., 0.), pos2(50., 28.)]);
    }
}
