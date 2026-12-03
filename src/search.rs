//! Finding files by name (Ctrl+F / Alt+F7).
//!
//! Two sources run at once, and their results are merged:
//! - **plocate**, when installed: the system's file index, answered in a moment,
//!   but only as fresh as its last nightly update. Each result is checked on disk,
//!   so deleted files never show.
//! - **A live walk** of the folder being searched (the `ignore` crate's parallel
//!   walker, as in ripgrep and fd): slower, but it sees everything as it is now.
//!   When it finishes, plocate is stopped: the walk has seen it all.
//!
//! "Everywhere" uses plocate alone (walking the whole disk would take too long).
//!
//! A query is plain words: every word must appear in the name or the path below
//! the searched folder, in any order, with any case. A few filters, all starting
//! with a symbol so they never clash with names: `*.pdf` (mask), `>10mb` /
//! `<1kb` (size), `@today` `@yesterday` `@week` `@month` `@2025` `@2025-11` (date
//! modified), `@folders` / `@files`.
//!
//! Text in quotes is looked for inside files: `"quarterly budget"`, with
//! `-"draft"` for files without it and `/fn \w+/` for a regex. Case only matters
//! when the text has a capital letter. Every file must pass the cheap checks
//! (name, size, date) before it's opened; binary files are skipped as soon as a
//! zero byte shows, and reading stops at the first match. The searching is
//! ripgrep's own (`grep-searcher`), run in the walk's threads.

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Stop collecting after this many results (the count still says how many matched).
pub const MAX_HITS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Files,
    Folders,
}

/// A parsed search: words to find plus optional filters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// Lower-case words that must all appear in the path below the searched folder.
    pub words: Vec<String>,
    /// Lower-case masks (`*`, `?`) of which the name must match one.
    pub masks: Vec<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Modified within [from, to).
    pub from: Option<SystemTime>,
    pub to: Option<SystemTime>,
    pub kind: Option<Kind>,
    /// Text to look for inside files (or, with `not`, that mustn't be there).
    pub texts: Vec<TextPattern>,
    /// Words that look like filters but couldn't be read (shown to the user).
    pub unknown: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextPattern {
    pub pattern: String,
    pub regex: bool,
    pub not: bool,
}

impl TextPattern {
    fn matcher(&self) -> Result<grep_regex::RegexMatcher, String> {
        grep_regex::RegexMatcherBuilder::new()
            .case_smart(true)
            .fixed_strings(!self.regex)
            .build(&self.pattern)
            .map_err(|e| e.to_string())
    }
}

/// One piece of a query: a word, or text in quotes (or slashes) kept whole.
enum Token<'a> {
    Word(&'a str),
    Text(TextPattern),
}

