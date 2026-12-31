//! MicRouting's buttons for Stream Deck and OpenDeck. The deck program starts this and talks to it over a local
//! socket; a press runs the same command anyone can type, and what is true now is asked from MicRouting's own window.
#![cfg_attr(not(test), windows_subsystem = "windows")]
use data_encoding::BASE64;
use serde_json::{Value, json};
use std::{collections::HashMap, fs, net::TcpStream, os::windows::process::CommandExt, path::{Path, PathBuf}, process::Command, sync::mpsc, time::Duration};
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
struct Now { recording: bool, muted: bool, real_mic: bool, voice: usize, /** Friends do not hear the user, a program does. */ private: bool, /** The one in use, counted from 1. */ preset: usize }
fn read(bits: usize) -> Option<Now> { (bits >> 16 & 1 != 0).then_some(Now { recording: bits & 1 != 0, muted: bits >> 1 & 3 == 2, real_mic: bits & 8 != 0, voice: bits >> 4 & 15, private: bits >> 17 & 1 != 0, preset: bits >> 18 }) }
fn look() -> Option<Now> {
    let class: Vec<u16> = "MicRoutingTray\0".encode_utf16().collect();
    let mut bits = 0;
    // SAFETY: the name is null-terminated, the result is a local, and the call gives up after 200 ms.
    unsafe { let h = FindWindowW(class.as_ptr(), std::ptr::null()); if h == 0 || SendMessageTimeoutW(h, LOOK, 0, 0, 2, 200, &mut bits) == 0 { return None; } }
    read(bits)
}
/// Runs MicRouting's own command; gives what it printed, or none when it did not work.
fn ask(args: &[&str]) -> Option<String> {
    let exe = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Programs\MicRouting\MicRouting.exe");
    let out = Command::new(exe).args(args).creation_flags(0x0800_0000).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The pictures a preset can have in MicRouting (src/ui/presets.rs); it shows the first for a name it does not know.
const ICONS: [&str; 20] = ["game", "headset", "music", "mic", "call", "friends", "live", "video", "film", "party", "night", "coffee", "work", "study", "home", "robot", "ghost", "bolt", "star", "heart"];
/// Name and picture of each preset, in MicRouting's order. None when the file cannot be read now.
fn presets(saved: &Path) -> Option<Vec<(String, &'static str)>> {
    let v: Value = serde_json::from_slice(&fs::read(saved).ok()?).ok()?;
    Some(v["presets"].as_array().map_or(vec![], |l| l.iter().map(|p| (p["name"].as_str().unwrap_or_default().into(), ICONS.into_iter().find(|i| p["icon"] == *i).unwrap_or(ICONS[0]))).collect()))
}
fn image(name: &str) -> PathBuf { std::env::current_exe().unwrap_or_default().with_file_name("imgs").join(format!("{name}.png")) }

/// As MicRouting compares names: spaces and capitals do not count.
fn plain(name: &str) -> String { name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }
type Face = (usize, String, Option<String>);
struct Key { what: String, name: String, /** The user's own picture stays: OpenDeck would lose it for ours. */ own: bool, shown: Option<Face> }
/// The state and the text for a key, and its picture where the state alone does not tell: empty for the one in the manifest.
fn face(k: &Key, now: Option<Now>, voices: &[String], presets: &[(String, &str)]) -> Face {
    let off = if now.is_none() { "Off" } else { "" };
    let lit = |on: bool| if on { "-on" } else { "" };
    let mut f = match k.what.as_str() {
        "mute" => {
            // Muted keeps its red picture, or a press would change nothing on the key.
            let (text, picture) = if now.is_some_and(|n| n.real_mic) { ("Real mic", if now.is_some_and(|n| n.muted) { "" } else { "real-mic" }) } else if now.is_some_and(|n| n.private) { ("Private", "private") } else { (off, "") };
            (now.is_some_and(|n| n.muted) as usize, text.into(), Some(picture.into()))
        }
        "record" => (now.is_some_and(|n| n.recording) as usize, off.into(), None),
        "voice" => {
            let on = now.is_some_and(|n| voices.get(n.voice).is_some_and(|v| *v == k.name));
            (on as usize, k.name.clone(), Some(if k.name.is_empty() { String::new() } else { format!("v-{}{}", k.name.to_lowercase(), lit(on)) }))
        }
        "preset" => (0, k.name.clone(), Some(presets.iter().position(|p| plain(&p.0) == plain(&k.name)).map_or(String::new(), |i| format!("p-{}{}", presets[i].1, lit(now.is_some_and(|n| n.preset == i + 1)))))),
        _ => (0, k.name.clone(), None),
    };
    if k.own { f.2 = None; }
    f
}
type Ask = fn(&[&str]) -> Option<String>;
/// Until the deck program closes the line.
fn run(mut ws: WebSocket<TcpStream>, hello: Value, ask: Ask, look: fn() -> Option<Now>, saved: &Path) -> tungstenite::Result<()> {
    ws.send(Message::text(hello.to_string()))?;
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(250)))?;
    let (mut keys, mut voices): (HashMap<String, Key>, Vec<String>) = Default::default();
    let (mut list, mut read_at) = (vec![], None);
    let (tx, done) = mpsc::channel::<Value>();
    // A command can take seconds when MicRouting is busy; the other keys must go on meanwhile.
    let start = |args: Vec<String>, then: Box<dyn FnOnce(Option<String>) -> Option<Value> + Send>| { let tx = tx.clone(); std::thread::spawn(move || { if let Some(v) = then(ask(&args.iter().map(String::as_str).collect::<Vec<_>>())) { let _ = tx.send(v); } }); };
    // Presses run one after the other, or a step of a multi action would look before the step in front of it is done.
    let (press, presses) = mpsc::channel::<(Key, String, Option<u64>, Vec<String>)>();
    let failed = tx.clone();
    std::thread::spawn(move || for (k, context, want, voices) in presses {
        if want.is_some() && look().is_some_and(|n| Some(face(&k, Some(n), &voices, &[]).0 as u64) == want) { continue; }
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
                        keys.insert(context, Key { what, name: m["payload"]["settings"]["name"].as_str().unwrap_or_default().into(), own: m["payload"]["settings"]["own"] == true, shown: None });
                    }
                    "willDisappear" => { keys.remove(&context); }
                    "keyDown" => {
                        let name = m["payload"]["settings"]["name"].as_str().unwrap_or_default().to_string();
                        if name.is_empty() && matches!(what.as_str(), "preset" | "voice" | "sound") { ws.send(Message::text(json!({ "event": "showAlert", "context": context }).to_string()))?; continue; }
                        // In a multi action the user chose what must be true after it. A voice there always means "on".
                        let want = match what.as_str() { "voice" => (m["payload"]["isInMultiAction"] == true).then_some(1), "mute" | "record" => m["payload"]["userDesiredState"].as_u64(), _ => None };
                        let _ = press.send((Key { what, name, own: false, shown: None }, context, want, voices.clone()));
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
        // A preset can get another name or picture at any time.
        let changed = fs::metadata(saved).and_then(|m| m.modified()).ok();
        if changed != read_at && let Some(l) = presets(saved) { (list, read_at) = (l, changed); }
        let now = look();
        for (context, k) in &mut keys {
            let new = face(k, now, &voices, &list);
            if k.shown.as_ref() == Some(&new) { continue; }
            let picture = new.2.as_ref().map(|p| ("setImage", fs::read(image(p)).map_or(json!({}), |b| json!({ "image": format!("data:image/png;base64,{}", BASE64.encode(&b)) }))));
            for (event, payload) in [("setState", json!({ "state": new.0 })), ("setTitle", json!({ "title": new.1 }))].into_iter().chain(picture) { ws.send(Message::text(json!({ "event": event, "context": context, "payload": payload }).to_string()))?; }
            k.shown = Some(new);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let (port, hello) = (arg("-port"), json!({ "event": arg("-registerEvent"), "uuid": arg("-pluginUUID") }));
    let Ok(line) = TcpStream::connect(format!("127.0.0.1:{port}")) else { return };
    if let Ok((ws, _)) = client(format!("ws://127.0.0.1:{port}"), line) { let _ = run(ws, hello, ask, look, &PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"MicRouting\settings.json")); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn a_key_shows_what_is_true() {
        let k = |what: &str, name: &str| Key { what: what.into(), name: name.into(), own: false, shown: None };
        let v = ["Normal", "Deep", "Robot"].map(String::from);
        let p = [("Gaming".to_string(), "game"), ("Quiet".into(), "night")];
        let see = |what: &str, name: &str, now| { let f = face(&k(what, name), now, &v, &p); (f.0, f.1, f.2.unwrap_or("-".into())) };
        let is = |state: usize, text: &str, picture: &str| (state, text.to_string(), picture.to_string());
        let now = read(2 << 18 | 1 << 16 | 2 << 4 | 2 << 1 | 1); // the second preset, robot, muted, recording
        assert_eq!((see("mute", "", now), see("record", "", now), see("sound", "Boom", now)), (is(1, "", ""), is(1, "", "-"), is(0, "Boom", "-")));
        assert_eq!((see("voice", "Robot", now), see("voice", "Deep", now)), (is(1, "Robot", "v-robot-on"), is(0, "Deep", "v-deep")));
        assert_eq!((see("preset", "Quiet", now), see("preset", "Gaming", now), see("preset", "Gone", now)), (is(0, "Quiet", "p-night-on"), is(0, "Gaming", "p-game"), is(0, "Gone", "")));
        assert_eq!((read(0), see("mute", "", None), see("preset", "Quiet", None)), (None, is(0, "Off", ""), is(0, "Quiet", "p-night")));
        assert_eq!((see("mute", "", read(1 << 16 | 8)), see("mute", "", read(1 << 17 | 1 << 16))), (is(0, "Real mic", "real-mic"), is(0, "Private", "private")));
        assert_eq!((see("mute", "", read(1 << 16 | 8 | 2 << 1)), see("preset", " quiet", now).2, see("voice", "Normal", read(1 << 16))), (is(1, "Real mic", ""), "p-night-on".into(), is(1, "Normal", "v-normal-on")));
        assert_eq!(face(&Key { own: true, ..k("preset", "Quiet") }, now, &v, &p).2, None);
    }
    /// Every icon of MicRouting has its two pictures here, and a preset saved by any version is understood.
    #[test]
    fn it_has_the_icons_of_the_app() {
        let app = fs::read_to_string("../src/ui/presets.rs").unwrap();
        let theirs: Vec<&str> = app.split("const ICONS").nth(1).unwrap().split("];").next().unwrap().split("(\"").skip(1).map(|s| s.split('"').next().unwrap()).collect();
        assert_eq!(theirs, ICONS);
        let voices = fs::read_to_string("../src/fx.rs").unwrap().split("EFFECTS: [Effect;").nth(1).unwrap().split("];").next().unwrap().split("Effect::").skip(1).map(|s| s.trim_end_matches([',', ' ']).to_lowercase()).collect::<Vec<_>>();
        for n in ICONS.iter().map(|i| format!("p-{i}")).chain(voices.iter().map(|v| format!("v-{v}"))).flat_map(|n| [format!("{n}-on"), n]).chain(["private".into(), "real-mic".into()]) { assert!(Path::new(&format!("plugin/imgs/{n}.png")).exists(), "{n}"); }
        let f = std::env::temp_dir().join(format!("microuting-deck-{}.json", std::process::id()));
        fs::write(&f, r#"{"presets":[{"name":"A","icon":"star"},{"name":"B"},{"name":"C","icon":"newer"}]}"#).unwrap();
        assert_eq!(presets(&f).unwrap(), [("A".to_string(), "star"), ("B".into(), "game"), ("C".into(), "game")]);
        fs::write(&f, "{").unwrap();
        assert_eq!(presets(&f), None);
        fs::remove_file(f).unwrap();
    }
    /// Plays the part of the deck program. The commands are made up, so the MicRouting on this PC is left alone.
    #[test]
    fn it_speaks_with_a_deck() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (ws, _) = client(format!("ws://127.0.0.1:{port}"), TcpStream::connect(("127.0.0.1", port)).unwrap()).unwrap();
            run(ws, json!({ "event": "registerPlugin", "uuid": "x.sdPlugin" }), |a| match a { ["--voice", "--list"] => Some(r#"{"voice":["Normal","Robot"],"preset":["Gaming"],"sound":[]}"#.into()), ["--mute"] => Some("Muted".into()), ["--preset", "Gaming night"] => Some("".into()), _ => None }, || read(1 << 16 | 1 << 4 | 2 << 1), Path::new("none"))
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
        assert_eq!(hear(None, "setImage"), json!({ "event": "setImage", "context": "preset", "payload": {} })); // not a preset of the file: the picture of the manifest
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
