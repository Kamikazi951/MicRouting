#![cfg_attr(not(test), windows_subsystem = "windows")]
mod apps;
mod command;
mod default_mic;
mod dsp;
mod engine;
mod fx;
mod graph;
mod icons;
mod lang;
mod pick;
mod queue;
mod recorder;
mod soundboard;
mod tray;
mod ui;
mod update;
mod video;
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

/// Two copies would send the mic twice, and "off" in one window would not silence the other.
fn already_open() -> bool {
    use windows::{Win32::{Foundation::{ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW}, core::w};
    // SAFETY: static strings only. The mutex handle is kept open on purpose until the program ends.
    unsafe {
        let made = CreateMutexW(None, false, w!("Local\\MicRouting"));
        if made.is_err() || GetLastError() != ERROR_ALREADY_EXISTS { return false; }
        tray::show_other();
        true
    }
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--quit") { std::process::exit(!tray::quit_other() as i32); }
    let home = |var: &str| PathBuf::from(std::env::var_os(var).unwrap_or_default());
    let settings = home("APPDATA").join("MicRouting").join("settings.json");
    if let Some(code) = command::run(&settings) { std::process::exit(code); }
    if already_open() { return Ok(()); }
    let mut hidden = std::env::args().any(|a| a == "--hidden");
    tray::start();
    let _ = wasapi::initialize_sta().ok();
    let app = Rc::new(RefCell::new(ui::App::new(settings, home("USERPROFILE").join("Music").join("MicRouting"))));
    // The app outlives its window: the mic and the wires go on with no window open.
    loop {
        if hidden && !tray::wait(|| app.borrow_mut().background()) { break; }
        let options = eframe::NativeOptions { viewport: app.borrow().viewport(), renderer: eframe::Renderer::Glow, ..Default::default() };
        let a = app.clone();
        eframe::run_native("MicRouting", options, Box::new(move |cc| Ok(Box::new(ui::Window::new(a, &cc.egui_ctx)))))?;
        if tray::quitting() || !tray::ready() { break; }
        hidden = true;
        // The graphics driver keeps its memory after the window is gone; let Windows have it for the game.
        // SAFETY: only asks Windows to take back pages of this process that are not in use.
        unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
    }
    app.borrow_mut().finish();
    Ok(())
}
