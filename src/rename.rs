//! Batch rename (Ctrl+M), in the style of Double Commander's multi-rename tool.
//!
//! Name and extension patterns may contain:
//! `[N]` the old name without extension, `[N2-5]` characters 2 to 5 of it,
//! `[N3]` character 3, `[E]` the old extension, `[C]` a counter,
//! `[P]` the parent folder's name, `[Y] [M] [D] [h] [m] [s]` the file's
//! modification date and time. Then find & replace and a case change are applied.
//!
//! Or the names go to a text file, one a line, for your own editor (Ctrl+E in
//! the dialog): each save there updates the dialog's list, which then renames
//! as usual (same checks, Ctrl+Z undoes it).

use chrono::{Datelike, Timelike};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Case {
    Unchanged,
    Lower,
    Upper,
    FirstCapital,
    Title,
}

impl Case {
    pub const ALL: [Case; 5] = [Case::Unchanged, Case::Lower, Case::Upper, Case::FirstCapital, Case::Title];

    pub fn label(self) -> String {
        match self {
            Case::Unchanged => tr!("case-unchanged"),
            Case::Lower => tr!("case-lower"),
            Case::Upper => tr!("case-upper"),
            Case::FirstCapital => tr!("case-first"),
            Case::Title => tr!("case-title"),
        }
    }
}

#[derive(Clone)]
pub struct Item {
    pub name: String,
    pub is_dir: bool,
    pub modified: Option<SystemTime>,
}

#[derive(Clone)]
pub struct Rules {
    pub name_mask: String,
    pub ext_mask: String,
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub case: Case,
    pub counter_start: i64,
    pub counter_step: i64,
    pub counter_width: usize,
    /// Name of the folder the files are in (for `[P]`).
    pub parent: String,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            name_mask: "[N]".into(),
            ext_mask: "[E]".into(),
            find: String::new(),
            replace: String::new(),
            regex: false,
            case: Case::Unchanged,
            counter_start: 1,
            counter_step: 1,
            counter_width: 1,
            parent: String::new(),
        }
    }
}

/// Splits "photo.final.jpg" into ("photo.final", "jpg"); folders and dot-files keep it all.
pub fn split(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i + 1..]),
        _ => (name, ""),
    }
}

