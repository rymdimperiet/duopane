//! Viewing files (F3): the viewer in the window, detached ones, and stepping through a folder.

use super::*;

impl App {
    /// From Find files: the viewer at the line where the text was found.
    pub(crate) fn view_found(&mut self, path: &Path, line: usize, text: String) {
        let mut l = crate::lister::Lister::open(path, crate::lister_load::Mode::Text, self.settings.lister_wrap, self.settings.lister_plugins.clone());
        l.show_found(line, text);
        l.show_map = self.settings.lister_map;
        self.lister = Some(l);
    }

    /// F3 in Find files: the file in a viewer window of its own, so the search
    /// can go on beside it. The same window is used for each one looked at
    /// (while it's open), so they don't pile up; N/P there go through `results`.
    pub(crate) fn peek_found(&mut self, path: &Path, found: Option<(usize, String)>, results: (PathBuf, Vec<PathBuf>)) {
        crate::lister_load::set_tree_hidden(self.settings.show_hidden);
        let mode = if found.is_some() { crate::lister_load::Mode::Text } else { crate::lister_load::Mode::Auto };
        let open = self.search_viewer.and_then(|v| self.detached.iter().position(|d| d.viewport == v));
        let old = open.map(|i| self.detached.remove(i));
        let (old_lister, volume) = match old {
            Some(d) => (Some(d.lister), d.volume),
            None => (None, self.state.volume),
        };
        let fresh = old_lister.is_none();
        let mut l = self.new_lister(path, mode, old_lister, Some(&results));
        if fresh {
            self.detached_count += 1;
            l.detach(egui::Id::unique(("lister", self.detached_count)));
        }
        if let Some((line, text)) = found {
            l.show_found(line, text);
        }
        let viewport = egui::ViewportId::from_hash_of(l.uid);
        self.search_viewer = Some(viewport);
        self.detached.push(crate::app::Detached { viewport, lister: l, folder: Some(results), volume });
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
    pub(super) fn open_lister(&mut self, path: &Path, mode: crate::lister_load::Mode, old: Option<crate::lister::Lister>) {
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
                    _ => {
                        let mut s = crate::thumbs::Strip::new(dir.clone(), pictures, current);
                        s.delay = self.settings.slideshow_secs.clamp(crate::settings::SLIDESHOW_MIN, crate::settings::SLIDESHOW_MAX);
                        s
                    }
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
                    _ => {
                        let mut p = crate::playlist::Playlist::new(dir.clone(), tracks, current);
                        p.mode = self.settings.play_mode;
                        p
                    }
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
    pub(crate) fn detached_next(d: &mut crate::app::Detached, action: &crate::lister::ListerAction) -> Option<(PathBuf, crate::lister_load::Mode)> {
        let files = d.folder.as_ref().map_or(&[][..], |(_, f)| f.as_slice());
        let at = files.iter().position(|f| *f == d.lister.path);
        next_file(&mut d.lister, files, |_| true, at, action)
    }

    /// The viewer in Duopane's window goes on to the next file (N/P), a picture
    /// in its strip or a song in its list, through the active pane (or the
    /// stack), whose cursor follows along.
    pub(crate) fn lister_go(&mut self, action: &crate::lister::ListerAction) {
        let stack = self.on_stack();
        let (list, is_file, at): (Vec<PathBuf>, Vec<bool>, Option<usize>) = if stack {
            let known = |p: &PathBuf| self.stack_view.known(p).flatten().is_some_and(|e| !e.is_dir);
            (self.state.stack.clone(), self.state.stack.iter().map(known).collect(), Some(self.stack_view.cursor))
        } else {
            let pane = &self.panes[self.active];
            (pane.entries.iter().map(|e| e.path.clone()).collect(), pane.entries.iter().map(|e| !e.is_dir).collect(), Some(pane.cursor))
        };
        let Some(l) = self.lister.as_mut() else { return };
        let Some((path, mode)) = next_file(l, &list, |i| is_file[i], at, action) else { return };
        if let Some(i) = list.iter().position(|p| *p == path) {
            if stack {
                self.stack_view.cursor = i;
            } else {
                self.panes[self.active].set_cursor(i);
            }
        }
        // Inside an archive, the file is unpacked to be shown.
        let Some(path) = (if stack { Some(path) } else { self.materialize(&path) }) else { return };
        let old = self.lister.take();
        self.open_lister(&path, mode, old);
    }
}

/// Which file a viewer goes on to for `action`, the same in Duopane's window
/// and in one of its own: a picture from its strip, a song from its list (N
/// follows the play mode, P goes back up the list, and both skip everything
/// but songs), or the one before or after `at` in `list` that `is_file`.
/// Hex view stays hex from file to file; anything picked shows as it is.
fn next_file(l: &mut crate::lister::Lister, list: &[PathBuf], is_file: impl Fn(usize) -> bool, at: Option<usize>, action: &crate::lister::ListerAction) -> Option<(PathBuf, crate::lister_load::Mode)> {
    use crate::lister::ListerAction as A;
    let path = match action {
        A::Show(i) => l.strip.as_ref().and_then(|s| s.pictures.get(*i).cloned()),
        A::Track(i) => l.playlist.as_ref().and_then(|p| p.tracks.get(*i).cloned()),
        A::Next | A::Prev => match l.playlist.as_mut() {
            Some(p) => {
                let i = if *action == A::Next { p.next() } else { p.current.checked_sub(1) };
                i.and_then(|i| p.tracks.get(i).cloned())
            }
            None => {
                let mut i = at?;
                loop {
                    i = if *action == A::Next { i + 1 } else { i.checked_sub(1)? };
                    if i >= list.len() {
                        break None;
                    }
                    if is_file(i) {
                        break Some(list[i].clone());
                    }
                }
            }
        },
        A::None | A::Close | A::Detach | A::CopyFile => None,
    }?;
    let hex = l.mode == crate::lister_load::Mode::Hex && matches!(action, A::Next | A::Prev);
    Some((path, if hex { l.mode } else { crate::lister_load::Mode::Auto }))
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
        let next = |d: &mut crate::app::Detached, a: A| App::detached_next(d, &a).map(|(p, _)| p);
        let mut d = viewer(0);
        assert_eq!(next(&mut d, A::Next), Some(files[1].clone()));
        assert_eq!(next(&mut d, A::Prev), None, "the first file");
        let mut d = viewer(1);
        let songs = vec![files[1].clone(), files[3].clone()];
        d.lister.playlist = Some(crate::playlist::Playlist::new(dir.clone(), songs, 0));
        assert_eq!(next(&mut d, A::Next), Some(files[3].clone()), "past the picture, to the next song");
        assert_eq!(next(&mut d, A::Track(1)), Some(files[3].clone()));
        assert_eq!(next(&mut d, A::Close), None);
        // Detached from the stack or an archive: nothing to step through.
        let mut d = viewer(2);
        d.folder = None;
        assert_eq!(next(&mut d, A::Next), None);
    }

    /// The viewer in Duopane's window goes through the pane's rows, past the
    /// folders, from the cursor (on a folder, when F3 showed its tree), and
    /// hex view stays hex.
    #[test]
    fn the_viewer_steps_past_folders() {
        use crate::lister::{Lister, ListerAction as A};
        use crate::lister_load::Mode;
        let dir = PathBuf::from("/nowhere");
        let rows: Vec<PathBuf> = ["Music", "a.txt", "Photos", "b.txt"].iter().map(|f| dir.join(f)).collect();
        let is_file = |i: usize| i % 2 == 1;
        let mut l = Lister::open(&rows[1], Mode::Hex, false, Vec::new());
        l.mode = Mode::Hex;
        assert_eq!(next_file(&mut l, &rows, is_file, Some(1), &A::Next), Some((rows[3].clone(), Mode::Hex)));
        assert_eq!(next_file(&mut l, &rows, is_file, Some(3), &A::Next), None, "the last file");
        assert_eq!(next_file(&mut l, &rows, is_file, Some(1), &A::Prev), None, "only a folder before it");
        l.mode = Mode::Auto;
        assert_eq!(next_file(&mut l, &rows, is_file, Some(2), &A::Prev), Some((rows[1].clone(), Mode::Auto)), "from a folder");
    }
}