/// Splits on spaces, except inside "quotes" and /slashes/. An unfinished quote
/// runs to the end, so a search can run while it's still being typed.
fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (not, body) = match rest.strip_prefix('-') {
            Some(b) if b.starts_with(['"', '/']) => (true, b),
            _ => (false, rest),
        };
        let quoted = body.strip_prefix('"').map(|b| (b, '"', false));
        let slashed = body.strip_prefix('/').filter(|b| b.contains('/')).map(|b| (b, '/', true));
        if let Some((b, close, regex)) = quoted.or(slashed) {
            let end = b.find(close).unwrap_or(b.len());
            if end > 0 {
                out.push(Token::Text(TextPattern { pattern: b[..end].to_string(), regex, not }));
            }
            rest = b[end..].strip_prefix(close).unwrap_or(&b[end..]);
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(Token::Word(&rest[..end]));
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    out
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let mut q = Query::default();
        for tok in tokens(text) {
            let tok = match tok {
                Token::Text(t) => {
                    match t.matcher() {
                        Ok(_) => q.texts.push(t),
                        Err(_) => q.unknown.push(format!("/{}/", t.pattern)),
                    }
                    continue;
                }
                Token::Word(w) => w,
            };
            let lower = tok.to_lowercase();
            if let Some(rest) = lower.strip_prefix('>') {
                match parse_size(rest.trim_start_matches('=')) {
                    Some(n) => q.min_size = Some(n),
                    None => q.unknown.push(tok.into()),
                }
            } else if let Some(rest) = lower.strip_prefix('<') {
                match parse_size(rest.trim_start_matches('=')) {
                    Some(n) => q.max_size = Some(n),
                    None => q.unknown.push(tok.into()),
                }
            } else if let Some(rest) = lower.strip_prefix('@') {
                match rest {
                    "folders" | "folder" | "dirs" => q.kind = Some(Kind::Folders),
                    "files" | "file" => q.kind = Some(Kind::Files),
                    _ => match parse_date(rest) {
                        Some((from, to)) => (q.from, q.to) = (Some(from), to),
                        None => q.unknown.push(tok.into()),
                    },
                }
            } else if lower.contains(['*', '?']) {
                q.masks.push(lower);
            } else {
                q.words.push(lower);
            }
        }
        q
    }

    /// True when there's nothing to look for at all.
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.masks.is_empty()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.from.is_none()
            && self.kind.is_none()
            && self.texts.is_empty()
    }

    /// Whether it looks inside files.
    pub fn has_text(&self) -> bool {
        !self.texts.is_empty()
    }

    /// Whether the name and path match (before looking at size or date).
    /// `rel` is the lower-case path below the searched folder, `name` its last part.
    fn text_matches(&self, rel: &str, name: &str) -> bool {
        self.words.iter().all(|w| rel.contains(w.as_str()))
            && (self.masks.is_empty() || self.masks.iter().any(|m| crate::pane::glob_str(m, name)))
    }

    /// Whether size, date and kind match.
    fn meta_matches(&self, is_dir: bool, size: u64, modified: Option<SystemTime>) -> bool {
        match self.kind {
            Some(Kind::Files) if is_dir => return false,
            Some(Kind::Folders) if !is_dir => return false,
            _ => {}
        }
        // Sizes only mean something for files.
        if (self.min_size.is_some() || self.max_size.is_some()) && is_dir {
            return false;
        }
        if self.min_size.is_some_and(|m| size < m) || self.max_size.is_some_and(|m| size > m) {
            return false;
        }
        if let Some(from) = self.from {
            match modified {
                Some(t) if t >= from && self.to.is_none_or(|to| t < to) => {}
                _ => return false,
            }
        }
        true
    }

    /// How good a match is: words in the name count most, near the start best;
    /// shallow paths beat deep ones.
    fn score(&self, rel: &str, name: &str) -> i32 {
        let mut s = 0;
        for w in &self.words {
            if let Some(i) = name.find(w.as_str()) {
                s += 10;
                if i == 0 {
                    s += 10;
                } else if !name.as_bytes()[i - 1].is_ascii_alphanumeric() {
                    s += 5; // starts a word: "holiday" in "2026 holiday.jpg"
                }
            } else if rel.contains(w.as_str()) {
                s += 2;
            }
        }
        if !self.words.is_empty() && name == self.words.join(" ") {
            s += 50;
        }
        s - rel.matches('/').count() as i32
    }
}

