//! Custom commands as files: one for each command in `commands/` beside the
//! settings file, so they're easy to copy to another computer, keep in git or
//! give to someone. A file is the command as it runs (with `sh`), after a few
//! header lines:
//!
//! ```text
//! # Duopane command: Contact sheet
//! # Keys: Alt+Shift+F3
//! # Options: each, output, terminal, off
//! #
//! magick montage {selected} …
//! ```
//!
//! A file without the header works too: its name is the title. Nothing here
//! loses a command:
//! - A file is only written when its command was changed here, and never over
//!   one that changed on disk since it was read (in an editor, another window,
//!   or copied in): then this window's version goes beside it, "Name (2).sh".
//! - A new file never replaces one that's there.
//! - A removed command's file goes to the trash, and only if it's unchanged.
//! - The commands older versions kept in the settings file are moved here
//!   once, beside any already here, and taken out of the settings only when
//!   all of them have been written and read back.

use crate::settings::CustomCommand;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const EXT: &str = "sh";
const TITLE: &str = "# Duopane command:";
const KEYS: &str = "# Keys:";
const OPTIONS: &str = "# Options:";

/// `~/.config/duopane/commands`.
pub fn dir() -> PathBuf {
    crate::settings::Settings::file().with_file_name("commands")
}

/// What a new Duopane starts with, to show how it's done.
pub fn example() -> CustomCommand {
    CustomCommand { title: "Open this folder in the system file browser".into(), run: "xdg-open {dir}".into(), ..CustomCommand::default() }
}

/// A command as the text of its file.
pub fn to_text(c: &CustomCommand) -> String {
    let mut t = format!("{TITLE} {}\n", c.title.replace(['\n', '\r'], " ").trim());
    if !c.keys.is_empty() {
        t += &format!("{KEYS} {}\n", c.keys.join(", "));
    }
    let options: Vec<&str> = [(c.each, "each"), (c.show_output, "output"), (c.terminal, "terminal"), (c.off, "off")].iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
    if !options.is_empty() {
        t += &format!("{OPTIONS} {}\n", options.join(", "));
    }
    t += "#\n";
    t += &c.run;
    if !c.run.ends_with('\n') {
        t.push('\n');
    }
    t
}

/// A command from the text of its file; `stem` (the file's name) is its title
/// when the text doesn't give one.
pub fn from_text(text: &str, stem: &str) -> CustomCommand {
    fn line(s: &str) -> &str {
        s.split('\n').next().unwrap_or("").trim_end_matches('\r')
    }
    fn after(s: &str) -> &str {
        s.find('\n').map_or("", |i| &s[i + 1..])
    }
    let mut c = CustomCommand { title: stem.to_string(), ..CustomCommand::default() };
    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(title) = line(rest).strip_prefix(TITLE) {
        if !title.trim().is_empty() {
            c.title = title.trim().to_string();
        }
        rest = after(rest);
        loop {
            let l = line(rest);
            if let Some(keys) = l.strip_prefix(KEYS) {
                c.keys = keys.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
            } else if let Some(options) = l.strip_prefix(OPTIONS) {
                for o in options.split(',') {
                    match o.trim().to_lowercase().as_str() {
                        "each" => c.each = true,
                        "output" => c.show_output = true,
                        "terminal" => c.terminal = true,
                        "off" => c.off = true,
                        _ => {}
                    }
                }
            } else {
                // The "#" (or blank line) that ends the header.
                if l.trim() == "#" || l.trim().is_empty() {
                    rest = after(rest);
                }
                break;
            }
            rest = after(rest);
        }
    }
    let run = rest.strip_suffix('\n').unwrap_or(rest);
    c.run = run.strip_suffix('\r').unwrap_or(run).to_string();
    c
}

/// The command files in `dir`, by name, with what tells when one changed.
fn scan(dir: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let mut found: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            // Dot files are our own half-written ones (or an editor's).
            !name.starts_with('.') && Path::new(&*name).extension().is_some_and(|x| x == EXT)
        })
        .filter_map(|e| {
            let m = fs::metadata(e.path()).ok().filter(|m| m.is_file())?;
            Some((e.path(), m.len(), m.modified().ok()))
        })
        .collect();
    found.sort();
    found
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A file name for a title: the title itself, without what file systems refuse.
fn file_name(title: &str) -> String {
    let mut s: String = title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(100).collect();
    s = s.trim().trim_matches('.').trim().to_string();
    if s.is_empty() {
        s = "command".into();
    }
    format!("{s}.{EXT}")
}

