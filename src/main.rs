//! Duopane: a keyboard-driven dual-pane file manager.
//!
//! Module map (start reading here if you want to change something):
//! - `app.rs`      – app state, the per-frame loop and keyboard handling
//! - `actions.rs`  – what each command does; moving around in the panes. By topic
//!   in `actions/`: `transfer.rs` (copy, move, clipboard, drag), `files.rs`
//!   (rename, new, delete, archives), `viewer.rs`, `places.rs`, `stack.rs`,
//!   `palette.rs` (palette, Go to, keys), `programs.rs` (opening files, editor,
//!   terminal, custom commands), `look.rs` (settings, schemes, text size)
//! - `ui.rs`       – drawing the two panes. By topic in `ui/`: `bottom.rs`
//!   (status line, job queue, key bar), `path_bar.rs`, `rows.rs`, `columns.rs`,
//!   `tests.rs`
//! - `dialogs.rs`  – pop-up dialogs: the shared look and the smaller ones. By
//!   topic in `dialogs/`: `settings.rs` (F12), `batch_rename.rs`, `palette.rs`
//!   (command palette, Go to), `conflict.rs` (overwrite?), `menu.rs` (right
//!   click), `about.rs` (welcome, About), `custom_commands.rs` + `menu_tree.rs`
//!   (the User Menu dialog), `tests.rs`
//! - `commands.rs` – every command and its default shortcut (add your own here)
//! - `pane.rs`     – one folder listing: entries, loading, history. By topic in
//!   `pane/`: `reading.rs` (folders, archives, flat view), `selection.rs`
//!   (cursor, selecting, masks, quick find), `sorting.rs`, `sizes.rs` (folder
//!   sizes, free space), `tests.rs`
//! - `fs_ops.rs`   – copy / move / delete / pack / unpack, run in the background with progress
//! - `archive.rs`  – ZIP and TAR(.GZ) packing, unpacking and listing
//! - `settings.rs` – the settings file (bookmarks, key bindings, the User Menus' order)
//! - `state.rs`    – what's remembered: open folders, stack, visited folders
//! - `lister.rs`   – the F3 viewer (text, pictures, PDF, music, video); loading in
//!   `lister_load.rs`, playback in `media.rs`, web pages via `html.rs`, the
//!   picture strip along its top in `thumbs.rs`, the list of songs beside
//!   the music player in `playlist.rs`. By topic in `lister/`: `keys.rs`,
//!   `find.rs`, `text.rs` (text, Markdown, minimap), `pictures.rs` (pictures,
//!   PDFs), `player.rs` (music, video), `tests.rs`
//! - `rename.rs`   – batch rename patterns ([N], [E], [C], ...) and clash checks
//! - `fuzzy.rs`    – the fuzzy matcher used by "Go to" and the command palette
//! - `search.rs`   – finding files (plocate + a live walk); the dialog is `search_ui.rs`
//! - `docs.rs`     – the text inside PDF and Office files, for search and the viewer
//! - `extras.rs`   – programs used when installed (ffmpeg, poppler, ...), listed in Settings
//! - `places.rs`   – the drive menu (Alt+F1 / Alt+F2): places, drives, mounting;
//!   Windows shares in `smb.rs`
//! - `open_with.rs` – "Open with" (Ctrl+Enter): apps for a file from .desktop files and mimeapps.list
//! - `quickview.rs` – Quick view (Ctrl+Q): details of the item under the cursor
//! - `properties.rs` – Properties (Alt+Enter): details and permissions
//! - `stack.rs` – the stack (Ctrl+G): files gathered from anywhere, shown under the panes
//! - `checksum.rs` – SHA-256 checksums, checked against SHA256SUMS and the like
//! - `native_drag.rs` – drag and drop with other apps on Wayland
//! - `theme.rs`    – colours, fonts and sizes
//! - `schemes.rs`  – colour schemes as files (`themes/`, and your own)
//! - `script.rs`   – DUOPANE_SCRIPT (debug builds): keys and screenshots for seeing a change work
//! - `icons.rs`    – file-type icons (a few Nerd Font icons in assets/icons.ttf)
//! - `update.rs`   – asks GitHub once a day whether a newer version is out
//! - `zoxide.rs`   – Go to mixes in zoxide's folders; visits can be added to zoxide
//! - `custom.rs`   – running the user's own commands (output, once per file, refresh)
//! - `command_files.rs` – where they're kept: a file for each in `commands/`, a folder for each User Menu
//! - `git.rs`      – git marks on rows (changed, new, ignored) and the branch
//! - `filetypes.rs` – which kind a file is (picture, music, archive…), for its colour
//! - `i18n.rs`     – the text shown, looked up by key in `lang/*.ftl` (`tr`, `tr!`)
//! - `a11y.rs`     – what screen readers see of the painted lists
//! - `undo.rs`     – Ctrl+Z
//! - `crash.rs`    – crash.log, and telling about it at the next start
//! - `thumb_cache.rs` – the thumbnails programs share (~/.cache/thumbnails)
//! - `filemanager1.rs` – other apps' "Show in folder", over D-Bus

