//! Mic clean-up. Works on 10 ms mono frames at 48 kHz. Only the mic goes through here.
use dfn3_rs::Denoiser;
use nnnoiseless::DenoiseState;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};

pub const FRAME: usize = 480;
pub const RATE: f32 = 48000.;
const CEILING: f32 = 0.891; // -1 dBFS

/// Every control is 0 (off) to 1 (strongest), except `tone`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanSettings {
    pub noise: f32,
    pub breath: f32,
    pub rumble: f32,
    pub echo: f32,
    /// Lifts a quiet voice and holds back a loud one.
    pub even: f32,
    /// Decibels for bass, body, clarity and air.
    pub tone: [f32; 4],
    /// Warm overtones.
    pub rich: f32,
}
impl CleanSettings {
    pub const OFF: Self = Self { noise: 0., breath: 0., rumble: 0., echo: 0., even: 0., tone: [0.; 4], rich: 0. };
    pub const NATURAL: Self = Self { noise: 0.9, breath: 0.3, rumble: 0.4, ..Self::OFF };
    pub const CLEAN: Self = Self { noise: 1., breath: 0.7, rumble: 0.6, echo: 0.3, ..Self::OFF };
    pub const NOISY_ROOM: Self = Self { noise: 1., breath: 1., rumble: 0.8, echo: 0.6, ..Self::OFF };
}
impl Default for CleanSettings {
    fn default() -> Self { Self::CLEAN }
}

fn db(v: f32) -> f32 { 10f32.powf(v / 20.) }
/// Per-sample smoothing factor for a time constant in milliseconds.
fn smooth(ms: f32) -> f32 { (-1000. / (ms * RATE)).exp() }

