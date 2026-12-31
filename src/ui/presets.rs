//! Saved setups: one row of buttons in one container above the map.
use super::*;
use crate::graph::Preset;

const LONGEST: usize = 24;
const TILE: Vec2 = vec2(92., 64.);
/// Saved by name, so the list can grow or change its order.
const ICONS: [(&str, &str); 20] = [
    ("game", ph::GAME_CONTROLLER), ("headset", ph::HEADSET), ("music", ph::MUSIC_NOTES), ("mic", ph::MICROPHONE), ("call", ph::PHONE_CALL),
    ("friends", ph::USERS_THREE), ("live", ph::BROADCAST), ("video", ph::VIDEO_CAMERA), ("film", ph::FILM_SLATE), ("party", ph::CONFETTI),
    ("night", ph::MOON), ("coffee", ph::COFFEE), ("work", ph::BRIEFCASE), ("study", ph::BOOK_OPEN), ("home", ph::HOUSE),
    ("robot", ph::ROBOT), ("ghost", ph::GHOST), ("bolt", ph::LIGHTNING), ("star", ph::STAR), ("heart", ph::HEART),
];
fn icon(name: &str) -> &'static str { ICONS.iter().find(|i| i.0 == name).unwrap_or(&ICONS[0]).1 }

/// The small window for a new preset, or for the name and icon of one that exists (`was`).
pub struct Edit { pub was: Option<String>, pub name: String, pub icon: String }
/// What Undo can bring back: only the thing that was lost, never a wire or volume changed since.
pub enum Back {
    /// The setup before a switch.
    Setup(Preset),
    /// A deleted preset, its place, and whether it was in use.
    Deleted(usize, Preset, bool),
    /// A preset before something was saved over it, and the one in use then.
    Saved(Preset, String),
}
const UNDO: Duration = Duration::from_secs(20);