fn expand(mask: &str, stem: &str, ext: &str, counter: i64, rules: &Rules, modified: Option<SystemTime>) -> String {
    let chars: Vec<char> = stem.chars().collect();
    let dt: Option<chrono::DateTime<chrono::Local>> = modified.map(Into::into);
    let mut out = String::new();
    let mut rest = mask;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find(']') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let token = &rest[open + 1..open + close];
        let piece = match token {
            "N" => Some(stem.to_string()),
            "E" => Some(ext.to_string()),
            "P" => Some(rules.parent.clone()),
            "C" => {
                let w = rules.counter_width.clamp(1, 12);
                Some(if counter < 0 { format!("-{:0w$}", -counter) } else { format!("{counter:0w$}") })
            }
            "Y" => dt.map(|d| format!("{:04}", d.year())),
            "M" => dt.map(|d| format!("{:02}", d.month())),
            "D" => dt.map(|d| format!("{:02}", d.day())),
            "h" => dt.map(|d| format!("{:02}", d.hour())),
            "m" => dt.map(|d| format!("{:02}", d.minute())),
            "s" => dt.map(|d| format!("{:02}", d.second())),
            t if t.starts_with('N') => {
                // [N3] or [N2-5]: characters of the old name, counting from 1.
                let spec = &t[1..];
                let (a, b) = match spec.split_once('-') {
                    Some((a, b)) => (a.parse::<usize>().ok(), if b.is_empty() { Some(chars.len()) } else { b.parse().ok() }),
                    None => (spec.parse().ok(), spec.parse().ok()),
                };
                match (a, b) {
                    (Some(a), Some(b)) if a >= 1 && b >= a => Some(chars.iter().skip(a - 1).take(b - a + 1).collect()),
                    _ => None,
                }
            }
            _ => None,
        };
        match piece {
            Some(p) => out.push_str(&p),
            None => out.push_str(&rest[open..open + close + 1]),
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

fn change_case(s: &str, case: Case) -> String {
    match case {
        Case::Unchanged => s.to_string(),
        Case::Lower => s.to_lowercase(),
        Case::Upper => s.to_uppercase(),
        Case::FirstCapital => {
            let lower = s.to_lowercase();
            let mut c = lower.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
        Case::Title => {
            let mut out = String::new();
            let mut start = true;
            for ch in s.chars() {
                if start && ch.is_alphanumeric() {
                    out.extend(ch.to_uppercase());
                    start = false;
                } else {
                    out.extend(ch.to_lowercase());
                }
                if ch.is_whitespace() || matches!(ch, '-' | '_' | '.' | '(' | '[') {
                    start = true;
                }
            }
            out
        }
    }
}

/// The new names, in the same order as `items`.
pub fn new_names(items: &[Item], rules: &Rules) -> Result<Vec<String>, String> {
    let re = if rules.regex && !rules.find.is_empty() {
        Some(regex::Regex::new(&rules.find).map_err(|e| tr!("batch-bad-pattern", error = e.to_string()))?)
    } else {
        None
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let (stem, ext) = split(&it.name, it.is_dir);
        let counter = rules.counter_start + rules.counter_step * i as i64;
        let name = expand(&rules.name_mask, stem, ext, counter, rules, it.modified);
        let ext_new = if it.is_dir { String::new() } else { expand(&rules.ext_mask, stem, ext, counter, rules, it.modified) };
        let mut full = if ext_new.is_empty() { name } else { format!("{name}.{ext_new}") };
        if !rules.find.is_empty() {
            full = match &re {
                Some(re) => re.replace_all(&full, rules.replace.as_str()).into_owned(),
                None => full.replace(&rules.find, &rules.replace),
            };
        }
        out.push(change_case(&full, rules.case));
    }
    Ok(out)
}

/// Why a new name can't be used (None when it's fine). `others` are names in the
/// folder that aren't being renamed.
pub fn problems(old: &[String], new: &[String], others: &HashSet<String>) -> Vec<Option<&'static str>> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for n in new {
        *count.entry(n.as_str()).or_default() += 1;
    }
    old.iter()
        .zip(new)
        .map(|(o, n)| {
            if n.trim().is_empty() {
                Some("batch-empty-name")
            } else if n.contains('/') || n == "." || n == ".." {
                Some("batch-not-allowed")
            } else if count[n.as_str()] > 1 {
                Some("batch-same-new-name")
            } else if n != o && others.contains(n) {
                Some("batch-exists")
            } else {
                None
            }
        })
        .collect()
}

/// The names, out in a text file for an editor.
pub struct EditorList {
    pub file: PathBuf,
    /// The file's date and size, as last seen (both, as two quick saves can
    /// share a date on some file systems).
    seen: Option<(SystemTime, u64)>,
    /// What's in the file now: a name for each file, or why not.
    pub names: Result<Vec<String>, String>,
}

impl EditorList {
    /// Writes `names` to a new file in `dir`. A name with a line break in it
    /// can't go on a line of its own, so that's refused.
    pub fn start(dir: &Path, names: &[String]) -> Result<EditorList, String> {
        if names.iter().any(|n| n.contains(['\n', '\r'])) {
            return Err(tr!("batch-editor-line-break"));
        }
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = dir.join(format!("rename-{n}.txt"));
        let mut text = names.join("\n");
        text.push('\n');
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file)?;
            f.write_all(text.as_bytes())
        };
        write().map_err(|e| e.to_string())?;
        let seen = stamp(&file);
        Ok(EditorList { file, seen, names: Ok(names.to_vec()) })
    }

    /// Reads the file again if it changed since last time (cheap: one look at
    /// its date). Returns whether it did.
    pub fn poll(&mut self, count: usize) -> bool {
        let now = stamp(&self.file);
        if now == self.seen || now.is_none() {
            return false;
        }
        self.seen = now;
        self.names = match std::fs::read_to_string(&self.file) {
            Ok(text) => read_names(&text, count),
            Err(e) => Err(e.to_string()),
        };
        true
    }
}

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(file).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}

