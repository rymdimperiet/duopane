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

/// Puts entries in name order (see `natural_cmp`), the order `apply_view`
/// builds every other one on. Done on the reading thread, as it takes a while
/// for a big flat view.
fn sort_by_name(all: &mut Vec<Entry>) {
    let lang = collation();
    let mut keyed: Vec<(NameKey, Entry)> = std::mem::take(all).into_iter().map(|e| (NameKey::new(&e.name, lang), e)).collect();
    keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    *all = keyed.into_iter().map(|(_, e)| e).collect();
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

    fn clamp_cursor(&mut self) {
        if self.entries.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.entries.len() {
            self.cursor = self.entries.len() - 1;
        }
    }

    pub fn set_sort(&mut self, key: SortKey) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = true;
        }
        // A second sort by the same thing would do nothing.
        if self.then.is_some_and(|(k, _)| k == key) {
            self.then = None;
        }
        self.apply_view();
        self.scroll_to_cursor = true;
    }

    /// Sets the second sort: first ascending, then reversed, then off. Picking
    /// what the list is already sorted by turns it off.
    pub fn set_then_sort(&mut self, key: SortKey) {
        self.then = match self.then {
            _ if key == self.sort => None,
            Some((k, true)) if k == key => Some((key, false)),
            Some((k, false)) if k == key => None,
            _ => Some((key, true)),
        };
        self.apply_view();
        self.scroll_to_cursor = true;
    }

    /// The "Sort names" setting changed: names go in the new order.
    pub fn resort_names(&mut self) {
        sort_by_name(&mut self.all);
        self.apply_view();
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

    pub fn cursor_entry(&self) -> Option<&Entry> {
        self.entries.get(self.cursor)
    }

    /// The selected entries, or the entry under the cursor when nothing is selected.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.selected.is_empty() {
            self.cursor_entry().filter(|e| !e.is_up()).map(|e| vec![e.path.clone()]).unwrap_or_default()
        } else {
            self.entries
                .iter()
                .filter(|e| self.selected.contains(&e.name))
                .map(|e| e.path.clone())
                .collect()
        }
    }

    pub fn set_cursor(&mut self, i: usize) {
        self.cursor = i;
        self.clamp_cursor();
        self.scroll_to_cursor = true;
    }

    pub fn set_cursor_to_name(&mut self, name: &str) {
        if self.loading.is_some() {
            self.want_cursor = Some(name.to_string());
            return;
        }
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.set_cursor(i);
        }
    }

    /// How far the list scrolls at most, with rows `row_h` high.
    pub fn max_offset(&self, row_h: f32) -> f32 {
        (self.entries.len() as f32 * row_h - self.view_height).max(0.0)
    }

    /// The scroll position that shows the cursor row whole, moving as little as can be.
    pub fn offset_showing_cursor(&self, row_h: f32) -> f32 {
        let top = self.cursor as f32 * row_h;
        let bottom = top + row_h;
        let vh = self.view_height.max(row_h);
        let off = self.scroll_to.unwrap_or(self.scroll_offset);
        if top < off {
            top
        } else if bottom > off + vh {
            // Whole rows, so rows start at the top as with the wheel (the last
            // one showing may be cut off); at the end, the end.
            (((bottom - vh) / row_h).ceil() * row_h).min(self.max_offset(row_h).max(top))
        } else {
            off
        }
    }

    /// Scrolls by whole rows, from the nearest row start. A cursor that would
    /// go out of view is carried along at the edge, so the keys go on from
    /// what's on screen (and Enter never opens something out of sight).
    pub fn scroll_rows(&mut self, rows: f32, row_h: f32) {
        let from = self.scroll_to.unwrap_or(self.scroll_offset);
        let to = (((from / row_h).round() + rows) * row_h).clamp(0.0, self.max_offset(row_h));
        self.scroll_to = Some(to);
        self.keep_cursor_in_view(row_h);
    }

    /// Moves the cursor to the nearest row that shows whole, where the list
    /// is (about to be) scrolled to, if it's out of view.
    pub fn keep_cursor_in_view(&mut self, row_h: f32) {
        if self.entries.is_empty() {
            return;
        }
        let at = self.scroll_to.unwrap_or(self.scroll_offset);
        let first = (at / row_h).ceil() as usize;
        let last = (((at + self.view_height) / row_h).floor() as usize).saturating_sub(1).max(first);
        self.cursor = self.cursor.clamp(first, last).min(self.entries.len() - 1);
    }

    /// Scrolls by `by` points from where it is (or is about to be), within the list.
    pub fn scroll_by(&mut self, by: f32, row_h: f32) {
        let from = self.scroll_to.unwrap_or(self.scroll_offset);
        self.scroll_to = Some((from + by).clamp(0.0, self.max_offset(row_h)));
    }

    /// Moves the cursor. With `extend`, the rows passed over get the opposite
    /// selection state of the row the move started on.
    pub fn move_cursor(&mut self, delta: isize, extend: bool) {
        let n = self.entries.len();
        if n == 0 {
            return;
        }
        let old = self.cursor;
        let new = (old as isize + delta).clamp(0, n as isize - 1) as usize;
        if extend {
            let state = !self.is_selected(old);
            let range: Vec<usize> = if new > old {
                (old..new).collect()
            } else if new < old {
                (new + 1..=old).collect()
            } else {
                vec![old]
            };
            for i in range {
                self.set_selected(i, state);
            }
            if new == old {
                self.set_selected(new, state);
            }
        }
        self.cursor = new;
        self.scroll_to_cursor = true;
    }

    pub fn is_selected(&self, i: usize) -> bool {
        self.entries.get(i).is_some_and(|e| self.selected.contains(&e.name))
    }

    pub fn set_selected(&mut self, i: usize, on: bool) {
        if let Some(e) = self.entries.get(i).filter(|e| !e.is_up()) {
            if on {
                self.selected.insert(e.name.clone());
            } else {
                self.selected.remove(&e.name);
            }
        }
    }

    pub fn toggle_selected(&mut self, i: usize) {
        let on = !self.is_selected(i);
        self.set_selected(i, on);
    }

    pub fn select_range(&mut self, a: usize, b: usize) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        for i in lo..=hi.min(self.entries.len().saturating_sub(1)) {
            self.set_selected(i, true);
        }
    }

    pub fn select_all(&mut self) {
        self.selected = self.entries.iter().filter(|e| !e.is_up()).map(|e| e.name.clone()).collect();
    }

    pub fn invert_selection(&mut self) {
        self.selected = self
            .entries
            .iter()
            .filter(|e| !e.is_up() && !self.selected.contains(&e.name))
            .map(|e| e.name.clone())
            .collect();
    }

    /// Selects (or deselects) every entry matching `mask`. Returns how many matched.
    /// See [`Mask`] for the mask syntax.
    pub fn select_by_mask(&mut self, mask: &str, on: bool) -> usize {
        let mask = Mask::parse(mask);
        // Selecting takes folders only with a mask ending in "/"; deselecting takes
        // them whatever the mask, or "*" would leave selected folders behind.
        let hit = |e: &Entry| if on { mask.matches(&e.name, e.is_dir) } else { mask.matches_any(&e.name) };
        let names: Vec<String> = self.entries.iter().filter(|e| !e.is_up() && hit(e)).map(|e| e.name.clone()).collect();
        for n in &names {
            if on {
                self.selected.insert(n.clone());
            } else {
                self.selected.remove(n);
            }
        }
        names.len()
    }

    /// Alt+Plus / Alt+Minus: selects (or deselects) the files of the same type as
    /// the one under the cursor. Returns how many there are.
    pub fn select_same_type(&mut self, on: bool) -> usize {
        let Some(cur) = self.cursor_entry().filter(|e| !e.is_up()) else { return 0 };
        let (dir, ext) = (cur.is_dir, cur.extension());
        let names: Vec<String> = self
            .entries
            .iter()
            .filter(|e| !e.is_up() && e.is_dir == dir && e.extension() == ext)
            .map(|e| e.name.clone())
            .collect();
        for n in &names {
            if on {
                self.selected.insert(n.clone());
            } else {
                self.selected.remove(n);
            }
        }
        names.len()
    }

    /// Changes the Ctrl+S filter, keeping the cursor on the same entry if it's still shown.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.to_string();
        self.apply_view();
        self.scroll_to_cursor = true;
    }

    /// Jumps to the first entry starting with `prefix` (or containing it).
    pub fn quick_find(&mut self, prefix: &str) -> bool {
        let p = prefix.to_lowercase();
        let found = self
            .entries
            .iter()
            .position(|e| e.name.to_lowercase().starts_with(&p))
            .or_else(|| self.entries.iter().position(|e| e.name.to_lowercase().contains(&p)));
        if let Some(i) = found {
            self.set_cursor(i);
            true
        } else {
            false
        }
    }

    /// ↓ / ↑ while typing a name to jump to: the next (or previous, `dir` -1)
    /// name that matches as `quick_find` does, round to the start at the end.
    /// Stays put when there's no other.
    pub fn quick_step(&mut self, prefix: &str, dir: isize) {
        let p = prefix.to_lowercase();
        let starts: Vec<usize> = (0..self.entries.len()).filter(|&i| self.entries[i].name.to_lowercase().starts_with(&p)).collect();
        let hits = if starts.is_empty() { (0..self.entries.len()).filter(|&i| self.entries[i].name.to_lowercase().contains(&p)).collect() } else { starts };
        let next = if dir > 0 {
            hits.iter().find(|&&i| i > self.cursor).or(hits.first())
        } else {
            hits.iter().rev().find(|&&i| i < self.cursor).or(hits.last())
        };
        if let Some(&i) = next {
            self.set_cursor(i);
        }
    }

    /// (folders, files, selected count, selected bytes)
    /// Folders, files, how many are selected and their size together. The last
    /// is true while selected folders are still being counted (see `count_folders`).
    pub fn summary(&self) -> (usize, usize, usize, u64, bool) {
        let dirs = self.entries.iter().filter(|e| e.is_dir && !e.is_up()).count();
        let files = self.entries.iter().filter(|e| !e.is_dir).count();
        let sel: Vec<&Entry> = self.entries.iter().filter(|e| self.selected.contains(&e.name)).collect();
        let known = &self.folder_sizes.known;
        let bytes = sel.iter().map(|e| if e.is_dir { known.get(&e.path).copied().unwrap_or(0) } else { e.size }).sum();
        let counting = sel.iter().any(|e| e.is_dir && !known.contains_key(&e.path));
        (dirs, files, sel.len(), bytes, counting)
    }

    /// Picks up folder sizes counted so far, and starts counting selected
    /// folders that aren't yet. Called each frame the footer is drawn.
    pub fn count_folders(&mut self) {
        let fs_ = &mut self.folder_sizes;
        let mut arrived = false;
        while let Ok((p, n)) = fs_.rx.try_recv() {
            fs_.counting.remove(&p);
            fs_.known.insert(p, n);
            arrived = true;
        }
        // Sorted by size: the folders take their places once all are counted
        // (not as each arrives, which would shuffle the list under the cursor).
        let by_size = self.sort == SortKey::Size || self.then.is_some_and(|(k, _)| k == SortKey::Size);
        if arrived && fs_.counting.is_empty() && by_size {
            self.apply_view();
        }
        let fs_ = &mut self.folder_sizes;
        let all = fs_.all;
        let new: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.is_dir && !e.is_up() && (all || self.selected.contains(&e.name)))
            .map(|e| e.path.clone())
            .filter(|p| !fs_.known.contains_key(p) && !fs_.counting.contains(p))
            .collect();
        if new.is_empty() {
            return;
        }
        if self.archive.is_some() {
            // The archive's index already knows.
            for p in new {
                let n = self.archive_size(&p);
                self.folder_sizes.known.insert(p, n);
            }
            return;
        }
        fs_.counting.extend(new.iter().cloned());
        let (tx, stop) = (fs_.tx.clone(), fs_.stop.clone());
        std::thread::spawn(move || {
            for p in new {
                let n = crate::fs_ops::tree_size_until(&p, &stop);
                if stop.load(AtomicOrdering::Relaxed) || tx.send((p, n)).is_err() {
                    return;
                }
            }
        });
    }

    /// Whether folder sizes are being counted (to keep the window updating).
    pub fn counting_folders(&self) -> bool {
        !self.folder_sizes.counting.is_empty()
    }

    /// Free and total bytes on this folder's drive, once known (None where
    /// it can't be told, or while it's first being asked).
    pub fn disk_space(&mut self, ctx: &eframe::egui::Context) -> Option<(u64, u64)> {
        let dir = self.real_dir();
        let d = &mut self.disk;
        if let Some(rx) = &d.asking {
            match rx.try_recv() {
                Ok((p, v)) => {
                    (d.path, d.value) = (p, v);
                    d.asking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => d.asking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let stale = d.path != dir || d.asked.is_none_or(|t| t.elapsed() >= DISK_SPACE_EVERY);
        if d.asking.is_none() && stale {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            let p = dir.clone();
            std::thread::spawn(move || {
                let v = crate::places::space(&p);
                let _ = tx.send((p, v));
                ctx.request_repaint();
            });
            d.asking = Some(rx);
            d.asked = Some(Instant::now());
        }
        // Another folder's answer may be about another drive: none until it's in.
        if d.path == dir { d.value } else { None }
    }

    /// Alt+Shift+Enter: counts what every folder here holds, afresh.
    pub fn count_all_folders(&mut self) {
        self.stop_counting();
        self.folder_sizes = FolderSizes::with(true, HashMap::new());
        self.count_folders();
    }

    /// Esc while every folder is being counted: stops, keeping the sizes
    /// found so far. Returns whether there was such a count.
    pub fn stop_counting(&mut self) -> bool {
        let fs_ = &mut self.folder_sizes;
        if !fs_.all || fs_.counting.is_empty() {
            return false;
        }
        fs_.stop.store(true, AtomicOrdering::Relaxed);
        let known = std::mem::take(&mut fs_.known);
        self.folder_sizes = FolderSizes::with(false, known);
        true
    }

    /// How many folders are left to count, while every folder is being counted.
    pub fn counting_all_left(&self) -> Option<usize> {
        let fs_ = &self.folder_sizes;
        (fs_.all && !fs_.counting.is_empty()).then_some(fs_.counting.len())
    }

    /// What a folder holds, once counted; None while it's being counted, or
    /// if it isn't. The bool says whether it's being counted.
    pub fn folder_size(&self, p: &Path) -> (Option<u64>, bool) {
        let fs_ = &self.folder_sizes;
        (fs_.known.get(p).copied(), fs_.counting.contains(p))
    }
}

/// Whether a name passes the Ctrl+S filter: it contains the text (ignoring case),
/// or matches it as a mask when it has * or ?. ".." always does.
fn filter_matches(filter: &str, name: &str) -> bool {
    if filter.is_empty() || name == ".." {
        return true;
    }
    if filter.contains(['*', '?']) {
        Mask::parse(filter).matches_any(name)
    } else {
        name.to_lowercase().contains(&filter.to_lowercase())
    }
}

/// "Compare folders": the names to select on each side so that copying them
/// would bring the other side up to date. That's what is missing over there, and
/// files that are newer here. Files with the same time but different sizes are
/// selected on both sides, so you can choose. Folders that exist on both sides
/// aren't looked inside.
pub fn compare(a: &Pane, b: &Pane) -> (HashSet<String>, HashSet<String>) {
    // FAT drives keep times to 2 seconds, so a copy can look a little older.
    const SLACK: Duration = Duration::from_secs(2);
    let index = |p: &Pane| p.entries.iter().filter(|e| !e.is_up()).map(|e| (e.name.clone(), e.clone())).collect::<HashMap<_, _>>();
    let (left, right) = (index(a), index(b));
    let (mut l, mut r) = (HashSet::new(), HashSet::new());
    for (name, x) in &left {
        let Some(y) = right.get(name) else {
            l.insert(name.clone());
            continue;
        };
        if x.is_dir && y.is_dir {
            continue;
        }
        if x.is_dir != y.is_dir {
            l.insert(name.clone());
            r.insert(name.clone());
            continue;
        }
        let (tx, ty) = (x.modified.unwrap_or(SystemTime::UNIX_EPOCH), y.modified.unwrap_or(SystemTime::UNIX_EPOCH));
        if tx > ty + SLACK {
            l.insert(name.clone());
        } else if ty > tx + SLACK {
            r.insert(name.clone());
        } else if x.size != y.size {
            l.insert(name.clone());
            r.insert(name.clone());
        }
    }
    r.extend(right.keys().filter(|n| !left.contains_key(*n)).cloned());
    (l, r)
}

/// A selection mask in the style of Double Commander / Total Commander:
///
/// - `*` matches any run of characters, `?` exactly one; case doesn't matter
/// - several masks are separated by `;`, e.g. `*.jpg;*.png`
/// - masks after `|` exclude, e.g. `*.txt | readme*`
/// - a mask ending in `/` matches folders, e.g. `src*/`; others match files only
///   (`*` alone, or `*.*`, therefore selects all files but no folders). Deselecting
///   ignores that and takes folders too, so `*` clears a whole selection.
pub struct Mask {
    include: Vec<(Vec<char>, bool)>,
    exclude: Vec<(Vec<char>, bool)>,
}

impl Mask {
    pub fn parse(text: &str) -> Mask {
        let (inc, exc) = match text.split_once('|') {
            Some((a, b)) => (a, b),
            None => (text, ""),
        };
        let list = |s: &str| -> Vec<(Vec<char>, bool)> {
            s.split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let dirs = p.ends_with('/') || p.ends_with('\\');
                    let p = p.trim_end_matches(['/', '\\']);
                    // "*.*" also matches names without a dot, like other commanders do.
                    let p = if p == "*.*" { "*" } else { p };
                    (p.to_lowercase().chars().collect(), dirs)
                })
                .collect()
        };
        let mut include = list(inc);
        if include.is_empty() && !exc.trim().is_empty() {
            include.push((vec!['*'], false));
        }
        Mask { include, exclude: list(exc) }
    }

    pub fn matches(&self, name: &str, is_dir: bool) -> bool {
        self.matches_as(name, Some(is_dir))
    }

    /// Like [`Mask::matches`], but files and folders alike (for deselecting).
    pub fn matches_any(&self, name: &str) -> bool {
        self.matches_as(name, None)
    }

    fn matches_as(&self, name: &str, is_dir: Option<bool>) -> bool {
        let n: Vec<char> = name.to_lowercase().chars().collect();
        let hit = |list: &[(Vec<char>, bool)]| list.iter().any(|(p, dirs)| is_dir.is_none_or(|d| *dirs == d) && glob(p, &n));
        hit(&self.include) && !hit(&self.exclude)
    }
}

