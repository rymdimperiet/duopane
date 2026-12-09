//! One side of the window: a folder listing with a cursor, a selection,
//! sorting and back/forward history.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime};

mod reading;
mod selection;
mod sizes;
mod sorting;
#[cfg(test)]
mod tests;
pub use reading::*;
pub use selection::*;
pub use sizes::*;
pub use sorting::*;

/// How long a folder may take to read before the pane stops waiting for it and
/// shows "Loading…" (the window keeps responding while it finishes).
const LOAD_WAIT: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
    Extension,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// A file that can be run (its permission says so).
    pub executable: bool,
}

impl Entry {
    /// The ".." row at the top of a folder (goes up one level).
    pub fn is_up(&self) -> bool {
        self.name == ".."
    }

    pub fn is_hidden(&self) -> bool {
        self.name.starts_with('.')
    }

    pub fn extension(&self) -> String {
        if self.is_dir {
            return String::new();
        }
        Path::new(&self.name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }
}

/// The archive a pane is browsing, when it is inside one.
pub struct ArchiveState {
    /// The archive file on disk.
    pub file: PathBuf,
    index: Arc<crate::archive::Index>,
    mtime: Option<SystemTime>,
}

pub struct Pane {
    pub path: PathBuf,
    all: Vec<Entry>,
    pub entries: Vec<Entry>,
    pub cursor: usize,
    /// Names of the selected entries in the current folder.
    pub selected: HashSet<String>,
    pub sort: SortKey,
    pub ascending: bool,
    /// A second sort for entries the first one calls equal (e.g. type, then size),
    /// and whether it runs ascending. Names settle whatever is still equal.
    pub then: Option<(SortKey, bool)>,
    pub show_hidden: bool,
    /// Show a ".." row at the top of every folder but the root.
    pub show_dotdot: bool,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub error: Option<String>,
    dir_mtime: Option<SystemTime>,
    /// Set while browsing inside an archive (the path then runs through the archive file).
    pub archive: Option<ArchiveState>,
    pub scroll_to_cursor: bool,
    /// Where the cursor row was drawn last frame (None when scrolled out of view).
    pub cursor_rect: Option<eframe::egui::Rect>,
    pub scroll_offset: f32,
    /// Scroll here next frame (both panes together: see `App::move_both`).
    pub scroll_to: Option<f32>,
    pub view_height: f32,
    /// Where the list was drawn last frame (None when it wasn't): the wheel
    /// over it scrolls it (see `App::raw_input_hook`).
    pub list_rect: Option<eframe::egui::Rect>,
    /// How far each folder was scrolled when we left it, so coming back up shows
    /// it as it was (the folder we came out of stays on the same row).
    scroll_memory: HashMap<PathBuf, f32>,
    /// `Some(text)` while the path bar is being edited.
    pub editing_path: Option<String>,
    /// Ctrl+S: only names containing this are shown (or matching it, with * or ?).
    pub filter: String,
    /// Typing goes into the filter rather than jumping to a name.
    pub filtering: bool,
    /// A folder still being read on another thread.
    loading: Option<Loading>,
    /// Put the cursor on this name once the folder being read arrives.
    pub(crate) want_cursor: Option<String>,
    /// How long to wait for a read before going on in the background ([`LOAD_WAIT`]).
    load_wait: Duration,
    /// The background look at whether the folder changed on disk: which path, the answer, when it was asked.
    probe: Option<(PathBuf, mpsc::Receiver<Option<SystemTime>>, Instant)>,
    /// Set while showing search results instead of a folder ("feed to listbox").
    /// `path` is then the folder that was searched.
    pub results: Option<Arc<ResultSet>>,
    /// What the selected folders hold, counted in the background for the footer.
    folder_sizes: FolderSizes,
    /// Said in the footer for a moment instead of the counts (see `App::footer_note`).
    pub footer_note: Option<(String, eframe::egui::Color32, Option<bool>)>,
    /// What git says about the rows, inside a repository.
    pub git: crate::git::PaneGit,
    /// Free and total space on this folder's drive, for the footer.
    disk: DiskSpace,
}

/// Free and total space on a drive, asked on another thread (a dead network
/// mount can make the asking hang) and again every few seconds.
#[derive(Default)]
struct DiskSpace {
    /// The folder the last answer is about, and the answer.
    path: PathBuf,
    value: Option<Space>,
    asking: Option<mpsc::Receiver<(PathBuf, Option<Space>)>>,
    asked: Option<Instant>,
}

/// Free and total bytes.
type Space = (u64, u64);

/// How often the footer's free space is looked up again.
const DISK_SPACE_EVERY: Duration = Duration::from_secs(5);

/// Sizes of folders (everything inside them), counted on other threads.
struct FolderSizes {
    known: HashMap<PathBuf, u64>,
    counting: HashSet<PathBuf>,
    /// Alt+Shift+Enter: count every folder shown, not just the selected ones
    /// (again after each reload, so the sizes don't go stale).
    all: bool,
    tx: mpsc::Sender<(PathBuf, u64)>,
    rx: mpsc::Receiver<(PathBuf, u64)>,
    /// Set when the pane shows other contents: the counts under way stop.
    stop: Arc<AtomicBool>,
}

impl FolderSizes {
    fn with(all: bool, known: HashMap<PathBuf, u64>) -> FolderSizes {
        let (tx, rx) = mpsc::channel();
        FolderSizes { known, counting: HashSet::new(), all, tx, rx, stop: Arc::new(AtomicBool::new(false)) }
    }
}

impl Default for FolderSizes {
    fn default() -> Self {
        FolderSizes::with(false, HashMap::new())
    }
}

impl Drop for FolderSizes {
    fn drop(&mut self) {
        self.stop.store(true, AtomicOrdering::Relaxed);
    }
}

/// Search results shown in a pane like a folder.
pub struct ResultSet {
    /// What was searched for, and where (shown in the path bar).
    pub query: String,
    pub root: PathBuf,
    pub paths: Vec<PathBuf>,
    /// Flat view (Ctrl+Shift+B): every file below `root`, found again on each read.
    pub flat: bool,
    /// The flat view stopped at [`FLAT_LIMIT`] files.
    pub cut: bool,
}

/// Flat view lists at most this many files: below / or a big home it would
/// otherwise take minutes and more memory than it's worth.
pub const FLAT_LIMIT: usize = 200_000;

/// A folder (or a folder inside an archive) as read from disk, on any thread.
enum Fetched {
    Dir { all: Vec<Entry>, mtime: Option<SystemTime> },
    Results { all: Vec<Entry>, set: Arc<ResultSet> },
    Archive { all: Vec<Entry>, state: ArchiveState },
}

impl Fetched {
    fn all_mut(&mut self) -> &mut Vec<Entry> {
        match self {
            Fetched::Dir { all, .. } | Fetched::Results { all, .. } | Fetched::Archive { all, .. } => all,
        }
    }
}

/// What to do once a folder has been read.
enum After {
    Navigate { old: PathBuf },
    Back { old: PathBuf },
    Forward { old: PathBuf },
    /// Re-reading the current folder; `gone` is set when it disappeared and a
    /// parent is being tried instead.
    Reload { gone: Option<PathBuf> },
}

struct Loading {
    path: PathBuf,
    rx: mpsc::Receiver<Result<Fetched, String>>,
    then: After,
    since: Instant,
    /// Tells the reading thread to give up (a flat view can take a while)
    /// once the read is no longer wanted.
    _stop: StopOnDrop,
}

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, AtomicOrdering::Relaxed);
    }
}