impl Drop for EditorList {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// A name a line, as many as there are files; an empty line at the end (or a
/// Windows line ending) doesn't count.
pub fn read_names(text: &str, count: usize) -> Result<Vec<String>, String> {
    let names: Vec<String> = text.lines().map(str::to_string).collect();
    if names.len() != count {
        return Err(tr!("batch-editor-lines", lines = names.len(), files = count));
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<Item> {
        names.iter().map(|n| Item { name: n.to_string(), is_dir: false, modified: None }).collect()
    }

    #[test]
    fn masks_and_counter() {
        let r = Rules { name_mask: "Holiday [C] - [N]".into(), counter_width: 3, ..Default::default() };
        let n = new_names(&items(&["a.jpg", "b.JPG"]), &r).unwrap();
        assert_eq!(n, vec!["Holiday 001 - a.jpg", "Holiday 002 - b.JPG"]);
        let r = Rules { name_mask: "[N2-4]".into(), ext_mask: "txt".into(), ..Default::default() };
        assert_eq!(new_names(&items(&["abcdef.md"]), &r).unwrap(), vec!["bcd.txt"]);
        let r = Rules { name_mask: "[N]".into(), ext_mask: "".into(), ..Default::default() };
        assert_eq!(new_names(&items(&["x.tmp"]), &r).unwrap(), vec!["x"]);
    }

    #[test]
    fn replace_and_case() {
        let r = Rules { find: "_".into(), replace: " ".into(), case: Case::Title, ..Default::default() };
        assert_eq!(new_names(&items(&["my_summer_trip.JPG"]), &r).unwrap(), vec!["My Summer Trip.Jpg"]);
        let r = Rules { find: r"(\d+)".into(), replace: "#$1".into(), regex: true, case: Case::Lower, ..Default::default() };
        assert_eq!(new_names(&items(&["IMG42.JPG"]), &r).unwrap(), vec!["img#42.jpg"]);
        let r = Rules { find: "(".into(), regex: true, ..Default::default() };
        assert!(new_names(&items(&["a"]), &r).is_err());
    }

    #[test]
    fn reading_names_back() {
        assert_eq!(read_names("a\nb\n", 2).unwrap(), vec!["a", "b"]);
        assert_eq!(read_names("a\r\nb", 2).unwrap(), vec!["a", "b"], "Windows line endings, no last line break");
        assert!(read_names("a\n", 2).is_err(), "a line short");
        assert!(read_names("a\nb\nc\n", 2).is_err(), "a line too many");
        assert!(read_names("a\n\nb\n", 2).is_err(), "an empty line in the middle is a line");
    }

    /// The names go out to a file; what an editor saves there comes back, goes
    /// through the same checks as the rules' names, and renames without
    /// writing over anything.
    #[test]
    fn renaming_in_an_editor() {
        let base = std::env::temp_dir().join(format!("duopane-rename-editor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (dir, temp) = (base.join("files"), base.join("temp"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&temp).unwrap();
        for (n, text) in [("a.txt", "A"), ("b.txt", "B"), ("keep.txt", "KEEP")] {
            std::fs::write(dir.join(n), text).unwrap();
        }
        let olds = vec!["a.txt".to_string(), "b.txt".to_string()];
        let others: HashSet<String> = ["keep.txt".to_string()].into();

        assert!(EditorList::start(&temp, &["two\nlines".to_string()]).is_err(), "a name with a line break can't go on one line");
        let mut list = EditorList::start(&temp, &olds).unwrap();
        assert_eq!(std::fs::read_to_string(&list.file).unwrap(), "a.txt\nb.txt\n");
        assert!(!list.poll(2), "nothing saved yet");

        // Saved with one name taken by a file that stays: the check catches it.
        std::fs::write(&list.file, "keep.txt\nB.md\n").unwrap();
        assert!(list.poll(2));
        let news = list.names.clone().unwrap();
        assert_eq!(problems(&olds, &news, &others)[0], Some("batch-exists"));
        // A line lost: no names at all, so nothing can be renamed.
        std::fs::write(&list.file, "b.txt\n").unwrap();
        assert!(list.poll(2));
        assert!(list.names.is_err());
        // Swapped: fine, and done in two steps so neither is lost.
        std::fs::write(&list.file, "b.txt\na.txt\n").unwrap();
        assert!(list.poll(2));
        let news = list.names.clone().unwrap();
        assert!(problems(&olds, &news, &others).iter().all(Option::is_none));
        let pairs: Vec<(String, String)> = olds.iter().cloned().zip(news).collect();
        let (done, errors) = crate::app::App::rename_pairs(&dir, &pairs);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(done.len(), 2);
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "B");
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "A");
        assert_eq!(std::fs::read_to_string(dir.join("keep.txt")).unwrap(), "KEEP");

        // Closing the dialog removes the file.
        let file = list.file.clone();
        drop(list);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn spots_clashes() {
        let old = vec!["a.txt".to_string(), "b.txt".to_string()];
        let others: HashSet<String> = ["c.txt".to_string()].into();
        let p = problems(&old, &["x.txt".into(), "x.txt".into()], &others);
        assert!(p.iter().all(|p| p.is_some()));
        let p = problems(&old, &["c.txt".into(), "a.txt".into()], &others);
        assert_eq!(p[0], Some("batch-exists"));
        assert_eq!(p[1], None, "swapping names within the batch is fine");
    }
}
