//! The settings file, stored as readable JSON so it can be edited by hand
//! (command palette: "Edit settings file").

use crate::pane::SortKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// A command you define yourself, run through the shell.
///
/// Placeholders in `run` are replaced with shell-quoted values:
/// `{path}` the item under the cursor, `{dir}` this pane's folder,
/// `{other}` the other pane's folder, `{selected}` all selected items.
/// The same values are also available as the environment variables
/// `DUOPANE_PATH`, `DUOPANE_DIR`, `DUOPANE_OTHER` and `DUOPANE_SELECTED` (one per line).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CustomCommand {
    pub title: String,
    pub run: String,
    #[serde(default)]
    pub keys: Vec<String>,
}

/// A lister plugin: a command that turns a file into text or a picture for F3.
///
/// `{file}` in `command` is replaced with the shell-quoted path (also in `$DUOPANE_FILE`).
/// `output` is "text" (the command prints text; `syntax` picks code colouring, e.g. "md")
/// or "image" (the command prints a PNG/JPEG picture).
/// A colour for files of your own choosing, e.g. `{ "extensions": "blend fbx",
/// "color": "#ff8800" }`. Extensions are separated by spaces or commas; a whole
/// name ("Makefile") works too. These win over the built-in kinds.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct FileTypeColor {
    pub extensions: String,
    pub color: String,
}

impl FileTypeColor {
    /// The extensions, lower case, without leading dots.
    pub fn extension_list(&self) -> Vec<String> {
        self.extensions
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|e| e.trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ListerPlugin {
    pub name: String,
    pub extensions: Vec<String>,
    pub command: String,
    #[serde(default = "default_output")]
    pub output: String,
    #[serde(default)]
    pub syntax: String,
}

fn default_output() -> String {
    "text".into()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub left_path: Option<PathBuf>,
    pub right_path: Option<PathBuf>,
    pub show_hidden: bool,
    pub left_sort: SortKey,
    pub left_ascending: bool,
    pub right_sort: SortKey,
    pub right_ascending: bool,
    /// Second sorts (Ctrl+Shift+3–6), and whether they run ascending.
    pub left_then: Option<(SortKey, bool)>,
    pub right_then: Option<(SortKey, bool)>,
    /// Where the panes divide, as a share of the window for the left (or top) one.
    pub pane_split: f32,
    /// The panes one above the other instead of side by side.
    pub stacked_panes: bool,
    /// Widths of the Size and Modified columns (dragged in the column headers).
    pub columns: ColumnWidths,
    pub font_size: f32,
    /// Colour scheme name (see theme.rs), e.g. "Gruvbox Dark", "Nord".
    pub color_scheme: String,
    /// Single colour overrides: key -> "#rrggbb" (keys listed in theme.rs).
    pub custom_colors: BTreeMap<String, String>,
    /// Font family for the interface; empty = built-in.
    pub ui_font: String,
    /// Monospaced font family (lister text and hex); empty = built-in.
    pub mono_font: String,
    /// Font weights, 100 (thin) to 900 (black); 400 is regular, 700 bold.
    pub ui_font_weight: u16,
    pub mono_font_weight: u16,
    /// Lister: wrap long lines.
    pub lister_wrap: bool,
    /// Alternate the brightness of rows in the file lists.
    pub striped_rows: bool,
    /// Colour files by kind (pictures, music, archives…).
    pub color_file_types: bool,
    /// Your own file types and their colours (see `FileTypeColor`).
    pub file_type_colors: Vec<FileTypeColor>,
    /// How different striped rows look, in percent of the text colour laid over
    /// the background. None: the colour scheme's own (6 dark, 8 light).
    pub stripe_percent: Option<f32>,
    /// Show the function-key bar (F2 Rename, F3 View, ...) at the bottom.
    pub show_key_bar: bool,
    /// Show a ".." row at the top of every folder.
    pub show_dotdot: bool,
    /// A frame in the selection colour round the cursor bar on a selected item.
    pub cursor_frame: bool,
    /// Where Å, Ä, Ö and the like go when sorting by name: "Plain", "Swedish" or
    /// "Danish". None: follow the system's language.
    pub sort_language: Option<crate::pane::Collation>,
    /// Lister: playback volume, 0.0 to 1.0.
    pub volume: f32,
    pub confirm_delete: bool,
    /// Program used by "Edit" (F4). Empty: the system's default app.
    pub editor: String,
    /// Terminal used by "Open terminal here" (F9). Empty: detect one.
    pub terminal: String,
    pub bookmarks: Vec<PathBuf>,
    /// Files and folders gathered with Ctrl+↓ / Ctrl+G (see stack.rs).
    pub stack: Vec<PathBuf>,
    /// Whether what's on the stack is still there after a restart.
    pub keep_stack: bool,
    /// The language of the text, like "sv" (see lang/); empty = the system's.
    pub language: String,
    /// SFTP servers connected to from the drive menu, most recent first.
    pub sftp_recent: Vec<String>,
    /// Ask GitHub about once a day whether a newer Duopane is out (see update.rs).
    pub check_for_updates: bool,
    /// When that was last asked (seconds since 1970), and the newest version it found.
    pub last_update_check: Option<i64>,
    pub newest_release: Option<String>,
    /// Mounts Duopane unmounted, to offer mounting them again.
    pub remounts: Vec<crate::places::Remount>,
    /// Masks used with "Select by mask" (numpad +), most recent first.
    pub mask_history: Vec<String>,
    /// Folders you've opened and how often (used to rank "Go to").
    pub visited: BTreeMap<String, u32>,
    /// Override default shortcuts: command id -> list of keys, e.g. "copy": ["F5", "Ctrl+Shift+C"].
    pub key_bindings: BTreeMap<String, Vec<String>>,
    pub custom_commands: Vec<CustomCommand>,
    /// Extra viewers for the lister (F3), tried before the built-in ones.
    pub lister_plugins: Vec<ListerPlugin>,
}

/// Column widths in points; None: just wide enough for the text.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ColumnWidths {
    pub size: Option<f32>,
    pub date: Option<f32>,
}

/// The range of the "Row contrast" slider, in percent.
pub const STRIPE_MIN: f32 = 1.0;
pub const STRIPE_MAX: f32 = 30.0;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            left_path: None,
            right_path: None,
            show_hidden: false,
            left_sort: SortKey::Name,
            left_ascending: true,
            right_sort: SortKey::Name,
            right_ascending: true,
            left_then: None,
            right_then: None,
            pane_split: 0.5,
            stacked_panes: false,
            columns: ColumnWidths::default(),
            font_size: 14.0,
            color_scheme: crate::theme::DEFAULT_SCHEME.into(),
            custom_colors: BTreeMap::new(),
            ui_font: String::new(),
            mono_font: String::new(),
            ui_font_weight: 400,
            mono_font_weight: 400,
            lister_wrap: false,
            striped_rows: true,
            color_file_types: true,
            file_type_colors: Vec::new(),
            stripe_percent: None,
            show_key_bar: true,
            show_dotdot: true,
            cursor_frame: true,
            sort_language: None,
            volume: 0.8,
            confirm_delete: true,
            editor: String::new(),
            terminal: String::new(),
            bookmarks: Vec::new(),
            stack: Vec::new(),
            keep_stack: true,
            language: String::new(),
            sftp_recent: Vec::new(),
            check_for_updates: true,
            last_update_check: None,
            newest_release: None,
            remounts: Vec::new(),
            mask_history: Vec::new(),
            visited: BTreeMap::new(),
            key_bindings: BTreeMap::new(),
            lister_plugins: vec![ListerPlugin {
                name: "SVG picture".into(),
                extensions: vec!["svg".into(), "svgz".into()],
                command: "rsvg-convert --width 1600 --keep-aspect-ratio {file}".into(),
                output: "image".into(),
                syntax: String::new(),
            }],
            custom_commands: vec![CustomCommand {
                title: "Open this folder in the system file browser".into(),
                run: "xdg-open {dir}".into(),
                keys: vec![],
            }],
        }
    }
}

