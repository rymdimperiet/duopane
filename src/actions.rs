//! What each command does. `commands.rs` maps names and shortcuts to these.

use crate::i18n::tr;
use crate::app::{describe, subdirs, tilde, App, CmdRef, InputPurpose, Modal, MountJob};
use crate::dialogs::{dir_item, PaletteItem, PaletteKind, PaletteState, PaletteTarget};
use crate::fs_ops::{self, ConflictPolicy, JobSpec};
use crate::pane::SortKey;
use crate::settings::Settings;
use crate::theme;
use eframe::egui;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::mpsc;

mod files;
mod look;
mod palette;
mod places;
mod programs;
mod stack;
mod transfer;
mod viewer;

pub(crate) use files::restore_from_trash;
pub(crate) use programs::SpawnReaped;
pub use programs::{temp_area, temp_area_made};

impl App {
    /// The keyboard is in the stack's frame, so commands work on its items.
    pub(crate) fn on_stack(&self) -> bool {
        self.stack_view.focused && !self.state.stack.is_empty()
    }

    /// The item under the cursor: the stack's while it has the keyboard,
    /// otherwise the active pane's.
    pub(crate) fn cursor_item(&self) -> Option<crate::pane::Entry> {
        if !self.on_stack() {
            return self.panes[self.active].cursor_entry().cloned();
        }
        let p = self.state.stack.get(self.stack_view.cursor)?.clone();
        match self.stack_view.known(&p) {
            Some(found) => found,
            // Not looked at yet: ask now, but never wait long (a network folder).
            None => crate::pane::within(std::time::Duration::from_millis(300), move || crate::stack::entry_of(&p)).flatten(),
        }
    }

    /// The picked items (or the one under the cursor), from the stack or the pane.
    pub(crate) fn picked(&self) -> Vec<PathBuf> {
        if self.on_stack() {
            self.stack_view.targets(&self.state.stack)
        } else {
            self.panes[self.active].targets()
        }
    }

    /// Where a command's result goes (a copy, an archive): the other pane, or,
    /// from the stack, the active pane (the one with the border).
    pub(crate) fn dest_pane(&self) -> usize {
        if self.on_stack() { self.active } else { self.other() }
    }

    /// Opening a folder from the stack shows it in the active pane, and the
    /// keyboard goes along.
    fn open_folder(&mut self, path: &Path) {
        self.stack_view.focused = false;
        self.navigate(self.active, path);
    }

    pub fn open_cursor(&mut self, _ctx: &egui::Context) {
        self.open_item();
    }

    /// Enter: a folder or archive opens in the pane, a file in its app.
    pub(crate) fn open_item(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        let in_archive = self.in_archive();
        if e.is_dir {
            self.open_folder(&e.path);
        } else if !in_archive && crate::archive::is_archive(&e.path) {
            // Like Double Commander: step into the archive as if it were a folder.
            self.open_folder(&e.path);
            if self.panes[self.active].archive.is_some() {
            }
        } else {
            self.open_external_entry(&e);
        }
    }

    pub fn go_up(&mut self) {
        let r = self.panes[self.active].go_up();
        self.after_move(self.active, r);
    }

    /// The right-click menu, opened from the keyboard just below the cursor row.
    pub fn open_row_menu(&mut self) {
        let at = if self.on_stack() { self.stack_view.cursor_rect } else { self.panes[self.active].cursor_rect };
        let at = match (at, self.panes_rect) {
            (Some(r), _) => r.left_bottom() + egui::vec2(24.0, 2.0),
            (None, Some(r)) => r.center(),
            (None, None) => egui::pos2(100.0, 100.0),
        };
        self.open_row_menu_at(at);
    }