/// The first name like `name` that's free in `dir` ("Name.sh", "Name (2).sh", …).
fn free_name(dir: &Path, name: &str, taken: &HashSet<PathBuf>) -> PathBuf {
    let p = Path::new(name);
    let (stem, ext) = (stem(p), p.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default());
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") }))
        .find(|p| !taken.contains(p) && fs::symlink_metadata(p).is_err())
        .expect("some name is free")
}

/// Writes a new file beside the others, never replacing one: written whole
/// under a dot name first, then renamed to a free name.
fn write_new(dir: &Path, name: &str, text: &str, taken: &mut HashSet<PathBuf>) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    for _ in 0..50 {
        let to = free_name(dir, name, taken);
        match crate::fs_ops::rename_no_replace(&tmp, &to) {
            Ok(()) => {
                taken.insert(to.clone());
                return Ok(to);
            }
            // Someone took that name just now: the next one.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                taken.insert(to);
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e.to_string());
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!("no free name for {name}"))
}

/// Replaces our own file with a new version, whole or not at all.
fn write_over(path: &Path, text: &str) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

/// A removed command's file: to the trash (in tests, to a folder beside).
fn discard(path: &Path) -> Result<(), String> {
    #[cfg(not(test))]
    return trash::delete(path).map_err(|e| e.to_string());
    #[cfg(test)]
    {
        let bin = path.parent().unwrap().with_file_name("trash");
        fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        fs::rename(path, bin.join(path.file_name().unwrap())).map_err(|e| e.to_string())
    }
}

/// The custom commands and the folder they're kept in.
pub struct Commands {
    pub list: Vec<CustomCommand>,
    dir: PathBuf,
    /// Each file's text as last read or written here, to tell this window's
    /// changes from everyone else's.
    known: HashMap<PathBuf, String>,
    /// The folder as last read.
    seen: Vec<(PathBuf, u64, Option<SystemTime>)>,
}

impl Commands {
    /// Reads the commands in `dir`; `order` is their file names in the order
    /// they were put in (the rest come after, by title).
    pub fn load(dir: PathBuf, order: &[String]) -> Commands {
        let mut c = Commands { list: Vec::new(), dir, known: HashMap::new(), seen: Vec::new() };
        c.reload(order);
        c
    }

    pub fn reload(&mut self, order: &[String]) {
        self.seen = scan(&self.dir);
        self.known.clear();
        let mut list = Vec::new();
        for (path, _, _) in &self.seen {
            // Not text: not one of ours, so it's left alone.
            let Ok(text) = fs::read_to_string(path) else { continue };
            let mut c = from_text(&text, &stem(path));
            c.file = Some(path.clone());
            self.known.insert(path.clone(), text);
            list.push(c);
        }
        let place = |c: &CustomCommand| {
            let name = c.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            (order.iter().position(|o| *o == name).unwrap_or(usize::MAX), c.title.to_lowercase())
        };
        list.sort_by_key(place);
        self.list = list;
    }

    /// Whether files were added, changed or removed since they were read.
    pub fn changed_on_disk(&self) -> bool {
        scan(&self.dir) != self.seen
    }

    /// The file names in the list's order, for the settings.
    pub fn order(&self) -> Vec<String> {
        self.list.iter().filter_map(|c| c.file.as_ref()?.file_name().map(|n| n.to_string_lossy().into_owned())).collect()
    }