impl Pane {
    pub fn new(path: &Path, show_hidden: bool, show_dotdot: bool, sort: SortKey, ascending: bool) -> Self {
        let mut p = Pane {
            path: PathBuf::new(),
            all: Vec::new(),
            entries: Vec::new(),
            cursor: 0,
            selected: HashSet::new(),
            sort,
            ascending,
            then: None,
            show_hidden,
            show_dotdot,
            back: Vec::new(),
            forward: Vec::new(),
            error: None,
            dir_mtime: None,
            archive: None,
            scroll_to_cursor: true,
            cursor_rect: None,
            scroll_offset: 0.0,
            scroll_to: None,
            list_rect: None,
            view_height: 400.0,
            scroll_memory: HashMap::new(),
            editing_path: None,
            filter: String::new(),
            filtering: false,
            loading: None,
            want_cursor: None,
            load_wait: LOAD_WAIT,
            probe: None,
            folder_sizes: FolderSizes::default(),
            git: crate::git::PaneGit::default(),
            footer_note: None,
            disk: DiskSpace::default(),
            results: None,
        };
        let fallbacks = [
            path.to_path_buf(),
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
            PathBuf::from("/"),
        ];
        for candidate in fallbacks {
            if p.start_load(&candidate, After::Reload { gone: None }).is_ok() {
                break;
            }
        }
        p
    }

