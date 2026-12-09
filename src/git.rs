//! Git marks. Inside a git repository, rows show what changed since the last
//! commit (M), what git doesn't track yet (N) and conflicts (!), folders get a
//! dot when something inside them changed, and what git ignores is dimmed. The
//! path bar shows the branch. All of it comes from `git status`, run on a
//! thread when a folder is read; nothing here ever changes the repository.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    /// Changed since the last commit (or staged, deleted, renamed).
    Changed,
    /// Not tracked by git yet.
    New,
    /// Left half-merged.
    Conflict,
    /// A folder with changes somewhere inside.
    Inside,
    /// Git is told to ignore it (.gitignore).
    Ignored,
}

/// What `git status` said about one repository (or the part of it under a folder).
#[derive(Default, Debug)]
pub struct Marks {
    /// The repository's top folder, as the pane reached it (links not resolved,
    /// so the paths match the rows').
    pub root: PathBuf,
    pub branch: Option<String>,
    files: HashMap<PathBuf, Mark>,
    /// Folders with changes inside, up to the top.
    with_changes: HashSet<PathBuf>,
    /// Untracked and ignored folders: everything inside is the same.
    whole: Vec<(PathBuf, Mark)>,
}

impl Marks {
    /// Marks from `git status` output, for tests elsewhere.
    #[cfg(test)]
    pub fn from_status(text: &str, root: PathBuf) -> Marks {
        parse(text, root)
    }

    pub fn mark(&self, path: &Path) -> Option<Mark> {
        if let Some(m) = self.files.get(path) {
            return Some(*m);
        }
        if let Some((_, m)) = self.whole.iter().find(|(d, _)| path.starts_with(d)) {
            return Some(*m);
        }
        self.with_changes.contains(path).then_some(Mark::Inside)
    }
}

static ON: AtomicBool = AtomicBool::new(true);

/// Turns git marks on or off (Settings). Panes ask again when turned on.
pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The repository a folder is in: the nearest folder above with a `.git`
/// (a folder, or a file in worktrees and submodules).
pub fn repository_of(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// Starts reading the marks for a folder, if it's in a repository and git is
/// there. The answer comes on the channel (None if git failed).
pub fn ask(dir: &Path) -> Option<Receiver<Option<Marks>>> {
    if !enabled() || !crate::lister_load::have("git") {
        return None;
    }
    let root = repository_of(dir)?;
    let dir = dir.to_path_buf();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(status(&dir, root));
    });
    Some(rx)
}

fn status(dir: &Path, root: PathBuf) -> Option<Marks> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        // Never takes the repository's lock, so a commit made meanwhile isn't disturbed.
        .args(["--no-optional-locks", "status", "--porcelain=v1", "-z", "--branch", "--ignored=matching", "--untracked-files=normal", "--", "."])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    Some(parse(&String::from_utf8_lossy(&out.stdout), root))
}

/// Reads `git status --porcelain=v1 -z --branch` output. Its paths are from the
/// repository's top folder, with a `/` at the end for whole folders.
fn parse(text: &str, root: PathBuf) -> Marks {
    let mut m = Marks { root, ..Marks::default() };
    let mut records = text.split('\0').filter(|r| !r.is_empty());
    while let Some(r) = records.next() {
        if let Some(b) = r.strip_prefix("## ") {
            let b = b.strip_prefix("No commits yet on ").or_else(|| b.strip_prefix("Initial commit on ")).unwrap_or(b);
            let name = b.split("...").next().unwrap_or(b).split(' ').next().unwrap_or(b);
            m.branch = (!name.is_empty() && name != "HEAD").then(|| name.to_string());
            continue;
        }
        let (Some(xy), Some(path)) = (r.get(..2), r.get(3..)) else { continue };
        // A rename or copy is followed by the old name.
        if xy.starts_with(['R', 'C']) {
            records.next();
        }
        let mark = match xy {
            "??" => Mark::New,
            "!!" => Mark::Ignored,
            "DD" | "AA" => Mark::Conflict,
            _ if xy.contains('U') => Mark::Conflict,
            _ => Mark::Changed,
        };
        let whole = path.ends_with('/');
        let full = m.root.join(path.trim_end_matches('/'));
        if mark != Mark::Ignored {
            for up in full.ancestors().skip(1) {
                if up == m.root || !up.starts_with(&m.root) || !m.with_changes.insert(up.to_path_buf()) {
                    break;
                }
            }
        }
        if whole {
            m.whole.push((full.clone(), mark));
        }
        m.files.insert(full, mark);
    }
    m
}

