//! Right to left. The pages are laid out from left to right as always; just before Windows draws a frame, all of it is
//! turned around as in a mirror, and the mouse is turned the same way before the pages see it. Only what is inside a
//! word or a picture stays as it was. So no page has to know about it.
use super::*;
use crate::lang;
use eframe::egui::{Event, FullOutput, Galley, Plugin, RawInput, Shape, emath::GuiRounding, epaint::text::Row};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Mirror { /// Turned texts, so one that did not change is not turned again. The last part says it was on screen in this frame.
    texts: HashMap<usize, (Arc<Galley>, Arc<Galley>, bool)> }

impl Plugin for Mirror {
    fn debug_name(&self) -> &'static str { "mirror" }
    fn input_hook(&mut self, ctx: &egui::Context, input: &mut RawInput) {
        if !lang::rtl() { return; }
        let r = input.screen_rect.unwrap_or_else(|| ctx.viewport_rect());
        let sum = r.left() + r.right();
        for e in &mut input.events {
            match e {
                Event::PointerMoved(p) | Event::PointerButton { pos: p, .. } | Event::Touch { pos: p, .. } => p.x = sum - p.x,
                Event::MouseMoved(d) | Event::MouseWheel { delta: d, .. } => d.x = -d.x,
                Event::Key { key: k @ (Key::ArrowLeft | Key::ArrowRight), .. } => *k = if *k == Key::ArrowLeft { Key::ArrowRight } else { Key::ArrowLeft },
                _ => {}
            }
        }
    }
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut FullOutput) {
        if !lang::rtl() { self.texts.clear(); return; }
        let r = ctx.viewport_rect();
        let sum = r.left() + r.right();
        for s in &mut output.shapes { s.clip_rect = turn(s.clip_rect, sum); self.shape(&mut s.shape, sum); }
        self.texts.retain(|_, t| std::mem::take(&mut t.2));
        if let Some(i) = &mut output.platform_output.ime { i.rect = turn(i.rect, sum); i.cursor_rect = turn(i.cursor_rect, sum); }
    }
}
fn turn(r: Rect, sum: f32) -> Rect { Rect::from_min_max(pos2(sum - r.max.x, r.min.y), pos2(sum - r.min.x, r.max.y)) }

