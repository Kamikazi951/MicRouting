//! The soundboard: one button per file in the user's folder.
use super::*;

impl App {
    pub(super) fn sounds_page(&mut self, ui: &mut egui::Ui) {
        header(ui, "Soundboard", "Click a sound to play it to your friends. Click again to stop it.");
        let Some((id, folder)) = self.graph.board().map(|(i, f)| (i, f.to_string())) else {
            return panel(ui, |ui| {
                ui.label(bold("Choose the folder with your sounds", 16.));
                ui.label(dim("MP3, WAV, FLAC, M4A and OGG (Vorbis) files. MicRouting only reads them; it never changes or uploads them."));
                if ui.add(primary(format!("{}  Choose a folder", ph::FOLDER_OPEN))).clicked() { self.pick(Pick::Sounds); }
            });
        };
        panel(ui, |ui| row(ui, 34., |ui| {
            let mut volume = self.graph.source(id).map_or(1., |s| s.volume);
            ui.label(RichText::new(if volume == 0. { ph::SPEAKER_X } else { ph::SPEAKER_HIGH }).size(19.).color(DIM));
            if slide(ui, &mut volume, 2., 130.).on_hover_text("Volume of every sound").changed() { if let Some(s) = self.graph.sources.iter_mut().find(|s| s.id == id) { s.volume = volume; } self.changed(); }
            ui.label(dim(format!("{:.0}%", volume * 100.)));
            for (to, name) in [(Output::Discord, "Friends hear it"), (Output::Headphones, "I hear it")] {
                ui.add_space(8.);
                let mut on = self.graph.wires.iter().any(|w| w.from == id && w.to == to && w.on);
                if toggle(ui, &mut on, name).changed() { if on { self.connect(id, to); } else { for w in &mut self.graph.wires { if w.from == id && w.to == to { w.on = false; } } self.changed(); } }
                ui.label(name);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button(RichText::new(ph::DOTS_THREE_VERTICAL).size(18.), |ui| {
                    if ui.button(format!("{}  Open folder", ph::FOLDER_OPEN)).clicked() { open(&folder); ui.close(); }
                    if ui.button(format!("{}  Choose another folder", ph::FOLDER)).clicked() { self.pick(Pick::Sounds); ui.close(); }
                    if ui.button(format!("{}  Look for new sounds", ph::ARROWS_CLOCKWISE)).clicked() { self.sounds = soundboard::list(Path::new(&folder)); ui.close(); }
                });
                if ui.button(format!("{}  Stop all", ph::STOP)).clicked() { self.engine.stop_sounds(); }
            });
        }));
        let card = self.graph.source(id).is_some_and(|s| s.on);
        if !card { ui.label(warn("The Soundboard card is off in Routing, so nobody hears these sounds.")); }
        else if self.headphones_silent() { ui.label(warn("You will not hear the sounds. Choose your headphones in Settings.")); }
        if !Path::new(&folder).is_dir() {
            ui.label(warn(format!("Folder not found: {folder}")));
            if ui.add(primary(format!("{}  Choose a folder", ph::FOLDER_OPEN))).clicked() { self.pick(Pick::Sounds); }
            return;
        }
        if self.sounds.is_empty() {
            empty(ui, ph::MUSIC_NOTES, "No sounds in this folder", "Put some MP3 files in it, then come back to this page.");
            ui.vertical_centered(|ui| if ui.add(primary(format!("{}  Open folder", ph::FOLDER_OPEN))).clicked() { open(&folder); });
            return;
        }
        ui.horizontal(|ui| {
            ui.add(TextEdit::singleline(&mut self.sound_search).hint_text(format!("{}  Search {} sounds", ph::MAGNIFYING_GLASS, self.sounds.len())).desired_width(260.).margin(vec2(10., 7.)));
        });
        ui.add_space(4.);
        let q = self.sound_search.to_lowercase();
        let shown: Vec<PathBuf> = self.sounds.iter().filter(|p| sound_name(p).to_lowercase().contains(&q)).cloned().collect();
        let cols = ((ui.available_width() / 190.) as usize).max(1);
        if shown.is_empty() { return empty(ui, ph::MAGNIFYING_GLASS, "No sound has this name", "Try fewer letters."); }
        // Room for the scroll bar only when there is one.
        let bar = if shown.len().div_ceil(cols) as f32 * 66. > ui.available_height() { 14. } else { 0. };
        let size = vec2((ui.available_width() - bar - (cols - 1) as f32 * 10.) / cols as f32, 56.);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, size.y + 2., shown.len().div_ceil(cols), |ui, rows| {
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            for row in rows { ui.horizontal(|ui| for p in shown.iter().skip(row * cols).take(cols) { self.tile(ui, p, size); }); }
        });
    }
    fn tile(&mut self, ui: &mut egui::Ui, path: &Path, size: Vec2) {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        let (on, name) = (self.engine.sound_playing(path), sound_name(path));
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
        ui.painter().rect_filled(r, 14., if on { PICKED } else if resp.hovered() { FIELD } else { CARD });
        if on { ui.painter().rect_stroke(r, 14., Stroke::new(1.5, ACCENT), StrokeKind::Inside); }
        focus_ring(ui, &resp, r);
        ui.painter().text(r.left_center() + vec2(14., 0.), Align2::LEFT_CENTER, if on { ph::STOP } else { ph::PLAY }, FontId::proportional(18.), ACCENT);
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(42., 0.), r.max - vec2(10., 0.))).layout(Layout::left_to_right(Align::Center)));
        child.add(Label::new(name.as_str()).truncate());
        if resp.on_hover_text(&name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.engine.toggle_sound(path); }
    }
}
pub fn sound_name(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().replace('_', " ") }
