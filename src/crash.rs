//! When Duopane hits a bug it can't go on from (a panic), what happened is
//! written to `~/.local/state/duopane/crash.log`, with where in the code, and
//! the next start says where to find it. Without this the message only goes to
//! a terminal that usually isn't open, and a bug report has nothing to go on.

use std::path::{Path, PathBuf};

/// The log is kept to about this size, the latest crashes last.
const MAX: usize = 256 * 1024;
const LOG: &str = "crash.log";
/// There since a crash the user hasn't been told about.
const UNSEEN: &str = "crash.unseen";

fn dir() -> Option<PathBuf> {
    // Tests that panic on purpose must not write to the real one.
    if cfg!(test) {
        return None;
    }
    dirs::state_dir().or_else(dirs::data_local_dir).map(|d| d.join("duopane"))
}

/// Writes every panic to the log, then lets Rust print it as usual.
pub fn install() {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = dir() {
            let thread = std::thread::current();
            let entry = format!(
                "--- {} Duopane {} on {}\nthread '{}' panicked at {}:\n{}\n\n{}\n",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                thread.name().unwrap_or("?"),
                info.location().map(|l| l.to_string()).unwrap_or_default(),
                info.payload_as_str().unwrap_or("(no message)"),
                std::backtrace::Backtrace::force_capture(),
            );
            let _ = record(&dir, &entry);
        }
        print(info);
    }));
}

fn record(dir: &Path, entry: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let log = dir.join(LOG);
    let mut text = std::fs::read_to_string(&log).unwrap_or_default();
    text.push_str(entry);
    if text.len() > MAX {
        // Drop the oldest, from the start of an entry.
        let cut = text.len() - MAX / 2;
        let from = text[cut..].find("--- ").map_or(cut, |i| cut + i);
        text = text.split_off(from);
    }
    std::fs::write(&log, text)?;
    std::fs::write(dir.join(UNSEEN), "")
}

/// The log, if Duopane crashed since the user was last told. Tells only once.
pub fn since_last_time() -> Option<PathBuf> {
    seen_in(&dir()?)
}

fn seen_in(dir: &Path) -> Option<PathBuf> {
    std::fs::remove_file(dir.join(UNSEEN)).ok()?;
    Some(dir.join(LOG))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crashes_are_kept_and_told_once() {
        let dir = std::env::temp_dir().join(format!("duopane-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(seen_in(&dir), None);
        record(&dir, "--- first\nboom\n").unwrap();
        record(&dir, "--- second\nbang\n").unwrap();
        assert_eq!(seen_in(&dir), Some(dir.join(LOG)));
        assert_eq!(seen_in(&dir), None, "only once");
        assert_eq!(std::fs::read_to_string(dir.join(LOG)).unwrap(), "--- first\nboom\n--- second\nbang\n");
        // A long log loses its oldest entries, whole.
        let big = format!("--- big\n{}\n", "x".repeat(MAX / 3));
        for _ in 0..4 {
            record(&dir, &big).unwrap();
        }
        let text = std::fs::read_to_string(dir.join(LOG)).unwrap();
        assert!(text.len() <= MAX && text.starts_with("--- big") && !text.contains("first"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
