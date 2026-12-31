//! Four checks that turn green by themselves: what a new user needs before friends hear them.
use super::*;

fn check(ui: &mut egui::Ui, ok: bool, title: &str, says: &str, fix: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(if ok { ph::CHECK_CIRCLE } else { ph::X_CIRCLE }).size(24.).color(if ok { GREEN } else { RED }));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            ui.label(bold(title, 15.5));
            ui.add(Label::new(RichText::new(says).color(DIM)).wrap());
            fix(ui);
        });
    });
    ui.add_space(8.);
}

impl App {
    pub(super) fn open_setup(&mut self) { self.setup = Some(self.engine.shared.spoken.load(Relaxed)); }
    pub(super) fn setup_window(&mut self, ctx: &egui::Context) {
        let Some(from) = self.setup else { return };
        let (sh, mut open, mut close) = (self.engine.shared.clone(), true, false);
        let (cable, live, into, name) = (sh.cable.load(Relaxed), self.mic_live(), sh.pc_into_cable.load(Relaxed), self.cable_name());
        // Speech since this window opened, or since another mic was chosen in it.
        let heard = live && sh.spoken.load(Relaxed).wrapping_sub(from) > 30;
        let (on, sent) = self.graph.mic().map_or((true, false), |m| (m.on, self.graph.gain(m.id, Output::Discord) > 0.));
        let cut = self.graph.cut().map(|i| tr!("{} is off. Turn on its card first.", i.name));
        let everywhere = sh.is_default.load(Relaxed) && sh.is_default_for_calls.load(Relaxed);
        let (wrong, right) = (self.snap.missing_out.join(t(" and ")), self.snap.listeners.join(t(" and ")));
        let used = cable && wrong.is_empty() && (everywhere || !right.is_empty());
        let menu = egui::Popup::is_any_open(ctx); // Escape is then for the menu
        egui::Window::new("Get ready").title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([520., 480.]).show(ctx, |ui| {
            open = !title(ui, t("Get ready"));
            self.language_menu(ui);
            ui.add_space(8.);
            check(ui, cable, t("Virtual mic"), if cable { t("Installed.") } else { t("Install VB-CABLE, the free virtual mic, then restart the PC.") }, |ui| if !cable && ui.add(primary(tr!("{}  Open the VB-CABLE page", ph::ARROW_SQUARE_OUT))).clicked() { super::open("https://vb-audio.com/Cable/"); });
            check(ui, heard && sent, t("Your mic"), if heard && !on { t("You are muted. Unmute your mic.") } else if heard && !sent { cut.as_deref().unwrap_or(t("It is not sent to your friends. In Routing, switch on its wire and its volume.")) } else if heard { t("Your voice comes in.") } else if live { t("Say a few words. If the bar does not move, choose another mic.") } else if self.mic_blocked() { t("Windows gives no sound from this mic. Choose another one, or check mic access.") } else { t("Not connected. Plug it in, or choose another one.") }, |ui| {
                // The page behind is out of reach, so its fixes are here.
                if heard && !on && ui.add(primary(tr!("{}  Unmute my mic", ph::MICROPHONE))).clicked() { self.mute_mic(); }
                if heard && on && !sent && ui.add(primary(t("Show it in Routing"))).clicked() { self.go(Page::Routing); close = true; }
                let before = self.real_mic();
                self.device_menu(ui, true);
                if self.real_mic() != before { self.open_setup(); }
                if !live && self.mic_blocked() && ui.button(t("Check mic access in Windows")).clicked() { super::open("ms-settings:privacy-microphone"); }
                meter(ui, self.mic_level[0], true);
            });
            check(ui, !into, t("Your PC's sound"), if into { t("It goes to your friends. Choose where you want to hear it.") } else { t("It does not leak to your friends.") }, |ui| if into { self.fix_output(ui); });
            let says = if !cable { t("Comes after the virtual mic.").into() } else if !wrong.is_empty() { tr!("{} still uses your real mic. In its settings, choose {} as input device.", wrong, name) } else if !right.is_empty() { tr!("{} listens to the virtual mic.", right) } else if everywhere { t("They get the virtual mic by themselves.").into() } else { tr!("Switch this on, or choose {} as input device in Discord.", name) };
            check(ui, used, t("Discord, games and calls"), &says, |ui| if cable {
                ui.horizontal(|ui| {
                    let mut on = everywhere;
                    if toggle(ui, &mut on, t("Use the virtual mic in every program")).changed() { self.use_everywhere(on); }
                    ui.label(t("Use the virtual mic in every program"));
                });
                if sh.default_failed.load(Relaxed) { ui.label(warn(t("Windows did not accept this. See Settings."))); }
            });
            let done = cable && heard && sent && !into && used;
            if ui.add_sized(vec2(ui.available_width(), 40.), if done { primary(t("Everything works. Start")) } else { Button::new(t("Close")) }).clicked() { close = true; }
            if !done { ui.label(dim(t("You can open this again in Settings."))); }
        });
        if open && !close && (menu || !ctx.input(|i| i.key_pressed(Key::Escape))) { return; }
        self.setup = None;
        // Without the virtual mic it opens again next time, after the restart that VB-CABLE needs.
        if cable && self.graph.setting_up { self.graph.setting_up = false; self.changed(); }
    }
}
