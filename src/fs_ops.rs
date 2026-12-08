//! Copy, move and delete, run on a background thread so the window stays responsive.

use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

/// What to do when something already exists where a file is going.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConflictPolicy {
    /// Ask each time (the conflict dialog).
    Ask,
    Overwrite,
    Skip,
    /// Overwrite when the existing file is older than the new one, otherwise skip.
    OverwriteOlder,
    /// Overwrite when the existing file is smaller than the new one, otherwise skip.
    OverwriteSmaller,
    /// Overwrite when the existing file is larger than the new one, otherwise skip.
    OverwriteLarger,
    /// Give the new file a free name ("report copy.pdf").
    RenameNew,
    /// Give the existing file a free name, then put the new one in its place.
    RenameExisting,
}

/// One side of a conflict: the file that's there, or the one about to replace it.
#[derive(Clone, Debug)]
pub struct FileInfo {
    /// Where it is, as shown to the user ("/a/b.txt", or "x.zip › docs/b.txt").
    pub shown: String,
    /// The real file on disk, when there is one (not for files inside archives).
    pub real: Option<PathBuf>,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
    pub is_dir: bool,
}

impl FileInfo {
    /// Describes a file or folder on disk (links not followed).
    pub fn of(path: &Path) -> FileInfo {
        let m = fs::symlink_metadata(path).ok();
        FileInfo {
            shown: path.display().to_string(),
            real: Some(path.to_path_buf()),
            size: m.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
            modified: m.as_ref().and_then(|m| m.modified().ok()),
            is_dir: m.as_ref().is_some_and(|m| m.is_dir()),
        }
    }
}

/// The answer to one conflict question.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Overwrite,
    Skip,
    /// Put the new file here instead.
    RenameTo(PathBuf),
    /// Use this rule for this and every later conflict in the job.
    All(ConflictPolicy),
    /// Stop the whole job.
    Cancel,
}

/// A job waiting for the user: `new` would replace `existing`. Answer through [`Conflict::answer`].
pub struct Conflict {
    pub new: FileInfo,
    pub existing: FileInfo,
    /// Where the new file was going (the existing file's path).
    pub target: PathBuf,
    reply: mpsc::Sender<Reply>,
}

impl Conflict {
    pub fn answer(&self, r: Reply) {
        let _ = self.reply.send(r);
    }

    /// A question not tied to a running job, and where its answer arrives.
    #[cfg(test)]
    pub fn for_test(new: FileInfo, existing: FileInfo, target: PathBuf) -> (Conflict, mpsc::Receiver<Reply>) {
        let (reply, rx) = mpsc::channel();
        (Conflict { new, existing, target, reply }, rx)
    }
}

/// Something a job did that Ctrl+Z can take back. Only what went where nothing
/// was is noted: a file that replaced another can't bring the old one back.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Moved (or renamed) from the first path to the second.
    Moved(PathBuf, PathBuf),
    /// Made here. For a file, its size and time just after, so undo can tell
    /// whether it has been changed since.
    Made(PathBuf, Option<Stamp>),
    /// Moved to the trash from here.
    Trashed(PathBuf),
    /// A link taken away (by undo): where it was, and what it pointed to.
    Unlinked(PathBuf, PathBuf),
}

/// A file's size and modification time.
pub type Stamp = (u64, Option<std::time::SystemTime>);

/// The size and time of a file (None for folders, links and what isn't there).
pub fn stamp(p: &Path) -> Option<Stamp> {
    let m = fs::symlink_metadata(p).ok()?;
    m.is_file().then(|| (m.len(), m.modified().ok()))
}

/// The outermost of `path` and its parents that doesn't exist yet: what making
/// `path` (with any folders on the way) adds. `path` itself when it all exists.
pub fn first_missing(path: &Path) -> PathBuf {
    let mut top = path.to_path_buf();
    let mut cur = path.parent();
    while let Some(c) = cur {
        if c.as_os_str().is_empty() || c.symlink_metadata().is_ok() {
            break;
        }
        top = c.to_path_buf();
        cur = c.parent();
    }
    top
}

/// Renames, but never over something already at `to`.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
        let (a, b) = (c(from)?, c(to)?);
        // SAFETY: both are valid NUL-terminated paths that outlive the call.
        let r = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // Drives that can't promise it (some network and FUSE ones) get the check below.
        if !matches!(e.raw_os_error(), Some(libc::EINVAL) | Some(libc::ENOSYS) | Some(libc::EOPNOTSUPP)) {
            return Err(e);
        }
    }
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    fs::rename(from, to)
}

#[derive(Clone, Debug)]
pub enum JobSpec {
    /// Copy (or move, when `mv`) each `(source, destination)` pair.
    Transfer { mv: bool, items: Vec<(PathBuf, PathBuf)>, policy: ConflictPolicy },
    Delete { paths: Vec<PathBuf>, permanent: bool },
    /// Pack `sources` into one archive; optionally delete the originals afterwards.
    Pack { sources: Vec<PathBuf>, archive: PathBuf, format: crate::archive::Format, level: u32, delete_after: bool },
    /// Unpack archives into `dest` (into a folder named after each archive when `into_folder`).
    Unpack { archives: Vec<PathBuf>, dest: PathBuf, into_folder: bool, policy: ConflictPolicy },
    /// Copy entries out of an archive being browsed (paths inside the archive).
    Extract { archive: PathBuf, items: Vec<String>, base: String, dest: PathBuf, policy: ConflictPolicy },
}

impl JobSpec {
    /// What the job works through, in order: the list behind the progress note.
    pub fn items(&self) -> Vec<PathBuf> {
        match self {
            JobSpec::Transfer { items, .. } => items.iter().map(|(s, _)| s.clone()).collect(),
            JobSpec::Delete { paths, .. } => paths.clone(),
            JobSpec::Pack { sources, .. } => sources.clone(),
            JobSpec::Unpack { archives, .. } => archives.clone(),
            JobSpec::Extract { items, .. } => items.iter().map(PathBuf::from).collect(),
        }
    }

    /// What the job is doing ("Copying 3 items"), or once `done`, what it did ("Copied 3 items").
    pub fn label(&self, done: bool) -> String {
        let key = |going: &'static str, gone: &'static str| if done { gone } else { going };
        match self {
            JobSpec::Transfer { mv, items, .. } => {
                let k = if *mv { key("job-moving", "job-moved") } else { key("job-copying", "job-copied") };
                tr!(k, count = items.len())
            }
            JobSpec::Delete { paths, permanent } => {
                let k = if *permanent { key("job-deleting", "job-deleted") } else { key("job-trashing", "job-trashed") };
                tr!(k, count = paths.len())
            }
            JobSpec::Pack { sources, archive, .. } => tr!(
                key("job-packing", "job-packed"),
                count = sources.len(),
                archive = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ),
            JobSpec::Extract { items, .. } => tr!(key("job-extracting", "job-extracted"), count = items.len()),
            JobSpec::Unpack { archives, .. } => tr!(key("job-unpacking", "job-unpacked"), count = archives.len()),
        }
    }
}

enum JobMsg {
    Progress { done: u64, total: u64, current: String },
    Done { errors: Vec<String>, cancelled: bool, copied: Vec<PathBuf>, steps: Vec<Step> },
    Conflict(Conflict),
}

