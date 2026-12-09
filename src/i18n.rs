//! The text Duopane shows, looked up by key from `lang/*.ftl` (Project Fluent).
//!
//! English (`lang/en.ftl`) is built in and is the fallback for anything a
//! translation leaves out, so a half-done translation still works. A file
//! `~/.config/duopane/lang/<code>.ftl` overrides single lines of the built-in
//! text for that language, so wording can be changed without rebuilding.
//!
//! Use `tr("key")` for plain text and `tr!("key", name = value, ...)` for text
//! with values; numbers given as values pick the right plural form.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};
use unic_langid::LanguageIdentifier;

/// The translations that come with Duopane: (code, name in that language, text).
pub const BUILT_IN: &[(&str, &str, &str)] = &[
    ("en", "English", include_str!("../lang/en.ftl")),
    ("sv", "Svenska", include_str!("../lang/sv.ftl")),
];

type Bundle = FluentBundle<FluentResource>;

/// Bundles in the order they're asked: the chosen language's own text first, English last.
static TEXTS: LazyLock<RwLock<Vec<Bundle>>> = LazyLock::new(|| RwLock::new(bundles("en", None)));

fn bundle(code: &str, text: &str) -> Option<Bundle> {
    let id: LanguageIdentifier = code.parse().ok()?;
    let res = match FluentResource::try_new(text.to_string()) {
        Ok(r) => r,
        // Keep what did parse: one broken line shouldn't lose the rest.
        Err((r, errors)) => {
            eprintln!("duopane: mistakes in the {code} text: {errors:?}");
            r
        }
    };
    let mut b = FluentBundle::new_concurrent(vec![id]);
    // The invisible direction marks Fluent puts around values show up as boxes in egui.
    b.set_use_isolating(false);
    let _ = b.add_resource(res);
    Some(b)
}

fn user_file(code: &str, dir: Option<&PathBuf>) -> Option<String> {
    std::fs::read_to_string(dir?.join(format!("{code}.ftl"))).ok()
}

fn bundles(code: &str, user_dir: Option<&PathBuf>) -> Vec<Bundle> {
    let mut codes = vec![code];
    if code != "en" {
        codes.push("en");
    }
    let mut out = Vec::new();
    for c in codes {
        if let Some(b) = user_file(c, user_dir).and_then(|t| bundle(c, &t)) {
            out.push(b);
        }
        if let Some((_, _, text)) = BUILT_IN.iter().find(|(k, _, _)| *k == c) {
            out.extend(bundle(c, text));
        }
    }
    out
}

/// The language the system asks for (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`), as a short code like "sv".
pub fn system_language() -> String {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find_map(|v| language_of(&v)).unwrap_or_else(|| "en".into())
}

/// "sv_SE.UTF-8" → "sv"; "C" and "POSIX" mean no language in particular.
fn language_of(setting: &str) -> Option<String> {
    let first = setting.split(':').next()?;
    let code = first.split(['_', '.', '@', '-']).next()?.to_lowercase();
    (!code.is_empty() && code != "c" && code != "posix").then_some(code)
}

/// Switches the language: a code like "sv", or empty for the system's.
pub fn set_language(code: &str) {
    let code = if code.is_empty() { system_language() } else { code.to_string() };
    let dir = crate::settings::Settings::file().parent().map(|d| d.join("lang"));
    *TEXTS.write().unwrap_or_else(|e| e.into_inner()) = bundles(&code, dir.as_ref());
}

/// The text for `key`, with `args` filled in. A missing key shows as the key itself.
pub fn lookup(key: &str, args: Option<&FluentArgs>) -> String {
    let texts = TEXTS.read().unwrap_or_else(|e| e.into_inner());
    for b in texts.iter() {
        if let Some(pattern) = b.get_message(key).and_then(|m| m.value()) {
            let mut errors = Vec::new();
            let s = b.format_pattern(pattern, args, &mut errors).into_owned();
            if cfg!(debug_assertions) && !errors.is_empty() {
                eprintln!("duopane: text {key}: {errors:?}");
            }
            return s;
        }
    }
    key.to_string()
}

