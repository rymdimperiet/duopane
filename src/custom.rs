//! Running the user's own commands (`custom_commands` in the settings file).
//!
//! A command runs through `sh` on a thread of its own, once for all the
//! selected files or once for each. What it prints is kept, so a failure can
//! be told and the output shown; the panes are read again when it ends, so
//! files it made or changed show up. With `terminal` it runs in a terminal
//! window instead (for commands that ask questions).

use crate::i18n::tr;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// At most this much of what a command prints is kept (each of out and err).
const KEEP: usize = 512 * 1024;

/// One run of the shell: the command line (placeholders filled in), where it
/// runs, and the values again as environment variables.
pub struct Job {
    pub argv: Vec<String>,
    pub dir: PathBuf,
    pub env: Vec<(&'static str, String)>,
}

/// What came of a command, all its runs together.
#[derive(Debug, Default)]
pub struct Finished {
    pub out: String,
    pub err: String,
    /// How many runs failed, and the first failure in words.
    pub failures: usize,
    pub first_failure: Option<String>,
    pub runs: usize,
}

/// A command running in the background.
pub struct Running {
    pub index: usize,
    pub title: String,
    pub show_output: bool,
    rx: Receiver<Finished>,
}

impl Running {
    pub fn finished(&self) -> Option<Finished> {
        self.rx.try_recv().ok()
    }
}

/// Starts the runs one after another on a thread.
pub fn start(index: usize, title: String, show_output: bool, jobs: Vec<Job>) -> Running {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Finished::default();
        for job in jobs {
            all.runs += 1;
            let r = run(&job);
            push_capped(&mut all.out, &r.out);
            push_capped(&mut all.err, &r.err);
            if let Some(why) = r.failure {
                all.failures += 1;
                all.first_failure.get_or_insert(why);
            }
        }
        let _ = tx.send(all);
    });
    Running { index, title, show_output, rx }
}

struct One {
    out: String,
    err: String,
    failure: Option<String>,
}

fn run(job: &Job) -> One {
    let mut cmd = Command::new(&job.argv[0]);
    cmd.args(&job.argv[1..]).current_dir(&job.dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in &job.env {
        cmd.env(k, v);
    }
    // Its own process group, so a program it starts outlives Duopane if need be.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return One { out: String::new(), err: String::new(), failure: Some(e.to_string()) },
    };
    let out = reader(child.stdout.take());
    let err = reader(child.stderr.take());
    let status = child.wait();
    // A program the command started in the background may keep the output
    // open long after; what came until shortly after the end is enough.
    let until = Instant::now() + Duration::from_millis(300);
    let take = |(kept, done): Pipe| {
        let _ = done.recv_timeout(until.saturating_duration_since(Instant::now()));
        let bytes = kept.lock().map(|k| k.clone()).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let (out, err) = (take(out), take(err));
    let failure = match status {
        Ok(s) if s.success() => None,
        Ok(s) => Some(
            err.lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .unwrap_or_else(|| match s.code() {
                    Some(c) => tr!("custom-exit-code", code = c.to_string()),
                    None => tr("custom-stopped"),
                }),
        ),
        Err(e) => Some(e.to_string()),
    };
    One { out, err, failure }
}

/// What a pipe gave so far, and word when it ended.
type Pipe = (Arc<Mutex<Vec<u8>>>, Receiver<()>);

/// Reads a pipe on a thread (so a chatty command never blocks on a full pipe),
/// keeping the first `KEEP` bytes where they can be taken at any time.
fn reader(pipe: Option<impl Read + Send + 'static>) -> Pipe {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel();
    if let Some(mut p) = pipe {
        let kept = kept.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = p.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut k) = kept.lock() {
                    let room = KEEP.saturating_sub(k.len());
                    k.extend_from_slice(&buf[..n.min(room)]);
                }
            }
            let _ = tx.send(());
        });
    } else {
        let _ = tx.send(());
    }
    (kept, rx)
}