impl Mirror {
    fn shape(&mut self, s: &mut Shape, sum: f32) {
        let x = |p: &mut Pos2| p.x = sum - p.x;
        match s {
            Shape::Noop | Shape::Callback(_) => {}
            Shape::Vec(v) => for s in v { self.shape(s, sum); },
            Shape::Circle(c) => x(&mut c.center),
            Shape::Ellipse(e) => x(&mut e.center),
            Shape::LineSegment { points, .. } => points.iter_mut().for_each(x),
            Shape::Path(p) => p.points.iter_mut().for_each(x),
            Shape::QuadraticBezier(b) => b.points.iter_mut().for_each(x),
            Shape::CubicBezier(b) => b.points.iter_mut().for_each(x),
            Shape::Clear(r) => *r = turn(*r, sum),
            Shape::Band(b) => { for p in &mut b.points { p.x = sum - p.x; } b.points.reverse(); } // its points go from left to right
            Shape::Rect(r) => { r.rect = turn(r.rect, sum); let c = &mut r.corner_radius; (c.nw, c.ne, c.sw, c.se) = (c.ne, c.nw, c.se, c.sw); }
            Shape::Mesh(m) => for v in &mut Arc::make_mut(m).vertices { v.pos.x = sum - v.pos.x; },
            Shape::Text(t) => {
                t.pos.x = (sum - t.pos.x).round_to_pixels(t.galley.pixels_per_point);
                let kept = self.texts.entry(Arc::as_ptr(&t.galley) as usize).or_insert_with(|| (t.galley.clone(), Arc::new(galley(&t.galley)), true));
                kept.2 = true;
                t.galley = kept.1.clone();
            }
        }
    }
}
/// The same text seen from its right end: x = 0 is where it starts, and it goes to the left.
fn galley(g: &Galley) -> Galley {
    let mut g = g.clone();
    let px = g.pixels_per_point;
    for r in &mut g.rows {
        r.pos.x = (-r.pos.x - r.row.size.x).round_to_pixels(px);
        row(Arc::make_mut(&mut r.row), px);
    }
    (g.rect, g.mesh_bounds) = (turn(g.rect, 0.), turn(g.mesh_bounds, 0.));
    g
}
fn arabic(c: char) -> bool { matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}') }
fn icon(c: char) -> bool { matches!(c, '\u{e000}'..='\u{f8ff}') }
/// Glyphs that keep their order: one Arabic word (its letters come already in drawing order, because its font draws no
/// spaces), or English words and numbers with what is between them. Everything else is alone.
fn blocks(c: &[char]) -> Vec<std::ops::Range<usize>> {
    let latin = |i: usize| c.get(i).is_some_and(|c| c.is_alphanumeric() && !arabic(*c));
    let (mut v, mut i) = (vec![], 0);
    while i < c.len() {
        let mut end = i + 1;
        if arabic(c[i]) { while end < c.len() && arabic(c[end]) { end += 1; } }
        else if latin(i) || (matches!(c[i], '+' | '-' | '−' | '~' | '.' | '&') && latin(i + 1)) {
            let mut k = end;
            while k < c.len() && !arabic(c[k]) && !icon(c[k]) { if latin(k) || (c[k] == '%' && latin(k - 1)) || (c[k] == ')' && c[i..k].contains(&'(')) { end = k + 1; } k += 1; }
        }
        v.push(i..end);
        i = end;
    }
    v
}
fn row(r: &mut Row, px: f32) {
    let w = r.size.x;
    let glyphs = r.visuals.glyph_vertex_range.clone();
    let mesh = &mut r.visuals.mesh.vertices;
    for (i, v) in mesh.iter_mut().enumerate() { if !glyphs.contains(&i) { v.pos.x = w - v.pos.x; } } // underlines and what is behind the text
    let chars: Vec<char> = r.glyphs.iter().map(|g| g.chr).collect();
    for b in blocks(&chars) {
        let part = &mut r.glyphs[b];
        let (from, to) = part.iter().fold((f32::MAX, f32::MIN), |(a, z), g| (a.min(g.pos.x), z.max(g.pos.x + g.advance_width)));
        let by = (w - to - from).round_to_pixels(px);
        for g in part {
            g.pos.x += by;
            if !g.uv_rect.is_nothing() { for v in &mut mesh[g.first_vertex as usize..][..4] { v.pos.x += by; } }
        }
    }
    r.visuals.mesh_bounds = mesh.iter().fold(Rect::NOTHING, |mut r, v| { r.extend_with(v.pos); r });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(s: &str) -> Vec<String> { let c: Vec<char> = s.chars().collect(); blocks(&c).into_iter().map(|b| c[b].iter().collect()).collect() }
    #[test]
    fn words_and_numbers_stay_whole() {
        assert_eq!(cut("افتح Discord Voice, ثم"), ["افتح", " ", "Discord Voice", ",", " ", "ثم"]);
        assert_eq!(cut("100% -6 dB"), ["100% -6 dB"]);
        assert_eq!(cut("+6 dB الآن"), ["+6 dB", " ", "الآن"]);
        assert_eq!(cut("Mic (Razer V3)."), ["Mic (Razer V3)", "."]);
        assert_eq!(cut("\u{e100}  Chrome"), ["\u{e100}", " ", " ", "Chrome"]);
    }
    #[test]
    fn a_click_lands_on_what_is_drawn_there() {
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(100., 50.))), events: vec![Event::PointerMoved(pos2(10., 5.))], ..Default::default() };
        let r = turn(Rect::from_min_max(pos2(5., 0.), pos2(20., 9.)), 100.);
        for e in &mut input.events { if let Event::PointerMoved(p) = e { p.x = 100. - p.x; } }
        assert!(matches!(input.events[0], Event::PointerMoved(p) if turn(r, 100.).contains(p) == false && r.contains(p)));
    }
}
