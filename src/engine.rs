//! The audio side: one capture thread per stream, one mixer clocked by the virtual cable.
use crate::{apps, default_mic, dsp::{CleanSettings, Cleaner, FRAME, Limiter}, fx::{Effect, Fx}, lang::t, graph::{Graph, Kind, OUTPUTS, Output, Quality, Source, is_browser, is_voice_app, listens, same_app, same_file}, queue::{Reader, push, queue}, recorder::{self, Recording}, soundboard::{self, Sound}};
use rtrb::{Consumer, Producer};
use std::{collections::VecDeque, error::Error, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed}, mpsc}, thread, time::{Duration, Instant}};
use wasapi::*;

pub const CABLE: &str = "VB-Audio Virtual Cable";
const PREVIEW: usize = 48000 * 5;
/// Thirty seconds of stereo.
const LAST: usize = 48000 * 2 * 30;
/// Streams open one at a time. Opening many at once came right before the Windows audio engine hung on a test PC.
static OPENING: Mutex<()> = Mutex::new(());
/// The program is ending. Leaving in the middle of opening a slow headset is the likely cause of a second hang.
static ENDING: AtomicBool = AtomicBool::new(false);
static STREAMS: AtomicU32 = AtomicU32::new(0);
struct Stream;
impl Drop for Stream { fn drop(&mut self) { STREAMS.fetch_sub(1, Relaxed); } }
/// Waits for its turn to open a stream. Keep the second value until the stream is closed.
fn opening() -> Res<(std::sync::MutexGuard<'static, ()>, Stream)> {
    let turn = OPENING.lock().unwrap();
    STREAMS.fetch_add(1, Relaxed);
    let s = Stream;
    if ENDING.load(Relaxed) { return Err("ending".into()); }
    Ok((turn, s))
}
/// Closes every stream before the program ends. A headset can need 16 seconds to open, and that cannot be cut short.
pub fn close() {
    ENDING.store(true, Relaxed);
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(25) && (OPENING.try_lock().is_err() || STREAMS.load(Relaxed) > 0) { thread::sleep(Duration::from_millis(20)); }
}
/// Waits longer after each failure in a row, so a sick audio service is not hammered.
fn wait_before_retry(fails: u32) -> Duration { Duration::from_millis(500 << fails.min(5)) }
type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Default)]
pub struct F32(AtomicU32);
impl F32 {
    pub fn get(&self) -> f32 { f32::from_bits(self.0.load(Relaxed)) }
    pub fn set(&self, v: f32) { self.0.store(v.to_bits(), Relaxed) }
}
/// Live state of one source, shared by its threads, the mixer and the window.
#[derive(Default)]
pub struct Slot { id: u32, gains: [F32; 3], pub peak: F32, pub live: AtomicBool,
    /// The program is open but its capture has not started yet.
    pub opening: AtomicBool,
    /// Windows refused the capture, or gives no sound at all.
    pub failed: AtomicBool,
    /// The mic really in use.
    pub device: Mutex<String>,
    /// Our virtual mic is the Windows default and there are several real mics, so this one was only the first in the list.
    pub guessed: AtomicBool,
    /// Name of a program this one opened, whose sound cannot be separated from it.
    pub paused: Mutex<Option<String>>,
    /// The program is in a talk itself, so its sound is somebody's answer and not for friends.
    pub call: AtomicBool,
    duck: AtomicBool,
    mic: bool,
    stop: AtomicBool }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preview { Empty, Recording, Ready, Playing }
#[derive(Default)]
pub struct Shared {
    pub cable: AtomicBool,
    /// What Discord and other programs call the virtual mic; the user may have renamed it in Windows.
    pub cable_name: Mutex<String>,
    /// The virtual mic is what Windows gives to programs, and to calls.
    pub is_default: AtomicBool, pub is_default_for_calls: AtomicBool,
    /// Windows did not accept the last change of default mic.
    pub default_failed: AtomicBool, pub output_failed: AtomicBool,
    /// The Windows default output is the cable: friends hear everything this PC plays.
    pub pc_into_cable: AtomicBool,
    pub headphones_ok: AtomicBool,
    pub out_peak: [F32; 3],
    pub raw_peak: F32, pub clean_peak: F32, pub voice: F32, pub raised: F32,
    /// Counts the 10 ms pieces with speech in them, also while muted.
    pub spoken: AtomicU32,
    /// The notes that play now and how far they are; none when no thread is busy with them.
    beep: Mutex<Option<([f32; 2], usize)>>,
    voice_set: Mutex<(CleanSettings, Effect)>,
    /// Friends hear the mic now, so music makes room for it.
    mic_out: AtomicBool,
    /// A program the user talks to alone listens now, so friends get no mic.
    hush: Arc<AtomicBool>,
    /// What went to the recorder last; none when the user does not want it kept.
    last: Mutex<Option<VecDeque<i16>>>,
    preview: AtomicU8, preview_audio: Mutex<Vec<f32>>, pub preview_before: AtomicBool, preview_at: AtomicU32, preview_run: AtomicU32, pub preview_failed: AtomicBool,
    hp_on: AtomicBool, hp_device: Mutex<String>,
    /// What Windows calls the default mic and output now; a stream on "default" reopens when it changes.
    defaults: [Mutex<String>; 2],
}
enum Msg { Stream(Arc<Slot>, Feed), Headphones(Producer<f32>), Record(Option<Producer<f32>>) }

pub struct Engine { pub shared: Arc<Shared>, pub apps: apps::Shared, slots: Vec<(Kind, Arc<Slot>)>, tx: mpsc::Sender<Msg>, recording: Option<Recording>, sounds: Vec<Arc<Sound>>,
    /// The user hears their own cleaned mic, whatever the wires say. Never saved.
    pub listen: bool,
    /// The user is trying out their voice, so it goes to nobody else.
    pub testing: bool, keeping: bool }