/// Plain text by key.
pub fn tr(key: &str) -> String {
    lookup(key, None)
}

/// Text by key with values: `tr!("couldnt-open", name = file)`.
macro_rules! tr {
    ($key:expr) => { $crate::i18n::tr($key) };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = fluent_bundle::FluentArgs::new();
        $( args.set(stringify!($name), $crate::i18n::Value::from($value).0); )+
        $crate::i18n::lookup($key, Some(&args))
    }};
}

/// What a value in `tr!` can be: text (anything shown as is) or a number (which picks plurals).
pub struct Value(pub fluent_bundle::FluentValue<'static>);

macro_rules! numbers {
    ($($t:ty),*) => { $( impl From<$t> for Value { fn from(n: $t) -> Self { Value(fluent_bundle::FluentValue::from(n)) } } )* };
}
numbers!(usize, u64, u32, i64, i32, f64);

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value(s.into())
    }
}
impl From<&String> for Value {
    fn from(s: &String) -> Self {
        Value(s.clone().into())
    }
}
impl From<&&str> for Value {
    fn from(s: &&str) -> Self {
        Value(s.to_string().into())
    }
}
impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value(s.to_string().into())
    }
}
impl From<std::borrow::Cow<'_, str>> for Value {
    fn from(s: std::borrow::Cow<'_, str>) -> Self {
        Value(s.into_owned().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashMap};

    /// Every key and its values (`$name`) in an .ftl file.
    fn keys(text: &str) -> HashMap<String, BTreeSet<String>> {
        let res = FluentResource::try_new(text.to_string()).unwrap_or_else(|(_, e)| panic!("the text doesn't parse: {e:?}"));
        let mut out = HashMap::new();
        for entry in res.entries() {
            if let fluent_syntax::ast::Entry::Message(m) = entry {
                let src = format!("{m:?}");
                let vars = src.match_indices("VariableReference { id: Identifier { name: \"").map(|(i, pat)| {
                    let rest = &src[i + pat.len()..];
                    rest[..rest.find('"').unwrap()].to_string()
                });
                out.insert(m.id.name.to_string(), vars.collect());
            }
        }
        out
    }

    /// Every source file, in subfolders too.
    fn source_files() -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from("src")];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).unwrap() {
                let path = f.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        assert!(out.iter().any(|p| p.ends_with("actions/files.rs")), "subfolders are read");
        out
    }

    /// Keys used in the code: `tr("…")` and `tr!("…"`, with the values passed to `tr!`.
    fn used() -> Vec<(String, String, BTreeSet<String>)> {
        let named = regex::Regex::new(r"^\s*(\w+)\s*=[^=]").unwrap();
        let mut out = Vec::new();
        for path in source_files() {
            // This file only shows how the calls look.
            if path.ends_with("i18n.rs") {
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap();
            for pat in ["tr(\"", "tr!(\""] {
                for (i, _) in code.match_indices(pat) {
                    if code[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = &code[i + pat.len()..];
                    let key = rest[..rest.find('"').unwrap()].to_string();
                    let mut args = BTreeSet::new();
                    if pat == "tr!(\"" {
                        // The call's own arguments: split at the commas outside brackets.
                        let (mut depth, mut part) = (1, String::new());
                        let mut parts = Vec::new();
                        for c in rest.chars() {
                            match c {
                                '(' | '[' | '{' => depth += 1,
                                ')' | ']' | '}' => depth -= 1,
                                _ => {}
                            }
                            if depth == 0 || (c == ',' && depth == 1) {
                                parts.push(std::mem::take(&mut part));
                                if depth == 0 { break }
                            } else {
                                part.push(c);
                            }
                        }
                        args.extend(parts.iter().skip(1).filter_map(|p| named.captures(p).map(|c| c[1].to_string())));
                    }
                    out.push((path.display().to_string(), key, args));
                }
            }
        }
        out
    }

    #[test]
    fn every_key_in_the_code_is_in_the_english_text() {
        let en = keys(BUILT_IN[0].2);
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        for (file, key, args) in used() {
            seen.insert(key.clone());
            match en.get(&key) {
                None => problems.push(format!("{file}: \"{key}\" isn't in lang/en.ftl")),
                Some(vars) => {
                    for v in vars.difference(&args) {
                        problems.push(format!("{file}: \"{key}\" needs a value for ${v}"));
                    }
                    for a in args.difference(vars) {
                        problems.push(format!("{file}: \"{key}\" doesn't use the value {a}"));
                    }
                }
            }
        }
        // Command titles and the key bar's short names are looked up by the command's id.
        for c in crate::commands::builtin() {
            let k = format!("cmd-{}", c.id.replace('_', "-"));
            if !en.contains_key(&k) {
                problems.push(format!("src/commands.rs: the command {} has no title: add {k} to lang/en.ftl", c.id));
            }
            seen.insert(k);
            seen.insert(format!("keybar-{}", c.id.replace('_', "-")));
        }
        // Keys kept in tables (like the conflict buttons) are used through `tr(label)`.
        let all_code: String = source_files().iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        for k in en.keys() {
            if !seen.contains(k) && !all_code.contains(&format!("\"{k}\"")) {
                problems.push(format!("lang/en.ftl: \"{k}\" isn't used anywhere"));
            }
        }
        problems.sort();
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }

    /// A translation can leave keys out, but not have ones English doesn't, or other values.
    #[test]
    fn translations_match_the_english_text() {
        let en = keys(BUILT_IN[0].2);
        for (code, _, text) in &BUILT_IN[1..] {
            for (k, vars) in keys(text) {
                match en.get(&k) {
                    None => panic!("lang/{code}.ftl: \"{k}\" isn't in English"),
                    Some(v) => assert!(vars.is_subset(v), "lang/{code}.ftl: \"{k}\" uses values English doesn't give"),
                }
            }
        }
    }

    #[test]
    fn values_and_plurals() {
        assert_eq!(tr!("stack-items", count = 1usize), "1 item");
        assert_eq!(tr!("stack-items", count = 3usize), "3 items");
    }

    /// A file of the user's own changes only the lines it has; a language
    /// Duopane doesn't have falls back to English.
    #[test]
    fn the_users_own_wording() {
        let dir = std::env::temp_dir().join(format!("duopane-lang-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("en.ftl"), "stack-title = Pile\n").unwrap();
        std::fs::write(dir.join("xx.ftl"), "stack-clear = Töm\n").unwrap();
        let text = |b: &[Bundle], key: &str| {
            b.iter().find_map(|b| b.get_message(key).and_then(|m| m.value()).map(|p| b.format_pattern(p, None, &mut vec![]).into_owned()))
        };
        let en = bundles("en", Some(&dir));
        assert_eq!(text(&en, "stack-title").as_deref(), Some("Pile"));
        assert_eq!(text(&en, "stack-clear").as_deref(), Some("Clear"));
        let xx = bundles("xx", Some(&dir));
        assert_eq!(text(&xx, "stack-clear").as_deref(), Some("Töm"));
        assert_eq!(text(&xx, "stack-title").as_deref(), Some("Pile"), "then the user's English");
        assert_eq!(text(&xx, "cancel").as_deref(), Some("Cancel"), "then the built-in English");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swedish_plurals() {
        let sv = bundles("sv", None);
        let say = |n: usize| {
            let mut args = FluentArgs::new();
            args.set("count", n);
            let m = sv[0].get_message("count-files").unwrap();
            sv[0].format_pattern(m.value().unwrap(), Some(&args), &mut vec![]).into_owned()
        };
        assert_eq!((say(1), say(2)), ("1 fil".to_string(), "2 filer".to_string()));
    }

    #[test]
    fn the_system_language() {
        assert_eq!(language_of("sv_SE.UTF-8").as_deref(), Some("sv"));
        assert_eq!(language_of("de:en").as_deref(), Some("de"));
        assert_eq!(language_of("C.UTF-8"), None);
        assert_eq!(language_of(""), None);
    }
}
