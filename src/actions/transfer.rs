//! Copying, moving and linking: F5/F6, the clipboard, drag and drop, and copies in place.

use super::*;

impl App {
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
    pub(super) fn ask_transfer_to(&mut self, mv: bool, sources: Vec<PathBuf>, dest: &Path, from: Option<usize>, from_stack: bool) {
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

    pub(super) fn prepare_transfer(&mut self, mv: bool, sources: Vec<PathBuf>, text: &str, from_stack: bool) {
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
}
