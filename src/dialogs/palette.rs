//! The command palette (Ctrl+Shift+P), Go to (Ctrl+P) and Open with share this list with a search field.

use super::*;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum PaletteKind {
    Commands,
    GoTo,
    /// "Open with" (Ctrl+Enter): apps for the files, then every other app.
    OpenWith,
}

#[derive(Clone)]
pub enum PaletteTarget {
    Cmd(CmdRef),
    Dir(PathBuf),
    App(std::sync::Arc<crate::open_with::DesktopApp>, std::sync::Arc<Vec<PathBuf>>),
}

#[derive(Clone)]
pub struct PaletteItem {
    pub title: String,
    pub detail: String,
    pub target: PaletteTarget,
    pub boost: i32,
}

pub struct PaletteState {
    kind: PaletteKind,
    pub(super) query: String,
    computed_for: Option<String>,
    selected: usize,
    first: bool,
    base: Vec<PaletteItem>,
    shown: Vec<PaletteItem>,
    /// Hint in the empty search box, when the kind's own isn't enough.
    pub hint: Option<String>,
    /// Commands: F2 on one waits for the new key (see `palette_ui`).
    pub(super) capture: Option<CmdRef>,
    /// A key change to make, taken by the app.
    pub rebind: Option<(CmdRef, Rebind)>,
}

/// A new key for a command, from the palette.
pub enum Rebind {
    Set(crate::commands::Shortcut),
    /// No key at all.
    Clear,
    Default,
}

impl PaletteState {
    pub fn new(kind: PaletteKind, base: Vec<PaletteItem>) -> Self {
        PaletteState { kind, query: String::new(), computed_for: None, selected: 0, first: true, base, shown: Vec::new(), hint: None, capture: None, rebind: None }
    }

    /// Shows commands' keys afresh after one was changed.
    pub fn update_keys(&mut self, keys: impl Fn(CmdRef) -> String) {
        for item in self.base.iter_mut().chain(self.shown.iter_mut()) {
            if let PaletteTarget::Cmd(c) = item.target {
                item.detail = keys(c);
            }
        }
    }

    /// Re-ranks the list when the query changed.
    fn refresh(&mut self) {
        if self.computed_for.as_deref() == Some(self.query.as_str()) {
            return;
        }
        let q = self.query.trim().to_string();
        self.computed_for = Some(self.query.clone());
        self.selected = 0;
        if self.kind == PaletteKind::GoTo && (q.starts_with('/') || q.starts_with('~')) {
            self.shown = complete_path(&q);
            return;
        }
        if q.is_empty() && self.kind != PaletteKind::GoTo {
            self.shown = self.base.clone();
            return;
        }
        let mut scored: Vec<(i32, &PaletteItem)> = self
            .base
            .iter()
            .filter_map(|item| {
                let s = if self.kind == PaletteKind::GoTo {
                    let a = fuzzy::score(&q, &item.title).map(|s| s + 40);
                    let b = fuzzy::score(&q, &item.detail);
                    a.max(b)?
                } else {
                    fuzzy::score(&q, &item.title)?
                };
                Some((s + item.boost, item))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        let limit = if self.kind == PaletteKind::GoTo { 60 } else { 200 };
        self.shown = scored.into_iter().take(limit).map(|(_, i)| i.clone()).collect();
    }
}

/// Lists the folders inside a typed path, e.g. "~/Doc" -> ~/Documents.
pub(super) fn complete_path(q: &str) -> Vec<PaletteItem> {
    let expanded = expand_tilde(q);
    let (parent, partial) = if q.ends_with('/') {
        (expanded.clone(), String::new())
    } else {
        (
            expanded.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/")),
            expanded.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        )
    };
    let mut out = Vec::new();
    if expanded.is_dir() {
        out.push(dir_item(expanded.clone(), 0));
    }
    let mut subs: Vec<(i32, PathBuf)> = subdirs(&parent, partial.starts_with('.'))
        .into_iter()
        .filter(|p| p != &expanded)
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            fuzzy::score(&partial, &name).map(|s| (s, p))
        })
        .collect();
    subs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    out.extend(subs.into_iter().take(60).map(|(_, p)| dir_item(p, 0)));
    out
}

pub fn dir_item(p: PathBuf, boost: i32) -> PaletteItem {
    let title = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
    PaletteItem { title, detail: tilde(&p), target: PaletteTarget::Dir(p), boost }
}

