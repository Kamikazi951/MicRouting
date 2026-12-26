//! Life beside the clock: the window can go away while the mic keeps working, and Windows can start us.
use std::sync::{Mutex, atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed}};
use windows::{Win32::{Foundation::{CloseHandle, ERROR_SUCCESS, WAIT_OBJECT_0, HWND, LPARAM, LRESULT, POINT, WPARAM}, System::{LibraryLoader::GetModuleHandleW, Threading::{GetCurrentThreadId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject}, Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW}}, UI::{Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW}, WindowsAndMessaging::*}}, core::{PCWSTR, w}};

const CLICK: u32 = WM_APP + 1;
const OPEN: usize = 1;
const QUIT: usize = 2;
#[derive(Clone, Copy, PartialEq)]
pub enum Choice { StopRecording = 3, StopSounds, NormalVoice, Mute }
/// What the icon shows, and which menu lines make sense now.
#[derive(Clone, Default, PartialEq)]
pub struct State { pub tip: String, pub recording: bool, pub sounds: bool, pub effect: bool, pub muted: Option<bool> }
static STATE: Mutex<State> = Mutex::new(State { tip: String::new(), recording: false, sounds: false, effect: false, muted: None });
static CHOSEN: AtomicUsize = AtomicUsize::new(0);
static QUITTING: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static FINISHED: AtomicBool = AtomicBool::new(false);
static MAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// True once the user chose Quit: only then does closing the window end the program.
pub fn quitting() -> bool { QUITTING.load(Relaxed) }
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
    // SAFETY: icons 1 and 2 are in our own .exe (build.rs); Windows copies the icon and `d`.
    unsafe {
        let me = GetModuleHandleW(None).unwrap_or_default();
        d.hIcon = LoadImageW(Some(me.into()), PCWSTR(if s.recording { 2 } else { 1 } as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default();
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
    if *STATE.lock().unwrap() == s { return; }
    *STATE.lock().unwrap() = s;
    if let Ok(h) = unsafe { FindWindowW(w!("MicRoutingTray"), None) } { icon(h, |d| unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, d); }); }
}
/// The menu line the user clicked since the last call.
pub fn chosen() -> Option<Choice> {
    use Choice::*;
    let c = CHOSEN.swap(0, Relaxed);
    [StopRecording, StopSounds, NormalVoice, Mute].into_iter().find(|x| *x as usize == c)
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
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: called by Windows on the tray thread with its own window.
    unsafe {
        match msg {
            CLICK if lp.0 as u32 == WM_LBUTTONUP => show(),
            CLICK if lp.0 as u32 == WM_RBUTTONUP => if let Ok(m) = CreatePopupMenu() {
                let s = STATE.lock().unwrap().clone();
                let lines = [(s.recording, Choice::StopRecording, w!("Stop and save recording")), (s.sounds, Choice::StopSounds, w!("Stop all sounds")), (s.effect, Choice::NormalVoice, w!("Back to normal voice")),
                    (s.muted == Some(false), Choice::Mute, w!("Mute my mic")), (s.muted == Some(true), Choice::Mute, w!("Unmute my mic"))];
                for (_, c, t) in lines.into_iter().filter(|l| l.0) { let _ = AppendMenuW(m, MF_STRING, c as usize, t); }
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(m, MF_STRING, OPEN, w!("Open MicRouting"));
                let _ = AppendMenuW(m, MF_STRING, QUIT, w!("Quit (your virtual mic goes silent)"));
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = SetForegroundWindow(h); // or the menu would not close on a click elsewhere
                let _ = TrackPopupMenu(m, TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
                let _ = DestroyMenu(m);
            },
            WM_COMMAND if wp.0 & 0xffff == OPEN => show(),
            WM_COMMAND if wp.0 & 0xffff == QUIT => quit(),
            WM_COMMAND if (3..=6).contains(&(wp.0 & 0xffff)) => { CHOSEN.store(wp.0 & 0xffff, Relaxed); wake(); }
            // Windows ends us as soon as this returns: first save, and give programs their real mic back. It waits five seconds at most.
            WM_ENDSESSION if wp.0 != 0 => { quit(); for _ in 0..45 { if FINISHED.load(Relaxed) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } }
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