impl Engine {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        thread::Builder::new().name("mixer".into()).spawn(move || mixer(&s, rx)).expect("mixer thread");
        let (s, t) = (shared.clone(), tx.clone());
        thread::spawn(move || headphones(&s, &t));
        let s = shared.clone();
        thread::spawn(move || {
            let _ = initialize_mta().ok();
            loop {
                for (dir, id) in [Direction::Capture, Direction::Render].into_iter().zip(&s.defaults) { if let Ok(new) = windows_default(dir).and_then(|d| Ok(d.map_or(Ok(String::new()), |d| d.get_id())?)) { *id.lock().unwrap() = new; } }
                read_defaults(&s);
                *s.cable_name.lock().unwrap() = cable(Direction::Capture).and_then(|d| Ok(d.get_friendlyname()?)).unwrap_or_default();
                thread::sleep(Duration::from_secs(1));
            }
        });
        let apps = apps::watch(shared.hush.clone());
        Self { shared, apps, slots: vec![], tx, recording: None, sounds: vec![], listen: false, testing: false, keeping: false }
    }
    /// Makes the engine match the graph. Cheap; call after every change.
    pub fn sync(&mut self, g: &Graph) {
        *self.apps.cards.lock().unwrap() = g.sources.iter().filter_map(|s| match &s.kind { Kind::App { exe } => Some(exe.clone()), _ => None }).chain(g.inputs.iter().map(|i| i.exe.clone())).collect();
        *self.apps.private.lock().unwrap() = g.inputs.iter().filter(|i| !i.gone && !i.cable).map(|i| i.exe.clone()).collect();
        // A program that is off the map and not recorded costs nothing.
        let needed = |s: &Source| g.shown(s) || g.wires.iter().any(|w| w.from == s.id && w.on);
        self.slots.retain(|(kind, slot)| {
            let keep = g.source(slot.id).is_some_and(|s| s.kind == *kind && needed(s));
            if !keep { slot.stop.store(true, Relaxed); }
            keep
        });
        for s in g.sources.iter().filter(|s| needed(s)) {
            if !self.slots.iter().any(|(_, x)| x.id == s.id) {
                let slot = Arc::new(Slot { id: s.id, mic: matches!(s.kind, Kind::Mic { .. }), ..Default::default() });
                let (k, a, sh, tx, apps) = (s.kind.clone(), slot.clone(), self.shared.clone(), self.tx.clone(), self.apps.clone());
                thread::spawn(move || { real_time(); match k { Kind::Mic { device } => mic(&device, &a, &sh, &tx), Kind::App { exe } => app(&exe, &a, &tx, &apps), Kind::Sounds { .. } => a.live.store(true, Relaxed) } });
                self.slots.push((s.kind.clone(), slot));
            }
        }
        for (kind, slot) in &self.slots {
            for (i, o) in OUTPUTS.iter().enumerate() { slot.gains[i].set(g.gain(slot.id, *o)); }
            slot.duck.store(g.source(slot.id).is_some_and(|s| s.duck), Relaxed);
            if self.listen && matches!(kind, Kind::Mic { .. }) { slot.gains[1].set(1.); }
            if self.testing && matches!(kind, Kind::Mic { .. }) { slot.gains[0].set(0.); }
        }
        *self.shared.voice_set.lock().unwrap() = (g.clean, g.effect);
        self.shared.mic_out.store(!self.testing && g.mic().is_some_and(|m| g.gain(m.id, Output::Discord) > 0.), Relaxed);
        if self.keeping != g.keep_last { self.keeping = g.keep_last; self.swap_last(g.keep_last.then(|| VecDeque::with_capacity(LAST))); }
        *self.shared.hp_device.lock().unwrap() = g.headphones.clone();
        self.shared.hp_on.store(self.listen || g.sources.iter().any(|s| g.gain(s.id, Output::Headphones) > 0.), Relaxed);
    }
    pub fn slot(&self, id: u32) -> Option<&Slot> { self.slots.iter().find(|(_, s)| s.id == id).map(|(_, s)| &**s) }

    /// A second click on a sound that plays stops it.
    pub fn toggle_sound(&mut self, path: &Path) {
        if self.sound_playing(path) { return self.sounds.iter().filter(|s| s.path == path).for_each(|s| s.stop.store(true, Relaxed)); }
        let Some((_, slot)) = self.slots.iter().find(|(k, _)| matches!(k, Kind::Sounds { .. })) else { return };
        let (s, c) = soundboard::play(path);
        let _ = self.tx.send(Msg::Stream(slot.clone(), Feed::Sound(c, s.clone(), 9600)));
        self.sounds.push(s);
    }
    pub fn stop_sounds(&self) { for s in &self.sounds { s.stop.store(true, Relaxed); } }
    pub fn any_sound(&self) -> bool { self.sounds.iter().any(|s| !s.stop.load(Relaxed) && Arc::strong_count(s) > 1) }
    pub fn sound_playing(&self, path: &Path) -> bool { self.sounds.iter().any(|s| s.path == path && !s.stop.load(Relaxed) && Arc::strong_count(s) > 1) }
    /// Forgets the sounds that are over; gives one that could not be played.
    pub fn broken_sound(&mut self) -> Option<PathBuf> {
        let bad = self.sounds.iter().find(|s| s.failed.swap(false, Relaxed)).map(|s| s.path.clone());
        self.sounds.retain(|s| Arc::strong_count(s) > 1);
        bad
    }

    pub fn record(&mut self, folder: &Path, stamp: &str, quality: Quality) -> Result<(), String> {
        let (r, p) = Recording::start(folder, stamp, quality)?;
        let _ = self.tx.send(Msg::Record(Some(p)));
        self.recording = Some(r);
        Ok(())
    }
    pub fn recording(&self) -> Option<&Recording> { self.recording.as_ref() }
    pub fn stop_recording(&mut self) -> Option<PathBuf> { let _ = self.tx.send(Msg::Record(None)); self.recording.take()?.finish() }

    /// The mixer waits for nobody, so everything slow happens outside the lock.
    fn swap_last(&self, new: Option<VecDeque<i16>>) -> Option<VecDeque<i16>> { std::mem::replace(&mut *self.shared.last.lock().unwrap(), new) }
    /// Writes what was kept to a file and starts again from nothing. Gives how many seconds there were.
    pub fn save_last(&self, folder: &Path, stamp: &str) -> Result<usize, String> {
        let x = self.swap_last(Some(VecDeque::with_capacity(LAST))).unwrap_or_default();
        if x.iter().all(|v| *v == 0) { return Err(t("No sound reached the recorder.").into()); }
        let r = recorder::save_clip(folder, stamp, &x).map(|_| (x.len() + 48000) / 96000);
        if r.is_err() { self.swap_last(Some(x)); } // try again after making room on the disk
        r
    }

    /// Makes the virtual mic the Windows default, or gives that back to a real mic (`mic` empty: the first one).
    pub fn set_default_mic(&self, on: bool, mic: String) -> thread::JoinHandle<()> {
        let s = self.shared.clone();
        thread::spawn(move || {
            let _ = initialize_mta().ok();
            let r = (|| -> Res<()> { default_mic::set(&if on { cable(Direction::Capture)? } else { find_device(Direction::Capture, &mic).or_else(|_| find_device(Direction::Capture, ""))? }.get_id()?)?; Ok(()) })();
            read_defaults(&s);
            s.default_failed.store(r.is_err() || s.is_default.load(Relaxed) != on || s.is_default_for_calls.load(Relaxed) != on, Relaxed);
        })
    }

    /// Which mic a running program gets when it asks for the default one: a real one by name, ours (`CABLE`), or the usual one again.
    pub fn own_mic(&self, pids: Vec<u32>, mic: Option<String>) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let _ = initialize_mta().ok();
            let id = match &mic { Some(m) => match if m == CABLE { cable(Direction::Capture) } else { find_device(Direction::Capture, m).or_else(|_| find_device(Direction::Capture, "")) }.and_then(|d| Ok(d.get_id()?)) { Ok(id) => Some(id), Err(_) => return }, None => None };
            for p in pids.into_iter().filter(|p| !crate::apps::shared_web_view(*p)) { let _ = default_mic::set_for(p, id.as_deref()); } // the card says when a program still uses another mic
        })
    }
    pub fn set_default_output(&self, name: String) {
        let s = self.shared.clone();
        thread::spawn(move || {
            let _ = initialize_mta().ok();
            let r = (|| -> Res<()> { default_mic::set(&find_device(Direction::Render, &name)?.get_id()?)?; Ok(()) })();
            read_defaults(&s);
            s.output_failed.store(r.is_err() || s.pc_into_cable.load(Relaxed), Relaxed);
        });
    }

    /// Two short notes in the user's own headphones; nothing is wired to them.
    pub fn beep(&self, notes: [f32; 2]) {
        let s = self.shared.clone();
        if s.beep.lock().unwrap().replace((notes, 0)).is_some() { return; } // the thread that plays now goes on with the new notes, so the last one heard is true
        thread::spawn(move || {
            real_time();
            let name = s.hp_device.lock().unwrap().clone();
            let over = || { let mut b = s.beep.lock().unwrap(); if b.is_some_and(|b| b.1 > 16800) { *b = None; } b.is_none() };
            let r = find_device(Direction::Render, &name).and_then(|d| play(&d, over, |n, out| if let Some((notes, at)) = s.beep.lock().unwrap().as_mut() { for _ in 0..n { out.extend([tone(*notes, *at); 2]); *at += 1; } }));
            if r.is_err() { *s.beep.lock().unwrap() = None; }
        });
    }

    pub fn preview(&self) -> Preview { [Preview::Empty, Preview::Recording, Preview::Ready, Preview::Playing][self.shared.preview.load(Relaxed) as usize & 3] }
    /// 0..1 through the five seconds.
    pub fn preview_progress(&self) -> f32 { self.shared.preview_at.load(Relaxed) as f32 / PREVIEW as f32 }
    pub fn preview_record(&self) {
        let mut a = self.shared.preview_audio.lock().unwrap();
        a.clear();
        a.reserve(PREVIEW + FRAME);
        self.shared.preview_at.store(0, Relaxed);
        self.shared.preview.store(1, Relaxed);
    }
    pub fn preview_play(&self) {
        if self.shared.preview.compare_exchange(2, 3, Relaxed, Relaxed).is_err() { return; }
        let s = self.shared.clone();
        s.preview_failed.store(false, Relaxed);
        let run = s.preview_run.fetch_add(1, Relaxed) + 1;
        thread::spawn(move || {
            let r = play_preview(&s, run);
            if s.preview_run.load(Relaxed) != run { return; } // a newer playback took over
            if r.is_err() { s.preview_failed.store(true, Relaxed); }
            let _ = s.preview.compare_exchange(3, 2, Relaxed, Relaxed);
        });
    }
    /// The five seconds twice: as the mic gave them, and as friends would hear them now.
    pub fn preview_sides(&self) -> impl FnOnce() -> (Vec<f32>, Vec<f32>) + Send + use<> {
        let (raw, (clean, effect)) = (self.shared.preview_audio.lock().unwrap().clone(), *self.shared.voice_set.lock().unwrap());
        move || {
            let limited = |x: Vec<f32>| { let mut l = Limiter::new(); x.into_iter().map(|v| { let mut s = [v; 2]; l.process(&mut s); s[0] }).collect::<Vec<_>>() };
            let (mut c, mut fx, mut out) = (Cleaner::new(), Fx::new(), vec![]);
            // Twice: in a call the filters have known the room for a while. Then a little more, because they answer 40 ms late.
            for f in raw.iter().chain(&raw).chain(&raw[..raw.len().min(4 * FRAME)]).copied().collect::<Vec<_>>().chunks_exact(FRAME) {
                let mut f: [f32; FRAME] = f.try_into().unwrap();
                c.process(&clean, &mut f);
                fx.process(effect, &mut f);
                out.extend(f);
            }
            let after = out.split_off(out.len() - raw.len());
            (limited(raw), limited(after))
        }
    }
    pub fn preview_stop(&self) { for (from, to) in [(3, 2), (1, 0)] { let _ = self.shared.preview.compare_exchange(from, to, Relaxed, Relaxed); } }
}

