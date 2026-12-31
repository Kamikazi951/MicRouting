//! Which programs make sound, and which process to capture for each.
use crate::graph::{exe_name, is_voice_app, same_app, same_file};
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, thread, time::{Duration, Instant}};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::{Win32::{Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER}, Storage::Packaging::Appx::GetApplicationUserModelId, System::{ProcessStatus::K32EnumProcesses, Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW}}}, core::PWSTR};
use wasapi::{DeviceEnumerator, Direction, SessionState, initialize_mta};

#[derive(Clone, Debug, PartialEq)]
pub struct App { pub exe: String, pub name: String, pub playing: bool, pub has_audio: bool, pub targets: Vec<u32>,
    /// Its processes that used sound: Windows takes a program's own mic only through one of these (measured on 26100).
    pub own: Vec<u32>,
    /// Other programs a target opened itself: capturing the target captures them too.
    pub children: Vec<(u32, String)> }
#[derive(Default, Debug)]
pub struct Snapshot {
    pub apps: Vec<App>,
    /// Other programs playing straight into the virtual cable: friends hear them whatever the wires say.
    pub cable_users: Vec<String>,
    /// Programs listening to the virtual mic now.
    pub listeners: Vec<String>,
    /// Voice programs listening to a real mic instead: friends get no filters, effects or sounds.
    pub missing_out: Vec<String>,
    /// Every program that uses a mic now, and whether it is the virtual one.
    pub mic_users: Vec<MicUser>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct MicUser { pub pid: u32, pub exe: String, pub cable: bool }
#[derive(Clone)]
struct Proc { exe: String, parent: u32, started: u64 }

/// Capture hears a process and its direct children only (measured on Windows 11 26100). So take the
/// process that owns the sound, or its parent when that is the same program, as in Chrome.
fn target(pid: u32, procs: &HashMap<u32, Proc>) -> u32 {
    let same = |a: &Proc, b: &Proc| a.exe.eq_ignore_ascii_case(&b.exe);
    match procs.get(&pid).and_then(|p| procs.get(&p.parent).filter(|q| same(p, q)).map(|_| p.parent)) { Some(parent) => parent, None => pid }
}
fn group(sessions: &[(u32, bool)], procs: &HashMap<u32, Proc>) -> Vec<App> {
    let mut apps: HashMap<String, App> = HashMap::new();
    let mut entry = |exe: &str, pid: u32, audio: bool, playing: bool| {
        let a = apps.entry(exe.to_lowercase()).or_insert_with(|| App { exe: exe.into(), name: nice_name(exe), playing: false, has_audio: false, targets: vec![], own: vec![], children: vec![] });
        a.playing |= playing;
        if audio && !a.has_audio { a.has_audio = true; a.targets.clear(); }
        if (audio || !a.has_audio) && !a.targets.contains(&pid) { a.targets.push(pid); }
    };
    for &(pid, playing) in sessions { if let Some(p) = procs.get(&pid) { entry(&owner(pid, procs).unwrap_or(p).exe, target(pid, procs), true, playing); } }
    // No sound yet: be ready on the program's first process, so its first sound is not cut.
    // A web view counts as the program it works for: WhatsApp plays through one.
    for &pid in procs.keys() { if let Some(p) = owner(pid, procs).filter(|_| target(pid, procs) == pid) { entry(&p.exe, pid, false, false); } }
    for &(pid, _) in sessions { if let Some(a) = owner(pid, procs).and_then(|p| apps.get_mut(&p.exe.to_lowercase())) && !a.own.contains(&pid) { a.own.push(pid); } }
    let mut v: Vec<App> = apps.into_values().collect();
    for a in &mut v {
        a.targets.sort();
        // Windows reuses process numbers, so a real child also started after its parent.
        a.children = procs.iter().filter(|(pid, p)| !same_app(&owner(**pid, procs).unwrap_or(p).exe, &a.exe) && a.targets.contains(&p.parent) && procs.get(&p.parent).is_some_and(|q| q.started <= p.started)).map(|(_, p)| (p.parent, p.exe.clone())).collect();
    }
    v.sort_by_key(|a| (!a.playing, !a.has_audio, a.name.to_lowercase()));
    v
}
pub fn nice_name(exe: &str) -> String {
    let file = exe_name(exe);
    let stem = file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file);
    let stem = stem.strip_suffix(".Root").unwrap_or(stem); // WhatsApp
    if exe.to_lowercase().contains("opendeck") && stem.eq_ignore_ascii_case("player") { return "OpenDeck sounds".into(); }
    let mut c = stem.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Who a web view inside a program works for: WhatsApp plays and opens the mic through one.
fn owner(mut pid: u32, procs: &HashMap<u32, Proc>) -> Option<&Proc> {
    for _ in 0..8 {
        let p = procs.get(&pid)?;
        if !exe_name(&p.exe).eq_ignore_ascii_case("msedgewebview2.exe") { return Some(p); }
        pid = p.parent;
    }
    None
}
/// The process numbers that use a mic now, and whether it is the virtual one.
fn mic_sessions() -> Result<Vec<(u32, bool)>, wasapi::WasapiError> {
    let mut v = vec![];
    for d in &DeviceEnumerator::new()?.get_device_collection(Direction::Capture)? {
        let d = d?;
        let cable = d.get_interface_friendlyname().is_ok_and(|n| n.contains(crate::engine::CABLE));
        let Ok(list) = d.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        v.extend((&list).into_iter().flatten().filter(|s| s.get_state().is_ok_and(|s| matches!(s, SessionState::Active))).filter_map(|s| Some((s.get_process_id().ok()?, cable))));
    }
    Ok(v)
}
fn scan(sys: &mut System, refresh: bool, private: &[String]) -> Result<Snapshot, wasapi::WasapiError> {
    if refresh { sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet)); }
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let procs: HashMap<u32, Proc> = sys.processes().iter().filter_map(|(id, p)| {
        let exe = p.exe()?.to_string_lossy().into_owned();
        (!exe.to_lowercase().starts_with(&windows)).then(|| (id.as_u32(), Proc { exe, parent: p.parent().map_or(0, |q| q.as_u32()), started: p.start_time() }))
    }).filter(|(id, _)| *id != std::process::id()).collect();
    let (mut sessions, mut cable_users) = (vec![], vec![]);
    for d in &DeviceEnumerator::new()?.get_device_collection(Direction::Render)? {
        let d = d?;
        let cable = d.get_interface_friendlyname().is_ok_and(|n| n.contains(crate::engine::CABLE));
        let Ok(list) = d.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        for s in (&list).into_iter().flatten() {
            let Ok(pid) = s.get_process_id() else { continue };
            let playing = s.get_state().is_ok_and(|s| matches!(s, SessionState::Active));
            sessions.push((pid, playing));
            if let Some(p) = procs.get(&pid).filter(|_| cable && playing) { cable_users.push(nice_name(&owner(pid, &procs).unwrap_or(p).exe)); }
        }
    }
    let (mut listeners, mut missing_out, mut mic_users) = (vec![], vec![], vec![]);
    for (pid, cable) in mic_sessions()? {
        let Some(p) = owner(pid, &procs) else { continue };
        mic_users.push(MicUser { pid, exe: p.exe.clone(), cable });
        if cable { listeners.push(nice_name(&p.exe)); } else if is_voice_app(&p.exe) && !private.iter().any(|e| same_file(e, &p.exe)) { missing_out.push(nice_name(&p.exe)); }
    }
    missing_out.retain(|n| !listeners.contains(n));
    for v in [&mut cable_users, &mut listeners, &mut missing_out] { v.sort(); v.dedup(); }
    let mut apps = group(&sessions, &procs);
    for u in &mic_users { if let Some(a) = apps.iter_mut().find(|a| same_file(&a.exe, &u.exe)) && !a.own.contains(&u.pid) { a.own.push(u.pid); } }
    Ok(Snapshot { apps, cable_users, listeners, missing_out, mic_users })
}

