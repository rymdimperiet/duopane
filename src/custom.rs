//! Running the user's own commands (`custom_commands` in the settings file).
//!
//! A command runs through `sh` on a thread of its own, once for all the
//! selected files or once for each. What it prints is kept, so a failure can
//! be told and the output shown; the panes are read again when it ends, so
//! files it made or changed show up. With `terminal` it runs in a terminal
//! window instead (for commands that ask questions).
//!
//! A command can also ask things of its own before it runs (`{check:…}`,
//! `{choose:…}`, `{text:…}`, see `Ask`): Duopane then shows a small dialog
//! built from them, and remembers the answers for next time.

use crate::i18n::tr;
use std::collections::BTreeMap;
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

/// A question a command asks before it runs, written into the command itself:
/// `{check:Label:-x}` adds `-x` when ticked, `{choose:Label:A|B=-b}` adds the
/// part after `=` of the one picked (or the choice itself), and
/// `{text:Label:default:-f}` adds the typed text, quoted, after `-f` (nothing
/// at all when it's left empty and there is a `-f`).
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Check { label: String, add: String },
    Choose { label: String, choices: Vec<(String, String)> },
    Text { label: String, default: String, flag: String },
}

impl Ask {
    pub fn label(&self) -> &str {
        match self {
            Ask::Check { label, .. } | Ask::Choose { label, .. } | Ask::Text { label, .. } => label,
        }
    }

    /// The answer when there is none remembered: unticked, the first choice,
    /// the default text.
    pub fn first_answer(&self) -> String {
        match self {
            Ask::Check { .. } => String::new(),
            Ask::Choose { choices, .. } => choices.first().map(|c| c.0.clone()).unwrap_or_default(),
            Ask::Text { default, .. } => default.clone(),
        }
    }

    /// A remembered answer, if it still fits (the choice may have been renamed).
    pub fn take_answer(&self, remembered: Option<&String>) -> String {
        match (self, remembered) {
            (Ask::Choose { choices, .. }, Some(a)) if !choices.iter().any(|c| c.0 == *a) => self.first_answer(),
            (_, Some(a)) => a.clone(),
            (_, None) => self.first_answer(),
        }
    }

    /// What goes on the command line for an answer. Only typed text is
    /// quoted: the rest was written by whoever wrote the command, and may hold
    /// placeholders of its own (`{check:Keep:-o {stem}.pdf}`), which `expand`
    /// fills. Typed text is never expanded: it could hold `{path}` too.
    fn fill(&self, answer: &str, expand: impl Fn(&str) -> String) -> String {
        match self {
            Ask::Check { add, .. } => if answer.is_empty() { String::new() } else { expand(add) },
            Ask::Choose { choices, .. } => choices.iter().find(|c| c.0 == answer).or(choices.first()).map(|c| expand(&c.1)).unwrap_or_default(),
            Ask::Text { flag, .. } if flag.is_empty() => shell_quote(answer),
            Ask::Text { .. } if answer.is_empty() => String::new(),
            Ask::Text { flag, .. } => format!("{} {}", expand(flag), shell_quote(answer)),
        }
    }
}

/// The questions in a command, each with the exact text it was written as.
/// A label used twice is one question. Ones that don't read are given as
/// `Err` (shown in the command editor) and left in the command as they are.
pub fn questions(run: &str) -> Vec<(&str, Result<Ask, ()>)> {
    let mut out = Vec::new();
    let mut rest = run;
    while let Some(start) = rest.find('{') {
        let at = &rest[start..];
        // The matching brace: the text added may hold placeholders.
        let mut depth = 0;
        let end = at.char_indices().find(|&(_, c)| {
            depth += match c { '{' => 1, '}' => -1, _ => 0 };
            depth == 0
        });
        let Some((end, _)) = end else {
            rest = &at[1..];
            continue;
        };
        let whole = &at[..=end];
        let inner = &whole[1..whole.len() - 1];
        let ask = match inner.split_once(':') {
            Some(("check", r)) => Some(match r.split_once(':') {
                Some((l, add)) if !l.trim().is_empty() && !add.trim().is_empty() => Ok(Ask::Check { label: l.trim().into(), add: add.trim().into() }),
                _ => Err(()),
            }),
            Some(("choose", r)) => Some(match r.split_once(':') {
                Some((l, list)) if !l.trim().is_empty() && !list.trim().is_empty() => {
                    let choices = list.split('|').map(|c| match c.split_once('=') {
                        Some((shown, add)) => (shown.trim().to_string(), add.trim().to_string()),
                        None => (c.trim().to_string(), c.trim().to_string()),
                    });
                    Ok(Ask::Choose { label: l.trim().into(), choices: choices.collect() })
                }
                _ => Err(()),
            }),
            Some(("text", r)) => {
                let mut parts = r.splitn(3, ':');
                let label = parts.next().unwrap_or_default().trim();
                let default = parts.next().unwrap_or_default().to_string();
                let flag = parts.next().unwrap_or_default().trim().to_string();
                Some(if label.is_empty() { Err(()) } else { Ok(Ask::Text { label: label.into(), default, flag }) })
            }
            _ => None,
        };
        match ask {
            Some(a) => {
                out.push((whole, a));
                rest = &at[end + 1..];
            }
            None => rest = &at[1..],
        }
    }
    out
}

