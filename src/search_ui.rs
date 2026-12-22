//! The "Find files" dialog (Ctrl+F / Alt+F7): type words, results appear as
//! they're found. Enter goes to the file; Ctrl+Enter shows all results in the
//! pane ("feed to listbox"); F3 shows the selected one in a viewer window of
//! its own while the search goes on. The searching itself is in `search.rs`.

use crate::pane::{human_size, ResultSet};
use crate::search::{Query, Search};
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, FontId, Key, Modifiers, Sense};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Wait this long after the last key before searching (typing restarts it).
const TYPING_PAUSE: Duration = Duration::from_millis(150);

pub enum SearchOutcome {
    /// Show this file in its folder.
    Jump(PathBuf),
    /// Show the file in its folder and open it in the viewer at this line (from 0),
    /// with this text marked.
    View(PathBuf, usize, String),
    /// Show all results in the pane.
    Feed(ResultSet),
    /// F3: show this file in a viewer window of its own, at the line where the
    /// text was found if any, and keep searching. N/P there go through `results`.
    Peek { path: PathBuf, found: Option<(usize, String)>, root: PathBuf, results: Vec<PathBuf> },
    Close,
}

/// Where to search.
struct Scope {
    label: String,
    root: PathBuf,
    everywhere: bool,
}

pub struct SearchDialog {
    pub text: String,
    scopes: Vec<Scope>,
    scope: usize,
    search: Option<Search>,
    /// Set when the text changed and the search hasn't caught up yet.
    edited: Option<Instant>,
    selected: usize,
    scroll_to_selected: bool,
    /// The focused button (see [`BUTTONS`]), when the keyboard is down in the
    /// button row rather than in the results.
    button: Option<usize>,
    hidden: bool,
    first: bool,
}

/// The buttons under the results, with the keys that also press them.
/// (Text keys, and the key that does the same.)
const BUTTONS: [(&str, &str); 3] = [("search-show-all", "Ctrl+Enter"), ("search-go-to", "Enter"), ("close", "Esc")];

impl SearchDialog {
    /// A search starting in `folder` (Tab widens it to home, then everywhere),
    /// with the last query filled in and selected.
    pub fn new(folder: PathBuf, last: &str, hidden: bool) -> SearchDialog {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let mut scopes = vec![Scope { label: crate::app::tilde(&folder), root: folder.clone(), everywhere: false }];
        if folder != home {
            scopes.push(Scope { label: tr!("places-home"), root: home, everywhere: false });
        }
        scopes.push(Scope { label: tr!("search-everywhere"), root: PathBuf::from("/"), everywhere: true });
        let mut d = SearchDialog {
            text: last.to_string(),
            scopes,
            scope: 0,
            search: None,
            edited: None,
            selected: 0,
            scroll_to_selected: true,
            button: None,
            hidden,
            first: true,
        };
        d.restart();
        d
    }

    fn restart(&mut self) {
        self.edited = None;
        self.selected = 0;
        self.button = None;
        self.scroll_to_selected = true;
        let q = Query::parse(&self.text);
        self.search = if q.is_empty() {
            None
        } else {
            let s = &self.scopes[self.scope];
            Some(Search::start(q, s.root.clone(), s.everywhere, self.hidden))
        };
    }