/// Asks Windows to treat this thread as audio work, so a busy game does not make it crackle.
fn real_time() {
    let _ = initialize_mta().ok();
    let mut i = 0;
    // SAFETY: plain call with a static string and a local out value; the handle lives as long as the thread.
    let _ = unsafe { windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW(windows::core::w!("Pro Audio"), &mut i) };
}
fn format() -> WaveFormat { WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None) }
fn is_cable(d: &Device) -> bool { d.get_interface_friendlyname().is_ok_and(|n| n.contains(CABLE)) }
/// Windows says it is a microphone or a headset. "Stereo Mix" and other cables carry the whole PC's sound,
/// so they are only used when the user picks them.
fn is_mic(d: &Device) -> bool {
    use windows::Win32::{Media::Audio::{Headset, Microphone, PKEY_AudioEndpoint_FormFactor}, System::Com::STGM_READ};
    // SAFETY: a property read on a live device.
    let form = unsafe { d.as_immdevice().OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&PKEY_AudioEndpoint_FormFactor)) }.ok().and_then(|v| u32::try_from(&v).ok());
    !is_cable(d) && form.is_some_and(|f| [Microphone.0, Headset.0].contains(&(f as i32)))
}
/// Real devices only: the cable is never offered as a mic or as headphones.
pub fn device_names(dir: Direction) -> Vec<String> {
    let list = || -> Res<Vec<String>> { let mut v = vec![]; for d in &DeviceEnumerator::new()?.get_device_collection(dir)? { let d = d?; if !is_cable(&d) { v.push(d.get_friendlyname()?); } } Ok(v) };
    list().unwrap_or_default()
}
fn read_defaults(s: &Shared) {
    for (dir, role, flag) in [(Direction::Capture, Role::Console, &s.is_default), (Direction::Capture, Role::Communications, &s.is_default_for_calls), (Direction::Render, Role::Console, &s.pc_into_cable)] {
        flag.store(DeviceEnumerator::new().and_then(|e| e.get_default_device_for_role(dir, role)).is_ok_and(|d| is_cable(&d)), Relaxed);
    }
}
/// None when the default is our own virtual cable.
fn windows_default(dir: Direction) -> Res<Option<Device>> {
    let d = DeviceEnumerator::new()?.get_default_device(dir)?;
    Ok(Some(d).filter(|d| !is_cable(d)))
}
/// Empty name: the Windows default. When that is our own virtual mic, so that every program gets the cleaned
/// voice, the first real mic is used. Outputs are never guessed: speakers could echo.
fn find_device(dir: Direction, name: &str) -> Res<Device> {
    if name.is_empty() {
        if let Ok(Some(d)) = windows_default(dir) { return Ok(d); }
        if !matches!(dir, Direction::Capture) { return Err("no real output is the Windows default".into()); }
        for d in &DeviceEnumerator::new()?.get_device_collection(dir)? { let d = d?; if is_mic(&d) { return Ok(d); } }
        return Err("no real mic connected".into());
    }
    for d in &DeviceEnumerator::new()?.get_device_collection(dir)? { let d = d?; if d.get_friendlyname()? == name && !is_cable(&d) { return Ok(d); } }
    Err("device not connected".into())
}
fn several_mics() -> Res<bool> { Ok((&DeviceEnumerator::new()?.get_device_collection(Direction::Capture)?).into_iter().filter(|d| d.as_ref().is_ok_and(is_mic)).count() > 1) }
/// True once a stream opened on the Windows default is no longer on it.
fn moved(name: &str, opened: &str, now: &Mutex<String>) -> bool { name.is_empty() && now.try_lock().is_ok_and(|d| !d.is_empty() && *d != opened) }
/// Windows remembers a lowered Volume Mixer level; friends would hear everything too quiet, with normal meters here.
fn full_volume(device_id: &str) -> windows::core::Result<()> {
    use windows::{Win32::{Media::Audio::{IAudioSessionManager, IMMDeviceEnumerator, MMDeviceEnumerator}, System::Com::{CLSCTX_ALL, CoCreateInstance}}, core::HSTRING};
    // SAFETY: COM is started on this thread; every pointer passed is valid for its call.
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let m: IAudioSessionManager = e.GetDevice(&HSTRING::from(device_id))?.Activate(CLSCTX_ALL, None)?;
        let v = m.GetSimpleAudioVolume(None, 0)?;
        if v.GetMasterVolume()? < 1. { v.SetMasterVolume(1., std::ptr::null())?; }
        if v.GetMute()?.as_bool() { v.SetMute(false, std::ptr::null())?; }
        Ok(())
    }
}
fn cable(dir: Direction) -> Res<Device> {
    for d in &DeviceEnumerator::new()?.get_device_collection(dir)? { let d = d?; if is_cable(&d) && !d.get_friendlyname()?.contains("16") { return Ok(d); } }
    Err("VB-CABLE not found".into())
}
fn open(c: &mut AudioClient, dir: Direction) -> Res<()> { Ok(c.initialize_client(&format(), dir, StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 }, None)?) }