    /// Makes the files match `new` (the list as edited, its commands still
    /// knowing their files), then reads them all again.
    pub fn save(&mut self, new: &[CustomCommand]) -> Result<(), String> {
        let mut errors = Vec::new();
        let on_disk = |p: &Path| fs::read_to_string(p).ok();
        let kept: HashSet<&PathBuf> = new.iter().filter_map(|c| c.file.as_ref()).collect();
        for (path, text) in &self.known {
            if !kept.contains(path) && on_disk(path).as_ref() == Some(text) {
                if let Err(e) = discard(path) {
                    errors.push(e);
                }
            }
        }
        let mut taken = HashSet::new();
        let mut order = Vec::new();
        for c in new {
            let text = to_text(c);
            let name = file_name(&c.title);
            let written = match c.file.as_ref().filter(|p| self.known.contains_key(*p)) {
                Some(p) if self.known[p] == text => Ok(p.clone()),
                // Ours, unchanged on disk since: changed in place (renamed first
                // if the title changed).
                Some(p) if on_disk(p).as_ref() == Some(&self.known[p]) => {
                    let old_title = from_text(&self.known[p], &stem(p)).title;
                    let to = if old_title == c.title {
                        Ok(p.clone())
                    } else {
                        let to = free_name(&self.dir, &name, &taken);
                        crate::fs_ops::rename_no_replace(p, &to).map(|_| to).map_err(|e| e.to_string())
                    };
                    to.and_then(|to| write_over(&to, &text).map(|_| to))
                }
                // Changed elsewhere meanwhile (or gone): this one goes beside it.
                _ => write_new(&self.dir, &name, &text, &mut taken),
            };
            match written {
                Ok(p) => {
                    taken.insert(p.clone());
                    order.push(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                }
                Err(e) => errors.push(e),
            }
        }
        self.reload(&order);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

/// Moves `old` (commands kept in the settings file by older versions) into
/// `dir`, beside the files there; one already there as it is isn't doubled.
/// Once every one of them is there, read back, gives their file names, in
/// the order they were in.
pub fn move_in(dir: &Path, old: &[CustomCommand]) -> Result<Vec<String>, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // Each file's command as text, by that text.
    let there = |d: &Path| -> HashMap<String, String> {
        scan(d)
            .iter()
            .filter_map(|(p, _, _)| Some((to_text(&from_text(&fs::read_to_string(p).ok()?, &stem(p))), p.file_name()?.to_string_lossy().into_owned())))
            .collect()
    };
    let before = there(dir);
    let mut taken = HashSet::new();
    for c in old {
        let text = to_text(c);
        if !before.contains_key(&text) {
            write_new(dir, &file_name(&c.title), &text, &mut taken)?;
        }
    }
    let after = there(dir);
    old.iter().map(|c| after.get(&to_text(c)).cloned().ok_or_else(|| format!("\"{}\" didn't read back", c.title))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(what: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("duopane-commands-{what}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("commands");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cmd(title: &str, run: &str) -> CustomCommand {
        CustomCommand { title: title.into(), run: run.into(), ..CustomCommand::default() }
    }

    fn texts(dir: &Path) -> Vec<String> {
        scan(dir).iter().map(|(p, _, _)| fs::read_to_string(p).unwrap()).collect()
    }

    #[test]
    fn a_command_reads_back_from_its_file() {
        let c = CustomCommand {
            title: "Contact sheet".into(),
            run: "# A comment of its own\nname={text:File name:sheet}\n\nmagick montage {selected} \"$name.pdf\"".into(),
            keys: vec!["Alt+Shift+F3".into(), "Ctrl+K".into()],
            each: true,
            show_output: true,
            terminal: false,
            off: true,
            file: None,
        };
        let text = to_text(&c);
        assert!(text.starts_with("# Duopane command: Contact sheet\n# Keys: Alt+Shift+F3, Ctrl+K\n# Options: each, output, off\n#\n# A comment"), "{text}");
        assert_eq!(from_text(&text, "whatever"), c);
        // Written by hand (or on Windows), without a header: the name is the title.
        let bare = from_text("du -sh {selected}\r\n", "How big");
        assert_eq!((bare.title.as_str(), bare.run.as_str(), bare.keys.len()), ("How big", "du -sh {selected}", 0));
        // A title that can't be a file name still makes one.
        assert_eq!(file_name("a/b: c?"), "a-b- c-.sh");
        assert_eq!(file_name(" .. "), "command.sh");
    }

    #[test]
    fn the_commands_in_the_settings_move_in_beside_those_there() {
        let dir = fresh("move-in");
        // Copied from another computer: one the same, one with the same name
        // but different, and one of its own.
        fs::write(dir.join("Same.sh"), to_text(&cmd("Same", "echo same"))).unwrap();
        fs::write(dir.join("Clash.sh"), to_text(&cmd("Clash", "echo from the other computer"))).unwrap();
        fs::write(dir.join("Theirs.sh"), to_text(&cmd("Theirs", "echo theirs"))).unwrap();
        let old = vec![cmd("Same", "echo same"), cmd("Clash", "echo from these settings"), cmd("New", "echo new")];
        let order = move_in(&dir, &old).unwrap();
        assert_eq!(order, ["Same.sh", "Clash (2).sh", "New.sh"], "in the order they were in");
        let c = Commands::load(dir.clone(), &[]);
        let mut got: Vec<(String, String)> = c.list.iter().map(|c| (c.title.clone(), c.run.clone())).collect();
        got.sort();
        assert_eq!(
            got,
            [("Clash", "echo from the other computer"), ("Clash", "echo from these settings"), ("New", "echo new"), ("Same", "echo same"), ("Theirs", "echo theirs")]
                .map(|(a, b)| (a.to_string(), b.to_string()))
        );
        assert!(dir.join("Clash (2).sh").exists(), "beside the other, not over it");
        // Twice (two windows starting) doubles nothing.
        move_in(&dir, &old).unwrap();
        assert_eq!(scan(&dir).len(), 5);
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn saving_keeps_what_changed_elsewhere() {
        let dir = fresh("save");
        fs::write(dir.join("Edited.sh"), to_text(&cmd("Edited", "echo 1"))).unwrap();
        fs::write(dir.join("Gone.sh"), to_text(&cmd("Gone", "echo gone"))).unwrap();
        fs::write(dir.join("Removed here.sh"), to_text(&cmd("Removed here", "echo bye"))).unwrap();
        fs::write(dir.join("Renamed.sh"), to_text(&cmd("Renamed", "echo r"))).unwrap();
        fs::write(dir.join("Taken.sh"), to_text(&cmd("Taken", "echo taken"))).unwrap();
        let mut c = Commands::load(dir.clone(), &[]);
        let mut list = c.list.clone();
        // Meanwhile, in an editor: Edited changes and Gone is deleted.
        fs::write(dir.join("Edited.sh"), to_text(&cmd("Edited", "echo from the editor"))).unwrap();
        fs::remove_file(dir.join("Gone.sh")).unwrap();
        assert!(c.changed_on_disk());
        // Here: all of them changed, one removed, one renamed onto a name
        // that's taken, and a new one.
        for l in &mut list {
            l.run += " # changed here";
        }
        list.retain(|l| l.title != "Removed here");
        list.iter_mut().find(|l| l.title == "Renamed").unwrap().title = "Taken".into();
        list.push(cmd("Brand new", "echo new"));
        c.save(&list).unwrap();

        let all = texts(&dir).join("\n");
        assert!(all.contains("echo from the editor\n"), "the editor's change is kept");
        assert!(all.contains("echo 1 # changed here"), "and ours is beside it");
        assert!(all.contains("echo gone # changed here"), "deleted elsewhere, changed here: kept");
        assert!(all.contains("echo taken # changed here") && all.contains("echo r # changed here"));
        assert!(dir.join("Taken (2).sh").exists() && !dir.join("Renamed.sh").exists(), "renamed beside the one with that name");
        assert!(all.contains("echo new"));
        assert!(!all.contains("echo bye"));
        assert!(dir.with_file_name("trash").join("Removed here.sh").exists(), "removed: to the trash");
        assert_eq!(c.list.len(), 6);
        assert!(!c.changed_on_disk());
        // The order is the list's, read back.
        let order = c.order();
        let again = Commands::load(dir.clone(), &order);
        assert_eq!(again.list.iter().map(|c| &c.title).collect::<Vec<_>>(), c.list.iter().map(|c| &c.title).collect::<Vec<_>>());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_changed_elsewhere_isnt_trashed() {
        let dir = fresh("trash");
        fs::write(dir.join("Mine.sh"), to_text(&cmd("Mine", "echo 1"))).unwrap();
        let mut c = Commands::load(dir.clone(), &[]);
        fs::write(dir.join("Mine.sh"), to_text(&cmd("Mine", "echo 2"))).unwrap();
        c.save(&[]).unwrap();
        assert!(dir.join("Mine.sh").exists());
        assert_eq!(c.list.len(), 1, "read again, so it's back in the list");
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }
}
