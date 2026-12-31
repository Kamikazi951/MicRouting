//! Cards with wires between them. A dot on the right of a card gives sound, a dot on the left takes it. A program has one
//! of them: it plays, or it hears the user. What is recorded is chosen on the Recorder page.
use super::*;
use crate::graph::{Input, OUTPUTS, Wire};
use eframe::egui::{Shape, epaint::CubicBezierShape};

const SRC: Vec2 = vec2(290., 106.);
const OUT: Vec2 = vec2(230., 92.);
const EAR: Vec2 = vec2(250., 92.);
const PITCH: f32 = 120.;
/// The main card, which everything friends hear passes through, has a colour of its own.
const MAIN: Color32 = Color32::from_rgb(92, 190, 255);
const MAIN_FILL: Color32 = Color32::from_rgb(17, 34, 50);
/// Room for the dots on the left and for a wire above the first card.
const EDGES: Vec2 = vec2(30., 14.);

/// What stands on the map. A program that hears the user is known by its file name.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Spot { Source(u32), Ear(Id), Out(usize) }
impl Spot {
    pub(super) fn ear(exe: &str) -> Self { Self::Ear(Id::unique(("ear", exe_name(exe).to_lowercase()))) }
    pub(super) fn id(self) -> Id { match self { Self::Source(id) => Id::unique(("source", id)), Self::Ear(id) => id, Self::Out(i) => Id::unique(("out", i)) } }
}
/// The end of a wire that is being pulled.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum End { /** What a card gives. */ Out(u32), /** What friends hear, given by the virtual mic. */ Feed, /** What a program hears. */ In(Id) }
/// What letting go of a wire makes: one to an output, or one into a program, from the virtual mic or the real one.
#[derive(Clone, Copy, PartialEq)]
enum Join { Wire(u32, Output), Hear(Id, bool) }
#[derive(Clone, Copy, PartialEq)]
enum Line { Wire(usize), Input(usize) }

/// A card to be put on the map: where the user dragged it, its size, the first column it may stand in, and its turn there.
struct Card { pos: Option<[f32; 2]>, size: Vec2, column: usize, turn: usize }
/// Every card stands to the right of what feeds it, as in a tree, so wires only go forward. Dragged cards stay where they
/// are, unless `mend`: then one that a wire would have to turn back to moves too.
fn arrange(cards: &[Card], wires: &[(usize, usize)], width: f32, mend: bool) -> Vec<Rect> {
    // Two programs can feed each other; such a circle is cut at its last wire.
    let mut tree: Vec<(usize, usize)> = vec![];
    for &(a, b) in wires {
        let (mut after, mut i) = (vec![b], 0);
        while i < after.len() { let x = after[i]; for w in &tree { if w.0 == x && !after.contains(&w.1) { after.push(w.1); } } i += 1; }
        if !after.contains(&a) { tree.push((a, b)); }
    }
    let mut column: Vec<usize> = cards.iter().map(|c| c.column).collect();
    for _ in cards { for &(a, b) in &tree { column[b] = column[b].max(column[a] + 1); } }
    let last = column.iter().copied().max().unwrap_or(0);
    let wide: Vec<f32> = (0..=last).map(|k| cards.iter().zip(&column).filter(|x| *x.1 == k).map(|x| x.0.size.x).fold(0., f32::max)).collect();
    let gap = ((width - wide.iter().sum::<f32>()) / last.max(1) as f32).clamp(60., 260.);
    let left = |k: usize| wide[..k].iter().sum::<f32>() + if k == 0 { 0. } else { gap.max(110.) + gap * (k - 1) as f32 }; // most wires cross in the first gap
    // Low cards take as much height as the others, so their dots are on one line.
    let slot = |r: Rect| r.expand2(vec2(0., (SRC.y - r.height()) / 2.));
    let mut at: Vec<Option<Rect>> = cards.iter().map(|c| c.pos.map(|p| Rect::from_min_size(p.into(), c.size))).collect();
    let dragged = at.iter().any(Option::is_some);
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by_key(|&i| (column[i], cards[i].turn, i));
    for i in order {
        let feeds: Vec<Rect> = tree.iter().filter(|w| w.1 == i).filter_map(|w| at[w.0]).collect();
        if at[i].is_some_and(|r| !mend || feeds.iter().all(|f| f.right() + 50. <= r.left())) { continue; }
        at[i] = None;
        let near = feeds.iter().max_by(|a, b| a.right().total_cmp(&b.right())).filter(|_| dragged || column[i] > 1);
        let x = near.filter(|_| dragged).map_or(left(column[i]), |f| f.right() + 90.);
        let mut s = Rect::from_min_size(pos2(x, near.map_or(0., |f| slot(*f).top().max(0.))), vec2(cards[i].size.x, SRC.y));
        while let Some(t) = at.iter().flatten().map(|r| slot(*r)).find(|t| t.expand(PITCH - SRC.y - 1.).intersects(s)) { s = s.translate(vec2(0., t.bottom() + PITCH - SRC.y - s.top())); }
        at[i] = Some(Rect::from_center_size(s.center(), cards[i].size));
    }
    at.into_iter().flatten().collect()
}

