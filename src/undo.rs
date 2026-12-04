//! Ctrl+Z: takes back the last copy, move, rename, new folder or file, link,
//! pack or move to the trash, one after another. Undo never deletes anything
//! and never puts anything where something already is: what it takes away
//! goes to the trash (links, which hold nothing, are just removed), what it
//! moves back only goes where the way is free, and a file changed since it was
//! copied stays where it is.
//!
//! Ctrl+Shift+Z takes back the undo the same way: each undo notes what it
//! actually did (what went to the trash, what moved back, which links were
//! taken away) as an entry of its own, so redo restores those from the trash,
//! moves them again and makes the links again, under the same rules. Doing
//! something new forgets what could be redone.

use crate::app::{tilde, App, Modal};
use crate::fs_ops::{stamp, ConflictPolicy, JobSpec, Step};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// How many things Ctrl+Z can take back, the latest first.
const KEEP: usize = 30;

pub enum Undo {
    /// What a file job (or a rename, new folder, new link) did; `what` is how
    /// it was described ("Copied 3 items").
    Steps { what: String, steps: Vec<Step> },
    /// A batch rename in `dir`: (name now, name before) pairs. Kept apart from
    /// moves because names can swap places.
    Renamed { dir: PathBuf, pairs: Vec<(String, String)> },
}

/// An undo or redo, and its number (jobs it starts add their steps to it).
pub struct Entry {
    id: u64,
    undo: Undo,
}

impl Undo {
    fn is_empty(&self) -> bool {
        match self {
            Undo::Steps { steps, .. } => steps.is_empty(),
            Undo::Renamed { pairs, .. } => pairs.is_empty(),
        }
    }
}

fn next_id() -> u64 {
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

fn push(stack: &mut Vec<Entry>, id: u64, undo: Undo) {
    stack.push(Entry { id, undo });
    if stack.len() > KEEP {
        stack.remove(0);
    }
}

/// What undoing a list of steps comes to, worked out before anything is done.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    /// (where it is now, where it goes back to)
    pub back: Vec<(PathBuf, PathBuf)>,
    pub trash: Vec<PathBuf>,
    pub unlink: Vec<PathBuf>,
    pub restore: Vec<PathBuf>,
    /// Links to make again: (where, pointing to).
    pub relink: Vec<(PathBuf, PathBuf)>,
    /// What stays as it is, and why.
    pub left: Vec<String>,
}

pub(crate) fn plan(steps: &[Step]) -> Plan {
    let mut p = Plan::default();
    let real_dir = |q: &Path| q.symlink_metadata().is_ok_and(|m| m.is_dir());
    for s in steps.iter().rev() {
        match s {
            Step::Moved(from, to) => {
                if to.symlink_metadata().is_err() {
                    p.left.push(tr!("undo-gone", path = tilde(to)));
                } else if from.symlink_metadata().is_ok() && !(real_dir(from) && real_dir(to)) {
                    p.left.push(tr!("undo-taken", path = tilde(from)));
                } else {
                    p.back.push((to.clone(), from.clone()));
                }
            }
            Step::Made(at, was) => match at.symlink_metadata() {
                Err(_) => {}
                Ok(m) if m.file_type().is_symlink() => p.unlink.push(at.clone()),
                Ok(_) if was.is_some() && stamp(at) != *was => p.left.push(tr!("undo-changed", path = tilde(at))),
                Ok(_) => p.trash.push(at.clone()),
            },
            Step::Trashed(at) => p.restore.push(at.clone()),
            Step::Unlinked(at, target) => {
                if at.symlink_metadata().is_ok() {
                    p.left.push(tr!("undo-taken", path = tilde(at)));
                } else {
                    p.relink.push((at.clone(), target.clone()));
                }
            }
        }
    }
    p
}

/// Takes away the links undo takes away, and makes again the ones it
/// brings back (never over anything), noting what was done in `did`.
fn links(p: &Plan, did: &mut Vec<Step>, left: &mut Vec<String>) {
    for l in &p.unlink {
        let target = std::fs::read_link(l);
        match std::fs::remove_file(l) {
            Ok(()) => did.extend(target.ok().map(|t| Step::Unlinked(l.clone(), t))),
            Err(e) => left.push(format!("{}: {e}", tilde(l))),
        }
    }
    for (at, target) in &p.relink {
        match crate::fs_ops::make_link(target, at) {
            Ok(()) => did.push(Step::Made(at.clone(), None)),
            Err(e) => left.push(format!("{}: {e}", tilde(at))),
        }
    }
}

