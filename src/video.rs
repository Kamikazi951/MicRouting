//! A short MP4 that shows and plays the mic before and after the filters, made with Windows' own encoder.
use crate::{dsp::RATE, lang::t, tr};
use std::path::Path;
use windows::{Win32::{Foundation::{COLORREF, RECT}, Graphics::Gdi::*, Media::MediaFoundation::*, System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}}, core::{GUID, HRESULT, HSTRING, PCWSTR, Result, s, w}};

const W: i32 = 1280;
const H: i32 = 720;
const FPS: usize = 30;
const PIECE: usize = RATE as usize / FPS;
const BARS: usize = 100;
const BACK: u32 = 0x0b0708; // Windows writes colours as blue, green, red
const CARD: u32 = 0x1f1718;
const TEXT: u32 = 0xf2eeee;
const DIM: u32 = 0xb0a6a6;

/// Before on top, after below; each plays in turn while its bars light up. `sign`: a small line with the program's name.
pub fn save(path: &Path, before: &[f32], after: &[f32], sign: bool) -> std::result::Result<(), String> {
    let part = path.with_extension("part.mp4");
    let done = write(&part, before, after, sign).map_err(|e| tr!("Windows could not make the video ({}). On Windows N, install the Media Feature Pack.", e));
    let done = done.and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if done.is_err() { let _ = std::fs::remove_file(&part); }
    done
}

