//! Folder sizes (counted in the background) and free space on the drive.

use super::*;

impl Pane {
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
