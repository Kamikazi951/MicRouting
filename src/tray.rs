//! Life beside the clock: the window can go away while the mic keeps working, and Windows can start us.
use crate::{fx::Effect, lang::t, tr};
use std::{sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::{CloseHandle, ERROR_SUCCESS, WAIT_OBJECT_0, HWND, LPARAM, LRESULT, POINT, WPARAM}, System::{SystemInformation::GetTickCount, LibraryLoader::GetModuleHandleW, Threading::{GetCurrentThreadId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject}, Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW}}, UI::{Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyNameTextW, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC_EX, MOD_NOREPEAT, MapVirtualKeyW, RegisterHotKey, UnregisterHotKey}, Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW}, WindowsAndMessaging::*}}, core::{HSTRING, PCWSTR, w}};

const CLICK: u32 = WM_APP + 1;
/// From a command: do this (a `Choice`, when it was sent, and its number), which gives a ticket; or tell how that ticket ended and what is true now.
const DO: u32 = WM_APP + 2;
const TELL: u32 = WM_APP + 3;
/// `KEYS` changed.
const REKEY: u32 = WM_APP + 4;
/// What is true now, for the deck plugin; asks for nothing.
const LOOK: u32 = WM_APP + 5;
const BUSY: isize = 1 << 30;
/// Menu lines from here on are presets.
const PRESETS: usize = 100;
const OPEN: usize = 1;
const QUIT: usize = 2;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice { StopRecording = 3, StopSounds, NormalVoice, Mute, Record, Preset, Voice, Sound, MuteOn, MuteOff, Update, SaveLast }
const CHOICES: [Choice; 12] = [Choice::StopRecording, Choice::StopSounds, Choice::NormalVoice, Choice::Mute, Choice::Record, Choice::Preset, Choice::Voice, Choice::Sound, Choice::MuteOn, Choice::MuteOff, Choice::Update, Choice::SaveLast];
/// What the icon shows, and which menu lines make sense now.
#[derive(Clone, Default, PartialEq)]
pub struct State { pub tip: String, pub recording: bool, pub sounds: bool, pub effect: Effect, pub muted: Option<bool>,
    /// A voice program listens to the real mic, which our mute cannot reach.
    pub real_mic: bool,
    /// A program that is talked to alone listens now: friends do not hear the user.
    pub private: bool, pub presets: Vec<String>, pub preset: String,
    /// A newer version that can be installed now.
    pub update: Option<String> }
static STATE: Mutex<State> = Mutex::new(State { tip: String::new(), recording: false, sounds: false, effect: Effect::Normal, muted: None, real_mic: false, private: false, presets: vec![], preset: String::new(), update: None });
/// A command also carries its ticket and when it was sent: too old, and nobody waits for it any more.
static CHOSEN: Mutex<Vec<(Choice, usize, Option<(usize, u32)>)>> = Mutex::new(vec![]);
/// The last tickets and how they ended: 0 done, or a `No`.
static ENDED: Mutex<Vec<(usize, u32)>> = Mutex::new(vec![]);
static TICKET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
/// Keys that work everywhere: modifiers, key and what it does.
type Bound = (u32, u32, Choice, usize);
static KEYS: Mutex<Vec<Bound>> = Mutex::new(vec![]);
/// The ones Windows gave us; the others belong to another program.
static HELD: Mutex<Vec<bool>> = Mutex::new(vec![]);
/// Why a command did nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum No { Off, Missing, Busy }
/// Something was asked and `STATE` does not show its result yet.
static PENDING: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
static PC_ENDS: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static FINISHED: AtomicBool = AtomicBool::new(false);
static MAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// True once the user chose Quit: only then does closing the window end the program.
pub fn quitting() -> bool { QUITTING.load(Relaxed) }
/// The PC shuts down, or the user signs out.
pub fn pc_ends() -> bool { PC_ENDS.load(Relaxed) }
/// Without our icon there would be no way back to a closed window.
pub fn ready() -> bool { SHOWN.load(Relaxed) }