/// "10mb" -> 10 485 760. Units: b, k/kb, m/mb, g/gb, t/tb (1024-based); a bare number is bytes.
fn parse_size(s: &str) -> Option<u64> {
    let split = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: f64 = num.parse().ok()?;
    let mul: u64 = match unit {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    Some((n * mul as f64) as u64)
}

/// "today", "week", "2025", "2025-11"… -> modified from (and before, when bounded).
fn parse_date(s: &str) -> Option<(SystemTime, Option<SystemTime>)> {
    use chrono::{Datelike, Local, NaiveDate, TimeZone};
    let local = |d: NaiveDate| -> Option<SystemTime> {
        Local.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest().map(SystemTime::from)
    };
    let today = Local::now().date_naive();
    let day = Duration::from_secs(86_400);
    Some(match s {
        "today" => (local(today)?, None),
        "yesterday" => (local(today.pred_opt()?)?, Some(local(today)?)),
        "week" => (SystemTime::now() - 7 * day, None),
        "month" => (SystemTime::now() - 30 * day, None),
        "year" => (SystemTime::now() - 365 * day, None),
        _ => {
            let mut parts = s.splitn(2, '-');
            let y: i32 = parts.next()?.parse().ok().filter(|y| (1970..=2200).contains(y))?;
            match parts.next() {
                None => (local(NaiveDate::from_ymd_opt(y, 1, 1)?)?, Some(local(NaiveDate::from_ymd_opt(y + 1, 1, 1)?)?)),
                Some(m) => {
                    let m: u32 = m.parse().ok().filter(|m| (1..=12).contains(m))?;
                    let start = NaiveDate::from_ymd_opt(y, m, 1)?;
                    let next = if m == 12 { NaiveDate::from_ymd_opt(y + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(y, m + 1, 1)? };
                    debug_assert!(next.year() >= start.year());
                    (local(start)?, Some(local(next)?))
                }
            }
        }
    })
}

/// One file or folder found.
#[derive(Clone, Debug)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub score: i32,
    /// For text inside files: the first line where it was found.
    pub line: Option<FoundLine>,
}

/// A line where the text was found, shortened round the match when long.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundLine {
    /// Counted from 1.
    pub number: u64,
    pub text: String,
    /// Where the match is in `text` (bytes).
    pub mark: std::ops::Range<usize>,
}

enum Msg {
    Hit(Hit),
    WalkDone,
    LocateDone,
}

/// A search under way. Dropping it stops it.
pub struct Search {
    pub root: PathBuf,
    rx: mpsc::Receiver<Msg>,
    cancel: Arc<AtomicBool>,
    locate: Arc<Mutex<Option<Child>>>,
    seen: HashSet<PathBuf>,
    /// The results so far, best first.
    pub hits: Vec<Hit>,
    /// How many matched in all (may exceed `hits` when capped).
    pub found: usize,
    /// Files and folders the walk has looked at.
    pub looked_at: Arc<AtomicU64>,
    pub walking: bool,
    pub locating: bool,
    /// Text inside files was asked for Everywhere, which isn't done (it would
    /// read the whole disk).
    pub text_everywhere: bool,
}

impl Search {
    /// Starts searching `root` for `q`. `everywhere` searches the whole index
    /// instead (plocate only). Hidden files are skipped unless `hidden`.
    pub fn start(q: Query, root: PathBuf, everywhere: bool, hidden: bool) -> Search {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let looked_at = Arc::new(AtomicU64::new(0));
        let locate = Arc::new(Mutex::new(None));
        let q = Arc::new(q);
        let text_everywhere = everywhere && q.has_text();
        let walking = !everywhere;
        // plocate needs something to look for in the path itself; for text
        // inside files every file is read anyway, which the walk does.
        let locating = has_plocate() && !q.has_text() && !text_everywhere && (!q.words.is_empty() || !q.masks.is_empty());
        if walking {
            let (tx, cancel, looked_at, q, root) = (tx.clone(), cancel.clone(), looked_at.clone(), q.clone(), root.clone());
            std::thread::spawn(move || {
                walk(&q, &root, hidden, &tx, &cancel, &looked_at);
                let _ = tx.send(Msg::WalkDone);
            });
        }
        if locating {
            let (tx, cancel, locate, q, root) = (tx.clone(), cancel.clone(), locate.clone(), q.clone(), root.clone());
            std::thread::spawn(move || {
                run_plocate(&q, &root, hidden, &tx, &cancel, &locate);
                let _ = tx.send(Msg::LocateDone);
            });
        }
        Search { root, rx, cancel, locate, seen: HashSet::new(), hits: Vec::new(), found: 0, looked_at, walking, locating, text_everywhere }
    }

    /// Takes in new results. Returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                Msg::Hit(h) => {
                    if self.seen.insert(h.path.clone()) {
                        self.found += 1;
                        if self.hits.len() < MAX_HITS {
                            self.hits.push(h);
                        }
                    }
                }
                Msg::WalkDone => {
                    self.walking = false;
                    // The walk saw everything under the folder: the index can't add more.
                    self.stop_locate();
                }
                Msg::LocateDone => self.locating = false,
            }
        }
        if changed {
            // Equal scores: the shorter (closer to what was typed) first, then by name.
            self.hits.sort_by(|a, b| {
                b.score.cmp(&a.score).then_with(|| a.path.as_os_str().len().cmp(&b.path.as_os_str().len())).then_with(|| a.path.cmp(&b.path))
            });
        }
        changed
    }

    pub fn running(&self) -> bool {
        self.walking || self.locating
    }

    fn stop_locate(&mut self) {
        if let Ok(mut c) = self.locate.lock() {
            if let Some(mut child) = c.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        self.locating = false;
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.stop_locate();
    }
}