    /// The menu for the item under the cursor, at `at` (right-click, or below the row).
    pub(crate) fn open_row_menu_at(&mut self, at: egui::Pos2) {
        let Some(e) = self.cursor_item().filter(|e| !e.is_up()) else {
            if self.on_stack() {
                self.set_status(tr!("stack-gone"), true);
            }
            return;
        };
        let mut menu = crate::ui::row_menu(&e.name, e.is_dir, self.in_archive());
        if self.on_stack() {
            // From the stack, copies go to the pane with the border, and nothing is pasted here.
            menu.retain(|(id, _)| *id != "clip_paste");
            for (id, title) in &mut menu {
                match *id {
                    "copy" => *title = tr!("stack-menu-copy"),
                    "move" => *title = tr!("stack-menu-move"),
                    "copy_in_place" => *title = tr!("stack-menu-copy-in-place"),
                    _ => {}
                }
            }
            menu.insert(1, ("stack_reveal", tr!("stack-menu-reveal")));
            menu.insert(2, ("stack", tr!("stack-menu-take-off")));
        }
        let items = menu
            .into_iter()
            .map(|(id, title)| {
                let keys = self.commands.iter().position(|c| c.id == id).map(|i| self.keys_for(CmdRef::Builtin(i))).unwrap_or_default();
                crate::dialogs::MenuItem { id, title, keys }
            })
            .collect();
        self.modal = Some(Modal::RowMenu { at, selected: 0, items });
    }

    /// Commands that would change an archive being browsed say so instead.
    /// The files the commands work on are inside an archive (never so on the stack).
    pub(crate) fn in_archive(&self) -> bool {
        !self.on_stack() && self.panes[self.active].archive.is_some()
    }

    fn refuse_in_archive(&mut self, what: &str) -> bool {
        if self.in_archive() {
            self.set_status(tr!("refuse-archive", what = tr(what)), true);
            return true;
        }
        false
    }

    /// Commands that need one real folder say so while search results are shown.
    fn refuse_in_results(&mut self, what: &str) -> bool {
        if self.panes[self.active].results.is_some() {
            self.set_status(tr!("refuse-results", what = tr(what)), true);
            return true;
        }
        false
    }

    /// Ctrl+Shift+B: every file below this folder in one list, or back.
    pub fn flat_view(&mut self) {
        if self.refuse_in_archive("doing-flat-view") {
            return;
        }
        let i = self.active;
        let r = self.panes[i].toggle_flat();
        self.after_move(i, r);
    }

    /// Alt+Shift+Enter: what each folder here holds, in the size column.
    pub fn count_folder_sizes(&mut self) {
        self.panes[self.active].count_all_folders();
    }

    /// Ctrl+F: find files below the folder in the active pane.
    pub fn open_search(&mut self) {
        let folder = self.panes[self.active].real_dir();
        let d = crate::search_ui::SearchDialog::new(folder, &self.last_search, self.settings.show_hidden);
        self.modal = Some(Modal::Search(d));
    }

    fn refuse_other_in_archive(&mut self) -> bool {
        if self.panes[self.dest_pane()].archive.is_some() {
            let msg = if self.on_stack() { tr!("that-pane-in-archive") } else { tr!("other-pane-in-archive") };
            self.set_status(msg, true);
            return true;
        }
        false
    }

    /// Goes down into the folder under the cursor (files are left alone).
    pub fn enter_folder(&mut self) {
        let Some(e) = self.panes[self.active].cursor_entry().cloned() else { return };
        let into_archive = !e.is_dir && self.panes[self.active].archive.is_none() && crate::archive::is_archive(&e.path);
        if e.is_dir || into_archive {
            self.navigate(self.active, &e.path);
        }
    }

    /// Double Commander style "select/deselect by mask" (numpad + / -).
    pub fn ask_mask(&mut self, select: bool) {
        let last = self.state.masks.first().cloned().unwrap_or_else(|| "*".into());
        let n = last.chars().count();
        let title = if select { tr!("mask-select") } else { tr!("mask-deselect") };
        let mut hint = tr!("mask-hint");
        if self.state.masks.len() > 1 {
            hint = tr!("mask-recent", masks = self.state.masks.iter().take(5).cloned().collect::<Vec<_>>().join("   "));
        }
        self.modal = Some(Modal::Input {
            title,
            hint,
            text: last,
            purpose: InputPurpose::Mask { select },
            select_chars: Some(n),
            first: true,
        });
    }

    fn apply_mask(&mut self, select: bool, mask: &str) {
        crate::state::State::remember(&mut self.state.masks, mask, 20);
        self.dirty = true;
        let n = self.panes[self.active].select_by_mask(mask, select);
        if n == 0 {
            self.set_status(tr!("mask-no-match", mask = &mask), true);
        }
    }

    pub fn back(&mut self) {
        let r = self.panes[self.active].go_back();
        self.after_move(self.active, r);
    }

    pub fn forward(&mut self) {
        let r = self.panes[self.active].go_forward();
        self.after_move(self.active, r);
    }

    pub fn switch_pane(&mut self) {
        self.active = self.other();
        self.quick.clear();
    }