impl App {
    pub(super) fn routing(&mut self, ui: &mut egui::Ui) {
        let moved = self.places().any(|p| p.is_some());
        ui.horizontal_top(|ui| {
            header(ui, t("Routing"), t("Drag from a dot to connect. Drag a card to move it."));
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if ui.add(primary(tr!("{}  Add an app", ph::PLUS))).clicked() { self.adding = true; }
                if ui.button(tr!("{}  Talk in private", ph::LOCK_SIMPLE)).on_hover_text(t("For programs that listen to you, such as Claude Code, Codex, ChatGPT, WhatsApp, Telegram or Zoom. While one listens to you, your friends do not hear you.")).clicked() { (self.adding, self.alone) = (true, true); }
                if moved && ui.button(tr!("{}  Tidy up", ph::SPARKLE)).on_hover_text(t("Put every card back in line.")).clicked() {
                    for p in self.places() { *p = None; }
                    self.changed();
                }
            });
        });
        ui.add_space(6.);
        self.presets(ui);
        if !self.snap.cable_users.is_empty() && !self.engine.shared.pc_into_cable.load(Relaxed) {
            let who = self.snap.cable_users.join(", ");
            ui.add(Label::new(warn(tr!("{}  {} plays straight into the virtual mic, so your friends hear it. In {}, choose your headphones as output.", ph::WARNING, who, who))).wrap());
        }
        if !self.snap.missing_out.is_empty() && self.engine.shared.cable.load(Relaxed) {
            let who = self.snap.missing_out.join(", ");
            ui.add(Label::new(warn(tr!("{}  {} listens to your real mic, so friends do not hear your filters, effects or sounds, and the mute button here does not reach it. In {}, choose {} as the input device.", ph::WARNING, who, who, self.output_name(0)))).wrap());
        }
        ui.add_space(8.);
        let room = ui.available_height() - 46.;
        egui::ScrollArea::both().max_height(room).auto_shrink(false).show(ui, |ui| self.map(ui));
        self.playing_now(ui);
    }
    /// Where every card was dragged to.
    fn places(&mut self) -> impl Iterator<Item = &mut Option<[f32; 2]>> { let g = &mut self.graph; g.sources.iter_mut().map(|s| &mut s.pos).chain(g.inputs.iter_mut().map(|i| &mut i.pos)).chain(&mut g.output_pos) }
    fn place(&mut self, at: Spot) -> Option<&mut Option<[f32; 2]>> {
        match at {
            Spot::Source(id) => self.graph.sources.iter_mut().find(|s| s.id == id).map(|s| &mut s.pos),
            Spot::Ear(_) => self.graph.inputs.iter_mut().find(|i| Spot::ear(&i.exe) == at).map(|i| &mut i.pos),
            Spot::Out(i) => self.graph.output_pos.get_mut(i),
        }
    }
    fn ear(&self, id: Id) -> Option<&Input> { self.graph.inputs.iter().find(|i| !i.gone && Spot::ear(&i.exe).id() == id) }
    fn map(&mut self, ui: &mut egui::Ui) {
        let g = &self.graph;
        let spots: Vec<Spot> = g.sources.iter().filter(|s| g.shown(s)).map(|s| Spot::Source(s.id)).chain(g.inputs.iter().filter(|i| !i.gone).map(|i| Spot::ear(&i.exe))).chain([Spot::Out(0), Spot::Out(1)]).collect();
        let main = spots.len() - 2;
        let view = ui.available_size() - EDGES - vec2(EDGES.x, 0.); // the same room on the right
        let lines = self.lines(&spots);
        let wires: Vec<(usize, usize)> = lines.iter().map(|l| (l.1, l.2)).collect();
        // Dragged cards are only moved for a wire that was not there before. The first look only learns the saved ones.
        let (first, mut mend) = (self.known_wires.is_empty(), false);
        for w in &wires { mend |= self.known_wires.insert((spots[w.0].id(), spots[w.1].id())) && !first; }
        let plan: Vec<Card> = spots.iter().map(|&s| { let (size, column, turn) = match s { Spot::Source(_) => (SRC, 0, 0), Spot::Ear(_) => (EAR, 1, 0), Spot::Out(i) => (OUT, 1, i + 1) }; Card { pos: self.place(s).copied().flatten(), size, column, turn } }).collect();
        let mut cards = arrange(&plan, &wires, view.x, mend);
        if mend {
            let mut moved = false;
            for ((s, c), r) in spots.iter().zip(&plan).zip(&cards) { if c.pos.is_some_and(|p| Pos2::from(p) != r.min) && let Some(p) = self.place(*s) { *p = Some(r.min.into()); moved = true; } }
            if moved { self.changed(); }
        }
        // They glide to a new place, except under the hand.
        let time = if tray::animations() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) { 0.25 } else { 0. };
        for (s, r) in spots.iter().zip(&mut cards) {
            let slide = |axis: u8, v: f32| ui.ctx().animate_value_with_time(Id::unique(("place", s.id(), axis)), v, time);
            *r = Rect::from_min_size(pos2(slide(0, r.left()), slide(1, r.top())), r.size());
        }
        let far = cards.iter().fold(Pos2::ZERO, |m, r| m.max(r.max));
        let (area, _) = ui.allocate_exact_size(view.max(far.to_vec2()) + EDGES + vec2(EDGES.x, 0.), Sense::hover());
        let zero = area.min + EDGES;
        let cards: Vec<Rect> = cards.iter().map(|r| r.translate(zero.to_vec2())).collect();

        self.wires(ui, &spots, &cards, lines);
        // Registered before what is on the cards, so buttons and sliders keep working.
        for (&s, r) in spots.iter().zip(&cards) {
            let d = ui.interact(Rect::from_min_max(r.min - vec2(0., 7.), r.max), Id::unique(("card", s.id())), Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
            if d.drag_started() { for (s, r) in spots.iter().zip(&cards) { if let Some(p) = self.place(*s) { *p = Some((r.min - zero).into()); } } } // the others stay where they are
            if !d.dragged() && !d.drag_stopped() { continue; }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let snap = |v: f32| if d.drag_stopped() { (v / 10.).round() * 10. } else { v };
            if let Some(Some([x, y])) = self.place(s) { *x = snap((*x + d.drag_delta().x).clamp(0., 4000.)); *y = snap((*y + d.drag_delta().y).clamp(0., 4000.)); }
            if d.drag_stopped() { self.changed(); }
        }
        for (s, r) in spots.iter().zip(&cards) { match *s { Spot::Source(id) => self.source_card(ui, id, *r), Spot::Ear(id) => self.ear_card(ui, id, *r), Spot::Out(i) => self.output_card(ui, i, *r) } }
        for (s, r) in spots.iter().zip(&cards) { grip(ui, s.id(), *r, self.drag.is_none()); }

        let feed = self.output_name(0);
        let ends: Vec<(End, Pos2)> = spots.iter().zip(&cards).filter_map(|(s, r)| Some(match *s { Spot::Source(id) => (End::Out(id), r.right_center()), Spot::Ear(id) => (End::In(id), r.left_center()), Spot::Out(0) => (End::Feed, r.right_center()), Spot::Out(_) => return None })).collect();
        let mouse = ui.input(|i| i.pointer.interact_pos());
        let aim = self.drag.and_then(|end| { let m = mouse?; let i = cards.iter().position(|r| r.expand(12.).contains(m))?; Some((i, self.join(end, spots[i])?)) });
        for &(end, p) in &ends {
            let tip = match end {
                End::Out(_) => t("Drag to an output").into(),
                End::Feed => t("Drag to a program that should hear what friends hear").into(),
                End::In(id) if self.ear(id).is_some_and(|i| is_friends(&i.exe)) => t("It hears what friends hear.").into(),
                End::In(_) => tr!("What this program hears. Pull it to your microphone to talk to it alone, or to {} so it hears what friends hear.", feed),
            };
            let r = ui.interact(Rect::from_center_size(p, Vec2::splat(28.)), Id::unique(("port", match end { End::Out(id) => Spot::Source(id).id(), End::Feed => Spot::Out(0).id(), End::In(id) => id })), Sense::drag()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::Grab);
            if r.drag_started() { self.drag = Some(end); }
            let takes = matches!(end, End::In(_));
            let fits = takes && self.drag.is_some_and(|d| matches!(end, End::In(id) if matches!(self.join(d, Spot::Ear(id)), Some(Ok(_)))));
            ui.painter().circle(p, if r.hovered() || self.drag == Some(end) { 9. } else { 7. }, if takes && !fits && !r.hovered() { DIM } else if end == End::Feed { MAIN } else { ACCENT }, Stroke::new(3., BG));
        }
        for i in [main, main + 1] {
            let fits = self.drag.is_some_and(|d| matches!(self.join(d, spots[i]), Some(Ok(_))));
            ui.painter().circle(cards[i].left_center(), if fits && aim.is_some_and(|a| a.0 == i) { 11. } else { 7. }, if fits { ACCENT } else { DIM }, Stroke::new(3., BG));
        }
        if let (Some(end), Some(m)) = (self.drag, mouse) {
            let Some(at) = ends.iter().find(|e| e.0 == end).map(|e| e.1) else { self.drag = None; return };
            let why = aim.and_then(|a| a.1.err());
            let c = if why.is_some() { RED } else { ACCENT };
            let other = aim.map(|a| if let End::In(_) = end { cards[a.0].right_center() } else { cards[a.0].left_center() });
            let (a, b) = if let End::In(_) = end { (other.unwrap_or(m), at) } else { (at, other.unwrap_or(m)) };
            let pts = if aim.is_some() { route(a, b, &cards, 1) } else { curve(a, b) };
            ui.painter().add(Shape::line(pts, Stroke::new(3., c)));
            if let Some((i, _)) = aim { ui.painter().rect_stroke(cards[i], 16., Stroke::new(2., c), StrokeKind::Outside); }
            if let Some(why) = why {
                let text = ui.painter().layout_no_wrap(why.into(), FontId::proportional(14.), RED);
                let r = Align2::CENTER_BOTTOM.anchor_size(m - vec2(0., 16.), text.size() + vec2(20., 12.));
                let r = r.translate(vec2((area.left() - r.left()).max(0.), 0.));
                ui.painter().rect(r, 9., BG, Stroke::new(1., RED), StrokeKind::Inside);
                ui.painter().galley(r.min + vec2(10., 6.), text, RED);
            }
            if ui.input(|i| i.pointer.any_released()) {
                self.drag = None;
                match aim.map(|a| a.1) {
                    Some(Ok(Join::Wire(id, to))) => self.connect(id, to),
                    Some(Ok(Join::Hear(id, cable))) => if let Some(i) = self.ear(id).cloned() { self.hear(&i.exe, &i.name, cable); },
                    Some(Err(why)) => self.say(why),
                    None => {}
                }
            }
        }
    }
    /// What a wire pulled from `end` makes when let go over a card.
    fn join(&self, end: End, to: Spot) -> Option<Result<Join, &'static str>> {
        let g = &self.graph;
        let mic = |id| g.source(id).is_some_and(|s| matches!(s.kind, Kind::Mic { .. }));
        let hear = |id, cable| Some(g.deaf(&self.ear(id)?.exe, cable).map_or(Ok(Join::Hear(id, cable)), Err));
        match (end, to) {
            (End::Out(id), Spot::Out(i)) => { let to = OUTPUTS[i]; Some(g.refusal(id, to).map_or(Ok(Join::Wire(id, to)), Err)) }
            (End::Out(id), Spot::Ear(ear)) | (End::In(ear), Spot::Source(id)) => if mic(id) { hear(ear, false) } else { Some(Err(t("Send it to the virtual mic, then connect the virtual mic to this program."))) },
            (End::Feed, Spot::Ear(ear)) | (End::In(ear), Spot::Out(0)) => hear(ear, true),
            _ => None,
        }
    }
    /// Gives a program a mic. With the real one, friends do not hear what is said to it.
    fn hear(&mut self, exe: &str, name: &str, cable: bool) {
        if let Err(why) = self.graph.hear(exe, name, cable) { return self.say(why); }
        self.changed();
        if cable { return; }
        let why = self.stuck().unwrap_or_else(|| if is_browser(exe) { t("Every tab of this browser now gets your real mic. Friends in another tab hear you too.") } else { t("When it starts listening, your friends stop hearing your mic. When it stops, they hear you again.") }.into());
        self.say(why);
    }
    /// Puts a program on the map as what it is, one that hears the user or one that plays. When it does not have the
    /// virtual mic, the talk is private: a wrong guess lets friends hear less, never more.
    fn add_card(&mut self, exe: &str, name: &str) {
        let uses = self.snap.mic_users.iter().filter(|u| same_file(&u.exe, exe)).map(|u| u.cable).max();
        let plays = is_browser(exe) || self.snap.apps.iter().any(|a| a.playing && same_app(&a.exe, exe));
        if listens(exe) || (uses.is_some() && !plays) {
            return self.hear(exe, name, is_friends(exe) || uses == Some(true));
        }
        let id = self.graph.add_app(exe, name);
        // Beside a private talk only a wire brings the card, and friends must not hear every tab by a click on "+".
        if self.graph.source(id).is_some_and(|s| !self.graph.shown(s)) { self.graph.wires.push(Wire { from: id, to: Output::Discord, on: false }); }
        self.changed();
    }
    /// Programs that play or use a mic and have no card yet: one click adds them.
    fn playing_now(&mut self, ui: &mut egui::Ui) {
        let fresh: Vec<(String, String)> = self.snap.apps.iter().filter(|a| (a.playing || self.snap.mic_users.iter().any(|u| same_app(&u.exe, &a.exe))) && !self.has_card(&a.exe)).take(4).map(|a| (a.exe.clone(), a.name.clone())).collect();
        if fresh.is_empty() { return; }
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.label(dim(t("Using sound now:")));
            for (exe, name) in &fresh {
                let b = ui.add(Button::new(format!("       {}   {}", short(name, 18), ph::PLUS)).min_size(vec2(0., 34.))).on_hover_text(t("Add it to the map"));
                self.app_icon(ui, Rect::from_center_size(b.rect.left_center() + vec2(21., 0.), Vec2::splat(20.)), exe, true);
                if b.clicked() { pick = Some((exe.clone(), name.clone())); }
            }
        });
        if let Some((exe, name)) = pick { self.add_card(&exe, &name); }
    }
    /// On the map. A browser with a private talk can still get a card for what it plays.
    fn has_card(&self, exe: &str) -> bool { self.graph.sources.iter().any(|s| matches!(&s.kind, Kind::App { exe: e } if same_app(e, exe)) && self.graph.shown(s)) || self.graph.input(exe).is_some_and(|i| i.cable || !is_browser(exe)) }

    fn source_card(&mut self, ui: &mut egui::Ui, id: u32, rect: Rect) {
        let Some(mut s) = self.graph.source(id).cloned() else { return };
        let before = s.clone();
        let is_mic = matches!(s.kind, Kind::Mic { .. });
        let (live, failed, opening, paused, mic) = self.engine.slot(id).map_or_else(Default::default, |x| (x.live.load(Relaxed), x.failed.load(Relaxed), x.opening.load(Relaxed), x.paused.lock().unwrap().clone(), x.device.lock().unwrap().clone()));
        let level = self.src_level.get(&id).copied().unwrap_or(0.);
        let on = s.on && live;
        let call = self.graph.wires.iter().any(|w| w.from == id && w.to == Output::Discord && w.on) && self.engine.slot(id).is_some_and(|x| x.call.load(Relaxed));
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
                if let Some(who) = self.unmuted().filter(|_| !s.on) { line(ui, warn(t("Muted only in MicRouting")), &tr!("{} still hears you", who)); }
                else if !s.on { line(ui, warn(t("Muted: nobody hears you")), t("Silent in every program that uses the virtual mic, and in recordings.")); }
                else if live && self.graph.effect != Effect::Normal { line(ui, RichText::new(tr!("{} voice is on", self.effect_name())).small().color(ACCENT), t("Change it in Voice.")); }
                else if live { line(ui, dim(mic.as_str()), &mic); } else if failed { line(ui, warn(t("No sound from this mic")), t("See Settings for what to check.")); } else { line(ui, warn(t("Not connected")), t("Choose another mic in Settings.")); }
            }
            else if call { line(ui, warn(t("In a talk now")), t("You talk with someone in this program, so friends do not get its sound. It goes on when the talk ends.")); }
            else if let Some(child) = paused { line(ui, warn(tr!("Paused: it opened {}", child)), &tr!("{} was opened from here, so its sound would go along. Close {} and open it from the Start menu.", child, child)); }
            else if failed { line(ui, warn(t("Windows blocks this app")), t("Windows does not let other programs hear this app.")); }
            else if opening { line(ui, dim(t("Connecting…")), t("Waiting for Windows to share this app's sound.")); }
            else if !live { line(ui, dim(t("Closed")), t("Connects by itself when you open it.")); }
            else if !self.graph.wires.iter().any(|w| w.from == id && w.to != Output::Recorder) {
                if ui.add(Button::new(RichText::new(tr!("Send to {}", self.output_name(0))).small().color(ACCENT)).frame(false)).clicked() { self.connect(id, Output::Discord); }
            } else { line(ui, dim(if s.duck { t("Lower while you talk") } else if level > 0.003 { t("Playing") } else { t("Quiet") }), ""); }
        });
        at(ui, Rect::from_min_max(pos2(r.right() - 74., r.top()), pos2(r.right(), r.top() + 30.)), ("switch", id), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(5., 4.);
            let label = tr!("{} on", t(&s.name));
            toggle(ui, &mut s.on, &label).on_hover_text(if s.on { t("On. Click to silence everywhere.") } else { t("Off. Click to turn on.") });
            menu(ui, RichText::new(ph::DOTS_THREE_VERTICAL).size(18.).color(DIM), |ui| {
                if ui.button(tr!("{}  Rename", ph::PENCIL_SIMPLE)).clicked() { self.rename = Some((Id::unique(("name", id)), s.name.clone())); ui.close(); }
                for (to, icon) in [(Output::Discord, ph::MICROPHONE_STAGE), (Output::Headphones, ph::HEADPHONES)] {
                    if self.graph.refusal(id, to).is_some() || self.graph.wires.iter().any(|w| w.from == id && w.to == to && w.on) { continue; }
                    if ui.button(tr!("{}  Connect to {}", icon, self.output_name(to as usize))).clicked() { self.connect(id, to); ui.close(); }
                }
                if is_mic {
                    if ui.button(tr!("{}  Filters and effects", ph::SLIDERS_HORIZONTAL)).clicked() { self.go(Page::Voice); ui.close(); }
                    if ui.button(tr!("{}  Choose mic", ph::GEAR_SIX)).clicked() { self.go(Page::Settings); ui.close(); }
                    return;
                }
                if self.graph.refusal(id, Output::Discord).is_none() && ui.button(format!("{}  {}", if s.duck { ph::CHECK_SQUARE } else { ph::SQUARE }, t("Lower it while I talk"))).on_hover_text(t("Friends hear it more quietly while you speak. What you hear does not change.")).clicked() { s.duck ^= true; }
                if matches!(s.kind, Kind::Sounds { .. }) && ui.button(tr!("{}  Open soundboard", ph::MUSIC_NOTES)).clicked() { self.go(Page::Sounds); ui.close(); }
                if ui.button(tr!("{}  Remove", ph::TRASH_SIMPLE)).clicked() { remove = true; ui.close(); }
            });
        });
        at(ui, Rect::from_min_max(pos2(r.left(), r.top() + 45.), pos2(r.right(), r.top() + 67.)), ("volume", id), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(if s.volume == 0. { ph::SPEAKER_X } else { ph::SPEAKER_HIGH }).size(17.).color(DIM));
            slide(ui, &mut s.volume, 2., 176.).on_hover_text(if matches!(s.kind, Kind::Sounds { .. }) { t("How loud every sound is.") } else { t("How loud others hear it. What you hear does not change.") });
            ui.label(dim(format!("{:.0}%", s.volume * 100.)));
        });
        at(ui, Rect::from_min_max(pos2(r.left(), r.bottom() - 5.), r.max), ("meter", id), Layout::top_down(Align::Min), |ui| meter(ui, level, s.on));
        if remove {
            let (lost, name) = (self.graph.gain(id, Output::Recorder) > 0., t(&s.name).to_string());
            self.graph.remove(id);
            self.src_level.remove(&id);
            self.changed();
            if lost && self.engine.recording().is_some() { self.say(tr!("NOT in this file: {}", name)); } else if lost && self.graph.keep_last { self.say(tr!("Not kept: {}", name)); }
        }
        else if s != before { if let Some(x) = self.graph.sources.iter_mut().find(|x| x.id == id) { *x = s; } self.changed(); }
    }

    /// A program that hears the user: from which mic, and whether it does now.
    fn ear_card(&mut self, ui: &mut egui::Ui, id: Id, rect: Rect) {
        let Some(mut i) = self.ear(id).cloned() else { return };
        let before = i.clone();
        let friends = is_friends(&i.exe);
        let mine = |u: &&crate::apps::MicUser| same_file(&u.exe, &i.exe);
        let listening = self.snap.mic_users.iter().any(|u| mine(&u));
        let wrong = listening && !self.snap.mic_users.iter().filter(mine).any(|u| u.cable == i.cable);
        let open = self.snap.apps.iter().any(|a| same_file(&a.exe, &i.exe));
        // Another program with the real mic hears it too, such as a call in WhatsApp.
        let also = self.on_real_mic(&i.exe);
        let (text, tip) = if wrong && (friends || !i.cable) { (warn(t("Restart its mic")), t("It still uses another mic than the one you wired. Stop its mic and start it again. If that does not help, close the program and open it again, or choose the mic in its own settings.").into()) }
            else if i.cable && !i.on { (warn(t("Does not hear you now")), t("You turned it off. Your voice, music and sounds do not go to it.").into()) }
            else if wrong { (RichText::new(t("Listens to you")).small().color(ACCENT), t("It still has your real microphone. From its next call or recording it hears what friends hear.").into()) }
            else if let Some(why) = self.no_voice().filter(|_| i.cable && listening) { (warn(t("Does not hear you now")), format!("{}: {why}", self.output_name(0))) }
            else if i.cable && listening { (RichText::new(t("Listens to you")).small().color(ACCENT), String::new()) }
            else if let Some(who) = also.filter(|_| listening) { (warn(tr!("{} hears you too", who)), t("It has your real microphone open.").into()) }
            else if listening { (RichText::new(t("Only it hears you")).small().color(GREEN), t("Friends hear you again when it stops listening. Music and sounds you wired go on.").to_string()) }
            else if !open { (dim(t("Closed")), t("Connects by itself when you open it.").into()) }
            else if i.cable { (dim(t("Ready")), t("It hears what friends hear.").into()) }
            else { (dim(t("Private")), t("When it starts listening, your friends stop hearing your mic. When it stops, they hear you again.").into()) };
        card(ui, rect, open && i.on, if listening && !i.cable && !wrong { GREEN } else { EDGE });
        let r = rect.shrink2(vec2(14., 12.));
        let icon = Rect::from_min_size(r.min, Vec2::splat(34.));
        self.app_icon(ui, icon, &i.exe, open);
        let mut remove = false;
        at(ui, Rect::from_min_max(pos2(icon.right() + 10., r.top() - 3.), pos2(r.right() - 26., r.top() + 38.)), ("ear text", id), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            self.name(ui, Id::unique(("ear name", id)), &mut i.name, 130.);
            let l = ui.add(Label::new(text).truncate());
            if !tip.is_empty() { l.on_hover_text(tip); }
        });
        at(ui, Rect::from_min_max(pos2(r.right() - 26., r.top()), pos2(r.right(), r.top() + 30.)), ("ear menu", id), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().button_padding = vec2(5., 4.);
            menu(ui, RichText::new(ph::DOTS_THREE_VERTICAL).size(18.).color(DIM), |ui| {
                if ui.button(tr!("{}  Rename", ph::PENCIL_SIMPLE)).clicked() { self.rename = Some((Id::unique(("ear name", id)), i.name.clone())); ui.close(); }
                if ui.button(tr!("{}  Remove", ph::TRASH_SIMPLE)).clicked() { remove = true; ui.close(); }
            });
        });
        let mut on = if friends { i.on } else { i.cable };
        let flipped = at(ui, Rect::from_min_max(pos2(r.left(), r.bottom() - 20.), r.max), ("ear switch", id), Layout::left_to_right(Align::Center), |ui| {
            let (word, tip) = if friends { (t("It hears me"), t("Off: your voice, music and sounds go to nobody on this mic.")) } else { (t("Friends hear me too"), t("Off: friends do not hear you while it listens. On: it hears what friends hear.")) };
            let b = toggle(ui, &mut on, &format!("{}: {word}", i.name)).on_hover_text(tip);
            b.changed() | ui.add(Label::new(RichText::new(word).small()).truncate().sense(Sense::click())).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        });
        if remove {
            self.graph.unhear(&i.exe);
            self.changed();
            // Another private talk may still hold the voice; the watcher forgets this one only a moment later.
            let held = self.snap.mic_users.iter().any(|u| self.graph.input(&u.exe).is_some_and(|x| !x.cable));
            let heard = !held && self.mic_live() && self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Discord) > 0.);
            if heard && if i.cable { !i.on } else { listening } { self.say(t("Friends hear you again.")); }
        }
        else if flipped { if friends { self.switch(&i.exe); } else { self.hear(&i.exe, &i.name, !i.cable); } }
        else if i != before { if let Some(x) = self.graph.inputs.iter_mut().find(|x| x.exe == i.exe) { *x = i; } self.changed(); }
    }
    /// Friends are switched on their card and on their wire. The others cannot be: they would only take another mic.
    fn switch(&mut self, exe: &str) {
        let Some(i) = self.graph.inputs.iter_mut().find(|i| i.exe == exe) else { return };
        i.on ^= true;
        let off = (!i.on).then(|| i.name.clone());
        self.changed();
        let Some(name) = off else { return };
        // Until its next call it may still have the real mic, which no switch here reaches.
        let real = self.snap.mic_users.iter().any(|u| !u.cable && same_file(&u.exe, exe));
        self.say(if real { format!("{}. {}", tr!("{} still hears you", name), t("It still uses another mic than the one you wired. Stop its mic and start it again. If that does not help, close the program and open it again, or choose the mic in its own settings.")) }
            else { tr!("{} hears nothing now, and no other program on {} does. To keep one, pull your microphone straight into it.", name, self.output_name(0)) });
    }

    fn output_card(&mut self, ui: &mut egui::Ui, i: usize, rect: Rect) {
        let is_main = OUTPUTS[i] == Output::Discord;
        let no_voice = if is_main { self.no_voice() } else { None };
        card(ui, rect, true, EDGE);
        if is_main {
            ui.painter().rect(rect, 16., MAIN_FILL, Stroke::new(1.5, MAIN), StrokeKind::Inside);
            let tag = ui.painter().layout_no_wrap(t("Main").into(), bold_font(11.5), MAIN_FILL);
            let place = Align2::RIGHT_TOP.anchor_size(rect.right_top() + vec2(-12., 12.), tag.size() + vec2(14., 4.));
            ui.painter().rect_filled(place, 8., MAIN);
            ui.painter().galley(place.min + vec2(7., 2.), tag, MAIN_FILL);
            ui.interact(place, Id::unique("main tag"), Sense::hover()).on_hover_text(t("Everything your friends hear passes through here. When your voice does not get here, no program after it hears you."));
        }
        let r = rect.shrink2(vec2(16., 13.));
        let icon = Rect::from_min_size(r.min + vec2(2., 0.), Vec2::splat(34.));
        glyph(ui, icon, [ph::MICROPHONE_STAGE, ph::HEADPHONES][i], if is_main { MAIN } else { ACCENT });
        at(ui, Rect::from_min_max(pos2(icon.right() + 10., r.top() - 3.), pos2(r.right(), r.top() + 38.)), ("out", i), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let mut name = self.output_name(i);
            if self.name(ui, Id::unique(("oname", i)), &mut name, 130.) { self.graph.output_names[i] = name; self.changed(); }
            let small = |ui: &mut egui::Ui, t: RichText| ui.add(Button::new(t).frame(false).truncate());
            ui.spacing_mut().button_padding = Vec2::ZERO;
            match OUTPUTS[i] {
                Output::Discord => { if self.engine.shared.cable.load(Relaxed) { if small(ui, match self.snap.listeners.as_slice() { _ if no_voice.is_some() => warn(no_voice.as_deref().unwrap_or_default()), [] => dim(crate::engine::CABLE), [one] => RichText::new(tr!("{} is listening", one)).small().color(MAIN), many => RichText::new(tr!("{} apps are listening", many.len())).small().color(MAIN) }).on_hover_text(tr!("The virtual mic: what Discord, games and calls hear. They list it as {}. Click for the steps.", self.cable_name())).clicked() { self.go(Page::Settings); self.steps = true; } } else if small(ui, warn(t("Not set up. Click here"))).clicked() { self.go(Page::Settings); } }
                Output::Headphones => {
                    let now = if self.headphones_silent() { warn(t("No sound. Choose one")) } else { dim(t("Only you hear this")) };
                    if small(ui, now).on_hover_text(tr!("Not a mic: what you wire here plays in your ears. Now: {}. Click to change it.", if self.graph.headphones.is_empty() { t("the Windows default output") } else { &self.graph.headphones })).clicked() { self.go(Page::Settings); }
                }
                Output::Recorder => {} // on its own page
            }
        });
        let l = self.out_level[i];
        at(ui, Rect::from_min_max(pos2(r.left() + 2., r.bottom() - 9.), r.max), ("ometer", i), Layout::top_down(Align::Min), |ui| meter(ui, l, true));
    }

    fn alone_window(&mut self, ctx: &egui::Context) {
        let (mut open, mut pick, snap) = (true, None, self.snap.clone());
        egui::Window::new("Talk in private").title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([400., 460.]).show(ctx, |ui| {
            open = !title(ui, t("Talk in private"));
            ui.add(Label::new(dim(t("While the program you choose listens to you, your friends do not hear you."))).wrap());
            ui.add(TextEdit::singleline(&mut self.search).hint_text(tr!("{}  Search", ph::MAGNIFYING_GLASS)).desired_width(f32::INFINITY).margin(vec2(10., 8.)));
            let q = self.search.to_lowercase();
            let name = |a: &crate::apps::App| exe_name(&a.exe).to_lowercase();
            let group = |a: &crate::apps::App| if snap.mic_users.iter().any(|u| same_file(&u.exe, &a.exe)) { 0 } else if is_voice_app(&a.exe) || ["claude", "chatgpt", "code", "cursor"].iter().any(|n| name(a).starts_with(n)) { 1 } else { 2 };
            // Those are the friends themselves.
            let mut list: Vec<_> = snap.apps.iter().filter(|a| a.name.to_lowercase().contains(&q) && !is_friends(&a.exe)).map(|a| (group(a), a)).collect();
            list.sort_by_key(|x| x.0);
            let mut names = std::collections::HashSet::new();
            list.retain(|x| names.insert(name(x.1)));
            egui::ScrollArea::vertical().max_height(340.).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut section = 9;
                for (g, a) in list {
                    if g != section { section = g; ui.add_space(6.); ui.label(dim([t("Uses a mic now"), t("Often used to talk"), t("Other open programs")][g])); }
                    let have = self.graph.input(&a.exe).is_some_and(|i| !i.cable);
                    if self.app_row(ui, &a.exe, &a.name, have).on_hover_text(&a.exe).clicked() { pick = Some(a.clone()); }
                }
            });
        });
        if let Some(a) = pick { self.hear(&a.exe, &a.name, false); open = false; }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) { (self.adding, self.alone) = (false, false); self.search.clear(); }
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
        if self.alone { return self.alone_window(ctx); }
        let record = self.page == Page::Recorder;
        egui::Window::new("Add an app").title_bar(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).fixed_size([400., 460.]).show(ctx, |ui| {
            open = !title(ui, t("Add an app"));
            ui.add(TextEdit::singleline(&mut self.search).hint_text(tr!("{}  Search", ph::MAGNIFYING_GLASS)).desired_width(f32::INFINITY).margin(vec2(10., 8.)));
            let q = self.search.to_lowercase();
            egui::ScrollArea::vertical().max_height(370.).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                let mut section = "";
                for a in snap.apps.iter().filter(|a| if q.is_empty() { a.has_audio } else { a.name.to_lowercase().contains(&q) }) {
                    let title = if a.playing { t("Playing sound now") } else if a.has_audio { t("Can play sound") } else { t("Other open programs") };
                    if title != section { section = title; ui.add_space(6.); ui.label(dim(title)); }
                    let have = if record { self.graph.sources.iter().any(|s| matches!(&s.kind, Kind::App { exe } if same_app(exe, &a.exe)) && self.graph.wires.iter().any(|w| w.from == s.id && w.to == Output::Recorder && w.on)) } else { self.has_card(&a.exe) };
                    if self.app_row(ui, &a.exe, &a.name, have).on_hover_text(&a.exe).clicked() { pick = Some(a.clone()); }
                }
            });
            ui.label(dim(t("Not here? Play a sound in it, or type its name above.")));
        });
        if let Some(a) = pick { if record { let id = self.graph.add_app(&a.exe, &a.name); self.record_source(id, true); } else { self.add_card(&a.exe, &a.name); } open = false; }
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) { self.adding = false; self.search.clear(); }
    }

    /// Every wire on the map, with the places of its two cards.
    fn lines(&self, spots: &[Spot]) -> Vec<(Line, usize, usize)> {
        let g = &self.graph;
        let at = |s: Spot| spots.iter().position(|x| *x == s);
        let mic = g.mic().and_then(|m| at(Spot::Source(m.id)));
        g.wires.iter().enumerate().filter_map(|(k, w)| Some((Line::Wire(k), at(Spot::Source(w.from))?, at(Spot::Out(w.to as usize))?)))
            .chain(g.inputs.iter().enumerate().filter(|x| !x.1.gone).filter_map(|(k, i)| Some((Line::Input(k), if i.cable { at(Spot::Out(0)) } else { mic }?, at(Spot::ear(&i.exe))?)))).collect()
    }
    /// The program that keeps the mic from friends now, by the name on its card.
    fn talking_to(&self) -> Option<String> { let e = self.talking()?; Some(self.graph.input(&e).map_or_else(|| crate::apps::nice_name(&e), |i| i.name.clone())) }
    /// Why friends do not get the voice, when the main card does not get it.
    fn no_voice(&self) -> Option<String> {
        if let Some(who) = self.talking_to() { return Some(tr!("Waiting for {}", who)); }
        if let Some(i) = self.graph.cut() { return Some(tr!("{} is off", i.name)); }
        (!self.mic_live() || !self.graph.mic().is_some_and(|m| self.graph.gain(m.id, Output::Discord) > 0.)).then(|| t("Your voice does not get here").into())
    }
    /// A program to talk to alone that still has the virtual mic open, where friends would be: it hears nothing there.
    pub(super) fn stuck(&self) -> Option<String> {
        let i = self.graph.inputs.iter().find(|i| !i.gone && !i.cable && self.snap.mic_users.iter().any(|u| u.cable && same_file(&u.exe, &i.exe)))?;
        Some(tr!("{} is still connected to {}, so it hears nothing now. Stop its mic and start it once, and it takes your microphone.", i.name, self.output_name(0)))
    }
    /// A line that carries sound now has arrows walking on it; one that is off is broken.
    fn line(&self, ui: &egui::Ui, pts: &[Pos2], hot: bool, on: bool, level: f32, color: Color32) {
        if !on { ui.painter().extend(Shape::dashed_line(pts, Stroke::new(if hot { 4. } else { 2.5 }, OFF), 7., 7.)); return; }
        let sound = level.sqrt() > 0.055; // about -50 dB: arrows walk only while something really plays
        ui.painter().add(Shape::line(pts.to_vec(), Stroke::new(if hot { 5. } else { 2.5 }, color.gamma_multiply(if sound { 0.5 } else { 0.35 }))));
        if sound { for (p, dir) in along(pts, self.phase) { let side = dir.rot90() * 5.; ui.painter().line(vec![p - dir * 5. + side, p, p - dir * 5. - side], Stroke::new(2.5, color)); } }
    }
    fn wires(&mut self, ui: &mut egui::Ui, spots: &[Spot], cards: &[Rect], ends: Vec<(Line, usize, usize)>) {
        let (mut toggle, mut remove) = (None, None);
        let mic = self.graph.mic().map(|m| Spot::Source(m.id));
        let lines: Vec<(Line, usize, usize, Vec<Pos2>, Pos2)> = ends.into_iter().enumerate().map(|(k, (l, a, b))| {
            let pts = route(cards[a].right_center(), cards[b].left_center(), cards, k);
            // One column per output, so switches never cover each other.
            let mid = part(&pts, match spots[b] { Spot::Out(0) => 0.31, Spot::Out(_) => 0.5, _ => 0.8 });
            (l, a, b, pts, mid)
        }).collect();
        // The whole line can be clicked, not only its switch. A switch under the mouse wins over a line.
        let mouse = ui.input(|i| i.pointer.hover_pos()).filter(|_| self.drag.is_none() && !self.adding && self.editing.is_none() && self.setup.is_none() && ui.rect_contains_pointer(ui.clip_rect())).filter(|m| !cards.iter().any(|r| r.expand(5.).contains(*m) || [r.left_center(), r.right_center()].iter().any(|p| p.distance(*m) < 15.)));
        let near = mouse.and_then(|m| lines.iter().enumerate().map(|(k, l)| (k, if l.4.distance(m) < 13. { -1. } else { l.3.windows(2).map(|s| dist(m, s[0], s[1])).fold(f32::MAX, f32::min) })).filter(|x| x.1 < 7.).min_by(|a, b| a.1.total_cmp(&b.1))).map(|x| x.0);
        let mut switches = vec![]; // drawn last, so no wire covers one
        for (k, (line, a, b, pts, mid)) in lines.into_iter().enumerate() {
            let name = |i: usize| match spots[i] { Spot::Source(id) => self.graph.source(id).map_or(String::new(), |s| t(&s.name).into()), Spot::Ear(id) => self.ear(id).map_or(String::new(), |i| i.name.clone()), Spot::Out(i) => self.output_name(i) };
            let waits = spots[b] == Spot::Out(0) && Some(spots[a]) == mic && self.talking().is_some();
            let fixed = match line { Line::Input(k) => Some(&self.graph.inputs[k]).filter(|i| !is_friends(&i.exe)).map(|i| i.cable), _ => None };
            // Whether it is switched on, whether something holds it, how loud it is, and its colour.
            let (set, held, level, color) = match line {
                Line::Wire(k) => { let w = &self.graph.wires[k]; (w.on, waits || !self.graph.source(w.from).is_some_and(|s| s.on), self.src_level.get(&w.from).copied().unwrap_or(0.), ACCENT) }
                Line::Input(k) => {
                    let i = &self.graph.inputs[k];
                    let live = self.snap.mic_users.iter().any(|u| u.cable == i.cable && same_file(&u.exe, &i.exe));
                    (i.on, false, if !live { 0. } else if i.cable { self.out_level[0] } else { 1. }, if i.cable { MAIN } else if live { GREEN } else { ACCENT })
                }
            };
            let on = set && !held;
            if let Some(cable) = fixed {
                self.line(ui, &pts, near == Some(k), on, level, color);
                if near == Some(k) { egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), Id::unique("wire tip"), egui::PopupAnchor::Pointer).show(|ui| ui.label(if cable { t("It hears what friends hear.") } else { t("When it starts listening, your friends stop hearing your mic. When it stops, they hear you again.") })); }
                continue;
            }
            let knob = ui.interact(Rect::from_center_size(mid, Vec2::splat(24.)), Id::unique(("wire", spots[a].id(), spots[b].id())), Sense::click());
            let hot = near == Some(k) || knob.has_focus();
            let state = if on { "on" } else if set { "blocked" } else { "off" };
            let label = format!("{} to {}: {state}", name(a), name(b));
            knob.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, set, &label));
            self.line(ui, &pts, hot, on, level, color);
            switches.push(Shape::Circle(egui::epaint::CircleShape { center: mid, radius: 9., fill: if on { color } else { CARD }, stroke: Stroke::new(if hot { 3. } else { 1.5 }, if on { color } else { OFF }) }));
            // A tick when on, a bar when off, so it never depends on colour alone.
            if on { let way = if lang::rtl() { -1. } else { 1. }; switches.push(Shape::line([(-4., 0.), (-1., 3.), (4., -3.)].map(|(x, y)| mid + vec2(x * way, y)).to_vec(), Stroke::new(2., BG))); }
            else if waits { // a small lock
                let c = Stroke::new(1.5, DIM);
                switches.push(Shape::rect_filled(Rect::from_center_size(mid + vec2(0., 2.), vec2(8., 6.)), 1.5, DIM));
                switches.push(Shape::line([(-2.5, -1.), (-2.5, -3.), (-1.5, -4.5), (1.5, -4.5), (2.5, -3.), (2.5, -1.)].map(|(x, y)| mid + vec2(x, y)).to_vec(), c));
            }
            else { switches.push(Shape::line_segment([mid - vec2(4., 0.), mid + vec2(4., 0.)], Stroke::new(2., DIM))); }
            // A switch that cannot help now says why, and stays as it was.
            let why = if !held { None } else if let Some(who) = self.talking_to().filter(|_| waits) { Some(tr!("{} is listening to you, so your friends wait. They hear you again by themselves when it stops.", who)) } else { Some(tr!("{} is off. Turn on its card first.", name(a))) };
            let hint = if let Some(why) = &why { why.clone() } else if let Line::Input(_) = line { t("Off: your voice, music and sounds go to nobody on this mic.").into() } else { (if set { t("Click to turn it off. Right-click to remove.") } else { t("Click to turn it on. Right-click to remove.") }).to_string() };
            let (left, right) = ui.input(|i| (i.pointer.primary_clicked(), i.pointer.secondary_clicked()));
            if let Line::Wire(w) = line && ((near == Some(k) && right) || (knob.has_focus() && ui.input(|i| i.key_pressed(Key::Delete)))) { remove = Some(w); }
            else if near == Some(k) && left || (knob.has_focus() && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter))) { match why { Some(why) => self.say(why), None => toggle = Some(line) } }
            if near == Some(k) { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); knob.on_hover_text(hint); }
        }
        ui.painter().extend(switches);
        if let Some(k) = remove { self.graph.wires.remove(k); self.changed(); }
        else if let Some(Line::Wire(k)) = toggle { self.graph.wires[k].on ^= true; self.changed(); }
        else if let Some(Line::Input(k)) = toggle { let exe = self.graph.inputs[k].exe.clone(); self.switch(&exe); }
    }
}

