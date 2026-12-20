//! What Duopane remembers by itself, as opposed to the settings you choose: the
//! open folders and how they're sorted, pane and column sizes, the stack, folders
//! visited (to rank Go to), masks, SFTP servers and so on. It lives in its own
//! file so the settings file stays short enough to edit by hand, and isn't
//! rewritten every time you change folders.

use crate::pane::SortKey;
use crate::settings::{ColumnWidths, Settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// When all folder scores together pass this, they're scaled down and the
/// faintest are forgotten. That keeps the file small without a fixed cutoff.
const MAX_TOTAL: f32 = 1000.0;

/// Folders visited this recently are kept however faint they've become.
const KEEP_SECS: i64 = 7 * 86_400;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct State {
    pub left_path: Option<PathBuf>,
    pub right_path: Option<PathBuf>,
    pub left_sort: SortKey,
    pub left_ascending: bool,
    pub right_sort: SortKey,
    pub right_ascending: bool,
    /// Second sorts (Ctrl+Shift+3–6), and whether they run ascending.
    pub left_then: Option<(SortKey, bool)>,
    pub right_then: Option<(SortKey, bool)>,
    /// Where the panes divide, as a share of the window for the left (or top) one.
    pub pane_split: f32,
    /// Widths of the Size and Modified columns (dragged in the column headers).
    pub columns: ColumnWidths,
    /// Lister: playback volume, 0.0 to 1.0.
    pub volume: f32,
    /// Files and folders gathered with Ctrl+↓ / Ctrl+G (see stack.rs).
    pub stack: Vec<PathBuf>,
    /// When GitHub was last asked for a newer Duopane (seconds since 1970), and
    /// the newest version it found.
    pub last_update_check: Option<i64>,
    pub newest_release: Option<String>,
    /// Mounts Duopane unmounted, to offer mounting them again.
    pub remounts: Vec<crate::places::Remount>,
    /// Folder path -> how much it's used.
    pub folders: BTreeMap<String, Visits>,
    /// Masks used with "Select by mask" (numpad +), most recent first.
    pub masks: Vec<String>,
    /// SFTP servers and Windows shares connected to from the drive menu, most
    /// recent first.
    pub sftp: Vec<String>,
    /// The default file manager before Duopane was made it, to go back to.
    pub previous_file_manager: Option<String>,
    /// Custom command title -> its questions' last answers, by label.
    pub answers: BTreeMap<String, BTreeMap<String, String>>,
    /// The User Menu on Shift+Alt+F1–F12 (Shift+Alt+↑/↓ changes it).
    pub user_menu: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            left_path: None,
            right_path: None,
            left_sort: SortKey::Name,
            left_ascending: true,
            right_sort: SortKey::Name,
            right_ascending: true,
            left_then: None,
            right_then: None,
            pane_split: 0.5,
            columns: ColumnWidths::default(),
            volume: 0.8,
            stack: Vec::new(),
            last_update_check: None,
            newest_release: None,
            remounts: Vec::new(),
            folders: BTreeMap::new(),
            masks: Vec::new(),
            sftp: Vec::new(),
            previous_file_manager: None,
            answers: BTreeMap::new(),
            user_menu: None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Visits {
    /// One per visit, scaled down now and then (see `MAX_TOTAL`).
    pub score: f32,
    /// The last visit, in seconds since 1970.
    pub last: i64,
}

/// The history as older versions kept it in the settings file.
#[derive(Deserialize, Default)]
#[serde(default)]
struct OldHistory {
    visited: BTreeMap<String, u32>,
    mask_history: Vec<String>,
    sftp_recent: Vec<String>,
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl State {
    /// Follows the XDG idea of "state": `~/.local/state/duopane/state.json`.
    pub fn file() -> PathBuf {
        dirs::state_dir()
            .or_else(dirs::config_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("duopane")
            .join("state.json")
    }

    pub fn load() -> State {
        if let Ok(text) = fs::read_to_string(Self::file()) {
            return serde_json::from_str(&text).unwrap_or_default();
        }
        // The first start since state got its own file: older versions kept it
        // all in the settings file. Written at once, before the settings file
        // can be saved without it.
        let Ok(text) = fs::read_to_string(Settings::file()) else { return State::default() };
        let s = Self::from_old_settings(&text, now());
        let _ = crate::settings::write_file(&Self::file(), &s.to_text());
        s
    }

    fn from_old_settings(text: &str, now: i64) -> State {
        let mut s: State = serde_json::from_str(text).unwrap_or_default();
        let old: OldHistory = serde_json::from_str(text).unwrap_or_default();
        s.folders = old.visited.into_iter().map(|(k, n)| (k, Visits { score: n as f32, last: now })).collect();
        s.masks = old.mask_history;
        s.sftp = old.sftp_recent;
        s
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn visit(&mut self, path: &Path, now: i64) {
        let total: f32 = self.folders.values().map(|v| v.score).sum();
        if total + 1.0 > MAX_TOTAL {
            let f = 0.9 * MAX_TOTAL / total;
            self.folders.values_mut().for_each(|v| v.score *= f);
            self.folders.retain(|_, v| v.score >= 1.0 || now - v.last < KEEP_SECS);
        }
        let v = self.folders.entry(path.display().to_string()).or_insert(Visits { score: 0.0, last: now });
        v.score += 1.0;
        v.last = now;
    }

    /// How highly a folder ranks in Go to: often and lately both count (zoxide's
    /// "frecency").
    pub fn rank(v: &Visits, now: i64) -> f32 {
        let age = now - v.last;
        let recent = if age < 3_600 {
            4.0
        } else if age < 86_400 {
            2.0
        } else if age < 604_800 {
            0.5
        } else {
            0.25
        };
        v.score * recent
    }

    /// Puts `item` first in a most-recent-first list of at most `keep`.
    pub fn remember(list: &mut Vec<String>, item: &str, keep: usize) {
        list.retain(|x| x != item);
        list.insert(0, item.to_string());
        list.truncate(keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folders_fade_and_the_list_stays_small() {
        let mut h = State::default();
        let t = 100_000_000;
        let month_ago = t - 30 * 86_400;
        for i in 0..3000 {
            h.visit(Path::new(&format!("/once/{i}")), month_ago);
        }
        for _ in 0..50 {
            h.visit(Path::new("/often"), month_ago);
        }
        h.visit(Path::new("/today"), t);
        for i in 0..500 {
            h.visit(Path::new(&format!("/also-today/{i}")), t);
        }
        let total: f32 = h.folders.values().map(|v| v.score).sum();
        assert!(total <= MAX_TOTAL, "{total}");
        assert!(h.folders.len() < 1000, "{}", h.folders.len());
        assert!(!h.folders.contains_key("/once/0"), "visited once, long ago: forgotten");
        assert!(h.folders.contains_key("/often"), "visited often: kept");
        assert!(h.folders.contains_key("/today"), "visited this week: kept, however faint");

        // Used a lot long ago, or a little just now.
        let old = Visits { score: 20.0, last: t - 30 * 86_400 };
        let new = Visits { score: 3.0, last: t - 60 };
        assert!(State::rank(&new, t) > State::rank(&old, t));
    }

    #[test]
    fn state_moves_out_of_old_settings() {
        let old = r#"{
            "left_path": "/home/me/Music",
            "pane_split": 0.3,
            "stack": ["/home/me/a.txt"],
            "volume": 0.5,
            "visited": { "/home/me/Music": 7 },
            "mask_history": ["*.jpg"],
            "sftp_recent": ["nas"],
            "font_size": 18.0
        }"#;
        let s = State::from_old_settings(old, 5);
        assert_eq!(s.left_path.as_deref(), Some(Path::new("/home/me/Music")));
        assert_eq!(s.pane_split, 0.3);
        assert_eq!(s.stack, [PathBuf::from("/home/me/a.txt")]);
        assert_eq!(s.volume, 0.5);
        assert_eq!(s.folders["/home/me/Music"], Visits { score: 7.0, last: 5 });
        assert_eq!(s.masks, ["*.jpg"]);
        assert_eq!(s.sftp, ["nas"]);
        // The settings keep what's theirs, and no longer write the rest.
        let settings: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(settings.font_size, 18.0);
        let text = settings.to_text();
        for gone in ["left_path", "pane_split", "\"stack\"", "volume", "visited", "mask_history", "sftp_recent"] {
            assert!(!text.contains(gone), "{gone} still in the settings");
        }
    }
}