    /// Draws the dialog; returns what to do once the user picks something.
    pub fn ui(&mut self, ctx: &egui::Context) -> Option<SearchOutcome> {
        if let Some(s) = &mut self.search {
            s.poll();
            if s.running() {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        if self.edited.is_some_and(|t| t.elapsed() >= TYPING_PAUSE) {
            self.restart();
        } else if self.edited.is_some() {
            ctx.request_repaint_after(TYPING_PAUSE);
        }
        let n = self.search.as_ref().map_or(0, |s| s.hits.len());
        let on_buttons = self.button.is_some();
        let (esc, tab, down, up, pgdn, pgup, left, right, ctrl_enter, enter, f3) = ctx.input_mut(|i| {
            let mut k = |m, key| i.consume_key(m, key);
            (
                k(Modifiers::NONE, Key::Escape),
                k(Modifiers::NONE, Key::Tab),
                k(Modifiers::NONE, Key::ArrowDown),
                k(Modifiers::NONE, Key::ArrowUp),
                k(Modifiers::NONE, Key::PageDown),
                k(Modifiers::NONE, Key::PageUp),
                // Left / Right only move between the buttons; in the results they
                // stay with the text box.
                on_buttons && k(Modifiers::NONE, Key::ArrowLeft),
                on_buttons && k(Modifiers::NONE, Key::ArrowRight),
                k(Modifiers::COMMAND, Key::Enter),
                k(Modifiers::NONE, Key::Enter),
                k(Modifiers::NONE, Key::F3),
            )
        });
        if esc {
            return Some(SearchOutcome::Close);
        }
        if ctrl_enter {
            return self.feed();
        }
        if tab {
            self.scope = (self.scope + 1) % self.scopes.len();
            self.edited = Some(Instant::now() - TYPING_PAUSE);
        }
        // With no results only "Close" can be pressed.
        let usable = |b: usize| n > 0 || b == 2;
        match self.button {
            None if down && (n == 0 || self.selected + 1 == n) => self.button = Some(if n > 0 { 0 } else { 2 }),
            None if down => self.move_list(1, n),
            Some(_) if up => self.button = None,
            None if up => self.move_list(-1, n),
            _ => {}
        }
        if self.button.is_none() {
            if pgdn {
                self.move_list(12, n);
            }
            if pgup {
                self.move_list(-12, n);
            }
        }
        if let Some(b) = self.button {
            let step = |from: usize, d: usize| (1..=3).map(|k| (from + d * k) % 3).find(|&b| usable(b)).unwrap_or(from);
            if right {
                self.button = Some(step(b, 1));
            }
            if left {
                self.button = Some(step(b, 2));
            }
        }
        if f3 {
            return self.peek();
        }
        if enter {
            return match self.button {
                Some(b) => self.press(b),
                None => self.jump(),
            };
        }
        let mut outcome = None;

        crate::dialogs::dialog(ctx, &tr!("search-title")).show(ctx, |ui| {
            ui.set_width(760.0);
            let id = egui::Id::unique("search_text");
            if self.first {
                // Select the last search, so typing replaces it.
                let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
                let end = self.text.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end))));
                st.store(ctx, id);
                self.first = false;
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.text)
                    .id(id)
                    .hint_text(tr!("search-hint"))
                    .desired_width(f32::INFINITY),
            );
            if !r.has_focus() {
                r.request_focus();
            }
            if r.changed() {
                self.edited = Some(Instant::now());
                self.button = None;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(tr!("search-in")).color(theme::c().dim));
                for i in 0..self.scopes.len() {
                    if ui.selectable_label(i == self.scope, self.scopes[i].label.as_str()).clicked() && i != self.scope {
                        self.scope = i;
                        self.restart();
                    }
                }
                ui.label(egui::RichText::new("(Tab)").color(theme::c().dim).small());
            });
            ui.add_space(4.0);
            self.status_line(ui);
            ui.add_space(6.0);
            if let Some(o) = self.results_list(ui) {
                outcome = Some(o);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let th = theme::c();
                let text_search = self.search.as_ref().is_some_and(|s| s.hits.iter().any(|h| h.line.is_some()));
                for (b, (label, key)) in BUTTONS.iter().enumerate() {
                    let label = if b == 1 && text_search { "search-show-line" } else { label };
                    let on = |c| if self.button == Some(b) { theme::on_bar(c) } else { c };
                    let text = egui::RichText::new(format!("{}   ", crate::i18n::tr(label))).color(on(th.text));
                    let mut job = egui::text::LayoutJob::default();
                    text.append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    egui::RichText::new(*key).small().color(on(th.dim)).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    if crate::dialogs::add_button(ui, n > 0 || b == 2, egui::Button::new(job), self.button == Some(b)).clicked() {
                        outcome = self.press(b);
                    }
                }
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    tr!("search-help"),
                )
                .color(theme::c().dim)
                .small(),
            );
        });
        outcome
    }

    fn status_line(&self, ui: &mut egui::Ui) {
        let q = Query::parse(&self.text);
        let dim = theme::c().dim;
        let text = match &self.search {
            None if q.is_empty() => tr!("search-type"),
            None => String::new(),
            Some(s) => {
                let found = match s.found {
                    0 if s.running() => tr!("search-searching"),
                    0 => tr!("search-nothing"),
                    n if n > s.hits.len() => tr!("search-found-best", count = n, shown = s.hits.len()),
                    n => tr!("search-found", count = n),
                };
                let mut parts = vec![found];
                if s.walking {
                    parts.push(tr!("search-looked-at", count = s.looked_at.load(std::sync::atomic::Ordering::Relaxed)));
                }
                if s.text_everywhere {
                    parts = vec![tr!("search-text-not-everywhere")];
                } else if self.scopes[self.scope].everywhere {
                    parts.push(match crate::search::index_age() {
                        Some(age) => tr!("search-from-index", age = ago(age)),
                        None => tr!("search-needs-plocate"),
                    });
                }
                parts.join("    ")
            }
        };
        ui.horizontal(|ui| {
            if self.search.as_ref().is_some_and(Search::running) {
                ui.spinner();
            }
            ui.label(egui::RichText::new(text).color(dim));
            if !q.unknown.is_empty() {
                ui.label(egui::RichText::new(tr!("search-not-understood", words = q.unknown.join(" "))).color(theme::c().error));
            }
        });
    }

    fn results_list(&mut self, ui: &mut egui::Ui) -> Option<SearchOutcome> {
        let s = self.search.as_ref()?;
        let font = FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size);
        let small = egui::TextStyle::Small.resolve(ui.style());
        let line_h = theme::row_height(font.size);
        // Text inside files: the line found goes under each name.
        let two = s.hits.iter().any(|h| h.line.is_some());
        let row_h = if two { line_h * 2.0 } else { line_h };
        let n = s.hits.len();
        let mut area = egui::ScrollArea::vertical().max_height(line_h * 14.0).auto_shrink([false, true]);
        if self.scroll_to_selected {
            area = area.vertical_scroll_offset((self.selected as f32 * row_h - line_h * 6.0).max(0.0));
            self.scroll_to_selected = false;
        }
        let mut picked = None;
        let mut jump = false;
        area.show_rows(ui, row_h, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let h = &s.hits[i];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let p = ui.painter_at(rect);
                let th = theme::c();
                if i == self.selected {
                    p.rect_filled(rect, 0.0, th.cursor);
                } else if r.hovered() {
                    p.rect_filled(rect, 0.0, th.text.gamma_multiply(0.05));
                }
                let y = rect.top() + line_h / 2.0;
                let name = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let color = if h.is_dir {
                    th.folder
                } else {
                    theme::name_color(&name, false).unwrap_or(th.text)
                };
                let on = i == self.selected;
                let color = if on { theme::on_bar(color) } else { color };
                let dim = if on { theme::on_bar(th.dim) } else { th.dim };
                p.text(pos2(rect.left() + 8.0, y), Align2::LEFT_CENTER, if h.is_dir { "🗀" } else { "🗋" }, font.clone(), color);
                let name_r = p.text(pos2(rect.left() + 32.0, y), Align2::LEFT_CENTER, &name, font.clone(), color);
                // Where it is (below the searched folder), dimmed, then size and date on the right.
                let parent = h.path.parent().unwrap_or(&h.path);
                let place = match parent.strip_prefix(&s.root) {
                    Ok(rel) if !self.scopes[self.scope].everywhere => {
                        if rel.as_os_str().is_empty() { String::new() } else { rel.display().to_string() }
                    }
                    _ => crate::app::tilde(parent),
                };
                let right = format!(
                    "{}   {}",
                    if h.is_dir { String::new() } else { human_size(h.size) },
                    h.modified.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
                );
                let right_r = p.text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, right, small.clone(), dim);
                let clip = egui::Rect::from_min_max(pos2(name_r.right() + 12.0, rect.top()), pos2(right_r.left() - 12.0, rect.bottom()));
                p.with_clip_rect(clip).text(pos2(clip.left(), y), Align2::LEFT_CENTER, place, small.clone(), dim);
                if let Some(l) = &h.line {
                    // "42  the line", the match in full colour, the rest dimmed.
                    let th_text = if on { theme::on_bar(th.text) } else { th.text };
                    let mono = egui::TextStyle::Monospace.resolve(ui.style());
                    let fmt = |color, underline: bool| egui::TextFormat {
                        font_id: mono.clone(),
                        color,
                        underline: if underline { egui::Stroke::new(1.0, color) } else { egui::Stroke::NONE },
                        ..Default::default()
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&format!("{:>5}  ", l.number), 0.0, fmt(dim, false));
                    job.append(&l.text[..l.mark.start], 0.0, fmt(dim, false));
                    job.append(&l.text[l.mark.clone()], 0.0, fmt(th_text, true));
                    job.append(&l.text[l.mark.end..], 0.0, fmt(dim, false));
                    job.wrap.max_rows = 1;
                    job.wrap.max_width = rect.width() - 40.0;
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let y2 = rect.top() + line_h * 1.5 - galley.size().y / 2.0;
                    p.galley(pos2(rect.left() + 24.0, y2), galley, th_text);
                }
                crate::a11y::row(&r, || {
                    let mut t = format!("{name}, {}", crate::app::tilde(parent));
                    if let Some(l) = &h.line {
                        t += &format!(", {}: {}", l.number, l.text.trim());
                    }
                    t
                }, None);
                if on {
                    crate::a11y::cursor(ui.ctx(), r.id, true);
                }
                if r.clicked() {
                    picked = Some(i);
                }
                if r.double_clicked() {
                    jump = true;
                }
            }
        });
        if let Some(i) = picked {
            self.selected = i;
        }
        if jump {
            return self.jump();
        }
        None
    }

    /// Moves the selection in the results by `d` rows (of `n`).
    fn move_list(&mut self, d: isize, n: usize) {
        if n > 0 {
            self.selected = (self.selected as isize + d).clamp(0, n as isize - 1) as usize;
            self.scroll_to_selected = true;
        }
    }

    fn press(&self, button: usize) -> Option<SearchOutcome> {
        match button {
            0 => self.feed(),
            1 => self.jump(),
            _ => Some(SearchOutcome::Close),
        }
    }

    fn jump(&self) -> Option<SearchOutcome> {
        let h = self.search.as_ref()?.hits.get(self.selected)?;
        Some(match &h.line {
            Some(l) => SearchOutcome::View(h.path.clone(), l.number.saturating_sub(1) as usize, l.text[l.mark.clone()].to_string()),
            None => SearchOutcome::Jump(h.path.clone()),
        })
    }

    fn peek(&self) -> Option<SearchOutcome> {
        let s = self.search.as_ref()?;
        let h = s.hits.get(self.selected)?;
        Some(SearchOutcome::Peek {
            path: h.path.clone(),
            found: h.line.as_ref().map(|l| (l.number.saturating_sub(1) as usize, l.text[l.mark.clone()].to_string())),
            root: s.root.clone(),
            results: s.hits.iter().filter(|h| !h.is_dir).map(|h| h.path.clone()).collect(),
        })
    }

    fn feed(&self) -> Option<SearchOutcome> {
        let s = self.search.as_ref()?;
        if s.hits.is_empty() {
            return None;
        }
        Some(SearchOutcome::Feed(ResultSet {
            query: self.text.trim().to_string(),
            root: s.root.clone(),
            paths: s.hits.iter().map(|h| h.path.clone()).collect(),
            flat: false,
            cut: false,
        }))
    }
}

