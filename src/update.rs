//! Asks GitHub for a newer version, and installs it when the user says so. The only part that goes online.
use crate::{lang::t, tr};
use std::{ffi::c_void, fs, path::PathBuf, process::Command, sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{Win32::{Networking::WinHttp::*, Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash}}, core::{HSTRING, PCWSTR, w}};

const REPO: &str = "Kamikazi951/MicRouting";
pub const NOW: &str = env!("CARGO_PKG_VERSION");
/// One look is about 10 KB.
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// Windows starts us before the internet is there.
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Bigger than any installer of ours; anything beyond is not ours.
const LIMIT: usize = 100 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub version: String, sha256: String }
#[derive(Clone, Debug, PartialEq)]
pub enum State { Unknown, Looking, Offline, Latest, Found(Release), Loading(Release, usize), Installing }
static STATE: Mutex<State> = Mutex::new(State::Unknown);
/// Why an update the user asked for did not happen, until someone tells them.
static FAILED: Mutex<Option<String>> = Mutex::new(None);
/// A recording runs: the installer would cut it.
pub static RECORDING: AtomicBool = AtomicBool::new(false);
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn state() -> State { STATE.lock().unwrap().clone() }
/// Our own folder, emptied at the next look: after an update nobody is left to do it.
fn folder() -> PathBuf { std::env::temp_dir().join("MicRouting-update") }
pub fn failed() -> Option<String> { FAILED.lock().unwrap().take() }
/// Looks when the program starts and then every six hours; sooner again when there was no internet.
pub fn regularly() {
    if cfg!(test) || NEXT.lock().unwrap().is_some_and(|t| Instant::now() < t) { return; }
    look();
}
pub fn look() {
    let mut s = STATE.lock().unwrap();
    *NEXT.lock().unwrap() = Some(Instant::now() + EVERY);
    if matches!(*s, State::Looking | State::Loading(..) | State::Installing) { return; }
    let before = std::mem::replace(&mut *s, State::Looking);
    std::thread::spawn(move || {
        let _ = fs::remove_dir_all(folder());
        let found = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), 1 << 20, |_| {});
        if found.is_err() { *NEXT.lock().unwrap() = Some(Instant::now() + RETRY); }
        *STATE.lock().unwrap() = match found { Ok(text) => newer(&text, NOW).map_or(State::Latest, State::Found), Err(_) if matches!(before, State::Found(_)) => before, Err(_) => State::Offline };
    });
}
/// Downloads and checks the installer, then starts it. The installer closes this copy and opens the new one with `open`.
pub fn install(open: &'static str) {
    let mut s = STATE.lock().unwrap();
    let State::Found(r) = s.clone() else { return };
    *s = State::Loading(r.clone(), 0);
    std::thread::spawn(move || {
        if let Err(why) = run(&r, open) { *FAILED.lock().unwrap() = Some(why); }
        *STATE.lock().unwrap() = State::Found(r); // still here, so it was not installed
    });
}
fn run(r: &Release, open: &str) -> Result<(), String> {
    let name = format!("MicRouting-Setup-{}.exe", r.version);
    let file = get(&format!("https://github.com/{REPO}/releases/download/v{}/{name}", r.version), LIMIT, |n| *STATE.lock().unwrap() = State::Loading(r.clone(), n))?;
    if sha256(&file) != r.sha256 { return Err(t("The download was damaged. Try again.").into()); }
    let path = folder().join(&name);
    fs::create_dir_all(folder()).and_then(|_| fs::write(&path, file)).map_err(|e| tr!("Could not save the download: {}", e))?;
    if RECORDING.load(Relaxed) { return Err(t("Stop the recording first, then update.").into()); }
    *STATE.lock().unwrap() = State::Installing;
    let end = Command::new(&path).args(["/SILENT", "/NORESTART", "/NOCANCEL", &format!("/RELAUNCH={}", open)]).status();
    let _ = fs::remove_file(&path);
    match end {
        // Only for a copy that runs from another folder: the installer closes the installed one.
        Ok(s) if s.success() => Err(t("The new version is installed, but this copy is still open. Quit it, then open MicRouting from the Start menu.").into()),
        Ok(_) => Err(t("The installer stopped before it finished.").into()),
        Err(e) => Err(tr!("Windows did not start the installer: {}", e)),
    }
}