    pub fn go_home(&mut self) {
        if let Some(h) = dirs::home_dir() {
            self.navigate(self.active, &h);
        }
    }

    pub fn open_in(&mut self, side: usize) {
        let pane = &self.panes[self.active];
        let target = match pane.cursor_entry() {
            Some(e) if e.is_dir => e.path.clone(),
            _ => pane.path.clone(),
        };
        self.navigate(side, &target);
    }

    pub fn mirror(&mut self) {
        let p = self.panes[self.active].path.clone();
        let other = self.other();
        self.navigate(other, &p);
    }

    pub fn swap_panes(&mut self) {
        self.panes.swap(0, 1);
        self.active = self.other();
        self.dirty = true;
    }

    pub fn edit_path(&mut self) {
        let pane = &mut self.panes[self.active];
        pane.editing_path = Some(tilde(&pane.path));
    }

    pub fn toggle_hidden(&mut self) {
        self.settings.show_hidden = !self.settings.show_hidden;
        let show = self.settings.show_hidden;
        for p in &mut self.panes {
            p.set_show_hidden(show);
        }
        self.dirty = true;
    }

    pub fn reload_all(&mut self) {
        for p in &mut self.panes {
            p.reload();
        }
    }

    pub fn sort_by(&mut self, key: SortKey) {
        self.panes[self.active].set_sort(key);
        self.dirty = true;
    }

    /// Ctrl+Shift+3–6 / F3–F6: the second sort, for entries the first one calls equal.
    pub fn then_sort_by(&mut self, key: SortKey) {
        let pane = &mut self.panes[self.active];
        if pane.sort == key {
            return;
        }
        pane.set_then_sort(key);
        self.dirty = true;
    }

    /// Ctrl+B: bookmarks this folder, or takes the bookmark away again.
    pub fn toggle_bookmark(&mut self) {
        let p = self.panes[self.active].path.clone();
        let folder = crate::app::tilde(&p);
        if self.settings.bookmarks.contains(&p) {
            self.settings.bookmarks.retain(|b| b != &p);
            self.set_status(tr!("bookmark-removed", folder = folder), false);
        } else {
            self.settings.bookmarks.push(p);
            self.set_status(tr!("bookmark-added", folder = folder), false);
        }
        self.dirty = true;
    }

    pub fn remove_bookmark(&mut self) {
        let p = self.panes[self.active].path.clone();
        let before = self.settings.bookmarks.len();
        self.settings.bookmarks.retain(|b| b != &p);
        if self.settings.bookmarks.len() != before {
            self.dirty = true;
        } else {
            self.set_status(tr!("not-bookmarked"), true);
        }
    }

    fn ask(&mut self, title: String, hint: &str, text: String, purpose: InputPurpose, select_chars: Option<usize>) {
        self.modal = Some(Modal::Input { title, hint: hint.into(), text, purpose, select_chars, first: true });
    }

    /// Ctrl+J: opens the progress note up into a list of what's left to do.
    pub fn toggle_queue(&mut self) {
        if self.job.is_none() {
            return self.set_status(tr!("queue-nothing"), false);
        }
        self.queue_open = !self.queue_open;
    }

