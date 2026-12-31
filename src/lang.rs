//! The words on screen in the user's language. Every sentence is written in English in the code; `assets/lang/en.txt`
//! lists them, and each other file has the same sentence on the same line. Another language is one more file and one
//! more line in `LANGS`.
use std::{collections::HashMap, fmt::Display, sync::{RwLock, atomic::{AtomicUsize, Ordering::Relaxed}}};

/// Its code, its own name, the number Windows gives it, and its sentences.
pub const LANGS: [(&str, &str, u16, &str); 12] = [
    ("en", "English", 0x09, EN),
    ("ar", "العربية", 0x01, include_str!("../assets/lang/ar.txt")),
    ("fr", "Français", 0x0c, include_str!("../assets/lang/fr.txt")),
    ("es", "Español", 0x0a, include_str!("../assets/lang/es.txt")),
    ("pt", "Português", 0x16, include_str!("../assets/lang/pt.txt")),
    ("de", "Deutsch", 0x07, include_str!("../assets/lang/de.txt")),
    ("it", "Italiano", 0x10, include_str!("../assets/lang/it.txt")),
    ("tr", "Türkçe", 0x1f, include_str!("../assets/lang/tr.txt")),
    ("ru", "Русский", 0x19, include_str!("../assets/lang/ru.txt")),
    ("zh", "中文", 0x04, include_str!("../assets/lang/zh.txt")),
    ("ja", "日本語", 0x11, include_str!("../assets/lang/ja.txt")),
    ("ko", "한국어", 0x12, include_str!("../assets/lang/ko.txt")),
];
const EN: &str = include_str!("../assets/lang/en.txt");
static WORDS: RwLock<Option<HashMap<&'static str, &'static str>>> = RwLock::new(None);
static NOW: AtomicUsize = AtomicUsize::new(0);

/// The code of the language in use when the user chose `code`; nothing chosen means the language of Windows.
pub fn code(code: &str) -> &'static str {
    // SAFETY: takes nothing and gives a number.
    let windows = || unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff;
    LANGS.iter().find(|l| l.0 == code).or_else(|| { let n = windows(); LANGS.iter().find(|l| l.2 == n) }).map_or("en", |l| l.0)
}
pub fn set(chosen: &str) {
    let now = LANGS.iter().position(|l| l.0 == code(chosen)).unwrap_or(0);
    *WORDS.write().unwrap() = (now > 0).then(|| EN.lines().zip(LANGS[now].3.lines()).collect());
    NOW.store(now, Relaxed);
}
/// Is it written from right to left?
pub fn rtl() -> bool { code_now() == "ar" }
pub fn code_now() -> &'static str { LANGS[NOW.load(Relaxed)].0 }
/// The sentence in the user's language, or as it is when nobody translated it.
pub fn t(s: &str) -> &str { WORDS.read().unwrap().as_ref().and_then(|w| w.get(s).copied()).unwrap_or(s) }
/// `t` with each `{}` filled in, in order; `{2}` takes the second one, for languages with another word order. An icon in
/// front is not part of the sentence.
pub fn fill(s: &str, with: &[&dyn Display]) -> String {
    let (icon, s, with) = match s.strip_prefix("{}  ") { Some(rest) => (format!("{}  ", with[0]), t(rest), &with[1..]), None => (String::new(), t(s), with) };
    let (mut out, mut next) = (icon, 0);
    let mut parts = s.split('{');
    out += parts.next().unwrap_or("");
    for p in parts {
        let (n, rest) = p.split_once('}').unwrap_or(("", p));
        let i = n.parse::<usize>().map_or_else(|_| { next += 1; next - 1 }, |n| n - 1);
        if let Some(w) = with.get(i) { out += &w.to_string(); }
        out += rest;
    }
    out
}
/// `format!` for sentences people read.
#[macro_export]
macro_rules! tr { ($s:literal $(, $with:expr)* $(,)?) => { $crate::lang::fill($s, &[$(&$with as &dyn std::fmt::Display),*]) } }

#[cfg(test)]
mod tests {
    use super::*;
    fn holes(s: &str) -> usize { s.matches('{').count() }
    #[test]
    fn every_language_has_every_sentence() {
        let n = EN.lines().count();
        assert_eq!(EN.lines().collect::<std::collections::HashSet<_>>().len(), n, "a sentence is there twice");
        for l in &LANGS {
            assert_eq!(l.3.lines().count(), n, "{}", l.0);
            for (en, x) in EN.lines().zip(l.3.lines()) {
                assert!(!x.trim().is_empty() && holes(en) == holes(x), "{}: {en} = {x}", l.0);
                for (i, p) in x.split('{').skip(1).enumerate() { let n = p.split('}').next().unwrap(); assert!(n.is_empty() || n.parse::<usize>().is_ok_and(|n| n >= 1 && n <= holes(en)), "{}: hole {i} in {x}", l.0); }
            }
        }
    }
    /// A sentence in the code that is not in the list would stay English for everybody.
    #[test]
    fn every_sentence_in_the_code_is_in_the_list() {
        let known: std::collections::HashSet<_> = EN.lines().collect();
        let mut files: Vec<_> = ["src", "src/ui"].iter().flat_map(|d| std::fs::read_dir(d).unwrap()).map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "rs") && !p.ends_with("lang.rs")).collect();
        files.sort();
        let (mut missing, mut used) = (vec![], std::collections::HashSet::new());
        for f in files {
            let code = std::fs::read_to_string(&f).unwrap();
            for start in ["t(\"", "tr!(\""] {
                for (at, _) in code.match_indices(start) {
                    if start == "t(\"" && code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') { continue; }
                    let s = &code[at + start.len()..];
                    let end = s.char_indices().scan(false, |esc, (i, c)| { let stop = c == '"' && !*esc; *esc = c == '\\' && !*esc; Some((i, stop)) }).find(|x| x.1).unwrap().0;
                    let s = s[..end].replace("\\\"", "\"");
                    let s = s.strip_prefix("{}  ").unwrap_or(&s);
                    used.insert(s.to_string());
                    if !known.contains(s) { missing.push(s.to_string()); }
                }
            }
        }
        assert!(missing.is_empty(), "not in en.txt:\n{}", missing.join("\n"));
    }
    #[test]
    fn names_go_where_the_language_wants_them() {
        assert_eq!(fill("{}  {} and {}", &[&"*", &"a", &"b"]), "*  a and b");
        assert_eq!(fill("{2} before {1}", &[&"a", &"b"]), "b before a");
        assert_eq!(code("ar"), "ar");
    }
}
