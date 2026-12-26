//! Windows' own "choose a folder" window, on its own thread so ours keeps moving.
use std::{path::PathBuf, sync::mpsc, thread};
use windows::Win32::{System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree}, UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH}};

/// Sends the chosen folder; the channel just closes when the user cancels.
pub fn folder() -> mpsc::Receiver<PathBuf> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = wasapi::initialize_sta().ok();
        // SAFETY: COM is started on this thread; the returned text is copied, then freed as Windows asks.
        let _ = unsafe { (|| -> windows::core::Result<()> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
            d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            d.Show(crate::tray::window())?;
            let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            if let Ok(p) = path { let _ = tx.send(p.into()); }
            Ok(())
        })() };
    });
    rx
}
