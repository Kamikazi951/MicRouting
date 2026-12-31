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
        let everywhere = sh.is_default.load(Relaxed) && sh.is_default_for_calls.load(Relaxed);
        let (wrong, right) = (self.snap.missing_out.join(" and "), self.snap.listeners.join(" and "));
        let used = cable && wrong.is_empty() && (everywhere || !right.is_empty());
        egui::Window::new("Get ready").title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([520., 480.]).show(ctx, |ui| {
            open = !title(ui, "Get ready");
            ui.add_space(8.);
            check(ui, cable, "Virtual mic", if cable { "Installed." } else { "Install VB-CABLE, the free virtual mic, then restart the PC." }, |ui| if !cable && ui.add(primary(format!("{}  Open the VB-CABLE page", ph::ARROW_SQUARE_OUT))).clicked() { super::open("https://vb-audio.com/Cable/"); });
            check(ui, heard && sent, "Your mic", if heard && !on { "You are muted. Unmute your mic." } else if heard && !sent { "It is not sent to your friends. In Routing, switch on its wire and its volume." } else if heard { "Your voice comes in." } else if live { "Say a few words. If the bar does not move, choose another mic." } else if self.mic_blocked() { "Windows gives no sound from this mic. Choose another one, or check mic access." } else { "Not connected. Plug it in, or choose another one." }, |ui| {
                // The page behind is out of reach, so its fixes are here.
                if heard && !on && ui.add(primary(format!("{}  Unmute my mic", ph::MICROPHONE))).clicked() { self.mute_mic(); }
                if heard && on && !sent && ui.add(primary("Show it in Routing")).clicked() { self.go(Page::Routing); close = true; }
                let before = self.real_mic();
                self.device_menu(ui, true);
                if self.real_mic() != before { self.open_setup(); }
                if !live && self.mic_blocked() && ui.button("Check mic access in Windows").clicked() { super::open("ms-settings:privacy-microphone"); }
                meter(ui, self.mic_level[0], true);
            });
            check(ui, !into, "Your PC's sound", if into { "It goes to your friends. Choose where you want to hear it." } else { "It does not leak to your friends." }, |ui| if into { self.fix_output(ui); });
            let says = if !cable { "Comes after the virtual mic.".into() } else if !wrong.is_empty() { format!("{wrong} still uses your real mic. In its settings, choose {name} as input device.") } else if !right.is_empty() { format!("{right} listens to the virtual mic.") } else if everywhere { "They get the virtual mic by themselves.".into() } else { format!("Switch this on, or choose {name} as input device in Discord.") };
            check(ui, used, "Discord, games and calls", &says, |ui| if cable {
                ui.horizontal(|ui| {
                    let mut on = everywhere;
                    if toggle(ui, &mut on, "Use the virtual mic in every program").changed() { self.use_everywhere(on); }
                    ui.label("Use the virtual mic in every program");
                });
                if sh.default_failed.load(Relaxed) { ui.label(warn("Windows did not accept this. See Settings.")); }
            });
            let done = cable && heard && sent && !into && used;
            if ui.add_sized(vec2(ui.available_width(), 40.), if done { primary("Everything works. Start") } else { Button::new("Close") }).clicked() { close = true; }
            if !done { ui.label(dim("You can open this again in Settings.")); }
        });
        if open && !close && !ctx.input(|i| i.key_pressed(Key::Escape)) { return; }
        self.setup = None;
        // Without the virtual mic it opens again next time, after the restart that VB-CABLE needs.
        if cable && self.graph.setting_up { self.graph.setting_up = false; self.changed(); }
    }
}