pub fn window() -> Option<HWND> { unsafe { FindWindowW(w!("Window Class"), w!("MicRouting")).ok() } }
/// Brings the window to the front, or asks the main thread for a new one.
fn show() {
    // SAFETY: plain calls on a window handle; a stale one only makes them fail.
    if let Some(h) = window() { unsafe { let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW }); let _ = SetForegroundWindow(h); } }
    else { WANTED.store(true, Relaxed); wake(); }
}
pub fn quit() {
    QUITTING.store(true, Relaxed);
    if let Some(h) = window() { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
    wake();
}
fn wake() { unsafe { let _ = PostThreadMessageW(MAIN.load(Relaxed), WM_APP, WPARAM(0), LPARAM(0)); } }
/// Sleeps with no window at all, which gives back the graphics memory; `each` runs once a second and after
/// every menu choice. True when a window is wanted, false to quit.
pub fn wait(mut each: impl FnMut()) -> bool {
    let mut m = MSG::default();
    let timer = unsafe { SetTimer(None, 0, 1000, None) };
    let open = loop {
        if quitting() { break false; }
        if WANTED.swap(false, Relaxed) { break true; }
        each();
        // SAFETY: the main thread's own messages; hidden helper windows must keep answering Windows.
        unsafe { if GetMessageW(&mut m, None, 0, 0).0 > 0 { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
    };
    unsafe { let _ = KillTimer(None, timer); }
    open
}

/// Sends a menu choice to the copy that is already running.
fn ask_other(what: usize) -> bool {
    // SAFETY: static strings and plain values only.
    unsafe {
        let Ok(h) = FindWindowW(w!("MicRoutingTray"), None) else { return false };
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        PostMessageW(Some(h), WM_COMMAND, WPARAM(what), LPARAM(0)).is_ok()
    }
}
pub fn show_other() { ask_other(OPEN); }
/// Ends the copy that is running, for the installer. True once its file is free.
pub fn quit_other() -> bool {
    // SAFETY: plain calls; the process handle is closed after the wait.
    unsafe {
        let Ok(h) = FindWindowW(w!("MicRoutingTray"), None) else { return true };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return FindWindowW(w!("MicRoutingTray"), None).is_err() };
        ask_other(QUIT);
        let gone = WaitForSingleObject(p, 30_000) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}

fn data(h: HWND) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() } }
fn text<const N: usize>(s: &str) -> [u16; N] { let mut b = [0; N]; for (d, c) in b[..N - 1].iter_mut().zip(s.encode_utf16()) { *d = c; } b }
/// The icon as it should look now.
fn icon(h: HWND, call: impl FnOnce(&NOTIFYICONDATAW)) {
    let s = STATE.lock().unwrap().clone();
    let mut d = data(h);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = CLICK;
    d.szTip = text(&if s.tip.is_empty() { "MicRouting".into() } else { format!("MicRouting: {}", s.tip) });
    // SAFETY: icons 1 to 3 are in our own .exe (build.rs); Windows copies the icon and `d`.
    unsafe {
        let me = GetModuleHandleW(None).unwrap_or_default();
        d.hIcon = LoadImageW(Some(me.into()), PCWSTR(if s.recording { 2 } else if s.muted == Some(true) { 3 } else { 1 } as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default();
        call(&d);
        let _ = DestroyIcon(d.hIcon);
    }
}
fn add(h: HWND) {
    icon(h, |d| unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, d); // Windows also asks again after a scale change, with our icon still there
        let ok = Shell_NotifyIconW(NIM_ADD, d).as_bool();
        SHOWN.store(ok, Relaxed);
        if ok { let _ = KillTimer(Some(h), 1); } else { SetTimer(Some(h), 1, 2000, None); } // the taskbar can be late when Windows starts
    });
}
pub fn set(s: State) {
    let same = *STATE.lock().unwrap() == s;
    *STATE.lock().unwrap() = s;
    { let left = CHOSEN.lock().unwrap(); if left.is_empty() { PENDING.store(false, Relaxed); } }
    if same { return; }
    if let Ok(h) = unsafe { FindWindowW(w!("MicRoutingTray"), None) } { icon(h, |d| unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, d); }); }
}
/// The next thing the user asked for in the menu or with a command.
pub fn chosen() -> Option<(Choice, usize)> {
    let mut left = CHOSEN.lock().unwrap();
    while !left.is_empty() {
        let (c, i, came) = left.remove(0);
        // Pressed again meanwhile, a late mute would undo the second one.
        let late = came.is_some_and(|(_, sent)| unsafe { GetTickCount() }.wrapping_sub(sent) > 2000);
        if let Some((ticket, _)) = came { let mut e = ENDED.lock().unwrap(); e.push((ticket, if late { No::Busy as u32 } else { 0 })); if e.len() > 32 { e.remove(0); } }
        if !late { return Some((c, i)); }
    }
    None
}
/// What was asked for does not exist (any more).
pub fn missing() { if let Some(e) = ENDED.lock().unwrap().last_mut() { e.1 = No::Missing as u32; } }
fn choose(c: Choice, i: usize, came: Option<(usize, u32)>) {
    let mut left = CHOSEN.lock().unwrap();
    PENDING.store(true, Relaxed);
    left.push((c, i, came));
    drop(left);
    wake();
}
/// Hands a command to the copy that is running and waits until it is done.
pub fn ask(c: Choice, i: usize) -> Result<State, No> {
    // SAFETY: plain values only; every call gives up after its own time limit.
    unsafe {
        let h = FindWindowW(w!("MicRoutingTray"), None).map_err(|_| No::Off)?;
        let send = |msg, w: usize, l: usize| { let mut r = 0; (SendMessageTimeoutW(h, msg, WPARAM(w), LPARAM(l as isize), SMTO_NORMAL, 2500, Some(&mut r)).0 != 0).then_some(r as isize) };
        let ticket = send(DO, c as usize | (GetTickCount() as usize) << 32, i).filter(|r| *r != 0).ok_or(No::Busy)? as usize;
        let t = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(15));
            let r = send(TELL, ticket, 0).ok_or(No::Busy)?;
            if r & BUSY != 0 { if t.elapsed() > Duration::from_secs(5) { return Err(No::Busy); } continue; }
            if let Some(no) = [No::Missing, No::Busy].into_iter().find(|n| *n as isize == r >> 8 & 3) { return Err(no); }
            let voice = crate::fx::EFFECTS.get((r >> 4 & 15) as usize).copied().unwrap_or_default();
            return Ok(State { recording: r & 1 != 0, real_mic: r & 8 != 0, muted: [None, Some(false), Some(true), None][(r >> 1 & 3) as usize], effect: voice, ..Default::default() });
        }
    }
}
/// One message beside the clock.
pub fn tell(title: &str, s: &str) {
    let Ok(h) = (unsafe { FindWindowW(w!("MicRoutingTray"), None) }) else { return };
    let mut d = data(h);
    d.uFlags = NIF_INFO;
    d.szInfoTitle = text(title);
    d.szInfo = text(s);
    unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &d); }
}
fn bits(s: &State) -> isize { s.recording as isize | (s.muted.map_or(0, |m| 1 + m as isize) << 1) | ((s.real_mic as isize) << 3) | ((s.effect as isize) << 4) }

