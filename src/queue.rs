//! One source's audio on its way to the mixer. Devices run on slightly different clocks, so the reader
//! plays a hair faster or slower to keep the waiting audio short and steady.
use rtrb::{Consumer, Producer, RingBuffer};

/// Audio kept waiting, in stereo frames: 15 ms covers one late 10 ms packet.
pub const TARGET: usize = 720;

pub fn queue() -> (Producer<f32>, Reader) {
    let (p, c) = RingBuffer::new(48000); // half a second
    (p, Reader { c, h: [[0.; 2]; 4], pos: 0., level: TARGET as f32, trim: 0., filling: true, gaps: 0 })
}
/// Pushes whole stereo frames; drops what does not fit (the reader has stopped).
pub fn push(p: &mut Producer<f32>, x: &[f32]) {
    let n = x.len().min(p.slots()) & !1;
    if let Ok(c) = p.write_chunk_uninit(n) { c.fill_from_iter(x[..n].iter().copied()); }
}

/// Between the second and third of four neighbours, `t` of the way.
pub fn cubic([a, b, c, d]: [f32; 4], t: f32) -> f32 { b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a))) }

pub struct Reader { c: Consumer<f32>, h: [[f32; 2]; 4], pos: f32, level: f32, trim: f32, filling: bool, pub gaps: u32 }
impl Reader {
    /// The capture that fed this queue has ended.
    pub fn closed(&self) -> bool { self.c.is_abandoned() }
    pub fn waiting(&self) -> usize { self.c.slots() / 2 }
    fn skip(&mut self, frames: usize) { if let Ok(c) = self.c.read_chunk(frames * 2) { c.commit_all(); } }
    fn next(&mut self) -> Option<[f32; 2]> {
        if self.c.slots() < 2 { return None; }
        Some([self.c.pop().ok()?, self.c.pop().ok()?])
    }
    /// Fills `out` (interleaved stereo); silence when the source has nothing.
    pub fn pull(&mut self, out: &mut [f32]) {
        out.fill(0.);
        let (frames, have) = (out.len() / 2, self.waiting());
        if self.filling {
            if have < TARGET + frames { return; }
            self.skip(have - TARGET - frames);
            (self.filling, self.level) = (false, TARGET as f32);
        } else if have > TARGET * 4 + frames {
            self.skip(have - TARGET - frames); // fell behind: drop old audio rather than add delay
            self.level = TARGET as f32;
        }
        let secs = frames as f32 / 48000.;
        self.level += (self.waiting() as f32 - frames as f32 / 2. - self.level) * (secs / 0.5).min(1.);
        let err = (self.level - TARGET as f32) / TARGET as f32;
        self.trim = (self.trim + err * secs * 0.0004).clamp(-0.003, 0.003);
        let step = 1. + (self.trim + err * 0.003).clamp(-0.005, 0.005);
        for f in out.chunks_exact_mut(2) {
            self.pos += step;
            while self.pos >= 1. {
                let Some(n) = self.next() else { self.filling = true; self.gaps += 1; self.pos = 0.; self.h = [[0.; 2]; 4]; return; };
                self.h = [self.h[1], self.h[2], self.h[3], n];
                self.pos -= 1.;
            }
            for ch in 0..2 { f[ch] = cubic(self.h.map(|v| v[ch]), self.pos); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Producer in 480-frame packets at `rate`, reader in 128-frame blocks. Returns (gaps, highest level after settling).
    fn sim(rate: f64, secs: usize) -> (u32, usize) {
        let (mut p, mut r) = queue();
        let (packet, mut out) = (vec![0.1; 960], [0.; 256]);
        let (mut made, mut top) = (0f64, 0);
        for i in 0..secs * 48000 / 128 {
            made += 128. * rate;
            while made >= 480. { push(&mut p, &packet); made -= 480.; }
            r.pull(&mut out);
            if i > 48000 * 20 / 128 { top = top.max(r.waiting()); }
        }
        (r.gaps, top)
    }
    #[test]
    fn different_clocks_never_gap_or_pile_up() {
        for rate in [0.999, 1., 1.001] {
            let (gaps, top) = sim(rate, 600);
            assert_eq!(gaps, 0, "rate {rate}");
            assert!(top < TARGET * 2, "rate {rate}: {top}");
        }
    }
    #[test]
    fn silence_then_return_keeps_delay_short() {
        let (mut p, mut r) = queue();
        let mut out = [0.; 256];
        for round in 0..5 {
            for i in 0..2000 { if i % 4 != 3 { push(&mut p, &[0.1; 340]); } r.pull(&mut out); }
            for _ in 0..500 { r.pull(&mut out); }
            assert!(r.waiting() < TARGET * 5, "round {round}");
            assert_eq!(out, [0.; 256]);
        }
    }
    #[test]
    fn a_stalled_reader_drops_old_audio() {
        let (mut p, mut r) = queue();
        for _ in 0..40 { push(&mut p, &[0.1; 960]); }
        r.pull(&mut [0.; 256]);
        assert!(r.waiting() <= TARGET);
    }
}
