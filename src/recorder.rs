//! Writes the recorder's audio to a WAV file that stays readable even if the app dies.
use crate::graph::Quality;
use rtrb::{Consumer, Producer, RingBuffer};
use std::{collections::VecDeque, fs, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread, time::{Duration, Instant}};

fn spec(q: Quality) -> hound::WavSpec { hound::WavSpec { channels: if q == Quality::Small { 1 } else { 2 }, sample_rate: 48000, bits_per_sample: if q == Quality::High { 24 } else { 16 }, sample_format: hound::SampleFormat::Int } }
const PART: u32 = 4 * 3600 * 48000; // a WAV cannot pass 4 GB; four hours is well below

pub struct Recording {
    pub started: Instant,
    pub error: Arc<Mutex<Option<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<PathBuf>>,
}
impl Recording {
    /// The producer goes to the mixer.
    pub fn start(folder: &Path, stamp: &str, quality: Quality) -> Result<(Self, Producer<f32>), String> {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let first = free_name(folder, stamp);
        let w = hound::WavWriter::create(&first, spec(quality)).map_err(|e| e.to_string())?;
        let (p, c) = RingBuffer::new(48000 * 2 * 5);
        let (stop, error): (Arc<AtomicBool>, Arc<Mutex<Option<String>>>) = Default::default();
        let (s, e, dir, stamp) = (stop.clone(), error.clone(), folder.to_path_buf(), stamp.to_string());
        let thread = thread::spawn(move || {
            if let Err(why) = write(w, c, &s, quality, || free_name(&dir, &stamp)) { *e.lock().unwrap() = Some(why.to_string()); }
            first
        });
        Ok((Self { started: Instant::now(), error, stop, thread: Some(thread) }, p))
    }
    pub fn finish(mut self) -> Option<PathBuf> { self.stop.store(true, Relaxed); self.thread.take()?.join().ok() }
}
impl Drop for Recording {
    fn drop(&mut self) { self.stop.store(true, Relaxed); if let Some(t) = self.thread.take() { let _ = t.join(); } }
}
fn free_name(dir: &Path, stamp: &str) -> PathBuf {
    (1..).map(|i| dir.join(if i == 1 { format!("{stamp}.wav") } else { format!("{stamp} ({i}).wav") })).find(|p| !p.exists()).unwrap()
}
/// Half a file is of no use, so nothing stays behind when it does not work.
pub fn save_clip(folder: &Path, stamp: &str, x: &VecDeque<i16>) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let to = free_name(folder, &format!("{stamp} clip"));
    let go = || { let mut w = hound::WavWriter::create(&to, spec(Quality::Standard))?; for v in x { w.write_sample(*v)?; } w.finalize() };
    go().map_err(|e| { let _ = fs::remove_file(&to); e.to_string() })?;
    Ok(to)
}
fn write(mut w: hound::WavWriter<std::io::BufWriter<fs::File>>, mut c: Consumer<f32>, stop: &AtomicBool, quality: Quality, next: impl Fn() -> PathBuf) -> hound::Result<()> {
    let mut saved = Instant::now();
    loop {
        let last = stop.load(Relaxed);
        while c.slots() >= 2 {
            let (Ok(l), Ok(r)) = (c.pop(), c.pop()) else { break };
            match quality {
                Quality::Small => w.write_sample((((l + r) / 2.).clamp(-1., 1.) * 32767.) as i16)?,
                Quality::Standard => for v in [l, r] { w.write_sample((v.clamp(-1., 1.) * 32767.) as i16)? },
                Quality::High => for v in [l, r] { w.write_sample((v.clamp(-1., 1.) * 8_388_607.) as i32)? },
            }
        }
        if last { return w.finalize(); }
        if saved.elapsed() > Duration::from_secs(1) { w.flush()?; saved = Instant::now(); }
        if w.duration() > PART { w.finalize()?; w = hound::WavWriter::create(next(), spec(quality))?; }
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_recording_opens_before_it_is_finished() {
        let dir = std::env::temp_dir().join(format!("microuting-rec-{}", std::process::id()));
        let (r, mut p) = Recording::start(&dir, "take", Quality::Standard).unwrap();
        for _ in 0..48000 { p.push(0.5).unwrap(); }
        thread::sleep(Duration::from_millis(1300));
        let open = hound::WavReader::open(dir.join("take.wav")).unwrap(); // still being written
        assert_eq!(open.duration(), 24000);
        let f = r.finish().unwrap();
        assert_eq!(hound::WavReader::open(f).unwrap().duration(), 24000);
        let (r, _p) = Recording::start(&dir, "take", Quality::Standard).unwrap();
        assert!(r.finish().unwrap().ends_with("take (2).wav"));
        for (q, bytes) in [(Quality::Small, 96_000), (Quality::Standard, 192_000), (Quality::High, 288_000)] {
            let (r, mut p) = Recording::start(&dir, "q", q).unwrap();
            for _ in 0..48000 { p.push(0.5).unwrap(); p.push(0.5).unwrap(); }
            let f = r.finish().unwrap();
            let mut w = hound::WavReader::open(&f).unwrap();
            let top = (1i64 << (w.spec().bits_per_sample - 1)) as f32;
            assert_eq!((w.duration(), w.samples::<i32>().all(|v| (v.unwrap() as f32 / top - 0.5).abs() < 1e-3)), (48000, true));
            assert!(fs::metadata(&f).unwrap().len().abs_diff(bytes) < 200);
        }
        let clip = save_clip(&dir, "take", &(0..960).collect()).unwrap();
        let mut w = hound::WavReader::open(&clip).unwrap();
        assert!(clip.ends_with("take clip.wav") && w.duration() == 480 && w.samples::<i16>().map(Result::unwrap).eq(0..960));
    }
}
