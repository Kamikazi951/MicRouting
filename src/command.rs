//! `MicRouting.exe --mute`: one button on a Stream Deck, OpenDeck or a hotkey tool. It asks the copy that is
//! running, prints what is true now (OpenDeck can show that on the key) and ends. Nothing extra stays in memory.
use crate::{fx::{EFFECTS, Effect}, graph::Graph, tray::{self, Choice, State}};
use std::path::{Path, PathBuf};

/// Characters the Windows command line would not pass on as they are.
pub const ODD: [char; 9] = ['&', '<', '>', '^', '|', '%', '"', '(', ')'];

/// The program's own path and what follows it. Quotes only when needed, because `cmd /C` drops some of them.
pub fn line(args: &str) -> String {
    let exe = std::env::current_exe().unwrap_or_default().display().to_string();
    if exe.contains(' ') { format!("\"{exe}\" {args}") } else { format!("{exe} {args}") }
}
pub fn sound_name(p: &Path) -> String { p.file_stem().unwrap_or_default().to_string_lossy().into() }

/// A name as a number a window message can carry. Spaces and capitals do not count: the command line loses the first, people the second.
pub fn key(name: &str) -> usize {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().hash(&mut h);
    h.finish() as usize
}
/// The names a deck can use for these files: with the ending only where two files share a name.
pub fn sound_names(files: &[PathBuf]) -> Vec<String> {
    let keys: Vec<usize> = files.iter().map(|p| key(&sound_name(p))).collect();
    files.iter().zip(&keys).map(|(p, k)| if keys.iter().filter(|x| *x == k).count() > 1 { file_name(p) } else { sound_name(p) }).collect()
}
pub fn find_sound(files: &[PathBuf], k: usize) -> Option<&PathBuf> { files.iter().find(|p| key(&file_name(p)) == k).or(files.iter().find(|p| key(&sound_name(p)) == k)) }
fn file_name(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().into() }

/// Every name a deck button can use. Only reads the saved file, so it also works while MicRouting is off.
fn list(saved: &[u8]) -> serde_json::Value {
    let g: Graph = serde_json::from_slice(saved).unwrap_or_default();
    serde_json::json!({ "preset": g.presets.iter().map(|p| &p.name).collect::<Vec<_>>(), "voice": EFFECTS.map(|e| format!("{e:?}")), "sound": g.board().map_or(vec![], |b| sound_names(&crate::soundboard::list(Path::new(b.1)))) })
}

type Say = Box<dyn Fn(&State) -> String>;
/// What the command asks for, and how to say what is true after it. Names are looked up by the running copy, which knows best.
fn read(args: &[String]) -> Option<Result<(Choice, usize, Say), String>> {
    let name = args.get(1..).unwrap_or_default().join(" ");
    let k = key(&name);
    Some(Ok(match args.first()?.as_str() {
        "--mute" => (Choice::Mute, 0, Box::new(|s| if s.real_mic { "Real mic in use" } else { match s.muted { Some(true) => "Muted", Some(false) => "Mic on", None => "No mic" } }.into())),
        "--record" => (Choice::Record, 0, Box::new(|s| if s.recording { "Recording" } else { "Not recording" }.into())),
        "--save-last" => (Choice::SaveLast, 0, Box::new(|_| "Saved".into())),
        "--stop-sounds" => (Choice::StopSounds, 0, Box::new(|_| "Stopped".into())),
        "--preset" => (Choice::Preset, k, Box::new(move |_| name.clone())),
        "--voice" => match EFFECTS.iter().position(|e| key(&format!("{e:?}")) == k) { Some(i) => (Choice::Voice, i, Box::new(|s| format!("{:?}", s.effect))), None => return Some(Err(format!("No voice {name}"))) },
        "--sound" => (Choice::Sound, k, Box::new(move |_| name.clone())),
        _ => return None,
    }))
}
/// The same words from a hotkey.
pub fn does(line: &str) -> Option<(Choice, usize)> { read(&line.split(' ').map(String::from).collect::<Vec<_>>())?.ok().map(|(c, i, _)| (c, i)) }
/// None when the program was not started as a command.
pub fn run(settings: &Path) -> Option<i32> {
    use std::io::Write;
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Versions before 0.5.0 refuse these words; at one they do not know they would open their window.
    if args == ["--voice", "--list"] { let _ = writeln!(std::io::stdout(), "{}", list(&std::fs::read(settings).unwrap_or_default())); return Some(0); }
    let (code, says) = match read(&args)? {
        Err(why) => (1, why),
        Ok((choice, i, say)) => match tray::ask(choice, i) {
            Ok(s) => (0, say(&s)),
            Err(tray::No::Missing) => (1, format!("No {} {}", args[0].trim_start_matches('-'), args[1..].join(" "))),
            Err(tray::No::Off) => (1, "MicRouting is off".into()),
            Err(tray::No::Busy) => (1, "Busy, try again".into()),
        },
    };
    let _ = writeln!(std::io::stdout(), "{says}"); // no console, no pipe: nobody reads it, and that is fine
    Some(code)
}
/// Pressing the button of a voice that is already on goes back to normal.
pub fn next_voice(now: Effect, i: usize) -> Effect { EFFECTS.get(i).copied().filter(|e| *e != now).unwrap_or_default() }

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(s: &str) -> Option<Result<(usize, usize), String>> { read(&s.split(' ').map(String::from).collect::<Vec<_>>()).map(|r| r.map(|(c, i, _)| (c as usize, i))) }
    #[test]
    fn commands_are_understood_and_mistakes_are_named() {
        assert_eq!(ask("--mute"), Some(Ok((Choice::Mute as usize, 0))));
        assert_eq!(ask("--preset music NIGHT"), Some(Ok((Choice::Preset as usize, key("Music  night ")))));
        assert_ne!(key("Music night"), key("Musicnight"));
        assert_eq!(ask("--voice x"), Some(Err("No voice x".into())));
        assert_eq!(ask("--voice robot").unwrap().unwrap().0, Choice::Voice as usize);
        assert_eq!((ask("--hidden"), ask("")), (None, None));
        assert_eq!(does("--preset Music night"), Some((Choice::Preset, key("music night"))));
        assert_eq!((list(b"broken")["voice"][0].as_str(), list(br#"{"presets":[{"name":"A b","sources":[],"wires":[],"clean":{},"effect":"Normal"}]}"#)["preset"][0].as_str()), (Some("Normal"), Some("A b")));
        assert_eq!((next_voice(Effect::Normal, 1), next_voice(EFFECTS[1], 1)), (EFFECTS[1], Effect::Normal));
    }
    #[test]
    fn two_sounds_with_one_name_can_both_be_played() {
        let f: Vec<PathBuf> = ["C:/s/air  horn.mp3", "C:/s/boom.mp3", "C:/s/Boom.wav"].map(PathBuf::from).into();
        let names = sound_names(&f);
        assert_eq!(names, ["air  horn", "boom.mp3", "Boom.wav"]);
        for (n, p) in names.iter().zip(&f) { assert_eq!(find_sound(&f, key(n)), Some(p)); }
        assert_eq!((find_sound(&f, key("boom")), find_sound(&f, key("x"))), (Some(&f[1]), None));
    }
}