/// Wildcard match of a whole name against a mask with `*` and `?` (exact case).
pub(crate) fn glob_str(mask: &str, name: &str) -> bool {
    glob(&mask.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
}

/// Wildcard match with `*` and `?`.
fn glob(p: &[char], s: &[char]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, si));
            pi += 1;
        } else if let Some((sp, ss)) = star {
            pi = sp + 1;
            si = ss + 1;
            star = Some((sp, ss + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// An archive's index kept from the last read: (file, its modification time, index).
type IndexCache = Option<(PathBuf, Option<SystemTime>, Arc<crate::archive::Index>)>;

/// Reads a folder, or a folder inside an archive. Runs on a background thread.
fn fetch(path: &Path, cache: IndexCache) -> Result<Fetched, String> {
    if !path.is_dir() {
        if let Some(file) = archive_file_in(path) {
            return fetch_archive(path, &file, cache);
        }
    }
    let all = read_entries(path).map_err(|e| tr!("cant-open", name = path.display().to_string(), error = e.to_string()))?;
    let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
    Ok(Fetched::Dir { all, mtime })
}

/// Search results as entries: named by their path below the searched folder, so
/// files with the same name in different folders stay apart. Ones that no longer
/// exist are left out.
fn fetch_results(set: Arc<ResultSet>, show_hidden: bool, stop: &AtomicBool) -> Fetched {
    let set = if set.flat {
        let (paths, cut) = walk_flat(&set.root, show_hidden, stop);
        Arc::new(ResultSet { query: set.query.clone(), root: set.root.clone(), paths, flat: true, cut })
    } else {
        set
    };
    let all = set
        .paths
        .iter()
        .filter_map(|p| {
            let lmeta = fs::symlink_metadata(p).ok()?;
            let is_symlink = lmeta.file_type().is_symlink();
            let meta = if is_symlink { fs::metadata(p).unwrap_or(lmeta) } else { lmeta };
            let name = p.strip_prefix(&set.root).unwrap_or(p).to_string_lossy().into_owned();
            Some(Entry {
                name,
                path: p.clone(),
                is_dir: meta.is_dir(),
                is_symlink,
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified: meta.modified().ok(),
                executable: is_executable(&meta),
            })
        })
        .collect();
    Fetched::Results { all, set }
}

/// Every file below `root` (links to files too, but no folders), for flat
/// view. Links to folders aren't followed and other drives mounted below
/// aren't entered, so it can't loop or wander off over the network. Returns
/// whether it stopped at [`FLAT_LIMIT`].
fn walk_flat(root: &Path, show_hidden: bool, stop: &AtomicBool) -> (Vec<PathBuf>, bool) {
    #[cfg(unix)]
    let device = |p: &Path| fs::symlink_metadata(p).ok().map(|m| std::os::unix::fs::MetadataExt::dev(&m));
    #[cfg(not(unix))]
    let device = |_: &Path| Some(0u64);
    let home = device(root);
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if stop.load(AtomicOrdering::Relaxed) {
                return (out, false);
            }
            if !show_hidden && e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                if device(&p) == home {
                    todo.push(p);
                }
            } else if !(ft.is_symlink() && p.is_dir()) {
                out.push(p);
                if out.len() >= FLAT_LIMIT {
                    return (out, true);
                }
            }
        }
    }
    (out, false)
}