fn push_capped(to: &mut String, s: &str) {
    if to.len() < KEEP {
        let mut end = s.len().min(KEEP - to.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        to.push_str(&s[..end]);
    }
}

pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Puts the values in for the placeholders, in one pass from left to right.
/// Replacing one placeholder after another would look for the later ones inside
/// the values already put in: a file named `x{selected}` would then have its
/// quoting broken, and the rest of its name read by the shell as commands.
pub fn fill_placeholders(template: &str, values: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    'outer: while !rest.is_empty() {
        for (key, value) in values {
            if let Some(after) = rest.strip_prefix(key) {
                out.push_str(value);
                rest = after;
                continue 'outer;
            }
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Where a command runs and what it's given.
pub struct Context {
    /// The item under the cursor.
    pub path: PathBuf,
    pub dir: PathBuf,
    pub other: PathBuf,
    pub selected: Vec<PathBuf>,
}

/// The shell command lines for a command: one, or with `each` one per file
/// (then `{path}`, `{name}`, `{stem}` and `{selected}` are that file).
pub fn command_lines(run: &str, each: bool, cx: &Context) -> Vec<(String, Vec<(&'static str, String)>)> {
    let line = |path: &std::path::Path, selected: &[PathBuf]| {
        let s = |p: &std::path::Path| p.display().to_string();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let all = selected.iter().map(|p| shell_quote(&s(p))).collect::<Vec<_>>().join(" ");
        let values = [
            ("{path}", shell_quote(&s(path))),
            ("{dir}", shell_quote(&s(&cx.dir))),
            ("{other}", shell_quote(&s(&cx.other))),
            ("{selected}", all),
            ("{name}", shell_quote(&name)),
            ("{stem}", shell_quote(&stem)),
        ];
        let env = vec![
            ("DUOPANE_PATH", s(path)),
            ("DUOPANE_DIR", s(&cx.dir)),
            ("DUOPANE_OTHER", s(&cx.other)),
            ("DUOPANE_SELECTED", selected.iter().map(|p| s(p)).collect::<Vec<_>>().join("\n")),
            ("DUOPANE_NAME", name),
            ("DUOPANE_STEM", stem),
        ];
        (fill_placeholders(run, &values), env)
    };
    if each {
        cx.selected.iter().map(|p| line(p, std::slice::from_ref(p))).collect()
    } else {
        vec![line(&cx.path, &cx.selected)]
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn wait(r: &Running) -> Finished {
        let t = Instant::now();
        loop {
            if let Some(f) = r.finished() {
                return f;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "the command ends");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn sh(line: &str, dir: &std::path::Path) -> Job {
        Job { argv: vec!["sh".into(), "-c".into(), line.into()], dir: dir.to_path_buf(), env: vec![] }
    }

    #[test]
    fn output_and_failures_are_kept() {
        let dir = std::env::temp_dir();
        let r = start(0, "t".into(), true, vec![sh("echo hello; echo oops >&2", &dir), sh("echo bad file >&2; exit 3", &dir), sh("exit 4", &dir)]);
        let f = wait(&r);
        assert_eq!(f.runs, 3);
        assert_eq!(f.out, "hello\n");
        assert_eq!(f.err, "oops\nbad file\n");
        assert_eq!(f.failures, 2);
        assert_eq!(f.first_failure.as_deref(), Some("bad file"), "the error it printed, in its own words");
        let f = wait(&start(0, "t".into(), false, vec![sh("exit 4", &dir)]));
        assert_eq!(f.first_failure, Some(tr!("custom-exit-code", code = "4")));
    }

    /// A program left running in the background (an editor, say) holding the
    /// output open doesn't keep the command from ending.
    #[test]
    fn a_program_left_running_doesnt_hold_it_up() {
        let t = Instant::now();
        let f = wait(&start(0, "t".into(), false, vec![sh("echo started; sleep 5 &", &std::env::temp_dir())]));
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        assert_eq!(f.out, "started\n");
        assert_eq!(f.failures, 0);
    }

    /// Once per file: each run gets its own file in `{path}`, `{name}` and `{stem}`.
    #[test]
    fn once_for_each_file() {
        let dir = std::env::temp_dir().join(format!("duopane-each-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = ["a song.flac", "it's.flac"].iter().map(|n| dir.join(n)).collect();
        for f in &files {
            std::fs::write(f, "x").unwrap();
        }
        let cx = Context { path: files[0].clone(), dir: dir.clone(), other: dir.clone(), selected: files.clone() };
        let lines = command_lines("cp {path} {stem}.copy; echo {name}", true, &cx);
        assert_eq!(lines.len(), 2);
        let jobs = lines.into_iter().map(|(l, env)| Job { argv: vec!["sh".into(), "-c".into(), l], dir: dir.clone(), env }).collect();
        let f = wait(&start(0, "t".into(), false, jobs));
        assert_eq!(f.out, "a song.flac\nit's.flac\n");
        assert!(dir.join("a song.copy").exists() && dir.join("it's.copy").exists());
        // Once for all: {selected} has them all.
        let lines = command_lines("printf '%s|' {selected}", false, &cx);
        assert_eq!(lines.len(), 1);
        let out = Command::new("sh").arg("-c").arg(&lines[0].0).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{}|{}|", files[0].display(), files[1].display()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file name holding a placeholder and shell code must reach the command as
    /// one quoted word, whatever placeholders the command uses.
    #[test]
    fn file_names_cant_break_out_of_custom_commands() {
        let dir = std::env::temp_dir().join(format!("duopane-custom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["x{selected}$(touch PWNED)", "x{path}'$(touch PWNED)'", "{dir}{other}`touch PWNED`", "{name}{stem}$(touch PWNED).x"] {
            let path = dir.join(name);
            let cx = Context { path: path.clone(), dir: path.clone(), other: PathBuf::from("o"), selected: vec![path.clone()] };
            for (template, want) in [("printf %s {path}", path.display().to_string()), ("printf %s {selected}", path.display().to_string()), ("printf %s {dir}", path.display().to_string()), ("printf %s {name}", name.to_string())] {
                for each in [false, true] {
                    let cmd = &command_lines(template, each, &cx)[0].0;
                    let out = Command::new("sh").arg("-c").arg(cmd).current_dir(&dir).output().unwrap();
                    assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{cmd}");
                    assert!(!dir.join("PWNED").exists(), "{cmd} ran code from the file name");
                }
            }
        }
        assert_eq!(fill_placeholders("a {path} b {selected}{dir}", &[("{path}", "P".into()), ("{dir}", "D".into()), ("{selected}", "S".into())]), "a P b SD");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