/// Loaded only now: a Windows without media features must still be able to start the program, and nobody else pays the memory.
macro_rules! from_dll { ($dll:literal, $name:literal, fn($($t:ty),*)) => {{
    // SAFETY: the type is the documented one of this function; the library stays loaded.
    unsafe {
        let m = LoadLibraryExW(w!($dll), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(m, s!($name)).ok_or_else(windows::core::Error::from_thread)?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn($($t),*) -> HRESULT>(f)
    }
}} }
type Out<T> = *mut Option<T>;

fn pair(a: u32, b: u32) -> u64 { (a as u64) << 32 | b as u64 }
/// When piece `i` of the sound or the picture starts, in Windows' 100 ns steps.
fn time(i: usize) -> i64 { (i * 10_000_000 / FPS) as i64 }

fn write(path: &Path, before: &[f32], after: &[f32], sign: bool) -> Result<()> {
    let start = from_dll!("mfplat.dll", "MFStartup", fn(u32, u32));
    let stop = from_dll!("mfplat.dll", "MFShutdown", fn());
    // SAFETY: started here and ended below, after everything made in between is gone.
    unsafe {
        start(MF_VERSION, MFSTARTUP_LITE).ok()?;
        let r = encode(path, before, after, sign);
        let _ = stop();
        r
    }
}
/// # Safety
/// Media Foundation is started on this thread.
unsafe fn encode(path: &Path, before: &[f32], after: &[f32], sign: bool) -> Result<()> {
    let new_type = from_dll!("mfplat.dll", "MFCreateMediaType", fn(Out<IMFMediaType>));
    let new_sample = from_dll!("mfplat.dll", "MFCreateSample", fn(Out<IMFSample>));
    let new_buffer = from_dll!("mfplat.dll", "MFCreateMemoryBuffer", fn(u32, Out<IMFMediaBuffer>));
    let new_writer = from_dll!("mfreadwrite.dll", "MFCreateSinkWriterFromURL", fn(PCWSTR, *mut core::ffi::c_void, *mut core::ffi::c_void, Out<IMFSinkWriter>));
    // SAFETY: every pointer lives through its call, and a buffer is filled up to the size it was made with.
    unsafe {
        let media = |major: GUID, sub: GUID, numbers: &[(GUID, u32)], pairs: &[(GUID, u64)]| -> Result<IMFMediaType> {
            let mut t = None;
            new_type(&mut t).ok()?;
            let t = t.unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &major)?;
            t.SetGUID(&MF_MT_SUBTYPE, &sub)?;
            for (k, v) in numbers { t.SetUINT32(k, *v)?; }
            for (k, v) in pairs { t.SetUINT64(k, *v)?; }
            Ok(t)
        };
        let give = |out: &IMFSinkWriter, stream: u32, i: usize, bytes: &[u8]| -> Result<()> {
            let (mut b, mut s, mut to) = (None, None, std::ptr::null_mut());
            new_buffer(bytes.len() as u32, &mut b).ok()?;
            new_sample(&mut s).ok()?;
            let (b, s) = (b.unwrap(), s.unwrap());
            b.Lock(&mut to, None, None)?;
            to.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            b.Unlock()?;
            b.SetCurrentLength(bytes.len() as u32)?;
            s.AddBuffer(&b)?;
            s.SetSampleTime(time(i))?;
            s.SetSampleDuration(time(i + 1) - time(i))?;
            out.WriteSample(stream, &s)
        };
        let mut out = None;
        new_writer(PCWSTR(HSTRING::from(path).as_ptr()), std::ptr::null_mut(), std::ptr::null_mut(), &mut out).ok()?;
        let out = out.unwrap();
        let size = [(MF_MT_FRAME_SIZE, pair(W as u32, H as u32)), (MF_MT_FRAME_RATE, pair(FPS as u32, 1)), (MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))];
        let whole = (MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32);
        let video = out.AddStream(&media(MFMediaType_Video, MFVideoFormat_H264, &[(MF_MT_AVG_BITRATE, 4_000_000), whole, (MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)], &size)?)?;
        out.SetInputMediaType(video, &media(MFMediaType_Video, MFVideoFormat_RGB32, &[whole, (MF_MT_DEFAULT_STRIDE, W as u32 * 4), (MF_MT_ALL_SAMPLES_INDEPENDENT, 1)], &size)?, None)?;
        let sound = [(MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32), (MF_MT_AUDIO_NUM_CHANNELS, 2)];
        let audio = out.AddStream(&media(MFMediaType_Audio, MFAudioFormat_AAC, &[&sound[..], &[(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 20000)]].concat(), &[])?)?;
        out.SetInputMediaType(audio, &media(MFMediaType_Audio, MFAudioFormat_PCM, &[&sound[..], &[(MF_MT_AUDIO_BLOCK_ALIGNMENT, 4), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 4), (MF_MT_ALL_SAMPLES_INDEPENDENT, 1)]].concat(), &[])?, None)?;
        out.BeginWriting()?;
        let (mut picture, sides) = (Picture::new()?, [bars(before), bars(after)]);
        let half = before.len() / PIECE;
        for (i, piece) in before.chunks_exact(PIECE).chain(after.chunks_exact(PIECE)).enumerate() {
            let at = [(i as f32 / half as f32).min(1.), (i as f32 / half as f32 - 1.).max(0.)];
            give(&out, video, i, picture.draw(&sides, at, i >= half, sign))?;
            give(&out, audio, i, &piece.iter().flat_map(|v| [(v.clamp(-1., 1.) * 32767.) as i16; 2]).flat_map(i16::to_le_bytes).collect::<Vec<_>>())?;
        }
        out.Finalize()
    }
}
/// How loud each part is, 0 to 1, from -60 dB up: the ear hears noise that a plain drawing would hide.
fn bars(x: &[f32]) -> Vec<f32> {
    x.chunks((x.len() / BARS).max(1)).take(BARS).map(|c| { let p = c.iter().fold(0f32, |m, v| m.max(v.abs())); ((20. * p.max(1e-6).log10() + 60.) / 60.).clamp(0., 1.) }).collect()
}