#[derive(Default)]
pub struct Watch { snap: Mutex<Arc<Snapshot>>, /** Programs with a card. */ pub cards: Mutex<Vec<String>>,
    /** Programs to talk to alone. */ pub private: Mutex<Vec<String>>,
    /** The one that listens now. */ pub talking: Mutex<Option<String>> }
impl Watch { pub fn get(&self) -> Arc<Snapshot> { self.snap.lock().unwrap().clone() } }
pub type Shared = Arc<Watch>;

fn pids() -> HashSet<u32> {
    let (mut v, mut bytes) = (vec![0u32; 8192], 0);
    // SAFETY: the buffer is as long as the size given, and Windows reports how much it filled.
    let _ = unsafe { K32EnumProcesses(v.as_mut_ptr(), 4 * 8192, &mut bytes) };
    v.truncate(bytes as usize / 4);
    v.into_iter().collect()
}
fn exe_of(pid: u32) -> Option<String> {
    let (mut buf, mut n) = ([0u16; 1024], 1024);
    // SAFETY: the buffer outlives the call, `n` is its length, and the handle is closed right after.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..n as usize]))
}
/// A web view without the name of a Store program: all such programs share one mic choice in Windows, so it is not ours to set.
pub fn shared_web_view(pid: u32) -> bool {
    if !exe_of(pid).is_some_and(|e| exe_name(&e).eq_ignore_ascii_case("msedgewebview2.exe")) { return false; }
    let mut n = 0;
    // SAFETY: with no buffer Windows only gives the length of the name, and the handle is closed right after.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let r = GetApplicationUserModelId(h, &mut n, None);
        let _ = CloseHandle(h);
        r != ERROR_INSUFFICIENT_BUFFER
    }
}
/// Full look every 1.5 s; at once when a program with a card opens, since a sound-effect player starts
/// and plays within a fraction of a second.
/// `hush` is on while a private program listens; the mixer then keeps the mic from friends.
pub fn watch(hush: Arc<AtomicBool>) -> Shared {
    let shared = Shared::default();
    let out = shared.clone();
    thread::spawn(move || {
        let _ = initialize_mta().ok();
        let (mut sys, mut known, mut changed, mut last) = (System::new(), HashSet::new(), true, None::<Instant>);
        let (mut tick, mut quiet, mut looked) = (0u32, 0u32, HashSet::new());
        loop {
            let now = pids();
            let cards = out.cards.lock().unwrap().clone();
            let opened = !cards.is_empty() && now.difference(&known).filter_map(|p| exe_of(*p)).any(|e| cards.iter().any(|c| same_app(c, &e)));
            changed |= now != known;
            known = now;
            // Fast, because the first words to such a program must not reach friends.
            let private = out.private.lock().unwrap().clone();
            tick += 1;
            if private.is_empty() { hush.store(false, Relaxed); *out.talking.lock().unwrap() = None; }
            else if tick % 3 == 0 {
                // A failed look counts as nobody, or friends could stay without the voice for good.
                let users = mic_sessions().unwrap_or_default();
                let seen = out.get();
                // Also when it still has the virtual mic open: better that it hears nothing than that friends hear a private talk.
                let find = |seen: &Snapshot| users.iter().filter(|u| u.0 != std::process::id()).filter_map(|u| seen.mic_users.iter().find(|m| m.pid == u.0).map(|m| m.exe.clone()).or_else(|| exe_of(u.0))).find(|e| private.iter().any(|p| same_file(p, e)));
                let mut who = find(&seen);
                if who.is_some() { hush.store(true, Relaxed); } // before the full look, which takes its time
                // Only the full look knows whose web view this is. Once for each process, since some never tell.
                if users.iter().any(|u| !seen.mic_users.iter().any(|m| m.pid == u.0) && looked.insert(u.0)) && let Ok(s) = scan(&mut sys, true, &private) {
                    who = find(&s);
                    *out.snap.lock().unwrap() = Arc::new(s);
                    (changed, last) = (false, Some(Instant::now()));
                }
                looked.retain(|p| users.iter().any(|u| u.0 == *p));
                quiet = if who.is_some() { 0 } else { quiet + 1 };
                // A short gap is still the same talk.
                if who.is_some() || quiet > 2 { hush.store(who.is_some(), Relaxed); *out.talking.lock().unwrap() = who; }
            }
            if opened || last.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
                if let Ok(s) = scan(&mut sys, changed, &private) { *out.snap.lock().unwrap() = Arc::new(s); }
                (changed, last) = (false, Some(Instant::now()));
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    shared
}

#[cfg(test)]
mod tests {
    use super::*;
    fn procs() -> HashMap<u32, Proc> {
        [(1, r"C:\od\opendeck.exe", 0), (2, r"C:\node.exe", 1), (3, r"C:\opendeck\player.exe", 2),
         (10, r"C:\chrome.exe", 0), (11, r"C:\chrome.exe", 10), (20, r"C:\chrome.exe", 0), (21, r"C:\chrome.exe", 20), (30, r"C:\game.exe", 0)]
            .map(|(i, e, p)| (i, Proc { exe: e.into(), parent: p, started: 1 })).into()
    }
    fn find<'a>(v: &'a [App], n: &str) -> &'a App { v.iter().find(|a| a.name == n).unwrap() }
    /// Only reads what Windows says; opens no sound. Give it a program that has a real mic open: LISTENER=x.exe
    #[test]
    #[ignore]
    fn sees_a_program_that_listens_to_the_real_mic_now() {
        let _ = initialize_mta().ok();
        for (pid, cable) in mic_sessions().unwrap() { println!("{} cable={cable}", exe_of(pid).unwrap_or_default()); }
        let t = Instant::now();
        for _ in 0..100 { mic_sessions().unwrap(); }
        println!("one look: {:.2} ms", t.elapsed().as_secs_f64() * 10.);
        let hush = Arc::new(AtomicBool::new(false));
        let w = watch(hush.clone());
        thread::sleep(Duration::from_millis(400));
        assert!(!hush.load(Relaxed));
        *w.private.lock().unwrap() = vec![std::env::var("LISTENER").unwrap()];
        let t = Instant::now();
        while !hush.load(Relaxed) && t.elapsed().as_secs() < 3 { thread::sleep(Duration::from_millis(2)); }
        println!("seen after {} ms: {:?}", t.elapsed().as_millis(), w.talking.lock().unwrap());
        assert!(hush.load(Relaxed));
        w.private.lock().unwrap().clear();
        thread::sleep(Duration::from_millis(200));
        assert!(!hush.load(Relaxed), "friends hear again once it is off");
    }
    #[test]
    fn captures_the_player_itself_and_every_chrome() {
        let v = group(&[(3, true), (11, false), (21, true)], &procs());
        assert_eq!(find(&v, "OpenDeck sounds").targets, [3]);
        assert_eq!(find(&v, "Chrome").targets, [10, 20]);
        assert!(find(&v, "Chrome").playing);
    }
    #[test]
    fn a_launcher_reports_what_it_opened() {
        let mut p = procs();
        p.insert(40, Proc { exe: r"C:\steam.exe".into(), parent: 0, started: 5 });
        p.insert(41, Proc { exe: r"C:\Discord.exe".into(), parent: 40, started: 6 });
        p.insert(42, Proc { exe: r"C:\old.exe".into(), parent: 40, started: 2 }); // its real parent's number was reused
        assert_eq!(find(&group(&[], &p), "Steam").children, [(40, r"C:\Discord.exe".to_string())]);
    }
    #[test]
    fn a_web_view_is_the_program_it_works_for() {
        let mut p = procs();
        for (i, e, parent) in [(50, r"C:\WhatsApp.Root.exe", 0), (51, r"C:\msedgewebview2.exe", 50), (52, r"C:\msedgewebview2.exe", 51), (61, r"C:\msedgewebview2.exe", 60)] {
            p.insert(i, Proc { exe: e.into(), parent, started: 1 });
        }
        let quiet = group(&[], &p);
        assert_eq!(find(&quiet, "WhatsApp").targets, [50, 51], "ready before the first sound");
        assert!(!quiet.iter().any(|a| a.name == "Msedgewebview2"));
        let v = group(&[(52, true)], &p);
        assert_eq!(find(&v, "WhatsApp").targets, [51]);
        assert!(find(&v, "WhatsApp").playing && find(&v, "WhatsApp").children.is_empty());
        assert_eq!((&find(&v, "WhatsApp").own[..], &find(&v, "Chrome").own[..]), (&[52][..], &[][..]), "Windows refuses a process without sound");
        // Its program is hidden from us, as with Windows' own: still there to add.
        let lost = group(&[(61, true)], &p);
        assert!(find(&lost, "Msedgewebview2").playing && find(&lost, "Msedgewebview2").own.is_empty(), "many programs share it, so it gets no mic of its own");
    }
    /// Only reads what Windows says; opens no sound.
    #[test]
    #[ignore]
    fn lists_the_programs_now() {
        let _ = initialize_mta().ok();
        for a in scan(&mut System::new(), true, &[]).unwrap().apps.iter().filter(|a| a.has_audio || a.name.contains("WhatsApp") || a.name.contains("webview")) { println!("{} playing={} audio={} {:?} own={:?} children={:?}", a.name, a.playing, a.has_audio, a.targets, a.own.iter().map(|p| (p, shared_web_view(*p))).collect::<Vec<_>>(), a.children); }
    }
    #[test]
    fn a_quiet_program_is_ready_before_its_first_sound() {
        let v = group(&[], &procs());
        assert_eq!(find(&v, "Game").targets, [30]);
        assert!(!find(&v, "Game").has_audio);
    }
}