/// Lists a folder inside an archive, like a normal folder.
fn fetch_archive(path: &Path, file: &Path, cache: IndexCache) -> Result<Fetched, String> {
    let inner = path.strip_prefix(file).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    let inner = inner.trim_matches('/').to_string();
    let mtime = fs::metadata(file).and_then(|m| m.modified()).ok();
    let index = match cache {
        Some((f, m, index)) if f == file && m == mtime => index,
        _ => Arc::new(crate::archive::build_index(file).map_err(|e| tr!("cant-open", name = file.display().to_string(), error = e.to_string()))?),
    };
    if !index.is_dir(&inner) {
        return Err(tr!("archive-no-folder", folder = &inner, archive = file.display().to_string()));
    }
    let all = index
        .children(&inner)
        .map(|e| Entry {
            name: e.path.rsplit('/').next().unwrap_or(&e.path).to_string(),
            path: file.join(&e.path),
            is_dir: e.is_dir,
            is_symlink: false,
            size: e.size,
            modified: e.modified,
            executable: false,
        })
        .collect();
    Ok(Fetched::Archive { all, state: ArchiveState { file: file.to_path_buf(), index, mtime } })
}

/// Runs `f` on a thread of its own and waits up to `wait` for the answer. For disk
/// access on the UI thread that could hang on a network folder whose server is
/// gone: a call that doesn't finish in time is left behind to finish on its own.
pub fn within<T: Send + 'static>(wait: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(wait).ok()
}