pub struct JobHandle {
    rx: mpsc::Receiver<JobMsg>,
    pub cancel: Arc<AtomicBool>,
    pub label: String,
    /// What it says once it's done ("Copied 3 items").
    pub done_label: String,
    /// Whether `done` and `total` count bytes (rather than items).
    pub in_bytes: bool,
    pub done: u64,
    pub total: u64,
    pub current: String,
    /// Set once the job has ended: (errors, cancelled)
    pub finished: Option<(Vec<String>, bool)>,
    /// Set while the job waits for an answer about a file that already exists.
    pub conflict: Option<Conflict>,
    /// What a move or delete job takes away from where it was (so the stack can
    /// let go of it).
    pub moved: Vec<PathBuf>,
    /// What the job works through, in order (see `left`).
    pub items: Vec<PathBuf>,
    /// A copy job's sources, and the ones copied whole (nothing skipped or failed).
    pub sources: Vec<PathBuf>,
    pub copied: Vec<PathBuf>,
    /// What can be undone, once the job has ended.
    pub steps: Vec<Step>,
    /// This job is part of an undo or redo: its steps go to that entry
    /// (see `undo.rs`) instead of becoming a new thing to undo.
    pub undoing: Option<u64>,
}

impl JobHandle {
    /// The items not done yet: the one being worked on (the file in progress is
    /// it or inside it), then the rest. All of them until the first report.
    pub fn left(&self) -> &[PathBuf] {
        let now = Path::new(&self.current);
        let at = self.items.iter().position(|i| !self.current.is_empty() && now.starts_with(i)).unwrap_or(0);
        &self.items[at..]
    }

    /// Reads new progress messages. Returns true once the job has finished.
    pub fn poll(&mut self) -> bool {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                JobMsg::Progress { done, total, current } => {
                    self.done = done;
                    self.total = total;
                    self.current = current;
                }
                JobMsg::Done { errors, cancelled, copied, steps } => {
                    self.finished = Some((errors, cancelled));
                    self.copied = copied;
                    self.steps = steps;
                }
                JobMsg::Conflict(c) => self.conflict = Some(c),
            }
        }
        self.finished.is_some()
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

pub fn start(spec: JobSpec) -> JobHandle {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let (label, done_label) = (spec.label(false), spec.label(true));
    let in_bytes = !matches!(spec, JobSpec::Delete { .. });
    let moved = match &spec {
        JobSpec::Transfer { mv: true, items, .. } => items.iter().map(|(s, _)| s.clone()).collect(),
        JobSpec::Delete { paths, .. } => paths.clone(),
        _ => Vec::new(),
    };
    let sources = match &spec {
        JobSpec::Transfer { mv: false, items, .. } => items.iter().map(|(s, _)| s.clone()).collect(),
        _ => Vec::new(),
    };
    let items = spec.items();
    let c = cancel.clone();
    thread::spawn(move || run(spec, tx, c));
    JobHandle {
        rx,
        cancel,
        label,
        done_label,
        in_bytes,
        done: 0,
        total: 0,
        current: String::new(),
        finished: None,
        conflict: None,
        moved,
        items,
        sources,
        copied: Vec::new(),
        steps: Vec::new(),
        undoing: None,
    }
}

pub(crate) struct Ctx {
    tx: mpsc::Sender<JobMsg>,
    cancel: Arc<AtomicBool>,
    pub(crate) done: u64,
    pub(crate) total: u64,
    errors: Vec<String>,
    last_report: Instant,
    /// How conflicts are settled; changes when the user picks an "All" answer.
    pub(crate) policy: ConflictPolicy,
    /// Moving across drives: delete each original once it has been copied.
    moving: bool,
    /// Files left alone because of a conflict (Skip, or "overwrite older" saying no).
    skipped: usize,
    /// Copies that went all the way: nothing skipped, no errors.
    whole: Vec<PathBuf>,
    /// What can be undone.
    steps: Vec<Step>,
    /// Inside a folder that's new: noted as a whole, not item by item.
    in_new: bool,
}

impl Ctx {
    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub(crate) fn report(&mut self, current: &Path, force: bool) {
        if force || self.last_report.elapsed() > Duration::from_millis(60) {
            self.last_report = Instant::now();
            let _ = self.tx.send(JobMsg::Progress {
                done: self.done,
                total: self.total,
                current: current.display().to_string(),
            });
        }
    }

    pub(crate) fn error(&mut self, path: &Path, e: impl std::fmt::Display) {
        self.errors.push(format!("{}: {}", path.display(), e));
    }

    /// Notes `src` gone to `dst`, where nothing was (`new`), for undo.
    fn note(&mut self, src: &Path, dst: &Path, new: bool) {
        if new {
            self.steps.push(if self.moving { Step::Moved(src.to_path_buf(), dst.to_path_buf()) } else { Step::Made(dst.to_path_buf(), stamp(dst)) });
        }
    }

    /// Where `new` should be written, given that it's going to `dst`. Returns `dst`
    /// when nothing is there (or two folders meet: they're merged), another path when
    /// renamed, and `None` to skip it. Settles conflicts by the job's policy, asking
    /// the user when that's [`ConflictPolicy::Ask`].
    pub(crate) fn place(&mut self, new: &FileInfo, dst: &Path) -> Option<PathBuf> {
        let Ok(m) = dst.symlink_metadata() else { return Some(dst.to_path_buf()) };
        if new.is_dir && m.is_dir() {
            return Some(dst.to_path_buf());
        }
        if self.policy == ConflictPolicy::RenameExisting {
            return self.rename_existing(dst);
        }
        let existing = FileInfo::of(dst);
        let reply = match decide(self.policy, new, &existing, dst) {
            Some(r) => r,
            None => self.ask(new, existing, dst),
        };
        match reply {
            Reply::Overwrite => Some(dst.to_path_buf()),
            Reply::Skip => {
                self.skipped += 1;
                None
            }
            Reply::RenameTo(p) => self.place(new, &p),
            Reply::All(ConflictPolicy::Ask) | Reply::Cancel => {
                self.cancel.store(true, Ordering::Relaxed);
                None
            }
            Reply::All(policy) => {
                self.policy = policy;
                self.place(new, dst)
            }
        }
    }

    /// Moves the existing file aside to a free name, freeing `dst` for the new one.
    fn rename_existing(&mut self, dst: &Path) -> Option<PathBuf> {
        match fs::rename(dst, unique_copy_name(dst)) {
            Ok(()) => Some(dst.to_path_buf()),
            Err(e) => {
                self.error(dst, tr!("job-err-rename-existing", error = e.to_string()));
                None
            }
        }
    }

    /// Sends the question to the window and waits for the answer (or for Cancel).
    fn ask(&mut self, new: &FileInfo, existing: FileInfo, dst: &Path) -> Reply {
        let (reply, answers) = mpsc::channel();
        let q = Conflict { new: new.clone(), existing, target: dst.to_path_buf(), reply };
        if self.tx.send(JobMsg::Conflict(q)).is_err() {
            return Reply::Cancel;
        }
        loop {
            match answers.recv_timeout(Duration::from_millis(100)) {
                Ok(r) => return r,
                Err(mpsc::RecvTimeoutError::Timeout) if !self.cancelled() => {}
                Err(_) => return Reply::Cancel,
            }
        }
    }
}