/// Reads stereo audio until `stop`, an error, or (for a device) one second without any.
/// The first sound may take longer: some headsets need several seconds to wake up, and reopening only restarts the wait.
fn capture(c: AudioClient, is_device: bool, stop: impl Fn() -> bool, mut got: impl FnMut(&[f32])) -> Res<()> {
    let ev = c.set_get_eventhandle()?;
    let cap = c.get_audiocaptureclient()?;
    c.start_stream()?;
    let (mut raw, mut buf, mut idle, mut heard) = (VecDeque::with_capacity(65536), Vec::with_capacity(16384), 0, false);
    while !stop() && !ENDING.load(Relaxed) {
        idle = if ev.wait_for_event(100).is_ok() { heard = true; 0 } else { idle + 1 };
        if is_device && idle > if heard { 10 } else { 100 } { return Err("no audio from the device".into()); }
        while cap.get_next_packet_size()?.unwrap_or(0) > 0 {
            let info = cap.read_from_device_to_deque(&mut raw)?;
            buf.clear();
            buf.extend(raw.make_contiguous().chunks_exact(4).map(|b| if info.flags.silent { 0. } else { f32::from_le_bytes([b[0], b[1], b[2], b[3]]) }));
            raw.clear();
            got(&buf);
        }
    }
    c.stop_stream()?;
    Ok(())
}