/// 50 000 s -> "14 h".
fn ago(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0..=59 => tr!("age-minutes", count = m),
        60..=2879 => tr!("age-hours", count = m / 60),
        _ => tr!("age-days", count = m / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_keys() {
        let base = std::env::temp_dir().join(format!("duopane-search-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Pictures")).unwrap();
        std::fs::write(base.join("Pictures/holiday.jpg"), b"x").unwrap();
        std::fs::write(base.join("Pictures/holiday-2.jpg"), b"x").unwrap();
        let ctx = egui::Context::default();
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let frame = |d: &mut SearchDialog, events: Vec<egui::Event>| {
            let mut out = None;
            ctx.run_pass(egui::RawInput { events, ..Default::default() }, |ctx| out = d.ui(ctx)).drop_without_applying_deltas();
            out
        };
        let open = || {
            let mut d = SearchDialog::new(base.clone(), "holiday jpg", false);
            let t = Instant::now();
            while d.search.as_ref().is_none_or(|s| s.walking) {
                frame(&mut d, vec![]);
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
            frame(&mut d, vec![]);
            d
        };

        let mut d = open();
        assert_eq!(d.search.as_ref().unwrap().hits.len(), 2);
        match frame(&mut d, vec![key(Key::ArrowDown, Modifiers::NONE), key(Key::Enter, Modifiers::NONE)]) {
            Some(SearchOutcome::Jump(p)) => assert_eq!(p, base.join("Pictures/holiday-2.jpg")),
            _ => panic!("Enter goes to the selected result"),
        }
        let mut d = open();
        match frame(&mut d, vec![key(Key::Enter, Modifiers::COMMAND)]) {
            Some(SearchOutcome::Feed(set)) => {
                assert_eq!(set.paths.len(), 2);
                assert_eq!(set.root, base);
                assert_eq!(set.query, "holiday jpg");
            }
            _ => panic!("Ctrl+Enter shows all in the pane"),
        }
        // F3 shows the selected one beside the search, which stays open; N/P
        // in that window go through the results.
        let mut d = open();
        match frame(&mut d, vec![key(Key::ArrowDown, Modifiers::NONE), key(Key::F3, Modifiers::NONE)]) {
            Some(SearchOutcome::Peek { path, found, root, results }) => {
                assert_eq!(path, base.join("Pictures/holiday-2.jpg"));
                assert_eq!((found, root, results.len()), (None, base.clone(), 2));
            }
            _ => panic!("F3 shows the selected result"),
        }
        assert!(d.search.is_some() && d.selected == 1, "the search goes on where it was");
        // Down past the last result reaches the buttons; Enter presses the focused one.
        let mut d = open();
        frame(&mut d, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        frame(&mut d, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(d.button, Some(0));
        match frame(&mut d, vec![key(Key::Enter, Modifiers::NONE)]) {
            Some(SearchOutcome::Feed(set)) => assert_eq!(set.paths.len(), 2),
            _ => panic!("Enter on \"Show all in the pane\""),
        }
        let mut d = open();
        for k in [Key::ArrowDown, Key::ArrowDown, Key::ArrowLeft] {
            frame(&mut d, vec![key(k, Modifiers::NONE)]);
        }
        assert_eq!(d.button, Some(2), "Left wraps round to Close");
        frame(&mut d, vec![key(Key::ArrowUp, Modifiers::NONE)]);
        assert_eq!((d.button, d.selected), (None, 1), "Up goes back to the results");
        assert!(matches!(frame(&mut d, vec![key(Key::Enter, Modifiers::NONE)]), Some(SearchOutcome::Jump(_))));

        // Text inside files: Enter opens the viewer at the line it's on.
        std::fs::write(base.join("Pictures/notes.txt"), "a\nb\nthe holiday budget\n").unwrap();
        let mut d = SearchDialog::new(base.clone(), r#""Budget""#, false);
        let t = Instant::now();
        while d.search.as_ref().is_none_or(|s| s.walking) {
            frame(&mut d, vec![]);
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut d, vec![]);
        assert_eq!(d.search.as_ref().unwrap().hits.len(), 0, "a capital: case matters");
        d.text = r#""budget""#.into();
        d.restart();
        while d.search.as_ref().is_none_or(|s| s.walking) {
            frame(&mut d, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut d, vec![]);
        match frame(&mut d, vec![key(Key::Enter, Modifiers::NONE)]) {
            Some(SearchOutcome::View(p, line, text)) => assert_eq!((p, line, text.as_str()), (base.join("Pictures/notes.txt"), 2, "budget")),
            _ => panic!("Enter on a text match opens the viewer there"),
        }

        let mut d = open();
        frame(&mut d, vec![key(Key::Tab, Modifiers::NONE)]);
        assert_eq!(d.scope, 1, "Tab widens where to search");
        assert!(matches!(frame(&mut d, vec![key(Key::Escape, Modifiers::NONE)]), Some(SearchOutcome::Close)));
        let _ = std::fs::remove_dir_all(&base);
    }
}