/// A sign on the top edge of a card under the mouse: it can be picked up.
fn grip(ui: &egui::Ui, id: Id, r: Rect, show: bool) {
    let over = show && ui.rect_contains_pointer(Rect::from_min_max(r.min - vec2(0., 7.), r.max));
    let k = ui.ctx().animate_bool_with_time(Id::unique(("grip", id)), over, if tray::animations() { 0.12 } else { 0. });
    if k == 0. { return; }
    ui.painter().rect_stroke(r, 16., Stroke::new(1.5, ACCENT.gamma_multiply(0.6 * k)), StrokeKind::Inside);
    let tab = Rect::from_center_size(r.center_top(), vec2(42., 14.));
    ui.painter().rect_filled(tab, 7., ACCENT.gamma_multiply(k));
    for x in [-9., -3., 3., 9.] { for y in [-2.5, 2.5] { ui.painter().circle_filled(tab.center() + vec2(x, y), 1.4, BG.gamma_multiply(k)); } }
}
fn curve(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let d = ((b.x - a.x).abs() * 0.5).clamp(30., if b.x < a.x { 120. } else { f32::MAX });
    let c = CubicBezierShape::from_points_stroke([a, a + vec2(d, 0.), b - vec2(d, 0.), b], false, Color32::TRANSPARENT, Stroke::NONE);
    (0..=32).map(|i| c.sample(i as f32 / 32.)).collect()
}
/// A wire that never goes behind a card, or it would seem to come out of that card: a curve when nothing is in the way,
/// otherwise along the nearest gap above or below the cards. `k` keeps such wires a little apart.
fn route(a: Pos2, b: Pos2, cards: &[Rect], k: usize) -> Vec<Pos2> {
    let direct = curve(a, b);
    if !direct.iter().any(|p| cards.iter().any(|c| c.shrink(2.).contains(*p))) { return direct; }
    let near = |a: Pos2, b: Pos2| cards.iter().filter(|c| c.expand(3.).intersects(Rect::from_two_pos(a, b))).count();
    let step = 15. + (k % 3) as f32 * 4.;
    let (x, z) = (a.x + step, b.x - step);
    let path = |y: f32| [a, pos2(x, a.y), pos2(x, y), pos2(z, y), pos2(z, b.y), b];
    let cost = |y: f32| path(y)[1..5].windows(2).map(|s| s[0].distance(s[1]) + 4000. * near(s[0], s[1]) as f32).sum::<f32>();
    let y = cards.iter().flat_map(|c| [c.top() - 7., c.bottom() + 7.]).min_by(|p, q| cost(*p).total_cmp(&cost(*q))).unwrap_or(a.y);
    let p = path(y + (k % 3) as f32 * 3. - 3.);
    let mut v = vec![a];
    for w in p.windows(3) { // round each corner
        let r = (w[0].distance(w[1]) / 2.).min(w[1].distance(w[2]) / 2.).min(12.);
        let (s, e) = (w[1] + (w[0] - w[1]).normalized() * r, w[1] + (w[2] - w[1]).normalized() * r);
        v.extend((0..=6).map(|i| { let q = i as f32 / 6.; s.lerp(w[1], q).lerp(w[1].lerp(e, q), q) }));
    }
    v.push(b);
    v
}
/// The point this far along a line, from 0 to 1.
fn part(pts: &[Pos2], at: f32) -> Pos2 {
    let mut left = pts.windows(2).map(|s| s[0].distance(s[1])).sum::<f32>() * at;
    for s in pts.windows(2) { let d = s[0].distance(s[1]); if left <= d { return s[0].lerp(s[1], left / d.max(1e-6)); } left -= d; }
    pts[pts.len() - 1]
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
    fn cards_stand_in_a_tree() {
        let src = |pos| Card { pos, size: SRC, column: 0, turn: 0 };
        let out = |turn, pos| Card { pos, size: OUT, column: 1, turn };
        // The mic, the sounds, Claude, Discord, then the main card, the headphones and the recorder.
        let wires = [(0, 4), (1, 4), (1, 5), (0, 2), (4, 3), (3, 6)];
        let forward = |v: &[Rect]| wires.iter().all(|w| v[w.0].right() + 50. <= v[w.1].left()) && (0..v.len()).all(|i| (0..i).all(|j| !v[i].intersects(v[j])));
        let cards = |pos: [Option<[f32; 2]>; 7]| -> Vec<Card> { (0..7).map(|i| if i < 4 { src(pos[i]) } else { out(i - 3, pos[i]) }).collect() };
        for width in [700., 1600., 2500.] {
            let v = arrange(&cards([None; 7]), &wires, width, false);
            assert!(forward(&v));
            assert!(v[4].center().y == v[3].center().y && v[3].center().y == v[6].center().y, "Discord and its recorder follow the main card in one line");
            assert!(v[2].top() < v[4].top());
        }
        // Discord was dragged under the mic: it stays until a new wire needs it on the right, and takes its recorder along.
        let old = [Some([0., 0.]), Some([0., 240.]), Some([400., 0.]), Some([0., 380.]), Some([400., 140.]), Some([400., 260.]), Some([400., 380.])];
        let v = arrange(&cards(old), &wires, 1600., false);
        assert_eq!(v.iter().map(|r| Some(r.min.into())).collect::<Vec<_>>(), old);
        let v = arrange(&cards(old), &wires, 1600., true);
        assert!(forward(&v));
        for i in [0, 1, 2, 4, 5] { assert_eq!(Some(v[i].min.into()), old[i], "the others stay"); }
        // Two that feed each other still get a place.
        assert_eq!(arrange(&cards([None; 7]), &[(2, 4), (4, 2)], 1600., true).len(), 7);
        // A new card never lands on a dragged one.
        let v = arrange(&[src(Some([20., 30.])), src(None), src(None)], &[], 900., false);
        assert!(v[0].min == pos2(20., 30.) && !v[1].intersects(v[0]) && !v[2].intersects(v[0]) && !v[2].intersects(v[1]));
    }
    #[test]
    fn arrows_are_evenly_spaced_across_bends() {
        let v = along(&[pos2(0., 0.), pos2(50., 0.), pos2(50., 60.)], 10.);
        assert_eq!(v.iter().map(|a| a.0).collect::<Vec<_>>(), [pos2(10., 0.), pos2(44., 0.), pos2(50., 28.)]);
    }
    #[test]
    fn a_wire_goes_around_the_cards() {
        let card = |x, y| Rect::from_min_size(pos2(x, y), SRC);
        let (mic, between, app) = (card(0., 0.), card(400., 0.), card(800., 0.));
        let cards = [mic, between, app];
        let hidden = |v: &[Pos2]| (0..=400).map(|i| part(v, i as f32 / 400.)).filter(|p| cards.iter().any(|c| c.shrink(2.).contains(*p))).count();
        for (a, b) in [(mic, app), (app, mic), (between, between), (mic, between)] {
            let v = route(a.right_center(), b.left_center(), &cards, 0);
            assert_eq!((v[0], v[v.len() - 1], hidden(&v)), (a.right_center(), b.left_center(), 0));
        }
        assert_eq!(part(&[pos2(0., 0.), pos2(10., 0.), pos2(10., 30.)], 0.5), pos2(10., 10.));
    }
}