impl Settings {
    pub fn file() -> PathBuf {
        dirs::config_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("duopane")
            .join("settings.json")
    }

    /// Loads the settings; on a broken file returns defaults plus an error message.
    pub fn load() -> (Settings, Option<String>) {
        let path = Self::file();
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(mut s) => {
                    s.font_size = s.font_size.clamp(9.0, 32.0);
                    s.stripe_percent = s.stripe_percent.map(|p| p.clamp(STRIPE_MIN, STRIPE_MAX));
                    s.ui_font_weight = s.ui_font_weight.clamp(100, 900);
                    s.mono_font_weight = s.mono_font_weight.clamp(100, 900);
                    (s, None)
                }
                Err(e) => (Settings::default(), Some(tr!("settings-broken", error = e.to_string()))),
            },
            Err(_) => (Settings::default(), None),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::file();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn record_visit(&mut self, path: &std::path::Path) {
        let key = path.display().to_string();
        *self.visited.entry(key).or_insert(0) += 1;
        if self.visited.len() > 600 {
            // Forget the least-visited folders.
            let mut counts: Vec<(String, u32)> = self.visited.iter().map(|(k, v)| (k.clone(), *v)).collect();
            counts.sort_by_key(|(_, v)| *v);
            for (k, _) in counts.into_iter().take(100) {
                self.visited.remove(&k);
            }
        }
    }
}