/// Checks one path's name, size and date; the text inside comes after (see
/// `TextCheck`). `rel` is relative to the root.
fn candidate(q: &Query, path: &Path, rel: &Path) -> Option<Hit> {
    let rel_s = rel.to_string_lossy().to_lowercase();
    let name = rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !q.text_matches(&rel_s, &name) {
        return None;
    }
    let m = std::fs::symlink_metadata(path).ok()?; // gone since indexed
    let (is_dir, size, modified) = (m.is_dir(), if m.is_dir() { 0 } else { m.len() }, m.modified().ok());
    // Only plain files have text to look in (not folders, links or devices).
    if !q.meta_matches(is_dir, size, modified) || (q.has_text() && !m.file_type().is_file()) {
        return None;
    }
    let score = q.score(&rel_s, &name);
    Some(Hit { path: path.to_path_buf(), is_dir, size, modified, score, line: None })
}

/// Looks for the query's text inside files. One per walking thread.
struct TextCheck {
    matchers: Vec<(grep_regex::RegexMatcher, bool)>,
    searcher: grep_searcher::Searcher,
}

impl TextCheck {
    fn new(q: &Query) -> TextCheck {
        let matchers = q.texts.iter().filter_map(|t| Some((t.matcher().ok()?, t.not))).collect();
        let searcher = grep_searcher::SearcherBuilder::new()
            .binary_detection(grep_searcher::BinaryDetection::quit(0))
            .line_number(true)
            .build();
        TextCheck { matchers, searcher }
    }

    /// None when the file doesn't qualify (or is binary, or can't be read);
    /// otherwise the first line found, if any text was asked for (not only "not").
    fn check(&mut self, path: &Path) -> Option<Option<FoundLine>> {
        use grep_matcher::Matcher;
        let mut first = None;
        // PDFs and Office files: their text, read once for all the patterns.
        let doc = if crate::docs::is_document(path) { Some(crate::docs::text(path)?) } else { None };
        for (m, not) in &self.matchers {
            let mut sink = FirstMatch::default();
            match &doc {
                Some(t) => self.searcher.search_slice(m, t.as_bytes(), &mut sink).ok()?,
                None => self.searcher.search_path(m, path, &mut sink).ok()?,
            }
            if sink.binary || sink.line.is_some() == *not {
                return None;
            }
            if let (None, Some((number, text))) = (&first, sink.line) {
                let text = text.trim_end_matches(['\n', '\r']).to_string();
                let mark = m.find(text.as_bytes()).ok().flatten().map_or(0..0, |x| x.start()..x.end());
                first = Some(excerpt(number, &text, mark));
            }
        }
        Some(first)
    }
}

/// Stops at the first match; notes binary files (a zero byte).
#[derive(Default)]
struct FirstMatch {
    line: Option<(u64, String)>,
    binary: bool,
}

impl grep_searcher::Sink for FirstMatch {
    type Error = std::io::Error;

    fn matched(&mut self, _: &grep_searcher::Searcher, m: &grep_searcher::SinkMatch<'_>) -> Result<bool, Self::Error> {
        self.line = Some((m.line_number().unwrap_or(0), String::from_utf8_lossy(m.bytes()).into_owned()));
        Ok(false)
    }

    fn binary_data(&mut self, _: &grep_searcher::Searcher, _: u64) -> Result<bool, Self::Error> {
        self.binary = true;
        Ok(false)
    }
}