/// Only the window's own thread can take keys.
fn rekey(h: HWND) {
    let (keys, mut held) = (KEYS.lock().unwrap(), HELD.lock().unwrap());
    // SAFETY: plain calls with our own window and numbers.
    unsafe {
        for i in 0..held.len() { let _ = UnregisterHotKey(Some(h), i as i32); }
        *held = keys.iter().enumerate().map(|(i, k)| RegisterHotKey(Some(h), i as i32, HOT_KEY_MODIFIERS(k.0) | MOD_NOREPEAT, k.1).is_ok()).collect();
    }
}
pub fn set_keys(keys: Vec<Bound>) {
    *KEYS.lock().unwrap() = keys;
    // Before the window is there this finds nothing, and the window takes the keys itself when it opens.
    if let Ok(h) = unsafe { FindWindowW(w!("MicRoutingTray"), None) } { let mut r = 0; unsafe { SendMessageTimeoutW(h, REKEY, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1000, Some(&mut r)); } }
}
/// False when another program has this key.
pub fn key_works(i: usize) -> bool { HELD.lock().unwrap().get(i).is_none_or(|h| *h) }
/// The keys held down now: Windows' numbers for the modifiers, and one other key. Only asked while the user chooses a hotkey.
pub fn pressed() -> Option<(u32, u32)> {
    let down = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
    let key = (0x08..=0xfe).find(|k| !matches!(k, 0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0x90 | 0xa0..=0xa5) && down(*k))?;
    Some(([0x12, 0x11, 0x10].into_iter().enumerate().map(|(i, k)| (down(k) as u32) << i).sum::<u32>() | ((down(0x5b) || down(0x5c)) as u32) << 3, key as u32))
}
pub fn key_name(mods: u32, key: u32) -> String {
    let mut s: String = [(2, "Ctrl + "), (1, "Alt + "), (4, "Shift + "), (8, "Win + ")].into_iter().filter(|m| mods & m.0 != 0).map(|m| m.1).collect();
    if matches!(key, 0x30..=0x39 | 0x41..=0x5a) { s.push(key as u8 as char); return s; }
    let mut b = [0; 40];
    // SAFETY: the buffer is given with its length.
    let n = unsafe { let c = MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX); GetKeyNameTextW((((c & 0xff) << 16) | (((c >> 8 & 0xff == 0xe0) as u32) << 24)) as i32, &mut b) };
    s + &if n > 0 { String::from_utf16_lossy(&b[..n as usize]) } else { tr!("Key {}", key) }
}
/// Why this key cannot be used, if so. A letter alone could no longer be typed anywhere.
pub fn key_refused(mods: u32, key: u32) -> Option<&'static str> {
    if key == 0x7b { return Some(t("Windows keeps F12 for itself. Choose another key.")); }
    if mods & 1 != 0 && matches!(key, 0x09 | 0x73) { return Some(t("Windows needs this key. Choose another one.")); } // Alt+Tab, Alt+F4
    let special = matches!(key, 0x13 | 0x2d | 0x60..=0x87 | 0x91 | 0xa6..=0xb7);
    (mods & !4 == 0 && !special).then_some(t("Hold Ctrl or Alt with it, or you could not type that key any more."))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: called by Windows on the tray thread with its own window.
    unsafe {
        match msg {
            CLICK if lp.0 as u32 == WM_LBUTTONUP => show(),
            CLICK if lp.0 as u32 == WM_RBUTTONUP => if let Ok(m) = CreatePopupMenu() {
                let s = STATE.lock().unwrap().clone();
                let lines = [(s.recording, Choice::StopRecording, t("Stop and save recording")), (s.sounds, Choice::StopSounds, t("Stop all sounds")), (s.effect != Effect::Normal, Choice::NormalVoice, t("Back to normal voice")),
                    (s.muted == Some(false), Choice::MuteOn, t("Mute my mic")), (s.muted == Some(true), Choice::MuteOff, t("Unmute my mic"))];
                for (_, c, t) in lines.into_iter().filter(|l| l.0) { let _ = AppendMenuW(m, MF_STRING, c as usize, &HSTRING::from(t)); }
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
                for (i, n) in s.presets.iter().enumerate() { let t: Vec<u16> = (tr!("Preset: {}", n) + "\0").encode_utf16().collect(); let _ = AppendMenuW(m, if *n == s.preset { MF_STRING | MF_CHECKED } else { MF_STRING }, PRESETS + i, PCWSTR(t.as_ptr())); }
                if !s.presets.is_empty() { let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null()); }
                if let Some(v) = &s.update { let _ = AppendMenuW(m, MF_STRING, Choice::Update as usize, &HSTRING::from(tr!("Update to {} (your mic stops for a moment)", v))); }
                let _ = AppendMenuW(m, MF_STRING, OPEN, &HSTRING::from(t("Open MicRouting")));
                let _ = AppendMenuW(m, MF_STRING, QUIT, &HSTRING::from(t("Quit (your virtual mic goes silent)")));
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = SetForegroundWindow(h); // or the menu would not close on a click elsewhere
                let _ = TrackPopupMenu(m, if crate::lang::rtl() { TPM_RIGHTBUTTON | TPM_LAYOUTRTL } else { TPM_RIGHTBUTTON }, p.x, p.y, None, h, None);
                let _ = DestroyMenu(m);
            },
            WM_COMMAND if wp.0 & 0xffff == OPEN => show(),
            WM_COMMAND if wp.0 & 0xffff == QUIT => quit(),
            WM_COMMAND if wp.0 & 0xffff >= PRESETS => { let n = STATE.lock().unwrap().presets.get((wp.0 & 0xffff) - PRESETS).cloned(); if let Some(n) = n { choose(Choice::Preset, crate::command::key(&n), None); } }
            WM_COMMAND | DO => { let Some(c) = CHOICES.into_iter().find(|c| *c as usize == wp.0 & 0xffff) else { return LRESULT(0) }; let ticket = TICKET.fetch_add(1, Relaxed); choose(c, lp.0 as usize, (msg == DO).then_some((ticket, (wp.0 >> 32) as u32))); return LRESULT(ticket as isize); }
            TELL => {
                let ended = ENDED.lock().unwrap().iter().find(|e| e.0 == wp.0).map(|e| e.1);
                let Some(ended) = ended.filter(|_| !PENDING.load(Relaxed)) else { return LRESULT(BUSY) };
                let s = STATE.lock().unwrap();
                return LRESULT(bits(&s) | ((ended as isize) << 8));
            }
            LOOK => { let s = STATE.lock().unwrap(); return LRESULT(bits(&s) | 1 << 16 | (s.private as isize) << 17 | (s.presets.iter().position(|p| *p == s.preset).map_or(0, |i| i as isize + 1) << 18)); }
            REKEY => rekey(h),
            WM_HOTKEY => { let k = KEYS.lock().unwrap().get(wp.0).copied(); if let Some((_, _, c, i)) = k { choose(c, i, None); } }
            // Windows ends us as soon as this returns: first save, and give programs their real mic back. It waits five seconds at most.
            WM_ENDSESSION if wp.0 != 0 => { PC_ENDS.store(true, Relaxed); quit(); for _ in 0..45 { if FINISHED.load(Relaxed) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } }
            WM_TIMER => add(h),
            m if m != 0 && m == TASKBAR.load(Relaxed) => add(h), // Explorer started, or restarted
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
    }
    LRESULT(0)
}
/// Call on the main thread.
pub fn start() {
    // SAFETY: looking at the queue once makes Windows create it, so an early wake-up is not lost.
    unsafe { MAIN.store(GetCurrentThreadId(), Relaxed); let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE); }
    std::thread::spawn(|| unsafe {
        // SAFETY: the class and window live as long as this thread, which runs until the program ends.
        let Ok(me) = GetModuleHandleW(None) else { return };
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), lpszClassName: w!("MicRoutingTray"), ..Default::default() });
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MicRoutingTray"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        add(h);
        rekey(h);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    });
}
/// Everything is saved and closed; a PC that shuts down need not wait longer.
pub fn finished() { FINISHED.store(true, Relaxed); }
/// Takes the icon away at exit; Windows would leave a dead one until the mouse passes over it.
pub fn stop() { if let Ok(h) = unsafe { FindWindowW(w!("MicRoutingTray"), None) } { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data(h)); } } }

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("MicRouting");
/// Where Task Manager notes that the user switched a startup program off: an odd first byte.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
pub fn starts_with_windows() -> bool {
    let (mut note, mut len) = ([0u8; 32], 32);
    // SAFETY: `len` is the buffer's size; static strings otherwise.
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(note.as_mut_ptr().cast()), Some(&mut len));
        note[0] & 1 == 0 && RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS
    }
}
/// Only this user's own list; no administrator rights needed. True when it worked.
pub fn start_with_windows(on: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let line: Vec<u16> = format!("\"{}\" --hidden\0", exe.display()).encode_utf16().collect();
    // SAFETY: `line` is null-terminated and its byte length is given.
    unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME); (if on { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(line.as_ptr().cast()), line.len() as u32 * 2) } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }) == ERROR_SUCCESS }
}
/// False when the user told Windows to show no animations.
pub fn animations() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: the call writes one BOOL into `on`.
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()); }
    on.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_that_people_and_windows_need_are_refused() {
        for (mods, key) in [(0, 0x4d), (4, 0x4d), (0, 0x7b), (2, 0x7b), (1, 0x73), (1, 0x09)] { assert!(key_refused(mods, key).is_some(), "{mods} {key:x}"); }
        for (mods, key) in [(2, 0x4d), (1, 0x4d), (0, 0x77), (2, 0x73)] { assert!(key_refused(mods, key).is_none(), "{mods} {key:x}"); }
    }
}
