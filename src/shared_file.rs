//! The settings and state files, written so that nothing gets lost along the way:
//! - A file is only written when this window has changed something.
//! - Several Duopane windows can share one file: each writes back only the
//!   values it changed itself, and keeps what the others (or you, in an editor)
//!   changed since it last read the file.
//! - A settings file that doesn't read, say half-edited by hand, is never
//!   written over.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

pub struct SharedFile {
    path: PathBuf,
    /// The contents as this window last read or wrote them.
    base: Value,
    /// Keys whose values are merged one entry at a time instead of whole
    /// (the visited folders: two windows each add their own).
    deep: &'static [&'static str],
    /// Whether a file that doesn't read may be written over. True for the state,
    /// which is only ours; never for the settings, which are yours.
    overwrite_broken: bool,
}

impl SharedFile {
    /// `loaded` is what was read from the file at start (or the defaults used instead).
    pub fn new(path: PathBuf, loaded: &impl Serialize, deep: &'static [&'static str], overwrite_broken: bool) -> Self {
        SharedFile { path, base: value_of(loaded), deep, overwrite_broken }
    }

    /// After the file has been read again (Ctrl+, and back).
    pub fn reset(&mut self, loaded: &impl Serialize) {
        self.base = value_of(loaded);
    }

    /// Writes `ours` if it changed. Returns what was written when that differs
    /// from `ours`, because another window or an editor changed something too.
    pub fn save<T: Serialize + DeserializeOwned>(&mut self, ours: &T) -> Result<Option<T>, String> {
        let ours_v = value_of(ours);
        if ours_v == self.base {
            return Ok(None);
        }
        let theirs = match fs::read_to_string(&self.path) {
            Ok(text) => match serde_json::from_str::<Value>(&text).and_then(|v| serde_json::from_value::<T>(v.clone()).map(|_| v)) {
                Ok(v) => Some(v),
                Err(_) if self.overwrite_broken => None,
                Err(e) => return Err(e.to_string()),
            },
            Err(_) => None,
        };
        let merged_v = match &theirs {
            Some(t) => merge(&self.base, &ours_v, t, self.deep),
            None => ours_v.clone(),
        };
        // Through the type and back, which leaves out keys that don't belong
        // (like those older versions kept in the settings file).
        let merged: T = serde_json::from_value(merged_v).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&merged).map_err(|e| e.to_string())?;
        crate::settings::write_file(&self.path, &text)?;
        self.base = value_of(&merged);
        Ok((self.base != ours_v).then_some(merged))
    }
}