/// If `path` is an archive file, or a folder inside one, returns the archive file.
fn archive_file_in(path: &Path) -> Option<PathBuf> {
    let mut p = Some(path);
    while let Some(cur) = p {
        if let Ok(m) = fs::metadata(cur) {
            return (m.is_file() && crate::archive::is_archive(cur)).then(|| cur.to_path_buf());
        }
        p = cur.parent();
    }
    None
}

fn read_entries(path: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for de in fs::read_dir(path)? {
        let Ok(de) = de else { continue };
        let p = de.path();
        let name = de.file_name().to_string_lossy().into_owned();
        let lmeta = de.metadata().ok();
        let is_symlink = lmeta.as_ref().is_some_and(|m| m.file_type().is_symlink());
        let meta = if is_symlink { fs::metadata(&p).ok().or(lmeta) } else { lmeta };
        let (is_dir, size, modified) = match &meta {
            Some(m) => (m.is_dir(), if m.is_dir() { 0 } else { m.len() }, m.modified().ok()),
            None => (false, 0, None),
        };
        let executable = meta.as_ref().is_some_and(is_executable);
        out.push(Entry { name, path: p, is_dir, is_symlink, size, modified, executable });
    }
    Ok(out)
}

/// A regular file anyone may run (Unix permission bits; never on other systems).
pub(crate) fn is_executable(m: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        false
    }
}

/// Name order, as people expect it rather than by character codes:
/// - case doesn't matter, and "file2" comes before "file10";
/// - accents don't count: "Éric" sorts with the E's;
/// - punctuation and symbols are skipped: "“Weird Al”" sorts under W;
/// - Å, Ä, Ö (and Æ, Ø) go after Z in Swedish, Finnish, Danish and Norwegian,
///   following the "Sort names" setting, which by default follows the
///   system's language; elsewhere they're A and O.
///
/// Names that only differ in what's ignored are then put in the plain order, so
/// the order is always the same.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let lang = collation();
    NameKey::new(a, lang).cmp(&NameKey::new(b, lang)).then_with(|| a.cmp(b))
}

/// What a name sorts by (see `natural_cmp`), made once so a long list can be
/// sorted without making it again for every comparison.
struct NameKey {
    key: Vec<char>,
    lower: Vec<char>,
}

impl NameKey {
    fn new(name: &str, lang: Collation) -> NameKey {
        NameKey { key: sort_key(name, lang), lower: name.to_lowercase().chars().collect() }
    }

    fn cmp(&self, other: &NameKey) -> Ordering {
        natural(&self.key, &other.key).then_with(|| natural(&self.lower, &other.lower))
    }
}

/// How letters beyond A–Z are ordered (the "Sort names" setting).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Collation {
    /// Accents dropped: Å Ä → A, Ö Ø → O.
    Plain,
    /// Swedish and Finnish: … X Y Z Å Ä Ö (Æ as Ä, Ø as Ö, Ü as Y).
    Swedish,
    /// Danish and Norwegian: … X Y Z Æ Ø Å (Ä as Æ, Ö as Ø, Ü as Y).
    Danish,
}

impl Collation {
    pub const ALL: [Collation; 3] = [Collation::Plain, Collation::Swedish, Collation::Danish];