fn number(v: &str) -> Option<[u32; 3]> { let v: Vec<u32> = v.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?; v.try_into().ok() }
/// The release in GitHub's answer, if it is newer than `now` and has an installer we can check.
fn newer(answer: &[u8], now: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let version = v["tag_name"].as_str()?.strip_prefix('v')?.to_string();
    if number(&version)? <= number(now)? { return None; }
    let name = format!("MicRouting-Setup-{}.exe", version);
    let sha256 = v["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
    Some(Release { version, sha256 })
}
fn sha256(data: &[u8]) -> String {
    let mut h = [0u8; 32];
    // SAFETY: a built-in algorithm and an output buffer of its exact size.
    if unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut h) }.is_err() { return String::new(); }
    h.iter().map(|b| format!("{b:02x}")).collect()
}

struct Handle(*mut c_void);
impl Handle { fn new(h: *mut c_void) -> Result<Self, String> { if h.is_null() { Err(offline()) } else { Ok(Self(h)) } } }
// SAFETY: closed once, by its only owner.
impl Drop for Handle { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }
fn offline() -> String { t("GitHub did not answer. Check your internet and try again.").into() }
/// Windows' own HTTPS, which checks certificates and uses the PC's proxy. A redirect away from HTTPS is refused.
fn get(url: &str, limit: usize, mut progress: impl FnMut(usize)) -> Result<Vec<u8>, String> {
    let (host, path) = url.strip_prefix("https://").and_then(|u| u.split_once('/')).ok_or("Not an HTTPS address")?;
    let (host, path) = (HSTRING::from(host), HSTRING::from(format!("/{path}")));
    // SAFETY: every string and buffer outlives its call, and handles close in reverse order.
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("MicRouting"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let server = Handle::new(WinHttpConnect(session.0, &host, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|_| offline())?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|_| offline())?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some((&raw mut status).cast()), &mut len, std::ptr::null_mut()).map_err(|_| offline())?;
        if status != 200 { return Err(tr!("GitHub answered with error {}. Try again later.", status)); }
        let mut all = vec![];
        let mut part = vec![0u8; 64 << 10];
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n).map_err(|_| offline())?;
            if n == 0 { return Ok(all); }
            all.extend_from_slice(&part[..n as usize]);
            if all.len() > limit { return Err(t("The download is too big to be right.").into()); }
            progress(all.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_newer_release_with_a_checkable_installer_counts() {
        let answer = |tag: &str, name: &str, digest: &str| format!(r#"{{"tag_name":"{tag}","assets":[{{"name":"SHA256SUMS.txt","digest":"sha256:00"}},{{"name":"{name}","digest":{digest}}}]}}"#).into_bytes();
        let good = answer("v0.10.0", "MicRouting-Setup-0.10.0.exe", r#""sha256:AB12""#);
        assert_eq!(newer(&good, "0.9.9"), Some(Release { version: "0.10.0".into(), sha256: "ab12".into() }));
        assert_eq!([newer(&good, "0.10.0"), newer(&good, "1.0.0")], [None, None]);
        for bad in [answer("v0.10.0", "Other.exe", r#""sha256:ab""#), answer("v0.10.0", "MicRouting-Setup-0.10.0.exe", "null"), answer(r"v9.0.0/..\\x", "x", "null"), b"<html>".to_vec()] { assert_eq!(newer(&bad, "0.1.0"), None); }
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    /// Goes online: reads another public project's newest release and one small text file from it, through GitHub's redirect.
    #[test]
    #[ignore]
    fn a_file_from_github_arrives_whole() {
        let v: serde_json::Value = serde_json::from_slice(&get("https://api.github.com/repos/cli/cli/releases/latest", 1 << 20, |_| {}).unwrap()).unwrap();
        let a = v["assets"].as_array().unwrap().iter().find(|a| a["name"].as_str().unwrap().ends_with("checksums.txt")).unwrap();
        let (mut seen, url) = (0, a["browser_download_url"].as_str().unwrap());
        let file = get(url, 1 << 20, |n| seen = n).unwrap();
        assert_eq!((seen as u64, format!("sha256:{}", sha256(&file))), (a["size"].as_u64().unwrap(), a["digest"].as_str().unwrap().to_string()));
        assert!(get(url, 10, |_| {}).unwrap_err().contains("too big"));
        assert!(get("https://github.com/cli/cli/releases/download/v0/none", 10, |_| {}).unwrap_err().contains("404"));
        assert!(get("https://expired.badssl.com/", 1 << 20, |_| {}).is_err(), "a bad certificate is refused");
    }
}