    pub fn cancel_job(&mut self) {
        self.queue.clear();
        if let Some(j) = &self.job {
            j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Called when a text dialog is confirmed.
    pub(crate) fn submit_input(&mut self, purpose: InputPurpose, text: String) {
        // A password is taken as typed, spaces and all.
        if let InputPurpose::SftpPassword { pane, target } = purpose {
            return self.connect_sftp(pane, target, Some(text));
        }
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        match purpose {
            InputPurpose::Sftp { pane } => self.connect_sftp(pane, text, None),
            InputPurpose::SftpPassword { .. } => {}
            InputPurpose::Rename(from) => self.rename(&from, &text),
            InputPurpose::NewFolder => {
                let path = self.resolve_input_path(&text);
                let new = fs_ops::first_missing(&path);
                let fresh = path.symlink_metadata().is_err();
                match std::fs::create_dir_all(&path) {
                    Ok(()) => {
                        if fresh {
                            self.remember_undo(crate::undo::Undo::Steps { what: tr!("undo-what-new-folder", name = text.as_str()), steps: vec![fs_ops::Step::Made(new, None)] });
                        }
                        let first = text.split('/').next().unwrap_or(&text).to_string();
                        let p = &mut self.panes[self.active];
                        p.reload();
                        p.set_cursor_to_name(&first);
                    }
                    Err(e) => self.set_status(tr!("couldnt-create-folder", error = e.to_string()), true),
                }
            }
            InputPurpose::NewFile => {
                let path = self.resolve_input_path(&text);
                let new = fs_ops::first_missing(&path);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match std::fs::File::create_new(&path) {
                    Ok(_) => {
                        // Undo takes it back while it's still empty (folders made for it with it).
                        let was = if new == path { fs_ops::stamp(&path) } else { None };
                        self.remember_undo(crate::undo::Undo::Steps { what: tr!("undo-what-new-file", name = text.as_str()), steps: vec![fs_ops::Step::Made(new, was)] });
                        let p = &mut self.panes[self.active];
                        p.reload();
                        if let Some(n) = path.file_name() {
                            p.set_cursor_to_name(&n.to_string_lossy());
                        }
                        self.edit_in_editor(&path);
                    }
                    Err(e) => self.set_status(tr!("couldnt-create-file", error = e.to_string()), true),
                }
            }
            InputPurpose::Transfer { mv, sources, from_stack } => self.prepare_transfer(mv, sources, &text, from_stack),
            InputPurpose::Extract { archive, items, base } => {
                let dest = self.resolve_input_path(&text);
                if let Err(e) = std::fs::create_dir_all(&dest) {
                    return self.set_status(tr!("couldnt-create", name = &text, error = e.to_string()), true);
                }
                self.start_job(JobSpec::Extract { archive, items, base, dest, policy: ConflictPolicy::Ask });
            }
            InputPurpose::Mask { select } => self.apply_mask(select, &text),
            InputPurpose::CopyInPlace(from) => self.copy_in_place(from, &text),
            InputPurpose::Link(sources) => self.make_links(&sources, &text),
        }
    }

}

impl App {

    /// Ctrl+S: typing narrows the list to matching names. Pressed again, typing
    /// goes back to jumping (the filter stays until Esc).
    pub fn toggle_filter(&mut self) {
        let pane = &mut self.panes[self.active];
        pane.filtering = !pane.filtering;
        self.quick.clear();
    }

    /// Shift+F2: selects what differs between the two panes (see `pane::compare`).
    pub fn compare_panes(&mut self) {
        let (l, r) = crate::pane::compare(&self.panes[0], &self.panes[1]);
        if l.is_empty() && r.is_empty() {
            self.set_status(tr!("compare-same"), false);
        }
        self.panes[0].selected = l;
        self.panes[1].selected = r;
    }

    /// Alt+Plus / Alt+Minus.
    pub fn select_same_type(&mut self, on: bool) {
        self.panes[self.active].select_same_type(on);
    }

    /// Moves the cursor in the active pane, and the other pane's list scrolls
    /// along by as much as this one does (its cursor carried along at the
    /// edge): for going down two similar folders side by side.
    pub fn move_both(&mut self, delta: isize) {
        self.stack_view.focused = false;
        let row = crate::theme::row_height(self.settings.font_size);
        let (a, o) = (self.active, 1 - self.active);
        let before = self.panes[a].scroll_to.unwrap_or(self.panes[a].scroll_offset);
        self.panes[a].move_cursor(delta, false);
        let after = self.panes[a].offset_showing_cursor(row);
        self.panes[a].scroll_by(after - before, row);
        self.panes[a].scroll_to_cursor = false;
        self.panes[o].scroll_by(after - before, row);
        self.line_up_rows(row);
        self.panes[o].keep_cursor_in_view(row);
    }

    /// Scrolls the other pane to the nearest place where its rows line up
    /// with the active pane's: keeping the cursor row whole can leave a list
    /// part of a row down, and the two would drift apart.
    pub(crate) fn line_up_rows(&mut self, row: f32) {
        let (a, o) = (self.active, 1 - self.active);
        let lead = self.panes[a].scroll_to.unwrap_or(self.panes[a].scroll_offset);
        let p = &mut self.panes[o];
        let at = p.scroll_to.unwrap_or(p.scroll_offset);
        let part = lead.rem_euclid(row);
        let lined = (((at - part) / row).round() * row + part).clamp(0.0, p.max_offset(row));
        // Only when off: setting it also stops any scrolling egui has under way.
        if (lined - at).abs() > 0.5 {
            p.scroll_to = Some(lined);
        }
    }

}
