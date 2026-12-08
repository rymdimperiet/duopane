//! Colour schemes as files. The built-in ones are the files in `themes/` (built
//! into the program); your own go in `~/.config/duopane/themes/`, one scheme
//! per `.json` file, and one named like a built-in replaces it.
//!
//! A scheme file has a `name`, whether it's `light`, and colours under the same
//! keys as `custom_colors` in the settings (see `theme.rs`), so lines can be
//! copied between the two. Any colour left out comes from Duopane Dark (or
//! Duopane Light, for a light scheme), so a few lines make a scheme.

use crate::theme::{parse_hex, Theme};
use eframe::egui::Color32;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The built-in schemes, in the order they're listed.
const BUILT_IN: &[(&str, &str)] = &[
    ("duopane-dark.json", include_str!("../themes/duopane-dark.json")),
    ("duopane-light.json", include_str!("../themes/duopane-light.json")),
    ("gruvbox-dark.json", include_str!("../themes/gruvbox-dark.json")),
    ("gruvbox-light.json", include_str!("../themes/gruvbox-light.json")),
    ("solarized-dark.json", include_str!("../themes/solarized-dark.json")),
    ("solarized-light.json", include_str!("../themes/solarized-light.json")),
    ("nord.json", include_str!("../themes/nord.json")),
    ("dracula.json", include_str!("../themes/dracula.json")),
    ("catppuccin-mocha.json", include_str!("../themes/catppuccin-mocha.json")),
    ("catppuccin-latte.json", include_str!("../themes/catppuccin-latte.json")),
    ("tokyo-night.json", include_str!("../themes/tokyo-night.json")),
    ("one-dark.json", include_str!("../themes/one-dark.json")),
    ("rose-pine.json", include_str!("../themes/rose-pine.json")),
    ("commander-blue.json", include_str!("../themes/commander-blue.json")),
    ("high-contrast.json", include_str!("../themes/high-contrast.json")),
];

/// The colour keys of a scheme (and of `custom_colors`), besides the kinds of
/// file (`Category::key`).
pub const KEYS: [&str; 14] = ["bg", "pane", "header", "border", "accent", "text", "dim", "folder", "symlink", "selected", "cursor", "cursor_inactive", "error", "ok"];
/// Keys a scheme may set but needn't: worked out from the others when left out.
pub const OPTIONAL_KEYS: [&str; 2] = ["cursor_text", "stripe"];

#[derive(Clone, Debug)]
pub struct Scheme {
    pub name: String,
    pub theme: Theme,
    /// Colours for the kinds of file, in `Category::ALL` order.
    pub files: [Color32; 8],
    /// Text on a bright cursor bar, and the striped rows' colour, when set.
    pub cursor_text: Option<Color32>,
    pub stripe: Option<Color32>,
    /// The file it came from, for your own schemes.
    pub file: Option<PathBuf>,
}

impl Scheme {
    /// The colour under a settings key (`bg`, `folder`, `picture`, …).
    pub fn get(&self, key: &str) -> Option<Color32> {
        let t = &self.theme;
        Some(match key {
            "bg" => t.bg,
            "pane" => t.pane,
            "header" => t.header,
            "border" => t.border,
            "accent" => t.accent,
            "text" => t.text,
            "dim" => t.dim,
            "folder" => t.folder,
            "symlink" => t.symlink,
            "selected" => t.selected,
            "cursor" => t.cursor,
            "cursor_inactive" => t.cursor_inactive,
            "error" => t.error,
            "ok" => t.ok,
            "cursor_text" => return self.cursor_text,
            "stripe" => return self.stripe,
            _ => {
                let i = crate::filetypes::Category::ALL.iter().position(|c| c.key() == key)?;
                self.files[i]
            }
        })
    }

    /// Sets the colour under a settings key; false for a key that isn't one.
    pub fn set(&mut self, key: &str, col: Color32) -> bool {
        let t = &mut self.theme;
        let slot = match key {
            "bg" => &mut t.bg,
            "pane" => &mut t.pane,
            "header" => &mut t.header,
            "border" => &mut t.border,
            "accent" => &mut t.accent,
            "text" => &mut t.text,
            "dim" => &mut t.dim,
            "folder" => &mut t.folder,
            "symlink" => &mut t.symlink,
            "selected" => &mut t.selected,
            "cursor" => &mut t.cursor,
            "cursor_inactive" => &mut t.cursor_inactive,
            "error" => &mut t.error,
            "ok" => &mut t.ok,
            "cursor_text" => {
                self.cursor_text = Some(col);
                return true;
            }
            "stripe" => {
                self.stripe = Some(col);
                return true;
            }
            _ => match crate::filetypes::Category::ALL.iter().position(|c| c.key() == key) {
                Some(i) => &mut self.files[i],
                None => return false,
            },
        };
        *slot = col;
        true
    }

