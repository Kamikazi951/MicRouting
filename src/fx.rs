//! Voice effects for fun. They run after the cleaning, on the mic only.
use crate::{dsp::{Biquad, FRAME, Stft}, queue::cubic};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Effect { #[default] Normal, Deep, Monster, High, Chipmunk, Robot, Alien, Radio, Echo }

pub const EFFECTS: [Effect; 9] = [Effect::Normal, Effect::Deep, Effect::Monster, Effect::High, Effect::Chipmunk, Effect::Robot, Effect::Alien, Effect::Radio, Effect::Echo];

const RING: usize = 8192;
const FADE: usize = 256;
const LAGS: std::ops::RangeInclusive<usize> = 200..=800; // covers one period of a voice down to 60 Hz

/// Reads the last moments of the voice faster or slower. When it runs out it jumps by the distance where
/// the wave looks most alike, so there is no click and about 10 ms of delay.
struct Pitch { ring: Vec<f32>, w: usize, delay: f32, old: f32, fade: usize }
impl Pitch {
    fn new() -> Self { Self { ring: vec![0.; RING], w: 0, delay: 400., old: 0., fade: 0 } }
    fn at(&self, back: usize) -> f32 { self.ring[self.w.wrapping_sub(back) & (RING - 1)] }
    fn read(&self, d: f32) -> f32 {
        let i = (d as usize).max(1);
        cubic([self.at(i + 2), self.at(i + 1), self.at(i), self.at(i - 1)], 1. - (d - i as f32).clamp(0., 1.))
    }
    fn best_lag(&self, back: bool) -> usize {
        let d = self.delay as usize;
        LAGS.step_by(2).map(|lag| {
            let to = if back { d + lag } else { d - lag };
            let (mut same, mut power) = (0., 1e-9);
            for j in (0..400).step_by(2) { let (a, b) = (self.at(d + j), self.at(to + j)); same += a * b; power += b * b; }
            (lag, same / power.sqrt())
        }).max_by(|a, b| a.1.total_cmp(&b.1)).map_or(*LAGS.start(), |x| x.0)
    }
    fn run(&mut self, x: f32, ratio: f32) -> f32 {
        self.w = (self.w + 1) & (RING - 1);
        self.ring[self.w] = x;
        self.delay += 1. - ratio;
        self.old += 1. - ratio;
        let up = ratio > 1.;
        if self.fade == 0 && if up { self.delay < FADE as f32 * (ratio - 1.) + 3. } else { self.delay > (LAGS.end() + 4) as f32 } {
            let lag = self.best_lag(up) as f32;
            self.old = self.delay;
            self.delay += if up { lag } else { -lag };
            self.fade = FADE;
        }
        let y = self.read(self.delay);
        if self.fade == 0 { return y; }
        let k = self.fade as f32 / FADE as f32;
        self.fade -= 1;
        y + (self.read(self.old) - y) * k
    }
}

pub struct Fx { now: Effect, pitch: Pitch, stft: Stft, band: [Biquad; 4], echo: Vec<f32>, at: usize, phase: f32 }
impl Fx {
    pub fn new() -> Self {
        let mut band: [Biquad; 4] = Default::default();
        for (b, q) in band.iter_mut().zip([0.541, 1.307, 0.541, 1.307]) { b.high_pass(400., q); }
        for (b, q) in band[2..].iter_mut().zip([0.541, 1.307]) { b.low_pass(3000., q); }
        Self { now: Effect::Normal, pitch: Pitch::new(), stft: Stft::new(), band, echo: vec![0.; 12000], at: 0, phase: 0. }
    }
    pub fn process(&mut self, e: Effect, x: &mut [f32; FRAME]) {
        let fresh = e != self.now;
        if fresh { *self = Self::new(); self.now = e; }
        let shift = |p: &mut Pitch, x: &mut [f32; FRAME], ratio| for v in x.iter_mut() { *v = p.run(*v, ratio); };
        match e {
            Effect::Normal => {}
            Effect::Deep => shift(&mut self.pitch, x, 0.8),
            Effect::Monster => shift(&mut self.pitch, x, 0.62),
            Effect::High => shift(&mut self.pitch, x, 1.3),
            Effect::Chipmunk => shift(&mut self.pitch, x, 1.65),
            // Every sound wave lined up: the voice keeps its words and loses its melody.
            Effect::Robot => self.stft.run(x, |s| for (k, c) in s.iter_mut().enumerate() { *c = (c.norm() * if k % 2 == 0 { 0.7 } else { -0.7 }).into(); }),
            Effect::Alien => {
                shift(&mut self.pitch, x, 1.15);
                for v in x.iter_mut() { self.phase = (self.phase + 75. / 48000.) % 1.; *v *= 1.4 * (std::f32::consts::TAU * self.phase).sin(); }
            }
            Effect::Radio => for v in x.iter_mut() { let y = self.band.iter_mut().fold(*v, |y, b| b.run(y)); *v = (y * 5.).tanh() * 0.4; },
            Effect::Echo => for v in x.iter_mut() { let y = *v + self.echo[self.at] * 0.45; self.echo[self.at] = y; self.at = (self.at + 1) % self.echo.len(); *v = y; },
        }
        if fresh { for (i, v) in x.iter_mut().enumerate() { *v *= i as f32 / FRAME as f32; } } // no click at the switch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Effect; 9] = [Effect::Normal, Effect::Deep, Effect::Monster, Effect::High, Effect::Chipmunk, Effect::Robot, Effect::Alien, Effect::Radio, Effect::Echo];
    /// A buzzy vowel at `hz`, one second.
    fn voice(hz: f32) -> Vec<f32> { (0..48000).map(|i| (1..8).map(|h| (std::f32::consts::TAU * hz * h as f32 * i as f32 / 48000.).sin() / h as f32).sum::<f32>() * 0.15).collect() }
    fn run(e: Effect, x: &[f32]) -> Vec<f32> { let mut f = Fx::new(); x.chunks_exact(FRAME).flat_map(|c| { let mut c: [f32; FRAME] = c.try_into().unwrap(); f.process(e, &mut c); c }).collect() }
    /// Loudest repeat distance, as a frequency.
    fn pitch(x: &[f32]) -> f32 {
        let x = &x[20000..28000];
        let c: Vec<f32> = (0..700).map(|lag| x[..7000].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum()).collect();
        let top = c[100..].iter().copied().fold(0., f32::max);
        48000. / (100..700).find(|&l| c[l] > 0.93 * top && c[l] >= c[l - 1] && c[l] >= c[(l + 1).min(699)]).unwrap() as f32
    }
    #[test]
    fn pitch_moves_by_the_right_amount() {
        for (e, want) in [(Effect::Normal, 150.), (Effect::Deep, 120.), (Effect::Monster, 93.), (Effect::High, 195.), (Effect::Chipmunk, 247.5), (Effect::Robot, 100.)] {
            let got = pitch(&run(e, &voice(150.)));
            assert!((got / want - 1.).abs() < 0.05, "{e:?}: {got} not {want}");
        }
    }
    #[test]
    fn no_effect_clicks_blows_up_or_goes_quiet() {
        let x = voice(130.);
        let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
        for e in ALL {
            let y = run(e, &x);
            let level = rms(&y[9600..]) / rms(&x[9600..]);
            assert!(y.iter().all(|v| v.is_finite() && v.abs() < 2.) && (0.3..2.5).contains(&level), "{e:?}: {level}");
            assert!(run(e, &[0.; 48000]).iter().all(|v| *v == 0.), "{e:?} makes noise in silence");
        }
        // A splice that jumps would show as a step far bigger than the voice ever makes.
        let step = |x: &[f32]| x[9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        for e in [Effect::Deep, Effect::Monster, Effect::High, Effect::Chipmunk] { assert!(step(&run(e, &x)) < 2.5 * step(&x), "{e:?} clicks"); }
    }
}