/// Draws the searchable list. Returns (close, picked item).
pub(super) fn palette_ui(ctx: &egui::Context, st: &mut PaletteState) -> (bool, Option<PaletteTarget>) {
    // Waiting for a command's new key: the next key pressed is it, and nothing
    // else (the search box included) sees it.
    if let Some(cmd) = st.capture {
        let events = ctx.input_mut(|i| {
            // Ctrl, Alt and the like come as keys of their own first: wait for the key they go with.
            let taken: Vec<egui::Event> = i
                .events
                .iter()
                .filter(|e| match e {
                    egui::Event::Key { key, pressed: true, .. } => !crate::commands::Shortcut::is_modifier(*key),
                    egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
                    _ => false,
                })
                .cloned()
                .collect();
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
            taken
        });
        use crate::commands::Shortcut;
        let ctrl = |key| Shortcut { key, ctrl: true, shift: false, alt: false };
        if let Some(e) = events.into_iter().next() {
            let done = match e {
                egui::Event::Key { key: Key::Escape, modifiers, .. } if modifiers.is_none() => None,
                egui::Event::Key { key: Key::Delete, modifiers, .. } if modifiers.is_none() => Some(Rebind::Clear),
                egui::Event::Key { key: Key::Backspace, modifiers, .. } if modifiers.is_none() => Some(Rebind::Default),
                egui::Event::Key { key, modifiers, .. } => Some(Rebind::Set(Shortcut::from_event(key, modifiers))),
                // egui reports these three as clipboard events rather than keys.
                egui::Event::Copy => Some(Rebind::Set(ctrl(Key::C))),
                egui::Event::Cut => Some(Rebind::Set(ctrl(Key::X))),
                _ => Some(Rebind::Set(ctrl(Key::V))),
            };
            st.capture = None;
            st.rebind = done.map(|r| (cmd, r));
        }
    }
    let f2 = st.kind == PaletteKind::Commands && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2));
    if f2 {
        if let Some(PaletteTarget::Cmd(c)) = st.shown.get(st.selected).map(|i| i.target.clone()) {
            st.capture = Some(c);
        }
    }
    let (down, up, pgdn, pgup, enter, esc, tab) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::PageDown),
            i.consume_key(Modifiers::NONE, Key::PageUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Tab),
        )
    });
    st.refresh();
    let len = st.shown.len();
    let mut moved = false;
    if len > 0 {
        let before = st.selected;
        if down {
            st.selected = (st.selected + 1) % len;
        }
        if up {
            st.selected = (st.selected + len - 1) % len;
        }
        if pgdn {
            st.selected = (st.selected + 10).min(len - 1);
        }
        if pgup {
            st.selected = st.selected.saturating_sub(10);
        }
        moved = before != st.selected;
    }
    // Tab completes a typed path in "Go to".
    let mut completed = false;
    if tab && st.kind == PaletteKind::GoTo {
        if let Some(PaletteTarget::Dir(p)) = st.shown.get(st.selected).map(|i| i.target.clone()) {
            let mut q = tilde(&p);
            if !q.ends_with('/') {
                q.push('/');
            }
            st.query = q;
            completed = true;
        }
    }
    let mut close = esc;
    let mut pick = if enter { st.shown.get(st.selected).map(|i| i.target.clone()) } else { None };
    let hint = match (&st.hint, st.kind) {
        (Some(h), _) => h.as_str(),
        (None, PaletteKind::OpenWith) => &tr!("palette-apps"),
        (None, PaletteKind::Commands) => &tr!("palette-commands"),
        (None, PaletteKind::GoTo) => &tr!("palette-go-to"),
    };
    keep_focus_in(ctx, egui::Id::unique("palette"));
    let resp = egui::Window::new("palette")
        .id(egui::Id::unique("palette"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 40.0))
        .frame(egui::Frame::window(&ctx.global_style()).fill(theme::c().header).inner_margin(8.0))
        .show(ctx, |ui| {
            ui.set_width(640.0);
            if st.first {
                // Focus before drawing so keys typed straight away land in the search box.
                ui.ctx().memory_mut(|m| m.request_focus(egui::Id::unique("palette_text")));
            }
            let mut out = egui::TextEdit::singleline(&mut st.query)
                .id(egui::Id::unique("palette_text"))
                .hint_text(hint)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Heading)
                .show(ui);
            if st.first || !out.response.has_focus() {
                out.response.request_focus();
                st.first = false;
            }
            if completed {
                let end = st.query.chars().count();
                out.state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
                out.state.store(ui.ctx(), out.response.id);
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if st.shown.is_empty() {
                    ui.label(egui::RichText::new(tr!("palette-no-matches")).color(theme::c().dim));
                }
                let size = ui.style().text_styles[&egui::TextStyle::Body].size;
                let font = FontId::proportional(size);
                let small = FontId::proportional(size - 1.5);
                for (i, item) in st.shown.iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    let painter = ui.painter_at(rect);
                    if i == st.selected {
                        painter.rect_filled(rect, 0.0, theme::c().cursor);
                        if moved {
                            r.scroll_to_me(None);
                        }
                    } else if r.hovered() {
                        painter.rect_filled(rect, 0.0, theme::c().cursor_inactive);
                    }
                    let y = rect.center().y;
                    // The name wins; the path gets what's left, losing its start first
                    // since its end (the name and its parents) is what tells folders apart.
                    let room = rect.width() - 16.0;
                    let (title, _) = crate::ui::fit_name(ui, &item.title, "", true, room * 0.7, &font);
                    let title_w = text_width(ui, &title, &font);
                    let capturing = matches!(item.target, PaletteTarget::Cmd(c) if st.capture == Some(c));
                    let detail = if capturing { tr!("palette-press-key") } else { item.detail.clone() };
                    let detail = fit_end(ui, &detail, room - title_w - 24.0, &small);
                    let on = |c| if i == st.selected { theme::on_bar(c) } else { c };
                    painter.text(pos2(rect.left() + 8.0, y), Align2::LEFT_CENTER, title, font.clone(), on(theme::c().text));
                    painter.text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, detail, small.clone(), on(theme::c().dim));
                    crate::a11y::row(&r, || format!("{}, {}", item.title, item.detail), None);
                    if i == st.selected {
                        crate::a11y::cursor(ui.ctx(), r.id, true);
                    }
                    if r.clicked() {
                        pick = Some(item.target.clone());
                    }
                }
            });
            if st.kind == PaletteKind::Commands {
                ui.add_space(6.0);
                let hint = if st.capture.is_some() { tr!("palette-capture-hint") } else { tr!("palette-f2-hint") };
                ui.label(egui::RichText::new(hint).small().color(theme::c().dim));
            }
        });
    // Clicking outside closes the palette.
    if let Some(r) = resp {
        let outside = ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p))
        });
        close |= outside;
    }
    if pick.is_some() {
        close = true;
    }
    (close, pick)
}