/// The answer a policy gives without asking, or `None` when the user must be asked.
fn decide(policy: ConflictPolicy, new: &FileInfo, existing: &FileInfo, dst: &Path) -> Option<Reply> {
    let overwrite_if = |yes: bool| if yes { Reply::Overwrite } else { Reply::Skip };
    Some(match policy {
        ConflictPolicy::Ask | ConflictPolicy::RenameExisting => return None,
        ConflictPolicy::Overwrite => Reply::Overwrite,
        ConflictPolicy::Skip => Reply::Skip,
        ConflictPolicy::OverwriteOlder => {
            overwrite_if(matches!((existing.modified, new.modified), (Some(a), Some(b)) if a < b))
        }
        ConflictPolicy::OverwriteSmaller => overwrite_if(existing.size < new.size),
        ConflictPolicy::OverwriteLarger => overwrite_if(existing.size > new.size),
        ConflictPolicy::RenameNew => Reply::RenameTo(unique_copy_name(dst)),
    })
}

fn run(spec: JobSpec, tx: mpsc::Sender<JobMsg>, cancel: Arc<AtomicBool>) {
    let policy = match &spec {
        JobSpec::Transfer { policy, .. } | JobSpec::Unpack { policy, .. } | JobSpec::Extract { policy, .. } => *policy,
        _ => ConflictPolicy::Ask,
    };
    let mut ctx = Ctx { tx, cancel, done: 0, total: 0, errors: Vec::new(), last_report: Instant::now(), policy, moving: false, skipped: 0, whole: Vec::new(), steps: Vec::new(), in_new: false };
    match spec {
        JobSpec::Transfer { mv, items, .. } => {
            let sizes: Vec<u64> = items.iter().map(|(s, _)| tree_size(s)).collect();
            ctx.total = sizes.iter().sum();
            for ((src, dst), size) in items.iter().zip(sizes) {
                if ctx.cancelled() {
                    break;
                }
                ctx.report(src, true);
                if src == dst {
                    ctx.done += size;
                    continue;
                }
                // The same file under another name (a hard link, a bind mount, a symlink
                // to it): copying would empty it, moving would delete it.
                if same_file(src, dst) {
                    ctx.error(src, tr!("job-err-same-file"));
                    ctx.done += size;
                    continue;
                }
                if inside(dst, src) {
                    ctx.error(src, tr!("job-err-into-itself"));
                    continue;
                }
                if !mv {
                    let before = (ctx.errors.len(), ctx.skipped);
                    copy_tree(src, dst, &mut ctx, false);
                    if (ctx.errors.len(), ctx.skipped) == before && !ctx.cancelled() {
                        ctx.whole.push(src.clone());
                    }
                    continue;
                }
                let Some(dst) = ctx.place(&FileInfo::of(src), dst) else {
                    ctx.done += size;
                    continue;
                };
                if !(is_real_dir(src) && is_real_dir(&dst)) {
                    let new = dst.symlink_metadata().is_err();
                    // Same drive: a rename does it at once (and replaces a file atomically).
                    if !clear_way(src, &dst, &mut ctx) {
                        continue;
                    }
                    if fs::rename(src, &dst).is_ok() {
                        if new {
                            ctx.steps.push(Step::Moved(src.clone(), dst.clone()));
                        }
                        ctx.done += size;
                        continue;
                    }
                }
                // Another drive, or merging into a folder that's there: copy, deleting
                // each original once it's copied (so anything skipped stays put).
                ctx.moving = true;
                copy_tree(src, &dst, &mut ctx, true);
                ctx.moving = false;
            }
        }
        JobSpec::Delete { paths, permanent } => {
            ctx.total = paths.len() as u64;
            for p in &paths {
                if ctx.cancelled() {
                    break;
                }
                ctx.report(p, true);
                let res = if permanent {
                    remove_path(p).map_err(|e| e.to_string())
                } else {
                    trash::delete(p).map_err(|e| e.to_string())
                };
                match res {
                    Ok(()) if !permanent => ctx.steps.push(Step::Trashed(p.clone())),
                    Ok(()) => {}
                    Err(e) => ctx.error(p, e),
                }
                ctx.done += 1;
            }
        }
        JobSpec::Pack { sources, archive, format, level, delete_after } => {
            let new = archive.symlink_metadata().is_err();
            let finished = crate::archive::pack(&sources, &archive, format, level, &mut ctx);
            // Packing that deleted the originals can't be taken back.
            if finished && new && !delete_after {
                ctx.steps.push(Step::Made(archive.clone(), stamp(&archive)));
            }
            if !finished {
                let _ = fs::remove_file(&archive); // cancelled: don't leave half an archive
            } else if delete_after && ctx.errors.is_empty() {
                for s in &sources {
                    if let Err(e) = remove_path(s) {
                        ctx.error(s, e);
                    }
                }
            }
        }
        JobSpec::Extract { archive, items, base, dest, .. } => {
            crate::archive::extract(&archive, &items, &base, &dest, &mut ctx);
        }
        JobSpec::Unpack { archives, dest, into_folder, .. } => {
            ctx.total = archives.iter().map(|a| crate::archive::unpack_size(a)).sum();
            for a in &archives {
                if ctx.cancelled() {
                    break;
                }
                let target = crate::archive::unpack_target(a, &dest, into_folder);
                let (fresh, new) = (target.symlink_metadata().is_err(), first_missing(&target));
                if let Err(e) = fs::create_dir_all(&target) {
                    ctx.error(&target, e);
                    continue;
                }
                // Unpacked into a new folder of its own: undo takes the folder.
                if fresh {
                    ctx.steps.push(Step::Made(new, None));
                }
                crate::archive::unpack(a, &target, &mut ctx);
            }
        }
    }
    let cancelled = ctx.cancelled();
    let _ = ctx.tx.send(JobMsg::Done { errors: ctx.errors, cancelled, copied: ctx.whole, steps: ctx.steps });
}

/// Makes a symbolic link at `link` pointing to `target`. Never replaces
/// anything already at `link`, not even a broken link.
pub fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return if target.is_dir() { std::os::windows::fs::symlink_dir(target, link) } else { std::os::windows::fs::symlink_file(target, link) };
    #[cfg(not(any(unix, windows)))]
    return Err(io::Error::from(io::ErrorKind::Unsupported));
}

/// True when `a` and `b` name the same directory entry (same device and inode,
/// links not followed), e.g. "Readme" and "README" on a drive that ignores case.
pub fn same_entry(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |p: &Path| fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino()));
        id(a).is_some() && id(a) == id(b)
    }
    #[cfg(not(unix))]
    {
        matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
    }
}