// Mounting, drive lists and Wayland drag and drop are Linux only; elsewhere
// their code is built but never called.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

// First, so `tr!` can be used in all the others.
#[macro_use]
mod i18n;
mod a11y;
mod actions;
mod app;
mod archive;
mod checksum;
mod commands;
mod crash;
mod dialogs;
mod docs;
mod extras;
mod filetypes;
#[cfg(target_os = "linux")]
mod filemanager1;
mod fs_ops;
mod html;
mod lister;
mod lister_load;
mod media;
#[cfg(target_os = "linux")]
mod native_drag;
mod open_with;
mod fuzzy;
mod icons;
mod pane;
mod pdf_find;
mod playlist;
mod places;
mod properties;
mod quickview;
mod rename;
mod search;
mod search_ui;
mod schemes;
#[cfg(debug_assertions)]
mod script;
mod settings;
mod smb;
mod shared_file;
mod stack;
mod state;
mod theme;
mod thumb_cache;
mod thumbs;
mod ui;
mod undo;
mod update;
mod zoxide;
mod git;
mod command_files;
mod custom;

#[cfg(test)]
#[test]
fn software_centres_know_this_version() {
    let info = include_str!("../packaging/io.github.rymdimperiet.duopane.metainfo.xml");
    let line = format!("<release version=\"{}\"", env!("CARGO_PKG_VERSION"));
    assert!(info.contains(&line), "add {line} date=\"…\"/> to the releases in packaging/*.metainfo.xml");
}

/// The window icon (also for viewers in windows of their own).
pub fn icon() -> Option<std::sync::Arc<eframe::egui::IconData>> {
    static ICON: std::sync::OnceLock<Option<std::sync::Arc<eframe::egui::IconData>>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| eframe::icon_data::from_png_bytes(include_bytes!("../packaging/duopane.png")).ok().map(std::sync::Arc::new)).clone()
}

fn main() -> eframe::Result<()> {
    crash::install();
    // Fonts are found and read while the window opens.
    theme::warm_up();
    // Optional: `duopane <left folder> [right folder]`
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    #[cfg(target_os = "linux")]
    let file_manager = filemanager1::start();

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Duopane")
        .with_app_id("duopane")
        .with_inner_size([1200.0, 760.0])
        .with_min_inner_size([640.0, 360.0]);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Duopane",
        options,
        Box::new(move |cc| {
            #[allow(unused_mut)]
            let mut app = app::App::new(cc, args);
            #[cfg(target_os = "linux")]
            {
                filemanager1::wake(&cc.egui_ctx);
                app.file_manager_rx = Some(file_manager);
            }
            Ok(Box::new(app))
        }),
    )
}