#[derive(Clone, Default)]
pub struct Biquad { b: [f32; 3], a: [f32; 2], z: [f32; 2] }
impl Biquad {
    pub fn high_pass(&mut self, hz: f32, q: f32) { self.pass(hz, q, 1.) }
    pub fn low_pass(&mut self, hz: f32, q: f32) { self.pass(hz, q, -1.) }
    /// Lifts or lowers one part of the sound by `gain` dB. `side`: -1 everything below `hz`, 0 around it, 1 everything above.
    fn tone(&mut self, hz: f32, gain: f32, side: i32) {
        let a = 10f32.powf(gain / 40.);
        let (s, c) = (std::f32::consts::TAU * hz / RATE).sin_cos();
        let al = s / 2. * if side == 0 { 1. / 0.9 } else { std::f32::consts::SQRT_2 };
        let (b, d) = if side == 0 { ([1. + al * a, -2. * c, 1. - al * a], [1. + al / a, -2. * c, 1. - al / a]) } else {
            let (c, k, r) = (c * -side as f32, side as f32, 2. * a.sqrt() * al); // the high shelf is the low one mirrored
            ([a * (a + 1. - (a - 1.) * c + r), -2. * k * a * (a - 1. - (a + 1.) * c), a * (a + 1. - (a - 1.) * c - r)], [a + 1. + (a - 1.) * c + r, 2. * k * (a - 1. + (a + 1.) * c), a + 1. + (a - 1.) * c - r])
        };
        self.b = b.map(|v| v / d[0]);
        self.a = [d[1] / d[0], d[2] / d[0]];
    }
    fn pass(&mut self, hz: f32, q: f32, side: f32) {
        let w = std::f32::consts::TAU * hz / RATE;
        let (s, c) = w.sin_cos();
        let al = s / (2. * q);
        let a0 = 1. + al;
        let b = (1. + side * c) / 2. / a0;
        self.b = [b, -2. * side * b, b];
        self.a = [-2. * c / a0, (1. - al) / a0];
    }
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

const BINS: usize = FRAME + 1;
const ECHO_LAG: usize = 5; // frames: what is left after 50 ms counts as room echo
const ECHO_DECAY: f32 = 0.178; // power left after 50 ms in a room with a 0.4 s decay

/// Overlapping frames through the frequency domain; 10 ms of delay.
pub struct Stft {
    fwd: Arc<dyn RealToComplex<f32>>, inv: Arc<dyn ComplexToReal<f32>>,
    win: Vec<f32>, prev: Vec<f32>, tail: Vec<f32>, buf: Vec<f32>,
    spec: Vec<Complex32>, sf: Vec<Complex32>, si: Vec<Complex32>,
}
impl Stft {
    pub fn new() -> Self {
        let n = FRAME * 2;
        let mut p = RealFftPlanner::<f32>::new();
        let (fwd, inv) = (p.plan_fft_forward(n), p.plan_fft_inverse(n));
        Self {
            win: (0..n).map(|i| (std::f32::consts::PI * (i as f32 + 0.5) / n as f32).sin()).collect(),
            prev: vec![0.; FRAME], tail: vec![0.; FRAME], buf: vec![0.; n],
            spec: fwd.make_output_vec(), sf: fwd.make_scratch_vec(), si: inv.make_scratch_vec(), fwd, inv,
        }
    }
    pub fn run(&mut self, x: &mut [f32; FRAME], edit: impl FnOnce(&mut [Complex32])) {
        self.buf[..FRAME].copy_from_slice(&self.prev);
        self.buf[FRAME..].copy_from_slice(x);
        self.prev.copy_from_slice(x);
        for (b, w) in self.buf.iter_mut().zip(&self.win) { *b *= w; }
        // Lengths are fixed above, so the transforms cannot fail.
        let _ = self.fwd.process_with_scratch(&mut self.buf, &mut self.spec, &mut self.sf);
        edit(&mut self.spec);
        self.spec[0].im = 0.;
        self.spec[BINS - 1].im = 0.;
        let _ = self.inv.process_with_scratch(&mut self.spec, &mut self.buf, &mut self.si);
        let norm = 1. / (FRAME * 2) as f32;
        for i in 0..FRAME {
            x[i] = self.tail[i] + self.buf[i] * self.win[i] * norm;
            self.tail[i] = self.buf[FRAME + i] * self.win[FRAME + i] * norm;
        }
    }
}

/// Late-reverb suppression: predicts the room's tail from the sound 50 ms earlier and lowers it.
struct Dereverb { stft: Stft, power: Vec<f32>, past: Vec<Vec<f32>>, gain: Vec<f32>, at: usize }
impl Dereverb {
    fn new() -> Self { Self { stft: Stft::new(), power: vec![0.; BINS], past: vec![vec![0.; BINS]; ECHO_LAG], gain: vec![1.; BINS], at: 0 } }
    fn run(&mut self, x: &mut [f32; FRAME], amount: f32) {
        let floor = db(-18. * amount);
        let over = 1. + 1.5 * amount;
        let Self { stft, power, past, gain, at } = self;
        stft.run(x, |spec| for k in 0..BINS {
            let p = 0.5 * power[k] + 0.5 * spec[k].norm_sqr();
            power[k] = p;
            let late = ECHO_DECAY * std::mem::replace(&mut past[*at][k], p);
            let g = if amount > 0. { (1. - over * late / (p + 1e-12)).max(0.).sqrt().max(floor) } else { 1. };
            gain[k] = if g > gain[k] { g } else { 0.4 * gain[k] + 0.6 * g };
            spec[k] *= gain[k];
        });
        *at = (*at + 1) % ECHO_LAG;
    }
}

fn listen(ear: &mut DenoiseState<'static>, x: &[f32; FRAME]) -> f32 { ear.process_frame(&mut [0.; FRAME], &x.map(|v| v * 32768.)) }

/// Where each tone control works, and on which side of that.
const TONES: [(f32, i32); 4] = [(220., -1), (420., 0), (3200., 0), (7500., 1)];

/// What the four controls together do at `hz`, in dB, for the drawing.
pub fn tone_at(tone: &[f32; 4], hz: f32) -> f32 {
    let w = std::f32::consts::TAU * hz / RATE;
    let (z1, z2) = (Complex32::from_polar(1., -w), Complex32::from_polar(1., -2. * w));
    tone.iter().zip(TONES).map(|(gain, (at, side))| {
        let mut f = Biquad::default();
        f.tone(at, *gain, side);
        20. * ((f.b[0] + z1 * f.b[1] + z2 * f.b[2]) / (1. + z1 * f.a[0] + z2 * f.a[1])).norm().log10()
    }).sum()
}

/// Like a sound engineer's hand on the fader: it finds how loud the person is and moves only while they talk, so pauses never
/// get loud. Behind it a fast compressor brings soft words close to strong ones, which is most of what radio sounds like.
struct Level { heard: f32, gain: f32, env: f32, amount: f32, shown: f32 }
impl Level {
    const TARGET: f32 = -18.;
    const MAKEUP: f32 = 8.;
    fn new() -> Self { Self { heard: Self::TARGET, gain: 0., env: 0., amount: 0., shown: 0. } }
    /// How much a soft sound comes up now, in dB.
    fn lift(&self) -> f32 { (self.gain + Self::MAKEUP * self.amount).max(0.) }
    fn run(&mut self, x: &mut [f32; FRAME], amount: f32, talking: bool) {
        let now = 10. * (x.iter().map(|v| v * v).sum::<f32>() / FRAME as f32 + 1e-10).log10();
        // Quieter parts of a word say little about how loud the person is.
        if talking && now > self.heard - 15. { self.heard += (now - self.heard) * if now > self.heard { 0.08 } else { 0.02 }; }
        else if talking { self.heard -= 0.2; } // 20 dB a second, for someone who moves away
        let to = if amount > 0. { (Self::TARGET - self.heard).clamp(-12., 24.) * amount } else { 0. };
        let step = if to < self.gain || amount == 0. { 0.3 } else if talking { 0.2 } else { 0. };
        let (from, till) = (self.gain, self.gain + (to - self.gain).clamp(-step, step));
        self.gain = till;
        let (att, rel) = (smooth(3.), smooth(90.));
        let was = std::mem::replace(&mut self.amount, amount);
        let press = |env: f32| Self::MAKEUP - 0.75 * (20. * (env + 1e-6).log10() + 24.).max(0.); // 4 to 1 above -24 dB, then all of it up again
        for (i, v) in x.iter_mut().enumerate() {
            let t = i as f32 / FRAME as f32;
            *v *= db(from + (till - from) * t);
            let a = v.abs();
            self.env = a + (self.env - a) * if a > self.env { att } else { rel };
            if was + amount > 0. { *v *= db((was + (amount - was) * t) * press(self.env)); }
        }
        if amount == 0. { self.shown = 0.; } else if talking { self.shown += (till + amount * press(self.env) - self.shown) * 0.05; } else { self.shown *= 0.99; }
    }
}

/// The overtones a warm tube adds. Small speakers cannot play a deep voice, but the ear hears it from its overtones.
#[derive(Default)]
struct Rich { low: Biquad, high: Biquad, amount: f32 }
impl Rich {
    fn run(&mut self, x: &mut [f32; FRAME], amount: f32) {
        let was = std::mem::replace(&mut self.amount, amount);
        if was + amount == 0. { return; }
        if was == 0. { self.low = Biquad::default(); self.high = Biquad::default(); self.low.low_pass(900., 0.7); self.high.high_pass(130., 0.7); }
        for (i, v) in x.iter_mut().enumerate() {
            let bent = (5. * self.low.run(*v) + 0.4).tanh() - 0.38;
            *v += (was + (amount - was) * i as f32 / FRAME as f32) * 0.22 * self.high.run(bent);
        }
    }
}
/// Holds back only a sharp S, which "Clarity" and "Air" would make worse.
#[derive(Default)]
struct Soften { low: Biquad, high: Biquad, env: f32, on: f32 }
impl Soften {
    fn run(&mut self, x: &mut [f32; FRAME], on: bool) {
        let to = on as u8 as f32;
        let was = std::mem::replace(&mut self.on, to);
        if was + to == 0. { return; }
        if was == 0. { *self = Self { on: to, ..Self::default() }; self.low.low_pass(5000., 0.5); self.high.high_pass(5000., 0.5); }
        let (att, rel) = (smooth(1.), smooth(50.));
        for (i, v) in x.iter_mut().enumerate() {
            let (low, s) = (self.low.run(*v), -self.high.run(*v)); // with these two the parts stay in step
            let a = s.abs();
            self.env = a + (self.env - a) * if a > self.env { att } else { rel };
            *v += (was + (to - was) * i as f32 / FRAME as f32) * (low + s * (0.06 / self.env.max(1e-6)).min(1.) - *v);
        }
    }
}

pub struct Cleaner {
    hp: [Biquad; 2], hp_hz: f32,
    // shortcut: takes about a third of a core on processors without AVX2 (before 2013), swap in nnnoiseless there if anyone needs it
    denoiser: Box<Denoiser>,
    /// The small filter only answers "is this a voice?", once before the noise is gone and once after.
    ears: [Box<DenoiseState<'static>>; 2], heard: [f32; 4],
    dereverb: Dereverb,
    gate: f32, hold: u32,
    tone: [Biquad; 4], tone_now: [f32; 4],
    level: Level, rich: Rich, soften: Soften,
    /// 0..1, how sure the detector is that this is a voice.
    pub voice: f32,
}
impl Cleaner {
    pub fn new() -> Self {
        let mut denoiser = Box::new(Denoiser::new());
        denoiser.set_thresholds(-100., 100., 100.); // never take the shortcuts, they let noise through
        Self { hp: Default::default(), hp_hz: 0., denoiser, ears: [DenoiseState::new(), DenoiseState::new()], heard: [0.; 4], dereverb: Dereverb::new(), gate: 1., hold: 0, tone: std::array::from_fn(|_| Biquad { b: [1., 0., 0.], ..Default::default() }), tone_now: [0.; 4], level: Level::new(), rich: Rich::default(), soften: Soften::default(), voice: 0. }
    }
    /// Constant 40 ms delay whatever the settings, so moving a slider never jumps.
    pub fn process(&mut self, s: &CleanSettings, x: &mut [f32; FRAME]) {
        for v in x.iter_mut() { *v = if v.is_finite() { v.clamp(-4., 4.) } else { 0. }; }
        if s.rumble > 0. {
            let hz = 40. + 80. * s.rumble;
            if hz != self.hp_hz { self.hp_hz = hz; self.hp[0].high_pass(hz, 0.541); self.hp[1].high_pass(hz, 1.307); }
            for v in x.iter_mut() { let y = self.hp[0].run(*v); *v = self.hp[1].run(y); }
        }
        else if self.hp_hz != 0. { (self.hp, self.hp_hz) = (Default::default(), 0.); } // or an old sound would thump when it comes back
        let raw = listen(&mut self.ears[0], x);
        self.heard.rotate_left(1); // the cleaned sound comes 30 ms after the raw one
        self.heard[3] = raw;
        let limit = if s.noise < 1. { -20. * (1. - s.noise).log10() } else { 100. };
        self.denoiser.set_attenuation_limit_smooth(limit, Duration::from_millis(20));
        let snr = self.denoiser.process_frame(x);
        let clean = listen(&mut self.ears[1], x);
        // Knocks and keys fool one of the three, rarely all of them. A quiet mic in a loud room is near 0 dB, so -10 is the line.
        self.voice = if s.noise > 0. && snr <= -10. { 0. } else { clean.min(self.heard.iter().fold(0., |m, v| v.max(m))) };
        self.dereverb.run(x, s.echo); // 10 ms later, so the gate below opens before the word starts

        if self.voice > 0.6 { self.hold = 25 } else { self.hold = self.hold.saturating_sub(1) } // 250 ms
        // What the automatic volume and the overtones lift while you talk, they must not lift in a pause.
        let target = if self.hold > 0 { 1. } else { db(-36. * s.breath - self.level.lift() - 6. * s.rich) };
        let k = smooth(if target > self.gate { 4. } else { 60. });
        for v in x.iter_mut() { self.gate = target + (self.gate - target) * k; *v *= self.gate; }

        for ((f, now), (want, (hz, side))) in self.tone.iter_mut().zip(&mut self.tone_now).zip(s.tone.iter().zip(TONES)) {
            // Half a decibel a frame, faded from the old filter into the new one, so a slider or a preset never clicks.
            let to = *now + (want - *now).clamp(-0.5, 0.5);
            if to != *now {
                let mut old = f.clone();
                (*now, _) = (to, f.tone(hz, to, side));
                for (i, v) in x.iter_mut().enumerate() { let (a, b) = (old.run(*v), f.run(*v)); *v = a + (b - a) * i as f32 / FRAME as f32; }
            } else if to != 0. { for v in x.iter_mut() { *v = f.run(*v); } } else { f.z = [0.; 2]; }
        }
        self.level.run(x, s.even, self.voice > 0.6);
        self.rich.run(x, s.rich);
        self.soften.run(x, s.tone[2] > 0. || s.tone[3] > 0.);
    }
    /// How much the automatic volume raises this voice now, in dB.
    pub fn raised(&self) -> f32 { self.level.shown }
}

/// Final safety on every output: never louder than -1 dBFS, no clicks.
pub struct Limiter { gain: f32, rel: f32 }
impl Limiter {
    pub fn new() -> Self { Self { gain: 1., rel: smooth(120.) } }
    /// Interleaved stereo, both sides turned down together.
    pub fn process(&mut self, x: &mut [f32]) {
        for f in x.chunks_exact_mut(2) {
            for v in f.iter_mut() { if !v.is_finite() { *v = 0. } }
            let need = (CEILING / f[0].abs().max(f[1].abs()).max(1e-9)).min(1.);
            self.gain = need.min(1. + (self.gain - 1.) * self.rel);
            f[0] *= self.gain;
            f[1] *= self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(s: CleanSettings, x: &[f32]) -> Vec<f32> {
        let mut c = Cleaner::new();
        x.chunks_exact(FRAME).flat_map(|f| { let mut f: [f32; FRAME] = f.try_into().unwrap(); c.process(&s, &mut f); f }).collect()
    }
    fn sine(hz: f32, n: usize) -> Vec<f32> { (0..n).map(|i| 0.2 * (i as f32 * hz * std::f32::consts::TAU / RATE).sin()).collect() }
    fn noise(n: usize) -> Vec<f32> { let mut r = 1u32; (0..n).map(|_| { r = r.wrapping_mul(1664525).wrapping_add(1013904223); (r >> 8) as f32 / 8388608. - 1. }).collect() }
    fn level(x: &[f32]) -> f32 { 20. * ((x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt() + 1e-9).log10() }

    #[test]
    fn off_changes_nothing_but_time() {
        let x: Vec<f32> = noise(48000).iter().map(|v| v * 0.1).collect();
        let y = run(CleanSettings::OFF, &x);
        let d = 4 * FRAME;
        let worst = (d..48000).map(|i| (y[i] - x[i - d]).abs()).fold(0., f32::max);
        assert!(worst < 1e-4, "{worst}");
    }
    #[test]
    fn denoised_path_lines_up_with_the_dry_path() {
        // Otherwise half-strength noise removal would sound hollow.
        let x = noise(48000);
        let mut d = Denoiser::new();
        d.set_thresholds(-100., 100., 100.);
        let y: Vec<f32> = x.chunks_exact(FRAME).flat_map(|f| { let mut f: [f32; FRAME] = std::array::from_fn(|k| f[k] * 0.1); d.process_frame(&mut f); f }).collect();
        let (mut best, mut at) = (0., 0);
        for d in 0..2000 { let s: f32 = (2000..8000).map(|i| y[i] * x[i - d]).sum(); if s > best { best = s; at = d; } }
        assert_eq!(at, 3 * FRAME);
    }
    #[test]
    fn rumble_goes_voice_range_stays() {
        let s = CleanSettings { rumble: 1., ..CleanSettings::OFF };
        let (low, mid) = (sine(40., 48000), sine(1000., 48000));
        assert!(level(&run(s, &low)[9600..]) < level(&low) - 12.);
        assert!((level(&run(s, &mid)[9600..]) - level(&mid)).abs() < 1.);
    }
    #[test]
    fn each_tone_control_moves_its_own_part() {
        for (i, hz) in [60., 420., 3200., 15000.].into_iter().enumerate() {
            let x: Vec<f32> = sine(hz, 48000).iter().map(|v| v * 0.1).collect(); // too quiet for the part that softens a sharp S
            for gain in [-9., 9.] {
                let mut s = CleanSettings::OFF;
                s.tone[i] = gain;
                let got = level(&run(s, &x)[24000..]) - level(&x);
                assert!((got - gain).abs() < 1., "{hz} Hz: {got} dB, not {gain}");
                assert!((tone_at(&s.tone, hz) - got).abs() < 0.5, "the drawing shows what you hear");
                let far = sine(if i < 2 { 15000. } else { 60. }, 48000);
                assert!((level(&run(s, &far)[24000..]) - level(&far)).abs() < 0.5);
            }
        }
    }
    #[test]
    fn changing_the_tone_or_the_volume_never_clicks() {
        let x: Vec<f32> = sine(100., 48000).iter().map(|v| v * 3.).collect();
        let mut c = Cleaner::new();
        let on = CleanSettings { tone: [8., -5., 6., 5.], even: 1., rich: 0.8, ..CleanSettings::OFF };
        let y: Vec<f32> = x.chunks_exact(FRAME).enumerate().flat_map(|(i, f)| { let mut f: [f32; FRAME] = f.try_into().unwrap(); c.process(if i / 25 % 2 == 1 { &on } else { &CleanSettings::OFF }, &mut f); f }).collect();
        // How sharply the wave bends; a click is a corner.
        let bend = y[9600..].windows(3).map(|w| (w[0] - 2. * w[1] + w[2]).abs()).fold(0., f32::max);
        assert!(bend < 0.002, "{bend}");
    }
    #[test]
    fn a_pause_after_a_quiet_voice_is_not_lifted() {
        let mut c = Cleaner::new();
        c.level.gain = 20.;
        let s = CleanSettings { even: 1., ..CleanSettings::OFF };
        let x: Vec<f32> = noise(48000).iter().map(|v| v * 0.002).collect();
        let y: Vec<f32> = x.chunks_exact(FRAME).flat_map(|f| { let mut f: [f32; FRAME] = f.try_into().unwrap(); c.process(&s, &mut f); f }).collect();
        assert!(level(&y[24000..]) < level(&x) + 1.);
    }
    #[test]
    fn the_breath_filter_works_as_well_with_a_radio_voice() {
        let x: Vec<f32> = noise(48000).iter().map(|v| v * 0.002).collect();
        let radio = CleanSettings { tone: [8., -5., 6., 5.], even: 1., rich: 0.8, ..CleanSettings::OFF };
        let pause = |breath: f32| level(&run(CleanSettings { breath, ..radio }, &x)[24000..]);
        assert!(pause(0.3) < pause(0.) - 9., "{} {}", pause(0.3), pause(0.));
    }
    #[test]
    fn a_quiet_voice_comes_up_a_loud_one_down_and_a_pause_stays_quiet() {
        let go = |amp: f32, amount: f32| {
            let mut l = Level::new();
            let mut last = 0.;
            for (i, c) in sine(300., 48000 * 6).chunks_exact(FRAME).enumerate() { let mut f: [f32; FRAME] = std::array::from_fn(|k| c[k] * amp * 5.); l.run(&mut f, amount, true); if i > 500 { last = level(&f); } }
            let after = l.gain;
            for _ in 0..500 { l.run(&mut [0.001; FRAME], amount, false); }
            assert!(l.gain <= after, "a pause must not get louder");
            last
        };
        let (quiet, loud) = (go(0.02, 1.), go(0.5, 1.));
        assert!((quiet + 17.).abs() < 1.5 && (loud - quiet).abs() < 1., "{quiet} {loud}");
        assert!((go(0.02, 0.) - level(&sine(300., 48000)) + 20.).abs() < 0.2, "off changes nothing");
    }
    #[test]
    fn auto_volume_holds_back_a_sudden_scream() {
        let mut l = Level::new();
        let x = sine(300., 48000 * 4);
        // Three seconds of normal talk, then ten times as loud from one moment to the next.
        let y: Vec<f32> = x.chunks_exact(FRAME).enumerate().flat_map(|(i, c)| { let mut f: [f32; FRAME] = std::array::from_fn(|k| c[k] * if i < 300 { 0.35 } else { 3.5 }); l.run(&mut f, 1., true); f }).collect();
        let (talk, scream) = (level(&y[120000..144000]), level(&y[144480..153600]));
        println!("scream: 20 dB louder going in, {:.1} dB coming out", scream - talk);
        assert!(scream - talk < 7.);
    }
    #[test]
    fn warmth_adds_overtones_and_a_sharp_s_is_held_back() {
        let on = CleanSettings { rich: 1., ..CleanSettings::OFF };
        let part = |y: &[f32], hz: f32| { let (mut f, mut g) = (Biquad::default(), Biquad::default()); f.high_pass(hz, 0.7); g.high_pass(hz, 0.7); level(&y[9600..].iter().map(|v| g.run(f.run(*v))).collect::<Vec<_>>()) };
        let x = sine(150., 48000);
        assert!(part(&run(on, &x), 400.) > part(&x, 400.) + 6.);
        let mut s = CleanSettings::OFF;
        s.tone[2] = 0.5;
        let (soft, sharp): (Vec<f32>, _) = (sine(8000., 48000).iter().map(|v| v * 0.1).collect(), sine(8000., 48000).iter().map(|v| v * 2.).collect::<Vec<_>>());
        let change = |x: &[f32]| level(&run(s, x)[9600..]) - level(x);
        assert!(change(&soft).abs() < 1. && change(&sharp) < -4., "{} {}", change(&soft), change(&sharp));
    }
    #[test]
    fn steady_noise_drops() {
        // The filter needs a few seconds to learn a steady noise, so only the last second counts.
        let x: Vec<f32> = noise(48000 * 12).iter().map(|v| v * 0.02).collect();
        let y = run(CleanSettings { noise: 1., ..CleanSettings::OFF }, &x);
        assert!(level(&y[48000 * 11..]) < level(&x) - 10.);
    }
    #[test]
    fn breath_noise_without_voice_drops() {
        let x: Vec<f32> = noise(48000 * 2).iter().map(|v| v * 0.02).collect();
        let y = run(CleanSettings { breath: 1., ..CleanSettings::OFF }, &x);
        assert!(level(&y[72000..]) < level(&x) - 25.);
    }
    #[test]
    fn room_tail_drops_but_the_start_stays() {
        // 200 ms burst, then a 0.4 s room decay.
        let x: Vec<f32> = noise(48000).iter().enumerate().map(|(i, v)| {
            let t = i as f32 / RATE;
            v * 0.2 * if t < 0.2 { 0. } else if t < 0.4 { 1. } else { 10f32.powf(-3. * (t - 0.4) / 0.4) }
        }).collect();
        let y = run(CleanSettings { echo: 1., ..CleanSettings::OFF }, &x);
        let d = 4 * FRAME;
        let part = |a: usize, b: usize| level(&y[a + d..b + d]) - level(&x[a..b]);
        assert!(part(9600, 12000).abs() < 3., "start {}", part(9600, 12000));
        assert!(part(24000, 33600) < -8., "tail {}", part(24000, 33600));
    }
    #[test]
    fn bad_samples_stay_finite_and_under_the_ceiling() {
        let mut x = noise(4800);
        x[100] = f32::NAN; x[700] = f32::INFINITY; x[1300] = -1e30;
        let y = run(CleanSettings::NOISY_ROOM, &x);
        assert!(y.iter().all(|v| v.is_finite()));
        let mut l = Limiter::new();
        x.iter_mut().for_each(|v| *v *= 9.);
        l.process(&mut x);
        assert!(x.iter().all(|v| v.abs() <= CEILING + 1e-5));
    }

    /// Not a check: prints what each control does to a real recording. MIC_WAV=file cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn report_on_a_recording() {
        let r = hound::WavReader::open(std::env::var("MIC_WAV").unwrap()).unwrap();
        let x: Vec<f32> = r.into_samples::<i16>().map(|s| s.unwrap() as f32 / 32768.).step_by(2).collect();
        for amp in [0.002, 0.02, 0.1] { for secs in [3, 12] {
            let n: Vec<f32> = noise(48000 * secs).iter().map(|v| v * amp).collect();
            let y = run(CleanSettings { noise: 1., ..CleanSettings::OFF }, &n);
            println!("white noise {amp} {secs}s: {:.1} dB", level(&y[y.len() - 48000..]) - level(&n));
        } }
        let sets = [("off", CleanSettings::OFF), ("noise", CleanSettings { noise: 1., ..CleanSettings::OFF }), ("natural", CleanSettings::NATURAL), ("clean", CleanSettings::CLEAN), ("noisy", CleanSettings::NOISY_ROOM)];
        let mut voice = vec![];
        let mut c = Cleaner::new();
        for f in x.chunks_exact(FRAME) { let mut f: [f32; FRAME] = f.try_into().unwrap(); c.process(&CleanSettings::OFF, &mut f); voice.push(c.voice); }
        println!("voice  : {}", voice.chunks(50).map(|v| format!("{:4.1}", v.iter().sum::<f32>() / v.len() as f32)).collect::<String>());
        for (n, s) in sets {
            let t = std::time::Instant::now();
            let y = run(s, &x);
            println!("{n:7}: {}  cpu {:.2}% of a core", y.chunks(24000).map(|v| format!("{:4.0}", level(v).max(-99.))).collect::<String>(), t.elapsed().as_secs_f32() / (x.len() as f32 / RATE) * 100.);
        }
    }
}