    /// The scheme as a file: every colour written out.
    pub fn to_json(&self) -> String {
        let mut m = serde_json::Map::new();
        m.insert("name".into(), self.name.clone().into());
        m.insert("light".into(), self.theme.light.into());
        let file_keys = crate::filetypes::Category::ALL.map(|c| c.key());
        for key in KEYS.iter().chain(&file_keys).chain(&OPTIONAL_KEYS) {
            if let Some(c) = self.get(key) {
                m.insert(key.to_string(), hex_of(c).into());
            }
        }
        serde_json::to_string_pretty(&serde_json::Value::Object(m)).unwrap_or_default() + "\n"
    }
}

pub fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Reads a scheme file. `stem` names it when it doesn't name itself; `base`
/// gives the colours it leaves out (by whether it's light), None for the base
/// schemes themselves, which must have them all.
fn parse(text: &str, stem: &str, base: Option<&dyn Fn(bool) -> Scheme>) -> Result<Scheme, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or_else(|| tr!("scheme-not-object"))?;
    let colour = |key: &str| -> Result<Option<Color32>, String> {
        match obj.get(key) {
            None => Ok(None),
            Some(serde_json::Value::String(s)) => parse_hex(s).map(Some).ok_or_else(|| tr!("scheme-bad-colour", key = key, value = s.as_str())),
            Some(other) => Err(tr!("scheme-bad-colour", key = key, value = other.to_string())),
        }
    };
    let light = match obj.get("light") {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(other) => return Err(tr!("scheme-bad-light", value = other.to_string())),
        // Not said: a light background makes a light scheme.
        None => colour("bg")?.is_some_and(|c| crate::theme::luminance(c) > 0.5),
    };
    let name = match obj.get("name") {
        Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        None => stem.to_string(),
        Some(other) => return Err(tr!("scheme-bad-name", value = other.to_string())),
    };
    let mut s = match base {
        Some(base) => base(light),
        None => Scheme { name: String::new(), theme: crate::theme::BLANK, files: [Color32::BLACK; 8], cursor_text: None, stripe: None, file: None },
    };
    s.name = name;
    s.theme.light = light;
    s.cursor_text = None;
    s.stripe = None;
    s.file = None;
    for key in obj.keys() {
        if key == "name" || key == "light" {
            continue;
        }
        match colour(key)? {
            Some(c) if s.set(key, c) => {}
            _ => return Err(tr!("scheme-unknown-key", key = key.as_str())),
        }
    }
    if base.is_none() {
        let file_keys = crate::filetypes::Category::ALL.map(|c| c.key());
        if let Some(missing) = KEYS.iter().chain(&file_keys).find(|k| !obj.contains_key(**k)) {
            return Err(tr!("scheme-missing", key = *missing));
        }
    }
    Ok(s)
}

/// The built-in schemes. They're part of the program, so a mistake in one is
/// a bug (the tests read them all).
fn built_in() -> Vec<Scheme> {
    let stem = |f: &str| f.trim_end_matches(".json").to_string();
    let mut out: Vec<Scheme> = Vec::new();
    // Duopane Dark and Light first: the others' missing colours come from them.
    for (file, text) in &BUILT_IN[..2] {
        out.push(parse(text, &stem(file), None).unwrap_or_else(|e| panic!("themes/{file}: {e}")));
    }
    let (dark, light) = (out[0].clone(), out[1].clone());
    let base = move |l: bool| if l { light.clone() } else { dark.clone() };
    for (file, text) in &BUILT_IN[2..] {
        out.push(parse(text, &stem(file), Some(&base)).unwrap_or_else(|e| panic!("themes/{file}: {e}")));
    }
    out
}

/// Where your own scheme files go (none in tests, which never touch your files).
pub fn user_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::settings::Settings::file().parent().map(|d| d.join("themes"))
}