/// The questions to show, one per label, in the order they're written.
pub fn distinct_questions(run: &str) -> Vec<Ask> {
    let mut out: Vec<Ask> = Vec::new();
    for (_, a) in questions(run) {
        match a {
            Ok(a) if !out.iter().any(|o| o.label() == a.label()) => out.push(a),
            _ => {}
        }
    }
    out
}

/// A command line as shown to read: lines continued with `\` joined, and
/// runs of spaces made one (but not inside quotes, where they're part of a name).
pub fn display_line(line: &str) -> String {
    let joined = line.replace("\\\n", " ");
    let mut out = String::with_capacity(joined.len());
    let mut quoted = false;
    for c in joined.chars() {
        // `\'` outside quotes is a quote character, as `shell_quote` writes one.
        if c == '\'' && (quoted || !out.ends_with('\\')) {
            quoted = !quoted;
        }
        if !quoted && c.is_whitespace() && c != '\n' {
            if !out.ends_with(' ') && !out.ends_with('\n') {
                out.push(' ');
            }
            continue;
        }
        if c == '\n' && out.ends_with(' ') {
            out.pop();
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Where a command runs and what it's given.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The item under the cursor.
    pub path: PathBuf,
    pub dir: PathBuf,
    pub other: PathBuf,
    pub selected: Vec<PathBuf>,
}

/// The shell command lines for a command: one, or with `each` one per file
/// (then `{path}`, `{name}`, `{stem}` and `{selected}` are that file).
/// `answers` holds the answers to its questions, by label.
pub fn command_lines(run: &str, each: bool, cx: &Context, answers: &BTreeMap<String, String>) -> Vec<(String, Vec<(&'static str, String)>)> {
    let asked: Vec<(&str, Ask)> = questions(run).into_iter().filter_map(|(whole, a)| a.ok().map(|a| (whole, a))).collect();
    let line = |path: &std::path::Path, selected: &[PathBuf]| {
        let s = |p: &std::path::Path| p.display().to_string();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let all = selected.iter().map(|p| shell_quote(&s(p))).collect::<Vec<_>>().join(" ");
        let mut values: Vec<(&str, String)> = vec![
            ("{path}", shell_quote(&s(path))),
            ("{dir}", shell_quote(&s(&cx.dir))),
            ("{other}", shell_quote(&s(&cx.other))),
            ("{selected}", all),
            ("{name}", shell_quote(&name)),
            ("{stem}", shell_quote(&stem)),
        ];
        let expand = |t: &str| fill_placeholders(t, &values);
        let filled: Vec<(&str, String)> = asked.iter().map(|(whole, a)| (*whole, a.fill(&a.take_answer(answers.get(a.label())), expand))).collect();
        values.extend(filled);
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
        let lines = command_lines("cp {path} {stem}.copy; echo {name}", true, &cx, &BTreeMap::new());
        assert_eq!(lines.len(), 2);
        let jobs = lines.into_iter().map(|(l, env)| Job { argv: vec!["sh".into(), "-c".into(), l], dir: dir.clone(), env }).collect();
        let f = wait(&start(0, "t".into(), false, jobs));
        assert_eq!(f.out, "a song.flac\nit's.flac\n");
        assert!(dir.join("a song.copy").exists() && dir.join("it's.copy").exists());
        // Once for all: {selected} has them all.
        let lines = command_lines("printf '%s|' {selected}", false, &cx, &BTreeMap::new());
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
                    let cmd = &command_lines(template, each, &cx, &BTreeMap::new())[0].0;
                    let out = Command::new("sh").arg("-c").arg(cmd).current_dir(&dir).output().unwrap();
                    assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{cmd}");
                    assert!(!dir.join("PWNED").exists(), "{cmd} ran code from the file name");
                }
            }
        }
        assert_eq!(fill_placeholders("a {path} b {selected}{dir}", &[("{path}", "P".into()), ("{dir}", "D".into()), ("{selected}", "S".into())]), "a P b SD");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The questions a command asks, read from what it says, as a
    /// large-format print command would use them.
    #[test]
    fn reading_questions() {
        let run = "somprint.sh {choose:Paper:Sheet=|Short side across=-P|Roll=-R} {check:Photo black:-k} {text:More colour %::-s} \
                   awk '{print $1}' {choose:Broken} {check:Photo black:-k} ${HOME} {text:Copies:1} {path}";
        let q = distinct_questions(run);
        assert_eq!(q.len(), 4, "{q:?}");
        assert_eq!(q[0], Ask::Choose { label: "Paper".into(), choices: vec![("Sheet".into(), "".into()), ("Short side across".into(), "-P".into()), ("Roll".into(), "-R".into())] });
        assert_eq!(q[1], Ask::Check { label: "Photo black".into(), add: "-k".into() });
        assert_eq!(q[2], Ask::Text { label: "More colour %".into(), default: "".into(), flag: "-s".into() });
        assert_eq!(q[3], Ask::Text { label: "Copies".into(), default: "1".into(), flag: "".into() });
        let broken: Vec<&str> = questions(run).into_iter().filter(|(_, a)| a.is_err()).map(|(t, _)| t).collect();
        assert_eq!(broken, ["{choose:Broken}"]);
        // A brace that's never closed doesn't hide the questions after it.
        assert_eq!(distinct_questions("echo { {check:A:-a}").len(), 1);
        // Remembered answers that no longer fit give way to the first choice.
        assert_eq!(q[0].take_answer(Some(&"Roll".to_string())), "Roll");
        assert_eq!(q[0].take_answer(Some(&"Gone".to_string())), "Sheet");
        assert_eq!(q[3].take_answer(None), "1");
        // Shown to read: continued lines joined, spaces in names kept.
        let shown = display_line("somprint.sh \\\n   \\\n  -P   \\\n  '  NY  it'\\''s  .jpg'");
        assert_eq!(shown, "somprint.sh -P '  NY  it'\\''s  .jpg'");
    }

    /// Answers become the command line; typed text is quoted, so it can't run
    /// code or bring in placeholders, while what the command's author wrote
    /// may use them.
    #[test]
    fn answers_fill_the_command() {
        let dir = std::env::temp_dir().join(format!("duopane-ask-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("poster.jpg");
        let cx = Context { path: file.clone(), dir: dir.clone(), other: dir.clone(), selected: vec![file.clone()] };
        let run = "printf '[%s]' {choose:Paper:Sheet=|Roll=-R} {check:Photo black:-k} {check:Copy:-o {stem}.tif} {text:More %::-s} {text:Note:hi} {path}";
        let answers = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
        let out = |a: &BTreeMap<String, String>| {
            let line = &command_lines(run, true, &cx, a)[0].0;
            let o = Command::new("sh").arg("-c").arg(line).current_dir(&dir).output().unwrap();
            String::from_utf8_lossy(&o.stdout).into_owned()
        };
        let p = file.display();
        assert_eq!(out(&BTreeMap::new()), format!("[hi][{p}]"), "nothing remembered: the first choice, unticked, defaults");
        assert_eq!(out(&answers(&[("Paper", "Roll"), ("Photo black", "1"), ("Copy", "1"), ("More %", "10"), ("Note", "")])), format!("[-R][-k][-o][poster.tif][-s][10][][{p}]"));
        let evil = "x' {path} $(touch PWNED) `touch PWNED`";
        assert_eq!(out(&answers(&[("Note", evil), ("More %", "{path}")])), format!("[-s][{{path}}][{evil}][{p}]"));
        assert!(!dir.join("PWNED").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