/// True when `a` and `b` are the same file on disk, though their paths may differ:
/// the same entry, or both resolving to the same file through links.
pub fn same_file(a: &Path, b: &Path) -> bool {
    same_entry(a, b) || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// True when `dst` lies inside the folder `src` (following links in either path).
fn inside(dst: &Path, src: &Path) -> bool {
    if dst.starts_with(src) {
        return true;
    }
    let Ok(src) = fs::canonicalize(src) else { return false };
    // `dst` itself usually doesn't exist yet: resolve its nearest existing ancestor.
    let mut cur = Some(dst);
    while let Some(c) = cur {
        if let Ok(real) = fs::canonicalize(c) {
            return real.starts_with(&src);
        }
        cur = c.parent();
    }
    false
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// Total size in bytes of a file or folder (symlinks are not followed).
pub fn tree_size(p: &Path) -> u64 {
    tree_size_until(p, &AtomicBool::new(false))
}

/// Like [`tree_size`], but gives up (with what it has) once `stop` is set.
///
/// Like `du`, every file has to be asked its size. Done one at a time that's
/// slow on a big tree, so several threads take folders from a shared list,
/// and each file is asked through its open folder (`DirEntry::metadata`)
/// rather than by its whole path.
pub fn tree_size_until(p: &Path, stop: &AtomicBool) -> u64 {
    use std::sync::{Condvar, Mutex};
    let home = match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => device(&m),
        Ok(m) if m.file_type().is_symlink() => return 0,
        Ok(m) => return m.len(),
        Err(_) => return 0,
    };
    let total = AtomicU64::new(0);
    // Folders waiting to be read, and how many are not finished yet.
    let work = Mutex::new((vec![p.to_path_buf()], 1usize));
    let wake = Condvar::new();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let dir = {
                    let Ok(mut w) = work.lock() else { return };
                    loop {
                        if stop.load(Ordering::Relaxed) || w.1 == 0 {
                            wake.notify_all();
                            return;
                        }
                        if let Some(d) = w.0.pop() {
                            break d;
                        }
                        w = match wake.wait(w) {
                            Ok(w) => w,
                            Err(_) => return,
                        };
                    }
                };
                let (mut sub, mut bytes) = (Vec::new(), 0);
                for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
                    match e.file_type() {
                        // Not into other drives mounted below (a network share,
                        // /proc): what's on this one is what the folder holds here.
                        Ok(t) if t.is_dir() => {
                            if e.path().symlink_metadata().is_ok_and(|m| device(&m) == home) {
                                sub.push(e.path());
                            }
                        }
                        Ok(t) if t.is_symlink() => {}
                        _ => bytes += e.metadata().map_or(0, |m| m.len()),
                    }
                }
                total.fetch_add(bytes, Ordering::Relaxed);
                let Ok(mut w) = work.lock() else { return };
                w.1 = w.1 + sub.len() - 1;
                w.0.extend(sub);
                wake.notify_all();
            });
        }
    });
    total.into_inner()
}

/// Which drive a file is on (always the same where that can't be told).
fn device(m: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::dev(m);
    #[cfg(not(unix))]
    {
        let _ = m;
        0
    }
}

pub fn remove_path(p: &Path) -> std::io::Result<()> {
    if is_real_dir(p) {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// Before writing `src` to `dst`: if something of another kind is there (a file
/// where a folder goes, or the other way round) it's removed; the user has already
/// agreed to replace it. Two files are left alone: the copy replaces the old one
/// atomically. Returns false (with an error noted) if the way couldn't be cleared.
fn clear_way(src: &Path, dst: &Path, ctx: &mut Ctx) -> bool {
    let Ok(old) = dst.symlink_metadata() else { return true };
    let Ok(new) = src.symlink_metadata() else { return true };
    if (old.is_dir() && new.is_dir()) || (old.is_file() && new.is_file()) {
        return true;
    }
    match remove_path(dst) {
        Ok(()) => true,
        Err(e) => {
            ctx.error(dst, e);
            false
        }
    }
}

/// Copies a file, link or folder. Unless `placed` (the conflict was already
/// settled), something already at `dst` is handled by [`Ctx::place`]. While
/// `ctx.moving`, each original is deleted once copied.
fn copy_tree(src: &Path, dst: &Path, ctx: &mut Ctx, placed: bool) {
    if ctx.cancelled() {
        return;
    }
    let meta = match fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => return ctx.error(src, e),
    };
    let dst = if placed {
        dst.to_path_buf()
    } else {
        match ctx.place(&FileInfo::of(src), dst) {
            Some(d) => d,
            None => {
                ctx.done += tree_size(src);
                return;
            }
        }
    };
    // Nothing there yet: undo can take it back (a folder as a whole).
    let new = !ctx.in_new && dst.symlink_metadata().is_err();
    if !clear_way(src, &dst, ctx) {
        return;
    }
    let ft = meta.file_type();
    // Moving on one drive: a rename does it at once, a whole folder included.
    // Only a folder going into one that's already there has its contents merged
    // one by one (each settled by `place` above). Across drives the rename
    // fails and the copy below runs.
    if ctx.moving && !(ft.is_dir() && is_real_dir(&dst)) && fs::rename(src, &dst).is_ok() {
        ctx.done += if ft.is_dir() { tree_size(&dst) } else { meta.len() };
        ctx.note(src, &dst, new);
        return;
    }
    if ft.is_symlink() {
        let target = match fs::read_link(src) {
            Ok(t) => t,
            Err(e) => return ctx.error(src, e),
        };
        if dst.symlink_metadata().is_ok() {
            if let Err(e) = remove_path(&dst) {
                return ctx.error(&dst, e);
            }
        }
        #[cfg(unix)]
        let res = std::os::unix::fs::symlink(&target, &dst);
        #[cfg(not(unix))]
        let res = fs::copy(src, &dst).map(|_| ());
        let _ = target;
        match res {
            Ok(()) => {
                forget_original(src, ctx);
                ctx.note(src, &dst, new);
            }
            Err(e) => ctx.error(&dst, e),
        }
    } else if ft.is_dir() {
        if !dst.exists() {
            // Private while it fills up; its own permissions come at the end.
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut b = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            if let Err(e) = b.create(&dst) {
                return ctx.error(&dst, e);
            }
        }
        let children = match fs::read_dir(src) {
            Ok(rd) => rd,
            Err(e) => {
                ctx.note(src, &dst, new);
                return ctx.error(src, e);
            }
        };
        let outer = ctx.in_new;
        ctx.in_new = outer || new;
        for child in children.flatten() {
            copy_tree(&child.path(), &dst.join(child.file_name()), ctx, false);
            if ctx.cancelled() {
                break;
            }
        }
        ctx.in_new = outer;
        let _ = fs::set_permissions(&dst, plain_permissions(&meta));
        ctx.note(src, &dst, new);
        if ctx.moving && !ctx.cancelled() {
            // Only goes if everything in it was moved; skipped or failed files keep it.
            let _ = fs::remove_dir(src);
        }
    } else if copy_file(src, &dst, &meta, ctx) {
        forget_original(src, ctx);
        ctx.note(src, &dst, new);
    }
}

/// The permissions a copy gets: the original's, without setuid and setgid (as `cp`
/// does). Run as root, copying someone's program could otherwise make it setuid root.
/// Folders keep the sticky bit.
pub fn plain_permissions(meta: &fs::Metadata) -> fs::Permissions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::Permissions::from_mode(plain_mode(meta.permissions().mode(), meta.is_dir()))
    }
    #[cfg(not(unix))]
    meta.permissions()
}

