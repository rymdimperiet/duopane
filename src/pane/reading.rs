//! Reading what a pane shows: folders, archives, search results and the flat view. Runs on the loading thread.

use super::*;

/// An archive's index kept from the last read: (file, its modification time, index).
pub(super) type IndexCache = Option<(PathBuf, Option<SystemTime>, Arc<crate::archive::Index>)>;

/// Reads a folder, or a folder inside an archive. Runs on a background thread.
pub(super) fn fetch(path: &Path, cache: IndexCache) -> Result<Fetched, String> {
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
pub(super) fn fetch_results(set: Arc<ResultSet>, show_hidden: bool, stop: &AtomicBool) -> Fetched {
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
pub(super) fn walk_flat(root: &Path, show_hidden: bool, stop: &AtomicBool) -> (Vec<PathBuf>, bool) {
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
pub(super) fn fetch_archive(path: &Path, file: &Path, cache: IndexCache) -> Result<Fetched, String> {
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
pub(super) fn archive_file_in(path: &Path) -> Option<PathBuf> {
    let mut p = Some(path);
    while let Some(cur) = p {
        if let Ok(m) = fs::metadata(cur) {
            return (m.is_file() && crate::archive::is_archive(cur)).then(|| cur.to_path_buf());
        }
        p = cur.parent();
    }
    None
}

pub(super) fn read_entries(path: &Path) -> std::io::Result<Vec<Entry>> {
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