/// All the schemes: the built-in ones, then yours from `dir` (one named like a
/// built-in takes its place). Also what couldn't be read, as messages.
fn load(dir: Option<&Path>) -> (Vec<Scheme>, Vec<String>) {
    let mut all = built_in();
    let mut problems = Vec::new();
    let Some(dir) = dir else { return (all, problems) };
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))).collect())
        .unwrap_or_default();
    files.sort();
    let (dark, light) = (all[0].clone(), all[1].clone());
    let base = move |l: bool| if l { light.clone() } else { dark.clone() };
    for path in files {
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let parsed = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| parse(&text, &stem, Some(&base)));
        match parsed {
            Ok(mut s) => {
                s.file = Some(path);
                match all.iter_mut().find(|o| o.name == s.name) {
                    Some(old) => *old = s,
                    None => all.push(s),
                }
            }
            Err(e) => problems.push(tr!("scheme-broken", file = file, error = e)),
        }
    }
    (all, problems)
}

/// The schemes, and what couldn't be read.
type Loaded = (Rc<Vec<Scheme>>, Rc<Vec<String>>);

thread_local! {
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

/// The schemes, read the first time they're needed (and after `reload`).
pub fn all() -> Rc<Vec<Scheme>> {
    loaded().0
}

/// Scheme files of yours that couldn't be read, as messages for Appearance.
pub fn problems() -> Rc<Vec<String>> {
    loaded().1
}

fn loaded() -> Loaded {
    LOADED.with(|l| {
        l.borrow_mut()
            .get_or_insert_with(|| {
                let (s, p) = load(user_dir().as_deref());
                (Rc::new(s), Rc::new(p))
            })
            .clone()
    })
}

/// Reads the scheme files again (Appearance opening, settings reloaded).
pub fn reload() {
    LOADED.with(|l| *l.borrow_mut() = None);
}

/// The scheme called `name`, if there is one.
pub fn find(name: &str) -> Option<Scheme> {
    all().iter().find(|s| s.name == name).cloned()
}

/// Writes `scheme` as a new file in your themes folder, under a name not
/// taken yet (never over a file), and returns the name it got and the file.
pub fn save_new(scheme: &Scheme) -> Result<(String, PathBuf), String> {
    let dir = user_dir().ok_or_else(|| tr!("scheme-no-folder"))?;
    save_new_in(&dir, scheme)
}

fn save_new_in(dir: &Path, scheme: &Scheme) -> Result<(String, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let taken: Vec<String> = all().iter().map(|s| s.name.clone()).collect();
    for n in 1.. {
        let name = if n == 1 { tr!("scheme-mine", name = scheme.name.as_str()) } else { format!("{} {n}", tr!("scheme-mine", name = scheme.name.as_str())) };
        let file = dir.join(format!("{}.json", name.replace(['/', '\\'], "-")));
        if taken.contains(&name) || file.exists() {
            continue;
        }
        let mut s = scheme.clone();
        s.name = name.clone();
        // `create_new`: never over a file that turned up in the meantime.
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).map_err(|e| e.to_string())?;
        f.write_all(s.to_json().as_bytes()).map_err(|e| e.to_string())?;
        return Ok((name, file));
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::contrast;

    /// Every built-in scheme reads, has its own name, and can be read by eye:
    /// text and each kind of file stand out from the rows (WCAG contrast 4.5,
    /// temporary files 3), and the kinds of file are clearly apart from the
    /// folder, link, selection and text colours. The newer schemes (all but
    /// the first seven, which keep the colours they've always had) also keep
    /// folders, links, selected items and dimmed text readable, on the cursor
    /// bar too.
    #[test]
    fn built_in_schemes_are_readable() {
        let all = built_in();
        assert_eq!(all.len(), BUILT_IN.len());
        let mut names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "two schemes share a name");
        assert!(all.iter().any(|s| s.name == crate::theme::DEFAULT_SCHEME));
        const CLASSIC: [&str; 7] = ["Duopane Dark", "Duopane Light", "Commander Blue", "Solarized Dark", "Nord", "Gruvbox Dark", "High Contrast"];
        let mut bad = Vec::new();
        for s in &all {
            let t = &s.theme;
            let mut need = |what: &str, a: Color32, b: Color32, min: f32| {
                let c = contrast(a, b);
                if c < min {
                    bad.push(format!("{}: {what} {c:.2} < {min}", s.name));
                }
            };
            need("text on pane", t.text, t.pane, 4.5);
            for (i, cat) in crate::filetypes::Category::ALL.iter().enumerate() {
                let min = if *cat == crate::filetypes::Category::Temporary { 3.0 } else { 4.5 };
                need(cat.key(), s.files[i], t.pane, min);
            }
            if !CLASSIC.contains(&s.name.as_str()) {
                for (what, bg) in [("pane", t.pane), ("bg", t.bg)] {
                    need(&format!("text on {what}"), t.text, bg, 4.5);
                    need(&format!("folder on {what}"), t.folder, bg, 4.5);
                    need(&format!("dim on {what}"), t.dim, bg, 3.0);
                }
                need("selected on pane", t.selected, t.pane, 4.5);
                need("symlink on pane", t.symlink, t.pane, 4.5);
                need("error on pane", t.error, t.pane, 3.0);
                need("ok on pane", t.ok, t.pane, 3.0);
                let on_bar = s.cursor_text.unwrap_or(if contrast(t.text, t.cursor) < 3.0 { t.bg } else { t.text });
                need("text on cursor", on_bar, t.cursor, 4.5);
            }
            for (i, cat) in crate::filetypes::Category::ALL.iter().enumerate() {
                for (other, c) in [("folder", t.folder), ("selected", t.selected), ("symlink", t.symlink), ("text", t.text)] {
                    let d = (0..3).map(|k| (i32::from(s.files[i][k]) - i32::from(c[k])).abs()).sum::<i32>();
                    if d < 45 {
                        bad.push(format!("{}: {} too close to {other}", s.name, cat.key()));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Your own schemes: a few lines are enough, one can take a built-in's
    /// place, and a broken one is reported, not fatal.
    #[test]
    fn your_own_schemes() {
        let dir = std::env::temp_dir().join(format!("duopane-schemes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sunset.json"), r##"{ "accent": "#ff8800", "folder": "#ffaa44" }"##).unwrap();
        std::fs::write(dir.join("paper.json"), r##"{ "name": "Paper", "bg": "#fafaf0" }"##).unwrap();
        std::fs::write(dir.join("nord.json"), r##"{ "name": "Nord", "accent": "#ff0000" }"##).unwrap();
        std::fs::write(dir.join("typo.json"), r##"{ "backround": "#000000" }"##).unwrap();
        std::fs::write(dir.join("bad.json"), r##"{ "text": "white" }"##).unwrap();
        std::fs::write(dir.join("notes.txt"), "not a scheme").unwrap();
        let (all, problems) = load(Some(&dir));
        let get = |n: &str| all.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no {n}"));
        let dark = get("Duopane Dark");
        // Named after its file; what it leaves out is Duopane Dark's.
        let sunset = get("sunset");
        assert_eq!(sunset.theme.accent, parse_hex("#ff8800").unwrap());
        assert_eq!((sunset.theme.bg, sunset.files), (dark.theme.bg, dark.files));
        // A light background: a light scheme, filled in from Duopane Light.
        let paper = get("Paper");
        assert!(paper.theme.light);
        assert_eq!(paper.theme.text, get("Duopane Light").theme.text);
        // Yours replaces the built-in Nord, in its place in the list.
        assert_eq!(all.iter().filter(|s| s.name == "Nord").count(), 1);
        assert_eq!(get("Nord").theme.accent, parse_hex("#ff0000").unwrap());
        assert!(get("Nord").file.is_some());
        assert_eq!(all.len(), BUILT_IN.len() + 2);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("typo.json") && p.contains("backround")), "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("bad.json") && p.contains("white")), "{problems:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Saving a scheme writes every colour, reads back the same, and never
    /// replaces a file.
    #[test]
    fn saving_a_scheme() {
        let dir = std::env::temp_dir().join(format!("duopane-scheme-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = built_in().into_iter().find(|s| s.name == "Nord").unwrap();
        s.set("accent", Color32::from_rgb(1, 2, 3));
        s.set("cursor_text", Color32::from_rgb(4, 5, 6));
        let (name, file) = save_new_in(&dir, &s).unwrap();
        assert_eq!(name, tr!("scheme-mine", name = "Nord"));
        let back = parse(&std::fs::read_to_string(&file).unwrap(), "x", None).unwrap();
        assert_eq!(back.name, name);
        assert_eq!((back.theme.accent, back.cursor_text, back.files), (s.theme.accent, s.cursor_text, s.files));
        // The same again gets a name and file of its own.
        std::fs::write(dir.join("placeholder.json"), "{}").unwrap();
        let first = std::fs::read_to_string(&file).unwrap();
        let (name2, file2) = save_new_in(&dir, &s).unwrap();
        assert_ne!((name2, &file2), (name, &file));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), first);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
