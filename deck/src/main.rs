//! MicRouting's buttons for Stream Deck and OpenDeck. The deck program starts this and talks to it over a local
//! socket; a press runs the same command anyone can type, and what is true now is asked from MicRouting's own window.
#![cfg_attr(not(test), windows_subsystem = "windows")]
use serde_json::{Value, json};
use std::{collections::HashMap, net::TcpStream, os::windows::process::CommandExt, process::Command, sync::mpsc, time::Duration};
use tungstenite::{Message, WebSocket, client};

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, name: *const u16) -> isize;
    fn SendMessageTimeoutW(window: isize, message: u32, w: usize, l: isize, flags: u32, ms: u32, result: *mut usize) -> isize;
}
/// `LOOK` in MicRouting's src/tray.rs.
const LOOK: u32 = 0x8000 + 5;

/// What MicRouting says is true now; none when it is off, or older than 0.5.0.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Now { recording: bool, muted: bool, real_mic: bool, voice: usize }
fn read(bits: usize) -> Option<Now> { (bits >> 16 & 1 != 0).then_some(Now { recording: bits & 1 != 0, muted: bits >> 1 & 3 == 2, real_mic: bits & 8 != 0, voice: bits >> 4 & 15 }) }
fn look() -> Option<Now> {
    let class: Vec<u16> = "MicRoutingTray\0".encode_utf16().collect();
    let mut bits = 0;
    // SAFETY: the name is null-terminated, the result is a local, and the call gives up after 200 ms.
    unsafe { let h = FindWindowW(class.as_ptr(), std::ptr::null()); if h == 0 || SendMessageTimeoutW(h, LOOK, 0, 0, 2, 200, &mut bits) == 0 { return None; } }
    read(bits)
}
/// Runs MicRouting's own command; gives what it printed, or none when it did not work.
fn ask(args: &[&str]) -> Option<String> {
    let exe = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\MicRouting\MicRouting.exe");
    let out = Command::new(exe).args(args).creation_flags(0x0800_0000).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct Key { what: String, name: String, shown: Option<(usize, String)> }
/// The picture and the text for a key. Presets and sounds keep one picture.
fn face(k: &Key, now: Option<Now>, voices: &[String]) -> (usize, String) {
    let off = if now.is_none() { "Off" } else { "" };
    match k.what.as_str() {
        "mute" => (now.is_some_and(|n| n.muted) as usize, if now.is_some_and(|n| n.real_mic) { "Real mic" } else { off }.into()),
        "record" => (now.is_some_and(|n| n.recording) as usize, off.into()),
        "voice" => (now.is_some_and(|n| voices.get(n.voice).is_some_and(|v| *v == k.name) && n.voice != 0) as usize, k.name.clone()),
        _ => (0, k.name.clone()),
    }
}
type Ask = fn(&[&str]) -> Option<String>;
/// Until the deck program closes the line.
fn run(mut ws: WebSocket<TcpStream>, hello: Value, ask: Ask, look: fn() -> Option<Now>) -> tungstenite::Result<()> {
    ws.send(Message::text(hello.to_string()))?;
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(250)))?;
    let (mut keys, mut voices): (HashMap<String, Key>, Vec<String>) = Default::default();
    let (tx, done) = mpsc::channel::<Value>();
    // A command can take seconds when MicRouting is busy; the other keys must go on meanwhile.
    let start = |args: Vec<String>, then: Box<dyn FnOnce(Option<String>) -> Option<Value> + Send>| { let tx = tx.clone(); std::thread::spawn(move || { if let Some(v) = then(ask(&args.iter().map(String::as_str).collect::<Vec<_>>())) { let _ = tx.send(v); } }); };
    // Presses run one after the other, or a step of a multi action would look before the step in front of it is done.
    let (press, presses) = mpsc::channel::<(Key, String, Option<u64>, Vec<String>)>();
    let failed = tx.clone();
    std::thread::spawn(move || for (k, context, want, voices) in presses {
        if want.is_some() && look().is_some_and(|n| Some(face(&k, Some(n), &voices).0 as u64) == want) { continue; }
        let what = format!("--{}", k.what);
        let args: &[&str] = if k.name.is_empty() { &[&what] } else { &[&what, &k.name] };
        if ask(args).is_none() { let _ = failed.send(json!({ "event": "showAlert", "context": context })); }
    });
    loop {
        match ws.read() {
            Ok(Message::Text(t)) => {
                let Ok(m) = serde_json::from_str::<Value>(&t) else { continue };
                let get = |k: &str| m[k].as_str().unwrap_or_default().to_string();
                let (context, what) = (get("context"), get("action").rsplit('.').next().unwrap_or_default().to_string());
                match m["event"].as_str().unwrap_or_default() {
                    "willAppear" | "didReceiveSettings" => {
                        if what == "voice" && voices.is_empty() { start(vec!["--voice".into(), "--list".into()], Box::new(|s| serde_json::from_str::<Value>(&s?).ok().map(|v| json!({ "voices": v["voice"] })))); }
                        keys.insert(context, Key { what, name: m["payload"]["settings"]["name"].as_str().unwrap_or_default().into(), shown: None });
                    }
                    "willDisappear" => { keys.remove(&context); }
                    "keyDown" => {
                        let name = m["payload"]["settings"]["name"].as_str().unwrap_or_default().to_string();
                        if name.is_empty() && matches!(what.as_str(), "preset" | "voice" | "sound") { ws.send(Message::text(json!({ "event": "showAlert", "context": context }).to_string()))?; continue; }
                        // In a multi action the user chose what must be true after it. A voice there always means "on".
                        let want = match what.as_str() { "voice" => (m["payload"]["isInMultiAction"] == true).then_some(1), "mute" | "record" => m["payload"]["userDesiredState"].as_u64(), _ => None };
                        let _ = press.send((Key { what, name, shown: None }, context, want, voices.clone()));
                    }
                    // The settings page of a key wants the names to choose from.
                    "sendToPlugin" | "propertyInspectorDidAppear" => { let action = get("action"); start(vec!["--voice".into(), "--list".into()], Box::new(move |s| Some(json!({ "event": "sendToPropertyInspector", "action": action, "context": context, "payload": s.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(json!({ "missing": true })) })))); }
                    _ => {}
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e),
        }
        for v in done.try_iter() {
            if let Some(list) = v["voices"].as_array() { voices = list.iter().filter_map(|n| n.as_str().map(String::from)).collect(); } else { ws.send(Message::text(v.to_string()))?; }
        }
        if keys.is_empty() { continue; }
        let now = look();
        for (context, k) in &mut keys {
            let new = face(k, now, &voices);
            if k.shown.as_ref() == Some(&new) { continue; }
            for (event, payload) in [("setState", json!({ "state": new.0 })), ("setTitle", json!({ "title": new.1 }))] { ws.send(Message::text(json!({ "event": event, "context": context, "payload": payload }).to_string()))?; }
            k.shown = Some(new);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let (port, hello) = (arg("-port"), json!({ "event": arg("-registerEvent"), "uuid": arg("-pluginUUID") }));
    let Ok(line) = TcpStream::connect(format!("127.0.0.1:{port}")) else { return };
    if let Ok((ws, _)) = client(format!("ws://127.0.0.1:{port}"), line) { let _ = run(ws, hello, ask, look); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn a_key_shows_what_is_true() {
        let k = |what: &str, name: &str| Key { what: what.into(), name: name.into(), shown: None };
        let v = ["Normal", "Deep", "Robot"].map(String::from);
        let now = read(1 << 16 | 2 << 4 | 2 << 1 | 1); // robot, muted, recording
        assert_eq!((face(&k("mute", ""), now, &v), face(&k("record", ""), now, &v)), ((1, "".into()), (1, "".into())));
        assert_eq!((face(&k("voice", "Robot"), now, &v).0, face(&k("voice", "Deep"), now, &v).0), (1, 0));
        assert_eq!((read(0), face(&k("mute", ""), None, &v)), (None, (0, "Off".into())));
        assert_eq!(face(&k("mute", ""), read(1 << 16 | 8), &v), (0, "Real mic".into()));
    }
    /// Plays the part of the deck program. The commands are made up, so the MicRouting on this PC is left alone.
    #[test]
    fn it_speaks_with_a_deck() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (ws, _) = client(format!("ws://127.0.0.1:{port}"), TcpStream::connect(("127.0.0.1", port)).unwrap()).unwrap();
            run(ws, json!({ "event": "registerPlugin", "uuid": "x.sdPlugin" }), |a| match a { ["--voice", "--list"] => Some(r#"{"voice":["Normal","Robot"],"preset":["Gaming"],"sound":[]}"#.into()), ["--mute"] => Some("Muted".into()), ["--preset", "Gaming night"] => Some("".into()), _ => None }, || read(1 << 16 | 1 << 4 | 2 << 1))
        });
        let mut ws = tungstenite::accept(l.accept().unwrap().0).unwrap();
        ws.get_ref().set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut hear = |say: Option<Value>, event: &str| -> Value {
            if let Some(v) = say { ws.send(Message::text(v.to_string())).unwrap(); }
            loop { let v: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap(); if v["event"] == event { return v; } }
        };
        let key = |event: &str, what: &str, name: &str| Some(json!({ "event": event, "action": format!("com.kamikazi951.microuting.{what}"), "context": what, "payload": { "settings": { "name": name } } }));
        assert_eq!(hear(None, "registerPlugin")["uuid"], "x.sdPlugin");
        assert_eq!(hear(key("willAppear", "mute", ""), "setState"), json!({ "event": "setState", "context": "mute", "payload": { "state": 1 } }));
        assert_eq!(hear(key("willAppear", "preset", "Gaming night"), "setTitle")["payload"]["title"], ""); // the mute key's
        assert_eq!(hear(None, "setTitle")["payload"]["title"], "Gaming night");
        // A press that works says nothing; one that does not shows an alert on that key.
        ws.send(Message::text(key("keyDown", "mute", "").unwrap().to_string())).unwrap();
        // In a multi action that wants "not recording" nothing may run: that is true already. (The command would fail here and say so.)
        ws.send(Message::text(json!({ "event": "keyDown", "action": "x.record", "context": "wanted", "payload": { "settings": {}, "userDesiredState": 0 } }).to_string())).unwrap();
        let mut hear = |say: Option<Value>, event: &str| -> Value {
            if let Some(v) = say { ws.send(Message::text(v.to_string())).unwrap(); }
            loop { let v: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap(); if v["event"] == event { return v; } }
        };
        assert_eq!(hear(key("keyDown", "sound", "gone"), "showAlert")["context"], "sound");
        assert_eq!(hear(key("keyDown", "sound", ""), "showAlert")["context"], "sound");
        assert_eq!(hear(key("willAppear", "voice", "Robot"), "setState")["context"], "voice");
        assert_eq!(hear(None, "setState")["payload"]["state"], 1); // once the names of the voices are known
        assert_eq!(hear(key("sendToPlugin", "preset", ""), "sendToPropertyInspector")["payload"]["preset"][0], "Gaming");
    }
}