/// Through text, so numbers compare and come out the way they're written
/// (0.3, not 0.30000001192092896).
fn value_of(x: &impl Serialize) -> Value {
    serde_json::to_string(x).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// Three-way merge: start from `theirs` (the file now) and apply what changed
/// between `base` and `ours` (this window's changes).
fn merge(base: &Value, ours: &Value, theirs: &Value, deep: &[&str]) -> Value {
    let (Value::Object(b), Value::Object(o), Value::Object(t)) = (base, ours, theirs) else {
        return ours.clone();
    };
    let empty = Value::Object(Map::new());
    let mut out = t.clone();
    for k in b.keys().chain(o.keys()) {
        let (bv, ov) = (b.get(k), o.get(k));
        if bv == ov {
            continue; // not changed here: the file's value stands
        }
        match ov {
            Some(ov) if deep.contains(&k.as_str()) && t.get(k).is_some_and(Value::is_object) => {
                let m = merge(bv.unwrap_or(&empty), ov, &t[k], &[]);
                out.insert(k.clone(), m);
            }
            Some(ov) => {
                out.insert(k.clone(), ov.clone());
            }
            None => {
                out.remove(k);
            }
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::state::State;
    use std::path::Path;

    fn fresh(what: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("duopane-shared-{what}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_broken_settings_file_is_never_written_over() {
        let dir = fresh("broken");
        let path = dir.join("settings.json");
        // Half-edited by hand: a missing quote.
        let broken = "{\n  \"editor\": \"nvim,\n  \"font_size\": 18.0\n}";
        fs::write(&path, broken).unwrap();
        let mut f = SharedFile::new(path.clone(), &Settings::default(), &[], false);
        let s = Settings { font_size: 20.0, ..Default::default() };
        assert!(f.save(&s).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        // Valid JSON with a wrong value counts as broken too.
        fs::write(&path, r#"{ "font_size": "big", "editor": "nvim" }"#).unwrap();
        assert!(f.save(&s).is_err());
        assert!(fs::read_to_string(&path).unwrap().contains("nvim"));
        // Once it's fixed, saving keeps what was typed and adds the change.
        fs::write(&path, r#"{ "editor": "nvim" }"#).unwrap();
        f.save(&s).unwrap();
        let saved: Settings = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((saved.editor.as_str(), saved.font_size), ("nvim", 20.0));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_custom_commands_leave_the_settings_only_when_taken_out() {
        let dir = fresh("old-commands");
        let path = dir.join("settings.json");
        fs::write(&path, r#"{ "editor": "nvim", "custom_commands": [{ "title": "Mine", "run": "echo mine" }] }"#).unwrap();
        let loaded: Settings = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.custom_commands.len(), 1, "still read, to be moved");
        let mut f = SharedFile::new(path.clone(), &loaded, &[], false);
        // Not moved (say the folder couldn't be written): other changes keep them.
        let mut s = loaded.clone();
        s.font_size = 19.0;
        f.save(&s).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("echo mine"));
        // Moved: then they're left out, and the rest stays.
        s.custom_commands.clear();
        f.save(&s).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("custom_commands") && text.contains("nvim"), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_windows_keep_each_others_changes() {
        let dir = fresh("windows");
        let path = dir.join("settings.json");
        let start = Settings::default();
        fs::write(&path, start.to_text()).unwrap();
        let mut a = SharedFile::new(path.clone(), &start, &[], false);
        let mut b = SharedFile::new(path.clone(), &start, &[], false);

        let mut sa = start.clone();
        sa.font_size = 18.0;
        assert!(a.save(&sa).unwrap().is_none(), "nothing else changed");

        let mut sb = start.clone();
        sb.color_scheme = "Nord".into();
        let merged = b.save(&sb).unwrap().expect("picks up window A's change");
        assert_eq!((merged.font_size, merged.color_scheme.as_str()), (18.0, "Nord"));

        // A hand edit in an editor while both run is kept as well.
        let mut text = fs::read_to_string(&path).unwrap();
        text = text.replace("\"editor\": \"\"", "\"editor\": \"nvim\"");
        fs::write(&path, &text).unwrap();
        sa.striped_rows = false;
        let merged = a.save(&sa).unwrap().unwrap();
        assert_eq!((merged.editor.as_str(), merged.color_scheme.as_str(), merged.striped_rows), ("nvim", "Nord", false));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_windows_share_the_visited_folders() {
        let dir = fresh("visits");
        let path = dir.join("state.json");
        let mut start = State::default();
        start.visit(Path::new("/old"), 10);
        fs::write(&path, start.to_text()).unwrap();
        let mut a = SharedFile::new(path.clone(), &start, &["folders"], true);
        let mut b = SharedFile::new(path.clone(), &start, &["folders"], true);
        let (mut sa, mut sb) = (start.clone(), start.clone());
        sa.visit(Path::new("/from-a"), 20);
        sb.visit(Path::new("/from-b"), 20);
        a.save(&sa).unwrap();
        let merged = b.save(&sb).unwrap().unwrap();
        let mut keys: Vec<&str> = merged.folders.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["/from-a", "/from-b", "/old"]);
        // The state is only ours, so a broken one is simply replaced.
        fs::write(&path, "{ nonsense").unwrap();
        sa.visit(Path::new("/again"), 30);
        a.save(&sa).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("/again"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
