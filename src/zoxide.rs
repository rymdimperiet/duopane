//! Working with zoxide (the `z` command for terminals), when it's installed.
//! Go to (Ctrl+P) mixes in the folders zoxide knows, ranked by its scores
//! ("zoxide_in_go_to", on by default); folders opened in Duopane can be added
//! to zoxide ("zoxide_add_visits", off by default: it writes to zoxide's own
//! list). Both are toggles in Settings (F12).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::actions::SpawnReaped;

/// Tells zoxide about a folder opened here, in the background.
pub fn add(dir: &Path) {
    // Duopane's own temporary folders (files unpacked for viewing) aren't places to go back to.
    if crate::actions::temp_area_made().is_some_and(|t| dir.starts_with(t)) {
        return;
    }
    let _ = Command::new("zoxide")
        .arg("add")
        .arg("--")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn_reaped();
}

/// zoxide's folders as last read. Go to uses this copy straight away (asking
/// zoxide then and there could miss: the first run after a start can take a
/// while), and has it read again for next time.
static LAST: std::sync::Mutex<Option<Vec<(PathBuf, f64)>>> = std::sync::Mutex::new(None);

/// Reads zoxide's list again, in the background.
pub fn refresh() {
    std::thread::spawn(|| {
        let list = folders();
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(list);
    });
}

/// zoxide's folders as last read; if they haven't been yet, waits for them
/// up to `wait`.
pub fn known(wait: std::time::Duration) -> Vec<(PathBuf, f64)> {
    let start = std::time::Instant::now();
    loop {
        if let Some(list) = LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            return list.clone();
        }
        if start.elapsed() >= wait {
            return Vec::new();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The folders zoxide knows, best first, with its scores. Empty when it
/// isn't installed or fails. Blocks while zoxide runs (some milliseconds).
pub fn folders() -> Vec<(PathBuf, f64)> {
    if !crate::lister_load::have("zoxide") {
        return Vec::new();
    }
    match Command::new("zoxide").args(["query", "--list", "--score"]).stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(out) if out.status.success() => parse(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

/// `zoxide query --list --score` prints a score and a path on each line:
/// `  42.0 /home/me/github/duopane`.
fn parse(text: &str) -> Vec<(PathBuf, f64)> {
    text.lines()
        .filter_map(|l| {
            let (score, path) = l.trim_start().split_once(' ')?;
            Some((PathBuf::from(path), score.parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Adding to zoxide writes to another program's data: only when asked.
    #[test]
    fn adding_visits_is_off_unless_turned_on() {
        let s = crate::settings::Settings::default();
        assert!(!s.zoxide_add_visits);
        assert!(s.zoxide_in_go_to);
        // An older settings file without these lines gets the same.
        let old: crate::settings::Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.zoxide_add_visits && old.zoxide_in_go_to);
    }

    /// Go to gets zoxide's folders as last read, without waiting for zoxide.
    #[test]
    fn the_last_copy_is_used() {
        *LAST.lock().unwrap() = Some(vec![(PathBuf::from("/mnt/BIG/Konstnärer/Frank Brunner"), 12.0)]);
        let t = std::time::Instant::now();
        let got = known(std::time::Duration::from_secs(5));
        assert!(t.elapsed() < std::time::Duration::from_millis(100), "no waiting once there's a copy");
        assert_eq!(got[0].0, PathBuf::from("/mnt/BIG/Konstnärer/Frank Brunner"));
    }

    #[test]
    fn reading_zoxides_list() {
        let got = parse("  42.0 /home/me/github/duopane\n   4.5 /home/me/My Music\nnonsense\n");
        assert_eq!(got, vec![(PathBuf::from("/home/me/github/duopane"), 42.0), (PathBuf::from("/home/me/My Music"), 4.5)]);
    }
}
