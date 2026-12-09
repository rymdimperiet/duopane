//! Changing files where they are: rename, batch rename, new files and folders, delete, archives, checksums.

use super::*;

impl App {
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

    pub(super) fn rename(&mut self, from: &Path, text: &str) {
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
pub(super) fn pick_restores(items: Vec<trash::TrashItem>, paths: &[PathBuf]) -> Vec<(PathBuf, Option<trash::TrashItem>)> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
