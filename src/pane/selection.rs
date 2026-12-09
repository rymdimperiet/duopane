//! The cursor, scrolling, selecting (by hand, by mask, by type), the filter, quick find, and comparing the panes.

use super::*;

impl Pane {
    pub(super) fn clamp_cursor(&mut self) {
        if self.entries.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.entries.len() {
            self.cursor = self.entries.len() - 1;
        }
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
}

/// Whether a name passes the Ctrl+S filter: it contains the text (ignoring case),
/// or matches it as a mask when it has * or ?. ".." always does.
pub(super) fn filter_matches(filter: &str, name: &str) -> bool {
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
pub(super) fn glob(p: &[char], s: &[char]) -> bool {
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