/// A picture in memory that Windows can draw on.
struct Picture { dc: HDC, bitmap: HBITMAP, pixels: *mut u8 }
impl Picture {
    fn new() -> Result<Self> {
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: W, biHeight: -H, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut p = std::ptr::null_mut();
        // SAFETY: the header describes H rows of W 32-bit pixels, which Windows allocates and `drop` gives back.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut p, None, 0) { Ok(b) => b, Err(e) => { let _ = DeleteDC(dc); return Err(e); } };
            SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Ok(Self { dc, bitmap, pixels: p.cast() })
        }
    }
    fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        // SAFETY: a live drawing; the brush is given back at once.
        unsafe { let b = CreateSolidBrush(COLORREF(c)); FillRect(self.dc, &RECT { left: x, top: y, right: x + w, bottom: y + h }, b); let _ = DeleteObject(b.into()); }
    }
    fn text(&self, s: &str, x: i32, y: i32, size: i32, bold: bool, c: u32) {
        // SAFETY: as above; the old font is put back before ours is deleted.
        unsafe {
            let f = CreateFontW(-size, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
            let old = SelectObject(self.dc, f.into());
            SetTextColor(self.dc, COLORREF(c));
            let _ = TextOutW(self.dc, x, y, &s.encode_utf16().collect::<Vec<_>>());
            SelectObject(self.dc, old);
            let _ = DeleteObject(f.into());
        }
    }
    fn draw(&mut self, sides: &[Vec<f32>; 2], at: [f32; 2], second: bool, sign: bool) -> &[u8] {
        self.fill(0, 0, W, H, BACK);
        for (i, (name, about, light, dark)) in [("BEFORE", t("the mic as it is"), 0x6468ff, 0x2f3170), ("AFTER", t("what friends hear"), 0xff96a3, 0x6e444a)].into_iter().enumerate() {
            let (top, on) = (40 + i as i32 * 320, (i == 1) == second);
            self.fill(40, top, W - 80, 300, CARD);
            if on { self.fill(40, top, 6, 300, light); }
            self.text(name, 76, top + 18, 40, true, if on { light } else { DIM });
            self.text(about, 264, top + 34, 22, false, if on { TEXT } else { DIM });
            for (k, v) in sides[i].iter().enumerate() {
                let h = ((v * 190.) as i32).max(4);
                self.fill(76 + k as i32 * 1128 / BARS as i32, top + 185 - h / 2, 7, h, if (k as f32 + 0.5) / BARS as f32 <= at[i] { light } else { dark });
            }
        }
        if sign { self.text(t("Made with MicRouting, free for Windows"), 42, 676, 22, false, DIM); }
        // SAFETY: Windows finishes drawing first; the pixels live as long as `self`.
        unsafe { let _ = GdiFlush(); std::slice::from_raw_parts(self.pixels, (W * H * 4) as usize) }
    }
}
impl Drop for Picture { fn drop(&mut self) { unsafe { let _ = DeleteDC(self.dc); let _ = DeleteObject(self.bitmap.into()); } } }

#[cfg(test)]
mod tests {
    use super::*;
    /// Set VIDEO to a path to keep the file and look at it.
    #[test]
    fn makes_a_video_that_windows_can_play() {
        let path = std::env::var("VIDEO").map(Into::into).unwrap_or(std::env::temp_dir().join(format!("microuting-{}.mp4", std::process::id())));
        let voice = |i: usize| 0.3 * (i as f32 * 0.03).sin() * ((i as f32 / 9000.).sin().max(0.));
        let hiss = |i: usize| ((i as u32).wrapping_mul(2654435761) >> 16) as f32 / 65536. * 0.06 - 0.03;
        let (a, b): (Vec<f32>, Vec<f32>) = (0..240000).map(|i| (voice(i) + hiss(i), voice(i))).unzip();
        if let Err(e) = save(&path, &a, &b, true) { assert!(std::env::var("CI").is_ok(), "{e}"); return; } // a server Windows has no encoder
        let f = std::fs::read(&path).unwrap();
        assert!(f.len() > 50_000 && f.len() < 9_000_000 && &f[4..8] == b"ftyp" && f.windows(4).any(|w| w == b"moov"), "{} bytes", f.len());
        if std::env::var("VIDEO").is_err() { std::fs::remove_file(&path).unwrap(); }
    }
    #[test]
    fn a_place_that_does_not_exist_leaves_nothing_behind() {
        assert!(save(Path::new(r"C:\no such folder\x.mp4"), &[0.; PIECE], &[0.; PIECE], false).is_err());
    }
}
