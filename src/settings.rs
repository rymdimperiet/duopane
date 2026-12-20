//! The settings file, stored as readable JSON so it can be edited by hand
//! (command palette: "Edit settings file").

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// A command you define yourself, run through the shell.
///
/// Placeholders in `run` are replaced with shell-quoted values:
/// `{path}` the item under the cursor, `{name}` / `{stem}` its name (without
/// the extension), `{dir}` this pane's folder, `{other}` the other pane's
/// folder, `{selected}` all selected items. The same values are also available
/// as the environment variables `DUOPANE_PATH`, `DUOPANE_NAME`, `DUOPANE_STEM`,
/// `DUOPANE_DIR`, `DUOPANE_OTHER` and `DUOPANE_SELECTED` (one per line).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CustomCommand {
    pub title: String,
    pub run: String,
    #[serde(default)]
    pub keys: Vec<String>,
    /// Once for each selected file (`{path}` is that file), not once for all.
    #[serde(default, skip_serializing_if = "is_false")]
    pub each: bool,
    /// Show what it printed when it's done.
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_output: bool,
    /// Run in a terminal window (for commands that ask questions).
    #[serde(default, skip_serializing_if = "is_false")]
    pub terminal: bool,
    /// Turned off: kept, but not in the palette, and its keys do nothing.
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
    /// The file it's kept in (see command_files.rs); none for a new one.
    #[serde(skip)]
    pub file: Option<PathBuf>,
    /// The User Menu it's in (its folder), and its place there: 1 is
    /// Shift+Alt+F1. In a menu without a place, it has no key there.
    #[serde(skip)]
    pub menu: Option<String>,
    #[serde(skip)]
    pub slot: Option<u8>,
}

fn is_false(b: &bool) -> bool {
    !*b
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
    pub show_hidden: bool,
    /// The panes one above the other instead of side by side.
    pub stacked_panes: bool,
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
    /// Lister: the other pictures in the folder along the top (T).
    pub lister_strip: bool,
    /// Lister: a minimap of the whole text down the right-hand side (M).
    pub lister_map: bool,
    /// Lister: seconds each picture shows for in the slideshow (S).
    pub slideshow_secs: f32,
    /// Lister: how the music player goes on when a song ends.
    pub play_mode: crate::playlist::PlayMode,
    /// Rows the file lists scroll for a notch of the mouse wheel.
    pub wheel_rows: u32,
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
    /// Tooltips when the mouse rests on something (off for keyboard-only use).
    pub tooltips: bool,
    /// Where Å, Ä, Ö and the like go when sorting by name: "Plain", "Swedish" or
    /// "Danish". None: follow the system's language.
    pub sort_language: Option<crate::pane::Collation>,
    pub confirm_delete: bool,
    /// Program used by "Edit" (F4). Empty: the system's default app.
    pub editor: String,
    /// Terminal used by "Open terminal here" (F9). Empty: detect one.
    pub terminal: String,
    pub bookmarks: Vec<PathBuf>,
    /// Whether what's on the stack is still there after a restart.
    pub keep_stack: bool,
    /// The language of the text, like "sv" (see lang/); empty = the system's.
    pub language: String,
    /// Ask GitHub about once a day whether a newer Duopane is out (see update.rs).
    pub check_for_updates: bool,
    /// Go to also offers the folders zoxide knows (when it's installed).
    pub zoxide_in_go_to: bool,
    /// Inside a git repository: mark changed and new files, dim ignored ones,
    /// and show the branch in the path bar.
    pub git_marks: bool,
    /// Folders opened here are added to zoxide's list (off: it's zoxide's data).
    pub zoxide_add_visits: bool,
    /// Override default shortcuts: command id -> list of keys, e.g. "copy": ["F5", "Ctrl+Shift+C"].
    pub key_bindings: BTreeMap<String, Vec<String>>,
    /// Only read: older versions kept the custom commands here. They're moved
    /// into files of their own at start (command_files.rs), then left out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_commands: Vec<CustomCommand>,
    /// The files of the commands in no menu, in the order they're listed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_command_order: Vec<String>,
    /// The User Menus (folders in `commands/`), in the order Shift+Alt+↑/↓
    /// goes through them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub user_menus: Vec<String>,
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

/// Seconds a picture shows for in the slideshow, unless set otherwise, and
/// the range it can be set in.
pub const SLIDESHOW_DEFAULT: f32 = 4.0;
pub const SLIDESHOW_MIN: f32 = 0.5;
pub const SLIDESHOW_MAX: f32 = 600.0;

/// The range of the "Row contrast" slider, in percent.
pub const STRIPE_MIN: f32 = 1.0;
pub const STRIPE_MAX: f32 = 30.0;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_hidden: false,
            stacked_panes: false,
            font_size: 14.0,
            color_scheme: crate::theme::DEFAULT_SCHEME.into(),
            custom_colors: BTreeMap::new(),
            ui_font: String::new(),
            mono_font: String::new(),
            ui_font_weight: 400,
            mono_font_weight: 400,
            lister_wrap: false,
            lister_strip: true,
            lister_map: true,
            slideshow_secs: SLIDESHOW_DEFAULT,
            play_mode: Default::default(),
            wheel_rows: 3,
            striped_rows: true,
            color_file_types: true,
            file_type_colors: Vec::new(),
            stripe_percent: None,
            show_key_bar: true,
            show_dotdot: true,
            cursor_frame: true,
            tooltips: true,
            sort_language: None,
            confirm_delete: true,
            editor: String::new(),
            terminal: String::new(),
            bookmarks: Vec::new(),
            keep_stack: true,
            language: String::new(),
            check_for_updates: true,
            zoxide_in_go_to: true,
            git_marks: true,
            zoxide_add_visits: false,
            key_bindings: BTreeMap::new(),
            lister_plugins: vec![ListerPlugin {
                name: "SVG picture".into(),
                extensions: vec!["svg".into(), "svgz".into()],
                command: "rsvg-convert --width 1600 --keep-aspect-ratio {file}".into(),
                output: "image".into(),
                syntax: String::new(),
            }],
            custom_commands: Vec::new(),
            custom_command_order: Vec::new(),
            user_menus: Vec::new(),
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

    #[cfg(test)]
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Writes a whole file in one go: a crash midway leaves the old one, not half of each.
pub fn write_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}