/// The part of a long line round the match, without leading spaces.
fn excerpt(number: u64, line: &str, mark: std::ops::Range<usize>) -> FoundLine {
    const BEFORE: usize = 60;
    const MAX: usize = 240;
    let indent = line.len() - line.trim_start().len();
    let mut start = indent.min(mark.start);
    if mark.start > start + BEFORE {
        start = mark.start - BEFORE;
    }
    while !line.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = line.len().min(start + MAX).max(mark.end);
    while !line.is_char_boundary(end) {
        end += 1;
    }
    let text = format!("{}{}", if start > indent { "…" } else { "" }, &line[start..end]);
    let shift = text.len() - (end - start);
    FoundLine { number, mark: mark.start - start + shift..mark.end - start + shift, text }
}

/// Folders a whole-disk walk should never go into.
fn is_system_dir(p: &Path) -> bool {
    ["/proc", "/sys", "/dev", "/run"].iter().any(|s| p == Path::new(s))
}

fn walk(q: &Query, root: &Path, hidden: bool, tx: &mpsc::Sender<Msg>, cancel: &AtomicBool, looked_at: &AtomicU64) {
    let text = q.has_text();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(!hidden)
        .ignore(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .parents(false)
        .follow_links(false)
        // Git's own files would only repeat what's in the working copy.
        .filter_entry(move |e| !is_system_dir(e.path()) && !(text && e.file_name() == ".git"))
        .build_parallel();
    walker.run(|| {
        let mut check = text.then(|| TextCheck::new(q));
        Box::new(move |entry| {
            if cancel.load(Ordering::Relaxed) {
                return ignore::WalkState::Quit;
            }
            let Ok(e) = entry else { return ignore::WalkState::Continue };
            if e.depth() == 0 {
                return ignore::WalkState::Continue;
            }
            looked_at.fetch_add(1, Ordering::Relaxed);
            let rel = e.path().strip_prefix(root).unwrap_or(e.path());
            if let Some(mut hit) = candidate(q, e.path(), rel) {
                if let Some(check) = &mut check {
                    match check.check(e.path()) {
                        Some(line) => hit.line = line,
                        None => return ignore::WalkState::Continue,
                    }
                }
                let _ = tx.send(Msg::Hit(hit));
            }
            ignore::WalkState::Continue
        })
    });
}

fn has_plocate() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| crate::lister_load::have("plocate"))
}

/// When plocate's index was last updated, if it can be told.
pub fn index_age() -> Option<Duration> {
    if !has_plocate() {
        return None;
    }
    let m = std::fs::metadata("/var/lib/plocate/plocate.db").ok()?;
    m.modified().ok()?.elapsed().ok()
}