    pub fn label(self) -> String {
        match self {
            Collation::Plain => tr!("sort-plain"),
            Collation::Swedish => tr!("sort-swedish"),
            Collation::Danish => tr!("sort-danish"),
        }
    }

    /// The order the system's language (LC_ALL, LC_COLLATE, LANG) asks for.
    pub fn system() -> Collation {
        static LANG: std::sync::OnceLock<Collation> = std::sync::OnceLock::new();
        *LANG.get_or_init(|| {
            let lang = ["LC_ALL", "LC_COLLATE", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
            collation_for(&lang)
        })
    }
}

/// The order chosen in the settings: 0 follows the system, else 1 + index in `Collation::ALL`.
/// Kept here rather than passed around because names are compared in many places.
static CHOSEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Sets the name order (None: follow the system's language). Panes need `apply_view` to re-sort.
pub fn set_collation(c: Option<Collation>) {
    let n = c.map_or(0, |c| 1 + Collation::ALL.iter().position(|&x| x == c).unwrap_or(0) as u8);
    CHOSEN.store(n, std::sync::atomic::Ordering::Relaxed);
}

fn collation() -> Collation {
    match CHOSEN.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Collation::system(),
        n => Collation::ALL[(n as usize - 1).min(2)],
    }
}

fn collation_for(lang: &str) -> Collation {
    match lang.split(['_', '.', '@', '-']).next().unwrap_or("") {
        "sv" | "fi" => Collation::Swedish,
        "da" | "nb" | "nn" | "no" => Collation::Danish,
        _ => Collation::Plain,
    }
}

/// The letters and digits of a name, in lower case without accents. Letters
/// that come after z are given the codes just past 'z' (punctuation, which
/// lives there in ASCII, has been dropped by then).
fn sort_key(name: &str, lang: Collation) -> Vec<char> {
    const AFTER_Z: [char; 3] = ['{', '|', '}'];
    let mut out = Vec::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        if !c.is_alphanumeric() && !c.is_whitespace() {
            continue;
        }
        let nordic = match (lang, c) {
            (Collation::Swedish, 'å') => Some(AFTER_Z[0]),
            (Collation::Swedish, 'ä' | 'æ') => Some(AFTER_Z[1]),
            (Collation::Swedish, 'ö' | 'ø') => Some(AFTER_Z[2]),
            (Collation::Danish, 'æ' | 'ä') => Some(AFTER_Z[0]),
            (Collation::Danish, 'ø' | 'ö') => Some(AFTER_Z[1]),
            (Collation::Danish, 'å') => Some(AFTER_Z[2]),
            (Collation::Swedish | Collation::Danish, 'ü') => Some('y'),
            _ => None,
        };
        if let Some(n) = nordic {
            out.push(n);
            continue;
        }
        match base_letters(c) {
            Some(base) => out.extend(base.chars()),
            None => out.push(c),
        }
    }
    out
}

/// The plain letters an accented Latin letter (lower case) sorts as.
fn base_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