fn mic(device: &str, slot: &Arc<Slot>, sh: &Shared, tx: &mpsc::Sender<Msg>) {
    let (mut fails, mut found) = (0, false);
    while !slot.stop.load(Relaxed) {
        let _ = (|| -> Res<()> {
            let (turn, _stream) = opening()?;
            found = false;
            let dev = find_device(Direction::Capture, device)?;
            found = true;
            let id = dev.get_id()?;
            let mut c = dev.get_iaudioclient()?;
            open(&mut c, Direction::Capture)?;
            let (mut p, r) = queue();
            tx.send(Msg::Stream(slot.clone(), Feed::Live(r))).map_err(|_| "mixer gone")?;
            drop(turn);
            *slot.device.lock().unwrap() = dev.get_friendlyname()?;
            slot.guessed.store(device.is_empty() && windows_default(Direction::Capture)?.is_none() && several_mics()?, Relaxed);
            let (mut cleaner, mut fx, mut set) = (Cleaner::new(), Fx::new(), (CleanSettings::default(), Effect::Normal));
            let (mut frame, mut n, mut out) = ([0.; FRAME], 0, [0.; FRAME * 2]);
            capture(c, true, || slot.stop.load(Relaxed) || moved(device, &id, &sh.defaults[0]), |x| { slot.live.store(true, Relaxed); slot.failed.store(false, Relaxed); for f in x.chunks_exact(2) { // a mic that opens but stays mute is not live
                frame[n] = (f[0] + f[1]) / 2.;
                n += 1;
                if n < FRAME { continue; }
                n = 0;
                if let Ok(s) = sh.voice_set.try_lock() { set = *s; }
                sh.raw_peak.set(peak(&frame));
                if sh.preview.load(Relaxed) == 1 && let Ok(mut a) = sh.preview_audio.try_lock() {
                    a.extend_from_slice(&frame);
                    sh.preview_at.store(a.len() as u32, Relaxed);
                    if a.len() >= PREVIEW { let _ = sh.preview.compare_exchange(1, 2, Relaxed, Relaxed); }
                }
                cleaner.process(&set.0, &mut frame);
                fx.process(set.1, &mut frame);
                sh.clean_peak.set(peak(&frame));
                sh.voice.set(cleaner.voice);
                if cleaner.voice > 0.6 { sh.spoken.fetch_add(1, Relaxed); }
                sh.raised.set(cleaner.raised());
                for (o, v) in out.chunks_exact_mut(2).zip(&frame) { o.fill(*v); }
                push(&mut p, &out);
            } })
        })();
        let worked = slot.live.swap(false, Relaxed);
        slot.failed.store(found && !worked, Relaxed);
        fails = if worked { 0 } else if found { fails + 1 } else { 2 }; // 2: looking at the list every 2 s disturbs nothing
        for m in [&sh.raw_peak, &sh.clean_peak, &sh.voice, &sh.raised] { m.set(0.); }
        let _ = sh.preview.compare_exchange(1, 0, Relaxed, Relaxed);
        let t = Instant::now();
        while t.elapsed() < wait_before_retry(fails) && !slot.stop.load(Relaxed) { thread::sleep(Duration::from_millis(100)); }
    }
}
struct Run { pid: u32, stop: Arc<AtomicBool>, ok: Arc<AtomicBool>, since: Instant, thread: thread::JoinHandle<()> }
fn app(exe: &str, slot: &Arc<Slot>, tx: &mpsc::Sender<Msg>, apps: &apps::Shared) {
    let (mut running, mut fails): (Vec<Run>, u32) = (vec![], 0);
    while !slot.stop.load(Relaxed) {
        let (snap, cards) = (apps.get(), apps.cards.lock().unwrap().clone());
        let me = snap.apps.iter().find(|a| a.exe.eq_ignore_ascii_case(exe)).or_else(|| snap.apps.iter().find(|a| same_app(&a.exe, exe)));
        // A game keeps the mic open for as long as it runs, so there an open mic does not mean a talk.
        let private = apps.private.lock().unwrap().iter().any(|p| same_file(p, exe));
        let talks = snap.mic_users.iter().any(|u| (private || u.cable && (is_browser(exe) || listens(exe))) && same_file(&u.exe, exe));
        slot.call.store(talks || apps.talking.lock().unwrap().as_ref().is_some_and(|e| same_file(e, exe)), Relaxed);
        // Capturing a launcher also captures what it opened: never friends' voices, never a program with its own card.
        let mixed = |pid: u32| me.and_then(|a| a.children.iter().find(|(t, c)| *t == pid && (is_voice_app(c) || cards.iter().any(|x| same_app(x, c)))));
        let all = me.map_or(&[][..], |a| &a.targets);
        *slot.paused.lock().unwrap() = all.iter().find_map(|p| mixed(*p)).map(|(_, c)| apps::nice_name(c));
        let want: Vec<u32> = all.iter().copied().filter(|p| mixed(*p).is_none()).collect();
        running.retain(|r| {
            let keep = want.contains(&r.pid);
            if !keep { r.stop.store(true, Relaxed); }
            keep && !(r.thread.is_finished() && r.since.elapsed() > wait_before_retry(fails + 1))
        });
        for &pid in &want {
            if running.iter().any(|r| r.pid == pid) { continue; }
            if slot.failed.load(Relaxed) { fails += 1; }
            let (stop, ok) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            let (s, k, sl, tx) = (stop.clone(), ok.clone(), slot.clone(), tx.clone());
            let thread = thread::spawn(move || {
                real_time();
                let _ = (|| -> Res<()> {
                    let (turn, _stream) = opening()?;
                    if s.load(Relaxed) || sl.stop.load(Relaxed) { return Ok(()); }
                    let mut c = AudioClient::new_application_loopback_client(pid, true)?; // true = this process and its children
                    open(&mut c, Direction::Capture)?;
                    let (mut p, r) = queue();
                    tx.send(Msg::Stream(sl.clone(), Feed::Live(r))).map_err(|_| "mixer gone")?;
                    drop(turn);
                    k.store(true, Relaxed);
                    capture(c, false, || s.load(Relaxed) || sl.stop.load(Relaxed), |x| push(&mut p, x))
                })();
                k.store(false, Relaxed);
            });
            running.push(Run { pid, stop, ok, since: Instant::now(), thread });
        }
        let live = running.iter().any(|r| r.ok.load(Relaxed));
        slot.live.store(live, Relaxed);
        slot.opening.store(!live && !want.is_empty(), Relaxed);
        if live || want.is_empty() { slot.failed.store(false, Relaxed); fails = 0; }
        else if running.iter().any(|r| r.thread.is_finished()) { slot.failed.store(true, Relaxed); }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Two notes of 90 ms that start and end softly, then silence.
fn tone(notes: [f32; 2], at: usize) -> f32 {
    let (i, t) = (at / 4320, (at % 4320) as f32 / 4320.);
    notes.get(i).map_or(0., |hz| 0.12 * (std::f32::consts::PI * t).sin() * (at as f32 * hz * std::f32::consts::TAU / 48000.).sin())
}
fn peak(x: &[f32]) -> f32 { x.iter().fold(0., |a, v| a.max(v.abs())) }
/// Keeps the loudest value until the window reads it.
fn hold(m: &F32, v: f32) { if v > m.get() { m.set(v); } }

enum Feed { Live(Reader), /** The last number: samples to have ready before it starts. */ Sound(Consumer<f32>, Arc<Sound>, usize) }
impl Feed {
    fn pull(&mut self, out: &mut [f32]) {
        match self {
            Feed::Live(r) => r.pull(out),
            Feed::Sound(c, _, wait) => {
                if !c.is_abandoned() && c.slots() < *wait { return out.fill(0.); } // 100 ms ready first, or the start would stutter
                *wait = 0;
                let n = c.slots().min(out.len()) & !1;
                if let Ok(x) = c.read_chunk(n) { for (o, v) in out.iter_mut().zip(x) { *o = v; } }
                out[n..].fill(0.);
            }
        }
    }
    fn over(&self) -> bool { match self { Feed::Live(r) => r.closed(), Feed::Sound(c, ..) => c.is_abandoned() && c.slots() < 2 } }
    fn stopped(&self) -> bool { matches!(self, Feed::Sound(_, s, _) if s.stop.load(Relaxed)) }
}
/// Steps back 12 dB while the user talks, waits through the gaps between words, and comes back softly.
struct Duck { gain: f32, hold: f32 }
impl Duck {
    fn run(&mut self, talking: bool, secs: f32) -> f32 {
        self.hold = if talking { 0.7 } else { (self.hold - secs).max(0.) };
        let (to, time) = if self.hold > 0. { (0.25, 0.06) } else { (1., 0.4) };
        self.gain += (to - self.gain) * (1. - (-secs / time).exp());
        self.gain
    }
}
struct Strip { slot: Arc<Slot>, feed: Feed, gain: [f32; 3] }
struct Mix { rx: mpsc::Receiver<Msg>, strips: Vec<Strip>, hp: Option<Producer<f32>>, rec: Option<Producer<f32>>, limit: [Limiter; 3], duck: Duck, one: Vec<f32>, bus: [Vec<f32>; 3] }
impl Mix {
    fn new(rx: mpsc::Receiver<Msg>) -> Self { Self { rx, strips: vec![], hp: None, rec: None, limit: std::array::from_fn(|_| Limiter::new()), duck: Duck { gain: 1., hold: 0. }, one: vec![], bus: Default::default() } }
    /// Mixes `frames` stereo frames into `bus`; bus 0 is what Discord hears.
    fn block(&mut self, sh: &Shared, frames: usize) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Stream(slot, feed) => {
                    // A mic or an app fades in; a sound starts at full level, so its first hit is not lost.
                    let gain = if let Feed::Sound(..) = feed { std::array::from_fn(|i| slot.gains[i].get()) } else { [0.; 3] };
                    self.strips.push(Strip { slot, feed, gain });
                }
                Msg::Headphones(p) => self.hp = Some(p),
                Msg::Record(p) => self.rec = p,
            }
        }
        self.strips.retain(|s| !s.slot.stop.load(Relaxed) && !s.feed.over() && !(s.feed.stopped() && s.gain == [0.; 3]));
        let n = frames * 2;
        self.one.resize(n, 0.);
        for b in &mut self.bus { b.clear(); b.resize(n, 0.); }
        let low = self.duck.run(sh.voice.get() > 0.6 && sh.mic_out.load(Relaxed) && !sh.hush.load(Relaxed), frames as f32 / 48000.);
        for s in &mut self.strips {
            s.feed.pull(&mut self.one);
            let stopped = s.feed.stopped();
            hold(&s.slot.peak, peak(&self.one));
            for (i, bus) in self.bus.iter_mut().enumerate() {
                let (from, to) = (s.gain[i], if stopped || (i == 0 && (s.slot.call.load(Relaxed) || s.slot.mic && sh.hush.load(Relaxed))) { 0. } else { s.slot.gains[i].get() * if i == 0 && s.slot.duck.load(Relaxed) { low } else { 1. } });
                s.gain[i] = to;
                if from == 0. && to == 0. { continue; }
                let step = (to - from) / frames as f32; // fade over the block, so switching never clicks
                let mut g = from;
                for (b, x) in bus.chunks_exact_mut(2).zip(self.one.chunks_exact(2)) { g += step; b[0] += x[0] * g; b[1] += x[1] * g; }
            }
        }
        for (i, b) in self.bus.iter_mut().enumerate() { self.limit[i].process(b); hold(&sh.out_peak[i], peak(b)); }
        if let Some(p) = &mut self.hp { push(p, &self.bus[1]); }
        if let Some(p) = &mut self.rec { push(p, &self.bus[2]); }
        if let Ok(mut l) = sh.last.try_lock() && let Some(l) = l.as_mut() {
            l.drain(..(l.len() + n).saturating_sub(LAST));
            l.extend(self.bus[2].iter().map(|v| (v * 32767.) as i16));
        }
    }
}
fn mixer(sh: &Shared, rx: mpsc::Receiver<Msg>) {
    real_time();
    let mut m = Mix::new(rx);
    let (clock, mut done) = (Instant::now(), 0);
    loop {
        let _ = to_cable(sh, &mut m);
        sh.cable.store(false, Relaxed);
        // No cable: keep mixing by the clock, so meters and the recorder still work, and look for it again.
        let retry = Instant::now();
        while retry.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(5));
            let due = (clock.elapsed().as_secs_f64() * 48000.) as usize;
            if due - done > 9600 { done = due; } // after sleep or a spell on the cable, do not catch up
            while done + FRAME <= due { m.block(sh, FRAME); done += FRAME; }
        }
    }
}
fn to_cable(sh: &Shared, m: &mut Mix) -> Res<()> {
    let dev = cable(Direction::Render)?;
    let id = dev.get_id()?;
    play(&dev, || false, |n, out| {
        if !sh.cable.swap(true, Relaxed) { let id = id.clone(); thread::spawn(move || { let _ = initialize_mta().ok(); thread::sleep(Duration::from_secs(1)); let _ = full_volume(&id); }); }
        m.block(sh, n); out.extend(&m.bus[0]); })
}
/// Plays what `next(frames, out)` puts in `out` (stereo), with as little waiting audio as the device allows.
fn play(dev: &Device, stop: impl Fn() -> bool, mut next: impl FnMut(usize, &mut Vec<f32>)) -> Res<()> {
    let (turn, _stream) = opening()?;
    let mut c = dev.get_iaudioclient()?;
    let period = match c.get_shared_mode_engine_period(&format()).and_then(|p| c.initialize_shared_audio_stream(&format(), TimingMode::Events, p.min).map(|_| p.min)) {
        Ok(p) => p as usize,
        Err(_) => { c = dev.get_iaudioclient()?; open(&mut c, Direction::Render)?; FRAME }
    };
    let ev = c.set_get_eventhandle()?;
    let _ = c.get_audiosessioncontrol().and_then(|s| s.set_ducking_preference(true)); // true = not lowered during calls
    let r = c.get_audiorenderclient()?;
    let (mut bytes, mut out) = (Vec::with_capacity(16384), Vec::with_capacity(4096));
    c.start_stream()?;
    drop(turn);
    while !stop() && !ENDING.load(Relaxed) {
        let n = (period * 2).saturating_sub(c.get_current_padding()? as usize);
        if n > 0 {
            bytes.clear();
            out.clear();
            next(n, &mut out);
            bytes.extend(out.iter().flat_map(|v| v.to_le_bytes()));
            r.write_to_device(&bytes, None)?;
        }
        ev.wait_for_event(1000)?;
    }
    c.stop_stream()?;
    Ok(())
}
fn headphones(sh: &Shared, tx: &mpsc::Sender<Msg>) {
    real_time();
    loop {
        if sh.hp_on.load(Relaxed) {
            let name = sh.hp_device.lock().unwrap().clone();
            let ok = (|| -> Res<()> {
                let dev = find_device(Direction::Render, &name)?;
                let id = dev.get_id()?;
                let (p, mut r) = queue();
                tx.send(Msg::Headphones(p)).map_err(|_| "mixer gone")?;
                sh.headphones_ok.store(true, Relaxed);
                play(&dev, || !sh.hp_on.load(Relaxed) || *sh.hp_device.lock().unwrap() != name || moved(&name, &id, &sh.defaults[1]), |n, out| { out.resize(n * 2, 0.); r.pull(out); })
            })();
            sh.headphones_ok.store(ok.is_ok(), Relaxed);
            if ok.is_err() { thread::sleep(Duration::from_secs(2)); }
        }
        thread::sleep(Duration::from_millis(200));
    }
}
/// Plays the raw five seconds through its own cleaner, so sliders act while it plays. Never reaches Discord.
fn play_preview(sh: &Shared, run: u32) -> Res<()> {
    real_time();
    let audio = sh.preview_audio.lock().unwrap().clone();
    let name = sh.hp_device.lock().unwrap().clone();
    let (mut c, mut fx, mut limit, mut at, mut frame, mut left) = (Cleaner::new(), Fx::new(), Limiter::new(), 0, [0.; FRAME], 0);
    play(&find_device(Direction::Render, &name)?, || sh.preview.load(Relaxed) != 3 || sh.preview_run.load(Relaxed) != run, |n, out| {
        for _ in 0..n {
            if left == 0 {
                if at + FRAME > audio.len() { at = 0; }
                frame.copy_from_slice(&audio[at..at + FRAME]);
                at += FRAME;
                sh.preview_at.store(at as u32, Relaxed);
                let set = if sh.preview_before.load(Relaxed) { (CleanSettings::OFF, Effect::Normal) } else { *sh.voice_set.lock().unwrap() };
                c.process(&set.0, &mut frame);
                fx.process(set.1, &mut frame);
                left = FRAME;
            }
            let mut v = [frame[FRAME - left]; 2];
            left -= 1;
            limit.process(&mut v); // as friends hear it
            out.extend(v);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stopped_sound_fades_out_and_leaves() {
        let (tx, rx) = mpsc::channel();
        let mut m = Mix::new(rx);
        let (sh, slot, (mut p, c)) = (Shared::default(), Arc::new(Slot::default()), rtrb::RingBuffer::new(96000));
        for _ in 0..90000 { p.push(0.5).unwrap(); }
        slot.gains[0].set(1.);
        let s = Arc::new(Sound { path: "x".into(), stop: false.into(), failed: false.into() });
        tx.send(Msg::Stream(slot, Feed::Sound(c, s.clone(), 9600))).unwrap();
        m.block(&sh, 480);
        assert!(m.bus[0].iter().all(|v| *v == 0.5) && m.bus[1].iter().all(|v| *v == 0.));
        s.stop.store(true, Relaxed);
        m.block(&sh, 480);
        assert!(m.bus[0][0] > 0.49 && m.bus[0][959].abs() < 1e-3 && m.bus[0].windows(4).all(|w| (w[0] - w[2]).abs() < 0.01));
        m.block(&sh, 480);
        assert_eq!((m.strips.len(), Arc::strong_count(&s)), (0, 1));
    }
    #[test]
    fn a_private_talk_keeps_the_mic_from_friends_only() {
        let (tx, rx) = mpsc::channel();
        let (mut m, sh) = (Mix::new(rx), Shared::default());
        let mut last = None;
        for mic in [true, false] {
            let (slot, (mut p, c)) = (Arc::new(Slot { mic, ..Default::default() }), rtrb::RingBuffer::new(96000));
            while p.push(if mic { 0.25 } else { 0.5 }).is_ok() {}
            for i in [0, 2] { slot.gains[i].set(1.); }
            last = Some(slot.clone());
            tx.send(Msg::Stream(slot, Feed::Sound(c, Arc::new(Sound { path: "x".into(), stop: false.into(), failed: false.into() }), 0))).unwrap();
        }
        let mut go = || { for _ in 0..3 { m.block(&sh, 480); } (m.bus[0][959], m.bus[2][959]) };
        assert_eq!(go(), (0.75, 0.75));
        sh.hush.store(true, Relaxed);
        assert_eq!(go(), (0.5, 0.75), "friends keep the music, the recording keeps the voice");
        last.as_ref().unwrap().call.store(true, Relaxed); // the music comes from the browser the user talks to
        assert_eq!(go(), (0., 0.75), "nor do friends hear the answers");
        last.unwrap().call.store(false, Relaxed);
        sh.hush.store(false, Relaxed);
        assert_eq!(go(), (0.75, 0.75));
    }
    #[test]
    fn music_steps_back_while_the_user_talks_and_the_last_seconds_are_kept() {
        let (tx, rx) = mpsc::channel();
        let mut m = Mix::new(rx);
        let (sh, slot, (mut p, c)) = (Shared::default(), Arc::new(Slot::default()), rtrb::RingBuffer::new(48000 * 2 * 40));
        while p.push(0.5).is_ok() {}
        for i in [0, 2] { slot.gains[i].set(1.); }
        slot.duck.store(true, Relaxed);
        *sh.last.lock().unwrap() = Some(VecDeque::with_capacity(LAST));
        let s = Arc::new(Sound { path: "x".into(), stop: false.into(), failed: false.into() });
        tx.send(Msg::Stream(slot, Feed::Sound(c, s, 0))).unwrap();
        let mut go = |ms: usize| { for _ in 0..ms / 10 { m.block(&sh, 480); } (m.bus[0][959], m.bus[2][959]) };
        sh.voice.set(1.);
        assert_eq!(go(500), (0.5, 0.5), "a mic nobody hears lowers nothing");
        sh.mic_out.store(true, Relaxed);
        let (friends, file) = go(500);
        assert!((friends - 0.125).abs() < 0.002 && file == 0.5, "{friends} {file}");
        sh.voice.set(0.);
        assert!(go(500).0 < 0.13, "a gap between words");
        assert!(go(3000).0 > 0.49);
        go(30_000);
        let l = sh.last.lock().unwrap();
        let l = l.as_ref().unwrap();
        assert!(l.len() == LAST && l.capacity() < LAST * 2 && l.iter().all(|v| *v == 16383));
    }
    /// Run by hand while MicRouting is open: which programs have a microphone running now.
    #[test]
    #[ignore]
    fn who_listens_to_a_mic() {
        let _ = initialize_mta().ok();
        for d in &DeviceEnumerator::new().unwrap().get_device_collection(Direction::Capture).unwrap() {
            let d = d.unwrap();
            let Ok(list) = d.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
            for s in (&list).into_iter().flatten() { println!("{}: pid {:?} {:?}", d.get_friendlyname().unwrap(), s.get_process_id().ok(), s.get_state().ok()); }
        }
    }
    /// Sets the default mic to what it already is, so nothing changes on this PC. Run by hand.
    #[test]
    #[ignore]
    fn windows_accepts_a_default_mic() {
        let _ = initialize_mta().ok();
        let now = || [Role::Console, Role::Multimedia, Role::Communications].map(|r| DeviceEnumerator::new().and_then(|e| e.get_default_device_for_role(Direction::Capture, r)).and_then(|d| Ok((d.get_id()?, d.get_friendlyname()?))).unwrap());
        let before = now();
        println!("{:?}", before.each_ref().map(|d| &d.1));
        if before[0].0 != before[1].0 || before[0].0 != before[2].0 { return println!("roles differ, not touched"); }
        default_mic::set(&before[0].0).unwrap();
        assert_eq!(now(), before);
        assert!(default_mic::set("no such device").is_err());
        assert_eq!(now(), before);
        println!("accepted");
    }
    /// Needs real devices, so run by hand. Only looks devices up; opens no sound.
    #[test]
    #[ignore]
    fn finds_a_real_mic_whatever_the_default_is() {
        let _ = initialize_mta().ok();
        let name = |d: Res<Device>| d.and_then(|d| Ok(d.get_friendlyname()?));
        println!("windows default: {:?}\nmic used: {:?}\nvirtual mic: {:?}", name(DeviceEnumerator::new().and_then(|e| e.get_default_device(Direction::Capture)).map_err(Into::into)), name(find_device(Direction::Capture, "")), name(cable(Direction::Capture)));
        assert!(!is_cable(&find_device(Direction::Capture, "").unwrap()));
    }
}