fn run_plocate(q: &Query, root: &Path, hidden: bool, tx: &mpsc::Sender<Msg>, cancel: &AtomicBool, slot: &Mutex<Option<Child>>) {
    // plocate wants every pattern to match the full path; a mask goes in as a glob.
    let mut cmd = Command::new("plocate");
    // "--": a word starting with "-" is something to look for, not an option.
    cmd.args(["-i", "-0", "--"]).args(&q.words).args(&q.masks).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return };
    let Some(out) = child.stdout.take() else { return };
    if let Ok(mut s) = slot.lock() {
        *s = Some(child);
    }
    for item in BufReader::new(out).split(0) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(bytes) = item else { break };
        #[cfg(unix)]
        let path = PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes));
        #[cfg(not(unix))]
        let path = PathBuf::from(String::from_utf8_lossy(&bytes).into_owned());
        let Ok(rel) = path.strip_prefix(root) else { continue };
        if rel.as_os_str().is_empty() || (!hidden && rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))) {
            continue;
        }
        if let Some(hit) = candidate(q, &path, rel) {
            let _ = tx.send(Msg::Hit(hit));
        }
    }
    if let Ok(mut s) = slot.lock() {
        if let Some(mut child) = s.take() {
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        let q = Query::parse("Holiday JPG *.Png >1.5mb <2g @folders @bogus");
        assert_eq!(q.words, ["holiday", "jpg"]);
        assert_eq!(q.masks, ["*.png"]);
        assert_eq!(q.min_size, Some(1_572_864));
        assert_eq!(q.max_size, Some(2 << 30));
        assert_eq!(q.kind, Some(Kind::Folders));
        assert_eq!(q.unknown, ["@bogus"]);
        assert!(Query::parse("  ").is_empty());
        assert_eq!(Query::parse("2025 taxes").words, ["2025", "taxes"], "plain numbers are words");
        let y = Query::parse("@2025");
        assert!(y.from.is_some() && y.to.is_some() && y.words.is_empty());
        assert!(Query::parse("@2025-13").unknown.len() == 1);
    }

    #[test]
    fn text_in_quotes() {
        let q = Query::parse(r#"*.md report "quarterly budget" -"draft" /fn \w+/ "unfinished"#);
        assert_eq!(q.words, ["report"]);
        assert_eq!(q.masks, ["*.md"]);
        let t = |p: &str, regex, not| TextPattern { pattern: p.into(), regex, not };
        assert_eq!(q.texts, [t("quarterly budget", false, false), t("draft", false, true), t(r"fn \w+", true, false), t("unfinished", false, false)]);
        assert!(Query::parse(r#""""#).is_empty(), "empty quotes are nothing");
        assert_eq!(Query::parse("/home").words, ["/home"], "a slash without a closing one is a word");
        assert_eq!(Query::parse("/a(/").unknown, ["/a(/"], "a broken regex is pointed out");
        let e = excerpt(7, "        let total = budget;", 20..26);
        assert_eq!((e.text.as_str(), &e.text[e.mark.clone()]), ("let total = budget;", "budget"));
        let long = format!("{}needle{}", "x".repeat(500), "y".repeat(500));
        let e = excerpt(1, &long, 500..506);
        assert!(e.text.starts_with('…') && e.text.len() < 300);
        assert_eq!(&e.text[e.mark.clone()], "needle");
    }

    #[test]
    fn matching_and_ranking() {
        let q = Query::parse("holiday jpg");
        assert!(q.text_matches("pictures/holiday 2026/img_4411.jpg", "img_4411.jpg"));
        assert!(!q.text_matches("pictures/img_4411.jpg", "img_4411.jpg"));
        let in_name = q.score("pics/holiday.jpg", "holiday.jpg");
        let in_path = q.score("holiday/img.jpg", "img.jpg");
        assert!(in_name > in_path);
        let m = Query::parse("*.pdf invoice");
        assert!(m.text_matches("downloads/invoice inv-0042.pdf", "invoice inv-0042.pdf"));
        assert!(!m.text_matches("downloads/invoice.txt", "invoice.txt"));
        let big = Query::parse(">1kb");
        assert!(big.meta_matches(false, 5000, None) && !big.meta_matches(false, 10, None) && !big.meta_matches(true, 0, None));
    }

    #[test]
    fn walks_a_folder() {
        let base = std::env::temp_dir().join(format!("duopane-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Pictures/Holiday 2026")).unwrap();
        std::fs::create_dir_all(base.join(".hidden")).unwrap();
        std::fs::write(base.join("Pictures/Holiday 2026/IMG_1.jpg"), vec![0u8; 3000]).unwrap();
        std::fs::write(base.join("Pictures/holiday.jpg"), b"x").unwrap();
        std::fs::write(base.join("Pictures/notes.txt"), b"x").unwrap();
        std::fs::write(base.join(".hidden/holiday.jpg"), b"x").unwrap();
        let run = |text: &str, hidden: bool| {
            let mut s = Search::start(Query::parse(text), base.clone(), false, hidden);
            let t = std::time::Instant::now();
            while s.walking {
                s.poll();
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
            s.poll();
            s.hits.iter().map(|h| h.path.strip_prefix(&base).unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        // Best first: the word in the name beats the word only in the folder.
        assert_eq!(run("holiday jpg", false), ["Pictures/holiday.jpg", "Pictures/Holiday 2026/IMG_1.jpg"]);
        assert_eq!(run("holiday jpg", true).len(), 3, "hidden files when asked for");
        assert_eq!(run("holiday @folders", false), ["Pictures/Holiday 2026"]);
        assert_eq!(run(">1kb", false), ["Pictures/Holiday 2026/IMG_1.jpg"]);
        assert_eq!(run("*.txt", false), ["Pictures/notes.txt"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn finds_text_inside_files() {
        let base = std::env::temp_dir().join(format!("duopane-search-text-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("notes/.git")).unwrap();
        let w = |p: &str, b: &[u8]| std::fs::write(base.join(p), b).unwrap();
        w("notes/budget.md", b"# Plans\n\n    The Quarterly Budget is due.\n");
        w("notes/draft.md", b"quarterly budget (draft)\n");
        w("notes/other.txt", b"nothing here\n");
        w("notes/picture.bin", b"\x89PNG\x00\x00quarterly budget");
        w("notes/.git/COMMIT", b"quarterly budget");
        // UTF-16 with a byte-order mark, as Windows Notepad saves it.
        let mut utf16 = vec![0xff, 0xfe];
        utf16.extend("old quarterly budget\n".encode_utf16().flat_map(u16::to_le_bytes));
        w("notes/windows.txt", &utf16);
        let run = |text: &str| {
            let mut s = Search::start(Query::parse(text), base.clone(), false, true);
            let t = std::time::Instant::now();
            while s.walking {
                s.poll();
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
            s.poll();
            let mut v: Vec<(String, Option<FoundLine>)> =
                s.hits.iter().map(|h| (h.path.strip_prefix(&base).unwrap().to_string_lossy().into_owned(), h.line.clone())).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let names = |v: Vec<(String, Option<FoundLine>)>| v.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        // Any case; binary files and Git's own files left out; UTF-16 read.
        assert_eq!(names(run(r#""quarterly budget""#)), ["notes/budget.md", "notes/draft.md", "notes/windows.txt"]);
        // A capital letter makes case matter.
        assert_eq!(names(run(r#""Quarterly Budget""#)), ["notes/budget.md"]);
        assert_eq!(names(run(r#""quarterly budget" -"draft""#)), ["notes/budget.md", "notes/windows.txt"]);
        assert_eq!(names(run(r#"*.md /budget \(\w+\)/"#)), ["notes/draft.md"]);
        assert_eq!(names(run(r#"-"budget""#)), ["notes/other.txt"], "binary files don't count as lacking it");
        // The line it's on, for showing under the name.
        let hit = run(r#"budget.md "budget""#).remove(0).1.unwrap();
        assert_eq!((hit.number, hit.text.as_str(), &hit.text[hit.mark.clone()]), (3, "The Quarterly Budget is due.", "Budget"));
        // Not Everywhere: that would read the whole disk.
        let s = Search::start(Query::parse(r#""budget""#), PathBuf::from("/"), true, false);
        assert!(s.text_everywhere && !s.running());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn finds_text_inside_documents() {
        let base = std::env::temp_dir().join(format!("duopane-search-docs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        crate::docs::tests::office_file(&base.join("report.docx"), &[(
            "word/document.xml",
            "<w:document><w:body><w:p><w:r><w:t>Summary</w:t></w:r></w:p><w:p><w:r><w:t>The harbour budget grew.</w:t></w:r></w:p></w:body></w:document>",
        )]);
        crate::docs::tests::office_file(&base.join("other.odt"), &[("content.xml", "<text:p>nothing here</text:p>")]);
        let pdf = crate::lister_load::have("pdftotext");
        if pdf {
            std::fs::write(base.join("minutes.pdf"), crate::pdf_find::tests::test_pdf(&["Harbour budget approved"])).unwrap();
        }
        let mut s = Search::start(Query::parse(r#""harbour budget""#), base.clone(), false, true);
        let t = std::time::Instant::now();
        while s.walking {
            s.poll();
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        s.poll();
        let mut hits: Vec<(String, u64, String)> = s
            .hits
            .iter()
            .map(|h| {
                let l = h.line.clone().unwrap();
                (h.path.file_name().unwrap().to_string_lossy().into_owned(), l.number, l.text)
            })
            .collect();
        hits.sort();
        let mut want = vec![("report.docx".to_string(), 2, "The harbour budget grew.".to_string())];
        if pdf {
            want.insert(0, ("minutes.pdf".to_string(), 1, "Harbour budget approved".to_string()));
        }
        assert_eq!(hits, want);
        let _ = std::fs::remove_dir_all(&base);
    }
}