/// Compares character by character, but runs of digits by their value.
fn natural(a: &[char], b: &[char]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    loop {
        match (a.get(i), b.get(j)) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (si, sj) = (i, j);
                while a.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
                while b.get(j).is_some_and(char::is_ascii_digit) {
                    j += 1;
                }
                let trim = |d: &[char]| d.iter().skip_while(|c| **c == '0').copied().collect::<Vec<_>>();
                let (ta, tb) = (trim(&a[si..i]), trim(&b[sj..j]));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(&tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                i += 1;
                j += 1;
            }
        }
    }
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v >= 100.0 {
        format!("{v:.0} {}", UNITS[u])
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ↓ / ↑ while typing a name go round the names that match.
    #[test]
    fn stepping_through_names_that_match() {
        let dir = std::env::temp_dir().join(format!("duopane-quickstep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for name in ["Anna", "John 1", "Mary", "John 2", "Johnny"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        while p.is_loading() {
            let _ = p.poll_loading();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let at = |p: &Pane| p.entries[p.cursor].name.clone();
        assert!(p.quick_find("john"));
        assert_eq!(at(&p), "John 1");
        p.quick_step("john", 1);
        assert_eq!(at(&p), "John 2");
        p.quick_step("john", 1);
        assert_eq!(at(&p), "Johnny");
        p.quick_step("john", 1);
        assert_eq!(at(&p), "John 1", "round to the first");
        p.quick_step("john", -1);
        assert_eq!(at(&p), "Johnny", "and back to the last");
        // Only one that matches: it stays there.
        p.quick_find("mary");
        p.quick_step("mary", 1);
        assert_eq!(at(&p), "Mary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn natural_sorting() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("B", "a"), Ordering::Greater);
        assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
        // Accents and punctuation don't count; their order is still fixed.
        assert_eq!(natural_cmp("Éric Serra", "Eagles"), Ordering::Greater);
        assert_eq!(natural_cmp("Éric Serra", "ZZ Top"), Ordering::Less);
        assert_eq!(natural_cmp("“Weird Al” Yankovic", "Wolfmother"), Ordering::Less);
        assert_eq!(natural_cmp("“Weird Al” Yankovic", "Van Halen"), Ordering::Greater);
        assert_eq!(natural_cmp("...", "a"), Ordering::Less);
        assert_ne!(natural_cmp("Eric", "Éric"), Ordering::Equal);
        assert_eq!(natural_cmp("track 9", "Track 10"), Ordering::Less);
        // Nordic letters, by language.
        let order = |lang, names: &[&str]| {
            let mut v = names.to_vec();
            v.sort_by(|a, b| natural(&sort_key(a, lang), &sort_key(b, lang)));
            v.join(" ")
        };
        let names = ["Öland", "Åre", "Zorn", "Ärla", "Oslo", "Øresund", "Aalto"];
        assert_eq!(order(collation_for("sv_SE.UTF-8"), &names), "Aalto Oslo Zorn Åre Ärla Öland Øresund");
        assert_eq!(order(collation_for("da_DK"), &names), "Aalto Oslo Zorn Ärla Öland Øresund Åre");
        assert_eq!(order(collation_for("en_US.UTF-8"), &names), "Aalto Åre Ärla Öland Øresund Oslo Zorn");
    }

    #[test]
    fn masks() {
        let m = Mask::parse("*.jpg;*.PNG");
        assert!(m.matches("Cat.JPG", false));
        assert!(m.matches("a.png", false));
        assert!(!m.matches("a.jpg", true)); // folders need a trailing "/"
        assert!(!m.matches("a.gif", false));
        let m = Mask::parse("*.txt | readme*");
        assert!(m.matches("notes.txt", false));
        assert!(!m.matches("README.txt", false));
        let m = Mask::parse("src*/");
        assert!(m.matches("src-old", true));
        assert!(!m.matches("src-old", false));
        let m = Mask::parse("*.*");
        assert!(m.matches("Makefile", false));
        let m = Mask::parse("report-??.pdf");
        assert!(m.matches("report-07.pdf", false));
        assert!(!m.matches("report-7.pdf", false));
        let m = Mask::parse("| *.tmp");
        assert!(m.matches("a.txt", false));
        assert!(!m.matches("a.tmp", false));
    }

    #[test]
    fn changes_on_disk_are_noticed_without_waiting_on_the_disk() {
        let dir = std::env::temp_dir().join(format!("duopane-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.txt"), "x").unwrap();
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        assert!(p.entries.iter().any(|e| e.name == "old.txt"));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        let t = Instant::now();
        while !p.entries.iter().any(|e| e.name == "new.txt") {
            // Never waits for the answer itself; it comes back on a later call.
            let call = Instant::now();
            let waited = p.watch_disk();
            assert!(call.elapsed() < Duration::from_millis(50));
            assert!(waited.is_none_or(|(path, _)| path == dir), "only this folder is looked at");
            let _ = p.poll_loading();
            assert!(t.elapsed() < Duration::from_secs(5), "the new file never showed up");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn within_gives_up_on_calls_that_hang() {
        assert_eq!(within(Duration::from_secs(5), || 7), Some(7));
        assert_eq!(within(Duration::from_millis(20), || std::thread::sleep(Duration::from_secs(2))), None);
        assert_eq!(crate::places::network_mount_of(&std::env::temp_dir().join("x")).map(|m| m.1), None);
    }

    #[test]
    fn filter_same_type_and_compare() {
        let base = std::env::temp_dir().join(format!("duopane-filter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b) = (base.join("a"), base.join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d.join("both")).unwrap();
        }
        std::fs::create_dir_all(a.join("Photos")).unwrap();
        for (name, len) in [("a1.jpg", 1), ("a2.JPG", 2), ("notes.txt", 3), ("photo-list.md", 4), ("same.txt", 5), ("newer.txt", 6), ("bigger.txt", 7)] {
            std::fs::write(a.join(name), vec![0u8; len]).unwrap();
        }
        for (name, len) in [("same.txt", 5), ("newer.txt", 6), ("bigger.txt", 70), ("only-b.txt", 1)] {
            std::fs::write(b.join(name), vec![0u8; len]).unwrap();
        }
        // newer.txt: older on the right.
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options().write(true).open(b.join("newer.txt")).unwrap().set_modified(old).unwrap();
        for n in ["same.txt", "bigger.txt"] {
            let t = std::fs::metadata(a.join(n)).unwrap().modified().unwrap();
            std::fs::File::options().write(true).open(b.join(n)).unwrap().set_modified(t).unwrap();
        }

        let mut p = Pane::new(&a, false, true, SortKey::Name, true);
        let names = |p: &Pane| p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
        // Filtering: contains, ignoring case, folders too; ".." stays.
        p.set_filter("photo");
        assert_eq!(names(&p), ".. Photos photo-list.md");
        p.set_filter("*.jpg");
        assert_eq!(names(&p), ".. a1.jpg a2.JPG");
        // What the filter hides isn't acted on, even if it was selected before.
        p.set_filter("");
        p.select_all();
        p.set_filter("notes");
        assert_eq!(p.targets(), vec![a.join("notes.txt")]);
        p.set_filter("");
        p.selected.clear();

        // Same type: from the cursor, case doesn't matter.
        p.set_cursor_to_name("a1.jpg");
        assert_eq!(p.select_same_type(true), 2);
        assert!(p.selected.contains("a2.JPG") && p.selected.len() == 2);
        p.select_same_type(false);
        assert!(p.selected.is_empty());

        // Going to another folder drops the filter.
        p.set_filter("zzz");
        p.filtering = true;
        p.navigate(&b).unwrap();
        assert!(p.filter.is_empty() && !p.filtering);
        assert!(p.entries.iter().any(|e| e.name == "only-b.txt"));

        let left = Pane::new(&a, false, true, SortKey::Name, true);
        let right = Pane::new(&b, false, true, SortKey::Name, true);
        let (l, r) = compare(&left, &right);
        let sorted = |s: HashSet<String>| {
            let mut v: Vec<String> = s.into_iter().collect();
            v.sort();
            v.join(" ")
        };
        assert_eq!(sorted(l), "Photos a1.jpg a2.JPG bigger.txt newer.txt notes.txt photo-list.md");
        assert_eq!(sorted(r), "bigger.txt only-b.txt");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn second_sort() {
        let dir = std::env::temp_dir().join(format!("duopane-thensort-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, len) in [("b.jpg", 30), ("a.jpg", 10), ("c.jpg", 20), ("z.txt", 5), ("y.txt", 50)] {
            std::fs::write(dir.join(name), vec![0u8; len]).unwrap();
        }
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        let names = |p: &Pane| p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(" ");
        p.set_sort(SortKey::Extension);
        assert_eq!(names(&p), "a.jpg b.jpg c.jpg y.txt z.txt", "type, then name");
        p.set_then_sort(SortKey::Size);
        assert_eq!(names(&p), "a.jpg c.jpg b.jpg z.txt y.txt", "type, then smallest first");
        p.set_then_sort(SortKey::Size);
        assert_eq!(names(&p), "b.jpg c.jpg a.jpg y.txt z.txt", "type, then largest first");
        // Reversing the first sort leaves the second as it is.
        p.set_sort(SortKey::Extension);
        assert_eq!(names(&p), "y.txt z.txt b.jpg c.jpg a.jpg");
        // A third press turns it off; so does sorting by the same thing first.
        p.set_then_sort(SortKey::Size);
        assert_eq!(p.then, None);
        p.set_then_sort(SortKey::Size);
        p.set_sort(SortKey::Size);
        assert_eq!(p.then, None);
        p.set_then_sort(SortKey::Size);
        assert_eq!(p.then, None, "the first sort can't be the second too");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deselecting_by_mask_takes_folders_too() {
        let dir = std::env::temp_dir().join(format!("duopane-demask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        p.select_by_mask("*", true);
        assert_eq!(p.selected.len(), 1, "selecting * takes the files only");
        p.select_all();
        assert_eq!(p.selected.len(), 3);
        p.select_by_mask("p*", false);
        assert!(!p.selected.contains("photos"), "a folder is deselected by a plain mask");
        p.select_by_mask("* | src", false);
        assert_eq!(p.selected.iter().collect::<Vec<_>>(), ["src"], "exclusions still count");
        p.select_by_mask("*", false);
        assert!(p.selected.is_empty(), "* clears the whole selection");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dotdot_row() {
        let dir = std::env::temp_dir().join(format!("duopane-dotdot-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
        assert_eq!(p.entries[0].name, "..");
        assert_eq!(p.entries[0].path, dir.parent().unwrap());
        p.set_cursor(0);
        assert!(p.targets().is_empty(), ".. must never be copied or deleted");
        p.select_all();
        assert!(!p.selected.contains(".."));
        assert_eq!(p.summary().0, 1); // one real folder
        p.sort = SortKey::Size;
        p.ascending = false;
        p.apply_view();
        assert_eq!(p.entries[0].name, "..", ".. stays on top whatever the sort");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Alt+Shift+Enter: every folder's size in the size column, folders in
    /// size order once all are counted, counted again after a reload, and
    /// forgotten in another folder.
    #[test]
    fn every_folder_counted() {
        let dir = std::env::temp_dir().join(format!("duopane-allsizes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (f, n) in [("big/a", 900), ("big/deep/b", 100), ("small/c", 10), ("middle/d", 400)] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), vec![0u8; n]).unwrap();
        }
        fs::write(dir.join("file.txt"), [0u8; 5]).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut p = Pane::new(&dir, false, false, SortKey::Size, false);
        let names = |p: &Pane| p.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let count = |p: &mut Pane| {
            let t = std::time::Instant::now();
            p.count_folders();
            while p.counting_folders() {
                assert!(t.elapsed() < Duration::from_secs(5), "never finished counting");
                std::thread::sleep(Duration::from_millis(2));
                p.count_folders();
            }
        };
        assert_eq!(p.folder_size(&dir.join("big")), (None, false), "nothing counted yet");
        p.count_all_folders();
        assert!(p.counting_all_left().is_some());
        count(&mut p);
        assert_eq!(p.counting_all_left(), None);
        assert_eq!(p.folder_size(&dir.join("big")), (Some(1000), false), "everything inside, however deep");
        assert_eq!(p.folder_size(&dir.join("small")), (Some(10), false));
        assert_eq!(names(&p), ["big", "middle", "small", "file.txt"], "biggest folder first, folders still before files");

        // After a reload (say a copy into it), every folder is counted again.
        fs::write(dir.join("small/e"), vec![0u8; 5000]).unwrap();
        p.reload();
        if p.is_loading() {
            let _ = settle(&mut p);
        }
        count(&mut p);
        assert_eq!(p.folder_size(&dir.join("small")), (Some(5010), false));
        assert_eq!(names(&p)[0], "small", "and sorted again");

        // Esc with nothing being counted does nothing (it's left for clearing the selection).
        assert!(!p.stop_counting());
        // Somewhere else, nothing is counted unless asked.
        p.navigate(&dir.join("big")).unwrap();
        if p.is_loading() {
            let _ = settle(&mut p);
        }
        p.count_folders();
        assert_eq!(p.folder_size(&dir.join("big/deep")), (None, false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_the_count_keeps_what_was_found() {
        let dir = std::env::temp_dir().join(format!("duopane-stopsizes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for i in 0..50 {
            fs::create_dir_all(dir.join(format!("f{i}"))).unwrap();
        }
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        p.count_all_folders();
        assert!(p.stop_counting(), "Esc stops it");
        assert_eq!(p.counting_all_left(), None);
        assert!(!p.counting_folders());
        p.count_folders();
        assert!(!p.counting_folders(), "and it stays stopped");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn selected_folders_count_in_the_footer() {
        let dir = std::env::temp_dir().join(format!("duopane-sizes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("music/old")).unwrap();
        fs::write(dir.join("music/a.flac"), [0u8; 300]).unwrap();
        fs::write(dir.join("music/old/b.flac"), [0u8; 200]).unwrap();
        fs::write(dir.join("notes.txt"), [0u8; 5]).unwrap();
        let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
        p.select_all();
        p.count_folders();
        let t = std::time::Instant::now();
        while p.counting_folders() {
            assert!(t.elapsed() < Duration::from_secs(5), "never finished counting");
            std::thread::sleep(Duration::from_millis(2));
            p.count_folders();
        }
        assert_eq!(p.summary(), (1, 1, 2, 505, false), "the folder's 500 bytes and the file's 5");
        // Read again (as after a copy into it), it's counted afresh.
        fs::write(dir.join("music/c.flac"), [0u8; 100]).unwrap();
        p.reload();
        if p.is_loading() {
            let _ = settle(&mut p);
        }
        assert!(p.summary().4, "counting again");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn browse_into_archive() {
        use crate::fs_ops::{start, JobSpec};
        let dir = std::env::temp_dir().join(format!("duopane-inarc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pics/2024")).unwrap();
        std::fs::write(dir.join("pics/2024/cat.jpg"), b"meow").unwrap();
        let arc = dir.join("pics.zip");
        let mut h = start(JobSpec::Pack { sources: vec![dir.join("pics")], archive: arc.clone(), format: crate::archive::Format::Zip, level: 6, delete_after: false });
        while !h.poll() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
        p.navigate(&arc).unwrap();
        assert!(p.archive.is_some());
        assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["..", "pics"]);
        p.navigate(&arc.join("pics/2024")).unwrap();
        assert_eq!(p.entries[1].name, "cat.jpg");
        assert_eq!(p.entries[1].size, 4);
        assert_eq!(p.real_dir(), dir.canonicalize().unwrap_or(dir.clone()));
        p.go_up().unwrap();
        p.go_up().unwrap();
        assert_eq!(p.path, arc);
        p.go_up().unwrap(); // out of the archive, cursor on it
        assert!(p.archive.is_none());
        assert_eq!(p.cursor_entry().unwrap().name, "pics.zip");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Waits for a background read, returning what `poll_loading` reported.
    fn settle(p: &mut Pane) -> Result<bool, String> {
        let t = std::time::Instant::now();
        loop {
            if let Some(r) = p.poll_loading() {
                return r;
            }
            assert!(t.elapsed() < Duration::from_secs(5), "folder never finished loading");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The scroll helpers behind moving both panes together.
    #[test]
    fn scrolling_follows_the_cursor_and_stays_in_the_list() {
        let dir = std::env::temp_dir().join(format!("duopane-scroll-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..20 {
            fs::write(dir.join(format!("f{i:02}")), b"").unwrap();
        }
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        let row = 10.0;
        p.view_height = 50.0; // five rows show
        assert_eq!(p.max_offset(row), 150.0);
        assert_eq!(p.offset_showing_cursor(row), 0.0, "first row already shows");
        p.move_cursor(7, false);
        assert_eq!(p.offset_showing_cursor(row), 30.0, "just enough for row 7 to show whole");
        p.view_height = 45.0; // four and a half
        assert_eq!(p.offset_showing_cursor(row), 40.0, "whole rows: row 4 at the top");
        p.view_height = 50.0;
        p.scroll_by(30.0, row);
        p.scroll_by(30.0, row);
        assert_eq!(p.scroll_to, Some(60.0), "adds to where it's about to be");
        p.scroll_by(1000.0, row);
        assert_eq!(p.scroll_to, Some(150.0));
        p.scroll_by(-1000.0, row);
        assert_eq!(p.scroll_to, Some(0.0));
        p.scroll_to = Some(23.0);
        p.scroll_rows(2.0, row);
        assert_eq!(p.scroll_to, Some(40.0), "from the nearest row start");
        assert_eq!(p.cursor, 7, "still in view: stays");
        p.scroll_rows(6.0, row);
        assert_eq!((p.scroll_to, p.cursor), (Some(100.0), 10), "carried along at the top");
        p.scroll_rows(-9.0, row);
        assert_eq!((p.scroll_to, p.cursor), (Some(10.0), 5), "and at the bottom");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slow_folders_load_in_the_background() {
        let dir = std::env::temp_dir().join(format!("duopane-bg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/inner")).unwrap();
        fs::write(dir.join("a/x.txt"), b"x").unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        p.load_wait = Duration::ZERO; // every read now finishes in the background

        p.navigate(&dir.join("a")).unwrap();
        assert!(p.is_loading());
        assert_eq!(p.path, dir, "keeps showing the old folder meanwhile");
        p.reload(); // ignored: mustn't cancel the navigation
        p.set_cursor_to_name("x.txt"); // remembered until the folder arrives
        assert_eq!(settle(&mut p), Ok(true));
        assert_eq!(p.path, dir.join("a"));
        assert_eq!(p.cursor_entry().unwrap().name, "x.txt");
        assert_eq!(p.back, vec![dir.clone()]);

        p.go_back().unwrap();
        assert_eq!(settle(&mut p), Ok(true));
        assert_eq!(p.path, dir);
        assert_eq!(p.cursor_entry().unwrap().name, "a", "cursor on the folder we came from");
        assert_eq!(p.forward, vec![dir.join("a")]);

        // The folder being shown disappears: the pane moves to its parent.
        p.navigate(&dir.join("a/inner")).unwrap();
        settle(&mut p).unwrap();
        fs::remove_dir_all(dir.join("a/inner")).unwrap();
        p.reload();
        assert_eq!(settle(&mut p), Ok(true));
        assert_eq!(p.path, dir.join("a"));

        assert!(p.navigate(&dir.join("missing")).is_ok());
        assert!(settle(&mut p).is_err());
        assert_eq!(p.path, dir.join("a"), "a failed read leaves the pane where it was");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Flat view: every file below, named by its path from here; links to
    /// folders aren't followed; hidden ones come with Ctrl+H; again goes back.
    #[test]
    fn flat_view() {
        let dir = std::env::temp_dir().join(format!("duopane-flat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("music/old")).unwrap();
        fs::create_dir_all(dir.join(".cache")).unwrap();
        fs::create_dir_all(dir.join("empty")).unwrap();
        fs::write(dir.join("top.txt"), b"1").unwrap();
        fs::write(dir.join("music/a.flac"), b"22").unwrap();
        fs::write(dir.join("music/old/b.flac"), b"333").unwrap();
        fs::write(dir.join(".cache/junk"), b"").unwrap();
        #[cfg(unix)]
        {
            // A link back up would loop forever if it were followed.
            std::os::unix::fs::symlink(&dir, dir.join("music/loop")).unwrap();
            std::os::unix::fs::symlink(dir.join("top.txt"), dir.join("music/top-link")).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        let mut p = Pane::new(&dir, false, false, SortKey::Name, true);
        let wait = |p: &mut Pane| {
            let t = Instant::now();
            while p.is_loading() {
                p.poll_loading();
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let names = |p: &Pane| p.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        p.toggle_flat().unwrap();
        wait(&mut p);
        assert!(p.results.as_ref().is_some_and(|r| r.flat && !r.cut));
        let mut want = vec!["music/a.flac", "music/old/b.flac", "top.txt"];
        if cfg!(unix) {
            want.insert(2, "music/top-link");
        }
        assert_eq!(names(&p), want, "files only, by their path from here");
        assert_eq!(p.entries.iter().find(|e| e.name == "music/old/b.flac").unwrap().size, 3);

        // Sorting works across folders, and a new file shows after a reload.
        p.set_sort(SortKey::Size);
        assert_eq!(p.entries.last().unwrap().name, "music/old/b.flac", "biggest last");
        fs::write(dir.join("music/new.flac"), b"4444").unwrap();
        p.reload();
        wait(&mut p);
        assert!(names(&p).contains(&"music/new.flac".to_string()));

        // Hidden folders are looked inside once they're shown.
        p.set_show_hidden(true);
        wait(&mut p);
        assert!(names(&p).contains(&".cache/junk".to_string()));

        // Again: back to the folder itself.
        p.toggle_flat().unwrap();
        wait(&mut p);
        assert!(p.results.is_none());
        assert_eq!(p.path, dir);
        assert!(names(&p).contains(&"music".to_string()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flat_walk_stops_when_asked() {
        let dir = std::env::temp_dir().join(format!("duopane-flat-stop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a"), b"").unwrap();
        let stop = AtomicBool::new(true);
        assert_eq!(walk_flat(&dir, true, &stop), (vec![], false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_results_as_a_folder() {
        let dir = std::env::temp_dir().join(format!("duopane-results-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a")).unwrap();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("a/x.txt"), b"1").unwrap();
        fs::write(dir.join("b/x.txt"), b"22").unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut p = Pane::new(&dir, false, true, SortKey::Name, true);
        let set = ResultSet { query: "x".into(), root: dir.clone(), paths: vec![dir.join("a/x.txt"), dir.join("b/x.txt"), dir.join("gone.txt")], flat: false, cut: false };
        p.show_results(set).unwrap();
        assert!(p.results.is_some());
        let names: Vec<&str> = p.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "a/x.txt", "b/x.txt"], "same names kept apart; vanished files left out");
        assert_eq!(p.entries[0].path, dir, "\"..\" leads back to the searched folder");
        assert_eq!(p.entries[2].size, 2);
        p.select_all();
        assert_eq!(p.targets(), vec![dir.join("a/x.txt"), dir.join("b/x.txt")]);
        assert_eq!(p.watch_disk(), None);

        // After a file operation, results are re-checked.
        fs::remove_file(dir.join("a/x.txt")).unwrap();
        p.reload();
        assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["..", "b/x.txt"]);

        p.go_up().unwrap();
        assert!(p.results.is_none());
        assert_eq!(p.path, dir);
        assert_eq!(p.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["..", "a", "b"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(10), "10 B");
        assert_eq!(human_size(1536), "1.5 KB");
    }
}