    /// Reads `path` on another thread. If that's quick, the pane shows it before
    /// returning; otherwise it keeps showing the current folder until
    /// [`Pane::poll_loading`] picks the result up. Errors that arrive straight away
    /// are returned; later ones come out of `poll_loading`.
    fn start_load(&mut self, path: &Path, then: After) -> Result<(), String> {
        self.start_load_as(path, then, None)
    }

    /// Like [`Pane::start_load`], showing search results when `results` is given.
    fn start_load_as(&mut self, path: &Path, then: After, results: Option<Arc<ResultSet>>) -> Result<(), String> {
        self.loading = None; // a newer request replaces an unfinished one
        let cache = self.archive.as_ref().map(|a| (a.file.clone(), a.mtime, a.index.clone()));
        let (tx, rx) = mpsc::channel();
        let p = path.to_path_buf();
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, hidden) = (stop.clone(), self.show_hidden);
        std::thread::spawn(move || {
            let fetched = match results {
                Some(set) => Ok(fetch_results(set, hidden, &stop2)),
                None => fetch(&p, cache),
            };
            let _ = tx.send(fetched.map(|mut f| {
                sort_by_name(f.all_mut());
                f
            }));
        });
        match rx.recv_timeout(self.load_wait) {
            Ok(r) => self.complete(path, then, r).map(|_| ()),
            Err(_) => {
                self.loading = Some(Loading { path: path.to_path_buf(), rx, then, since: Instant::now(), _stop: StopOnDrop(stop) });
                Ok(())
            }
        }
    }

    /// Picks up a folder that finished reading in the background. Returns
    /// `Some(Ok(true))` when the pane moved to another folder, `Some(Ok(false))`
    /// when it re-read the same one, `Some(Err)` when reading failed.
    pub fn poll_loading(&mut self) -> Option<Result<bool, String>> {
        let r = match self.loading.as_ref()?.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(tr!("folder-read-failed")),
        };
        let l = self.loading.take()?;
        let r = self.complete(&l.path, l.then, r);
        // A follow-up read (an older history entry, a parent folder) may now be under way.
        if self.loading.is_some() && r.is_ok() {
            return None;
        }
        Some(r)
    }

    /// The folder being read in the background, once it has taken long enough to mention.
    pub fn loading_path(&self) -> Option<&Path> {
        self.loading.as_ref().filter(|l| l.since.elapsed() >= self.load_wait).map(|l| l.path.as_path())
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Esc while a slow read is under way: give it up and stay where we are.
    /// Returns whether there was one.
    pub fn stop_loading(&mut self) -> bool {
        self.loading.take().is_some()
    }

    /// Shows a finished read, or handles its failure. Returns whether the pane moved.
    fn complete(&mut self, path: &Path, then: After, result: Result<Fetched, String>) -> Result<bool, String> {
        let fetched = match result {
            Ok(f) => f,
            Err(e) => {
                return match then {
                    After::Navigate { .. } => Err(e),
                    // Skip history entries that can't be opened any more.
                    After::Back { .. } => self.go_back().map(|_| true),
                    After::Forward { .. } => self.go_forward().map(|_| true),
                    // The folder disappeared: move to the nearest one that still exists.
                    After::Reload { gone } => match path.parent() {
                        Some(parent) => {
                            let gone = gone.unwrap_or_else(|| path.to_path_buf());
                            self.start_load(parent, After::Reload { gone: Some(gone) }).map(|_| true)
                        }
                        None => {
                            self.error = Some(e.clone());
                            Err(e)
                        }
                    },
                };
            }
        };
        // A filter belongs to the folder it was typed in.
        if !matches!(then, After::Reload { gone: None }) {
            self.filter.clear();
            self.filtering = false;
        }
        self.path = path.to_path_buf();
        match fetched {
            Fetched::Dir { all, mtime } => {
                self.all = all;
                self.archive = None;
                self.results = None;
                self.dir_mtime = mtime;
            }
            Fetched::Results { all, set } => {
                self.all = all;
                self.archive = None;
                self.results = Some(set);
                self.dir_mtime = None;
            }
            Fetched::Archive { all, state } => {
                self.all = all;
                self.dir_mtime = state.mtime;
                self.archive = Some(state);
                self.results = None;
            }
        }
        self.error = None;
        self.refresh_git();
        // Sizes counted before may be out of date now; counting every folder
        // goes on (from scratch) when the same folder is read again.
        let recount = self.folder_sizes.all && matches!(then, After::Reload { gone: None });
        self.folder_sizes = FolderSizes::with(recount, HashMap::new());
        self.apply_view();
        let moved = match then {
            After::Navigate { old } => {
                self.after_dir_change(&old);
                if !old.as_os_str().is_empty() {
                    self.back.push(old);
                    if self.back.len() > 200 {
                        self.back.remove(0);
                    }
                }
                self.forward.clear();
                true
            }
            After::Back { old } => {
                self.after_dir_change(&old);
                self.forward.push(old);
                true
            }
            After::Forward { old } => {
                self.after_dir_change(&old);
                self.back.push(old);
                true
            }
            After::Reload { gone: Some(gone) } => {
                self.after_dir_change(&gone);
                true
            }
            After::Reload { gone: None } => false,
        };
        if let Some(name) = self.want_cursor.take() {
            self.set_cursor_to_name(&name);
        }
        Ok(moved)
    }

    /// Reads the git marks again: for a folder or a flat view of one (search
    /// results and archives have none).
    pub fn refresh_git(&mut self) {
        match (&self.archive, &self.results) {
            (None, None) => self.git.refresh(&self.path),
            (None, Some(set)) if set.flat => self.git.refresh(&set.root.clone()),
            _ => self.git = crate::git::PaneGit::default(),
        }
    }

    /// The real folder on disk: the archive's folder while browsing inside an archive.
    pub fn real_dir(&self) -> PathBuf {
        match &self.archive {
            Some(a) => a.file.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/")),
            None => self.path.clone(),
        }
    }

    /// For an entry in an archive: its path inside the archive ("docs/a.txt").
    pub fn inner_path(&self, p: &Path) -> Option<String> {
        let a = self.archive.as_ref()?;
        p.strip_prefix(&a.file).ok().map(|r| r.to_string_lossy().replace('\\', "/"))
    }

    /// Total size of an entry inside the archive being browsed.
    pub fn archive_size(&self, p: &Path) -> u64 {
        match (&self.archive, self.inner_path(p)) {
            (Some(a), Some(inner)) => a.index.size_of(&inner),
            _ => 0,
        }
    }

    /// Re-filters and re-sorts, keeping the cursor on the same entry where possible.
    pub fn apply_view(&mut self) {
        let keep = self.entries.get(self.cursor).map(|e| e.name.clone());
        let show_hidden = self.show_hidden;
        let (key, asc, then) = (self.sort, self.ascending, self.then);
        let by_type = key == SortKey::Extension || then.is_some_and(|(k, _)| k == SortKey::Extension);
        // `all` is in name order already (sorted once, when it was read), so an
        // entry's place there is its name order: comparing names is comparing
        // numbers. With a flat view's 200 000 files that's a blink, not seconds.
        let mut keyed: Vec<(usize, &Entry, String)> = self
            .all
            .iter()
            .enumerate()
            .filter(|(_, e)| show_hidden || !e.is_hidden())
            .filter(|(_, e)| filter_matches(&self.filter, &e.name))
            .map(|(i, e)| (i, e, if by_type { e.extension() } else { String::new() }))
            .collect();
        // Folders by what they hold, once that's been counted.
        let known = &self.folder_sizes.known;
        let size = |e: &Entry| if e.is_dir { known.get(&e.path).copied().unwrap_or(0) } else { e.size };
        let by = |key: SortKey, asc: bool, a: &(usize, &Entry, String), b: &(usize, &Entry, String)| {
            let ord = match key {
                SortKey::Name => a.0.cmp(&b.0),
                SortKey::Size => size(a.1).cmp(&size(b.1)),
                SortKey::Modified => a.1.modified.cmp(&b.1.modified),
                SortKey::Extension => a.2.cmp(&b.2),
            };
            if asc { ord } else { ord.reverse() }
        };
        keyed.sort_unstable_by(|a, b| {
            // Folders always come first.
            b.1.is_dir
                .cmp(&a.1.is_dir)
                .then_with(|| by(key, asc, a, b))
                .then_with(|| then.map_or(std::cmp::Ordering::Equal, |(k, up)| by(k, up, a, b)))
                .then_with(|| by(SortKey::Name, asc, a, b))
        });
        let mut entries: Vec<Entry> = keyed.into_iter().map(|(_, e, _)| e.clone()).collect();
        // In search results, ".." leads back to the folder that was searched.
        let up = if self.results.is_some() { Some(self.path.as_path()) } else { self.path.parent() };
        if self.show_dotdot {
            if let Some(parent) = up {
                entries.insert(
                    0,
                    Entry {
                        name: "..".into(),
                        path: parent.to_path_buf(),
                        is_dir: true,
                        is_symlink: false,
                        size: 0,
                        modified: None,
                        executable: false,
                    },
                );
            }
        }
        self.entries = entries;
        let names: HashSet<&str> = self.entries.iter().map(|e| e.name.as_str()).collect();
        self.selected.retain(|n| names.contains(n.as_str()));
        if let Some(name) = keep {
            if let Some(i) = self.entries.iter().position(|e| e.name == name) {
                self.cursor = i;
            }
        }
        self.clamp_cursor();
    }

    pub fn set_show_hidden(&mut self, show: bool) {
        self.show_hidden = show;
        self.apply_view();
        self.scroll_to_cursor = true;
        // A flat view skips hidden folders on its way down: look again.
        if self.results.as_ref().is_some_and(|r| r.flat) {
            self.reload();
        }
    }

    /// Opens another folder, remembering where we came from.
    pub fn navigate(&mut self, path: &Path) -> Result<(), String> {
        // Resolving links touches the disk, which can hang on a network folder whose server is gone.
        let p = path.to_path_buf();
        let path = within(Duration::from_millis(100), move || fs::canonicalize(&p).ok()).flatten().unwrap_or_else(|| path.to_path_buf());
        if path == self.path && self.results.is_none() {
            self.loading = None; // e.g. clicked back to here while another folder was loading
            self.reload();
            return Ok(());
        }
        let old = self.path.clone();
        self.start_load(&path, After::Navigate { old })
    }

    fn after_dir_change(&mut self, old: &Path) {
        self.selected.clear();
        self.cursor = 0;
        // Plenty for a session's worth of folders; start over rather than grow forever.
        if self.scroll_memory.len() > 1000 {
            self.scroll_memory.clear();
        }
        self.scroll_memory.insert(old.to_path_buf(), self.scroll_offset);
        // Scrolled as it was when we left it. Only kept if the cursor is in view
        // there (the list scrolls just enough otherwise), so a folder entered
        // afresh, with the cursor at the top, still starts at the top.
        self.scroll_offset = self.scroll_memory.get(&self.path).copied().unwrap_or(0.0);
        self.editing_path = None;
        // Coming up from a child folder? Put the cursor on it.
        if old.parent() == Some(self.path.as_path()) {
            if let Some(n) = old.file_name() {
                let n = n.to_string_lossy();
                if let Some(i) = self.entries.iter().position(|e| e.name == n) {
                    self.cursor = i;
                }
            }
        }
        self.scroll_to_cursor = true;
    }

    /// Shows search results in the pane, like a folder (Backspace or ".." goes back
    /// to the folder that was searched).
    pub fn show_results(&mut self, set: ResultSet) -> Result<(), String> {
        let old = self.path.clone();
        let root = set.root.clone();
        self.start_load_as(&root, After::Navigate { old }, Some(Arc::new(set)))
    }

    /// Flat view (Ctrl+Shift+B): every file below this folder in one list,
    /// named by its path from here. Again goes back to the folder.
    pub fn toggle_flat(&mut self) -> Result<(), String> {
        match &self.results {
            Some(r) if r.flat => self.go_up(),
            // From search results: everything below the folder that was searched.
            _ => {
                let root = self.path.clone();
                self.show_results(ResultSet { query: String::new(), root, paths: Vec::new(), flat: true, cut: false })
            }
        }
    }

    /// Something was renamed: search results follow it (and anything inside it).
    pub fn renamed(&mut self, from: &Path, to: &Path) {
        let Some(set) = &self.results else { return };
        let paths = set
            .paths
            .iter()
            .map(|p| match p.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
                Ok(rest) => to.join(rest),
                Err(_) => p.clone(),
            })
            .collect();
        self.results = Some(Arc::new(ResultSet { query: set.query.clone(), root: set.root.clone(), paths, flat: set.flat, cut: set.cut }));
    }

    pub fn go_up(&mut self) -> Result<(), String> {
        if self.results.is_some() {
            let root = self.path.clone();
            return self.navigate(&root);
        }
        match self.path.parent() {
            Some(parent) => {
                let parent = parent.to_path_buf();
                self.navigate(&parent)
            }
            None => Ok(()),
        }
    }

    pub fn go_back(&mut self) -> Result<(), String> {
        let Some(prev) = self.back.pop() else { return Err(tr!("history-no-earlier")) };
        let old = self.path.clone();
        self.start_load(&prev, After::Back { old })
    }

    pub fn go_forward(&mut self) -> Result<(), String> {
        let Some(next) = self.forward.pop() else { return Err(tr!("history-no-later")) };
        let old = self.path.clone();
        self.start_load(&next, After::Forward { old })
    }

    /// Re-reads the folder. If it no longer exists, moves to the nearest folder that does.
    /// Does nothing while another folder is being read: that read brings fresh contents.
    pub fn reload(&mut self) {
        if self.loading.is_some() {
            return;
        }
        let path = self.path.clone();
        if let Err(e) = self.start_load_as(&path, After::Reload { gone: None }, self.results.clone()) {
            self.error = Some(e);
        }
    }

    /// Called about once a second: reloads the folder if it changed on disk since it
    /// was read. The look happens on another thread, as it can hang on a network
    /// folder whose server is gone. While another folder is being read, that one
    /// is looked at instead: a big folder can take long to read, but a working
    /// server answers a single look quickly. Returns the folder that has kept us
    /// waiting for an answer, and for how long, if one has.
    pub fn watch_disk(&mut self) -> Option<(PathBuf, Duration)> {
        let watched = match (&self.loading, &self.archive) {
            (Some(l), _) => l.path.clone(),
            _ if self.results.is_some() => return None, // results are re-checked after file operations instead
            (None, Some(a)) => a.file.clone(),
            (None, None) => self.path.clone(),
        };
        if let Some((path, rx, since)) = &self.probe {
            if *path == watched {
                match rx.try_recv() {
                    Ok(now) => {
                        self.probe = None;
                        if now != self.dir_mtime {
                            self.reload();
                        }
                        return None;
                    }
                    Err(mpsc::TryRecvError::Empty) => return Some((watched, since.elapsed())),
                    Err(mpsc::TryRecvError::Disconnected) => {}
                }
            }
        }
        // A look at a folder we've since left is dropped (if it hangs, it hangs on its own).
        let (tx, rx) = mpsc::channel();
        let p = watched.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fs::metadata(&p).and_then(|m| m.modified()).ok());
        });
        self.probe = Some((watched, rx, Instant::now()));
        None
    }

}