/// Folders a merging move took away with it come back first, empty, for
/// their contents to go back into.
fn make_parents(back: &[(PathBuf, PathBuf)]) {
    for (_, to) in back {
        if let Some(parent) = to.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
}

impl App {
    /// Something new done to files: Ctrl+Z can take it back, and what could
    /// be redone is forgotten (it might no longer make sense).
    pub(crate) fn remember_undo(&mut self, u: Undo) {
        if !u.is_empty() {
            self.redo.clear();
            push(&mut self.undo, next_id(), u);
        }
    }

    /// A job started by undo or redo has ended: what it did belongs to that entry.
    pub(crate) fn add_undo_steps(&mut self, id: u64, more: Vec<Step>) {
        if let Some(Entry { undo: Undo::Steps { steps, .. }, .. }) = self.undo.iter_mut().chain(self.redo.iter_mut()).find(|e| e.id == id) {
            steps.extend(more);
        }
    }

    pub fn undo(&mut self) {
        self.take_back(false);
    }

    pub fn redo(&mut self) {
        self.take_back(true);
    }

    /// Takes back the latest entry of the undo list (or with `redo`, of the
    /// redo list), and notes what that did on the other list.
    fn take_back(&mut self, redo: bool) {
        // Until the jobs of the last one end, it isn't known what they did.
        if self.job.as_ref().is_some_and(|j| j.undoing.is_some()) || self.queue.iter().any(|(_, u)| u.is_some()) {
            return self.set_status(tr!("undo-wait"), true);
        }
        let stack = if redo { &mut self.redo } else { &mut self.undo };
        // One whose jobs did nothing at all is passed over.
        let u = loop {
            match stack.pop() {
                Some(e) if e.undo.is_empty() => continue,
                Some(e) => break e.undo,
                None => return self.set_status(if redo { tr!("nothing-to-redo") } else { tr!("nothing-to-undo") }, true),
            }
        };
        let id = next_id();
        let (what, left, done) = match u {
            Undo::Renamed { dir, pairs } => {
                let (done, errors) = Self::rename_pairs(&dir, &pairs);
                let what = tr!("batch-renamed", count = pairs.len());
                (what, errors, Undo::Renamed { dir, pairs: done })
            }
            Undo::Steps { what, steps } => {
                let mut p = plan(&steps);
                let mut left = std::mem::take(&mut p.left);
                // Noted as it's done, to be taken back in turn.
                let mut did = Vec::new();
                links(&p, &mut did, &mut left);
                if !p.restore.is_empty() {
                    // Only what was free before is ours afterwards.
                    let free: Vec<&PathBuf> = p.restore.iter().filter(|r| r.symlink_metadata().is_err()).collect();
                    match crate::actions::restore_from_trash(&p.restore) {
                        Ok(l) => left.extend(l),
                        Err(e) => left.push(e),
                    }
                    did.extend(free.into_iter().filter(|r| r.symlink_metadata().is_ok()).map(|r| Step::Made(r.clone(), stamp(r))));
                }
                let label = if redo { tr!("redone", what = &what) } else { tr!("undone", what = &what) };
                if !p.back.is_empty() {
                    make_parents(&p.back);
                    self.start_undo_job(JobSpec::Transfer { mv: true, items: p.back, policy: ConflictPolicy::Skip }, id, label.clone());
                }
                if !p.trash.is_empty() {
                    self.start_undo_job(JobSpec::Delete { paths: p.trash, permanent: false }, id, label);
                }
                (what.clone(), left, Undo::Steps { what, steps: did })
            }
        };
        // Kept even if empty for now: the jobs add to it when they end.
        push(if redo { &mut self.undo } else { &mut self.redo }, id, done);
        self.reload_all();
        self.set_status(if redo { tr!("redone", what = &what) } else { tr!("undone", what = &what) }, false);
        if !left.is_empty() {
            self.modal = Some(Modal::Message { title: tr!("undo-left-title"), text: left.join("\n") });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_ops::{start, JobHandle};

    fn run(spec: JobSpec) -> JobHandle {
        let mut h = start(spec);
        let t = std::time::Instant::now();
        while !h.poll() {
            assert!(t.elapsed().as_secs() < 20, "job never ended");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        h
    }

    fn undo_now(steps: &[Step]) -> Plan {
        take_back_now(steps).0
    }

    /// As `App::take_back`, without the trash (the tests don't fill the real
    /// one: what would go there is checked by name). Also gives what was done,
    /// for taking back in turn.
    fn take_back_now(steps: &[Step]) -> (Plan, Vec<Step>) {
        let p = plan(steps);
        let (mut did, mut left) = (Vec::new(), Vec::new());
        links(&p, &mut did, &mut left);
        assert!(left.is_empty(), "{left:?}");
        if !p.back.is_empty() {
            make_parents(&p.back);
            did.extend(run(JobSpec::Transfer { mv: true, items: p.back.clone(), policy: ConflictPolicy::Skip }).steps);
        }
        (p, did)
    }

    /// Redo is undo taken back: things move again and links are made again,
    /// and a second undo after that still finds them.
    #[test]
    fn redo_does_it_again() {
        let d = dir("redo");
        std::fs::write(d.join("a/one.txt"), "1").unwrap();
        std::fs::write(d.join("a/f.txt"), "f").unwrap();
        let h = run(JobSpec::Transfer { mv: true, items: vec![(d.join("a/one.txt"), d.join("b/one.txt"))], policy: ConflictPolicy::Ask });
        crate::fs_ops::make_link(&d.join("a/f.txt"), &d.join("b/link")).unwrap();
        let mut steps = h.steps;
        steps.push(Step::Made(d.join("b/link"), None));

        let (_, undone) = take_back_now(&steps);
        assert!(d.join("a/one.txt").exists() && !d.join("b/one.txt").exists());
        assert!(d.join("b/link").symlink_metadata().is_err());

        let (_, redone) = take_back_now(&undone);
        assert_eq!(std::fs::read_to_string(d.join("b/one.txt")).unwrap(), "1");
        assert!(!d.join("a/one.txt").exists());
        assert_eq!(std::fs::read_link(d.join("b/link")).unwrap(), d.join("a/f.txt"));

        // Redo never replaces either: something new where the link was stays.
        let (_, undone) = take_back_now(&redone);
        std::fs::write(d.join("b/link"), "someone else's").unwrap();
        let p = plan(&undone);
        assert!(p.relink.is_empty() && p.left.len() == 1, "{p:?}");
        assert_eq!(std::fs::read_to_string(d.join("b/link")).unwrap(), "someone else's");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn dir(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("duopane-undo-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        d
    }

    /// A copy is undone by trashing only what it made: not a file it replaced,
    /// not a file in a folder it merged into, and not a copy changed since.
    #[test]
    fn undoing_a_copy_takes_only_what_it_made() {
        let d = dir("copy");
        std::fs::write(d.join("a/new.txt"), "new").unwrap();
        std::fs::write(d.join("a/same.txt"), "mine").unwrap();
        std::fs::write(d.join("b/same.txt"), "theirs").unwrap();
        std::fs::create_dir_all(d.join("a/sub/deep")).unwrap();
        std::fs::write(d.join("a/sub/deep/x"), "x").unwrap();
        std::fs::create_dir_all(d.join("a/shared")).unwrap();
        std::fs::write(d.join("a/shared/in.txt"), "in").unwrap();
        std::fs::create_dir_all(d.join("b/shared")).unwrap();
        std::fs::write(d.join("b/shared/old.txt"), "old").unwrap();
        std::fs::write(d.join("a/edited.txt"), "v1").unwrap();
        let items = ["new.txt", "same.txt", "sub", "shared", "edited.txt"].map(|n| (d.join("a").join(n), d.join("b").join(n))).to_vec();
        let h = run(JobSpec::Transfer { mv: false, items, policy: ConflictPolicy::Overwrite });
        assert!(h.finished.as_ref().unwrap().0.is_empty());
        std::fs::write(d.join("b/edited.txt"), "v2, changed after the copy").unwrap();
        let p = undo_now(&h.steps);
        let mut trash = p.trash.clone();
        trash.sort();
        assert_eq!(trash, vec![d.join("b/new.txt"), d.join("b/shared/in.txt"), d.join("b/sub")]);
        assert_eq!(p.left.len(), 1, "the edited copy stays: {:?}", p.left);
        assert!(p.back.is_empty() && p.restore.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A move is undone by moving back, merges item by item; something that
    /// has since taken an original's place is never replaced.
    #[test]
    fn undoing_a_move_puts_things_back_without_replacing() {
        let d = dir("move");
        std::fs::write(d.join("a/one.txt"), "1").unwrap();
        std::fs::write(d.join("a/two.txt"), "2").unwrap();
        std::fs::create_dir_all(d.join("a/shared")).unwrap();
        std::fs::write(d.join("a/shared/in.txt"), "in").unwrap();
        std::fs::create_dir_all(d.join("b/shared")).unwrap();
        std::fs::write(d.join("b/shared/old.txt"), "old").unwrap();
        let items = ["one.txt", "two.txt", "shared"].map(|n| (d.join("a").join(n), d.join("b").join(n))).to_vec();
        let h = run(JobSpec::Transfer { mv: true, items, policy: ConflictPolicy::Ask });
        assert!(!d.join("a/shared").exists(), "the merged folder went along");
        // Something new now has two.txt's old name.
        std::fs::write(d.join("a/two.txt"), "someone else's").unwrap();
        let p = undo_now(&h.steps);
        assert_eq!(std::fs::read_to_string(d.join("a/one.txt")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(d.join("a/shared/in.txt")).unwrap(), "in");
        assert_eq!(std::fs::read_to_string(d.join("a/two.txt")).unwrap(), "someone else's");
        assert_eq!(std::fs::read_to_string(d.join("b/two.txt")).unwrap(), "2", "left where it was moved");
        assert_eq!(std::fs::read_to_string(d.join("b/shared/old.txt")).unwrap(), "old", "what was there stays");
        assert_eq!(p.left.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Links made are taken away as links: what they point to stays.
    #[test]
    fn undoing_links_keeps_their_targets() {
        let d = dir("link");
        std::fs::write(d.join("a/f.txt"), "f").unwrap();
        crate::fs_ops::make_link(&d.join("a/f.txt"), &d.join("b/f.txt")).unwrap();
        crate::fs_ops::make_link(&d.join("a"), &d.join("b/folder")).unwrap();
        let p = undo_now(&[Step::Made(d.join("b/f.txt"), None), Step::Made(d.join("b/folder"), None)]);
        assert!(p.trash.is_empty());
        assert!(d.join("b/f.txt").symlink_metadata().is_err() && d.join("b/folder").symlink_metadata().is_err());
        assert_eq!(std::fs::read_to_string(d.join("a/f.txt")).unwrap(), "f");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A batch rename undone never replaces a file that took an old name since.
    #[test]
    fn undoing_a_rename_never_replaces() {
        let d = dir("rename");
        std::fs::write(d.join("a/x"), "x").unwrap();
        std::fs::write(d.join("a/y"), "y").unwrap();
                let (done, errors) = App::rename_pairs(&d.join("a"), &[("x".into(), "z".into()), ("y".into(), "x".into())]);
        assert!(errors.is_empty());
        // A new y appears; undoing would put the old y (now x) back there.
        std::fs::write(d.join("a/y"), "new y").unwrap();
        let (_, errors) = App::rename_pairs(&d.join("a"), &done);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(std::fs::read_to_string(d.join("a/y")).unwrap(), "new y", "never replaced");
        assert_eq!(std::fs::read_to_string(d.join("a/x")).unwrap(), "x", "z got its name back");
        // The old y has nowhere to go (x is taken again): it keeps its temporary name.
        let kept: Vec<_> = std::fs::read_dir(d.join("a")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".duopane-rename")).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(kept[0].path()).unwrap(), "y");
        let _ = std::fs::remove_dir_all(&d);
    }
}
