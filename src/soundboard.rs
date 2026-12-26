//! Sound files from the user's folder, decoded while they play. The decoder is pure Rust, so a broken
//! or hostile file from the web cannot harm the PC.
use crate::queue::cubic;
use rtrb::{Consumer, Producer, RingBuffer};
use std::{error::Error, fs, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}, thread, time::Duration};
use symphonia::core::{codecs::audio::AudioDecoderOptions, errors::Error as Bad, formats::{TrackType, probe::Hint}, io::MediaSourceStream};

const KINDS: [&str; 6] = ["mp3", "wav", "ogg", "flac", "m4a", "aac"];

/// The sounds in a folder, by name.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| KINDS.iter().any(|k| x.eq_ignore_ascii_case(k))) && p.is_file()).collect();
    v.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v
}

pub struct Sound { pub path: PathBuf, pub stop: AtomicBool, pub failed: AtomicBool }
/// Starts decoding; the consumer goes to the mixer. The sound is over when only the caller still holds it.
pub fn play(path: &Path) -> (Arc<Sound>, Consumer<f32>) {
    let (p, c) = RingBuffer::new(48000 * 2);
    let sound = Arc::new(Sound { path: path.into(), stop: false.into(), failed: false.into() });
    let s = sound.clone();
    thread::spawn(move || if !decode(&s, p).is_ok_and(|heard| heard) && !s.stop.load(Relaxed) { s.failed.store(true, Relaxed); });
    (sound, c)
}
/// True when at least one packet held sound.
fn decode(s: &Sound, mut p: Producer<f32>) -> Result<bool, Box<dyn Error>> {
    let mut hint = Hint::new();
    if let Some(x) = s.path.extension().and_then(|x| x.to_str()) { hint.with_extension(x); }
    let file = MediaSourceStream::new(Box::new(fs::File::open(&s.path)?), Default::default());
    let mut format = symphonia::default::get_probe().probe(&hint, file, Default::default(), Default::default())?;
    let track = format.default_track(TrackType::Audio).ok_or("no sound inside")?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(track.codec_params.as_ref().and_then(|c| c.audio()).ok_or("unknown kind")?, &AudioDecoderOptions::default())?;
    let (mut heard, mut buf, mut h, mut pos) = (false, Vec::<f32>::new(), [[0.; 2]; 4], 0.);
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id { continue; }
        let audio = match decoder.decode(&packet) { Ok(a) => a, Err(Bad::DecodeError(_)) => continue, Err(_) => break };
        let (rate, ch) = (audio.spec().rate(), audio.spec().channels().count());
        if rate == 0 || ch == 0 { continue; }
        audio.copy_to_vec_interleaved(&mut buf);
        heard |= !buf.is_empty();
        // shortcut: no filter when lowering 96 kHz files, add one if such sounds hiss
        let step = rate as f32 / 48000.;
        for f in buf.chunks_exact(ch) {
            let voice = if ch > 2 { f[2] * 0.7 } else { 0. }; // films keep speech in the middle channel
            h = [h[1], h[2], h[3], [f[0] + voice, f[1.min(ch - 1)] + voice]];
            while pos < 1. {
                while p.slots() < 2 { if s.stop.load(Relaxed) || p.is_abandoned() { return Ok(heard); } thread::sleep(Duration::from_millis(5)); }
                for c in 0..2 { let v = cubic(h.map(|v| v[c]), pos); let _ = p.push(if v.is_finite() { v.clamp(-2., 2.) } else { 0. }); }
                pos += step;
            }
            pos -= 1.;
        }
    }
    Ok(heard)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn all(path: &Path) -> (Vec<f32>, Arc<Sound>) {
        let (s, mut c) = play(path);
        let mut v = vec![];
        loop { let over = c.is_abandoned(); while let Ok(x) = c.pop() { v.push(x); } if over { break; } thread::sleep(Duration::from_millis(1)); }
        while Arc::strong_count(&s) > 1 { thread::sleep(Duration::from_millis(1)); }
        (v, s)
    }
    #[test]
    fn a_sound_plays_whole_at_the_right_speed_and_junk_fails() {
        let dir = std::env::temp_dir().join(format!("microuting-snd-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut w = hound::WavWriter::create(dir.join("b.WAV"), hound::WavSpec { channels: 1, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int }).unwrap();
        for i in 0..88200 { w.write_sample(((i as f32 * 440. * std::f32::consts::TAU / 44100.).sin() * 16000.) as i16).unwrap(); }
        w.finalize().unwrap();
        fs::write(dir.join("a.mp3"), vec![7u8; 5000]).unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();
        let files = list(&dir);
        assert_eq!(files, [dir.join("a.mp3"), dir.join("b.WAV")]);
        let (x, s) = all(&files[1]); // longer than the queue, so it waits for the reader
        assert!(!s.failed.load(Relaxed) && (x.len() as i32 / 2 - 96000).abs() < 8, "{}", x.len());
        let ups = x.chunks_exact(2).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0. && w[1][0] >= 0.).count();
        assert!((ups as i32 - 880).abs() < 3 && x.chunks_exact(2).all(|f| f[0] == f[1]), "{ups}");
        assert!(all(&files[0]).1.failed.load(Relaxed));
    }
    /// Run by hand: MICROUTING_SOUNDS=folder cargo test -- --ignored every_sound
    #[test]
    #[ignore]
    fn every_sound_in_a_real_folder_decodes() {
        for f in list(Path::new(&std::env::var("MICROUTING_SOUNDS").unwrap())) {
            let (x, s) = all(&f);
            println!("{:6.2} s  failed {}  peak {:.2}  {}", x.len() as f32 / 96000., s.failed.load(Relaxed), x.iter().fold(0f32, |a, v| a.max(v.abs())), f.extension().unwrap().display());
        }
    }
}