/// Permission bits without setuid and setgid; folders keep the sticky bit.
pub fn plain_mode(mode: u32, is_dir: bool) -> u32 {
    mode & if is_dir { 0o1777 } else { 0o777 }
}

/// While moving: deletes the original of something that has just been copied.
fn forget_original(src: &Path, ctx: &mut Ctx) {
    if ctx.moving {
        if let Err(e) = fs::remove_file(src) {
            ctx.error(src, tr!("job-err-original-stays", error = e.to_string()));
        }
    }
}

/// Copies into a temporary file next to `dst`, then renames it over `dst`, so an
/// existing file is only replaced once the copy is complete: a failed or cancelled
/// copy leaves it untouched.
fn copy_file(src: &Path, dst: &Path, meta: &fs::Metadata, ctx: &mut Ctx) -> bool {
    let tmp = part_name(dst);
    note_part(&tmp);
    let result = (|| -> std::io::Result<bool> {
        let mut input = File::open(src)?;
        // Only we can read it until it's complete; then it gets the original's permissions.
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut output = opts.open(&tmp)?;
        let mut buf = Vec::new();
        // The kernel's own copy first: no trip through Duopane, and on btrfs or
        // XFS a "reflink" that's instant and shares the space until changed.
        let mut fast = cfg!(target_os = "linux");
        let mut copied = 0u64;
        loop {
            if ctx.cancelled() {
                return Ok(false);
            }
            let n = if fast {
                match kernel_copy(&input, &output) {
                    // 0 can also mean "can't" (files in /proc and /sys claim to
                    // be empty): read it the ordinary way to be sure.
                    Ok(0) if copied == 0 || copied < meta.len() => {
                        fast = false;
                        continue;
                    }
                    Ok(n) => n,
                    Err(_) if copied == 0 => {
                        fast = false; // not on this drive (or between these two)
                        continue;
                    }
                    Err(e) => return Err(e),
                }
            } else {
                if buf.is_empty() {
                    buf = vec![0u8; 1 << 20];
                }
                let n = input.read(&mut buf)?;
                output.write_all(&buf[..n])?;
                n
            };
            if n == 0 {
                break;
            }
            copied += n as u64;
            ctx.done += n as u64;
            ctx.report(src, false);
        }
        output.set_permissions(plain_permissions(meta))?;
        if let Ok(t) = meta.modified() {
            let _ = output.set_modified(t);
        }
        drop(output);
        fs::rename(&tmp, dst)?;
        Ok(true)
    })();
    match result {
        Ok(true) => true,
        Ok(false) => {
            let _ = fs::remove_file(&tmp); // cancelled: don't leave half a file behind
            false
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            ctx.error(src, e);
            false
        }
    }
}

/// Copies the next chunk from `input` to `output` inside the kernel
/// (`copy_file_range`), moving both files' positions on. 0 at the end.
#[cfg(target_os = "linux")]
fn kernel_copy(input: &File, output: &File) -> std::io::Result<usize> {
    use std::os::fd::AsRawFd;
    // Small enough to report progress and notice cancelling often.
    const CHUNK: usize = 16 << 20;
    let n = unsafe { libc::copy_file_range(input.as_raw_fd(), std::ptr::null_mut(), output.as_raw_fd(), std::ptr::null_mut(), CHUNK, 0) };
    if n < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

#[cfg(not(target_os = "linux"))]
fn kernel_copy(_: &File, _: &File) -> std::io::Result<usize> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// "dir/report.pdf" -> "dir/.report.pdf.duopane-part" (unused name, same folder so
/// the final rename stays on one drive).
fn part_name(dst: &Path) -> PathBuf {
    let parent = dst.parent().unwrap_or(Path::new("/"));
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let base = format!(".{name}.duopane-part");
    let mut candidate = parent.join(&base);
    let mut i = 1;
    while candidate.symlink_metadata().is_ok() {
        i += 1;
        candidate = parent.join(format!("{base}{i}"));
    }
    candidate
}

/// The journal of part files this Duopane has started, one file per process in
/// `dir`, so that the ones left by a crash (or a power cut) can be removed at the
/// next start. Not set in tests.
static JOURNAL: std::sync::Mutex<Option<File>> = std::sync::Mutex::new(None);

/// Removes part files left by Duopanes that are no longer running, then starts
/// this one's journal.
pub fn start_journal(dir: &Path) {
    clean_leftover_parts(dir, process_running);
    let _ = fs::create_dir_all(dir);
    let file = fs::OpenOptions::new().create(true).write(true).truncate(true).open(dir.join(std::process::id().to_string()));
    *JOURNAL.lock().unwrap_or_else(|e| e.into_inner()) = file.ok();
}

/// No job is running: everything noted so far is finished or cleaned up.
pub fn clear_journal() {
    if let Some(f) = JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = f.set_len(0);
        let _ = f.rewind();
    }
}

/// Noted before the file is made, so there's never one the journal doesn't know.
fn note_part(path: &Path) {
    if let Some(f) = JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let mut line = path.as_os_str().as_encoded_bytes().to_vec();
        line.push(0); // names can hold newlines, never NUL
        let _ = f.write_all(&line);
    }
}

fn clean_leftover_parts(dir: &Path, running: impl Fn(u32) -> bool) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if pid == std::process::id() || running(pid) {
            continue;
        }
        let Ok(bytes) = fs::read(e.path()) else { continue };
        for p in bytes.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            // SAFETY: written by `note_part` from an OsStr on this same system.
            let p = PathBuf::from(unsafe { std::ffi::OsStr::from_encoded_bytes_unchecked(p) });
            // Only ever a part file, and only a plain file (not a link to elsewhere).
            let is_part = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.') && n.contains(".duopane-part"));
            if is_part && p.symlink_metadata().is_ok_and(|m| m.file_type().is_file()) {
                let _ = fs::remove_file(&p);
            }
        }
        let _ = fs::remove_file(e.path());
    }
}

#[cfg(unix)]
fn process_running(pid: u32) -> bool {
    // Signal 0 only asks whether the process is there.
    let Ok(pid) = i32::try_from(pid) else { return true };
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

#[cfg(not(unix))]
fn process_running(_pid: u32) -> bool {
    true // can't tell: leave the files be
}

/// How two files compare, byte for byte.
#[derive(Debug, PartialEq, Eq)]
pub enum Sameness {
    Identical,
    DifferentSize,
    /// The offset of the first byte that differs.
    DifferAt(u64),
}

/// Compares two files' contents (for "Compare by content").
pub fn compare_files(a: &Path, b: &Path) -> std::io::Result<Sameness> {
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(Sameness::DifferentSize);
    }
    let (mut fa, mut fb) = (std::io::BufReader::new(File::open(a)?), std::io::BufReader::new(File::open(b)?));
    let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    let mut offset = 0u64;
    loop {
        let n = fa.read(&mut ba)?;
        if n == 0 {
            return Ok(Sameness::Identical);
        }
        fb.read_exact(&mut bb[..n])?;
        if let Some(i) = ba[..n].iter().zip(&bb[..n]).position(|(x, y)| x != y) {
            return Ok(Sameness::DifferAt(offset + i as u64));
        }
        offset += n as u64;
    }
}

