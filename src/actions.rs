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

    /// Open with the system's app, even archives (in the Shift+Enter menu).
    pub fn open_external(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        if e.is_dir {
            return self.open_folder(&e.path);
        }
        self.open_external_entry(&e);
    }

    fn open_external_entry(&mut self, e: &crate::pane::Entry) {
        let Some(path) = self.materialize(&e.path) else { return };
        // The app the menus name as "Open (…)", so what they say is what happens.
        if let Some(app) = crate::open_with::default_app(&e.name, e.is_dir) {
            return self.launch_with(&app, &[path]);
        }
        match open::that_detached(&path) {
            Ok(()) => {},
            Err(err) => self.set_status(tr!("couldnt-open", name = &e.name, error = err.to_string()), true),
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

    /// "Open with": the apps for the selected files (or the one under the cursor),
    /// the default first, then every other app.
    pub fn open_with(&mut self) {
        let pane = &self.panes[self.active];
        let on_stack = self.on_stack();
        let picked: Vec<(PathBuf, String, bool)> = self
            .picked()
            .into_iter()
            .map(|p| {
                let known = if on_stack { self.stack_view.known(&p).flatten() } else { pane.entries.iter().find(|e| e.path == p).cloned() };
                let is_dir = known.map_or_else(|| p.is_dir(), |e| e.is_dir);
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (p, name, is_dir)
            })
            .collect();
        if picked.is_empty() {
            return;
        }
        let mut files = Vec::new();
        for (p, _, _) in &picked {
            let Some(real) = self.materialize(p) else { return };
            files.push(real);
        }
        let types: Vec<(String, bool)> = picked.iter().map(|(_, n, d)| (n.clone(), *d)).collect();
        let c = crate::open_with::choices(&crate::open_with::Dirs::system(), &types);
        if c.suggested.is_empty() && c.others.is_empty() {
            return self.set_status(tr!("open-with-no-apps"), true);
        }
        let files = std::sync::Arc::new(files);
        let mut base = Vec::new();
        for (i, app) in c.suggested.iter().enumerate() {
            let detail = if i == 0 && c.has_default { tr!("open-with-default") } else { tr!("open-with-suggested") };
            base.push(PaletteItem { title: app.name.clone(), detail, target: PaletteTarget::App(app.clone(), files.clone()), boost: 1000 - i as i32 });
        }
        for app in &c.others {
            base.push(PaletteItem { title: app.name.clone(), detail: String::new(), target: PaletteTarget::App(app.clone(), files.clone()), boost: 0 });
        }
        let what = if picked.len() == 1 { format!("\"{}\"", picked[0].1) } else { tr!("count-items", count = picked.len()) };
        let mut st = PaletteState::new(PaletteKind::OpenWith, base);
        st.hint = Some(tr!("open-with-hint", what = what));
        self.modal = Some(Modal::Palette(st));
    }

    pub(crate) fn launch_with(&mut self, app: &crate::open_with::DesktopApp, files: &[PathBuf]) {
        let dir = files.first().and_then(|f| f.parent()).map(Path::to_path_buf).unwrap_or_else(|| self.panes[self.active].real_dir());
        for argv in crate::open_with::command_lines(app, files) {
            let argv = if crate::open_with::needs_terminal(app) {
                match self.in_terminal(argv) {
                    Some(a) => a,
                    None => return self.set_status(tr!("no-terminal"), true),
                }
            } else {
                argv
            };
            let mut cmd = Process::new(&argv[0]);
            cmd.args(&argv[1..]).current_dir(&dir);
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
            if let Err(e) = cmd.spawn_reaped() {
                return self.set_status(tr!("couldnt-start", name = &app.name, error = e.to_string()), true);
            }
        }
    }

    /// A command line wrapped to run in a terminal window (for apps marked Terminal=true).
    fn in_terminal(&self, argv: Vec<String>) -> Option<Vec<String>> {
        let configured = if !self.settings.terminal.trim().is_empty() {
            Some(self.settings.terminal.clone())
        } else {
            std::env::var("TERMINAL").ok().filter(|t| !t.is_empty())
        };
        if let Some(t) = configured {
            let script = format!("{t} -e \"$@\"");
            return Some(["sh", "-c", &script, "sh"].iter().map(|s| s.to_string()).chain(argv).collect());
        }
        let (term, flag): (&str, &[&str]) = [
            ("xdg-terminal-exec", &[][..]),
            ("konsole", &["-e"][..]),
            ("kgx", &["--"][..]),
            ("gnome-terminal", &["--"][..]),
            ("xfce4-terminal", &["-x"][..]),
            ("kitty", &[][..]),
            ("alacritty", &["-e"][..]),
            ("foot", &[][..]),
            ("wezterm", &["start", "--"][..]),
            ("tilix", &["-e"][..]),
            ("xterm", &["-e"][..]),
        ]
        .into_iter()
        .find(|(t, _)| crate::lister_load::have(t))?;
        Some(std::iter::once(term).chain(flag.iter().copied()).map(String::from).chain(argv).collect())
    }

    /// A real file for an entry: entries inside an archive are unpacked to a temporary folder.
    pub(crate) fn materialize(&mut self, path: &Path) -> Option<PathBuf> {
        let pane = &self.panes[self.active];
        let Some(a) = &pane.archive else { return Some(path.to_path_buf()) };
        let inner = pane.inner_path(path)?;
        let file = a.file.clone();
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        let out = match temp_area() {
            Ok(t) => t.join(n.to_string()).join(name),
            Err(e) => {
                self.set_status(tr!("couldnt-unpack-it", error = e.to_string()), true);
                return None;
            }
        };
        match crate::archive::extract_one(&file, &inner, &out) {
            Ok(()) => Some(out),
            Err(e) => {
                self.set_status(tr!("couldnt-unpack-it", error = e.to_string()), true);
                None
            }
        }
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

    /// Alt+F1 / Alt+F2: the drive menu for one pane.
    pub fn open_places(&mut self, ctx: &egui::Context, pane: usize) {
        let places = crate::places::gather(&self.settings.bookmarks, &self.state.sftp, &self.state.remounts);
        let here = [self.panes[0].real_dir(), self.panes[1].real_dir()];
        self.modal = Some(Modal::Places(crate::places::PlacesMenu::new(pane, places, here, ctx)));
    }

    pub(crate) fn places_outcome(&mut self, o: crate::places::PlacesOutcome) {
        use crate::places::PlacesOutcome;
        match o {
            PlacesOutcome::Open(pane, dir) => {
                self.active = pane;
                self.navigate(pane, &dir);
            }
            PlacesOutcome::Mount(pane, place) => {
                if self.mount_job.is_some() {
                    return self.set_status(tr!("drive-busy"), true);
                }
                self.set_status(tr!("mounting", name = &place.name), false);
                self.mount_job = Some(MountJob { pane, name: place.name.clone(), sftp: None, rx: crate::places::mount(&place) });
            }
            PlacesOutcome::Sftp(pane, target) => self.connect_sftp(pane, target, None),
            PlacesOutcome::AskSftp(pane) => {
                let last = self.state.sftp.iter().find(|t| !crate::smb::is_share(t)).cloned().unwrap_or_default();
                let n = last.chars().count();
                self.ask(tr!("sftp-title"), &tr!("sftp-hint"), last, InputPurpose::Sftp { pane }, Some(n));
            }
            PlacesOutcome::AskSmb(pane) => {
                let last = self.state.sftp.iter().find(|t| crate::smb::is_share(t)).cloned().unwrap_or_else(|| "//".into());
                let n = last.chars().count();
                self.ask(tr!("smb-title"), &tr!("smb-hint"), last, InputPurpose::Sftp { pane }, Some(n));
            }
            PlacesOutcome::ForgetMount(point) => {
                self.state.remounts.retain(|r| r.point != point);
                self.dirty = true;
            }
            PlacesOutcome::Forget(target) => {
                self.state.sftp.retain(|t| *t != target);
                self.dirty = true;
            }
            PlacesOutcome::Unmount(place) => {
                if self.mount_job.is_some() {
                    return self.set_status(tr!("drive-busy"), true);
                }
                // A pane showing the drive would keep it busy.
                if let Some(point) = &place.path {
                    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
                    for i in 0..2 {
                        if self.panes[i].real_dir().starts_with(point) {
                            self.navigate(i, &home);
                        }
                    }
                }
                self.set_status(tr!("unmounting", name = &place.name), false);
                self.mount_job = Some(MountJob { pane: self.active, name: place.name.clone(), sftp: None, rx: crate::places::unmount(&place) });
            }
            PlacesOutcome::Close => {}
        }
    }

    /// Mounts an SFTP server with sshfs (asking for a password if its keys
    /// aren't enough), or a Windows share (see `smb.rs`).
    pub(crate) fn connect_sftp(&mut self, pane: usize, target: String, password: Option<String>) {
        if self.mount_job.is_some() {
            return self.set_status(tr!("drive-busy"), true);
        }
        let smb = crate::smb::is_share(&target);
        let name = if smb { crate::smb::Share::parse(&target).map(|s| s.label()) } else { crate::places::Target::parse(&target).map(|t| t.label) };
        let name = match name {
            Ok(n) => n,
            Err(e) => return self.set_status(e, true),
        };
        self.set_status(tr!("connecting", name = &name), false);
        let rx = if smb { crate::smb::mount(&target, password) } else { crate::places::sftp_mount(&target, password) };
        self.mount_job = Some(MountJob { pane, name, sftp: Some(target), rx });
    }

    pub(crate) fn mount_done(&mut self, job: MountJob, r: Result<crate::places::Done, crate::places::MountError>) {
        use crate::places::{Done, MountError};
        match r {
            Ok(Done::Mounted(dir)) => {
                // (A server opens at home, inside its mount.)
                self.state.remounts.retain(|r| !dir.starts_with(&r.point));
                if let Some(t) = job.sftp {
                    // Most recent first; a handful is plenty.
                    crate::state::State::remember(&mut self.state.sftp, &t, 10);
                    self.dirty = true;
                    self.dirty = true;
                }
                self.active = job.pane;
                self.navigate(job.pane, &dir);
            }
            Ok(Done::Unmounted(again)) => {
                if let Some(r) = again {
                    self.state.remounts.retain(|x| x.point != r.point);
                    self.state.remounts.insert(0, r);
                    self.state.remounts.truncate(10);
                    self.dirty = true;
                }
                self.set_status(tr!("unmounted", name = &job.name), false);
            }
            Err(MountError::NeedsPassword) => {
                let Some(target) = job.sftp else { return };
                self.status = None;
                let hint = if crate::smb::is_share(&target) { tr!("smb-password-hint") } else { tr!("sftp-password-hint") };
                self.ask(tr!("sftp-password", name = &job.name), &hint, String::new(), InputPurpose::SftpPassword { pane: job.pane, target }, None);
            }
            Err(MountError::Failed(e)) => self.set_status(tr!("couldnt-open", name = &job.name, error = e.to_string()), true),
        }
    }

    /// Shows `path` in its folder, with the cursor on it.
    pub(crate) fn jump_to(&mut self, path: &Path) {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return };
        let name = name.to_string_lossy().into_owned();
        self.navigate(self.active, dir);
        self.panes[self.active].set_cursor_to_name(&name);
    }

    fn refuse_other_in_archive(&mut self) -> bool {
        if self.panes[self.dest_pane()].archive.is_some() {
            let msg = if self.on_stack() { tr!("that-pane-in-archive") } else { tr!("other-pane-in-archive") };
            self.set_status(msg, true);
            return true;
        }
        false
    }

    /// From Find files: the viewer at the line where the text was found.
    pub(crate) fn view_found(&mut self, path: &Path, line: usize, text: String) {
        let mut l = crate::lister::Lister::open(path, crate::lister_load::Mode::Text, self.settings.lister_wrap, self.settings.lister_plugins.clone());
        l.show_found(line, text);
        l.show_map = self.settings.lister_map;
        self.lister = Some(l);
    }

    /// F3: opens the lister on the file under the cursor.
    pub fn view_file(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        // A folder shows as a tree of everything below it.
        if e.is_dir && self.in_archive() {
            return self.set_status(tr!("archive-folder-enter"), true);
        }
        crate::lister_load::set_tree_hidden(self.settings.show_hidden);
        let Some(path) = self.materialize(&e.path) else { return };
        self.open_lister(&path, crate::lister_load::Mode::Auto, None);
    }

    /// The viewer on `path`. Pictures in a pane get the strip of the other
    /// pictures there, songs the list of the other songs; `old` is the viewer
    /// shown so far, whose strip or list is kept when it's the same folder.
    fn open_lister(&mut self, path: &Path, mode: crate::lister_load::Mode, old: Option<crate::lister::Lister>) {
        let folder = self.lister_folder();
        self.lister = Some(self.new_lister(path, mode, old, folder.as_ref()));
    }

    /// The folder the viewer's file is in and its files, in the active pane's
    /// order: what N/P, the picture strip and the playlist go through. None on
    /// the stack or in an archive.
    pub(crate) fn lister_folder(&self) -> Option<(PathBuf, Vec<PathBuf>)> {
        let pane = &self.panes[self.active];
        (!self.on_stack() && pane.archive.is_none()).then(|| (pane.path.clone(), pane.entries.iter().filter(|e| !e.is_dir).map(|e| e.path.clone()).collect()))
    }

    /// A viewer on `path`, with the strip of the other pictures in `folder`,
    /// or the list of its other songs. `old` is the viewer shown so far: its
    /// strip or list is kept when it's the same folder, and its window.
    pub(crate) fn new_lister(&self, path: &Path, mode: crate::lister_load::Mode, old: Option<crate::lister::Lister>, folder: Option<&(PathBuf, Vec<PathBuf>)>) -> crate::lister::Lister {
        // The old one goes first, so its music stops before the next starts.
        let (old_strip, old_list, uid, detached) = match old {
            Some(mut l) => (l.strip.take(), l.playlist.take(), l.uid, l.detached),
            None => (None, None, egui::Id::unique("lister"), false),
        };
        let mut l = crate::lister::Lister::open(path, mode, self.settings.lister_wrap, self.settings.lister_plugins.clone());
        l.uid = uid;
        l.detached = detached;
        l.show_strip = self.settings.lister_strip;
        l.show_map = self.settings.lister_map;
        let Some((dir, files)) = folder else { return l };
        if crate::thumbs::is_picture(path) {
            let pictures: Vec<PathBuf> = files.iter().filter(|p| crate::thumbs::is_picture(p)).cloned().collect();
            if let Some(current) = pictures.iter().position(|p| p == path) {
                l.strip = Some(match old_strip {
                    Some(mut s) if s.folder == *dir => {
                        s.update(pictures, current);
                        s
                    }
                    _ => crate::thumbs::Strip::new(dir.clone(), pictures, current),
                });
            }
        }
        if crate::playlist::is_music(path) {
            let tracks: Vec<PathBuf> = files.iter().filter(|p| crate::playlist::is_music(p)).cloned().collect();
            if let Some(current) = tracks.iter().position(|p| p == path) {
                l.playlist = Some(match old_list {
                    Some(mut p) if p.folder == *dir => {
                        p.update(tracks, current);
                        p
                    }
                    _ => crate::playlist::Playlist::new(dir.clone(), tracks, current),
                });
            }
        }
        l
    }

    /// The viewer's Detach button: it goes on in a window of its own, with the
    /// folder as it is now, and Duopane's window shows the panes again.
    pub(crate) fn detach_lister(&mut self) {
        let Some(mut l) = self.lister.take() else { return };
        self.detached_count += 1;
        l.detach(egui::Id::unique(("lister", self.detached_count)));
        let folder = self.lister_folder();
        self.detached.push(crate::app::Detached { viewport: egui::ViewportId::from_hash_of(l.uid), lister: l, folder, volume: self.state.volume });
    }

    /// Which file a viewer in a window of its own goes on to: as in Duopane's
    /// window, but through the folder it was detached with, leaving the panes alone.
    pub(crate) fn detached_next(d: &crate::app::Detached, action: &crate::lister::ListerAction) -> Option<(PathBuf, crate::lister_load::Mode)> {
        use crate::lister::ListerAction as A;
        let l = &d.lister;
        let step = |i: Option<usize>, dir: isize| i.and_then(|i| i.checked_add_signed(dir));
        let path = match action {
            A::Show(i) => l.strip.as_ref().and_then(|s| s.pictures.get(*i).cloned()),
            A::Track(i) => l.playlist.as_ref().and_then(|p| p.tracks.get(*i).cloned()),
            A::Next | A::Prev => {
                let dir = if *action == A::Next { 1 } else { -1 };
                match (&l.playlist, &d.folder) {
                    // Music steps through the songs only.
                    (Some(p), _) => step(Some(p.current), dir).and_then(|i| p.tracks.get(i).cloned()),
                    (None, Some((_, files))) => step(files.iter().position(|f| *f == l.path), dir).and_then(|i| files.get(i).cloned()),
                    (None, None) => None,
                }
            }
            A::None | A::Close | A::Detach | A::CopyFile => None,
        }?;
        let hex = l.mode == crate::lister_load::Mode::Hex && matches!(action, A::Next | A::Prev);
        Some((path, if hex { l.mode } else { crate::lister_load::Mode::Auto }))
    }

    /// A song picked in the viewer's playlist, or the next one when a song ends.
    pub(crate) fn lister_play_track(&mut self, i: usize) {
        let Some(path) = self.lister.as_ref().and_then(|l| l.playlist.as_ref()).and_then(|p| p.tracks.get(i).cloned()) else { return };
        let pane = &mut self.panes[self.active];
        if let Some(at) = pane.entries.iter().position(|e| e.path == path) {
            pane.set_cursor(at);
        }
        let old = self.lister.take();
        self.open_lister(&path, crate::lister_load::Mode::Auto, old);
    }

    /// A picture clicked in the viewer's strip.
    pub(crate) fn lister_show_picture(&mut self, i: usize) {
        let Some(path) = self.lister.as_ref().and_then(|l| l.strip.as_ref()).and_then(|s| s.pictures.get(i).cloned()) else { return };
        let pane = &mut self.panes[self.active];
        if let Some(at) = pane.entries.iter().position(|e| e.path == path) {
            pane.set_cursor(at);
        }
        let old = self.lister.take();
        self.open_lister(&path, crate::lister_load::Mode::Auto, old);
    }

    /// Lister N / P: view the next or previous file in the folder.
    pub(crate) fn lister_step(&mut self, dir: isize) {
        let mode = self.lister.as_ref().map(|l| l.mode).unwrap_or(crate::lister_load::Mode::Auto);
        let mode = if mode == crate::lister_load::Mode::Hex { mode } else { crate::lister_load::Mode::Auto };
        if self.on_stack() {
            // The next (or previous) file on the stack, skipping folders.
            let stack = &self.state.stack;
            let mut i = self.stack_view.cursor as isize;
            let path = loop {
                i += dir;
                if i < 0 || i >= stack.len() as isize {
                    return;
                }
                let p = &stack[i as usize];
                if self.stack_view.known(p).flatten().is_some_and(|e| !e.is_dir) {
                    break p.clone();
                }
            };
            self.stack_view.cursor = i as usize;
            let mut l = crate::lister::Lister::open(&path, mode, self.settings.lister_wrap, self.settings.lister_plugins.clone());
            l.show_map = self.settings.lister_map;
            self.lister = Some(l);
            return;
        }
        // Music steps through the songs only (past the cover pictures and such).
        if let Some(list) = self.lister.as_ref().and_then(|l| l.playlist.as_ref()) {
            let i = list.current as isize + dir;
            if i >= 0 && (i as usize) < list.tracks.len() {
                self.lister_play_track(i as usize);
            }
            return;
        }
        let pane = &mut self.panes[self.active];
        let n = pane.entries.len() as isize;
        let mut i = pane.cursor as isize;
        loop {
            i += dir;
            if i < 0 || i >= n {
                return;
            }
            if !pane.entries[i as usize].is_dir {
                break;
            }
        }
        pane.set_cursor(i as usize);
        let virt = pane.entries[i as usize].path.clone();
        let Some(path) = self.materialize(&virt) else { return };
        let old = self.lister.take();
        self.open_lister(&path, mode, old);
    }

    /// Alt+F5: pack the selection into an archive, Double Commander style.
    pub fn ask_pack(&mut self) {
        if self.refuse_in_archive("doing-packing") || self.refuse_other_in_archive() {
            return;
        }
        let sources = self.picked();
        if sources.is_empty() {
            return self.set_status(tr!("nothing-to-pack"), true);
        }
        let name = if sources.len() == 1 {
            let s = &sources[0];
            if s.is_dir() {
                s.file_name().map(|n| n.to_string_lossy().into_owned())
            } else {
                s.file_stem().map(|n| n.to_string_lossy().into_owned())
            }
        } else if self.on_stack() {
            Some("stack".to_string())
        } else {
            self.panes[self.active].path.file_name().map(|n| n.to_string_lossy().into_owned())
        }
        .unwrap_or_else(|| "archive".into());
        let dir = self.panes[self.dest_pane()].path.clone();
        let format = crate::archive::Format::Zip;
        let path = tilde(&dir.join(format!("{name}.{}", format.ext())));
        self.modal = Some(Modal::Pack { path, format, level: 6, separate: false, delete_after: false, sources, first: true });
    }

    /// Turns the Pack dialog's choices into background jobs.
    pub(crate) fn submit_pack(&mut self, path: &str, format: crate::archive::Format, level: u32, separate: bool, delete_after: bool, sources: Vec<PathBuf>) {
        let archive = self.resolve_input_path(path);
        let Some(dir) = archive.parent().map(Path::to_path_buf) else { return };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.set_status(tr!("couldnt-create", name = dir.display().to_string(), error = e.to_string()), true);
        }
        if separate && sources.len() > 1 {
            for s in sources {
                let name = s.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let archive = dir.join(format!("{name}.{}", format.ext()));
                self.start_job(JobSpec::Pack { sources: vec![s], archive, format, level, delete_after });
            }
        } else {
            self.start_job(JobSpec::Pack { sources, archive, format, level, delete_after });
        }
    }

    /// Alt+F9: unpack the selected archives.
    pub fn ask_unpack(&mut self) {
        if self.refuse_in_archive("doing-unpacking-nested") || self.refuse_other_in_archive() {
            return;
        }
        let archives: Vec<PathBuf> = self.picked().into_iter().filter(|p| crate::archive::is_archive(p)).collect();
        if archives.is_empty() {
            return self.set_status(tr!("unpack-what"), true);
        }
        let dest = tilde(&self.panes[self.dest_pane()].path);
        self.modal = Some(Modal::Unpack { archives, dest, into_folder: true, first: true });
    }

    pub(crate) fn submit_unpack(&mut self, archives: Vec<PathBuf>, dest: &str, into_folder: bool) {
        let dest = self.resolve_input_path(dest);
        if let Err(e) = std::fs::create_dir_all(&dest) {
            return self.set_status(tr!("couldnt-create", name = dest.display().to_string(), error = e.to_string()), true);
        }
        self.start_job(JobSpec::Unpack { archives, dest, into_folder, policy: ConflictPolicy::Ask });
    }

    /// Ctrl+M: rename many files at once with patterns.
    pub fn ask_batch_rename(&mut self) {
        if self.refuse_in_archive("doing-renaming") || self.refuse_in_results("doing-batch-rename") {
            return;
        }
        let pane = &self.panes[self.active];
        let chosen: Vec<&crate::pane::Entry> = if pane.selected.is_empty() {
            pane.entries.iter().filter(|e| !e.is_up()).collect()
        } else {
            pane.entries.iter().filter(|e| pane.selected.contains(&e.name)).collect()
        };
        if chosen.is_empty() {
            return self.set_status(tr!("nothing-to-rename"), true);
        }
        let items: Vec<crate::rename::Item> =
            chosen.iter().map(|e| crate::rename::Item { name: e.name.clone(), is_dir: e.is_dir, modified: e.modified }).collect();
        let dir = pane.path.clone();
        let taken: std::collections::HashSet<&str> = items.iter().map(|i| i.name.as_str()).collect();
        // Every other name in the folder, hidden ones too, so clashes are caught.
        let others = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !taken.contains(n.as_str())).collect())
            .unwrap_or_default();
        let parent = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let rules = crate::rename::Rules { parent, ..Default::default() };
        self.modal = Some(Modal::BatchRename { dir, items, others, rules, editor: None, first: true });
    }

    /// Renames in two steps (to temporary names, then to the new ones) so names can be swapped.
    /// Never renames over a file that's there: one whose new name (and old
    /// name) has been taken keeps its temporary name, and the error says which.
    /// Returns the (new, old) pairs that succeeded, and any errors.
    pub(crate) fn rename_pairs(dir: &Path, pairs: &[(String, String)]) -> (Vec<(String, String)>, Vec<String>) {
        let mut errors = Vec::new();
        let mut temps = Vec::new();
        for (i, (old, _)) in pairs.iter().enumerate() {
            let tmp = format!(".duopane-rename-{}-{i}", std::process::id());
            match std::fs::rename(dir.join(old), dir.join(&tmp)) {
                Ok(()) => temps.push(Some(tmp)),
                Err(e) => {
                    errors.push(format!("{old}: {e}"));
                    temps.push(None);
                }
            }
        }
        let mut done = Vec::new();
        for ((old, new), tmp) in pairs.iter().zip(temps) {
            let Some(tmp) = tmp else { continue };
            match fs_ops::rename_no_replace(&dir.join(&tmp), &dir.join(new)) {
                Ok(()) => done.push((new.clone(), old.clone())),
                Err(e) => {
                    let e = if e.kind() == std::io::ErrorKind::AlreadyExists { tr!("batch-exists") } else { e.to_string() };
                    if fs_ops::rename_no_replace(&dir.join(&tmp), &dir.join(old)).is_ok() {
                        errors.push(format!("{old} → {new}: {e}"));
                    } else {
                        errors.push(tr!("rename-kept-as", old = old.as_str(), new = new.as_str(), error = e, tmp = tmp.as_str()));
                    }
                }
            }
        }
        (done, errors)
    }

    pub(crate) fn apply_batch_rename(&mut self, dir: PathBuf, olds: Vec<String>, news: Vec<String>) {
        let pairs: Vec<(String, String)> = olds.into_iter().zip(news).filter(|(o, n)| o != n).collect();
        if pairs.is_empty() {
            return self.set_status(tr!("batch-no-change"), true);
        }
        let (done, errors) = Self::rename_pairs(&dir, &pairs);
        let n = done.len();
        self.remember_undo(crate::undo::Undo::Renamed { dir, pairs: done });
        self.reload_all();
        if errors.is_empty() {
        } else {
            self.set_status(tr!("batch-some-failed", done = n, failed = errors.len()), true);
            self.modal = Some(Modal::Message { title: tr!("batch-failed-title"), text: errors.join("\n") });
        }
    }

    /// "Save as a scheme" in Settings: what's on screen (the scheme and your
    /// own colours over it) becomes a scheme file of its own, which is then
    /// picked, and your own colours (now in it) are cleared. Returns whether the
    /// settings changed.
    pub(crate) fn save_scheme(&mut self) -> bool {
        let scheme = crate::theme::scheme_in_use(&self.settings);
        match crate::schemes::save_new(&scheme) {
            Ok((name, file)) => {
                crate::schemes::reload();
                self.settings.color_scheme = name;
                let mut probe = scheme;
                self.settings.custom_colors.retain(|k, _| !probe.set(k, egui::Color32::BLACK));
                self.set_status(tr!("scheme-saved", file = crate::app::tilde(&file)), false);
                true
            }
            Err(e) => {
                self.set_status(tr!("scheme-save-failed", error = e), true);
                false
            }
        }
    }

    /// Opens the folder for your own scheme files (made if it isn't there).
    pub(crate) fn open_schemes_folder(&mut self) {
        let Some(dir) = crate::schemes::user_dir() else { return };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.set_status(tr!("scheme-save-failed", error = e.to_string()), true);
        }
        let _ = open::that_detached(&dir);
    }

    /// F12: colour scheme and fonts.
    pub fn open_appearance(&mut self, ctx: &egui::Context) {
        // Scheme files, and the extras, may have been added or changed since.
        crate::schemes::reload();
        crate::extras::check(ctx);
        self.modal = Some(Modal::Appearance { ui_filter: String::new(), mono_filter: String::new() });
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

    pub fn copy_paths(&mut self, ctx: &egui::Context) {
        let targets = self.picked();
        if targets.is_empty() {
            return;
        }
        let text = targets.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        ctx.copy_text(text);
    }

    /// Ctrl+C / Ctrl+X: puts the selected files on the clipboard; Ctrl+V copies
    /// them (or, after Ctrl+X, moves them) into the folder in the active pane.
    /// On Wayland they go on the system clipboard as files, so they can be pasted
    /// into other apps too; elsewhere their paths go on it as text.
    pub fn clip_files(&mut self, ctx: &egui::Context, cut: bool) {
        if self.in_archive() {
            return self.set_status(tr!("clipboard-archive"), true);
        }
        let paths = self.picked();
        if paths.is_empty() {
            return;
        }
        self.clip_paths(ctx, paths, cut);
    }

    /// Puts `paths` on the clipboard: as files on Wayland, as text elsewhere.
    /// Also Ctrl+C in the viewer, for the file shown.
    pub(crate) fn clip_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, cut: bool) {
        #[cfg(target_os = "linux")]
        let as_files = self.native_drag.as_ref().is_some_and(|nd| nd.set_clipboard(&paths, cut));
        #[cfg(not(target_os = "linux"))]
        let as_files = false;
        if !as_files {
            ctx.copy_text(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"));
        }
        self.clip = Some(crate::app::Clip { paths, cut });
    }

    /// Ctrl+V: pastes files from the clipboard into the folder in the active pane.
    pub fn paste_files(&mut self) {
        // The same Ctrl+V can be reported twice (by egui and by the Wayland
        // keyboard); one paste is enough.
        if self.last_paste.elapsed() < std::time::Duration::from_millis(400) {
            return;
        }
        self.last_paste = std::time::Instant::now();
        if self.refuse_in_archive("doing-pasting") || self.refuse_in_results("doing-pasting") {
            return;
        }
        let dest = self.panes[self.active].real_dir();
        // On Wayland, read the system clipboard (files copied in other apps too);
        // the answer is picked up in `poll_background`.
        #[cfg(target_os = "linux")]
        if let Some(nd) = &self.native_drag {
            self.paste_rx = Some((dest, nd.read_clipboard()));
            return;
        }
        match self.clip.clone() {
            Some(c) => self.paste_into(c, &dest),
            None => self.set_status(tr!("nothing-to-paste"), true),
        }
    }

    /// Copies (or moves, when cut) clipboard files into `dest`, through the usual
    /// copy / move job (with its questions when something's already there).
    pub(crate) fn paste_into(&mut self, clip: crate::app::Clip, dest: &Path) {
        let paths: Vec<PathBuf> = clip.paths.into_iter().filter(|p| p.symlink_metadata().is_ok()).collect();
        if paths.is_empty() {
            return self.set_status(tr!("clipboard-gone"), true);
        }
        if clip.cut {
            // Moved once; the clipboard no longer offers them.
            self.clip = None;
            #[cfg(target_os = "linux")]
            if let Some(nd) = &self.native_drag {
                nd.forget_cut();
            }
        }
        self.prepare_transfer(clip.cut, paths, &dest.to_string_lossy(), false);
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

    pub fn ask_transfer(&mut self, mv: bool) {
        if self.on_stack() {
            // From the stack: to the pane with the border.
            let paths = self.picked();
            return self.stack_action(crate::stack::StackAction::Send { to: self.active, mv, paths });
        }
        let sources = self.panes[self.active].targets();
        if sources.is_empty() {
            return self.set_status(tr!("nothing-to-copy"), true);
        }
        if self.refuse_other_in_archive() {
            return;
        }
        let dest = self.panes[self.other()].path.clone();
        self.ask_transfer_to(mv, sources, &dest, Some(self.active), false);
    }

    /// The Copy / Move dialog for `sources`, with `dest` filled in. `from` is the
    /// pane they come from, if any (files dropped in from another app have none).
    fn ask_transfer_to(&mut self, mv: bool, sources: Vec<PathBuf>, dest: &Path, from: Option<usize>, from_stack: bool) {
        let dest = tilde(dest);
        if let Some((pane, a)) = from.map(|i| &self.panes[i]).and_then(|p| p.archive.as_ref().map(|a| (p, a))) {
            if mv {
                return self.set_status(tr!("move-out-of-archive"), true);
            }
            let items: Vec<String> = sources.iter().filter_map(|p| pane.inner_path(p)).collect();
            let base = pane.inner_path(&pane.path).unwrap_or_default();
            let purpose = InputPurpose::Extract { archive: a.file.clone(), items, base };
            let title = tr!("extract-to", what = describe(&sources));
            return self.ask(title, &tr!("hint-folder"), dest, purpose, None);
        }
        let title = if mv { tr!("move-to", what = describe(&sources)) } else { tr!("copy-to", what = describe(&sources)) };
        self.ask(title, &tr!("hint-folder-or-name"), dest, InputPurpose::Transfer { mv, sources, from_stack }, None);
    }

    /// Ctrl+Shift+S: asks where to put symbolic links to the files picked,
    /// the other pane's folder filled in.
    pub fn ask_link(&mut self) {
        let sources = self.picked();
        if sources.is_empty() {
            return self.set_status(tr!("nothing-to-link"), true);
        }
        if self.in_archive() || self.panes[self.dest_pane()].archive.is_some() {
            return self.set_status(tr!("no-links-in-archive"), true);
        }
        let dest = tilde(&self.panes[self.dest_pane()].path);
        self.ask(tr!("link-to", what = describe(&sources)), &tr!("hint-folder-or-name"), dest, InputPurpose::Link(sources), None);
    }

    /// Makes the links asked for in `ask_link`: into a folder under their own
    /// names, or one link under the name typed. Nothing already there is replaced.
    pub(crate) fn make_links(&mut self, sources: &[PathBuf], text: &str) {
        let dest = self.resolve_input_path(text);
        let items: Vec<(&PathBuf, PathBuf)> = if dest.is_dir() {
            sources.iter().filter_map(|s| s.file_name().map(|n| (s, dest.join(n)))).collect()
        } else if sources.len() == 1 && dest.parent().is_some_and(Path::is_dir) {
            vec![(&sources[0], dest.clone())]
        } else {
            return self.set_status(tr!("no-such-folder", path = &text), true);
        };
        let mut made = Vec::new();
        let mut failed = Vec::new();
        for (target, link) in items {
            let name = link.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match fs_ops::make_link(target, &link) {
                Ok(()) => made.push(link),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => failed.push(tr!("already-exists", name = &name)),
                Err(e) => failed.push(tr!("couldnt-link", name = &name, error = e.to_string())),
            }
        }
        for p in &mut self.panes {
            p.reload();
        }
        // The cursor goes to the first new link, in a pane showing its folder.
        if let Some(first) = made.first() {
            let folder = first.parent().map(Path::to_path_buf);
            let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            for p in &mut self.panes {
                if Some(p.real_dir()) == folder {
                    p.set_cursor_to_name(&name);
                }
            }
        }
        let steps = made.iter().map(|l| fs_ops::Step::Made(l.clone(), None)).collect();
        self.remember_undo(crate::undo::Undo::Steps { what: tr!("links-made", count = made.len()), steps });
        if failed.is_empty() {
            self.set_status(tr!("links-made", count = made.len()), false);
        } else {
            self.set_status(failed.join(", "), true);
        }
    }

    /// Files dragged with the mouse and dropped on a pane or a folder in one.
    /// Opens the Copy (or, with Shift, Move) dialog with the destination filled in,
    /// so a stray drop never moves anything by itself.
    pub(crate) fn drop_files(&mut self, from: Option<usize>, to: usize, sources: Vec<PathBuf>, dest: PathBuf, mv: bool) {
        if self.panes[to].archive.is_some() {
            return self.set_status(tr!("into-archive"), true);
        }
        // Dropped on itself, or into the folder it's already in: nothing to do.
        let sources: Vec<PathBuf> = sources.into_iter().filter(|s| *s != dest && s.parent() != Some(dest.as_path())).collect();
        if sources.is_empty() {
            return;
        }
        if let Some(i) = from {
            self.active = i;
        }
        self.ask_transfer_to(mv, sources, &dest, from, false);
    }

    /// Hands the selected files to a small drag-source window (ripdrag or
    /// dragon-drop), from which they can be dragged into other apps.
    pub fn drag_out(&mut self) {
        let targets = self.picked();
        if targets.is_empty() {
            return self.set_status(tr!("nothing-to-drag"), true);
        }
        // Not plain "dragon": on KDE that's the Dragon Player video player.
        let Some(helper) = ["ripdrag", "dragon-drop", "xdragon"].into_iter().find(|c| crate::lister_load::have(c)) else {
            return self.set_status(tr!("drag-needs-helper"), true);
        };
        let mut paths = Vec::new();
        for t in &targets {
            match self.materialize(t) {
                Some(p) => paths.push(p),
                None => return,
            }
        }
        // Both helpers take these: close after one drag, and (for several files)
        // drag them all at once instead of one by one.
        let mut cmd = Process::new(helper);
        cmd.arg("--and-exit");
        if paths.len() > 1 {
            cmd.arg("--all-compact");
        }
        match cmd.args(&paths).spawn_reaped() {
            Ok(()) => {},
            Err(e) => self.set_status(tr!("couldnt-start", name = helper, error = e.to_string()), true),
        }
    }

    pub fn ask_rename(&mut self) {
        if self.refuse_in_archive("doing-renaming") {
            return;
        }
        // With several files selected, rename them all at once (not in search
        // results: batch rename works on one folder).
        let pane = &self.panes[self.active];
        if !self.on_stack() && pane.selected.len() > 1 && pane.results.is_none() {
            return self.ask_batch_rename();
        }
        let Some(e) = self.cursor_item().filter(|e| !e.is_up()) else { return };
        // The file's own name (in search results, entries are named by their path).
        let name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(e.name);
        // Pre-select the name without its extension.
        let stem_len = match name.rfind('.') {
            Some(i) if i > 0 && !e.is_dir => name[..i].chars().count(),
            _ => name.chars().count(),
        };
        let title = tr!("rename-to", name = &name);
        self.ask(title, &tr!("hint-new-name"), name, InputPurpose::Rename(e.path), Some(stem_len));
    }

    pub fn ask_new_folder(&mut self) {
        if self.refuse_in_archive("doing-making-folder") || self.refuse_in_results("doing-making-folder") {
            return;
        }
        self.ask(tr!("new-folder"), &tr!("new-folder-hint"), String::new(), InputPurpose::NewFolder, None);
    }

    pub fn ask_new_file(&mut self) {
        if self.refuse_in_archive("doing-making-file") || self.refuse_in_results("doing-making-file") {
            return;
        }
        self.ask(tr!("new-file"), &tr!("new-file-hint"), String::new(), InputPurpose::NewFile, None);
    }

    pub fn edit_cursor(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        if e.is_dir {
            return self.set_status(tr!("folder-enter"), true);
        }
        let in_archive = self.in_archive();
        let Some(path) = self.materialize(&e.path) else { return };
        self.edit_in_editor(&path);
        if in_archive {
            self.set_status(tr!("edit-temp-copy"), false);
        }
    }

    pub(crate) fn edit_in_editor(&mut self, path: &Path) {
        let res = if self.settings.editor.trim().is_empty() {
            open::that_detached(path).map_err(|e| e.to_string())
        } else {
            Process::new("sh")
                .arg("-c")
                .arg(format!("{} \"$1\"", self.settings.editor))
                .arg("sh")
                .arg(path)
                .spawn_reaped()
                .map_err(|e| e.to_string())
        };
        if let Err(e) = res {
            self.set_status(tr!("couldnt-open-editor", error = e.to_string()), true);
        }
    }

    pub fn ask_delete(&mut self, permanent: bool) {
        if self.refuse_in_archive("doing-deleting") {
            return;
        }
        let paths = self.picked();
        if paths.is_empty() {
            return;
        }
        let what = describe(&paths);
        let spec = JobSpec::Delete { paths, permanent };
        if !permanent && !self.settings.confirm_delete {
            return self.start_job(spec);
        }
        let (title, message, button) = if permanent {
            (tr!("delete-title"), tr!("delete-question", what = &what), tr!("delete-button"))
        } else {
            (tr!("trash-title"), tr!("trash-question", what = &what), tr!("trash-title"))
        };
        self.modal = Some(Modal::Confirm {
            title,
            message,
            buttons: vec![(button, Some(crate::app::Confirmed::Job(spec))), (tr!("cancel"), None)],
            focus: 0,
        });
    }

    pub fn open_terminal(&mut self) {
        let dir = self.panes[self.active].real_dir();
        let configured = if !self.settings.terminal.trim().is_empty() {
            Some(self.settings.terminal.clone())
        } else {
            std::env::var("TERMINAL").ok().filter(|t| !t.is_empty())
        };
        let res = match configured {
            Some(t) => Process::new("sh").arg("-c").arg(t).current_dir(&dir).spawn_reaped(),
            None => {
                let candidates = [
                    "x-terminal-emulator", "kgx", "gnome-terminal", "konsole", "xfce4-terminal", "kitty",
                    "alacritty", "foot", "wezterm", "tilix", "xterm",
                ];
                match candidates.iter().find(|c| crate::lister_load::have(c)) {
                    Some(t) => Process::new(t).current_dir(&dir).spawn_reaped(),
                    None => return self.set_status(tr!("no-terminal"), true),
                }
            }
        };
        if let Err(e) = res {
            self.set_status(tr!("couldnt-open-terminal", error = e.to_string()), true);
        }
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

    pub fn edit_settings(&mut self) {
        if let Err(e) = self.save_files() {
            self.set_status(e, true);
        }
        self.edit_in_editor(&Settings::file());
    }

    pub fn reload_settings(&mut self, ctx: &egui::Context) {
        crate::schemes::reload();
        let (s, err) = Settings::load();
        self.files.0.reset(&s);
        self.settings = s;
        self.apply_settings(ctx);
        if let Some(e) = err {
            self.set_status(e, true);
        }
    }

    /// Settings another window or an editor changed, found while saving.
    pub(crate) fn apply_merged_settings(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.settings_merged) {
            self.apply_settings(ctx);
        }
    }

    /// Brings everything in line with `self.settings` after it was replaced.
    fn apply_settings(&mut self, ctx: &egui::Context) {
        theme::apply(ctx, &self.settings);
        crate::pane::set_collation(self.settings.sort_language);
        self.set_language();
        let show = self.settings.show_hidden;
        for p in &mut self.panes {
            p.show_dotdot = self.settings.show_dotdot;
            p.resort_names();
            p.set_show_hidden(show);
        }
        self.rebuild_bindings();
    }

    pub fn change_font(&mut self, ctx: &egui::Context, delta: f32) {
        self.settings.font_size = (self.settings.font_size + delta).clamp(9.0, 32.0);
        theme::apply(ctx, &self.settings);
        self.dirty = true;
    }

    pub fn show_help(&mut self) {
        let mut lines = vec![
            tr!("help-move"),
            tr!("help-select"),
            tr!("help-numpad"),
            tr!("help-mouse-buttons"),
            tr!("help-type"),
            tr!("help-escape"),
            tr!("help-click"),
            String::new(),
        ];
        for (i, c) in self.commands.iter().enumerate() {
            let keys = self.keys_for(CmdRef::Builtin(i));
            if !keys.is_empty() {
                lines.push(format!("{keys}: {}", c.title));
            }
        }
        lines.push(String::new());
        lines.push(tr!("help-settings-file", path = Settings::file().display().to_string()));
        self.modal = Some(Modal::Message { title: tr!("help-title"), text: lines.join("\n") });
    }

    pub fn open_palette(&mut self) {
        let mut base = Vec::new();
        for (i, c) in self.commands.iter().enumerate() {
            let r = CmdRef::Builtin(i);
            base.push(PaletteItem { title: c.title.to_string(), detail: self.keys_for(r), target: PaletteTarget::Cmd(r), boost: 0 });
        }
        for (i, c) in self.settings.custom_commands.iter().enumerate() {
            let r = CmdRef::Custom(i);
            base.push(PaletteItem { title: c.title.clone(), detail: self.keys_for(r), target: PaletteTarget::Cmd(r), boost: 0 });
        }
        self.modal = Some(Modal::Palette(PaletteState::new(PaletteKind::Commands, base)));
    }

    /// A new key for a command, from the palette (F2). Only keys that differ from
    /// the defaults go into the settings file, so later versions' new defaults
    /// still arrive. A key another command had is taken from it.
    pub(crate) fn rebind(&mut self, cmd: CmdRef, r: crate::dialogs::Rebind) {
        use crate::dialogs::Rebind;
        let mut note = None;
        let keys = match r {
            Rebind::Default => None,
            Rebind::Clear => Some(Vec::new()),
            Rebind::Set(s) => {
                if let Some(&other) = self.bindings.get(&s).filter(|&&o| o != cmd) {
                    let label = s.label();
                    let rest: Vec<String> = self.current_keys(other).into_iter().filter(|k| crate::commands::Shortcut::parse(k) != Some(s)).collect();
                    self.set_keys(other, Some(rest));
                    note = Some(tr!("key-taken-from", key = &label, command = self.command_title(other)));
                }
                Some(vec![s.label()])
            }
        };
        self.set_keys(cmd, keys);
        self.rebuild_bindings();
        self.dirty = true;
        let shown = self.keys_for(cmd);
        let msg = tr!("keys-now", command = self.command_title(cmd), keys = if shown.is_empty() { tr!("keys-none") } else { shown });
        self.set_status(note.map_or(msg.clone(), |n| format!("{msg}. {n}")), false);
    }

    fn command_title(&self, c: CmdRef) -> String {
        match c {
            CmdRef::Builtin(i) => self.commands[i].title.clone(),
            CmdRef::Custom(i) => self.settings.custom_commands.get(i).map(|c| c.title.clone()).unwrap_or_default(),
        }
    }

    /// A command's keys as written (its own, or the defaults).
    fn current_keys(&self, c: CmdRef) -> Vec<String> {
        match c {
            CmdRef::Builtin(i) => {
                let cmd = &self.commands[i];
                self.settings.key_bindings.get(cmd.id).cloned().unwrap_or_else(|| cmd.keys.iter().map(|k| k.to_string()).collect())
            }
            CmdRef::Custom(i) => self.settings.custom_commands.get(i).map(|c| c.keys.clone()).unwrap_or_default(),
        }
    }

    /// Sets a command's keys; None means the defaults. Keys the same as the
    /// defaults aren't written down.
    fn set_keys(&mut self, c: CmdRef, keys: Option<Vec<String>>) {
        match c {
            CmdRef::Builtin(i) => {
                let cmd = &self.commands[i];
                let default: Vec<String> = cmd.keys.iter().map(|k| k.to_string()).collect();
                match keys.filter(|k| *k != default) {
                    Some(k) => self.settings.key_bindings.insert(cmd.id.to_string(), k),
                    None => self.settings.key_bindings.remove(cmd.id),
                };
            }
            CmdRef::Custom(i) => {
                if let Some(cc) = self.settings.custom_commands.get_mut(i) {
                    cc.keys = keys.unwrap_or_default();
                }
            }
        }
    }

    /// "Go to": bookmarks and often-visited folders rank first.
    pub fn open_goto(&mut self, _ctx: &egui::Context) {
        fn add(found: &mut BTreeMap<PathBuf, i32>, p: PathBuf, boost: i32) {
            let e = found.entry(p).or_insert(i32::MIN);
            *e = (*e).max(boost);
        }
        let mut found: BTreeMap<PathBuf, i32> = BTreeMap::new();
        for b in &self.settings.bookmarks {
            add(&mut found, b.clone(), 400);
        }
        let now = crate::state::now();
        for (k, v) in &self.state.folders {
            let rank = crate::state::State::rank(v, now);
            add(&mut found, PathBuf::from(k), 40 + ((1.0 + rank).ln() * 60.0) as i32);
        }
        let home = dirs::home_dir();
        if let Some(h) = &home {
            add(&mut found, h.clone(), 60);
        }
        for pane in &self.panes {
            for a in pane.path.ancestors().skip(1) {
                add(&mut found, a.to_path_buf(), 25);
            }
        }
        add(&mut found, PathBuf::from("/"), 0);
        // zoxide's folders, ranked like our own by its scores: the copy read
        // in the background (at start, and after each Go to, for the next).
        if self.settings.zoxide_in_go_to {
            for (p, score) in crate::zoxide::known(std::time::Duration::from_millis(300)) {
                add(&mut found, p, 40 + ((1.0 + score).ln() * 60.0) as i32);
            }
            crate::zoxide::refresh();
        }
        // Subfolders, and leaving out folders that are gone, need the disk, which
        // can hang on a network folder whose server has gone: then the list is
        // shown without them.
        let panes: Vec<(PathBuf, bool)> = self.panes.iter().map(|p| (p.path.clone(), p.show_hidden)).collect();
        let quick = found.clone();
        let looked = crate::pane::within(std::time::Duration::from_millis(400), move || {
            if let Some(h) = &home {
                for d in subdirs(h, false) {
                    add(&mut found, d, 20);
                }
            }
            for (path, hidden) in &panes {
                for d in subdirs(path, *hidden) {
                    add(&mut found, d, 30);
                }
            }
            for root in ["/media", "/mnt", "/run/media"] {
                for d in subdirs(Path::new(root), false) {
                    add(&mut found, d.clone(), 15);
                    for dd in subdirs(&d, false) {
                        add(&mut found, dd, 15);
                    }
                }
            }
            found.into_iter().filter(|(p, _)| p.is_dir()).collect::<Vec<_>>()
        });
        let found = looked.unwrap_or_else(|| quick.into_iter().collect());
        let base: Vec<PaletteItem> = found.into_iter().map(|(p, boost)| dir_item(p, boost)).collect();
        self.modal = Some(Modal::Palette(PaletteState::new(PaletteKind::GoTo, base)));
    }

    /// Runs one of the user's own commands from the settings file.
    pub(crate) fn run_custom(&mut self, i: usize) {
        let Some(c) = self.settings.custom_commands.get(i).cloned() else { return };
        let pane = &self.panes[self.active];
        let path = self.cursor_item().map(|e| e.path.display().to_string()).unwrap_or_default();
        let dir = pane.path.display().to_string();
        let other = self.panes[self.other()].path.display().to_string();
        let selected: Vec<String> = self.picked().iter().map(|p| p.display().to_string()).collect();
        let all = selected.iter().map(|s| shell_quote(s)).collect::<Vec<_>>().join(" ");
        let cmd = fill_placeholders(&c.run, &[("{path}", shell_quote(&path)), ("{dir}", shell_quote(&dir)), ("{other}", shell_quote(&other)), ("{selected}", all)]);
        let res = Process::new("sh")
            .arg("-c")
            .arg(&cmd)
            .current_dir(&pane.path)
            .env("DUOPANE_PATH", &path)
            .env("DUOPANE_DIR", &dir)
            .env("DUOPANE_OTHER", &other)
            .env("DUOPANE_SELECTED", selected.join("\n"))
            .spawn_reaped();
        match res {
            Ok(_) => {},
            Err(e) => self.set_status(tr!("custom-failed", name = &c.title, error = e.to_string()), true),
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

    fn rename(&mut self, from: &Path, text: &str) {
        if text.contains('/') {
            return self.set_status(tr!("name-no-slash"), true);
        }
        let to = from.parent().unwrap_or(Path::new("/")).join(text);
        if to == from {
            return;
        }
        // On a drive that ignores case, "Readme" -> "README" finds the file itself at
        // the new name: that's fine. On Linux it is usually a different file, which
        // the rename would silently replace.
        let only_case_changed = from.file_name().map(|n| n.to_string_lossy().to_lowercase()) == Some(text.to_lowercase())
            && crate::fs_ops::same_entry(from, &to);
        if to.symlink_metadata().is_ok() && !only_case_changed {
            return self.set_status(tr!("already-exists", name = &text), true);
        }
        let res = if only_case_changed { std::fs::rename(from, &to) } else { fs_ops::rename_no_replace(from, &to) };
        match res {
            Ok(()) => {
                let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.remember_undo(crate::undo::Undo::Steps { what: tr!("undo-what-rename", name = name), steps: vec![fs_ops::Step::Moved(from.to_path_buf(), to.clone())] });
                for p in &mut self.panes {
                    p.renamed(from, &to); // keeps it in search results under its new name
                }
                if crate::stack::renamed(&mut self.state.stack, from, &to) {
                    self.dirty = true;
                }
                let p = &mut self.panes[self.active];
                p.reload();
                let shown = p.results.as_ref().and_then(|r| to.strip_prefix(&r.root).ok()).map(|r| r.to_string_lossy().into_owned());
                p.set_cursor_to_name(shown.as_deref().unwrap_or(text));
                let other = self.other();
                self.panes[other].reload();
            }
            Err(e) => self.set_status(tr!("couldnt-rename", error = e.to_string()), true),
        }
    }

    fn prepare_transfer(&mut self, mv: bool, sources: Vec<PathBuf>, text: &str, from_stack: bool) {
        let dest = self.resolve_input_path(text);
        let into = |dest: &Path| -> Vec<(PathBuf, PathBuf)> {
            sources.iter().filter_map(|s| s.file_name().map(|n| (s.clone(), dest.join(n)))).collect()
        };
        let items = if dest.is_dir() {
            into(&dest)
        } else if sources.len() == 1 {
            match dest.parent() {
                Some(parent) if parent.is_dir() => vec![(sources[0].clone(), dest.clone())],
                _ => return self.set_status(tr!("no-such-folder", path = &text), true),
            }
        } else {
            if let Err(e) = std::fs::create_dir_all(&dest) {
                return self.set_status(tr!("couldnt-create", name = &text, error = e.to_string()), true);
            }
            into(&dest)
        };
        // Copying something onto itself makes "name copy" instead.
        let items: Vec<(PathBuf, PathBuf)> = items
            .into_iter()
            .filter_map(|(s, d)| {
                if s != d {
                    Some((s, d))
                } else if mv {
                    None
                } else {
                    let u = fs_ops::unique_copy_name(&d);
                    Some((s, u))
                }
            })
            .collect();
        if items.is_empty() {
            return self.set_status(tr!("already-there"), true);
        }
        if from_stack && !mv {
            self.stack_copying.extend(items.iter().map(|(s, _)| s.clone()));
        }
        // Anything already there is asked about file by file while the job runs.
        self.start_job(JobSpec::Transfer { mv, items, policy: ConflictPolicy::Ask });
    }
}

/// Starts a program that runs on its own (terminal, editor, custom command).
pub(crate) trait SpawnReaped {
    /// Like `spawn`, but waits for the program on a small thread, so it doesn't
    /// linger as a zombie process after it exits.
    fn spawn_reaped(&mut self) -> std::io::Result<()>;
}

impl SpawnReaped for Process {
    fn spawn_reaped(&mut self) -> std::io::Result<()> {
        let mut child = self.spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}


/// Where files unpacked from archives (for viewing or opening) go; removed on exit.
/// A new folder only we can enter, with a name nobody can guess: in a shared
/// /tmp, another user could otherwise make it first and plant links in it.
pub fn temp_area() -> Result<PathBuf, String> {
    TEMP_AREA.get_or_init(make_temp_area).clone()
}

static TEMP_AREA: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// The temporary folder, if one was made (for removing it on exit).
pub fn temp_area_made() -> Option<PathBuf> {
    TEMP_AREA.get().and_then(|r| r.as_ref().ok().cloned())
}

fn make_temp_area() -> Result<PathBuf, String> {
    use std::hash::{BuildHasher, Hasher};
    // The user's own runtime folder when there is one; it's private already.
    let root = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
    let mut err = String::new();
    for _ in 0..10 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        let dir = root.join(format!("duopane-{}-{:016x}", std::process::id(), h.finish()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        // `create`, not `create_dir_all`: a folder that's already there isn't ours.
        match b.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) => err = e.to_string(),
        }
    }
    Err(tr!("couldnt-make-temp", error = err.to_string()))
}

impl App {
    /// Ctrl+G: the selected files (or the one under the cursor) go on the stack,
    /// or come off it when they're all on it already.
    pub fn stack_toggle(&mut self) {
        if self.on_stack() {
            let paths = self.picked();
            self.state.stack.retain(|p| !paths.contains(p));
            self.dirty = true;
            return;
        }
        if self.refuse_in_archive("doing-stacking") {
            return;
        }
        let paths = self.panes[self.active].targets();
        let (added, removed) = crate::stack::toggle(&mut self.state.stack, paths);
        if added + removed > 0 {
            self.dirty = true;
        }
    }

    /// Ctrl+Tab: the keyboard goes to the stack's frame, or back to the panes.
    pub fn stack_focus(&mut self) {
        if self.stack_view.focused {
            self.stack_view.focused = false;
        } else if self.state.stack.is_empty() {
            self.set_status(tr!("stack-empty"), true);
        } else {
            self.stack_view.focused = true;
            self.quick.clear();
        }
    }

    /// The stack's frame under the panes.
    pub(crate) fn stack_ui(&mut self, root: &mut egui::Ui) {
        // Things from the stack go to the active pane, when it's a plain folder.
        let pane = &self.panes[self.active];
        let side = match (self.settings.stacked_panes, self.active) {
            (false, 0) => tr!("pane-left"),
            (false, _) => tr!("pane-right"),
            (true, 0) => tr!("pane-top"),
            (true, _) => tr!("pane-bottom"),
        };
        let dest = (pane.archive.is_none() && pane.results.is_none()).then(|| crate::stack::Dest { path: pane.path.clone(), side });
        let (changed, action) = self.stack_view.ui(root, &mut self.state.stack, self.settings.font_size, dest);
        if changed {
            self.dirty = true;
        }
        if let Some(a) = action {
            self.stack_action(a);
        }
    }

    /// What a key or click in the stack's frame asked for.
    pub(crate) fn stack_action(&mut self, action: crate::stack::StackAction) {
        use crate::stack::StackAction;
        match action {
            StackAction::Used => {}
            StackAction::Changed => self.dirty = true,
            StackAction::Leave => self.stack_view.focused = false,
            StackAction::Clear => self.ask_clear_stack(),
            StackAction::Focus => self.stack_view.focused = true,
            StackAction::Open => {
                self.stack_view.focused = true;
                self.open_item();
            }
            StackAction::Menu(at) => {
                self.stack_view.focused = true;
                self.open_row_menu_at(at);
            }
            StackAction::Reveal(p) => {
                if let Some((dir, name)) = crate::stack::reveal_target(&p) {
                    self.stack_view.focused = false;
                    let i = self.active;
                    self.panes[i].want_cursor = Some(name);
                    self.navigate(i, &dir);
                }
            }
            StackAction::Send { to, mv, paths } => {
                if paths.is_empty() {
                    return;
                }
                if self.panes[to].archive.is_some() {
                    return self.set_status(tr!("that-pane-in-archive"), true);
                }
                if self.panes[to].results.is_some() {
                    return self.set_status(tr!("that-pane-results"), true);
                }
                let dest = self.panes[to].path.clone();
                // Already in that folder: nothing to copy or move.
                let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.parent() != Some(dest.as_path())).collect();
                if paths.is_empty() {
                    return self.set_status(tr!("stack-already-in-folder"), true);
                }
                self.ask_transfer_to(mv, paths, &dest, None, true);
            }
        }
    }

    /// Ctrl+Shift+G: empties the stack, after a quick Enter (Esc keeps it).
    pub fn ask_clear_stack(&mut self) {
        let n = self.state.stack.len();
        if n == 0 {
            return self.set_status(tr!("stack-already-empty"), false);
        }
        self.modal = Some(Modal::Confirm {
            title: tr!("stack-clear-title"),
            message: if self.stack_copying.is_empty() {
                tr!("stack-clear-question", count = n)
            } else {
                // Clearing doesn't reach into a copy already under way: say so.
                format!("{} {}", tr!("stack-clear-question", count = n), tr!("stack-clear-copying"))
            },
            buttons: vec![(tr!("stack-clear"), Some(crate::app::Confirmed::ClearStack)), (tr!("cancel"), None)],
            focus: 0,
        });
    }

    /// "Show it in the pane" (the stack's menu): its folder in the active pane,
    /// with the cursor on it.
    pub fn stack_reveal(&mut self) {
        if let Some(p) = self.state.stack.get(self.stack_view.cursor).cloned().filter(|_| self.on_stack()) {
            self.stack_action(crate::stack::StackAction::Reveal(p));
        }
    }

    /// A finished copy: what came from the stack and was copied whole has been
    /// put down, so it comes off. Anything skipped or failed stays on.
    pub(crate) fn stack_put_down(&mut self, sources: &[PathBuf], copied: &[PathBuf]) {
        let before = self.state.stack.len();
        let copying = &self.stack_copying;
        self.state.stack.retain(|p| !(copied.contains(p) && copying.contains(p)));
        for s in sources {
            self.stack_copying.remove(s);
        }
        if self.state.stack.len() != before {
            self.dirty = true;
        }
    }

    /// A finished move or delete: what's gone from where it was comes off the stack too.
    pub(crate) fn stack_forget_moved(&mut self, moved: Vec<PathBuf>) {
        let on: Vec<PathBuf> = moved.into_iter().filter(|p| self.state.stack.contains(p)).collect();
        if on.is_empty() {
            return;
        }
        // Asked off the UI thread: the old place may be a slow network folder.
        let gone = crate::pane::within(std::time::Duration::from_millis(500), move || {
            on.into_iter().filter(|p| std::fs::symlink_metadata(p).is_err()).collect::<Vec<_>>()
        });
        if let Some(gone) = gone.filter(|g| !g.is_empty()) {
            self.state.stack.retain(|p| !gone.contains(p));
            self.dirty = true;
        }
    }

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

    /// Shift+F5: a copy next to the original, under a name you choose.
    pub fn ask_copy_in_place(&mut self) {
        if self.refuse_in_archive("doing-copy-in-place") {
            return;
        }
        let Some(e) = self.cursor_item().filter(|e| !e.is_up()) else { return };
        let suggested = fs_ops::unique_copy_name(&e.path);
        let name = suggested.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let original = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem_len = match name.rfind('.') {
            Some(i) if i > 0 && !e.is_dir => name[..i].chars().count(),
            _ => name.chars().count(),
        };
        self.ask(tr!("copy-as", name = &original), &tr!("copy-as-hint"), name, InputPurpose::CopyInPlace(e.path), Some(stem_len));
    }

    pub(crate) fn copy_in_place(&mut self, from: PathBuf, text: &str) {
        if text.contains('/') {
            return self.set_status(tr!("name-no-slash"), true);
        }
        let to = from.parent().unwrap_or(Path::new("/")).join(text);
        if to == from {
            return self.set_status(tr!("already-there"), true);
        }
        let p = &mut self.panes[self.active];
        p.want_cursor = Some(text.to_string());
        self.start_job(JobSpec::Transfer { mv: false, items: vec![(from, to)], policy: ConflictPolicy::Ask });
    }

    /// "Checksum": SHA-256 of the file under the cursor, or a check of a SHA256SUMS list.
    pub fn checksum(&mut self, ctx: &egui::Context) {
        let Some(e) = self.cursor_item().filter(|e| !e.is_up()) else { return };
        if e.is_dir {
            return self.set_status(tr!("checksum-not-folders"), true);
        }
        if self.refuse_in_archive("doing-checksum") {
            return;
        }
        if let Some((_, cancel)) = self.checksum.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let (tx, rx) = mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::checksum::check(&e.path, &stop));
            ctx.request_repaint();
        });
        self.checksum = Some((rx, cancel));
        self.set_status(tr!("calculating-checksum"), false);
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

    /// Another app's "Show in folder" (see `filemanager1.rs`): the folder in
    /// the active pane, the cursor on the file, and the window brought forward.
    #[cfg(target_os = "linux")]
    pub(crate) fn requests_from_other_apps(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.file_manager_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.file_manager = Some(s);
            self.file_manager_rx = None;
        }
        let asked: Vec<crate::filemanager1::Asked> = self.file_manager.as_ref().map(|s| s.rx.try_iter().collect()).unwrap_or_default();
        for (r, token) in asked {
            use crate::filemanager1::Request;
            let (folder, select, props) = match r {
                Request::Show { folder, select } => (folder, select, None),
                Request::Properties(p) => match crate::filemanager1::show_item(&p) {
                    Some(Request::Show { folder, select }) => (folder, select, Some(p)),
                    _ => continue,
                },
            };
            // The viewer takes the whole window: back to the panes.
            self.lister = None;
            if matches!(self.modal, Some(Modal::Message { .. } | Modal::Properties(_))) {
                self.modal = None;
            }
            let i = self.active;
            self.stack_view.focused = false;
            if let Some(name) = select {
                self.panes[i].want_cursor = Some(name);
            }
            self.navigate(i, &folder);
            if let Some(p) = props.filter(|_| self.modal.is_none()) {
                self.modal = Some(Modal::Properties(crate::properties::Properties::new(p)));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            // On Wayland only the asking app's token lets the window come forward;
            // without one the desktop at most marks it as wanting attention.
            let activated = !token.is_empty() && self.native_drag.as_ref().is_some_and(|nd| nd.activate(&token));
            if !activated {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
    }

    /// Makes Duopane the default file manager (folders opened from other apps,
    /// their "Show in folder"), remembering the one before.
    pub fn make_default_file_manager(&mut self) {
        #[cfg(target_os = "linux")]
        match crate::filemanager1::make_default() {
            Ok(before) => {
                if before.is_some() {
                    self.state.previous_file_manager = before;
                    self.dirty = true;
                }
                self.set_status(tr!("default-fm-now"), false);
                // Start answering at once (the check sees the new default).
                if self.file_manager.is_none() {
                    self.file_manager_rx = Some(crate::filemanager1::start());
                }
            }
            Err(e) => self.set_status(e, true),
        }
        #[cfg(not(target_os = "linux"))]
        self.set_status(tr!("default-fm-linux-only"), true);
    }

    pub fn stop_default_file_manager(&mut self) {
        #[cfg(target_os = "linux")]
        match crate::filemanager1::stop_default(self.state.previous_file_manager.as_deref()) {
            Ok(()) => {
                self.file_manager = None;
                self.state.previous_file_manager = None;
                self.dirty = true;
                self.set_status(tr!("default-fm-stopped"), false);
            }
            Err(e) => self.set_status(e, true),
        }
        #[cfg(not(target_os = "linux"))]
        self.set_status(tr!("default-fm-linux-only"), true);
    }

    /// Alt+Enter.
    pub fn properties(&mut self) {
        if self.refuse_in_archive("doing-properties") {
            return;
        }
        let Some(e) = self.cursor_item() else { return };
        let path = if e.is_up() { self.panes[self.active].path.clone() } else { e.path.clone() };
        self.modal = Some(Modal::Properties(crate::properties::Properties::new(path)));
    }
}

/// Restores each path from the trash (its most recent copy there). Returns the
/// ones that couldn't be, with the reason.
#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android"))))]
pub(crate) fn restore_from_trash(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    let items = trash::os_limited::list().map_err(|e| tr!("couldnt-read-trash", error = e.to_string()))?;
    let mut left = Vec::new();
    for (path, item) in pick_restores(items, paths) {
        let Some(item) = item else {
            left.push(tr!("restore-gone", path = tilde(&path)));
            continue;
        };
        if path.symlink_metadata().is_ok() {
            left.push(tr!("restore-taken", path = tilde(&path)));
            continue;
        }
        if let Err(e) = trash::os_limited::restore_all([item]) {
            left.push(format!("{}: {e}", tilde(&path)));
        }
    }
    Ok(left)
}

#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos"), not(target_os = "ios"), not(target_os = "android")))))]
pub(crate) fn restore_from_trash(_: &[PathBuf]) -> Result<Vec<String>, String> {
    Err(tr!("restore-unsupported"))
}

/// For each path, its most recently trashed copy (if the trash still has one).
#[cfg_attr(not(any(test, target_os = "windows", all(unix, not(target_os = "macos")))), allow(dead_code))]
fn pick_restores(items: Vec<trash::TrashItem>, paths: &[PathBuf]) -> Vec<(PathBuf, Option<trash::TrashItem>)> {
    // The trash keeps the real folder, so compare against that.
    let real = |p: &Path| match (p.parent().and_then(|d| std::fs::canonicalize(d).ok()), p.file_name()) {
        (Some(d), Some(n)) => d.join(n),
        _ => p.to_path_buf(),
    };
    let mut best: std::collections::HashMap<PathBuf, trash::TrashItem> = std::collections::HashMap::new();
    for item in items {
        let at = item.original_path();
        if best.get(&at).is_none_or(|b| b.time_deleted < item.time_deleted) {
            best.insert(at, item);
        }
    }
    paths.iter().map(|p| (p.clone(), best.remove(&real(p)).or_else(|| best.remove(p)))).collect()
}

/// Puts the values in for the placeholders, in one pass from left to right.
/// Replacing one placeholder after another would look for the later ones inside
/// the values already put in: a file named `x{selected}` would then have its
/// quoting broken, and the rest of its name read by the shell as commands.
fn fill_placeholders(template: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    'outer: while !rest.is_empty() {
        for (key, value) in values {
            if let Some(after) = rest.strip_prefix(key) {
                out.push_str(value);
                rest = after;
                continue 'outer;
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A detached viewer steps through the folder it was detached with (songs
    /// through the songs only), and stops at either end.
    #[test]
    fn a_detached_viewer_steps_through_its_folder() {
        use crate::lister::{Lister, ListerAction as A};
        let dir = PathBuf::from("/nowhere");
        let files: Vec<PathBuf> = ["a.txt", "b.mp3", "c.jpg", "d.mp3"].iter().map(|f| dir.join(f)).collect();
        let viewer = |at: usize| {
            let mut lister = Lister::open(&files[at], crate::lister_load::Mode::Auto, false, Vec::new());
            lister.detach(egui::Id::unique(("lister", 1)));
            crate::app::Detached { viewport: egui::ViewportId::from_hash_of(1), lister, folder: Some((dir.clone(), files.clone())), volume: 1.0 }
        };
        let next = |d: &crate::app::Detached, a: A| App::detached_next(d, &a).map(|(p, _)| p);
        let d = viewer(0);
        assert_eq!(next(&d, A::Next), Some(files[1].clone()));
        assert_eq!(next(&d, A::Prev), None, "the first file");
        let mut d = viewer(1);
        let songs = vec![files[1].clone(), files[3].clone()];
        d.lister.playlist = Some(crate::playlist::Playlist::new(dir.clone(), songs, 0));
        assert_eq!(next(&d, A::Next), Some(files[3].clone()), "past the picture, to the next song");
        assert_eq!(next(&d, A::Track(1)), Some(files[3].clone()));
        assert_eq!(next(&d, A::Close), None);
        // Detached from the stack or an archive: nothing to step through.
        let mut d = viewer(2);
        d.folder = None;
        assert_eq!(next(&d, A::Next), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_temporary_folder_is_new_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let a = make_temp_area().unwrap();
        let b = make_temp_area().unwrap();
        assert_ne!(a, b, "names can't be guessed from the process id alone");
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(&a).unwrap();
        std::fs::remove_dir(&b).unwrap();
    }

    /// A file name holding a placeholder and shell code must reach the command as
    /// one quoted word, whatever placeholders the command uses.
    #[cfg(unix)]
    #[test]
    fn file_names_cant_break_out_of_custom_commands() {
        let dir = std::env::temp_dir().join(format!("duopane-custom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["x{selected}$(touch PWNED)", "x{path}'$(touch PWNED)'", "{dir}{other}`touch PWNED`"] {
            let path = dir.join(name).display().to_string();
            let values = [("{path}", shell_quote(&path)), ("{dir}", shell_quote(&path)), ("{other}", shell_quote("o")), ("{selected}", shell_quote(&path))];
            for template in ["printf %s {path}", "printf %s {selected}", "printf %s {dir}"] {
                let cmd = fill_placeholders(template, &values);
                let out = std::process::Command::new("sh").arg("-c").arg(&cmd).current_dir(&dir).output().unwrap();
                assert_eq!(String::from_utf8_lossy(&out.stdout), path, "{cmd}");
                assert!(!dir.join("PWNED").exists(), "{cmd} ran code from the file name");
            }
        }
        assert_eq!(fill_placeholders("a {path} b {selected}{dir}", &[("{path}", "P".into()), ("{dir}", "D".into()), ("{selected}", "S".into())]), "a P b SD");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_newest_trashed_copy_comes_back() {
        let item = |name: &str, parent: &str, t: i64| trash::TrashItem {
            id: format!("{name}{t}").into(),
            name: name.into(),
            original_parent: parent.into(),
            time_deleted: t,
        };
        let items = vec![item("a.txt", "/x", 10), item("a.txt", "/x", 30), item("a.txt", "/y", 50), item("b.txt", "/x", 5)];
        let picked = pick_restores(items, &[PathBuf::from("/x/a.txt"), PathBuf::from("/x/gone.txt")]);
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].1.as_ref().map(|i| i.time_deleted), Some(30));
        assert!(picked[1].1.is_none());
    }
}
