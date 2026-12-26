//! Which programs make sound, and which process to capture for each.
use crate::graph::{exe_name, is_voice_app, same_app};
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, thread, time::{Duration, Instant}};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::{Win32::{Foundation::CloseHandle, System::{ProcessStatus::K32EnumProcesses, Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW}}}, core::PWSTR};
use wasapi::{DeviceEnumerator, Direction, SessionState, initialize_mta};

#[derive(Clone, Debug, PartialEq)]
pub struct App { pub exe: String, pub name: String, pub playing: bool, pub has_audio: bool, pub targets: Vec<u32>,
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
}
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
        let a = apps.entry(exe.to_lowercase()).or_insert_with(|| App { exe: exe.into(), name: nice_name(exe), playing: false, has_audio: false, targets: vec![], children: vec![] });
        a.playing |= playing;
        if audio && !a.has_audio { a.has_audio = true; a.targets.clear(); }
        if (audio || !a.has_audio) && !a.targets.contains(&pid) { a.targets.push(pid); }
    };
    for &(pid, playing) in sessions { if let Some(p) = procs.get(&pid) { entry(&p.exe, target(pid, procs), true, playing); } }
    // No sound yet: be ready on the program's first process, so its first sound is not cut.
    for (&pid, p) in procs { if target(pid, procs) == pid { entry(&p.exe, pid, false, false); } }
    let mut v: Vec<App> = apps.into_values().collect();
    for a in &mut v {
        a.targets.sort();
        // Windows reuses process numbers, so a real child also started after its parent.
        a.children = procs.values().filter(|p| !same_app(&p.exe, &a.exe) && a.targets.contains(&p.parent) && procs.get(&p.parent).is_some_and(|q| q.started <= p.started)).map(|p| (p.parent, p.exe.clone())).collect();
    }
    v.sort_by_key(|a| (!a.playing, !a.has_audio, a.name.to_lowercase()));
    v
}
pub fn nice_name(exe: &str) -> String {
    let file = exe_name(exe);
    let stem = file.strip_suffix(".exe").or(file.strip_suffix(".EXE")).unwrap_or(file);
    if exe.to_lowercase().contains("opendeck") && stem.eq_ignore_ascii_case("player") { return "OpenDeck sounds".into(); }
    let mut c = stem.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

fn scan(sys: &mut System, refresh: bool) -> Result<Snapshot, wasapi::WasapiError> {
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
            if let Some(p) = procs.get(&pid).filter(|_| cable && playing) { cable_users.push(nice_name(&p.exe)); }
        }
    }
    let (mut listeners, mut missing_out) = (vec![], vec![]);
    for d in &DeviceEnumerator::new()?.get_device_collection(Direction::Capture)? {
        let d = d?;
        let cable = d.get_interface_friendlyname().is_ok_and(|n| n.contains(crate::engine::CABLE));
        let Ok(list) = d.get_iaudiosessionmanager().and_then(|m| m.get_audiosessionenumerator()) else { continue };
        for s in (&list).into_iter().flatten().filter(|s| s.get_state().is_ok_and(|s| matches!(s, SessionState::Active))) {
            let Some(p) = s.get_process_id().ok().and_then(|pid| procs.get(&pid)) else { continue };
            if cable { listeners.push(nice_name(&p.exe)); } else if is_voice_app(&p.exe) { missing_out.push(nice_name(&p.exe)); }
        }
    }
    missing_out.retain(|n| !listeners.contains(n));
    for v in [&mut cable_users, &mut listeners, &mut missing_out] { v.sort(); v.dedup(); }
    Ok(Snapshot { apps: group(&sessions, &procs), cable_users, listeners, missing_out })
}

#[derive(Default)]
pub struct Watch { snap: Mutex<Arc<Snapshot>>, /** Programs with a card. */ pub cards: Mutex<Vec<String>> }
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
/// Full look every 1.5 s; at once when a program with a card opens, since a sound-effect player starts
/// and plays within a fraction of a second.
pub fn watch() -> Shared {
    let shared = Shared::default();
    let out = shared.clone();
    thread::spawn(move || {
        let _ = initialize_mta().ok();
        let (mut sys, mut known, mut changed, mut last) = (System::new(), HashSet::new(), true, None::<Instant>);
        loop {
            let now = pids();
            let cards = out.cards.lock().unwrap().clone();
            let opened = !cards.is_empty() && now.difference(&known).filter_map(|p| exe_of(*p)).any(|e| cards.iter().any(|c| same_app(c, &e)));
            changed |= now != known;
            known = now;
            if opened || last.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
                if let Ok(s) = scan(&mut sys, changed) { *out.snap.lock().unwrap() = Arc::new(s); }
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
    fn a_quiet_program_is_ready_before_its_first_sound() {
        let v = group(&[], &procs());
        assert_eq!(find(&v, "Game").targets, [30]);
        assert!(!find(&v, "Game").has_audio);
    }
}