/// "report.pdf" -> "report copy.pdf", "report copy 2.pdf", ...
pub fn unique_copy_name(dst: &Path) -> PathBuf {
    let parent = dst.parent().unwrap_or(Path::new("/"));
    let stem = dst.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let (stem, ext) = if is_real_dir(dst) || stem.is_empty() {
        (dst.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), String::new())
    } else {
        (stem, ext)
    };
    for i in 1.. {
        let name = if i == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {i}{ext}") };
        let candidate = parent.join(name);
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list behind the progress note starts at the item being worked on,
    /// also while it's deep inside a folder.
    #[test]
    fn whats_left_of_a_job() {
        let mut h = start(JobSpec::Delete { paths: Vec::new(), permanent: true });
        h.items = ["/a/one", "/a/two", "/a/three"].iter().map(PathBuf::from).collect();
        assert_eq!(h.left().len(), 3, "everything, before the first report");
        h.current = "/a/two/sub/file.txt".into();
        assert_eq!(h.left(), &h.items[1..]);
        h.current = "/a/three".into();
        assert_eq!(h.left(), &h.items[2..]);
        h.current = "/elsewhere".into();
        assert_eq!(h.left().len(), 3);
    }

    fn wait(mut h: JobHandle) -> Vec<String> {
        while !h.poll() {
            thread::sleep(Duration::from_millis(5));
        }
        h.finished.unwrap().0
    }

    /// The stack lets go of a copy only when all of it got there: a file skipped
    /// because of a conflict (here, inside a folder) keeps its folder on the stack.
    #[test]
    fn copies_report_what_went_whole() {
        let base = std::env::temp_dir().join(format!("duopane-whole-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("src/dir")).unwrap();
        fs::create_dir_all(base.join("dst/dir")).unwrap();
        fs::write(base.join("src/a.txt"), b"a").unwrap();
        fs::write(base.join("src/dir/b.txt"), b"new").unwrap();
        fs::write(base.join("dst/dir/b.txt"), b"old").unwrap();
        let (a, dir) = (base.join("src/a.txt"), base.join("src/dir"));
        let mut h = start(JobSpec::Transfer {
            mv: false,
            items: vec![(a.clone(), base.join("dst/a.txt")), (dir.clone(), base.join("dst/dir"))],
            policy: ConflictPolicy::Skip,
        });
        while !h.poll() {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.sources, [a.clone(), dir]);
        assert_eq!(h.copied, [a]);
        assert_eq!(fs::read(base.join("dst/dir/b.txt")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copy_and_move_folder() {
        let base = std::env::temp_dir().join(format!("duopane-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("a");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/f.txt"), b"hello").unwrap();
        let out = base.join("b");
        fs::create_dir_all(&out).unwrap();

        let errs = wait(start(JobSpec::Transfer {
            mv: false,
            items: vec![(src.clone(), out.join("a"))],
            policy: ConflictPolicy::Overwrite,
        }));
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(fs::read(out.join("a/sub/f.txt")).unwrap(), b"hello");

        let errs = wait(start(JobSpec::Transfer {
            mv: true,
            items: vec![(src.clone(), out.join("moved"))],
            policy: ConflictPolicy::Overwrite,
        }));
        assert!(errs.is_empty(), "{errs:?}");
        assert!(!src.exists());
        assert!(out.join("moved/sub/f.txt").exists());

        let errs = wait(start(JobSpec::Delete { paths: vec![out.join("moved")], permanent: true }));
        assert!(errs.is_empty());
        assert!(!out.join("moved").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn copies_keep_permissions_but_not_setuid() {
        use std::os::unix::fs::PermissionsExt;
        let base = fresh("perms");
        let src = base.join("src");
        fs::create_dir_all(&src).unwrap();
        for (name, mode) in [("private", 0o600), ("program", 0o6755)] {
            fs::write(src.join(name), "x").unwrap();
            fs::set_permissions(src.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        fs::set_permissions(&src, fs::Permissions::from_mode(0o750)).unwrap();
        let errs = wait(start(JobSpec::Transfer { mv: false, items: vec![(src.clone(), base.join("out"))], policy: ConflictPolicy::Overwrite }));
        assert!(errs.is_empty(), "{errs:?}");
        let mode = |p: &str| fs::metadata(base.join(p)).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode("out/private"), 0o600);
        assert_eq!(mode("out/program"), 0o755, "setuid and setgid are dropped");
        assert_eq!(mode("out"), 0o750, "the folder gets its own permissions in the end");
        assert_eq!(plain_mode(0o1777, true), 0o1777, "folders keep the sticky bit");
        let _ = fs::remove_dir_all(&base);
    }

    fn fresh(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("duopane-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn part_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("duopane-part"))
            .collect()
    }

    #[test]
    fn part_files_left_by_a_crash_are_removed_and_nothing_else() {
        let base = fresh("leftover");
        let journal = base.join("parts");
        fs::create_dir_all(&journal).unwrap();
        let part = base.join(".film.mkv.duopane-part");
        let part2 = base.join(".film.mkv.duopane-part2");
        let still_copying = base.join(".other.mkv.duopane-part");
        let real = base.join("notes.txt");
        let linked = base.join(".linked.duopane-part");
        for p in [&part, &part2, &still_copying, &real] {
            fs::write(p, b"data").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &linked).unwrap();
        let list = |paths: &[&PathBuf]| {
            let mut v = Vec::new();
            for p in paths {
                v.extend_from_slice(p.as_os_str().as_encoded_bytes());
                v.push(0);
            }
            v
        };
        // A Duopane that crashed (pid 1001), and one still copying (1002). A
        // journal could only list real files by mistake; they must survive that.
        fs::write(journal.join("1001"), list(&[&part, &part2, &real, &linked, &base.join("gone.duopane-part")])).unwrap();
        fs::write(journal.join("1002"), list(&[&still_copying])).unwrap();
        clean_leftover_parts(&journal, |pid| pid == 1002);
        assert!(!part.exists() && !part2.exists(), "leftovers removed");
        assert!(still_copying.exists(), "a running Duopane's part file stays");
        assert_eq!(fs::read(&real).unwrap(), b"data", "not a part file: untouched");
        #[cfg(unix)]
        assert!(linked.symlink_metadata().is_ok(), "a link is left alone");
        assert!(!journal.join("1001").exists() && journal.join("1002").exists());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn overwrite_replaces_only_when_complete() {
        let base = fresh("overwrite");
        fs::write(base.join("new.txt"), b"new contents").unwrap();
        fs::write(base.join("old.txt"), b"precious").unwrap();

        // A cancelled overwrite must leave the old file exactly as it was.
        let (tx, _rx) = mpsc::channel();
        let mut ctx = Ctx {
            tx,
            cancel: Arc::new(AtomicBool::new(true)),
            done: 0,
            total: 0,
            errors: Vec::new(),
            last_report: Instant::now(),
            policy: ConflictPolicy::Overwrite,
            moving: false,
            skipped: 0,
            whole: Vec::new(),
            steps: Vec::new(),
            in_new: false,
        };
        let meta = fs::metadata(base.join("new.txt")).unwrap();
        copy_file(&base.join("new.txt"), &base.join("old.txt"), &meta, &mut ctx);
        assert_eq!(fs::read(base.join("old.txt")).unwrap(), b"precious");
        assert!(part_files(&base).is_empty());

        // A completed overwrite replaces it, leaving no temporary file.
        let errs = wait(start(JobSpec::Transfer {
            mv: false,
            items: vec![(base.join("new.txt"), base.join("old.txt"))],
            policy: ConflictPolicy::Overwrite,
        }));
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(fs::read(base.join("old.txt")).unwrap(), b"new contents");
        assert!(part_files(&base).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn same_file_under_another_path_is_left_alone() {
        let base = fresh("samefile");
        let real = base.join("real");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("f.txt"), b"keep me").unwrap();
        std::os::unix::fs::symlink(&real, base.join("link")).unwrap();
        fs::hard_link(real.join("f.txt"), real.join("hard.txt")).unwrap();

        for mv in [false, true] {
            for other in [base.join("link/f.txt"), real.join("hard.txt")] {
                let errs = wait(start(JobSpec::Transfer {
                    mv,
                    items: vec![(real.join("f.txt"), other.clone())],
                    policy: ConflictPolicy::Overwrite,
                }));
                assert_eq!(errs.len(), 1, "mv={mv} {other:?}: {errs:?}");
                assert_eq!(fs::read(real.join("f.txt")).unwrap(), b"keep me", "mv={mv} {other:?}");
            }
        }
        // A folder copied into itself through a link.
        let errs = wait(start(JobSpec::Transfer {
            mv: false,
            items: vec![(real.clone(), base.join("link/inner"))],
            policy: ConflictPolicy::Overwrite,
        }));
        assert_eq!(errs.len(), 1, "{errs:?}");
        assert!(!real.join("inner").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn same_entry_tells_case_twins_apart() {
        let base = fresh("case");
        fs::write(base.join("Readme"), b"a").unwrap();
        fs::write(base.join("readme"), b"b").unwrap();
        // Two files on Linux (or the same one on a case-ignoring drive, where
        // only one write survives): never two *different* files reported as one.
        let distinct = fs::read(base.join("Readme")).unwrap() != fs::read(base.join("readme")).unwrap();
        assert_eq!(same_entry(&base.join("Readme"), &base.join("readme")), !distinct);
        assert!(same_entry(&base.join("readme"), &base.join("./readme")));
        let _ = fs::remove_dir_all(&base);
    }

    /// Runs a job, answering each conflict question with `answer`.
    /// Returns (errors, cancelled, the names asked about).
    fn run_answering(spec: JobSpec, mut answer: impl FnMut(&Conflict) -> Reply) -> (Vec<String>, bool, Vec<String>) {
        let mut h = start(spec);
        let mut asked = Vec::new();
        let t = Instant::now();
        while !h.poll() {
            if let Some(q) = h.conflict.take() {
                asked.push(q.target.file_name().unwrap().to_string_lossy().into_owned());
                q.answer(answer(&q));
            }
            assert!(t.elapsed() < Duration::from_secs(10), "job never finished");
            thread::sleep(Duration::from_millis(2));
        }
        let (errors, cancelled) = h.finished.unwrap();
        (errors, cancelled, asked)
    }

    /// base/src/{a,b,c}.txt = "new", base/dst/src/{a,b,c}.txt = "old".
    fn clash(name: &str) -> PathBuf {
        let base = fresh(name);
        for dir in ["src", "dst/src"] {
            fs::create_dir_all(base.join(dir)).unwrap();
            for f in ["a.txt", "b.txt", "c.txt"] {
                fs::write(base.join(dir).join(f), if dir == "src" { "new" } else { "old" }).unwrap();
            }
        }
        base
    }

    fn read(p: PathBuf) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn copies_whole_files_the_fast_way_and_the_slow_way() {
        let base = fresh("fastcopy");
        // Bigger than one kernel chunk, with content that shows any slip.
        let big: Vec<u8> = (0..40_000_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(base.join("big.bin"), &big).unwrap();
        let mut items = vec![(base.join("big.bin"), base.join("big copy.bin"))];
        // A file that claims to be empty but isn't: the kernel copy gives up on
        // those, and the ordinary way must take over.
        let proc_file = PathBuf::from("/proc/self/status");
        if proc_file.exists() {
            items.push((proc_file, base.join("status.txt")));
        }
        let (errs, cancelled, _) = run_answering(JobSpec::Transfer { mv: false, items, policy: ConflictPolicy::Ask }, |_| Reply::Skip);
        assert!(errs.is_empty() && !cancelled, "{errs:?}");
        assert!(fs::read(base.join("big copy.bin")).unwrap() == big);
        if base.join("status.txt").exists() {
            assert!(fs::read_to_string(base.join("status.txt")).unwrap().contains("Name:"), "not cut short");
        }
        let _ = fs::remove_dir_all(&base);
    }

    /// Moving a folder into one that's there, on the same drive: each item is
    /// renamed into place (not copied), and clashes are still asked about.
    #[cfg(unix)]
    #[test]
    fn merging_move_renames_instead_of_copying() {
        use std::os::unix::fs::MetadataExt;
        let base = clash("merge-move");
        fs::create_dir_all(base.join("src/sub/deeper")).unwrap();
        fs::write(base.join("src/sub/deeper/d.txt"), "deep").unwrap();
        fs::write(base.join("src/only-here.txt"), "mine").unwrap();
        let ino = |p: PathBuf| fs::metadata(p).unwrap().ino();
        let (only, deep, c) = (ino(base.join("src/only-here.txt")), ino(base.join("src/sub/deeper/d.txt")), ino(base.join("src/c.txt")));
        let spec = JobSpec::Transfer { mv: true, items: vec![(base.join("src"), base.join("dst/src"))], policy: ConflictPolicy::Ask };
        let d = base.join("dst/src");
        let (errs, cancelled, asked) = run_answering(spec, |q| match q.target.file_name().unwrap().to_str().unwrap() {
            "a.txt" => Reply::Skip,
            _ => Reply::Overwrite,
        });
        assert!(errs.is_empty() && !cancelled, "{errs:?}");
        let mut asked = asked;
        asked.sort();
        assert_eq!(asked, ["a.txt", "b.txt", "c.txt"], "clashes still asked about");
        // The same files, moved: renamed, not copied.
        assert_eq!((ino(d.join("only-here.txt")), ino(d.join("sub/deeper/d.txt")), ino(d.join("c.txt"))), (only, deep, c));
        assert_eq!((read(d.join("a.txt")), read(d.join("b.txt"))), ("old".into(), "new".into()));
        // What was skipped stays where it was, and so does its folder.
        assert_eq!(read(base.join("src/a.txt")), "new");
        assert!(!base.join("src/b.txt").exists() && !base.join("src/sub").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn asks_about_each_file_inside_merged_folders() {
        let base = clash("ask-each");
        let spec = JobSpec::Transfer { mv: false, items: vec![(base.join("src"), base.join("dst/src"))], policy: ConflictPolicy::Ask };
        let d = base.join("dst/src");
        let (errs, cancelled, asked) = run_answering(spec, |q| match q.target.file_name().unwrap().to_str().unwrap() {
            "a.txt" => Reply::Skip,
            "b.txt" => Reply::RenameTo(q.target.with_file_name("b2.txt")),
            _ => Reply::Overwrite,
        });
        assert!(errs.is_empty() && !cancelled, "{errs:?}");
        let mut asked = asked;
        asked.sort();
        assert_eq!(asked, ["a.txt", "b.txt", "c.txt"]);
        assert_eq!((read(d.join("a.txt")), read(d.join("b.txt")), read(d.join("b2.txt")), read(d.join("c.txt"))), ("old".into(), "old".into(), "new".into(), "new".into()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn an_all_answer_covers_the_rest_and_cancel_stops() {
        let base = clash("ask-all");
        let spec = || JobSpec::Transfer { mv: false, items: vec![(base.join("src"), base.join("dst/src"))], policy: ConflictPolicy::Ask };
        let (errs, cancelled, asked) = run_answering(spec(), |_| Reply::All(ConflictPolicy::Overwrite));
        assert!(errs.is_empty() && !cancelled);
        assert_eq!(asked.len(), 1, "one question, then the rule");
        assert!(["a.txt", "b.txt", "c.txt"].iter().all(|f| read(base.join("dst/src").join(f)) == "new"));
        let _ = fs::remove_dir_all(&base);

        let base = clash("ask-cancel");
        let spec = JobSpec::Transfer { mv: false, items: vec![(base.join("src"), base.join("dst/src"))], policy: ConflictPolicy::Ask };
        let (_, cancelled, asked) = run_answering(spec, |_| Reply::Cancel);
        assert!(cancelled);
        assert_eq!(asked.len(), 1);
        assert!(["a.txt", "b.txt", "c.txt"].iter().all(|f| read(base.join("dst/src").join(f)) == "old"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rules_older_and_rename_existing() {
        let base = clash("rules");
        let d = base.join("dst/src");
        let set_time = |p: PathBuf, secs: u64| {
            File::options().write(true).open(p).unwrap().set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs)).unwrap()
        };
        for f in ["a.txt", "b.txt", "c.txt"] {
            set_time(base.join("src").join(f), 2_000_000_000);
        }
        set_time(d.join("a.txt"), 1_000_000_000); // older: replaced
        set_time(d.join("b.txt"), 2_100_000_000); // newer: kept
        set_time(d.join("c.txt"), 2_000_000_000); // same age: kept
        let spec = JobSpec::Transfer { mv: false, items: vec![(base.join("src"), d.clone())], policy: ConflictPolicy::OverwriteOlder };
        let (errs, _, asked) = run_answering(spec, |_| unreachable!("a rule never asks"));
        assert!(errs.is_empty() && asked.is_empty(), "{errs:?}");
        assert_eq!((read(d.join("a.txt")), read(d.join("b.txt")), read(d.join("c.txt"))), ("new".into(), "old".into(), "old".into()));

        let spec = JobSpec::Transfer { mv: false, items: vec![(base.join("src/b.txt"), d.join("b.txt"))], policy: ConflictPolicy::RenameExisting };
        let (errs, _, _) = run_answering(spec, |_| unreachable!());
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!((read(d.join("b.txt")), read(d.join("b copy.txt"))), ("new".into(), "old".into()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn moving_keeps_what_was_skipped() {
        let base = clash("move-skip");
        let spec = JobSpec::Transfer { mv: true, items: vec![(base.join("src"), base.join("dst/src"))], policy: ConflictPolicy::Ask };
        let (errs, _, _) = run_answering(spec, |q| if q.target.ends_with("a.txt") { Reply::Skip } else { Reply::Overwrite });
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(read(base.join("src/a.txt")), "new", "a skipped file stays where it was");
        assert!(!base.join("src/b.txt").exists() && !base.join("src/c.txt").exists());
        assert_eq!(read(base.join("dst/src/a.txt")), "old");
        assert_eq!(read(base.join("dst/src/b.txt")), "new");
        let _ = fs::remove_dir_all(&base);
    }

    /// Folder totals: every file at any depth, links not followed.
    #[test]
    fn folder_sizes_add_up() {
        let base = std::env::temp_dir().join(format!("duopane-treesize-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let mut want = 0;
        for i in 0..40 {
            let dir = base.join(format!("d{}/e{}", i % 7, i % 3));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("f{i}")), vec![0u8; i * 10]).unwrap();
            want += i as u64 * 10;
        }
        fs::create_dir_all(base.join("empty/deeper")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&base, base.join("d0/loop")).unwrap();
        assert_eq!(tree_size(&base), want);
        assert_eq!(tree_size(&base.join("d1/e1/f1")), 10);
        assert_eq!(tree_size(&base.join("missing")), 0);
        assert_eq!(tree_size_until(&base, &AtomicBool::new(true)), 0, "stopped before it began");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn size_rules_and_comparing() {
        let info = |size, modified| FileInfo { shown: String::new(), real: None, size, modified, is_dir: false };
        let (small, big) = (info(1, None), info(9, None));
        let d = Path::new("/x");
        assert_eq!(decide(ConflictPolicy::OverwriteSmaller, &big, &small, d), Some(Reply::Overwrite));
        assert_eq!(decide(ConflictPolicy::OverwriteSmaller, &small, &big, d), Some(Reply::Skip));
        assert_eq!(decide(ConflictPolicy::OverwriteLarger, &small, &big, d), Some(Reply::Overwrite));
        assert_eq!(decide(ConflictPolicy::OverwriteOlder, &small, &big, d), Some(Reply::Skip), "unknown dates: keep");
        assert_eq!(decide(ConflictPolicy::Ask, &small, &big, d), None);

        let base = fresh("compare");
        fs::write(base.join("a"), b"hello world").unwrap();
        fs::write(base.join("b"), b"hello world").unwrap();
        fs::write(base.join("c"), b"hello there").unwrap();
        fs::write(base.join("d"), b"hi").unwrap();
        assert_eq!(compare_files(&base.join("a"), &base.join("b")).unwrap(), Sameness::Identical);
        assert_eq!(compare_files(&base.join("a"), &base.join("c")).unwrap(), Sameness::DifferAt(6));
        assert_eq!(compare_files(&base.join("a"), &base.join("d")).unwrap(), Sameness::DifferentSize);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copy_names() {
        let base = std::env::temp_dir().join(format!("duopane-names-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("r.txt"), b"").unwrap();
        assert_eq!(unique_copy_name(&base.join("r.txt")), base.join("r copy.txt"));
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_link_never_replaces_anything() {
        let dir = fresh("links");
        let target = dir.join("music");
        fs::create_dir(&target).unwrap();
        fs::write(dir.join("taken"), b"keep me").unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("broken")).unwrap();
        // A file and a broken link already have these names: both stay as they were.
        assert!(make_link(&target, &dir.join("taken")).is_err());
        assert_eq!(fs::read(dir.join("taken")).unwrap(), b"keep me");
        assert!(make_link(&target, &dir.join("broken")).is_err());
        assert_eq!(fs::read_link(dir.join("broken")).unwrap(), dir.join("nowhere"));
        // A free name gets the link.
        make_link(&target, &dir.join("tunes")).unwrap();
        assert_eq!(fs::read_link(dir.join("tunes")).unwrap(), target);
        fs::remove_dir_all(&dir).unwrap();
    }
}