impl App {
    pub(super) fn presets(&mut self, ui: &mut egui::Ui) {
        let tiles: Vec<(String, &str)> = self.graph.presets.iter().map(|p| (p.name.clone(), icon(&p.icon))).collect();
        let changed = self.graph.presets.iter().find(|p| p.name == self.graph.preset).is_some_and(|p| !self.graph.follows(p));
        let one_click = self.graph.one_click;
        let waiting = !one_click && tiles.iter().any(|t| t.0 == self.picked_preset) && (self.picked_preset != self.graph.preset || changed);
        self.back.retain(|b| b.1.elapsed() < UNDO);
        let undo = !self.back.is_empty();
        let (mut add, mut bring_back) = (false, false);
        let (mut switch, mut save) = (None, false);
        egui::Frame::new().fill(CARD).corner_radius(18).inner_margin(8.).show(ui, |ui| ui.horizontal(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.x = 6.;
            // What to do with the setup sits at the right end. "Set as active" keeps its place, or a double click would hit what moved under the mouse.
            let actions = [(!one_click && !tiles.is_empty(), 130.), (changed, 74.), (undo, 74.)].iter().filter(|a| a.0).map(|a| a.1 + 6.).sum::<f32>();
            let right = ui.max_rect().right() - actions;
            ui.style_mut().always_scroll_the_only_direction = true; // a plain mouse wheel must reach every preset
            let shown = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<String>(Id::unique("shown preset")), self.graph.preset.clone()));
            // "New preset" stays in sight however many there are.
            if !tiles.is_empty() { egui::ScrollArea::horizontal().max_width(right - ui.cursor().left() - TILE.x - 12.).max_height(TILE.y).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| ui.horizontal(|ui| {
                let start = ui.cursor().min;
                if let Some(i) = tiles.iter().position(|t| t.0 == self.graph.preset) {
                    let x = glide(ui, "preset light", i as f32 * (TILE.x + 6.));
                    ui.painter().rect_filled(Rect::from_min_size(start + vec2(x, 0.), TILE), 13., ACCENT);
                }
                for (n, icon) in &tiles {
                    let on = *n == self.graph.preset;
                    let r = tile(ui, icon, n, on, !one_click && !on && self.picked_preset == *n);
                    if r.gained_focus() || on && shown != *n { r.scroll_to_me(None); }
                    if on && changed { ui.painter().circle_filled(r.rect.right_top() + vec2(-12., 12.), 4., BG); }
                    let r = r.on_hover_text(match (on, changed) { (true, true) => tr!("{} is in use, with changes. Click to go back to how it was saved. Right-click for more.", n), (true, false) => tr!("{} is in use. Right-click to edit it.", n), _ if one_click => tr!("Switch to {}. Right-click to edit it.", n), _ => tr!("Pick {}. Right-click to edit it.", n) });
                    if r.clicked() { if one_click { switch = Some(n.clone()); } else { self.picked_preset = n.clone(); } }
                    egui::Popup::context_menu(&r).style(menu_style).show(|ui| self.preset_menu(ui, n));
                }
            })); }
            add = tile(ui, ph::PLUS, t("New preset"), false, false).on_hover_text(t("Keep the wires, volumes and voice you have now.")).clicked();
            if tiles.is_empty() { ui.add_space(8.); ui.label(dim(t("Save the wires, volumes and voice you have now. Then bring them back with one click."))); }
            ui.add_space((right - ui.cursor().left()).max(0.));
            if !one_click && !waiting && !tiles.is_empty() { ui.add_space(136.); }
            if waiting && ui.add(primary(tr!("{}  Set as active", ph::CHECK)).min_size(vec2(130., TILE.y)).corner_radius(13)).clicked() { switch = Some(self.picked_preset.clone()); }
            if changed { save = tile_of(ui, vec2(74., TILE.y), ph::FLOPPY_DISK, t("Save"), false, false).on_hover_text(tr!("Keep what you changed in {}.", self.graph.preset)).clicked(); }
            if undo && tile_of(ui, vec2(74., TILE.y), ph::ARROW_COUNTER_CLOCKWISE, t("Undo"), false, false).on_hover_text(match self.back.last() { Some((Back::Deleted(_, p, _), _)) => tr!("Bring back the preset {}.", p.name), Some((Back::Saved(p, _), _)) => tr!("Bring back {} as it was saved before.", p.name), _ => t("Bring back what you had before.").into() }).clicked() { bring_back = true; }
        }));
        ui.add_space(8.);
        if add { self.editing = Some(Edit { was: None, name: String::new(), icon: ICONS[0].0.into() }); }
        if bring_back { self.undo(); }
        if let Some(n) = switch { self.use_preset(&n); }
        if save { let n = self.graph.preset.clone(); self.save_as(&n); }
    }
    pub(super) fn save_as(&mut self, n: &str) {
        if let Some(old) = self.graph.presets.iter().find(|p| p.name == n) { self.back.push((Back::Saved(old.clone(), self.graph.preset.clone()), Instant::now())); }
        self.graph.save_preset(n);
        self.picked_preset.clear();
        self.changed();
        self.say(tr!("Saved in {}.", n));
    }
    fn preset_menu(&mut self, ui: &mut egui::Ui, n: &str) {
        if ui.button(tr!("{}  Name and icon", ph::PENCIL_SIMPLE)).clicked() {
            let icon = self.graph.presets.iter().find(|p| p.name == n).map(|p| p.icon.clone()).unwrap_or_default();
            self.editing = Some(Edit { was: Some(n.into()), name: n.into(), icon });
            ui.close();
        }
        if ui.button(tr!("{}  Save what I have now here", ph::FLOPPY_DISK)).clicked() { self.save_as(n); ui.close(); }
        if ui.button(tr!("{}  Copy for Stream Deck", ph::COPY)).on_hover_text(t("Settings explains where to paste it.")).clicked() { ui.ctx().copy_text(command::line(&format!("--preset {n}"))); self.say(t("Copied. Now paste it in your deck.")); ui.close(); }
        if ui.button(tr!("{}  Delete", ph::TRASH_SIMPLE)).clicked() {
            self.delete_preset(n);
            ui.close();
        }
    }
    pub(super) fn delete_preset(&mut self, n: &str) {
        let Some(i) = self.graph.presets.iter().position(|p| p.name == n) else { return };
        let used = self.graph.preset == n;
        self.back.push((Back::Deleted(i, self.graph.presets.remove(i), used), Instant::now()));
        if used { self.graph.preset.clear(); }
        self.changed();
    }
    pub(super) fn preset_window(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.editing.take() else { return };
        let (mut open, mut done) = (true, false);
        egui::Window::new(if e.was.is_some() { t("Name and icon") } else { t("New preset") }).title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([344., 260.]).show(ctx, |ui| {
            ui.set_width(344.);
            ui.label(bold(if e.was.is_some() { t("Name and icon") } else { t("New preset") }, 18.));
            ui.label(dim(if e.was.is_some() { t("The setup inside it stays as it is.") } else { t("Keeps your wires, volumes and voice as they are now.") }));
            ui.add_space(6.);
            let r = ui.add(TextEdit::singleline(&mut e.name).id(Id::unique("preset name")).hint_text(t("Name, like Gaming")).desired_width(344.).char_limit(LONGEST).margin(vec2(12., 10.)));
            if ui.memory(|m| m.focused().is_none()) && !r.lost_focus() { r.request_focus(); }
            done = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.add_space(6.);
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            for row in ICONS.chunks(7) { ui.horizontal(|ui| for (name, glyph) in row {
                let on = icon(&e.icon) == *glyph;
                let b = Button::new(RichText::new(*glyph).size(20.).color(if on { BG } else { TEXT })).min_size(Vec2::splat(42.)).corner_radius(12).fill(if on { ACCENT } else { FIELD });
                if ui.add(b).on_hover_text(*name).clicked() { e.icon = (*name).into(); }
            }); }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.add_sized([100., 40.], Button::new(t("Cancel")).corner_radius(12)).clicked() { open = false; }
                ui.add_enabled_ui(!clean(&e.name).is_empty(), |ui| if ui.add_sized([238., 40.], primary(if e.was.is_some() { t("Done") } else { t("Save preset") }).corner_radius(12)).clicked() { done = true; });
            });
        });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) { return; }
        if done { self.finish_edit(e); } else { self.editing = Some(e); }
    }
    /// Keeps the window open when the name cannot be used.
    pub(super) fn finish_edit(&mut self, e: Edit) {
        let name = clean(&e.name);
        let taken = self.graph.presets.iter().any(|p| Some(&p.name) != e.was.as_ref() && p.name.to_lowercase() == name.to_lowercase());
        if name.is_empty() || taken {
            if taken { self.say(tr!("You already have a preset named {}.", name)); }
            self.editing = Some(e);
            return;
        }
        match &e.was {
            Some(was) => {
                let undo = self.back.iter_mut().flat_map(|b| match &mut b.0 { Back::Setup(p) => vec![&mut p.name], Back::Saved(p, used) => vec![&mut p.name, used], Back::Deleted(..) => vec![] });
                for n in self.graph.presets.iter_mut().map(|p| &mut p.name).chain([&mut self.graph.preset, &mut self.picked_preset]).chain(undo) { if n == was { *n = name.clone(); } }
                let (old, new) = (format!("--preset {was}"), format!("--preset {name}"));
                for k in &mut self.graph.keys { if k.does == old { k.does = new.clone(); } }
                settings::bind(&self.graph);
            }
            None => self.save_as(&name),
        }
        if let Some(p) = self.graph.presets.iter_mut().find(|p| p.name == name) { p.icon = e.icon; }
        self.changed();
    }
    /// Never touches the mute of the mic.
    pub(super) fn undo(&mut self) {
        let known = |g: &Graph, n: &str| g.presets.iter().any(|p| p.name == n);
        match self.back.pop() {
            Some((Back::Setup(mut p), _)) => {
                if !known(&self.graph, &p.name) { p.name.clear(); } // renamed or deleted since
                // A preset never ends a private talk, but the last one may have started it. One that the user started, or that runs now, stays private.
                let made: Vec<String> = if self.talking().is_some() { vec![] } else { self.graph.presets.iter().filter(|q| q.name == self.graph.preset).flat_map(|q| &q.inputs).filter(|i| !i.cable).map(|i| i.exe.clone()).collect() };
                self.graph.apply(&p);
                for i in p.inputs.iter().filter(|i| i.cable && i.on && made.iter().any(|e| same_file(e, &i.exe))) { let _ = self.graph.hear(&i.exe, &i.name, true); }
                for e in made.iter().filter(|e| !p.inputs.iter().any(|i| same_file(e, &i.exe))) { self.graph.unhear(e); }
                self.warn_web(t("Your setup is back"));
            }
            Some((Back::Deleted(i, mut p, used), _)) => {
                while self.graph.presets.iter().any(|q| q.name.to_lowercase() == p.name.to_lowercase()) { p.name = format!("{} 2", p.name); } // a new one took its name
                if used && self.graph.preset.is_empty() { self.graph.preset = p.name.clone(); }
                self.graph.presets.insert(i.min(self.graph.presets.len()), p);
            }
            Some((Back::Saved(old, used), _)) => if let Some(p) = self.graph.presets.iter_mut().find(|p| p.name == old.name) {
                // The icon was not part of the save, and after a switch another preset is in use.
                if self.graph.preset == old.name { self.graph.preset = used; }
                *p = Preset { icon: std::mem::take(&mut p.icon), ..old };
            },
            None => return,
        }
        self.changed();
    }
    pub(super) fn use_preset(&mut self, name: &str) {
        let Some(p) = self.graph.presets.iter().find(|p| p.name == name).cloned() else { return };
        self.picked_preset.clear();
        // Undo is only worth a button when something would be lost. An older one stays: the second click of a double click loses nothing.
        if !self.graph.presets.iter().any(|p| p.name == self.graph.preset && self.graph.follows(p)) { self.back.push((Back::Setup(self.graph.as_preset(&self.graph.preset)), Instant::now())); }
        self.graph.apply(&p);
        self.list_sounds();
        self.changed();
        let title = tr!("{} on", name);
        if let Some(why) = self.stuck() { self.notify(&title, &why); } else { self.warn_web(&title); }
    }
    fn warn_web(&mut self, title: &str) {
        let web = self.graph.sources.iter().any(|s| matches!(&s.kind, Kind::App { exe } if is_browser(exe)) && self.graph.gain(s.id, Output::Discord) > 0.);
        if web { self.notify(title, t("Friends hear every tab of your browser.")); }
    }
}
fn tile(ui: &mut egui::Ui, icon: &str, name: &str, on: bool, picked: bool) -> Response { tile_of(ui, TILE, icon, name, on, picked) }
/// An icon above its name. The light behind the one in use is drawn before, so it can glide.
fn tile_of(ui: &mut egui::Ui, size: Vec2, icon: &str, name: &str, on: bool, picked: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if !on { ui.painter().rect_filled(r, 13., if resp.hovered() { RAISED } else { FIELD }); }
    if picked { ui.painter().rect_stroke(r, 13., Stroke::new(2., ACCENT), StrokeKind::Inside); }
    focus_ring(ui, &resp, r);
    let c = if on { BG } else { TEXT };
    ui.painter().text(r.center() - vec2(0., 10.), Align2::CENTER_CENTER, icon, FontId::proportional(23.), c);
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), if on { bold_font(12.5) } else { FontId::proportional(12.5) }, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 12.);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(r.center() + vec2(-g.size().x / 2., 9.), g, c);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// Names also go on a command line, see `command`.
fn clean(s: &str) -> String { s.chars().filter(|c| !command::ODD.contains(c)).take(LONGEST).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ") }