/// A pane's marks: the last ones read, and a read under way.
#[derive(Default)]
pub struct PaneGit {
    pub marks: Option<std::sync::Arc<Marks>>,
    asking: Option<Receiver<Option<Marks>>>,
}

impl PaneGit {
    /// Reads the marks again for `dir`. The old ones stay until the new ones
    /// come, so a reload doesn't flicker.
    pub fn refresh(&mut self, dir: &Path) {
        self.asking = ask(dir);
        if self.asking.is_none() {
            self.marks = None;
        }
    }

    /// Takes the answer when it has come. True when the marks changed.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.asking else { return false };
        match rx.try_recv() {
            Ok(marks) => {
                self.marks = marks.map(std::sync::Arc::new);
                self.asking = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.asking = None;
                false
            }
        }
    }

    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The mark for a row, when marks are on.
    pub fn mark(&self, path: &Path) -> Option<Mark> {
        self.marks.as_ref().filter(|_| enabled())?.mark(path)
    }

    pub fn branch(&self) -> Option<&str> {
        self.marks.as_ref().filter(|_| enabled())?.branch.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_git_status() {
        let text = "## main...origin/main [ahead 1]\0 M src/app.rs\0?? notes.txt\0?? new/\0!! target/\0R  b.txt\0a.txt\0UU both.rs\0 D gone/old.txt\0";
        let m = parse(text, PathBuf::from("/r"));
        assert_eq!(m.branch.as_deref(), Some("main"));
        let at = |p: &str| m.mark(Path::new(p));
        assert_eq!(at("/r/src/app.rs"), Some(Mark::Changed));
        assert_eq!(at("/r/src"), Some(Mark::Inside), "a folder with changes inside");
        assert_eq!(at("/r/notes.txt"), Some(Mark::New));
        assert_eq!(at("/r/new"), Some(Mark::New));
        assert_eq!(at("/r/new/deep/x"), Some(Mark::New), "inside an untracked folder");
        assert_eq!(at("/r/target/debug/duopane"), Some(Mark::Ignored));
        assert_eq!(at("/r/b.txt"), Some(Mark::Changed), "renamed");
        assert_eq!(at("/r/a.txt"), None, "the old name of a rename isn't a file");
        assert_eq!(at("/r/both.rs"), Some(Mark::Conflict));
        assert_eq!(at("/r/gone"), Some(Mark::Inside), "a deleted file marks its folder");
        assert_eq!(at("/r/README.md"), None);
        assert_eq!(at("/r"), None, "the top itself isn't marked");
        assert_eq!(parse("## No commits yet on trunk\0", PathBuf::new()).branch.as_deref(), Some("trunk"));
        assert_eq!(parse("## HEAD (no branch)\0", PathBuf::new()).branch, None);
    }

    /// A real repository: marks match what git says, and reading them changes nothing.
    #[test]
    fn marks_from_a_real_repository() {
        if !crate::lister_load::have("git") {
            return;
        }
        let dir = std::env::temp_dir().join(format!("duopane-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("src/a.rs"), "a").unwrap();
        std::fs::write(dir.join(".gitignore"), "build/\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "first"]);
        std::fs::write(dir.join("src/a.rs"), "changed").unwrap();
        std::fs::write(dir.join("new.txt"), "n").unwrap();
        std::fs::create_dir_all(dir.join("build")).unwrap();
        std::fs::write(dir.join("build/out"), "o").unwrap();
        let before = std::fs::read(dir.join(".git/index")).unwrap();

        let mut pg = PaneGit::default();
        pg.refresh(&dir.join("src"));
        let t = std::time::Instant::now();
        while !pg.poll() {
            assert!(t.elapsed() < std::time::Duration::from_secs(10), "git answers");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(pg.branch(), Some("main"));
        assert_eq!(pg.mark(&dir.join("src/a.rs")), Some(Mark::Changed));
        pg.refresh(&dir);
        while !pg.poll() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(pg.mark(&dir.join("src")), Some(Mark::Inside));
        assert_eq!(pg.mark(&dir.join("new.txt")), Some(Mark::New));
        assert_eq!(pg.mark(&dir.join("build")), Some(Mark::Ignored));
        assert_eq!(pg.mark(&dir.join(".gitignore")), None);
        assert_eq!(std::fs::read(dir.join(".git/index")).unwrap(), before, "reading marks leaves the repository alone");

        // Outside a repository there's nothing to ask.
        assert!(ask(&std::env::temp_dir()).is_none() || repository_of(&std::env::temp_dir()).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
