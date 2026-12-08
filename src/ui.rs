//! Drawing the main window: the two panes and the bars at the bottom.

use crate::app::{Action, App};
use crate::i18n::tr;
use crate::pane::{human_size, Pane, SortKey, FLAT_LIMIT};
use crate::settings::ColumnWidths;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Rect, Sense, Stroke};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Files being dragged with the mouse from one of the panes.
pub(crate) struct DragPayload {
    /// The pane it came from, or `FROM_VIEWER`.
    pub from: usize,
    pub paths: Vec<PathBuf>,
}

/// `DragPayload::from` for a file dragged out of the viewer.
pub(crate) const FROM_VIEWER: usize = usize::MAX;

impl App {
    pub(crate) fn bottom_bar(&mut self, root: &mut egui::Ui) {
        if self.settings.show_key_bar {
            self.key_bar(root);
        }
        self.status_bar(&root.ctx().clone());
    }

    /// The function-key bar at the very bottom (can be hidden in Settings).
    fn key_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("keys")
            .frame(egui::Frame::default().fill(theme::c().header).inner_margin(egui::Margin::symmetric(8, 4)))
            .show(root, |ui| {
                // Holding Alt, Shift or Ctrl shows what the F-keys do with that key,
                // like Double Commander's function-key bar.
                let m = ui.input(|i| i.modifiers);
                self.modifier_key_bar(ui, m);
            });
    }

    /// The function-key bar: every F-key that has a command with exactly the
    /// modifiers held (from the current key bindings). Other shortcuts are in F1.
    fn modifier_key_bar(&mut self, ui: &mut egui::Ui, m: egui::Modifiers) {
        use crate::app::CmdRef;
        use crate::commands::Shortcut;
        use egui::Key;
        // F-keys, then number keys for commands no F-key has.
        const KEYS: [Key; 22] = [
            Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12,
            Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0,
        ];
        let mut entries: Vec<(String, String, CmdRef)> = Vec::new();
        let plain = !(m.alt || m.shift || m.ctrl || m.command);
        for key in KEYS {
            // Bare number keys type into the name search.
            if plain && !matches!(key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12) {
                continue;
            }
            let sc = Shortcut::from_event(key, m);
            if let Some(&cmd) = self.bindings.get(&sc).filter(|c| !entries.iter().any(|e| e.2 == **c)) {
                let label = match cmd {
                    CmdRef::Builtin(i) => short_label(self.commands[i].id).unwrap_or_else(|| {
                        self.commands[i].title.trim_end_matches('…').to_string()
                    }),
                    CmdRef::Custom(i) => self.settings.custom_commands.get(i).map(|c| c.title.clone()).unwrap_or_default(),
                };
                entries.push((sc.label(), label, cmd));
            }
        }
        let empty = entries.is_empty().then(|| {
            let held = Shortcut { key: Key::F1, ctrl: m.ctrl || m.command, shift: m.shift, alt: m.alt }.label();
            let held = held.trim_end_matches("F1").trim_end_matches('+').to_string();
            tr!("keybar-nothing-held", keys = &held)
        });
        let entries = entries.into_iter().map(|(k, label, cmd)| (k, label, Action::Run(cmd))).collect();
        self.key_row(ui, entries, empty);
    }

    /// One line of key + button pairs, always the same height, spread over the
    /// whole width (the buttons widen, alike where they can). When they don't
    /// all fit, every key stays and they shrink together (see `fit_keys`); only
    /// when even the bare keys don't fit are the last ones left out, and "…"
    /// shows there are more.
    fn key_row(&mut self, ui: &mut egui::Ui, entries: Vec<(String, String, Action)>, empty: Option<String>) {
        let th = theme::c();
        let small = egui::TextStyle::Small.resolve(ui.style());
        let body = egui::TextStyle::Body.resolve(ui.style());
        let gap = ui.spacing().item_spacing.x;
        let pad = ui.spacing().button_padding.x * 2.0;
        let width = |ui: &egui::Ui, t: &str, f: &FontId| width_height(ui, t, f).0;
        let more_w = width(ui, "…", &body) + gap + 4.0;
        // As tall as the buttons, also when there are none, so the panes above
        // don't move when a modifier key changes what the bar shows.
        let height = ui.spacing().interact_size.y.max(width_height(ui, "Cp", &body).1);
        // A newer version shows at the right end.
        let update = self.update.as_ref().map(|u| (tr!("update-out", version = &u.version), u.url.clone()));
        let update_w = update.as_ref().map_or(0.0, |(t, _)| width(ui, t, &body) + pad + gap * 2.0);
        ui.horizontal(|ui| {
            ui.set_min_height(height);
            if let Some(msg) = empty {
                ui.label(egui::RichText::new(msg).color(th.dim).small());
            } else {
                let keys: Vec<f32> = entries.iter().map(|(k, ..)| width(ui, k, &small)).collect();
                let labels: Vec<f32> = entries.iter().map(|(_, l, _)| width(ui, l, &body)).collect();
                // A label cut to fewer than two letters says nothing.
                let min_label = width(ui, "Ab…", &body);
                let avail = ui.available_width() - update_w;
                let sz = KeySizes { pad, gap, min_label, more: more_w };
                let fit = fit_keys(avail, &keys, &labels, sz);
                let pairs: Vec<(&str, &str)> = entries.iter().map(|(k, l, _)| (k.as_str(), l.as_str())).collect();
                let buttons = button_widths(avail, &keys, &labels, fit, sz);
                if let Some(i) = draw_keys(ui, &pairs, &labels, fit, &buttons) {
                    if let Some((.., action)) = entries.into_iter().nth(i) {
                        self.actions.push(action);
                    }
                }
            }
            if let Some((text, url)) = &update {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = egui::Button::new(egui::RichText::new(text).color(th.accent)).small();
                    if ui.add(b).on_hover_text(tr!("update-tip")).clicked() {
                        let _ = open::that_detached(url);
                    }
                });
            }
        });
    }

    /// Messages, progress of file operations and the name search.
    fn status_bar(&mut self, ctx: &egui::Context) {
        // Only take up room when there's something to say.
        let searching = !self.quick.is_empty() && self.quick_at.elapsed() < Duration::from_millis(crate::app::QUICK_SEARCH_MS);
        let message = self.status.as_ref().is_some_and(|s| s.at.elapsed() < Duration::from_secs(if s.error { 8 } else { 5 }));
        if self.job.is_none() && !searching && !message {
            return;
        }
        // A small note floating over the bottom-left of the panes, so nothing in the
        // window moves when a message comes and goes.
        let area = self.panes_rect.unwrap_or_else(|| ctx.content_rect());
        let pos = egui::pos2(area.left() + 16.0, area.bottom() - 34.0);
        egui::Area::new(egui::Id::unique("status_note"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(theme::c().header)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                if self.job.is_none() {
                    self.queue_open = false;
                } else if self.queue_open {
                    self.queue_list(ui);
                }
                ui.horizontal(|ui| {
                    if let Some(job) = &self.job {
                        let text = if job.in_bytes {
                            tr!("job-progress", job = &job.label, done = human_size(job.done), total = human_size(job.total))
                        } else {
                            tr!("job-progress", job = &job.label, done = job.done.to_string(), total = job.total.to_string())
                        };
                        // A click on the bar opens up the list of what's left.
                        let bar = ui.add(egui::ProgressBar::new(job.fraction()).desired_width(320.0).text(text));
                        let bar = ui.interact(bar.rect, bar.id.with("open"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let bar = if self.queue_open { bar } else { bar.on_hover_text(tr!("queue-show-tip")) };
                        if bar.clicked() {
                            self.actions.push(Action::RunId("show_queue"));
                        }
                        let current = Path::new(&job.current)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(egui::RichText::new(current).color(theme::c().dim).small());
                        if ui.button(tr!("cancel")).clicked() {
                            self.actions.push(Action::RunId("cancel_job"));
                        }
                        if !self.queue.is_empty() {
                            ui.label(egui::RichText::new(tr!("job-queued", count = self.queue.len())).color(theme::c().dim));
                        }
                    } else if !self.quick.is_empty() && self.quick_at.elapsed() < Duration::from_millis(crate::app::QUICK_SEARCH_MS) {
                        ui.label(egui::RichText::new(tr!("quick-find", text = &self.quick)).color(theme::c().accent));
                    } else if let Some(s) = &self.status {
                        if s.at.elapsed() < Duration::from_secs(if s.error { 8 } else { 5 }) {
                            let r = ui.label(egui::RichText::new(&s.text).color(if s.error { theme::c().error } else { theme::c().ok }));
                            crate::a11y::announce(&r, &s.text, s.error);
                        }
                    }
                });
                    });
            });
    }

    /// What the running job has left and the jobs queued after it, above the
    /// progress bar. Scrolls when long; only the rows in view are drawn.
    fn queue_list(&self, ui: &mut egui::Ui) {
        let Some(job) = &self.job else { return };
        let th = theme::c();
        let queued: Vec<(String, Vec<PathBuf>)> = self.queue.iter().map(|(spec, _)| (spec.label(false), spec.items())).collect();
        // Headings and items in one list, so a long queue can scroll as one.
        let mut rows: Vec<(&str, Option<&Path>)> = vec![(job.label.as_str(), None)];
        rows.extend(job.left().iter().map(|p| ("", Some(p.as_path()))));
        for (label, items) in &queued {
            rows.push((label.as_str(), None));
            rows.extend(items.iter().map(|p| ("", Some(p.as_path()))));
        }
        let first = rows.iter().position(|r| r.1.is_some());
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
        ui.set_min_width(320.0);
        egui::ScrollArea::vertical().id_salt("queue_list").max_height(row_h * 12.0).auto_shrink([false, true]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for i in range {
                let (label, path) = rows[i];
                let Some(path) = path else {
                    ui.label(egui::RichText::new(label).color(th.dim).small());
                    continue;
                };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
                // The first item is the one being worked on.
                let now = Some(i) == first;
                let text = egui::RichText::new(if now { format!("▶ {name}") } else { format!("   {name}") });
                ui.add(egui::Label::new(if now { text.color(th.accent) } else { text }).truncate()).on_hover_text(path.display().to_string());
            }
        });
        ui.separator();
    }

    pub(crate) fn panes_ui(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(theme::c().bg).inner_margin(egui::Margin { left: 6, right: 6, top: 6, bottom: 2 }))
            .show(root, |ui| {
                self.panes_rect = Some(ui.max_rect());
                let active = self.active;
                // While the stack has the keyboard, the active pane keeps its border
                // (that's where things from the stack go) but its cursor dims.
                let keys = !self.stack_view.focused;
                let b0 = self.settings.bookmarks.contains(&self.panes[0].path);
                let b1 = self.settings.bookmarks.contains(&self.panes[1].path);
                let (left, right) = self.panes.split_at_mut(1);
                let actions = &mut self.actions;
                let quick_view = &mut self.quick_view;
                let (split, columns, stacked) = (self.state.pane_split, self.state.columns, self.settings.stacked_panes);
                let on_stack: HashSet<&Path> = self.state.stack.iter().map(PathBuf::as_path).collect();
                let rects = pane_rects(ui.max_rect(), split, stacked);
                let panes = [(&mut left[0], b0), (&mut right[0], b1)];
                for (idx, (pane, bookmarked)) in panes.into_iter().enumerate() {
                    let col = &mut ui.new_child(egui::UiBuilder::new().max_rect([rects.0, rects.2][idx]));
                    match quick_view {
                        Some(qv) if qv.slot == idx => qv.ui(col),
                        _ => pane_ui(col, pane, idx, active == idx, keys, bookmarked, &on_stack, &mut self.state.columns, actions),
                    }
                }
                pane_divider(ui, rects.1, ui.max_rect(), stacked, &mut self.state.pane_split, actions);
                if self.state.pane_split != split || self.state.columns != columns {
                    self.dirty = true;
                }
            });
        drag_label(ctx);
    }

    /// Which pane a point is over.
    pub(crate) fn pane_at(&self, p: egui::Pos2) -> Option<usize> {
        let r = self.panes_rect?;
        let stacked = self.settings.stacked_panes;
        let mid = pane_rects(r, self.state.pane_split, stacked).1.center();
        Some(usize::from(if stacked { p.y > mid.y } else { p.x > mid.x }))
    }
}

/// The room between the panes, which is also the handle for moving it.
const DIVIDER: f32 = 6.0;
/// The narrowest a pane can be made, side by side and stacked.
const MIN_PANE: f32 = 220.0;
const MIN_PANE_HEIGHT: f32 = 120.0;

/// The first pane, the divider and the second pane: side by side, or with
/// `stacked` one above the other.
pub(crate) fn pane_rects(r: egui::Rect, split: f32, stacked: bool) -> (egui::Rect, egui::Rect, egui::Rect) {
    if stacked {
        let room = (r.height() - DIVIDER).max(0.0);
        let y = (r.top() + room * split.clamp(0.0, 1.0)).round();
        return (
            egui::Rect::from_min_max(r.min, pos2(r.right(), y)),
            egui::Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + DIVIDER)),
            egui::Rect::from_min_max(pos2(r.left(), y + DIVIDER), r.max),
        );
    }
    let room = (r.width() - DIVIDER).max(0.0);
    let x = (r.left() + room * split.clamp(0.0, 1.0)).round();
    let divider = egui::Rect::from_min_max(pos2(x, r.top()), pos2(x + DIVIDER, r.bottom()));
    (
        egui::Rect::from_min_max(r.min, pos2(x, r.bottom())),
        divider,
        egui::Rect::from_min_max(pos2(x + DIVIDER, r.top()), r.max),
    )
}

/// Dragging the gap between the panes moves it; a double click puts it back in the middle.
/// Ctrl+double-click resets every size (the "reset_layout" command).
fn pane_divider(ui: &mut egui::Ui, rect: egui::Rect, area: egui::Rect, stacked: bool, split: &mut f32, actions: &mut Vec<Action>) {
    let grab = if stacked { vec2(0.0, 2.0) } else { vec2(2.0, 0.0) };
    let r = ui.interact(rect.expand2(grab), egui::Id::unique("pane_divider"), Sense::click_and_drag());
    let (length, least_px, start) = if stacked { (area.height(), MIN_PANE_HEIGHT, area.top()) } else { (area.width(), MIN_PANE, area.left()) };
    let room = (length - DIVIDER).max(1.0);
    let least = (least_px / room).min(0.5);
    if r.dragged() {
        if let Some(p) = r.interact_pointer_pos() {
            let at = if stacked { p.y } else { p.x };
            *split = ((at - DIVIDER / 2.0 - start) / room).clamp(least, 1.0 - least);
        }
    }
    if r.double_clicked() {
        if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
            actions.push(Action::RunId("reset_layout"));
        }
        *split = 0.5;
    }
    if r.hovered() || r.dragged() {
        let stroke = Stroke::new(2.0_f32, theme::c().dim.gamma_multiply(0.6));
        if stacked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            ui.painter().hline(area.x_range().shrink(area.width() * 0.3), rect.center().y, stroke);
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter().vline(rect.center().x, area.y_range().shrink(area.height() * 0.3), stroke);
        }
    }
    let _ = r.on_hover_text_at_pointer(tr!("divider-tip"));
}

/// Draws one pane: path bar, column headers, the list and a summary line.
/// `keys`: the keyboard is in the panes (not in the stack), so the active one's
/// cursor shows bright. `on_stack`: what's on the stack, marked in the list.
#[allow(clippy::too_many_arguments)]
fn pane_ui(ui: &mut egui::Ui, pane: &mut Pane, idx: usize, active: bool, keys: bool, bookmarked: bool, on_stack: &HashSet<&Path>, set: &mut ColumnWidths, actions: &mut Vec<Action>) {
    let frame = egui::Frame::default()
        .fill(theme::c().pane)
        .stroke(Stroke::new(1.0_f32, if active { theme::c().accent } else { theme::c().border }));
    let resp = frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let full_w = ui.available_width();
        let body_size = ui.style().text_styles[&egui::TextStyle::Body].size;
        let font = FontId::proportional(body_size);
        let small = FontId::proportional(body_size - 1.5);

        path_bar(ui, pane, idx, active, bookmarked, full_w, actions);
        crate::a11y::list(ui, || {
            let path = crate::app::tilde(&pane.path);
            if idx == 0 { tr!("a11y-left-pane", path = &path) } else { tr!("a11y-right-pane", path = &path) }
        });

        // Columns are as wide as the text they hold, unless dragged wider or narrower.
        let (fit_size, fit_date) = ui.ctx().fonts_mut(|f| {
            let mut w = |s: &str| f.layout_no_wrap(s.to_string(), small.clone(), Color32::WHITE).size().x;
            (w("888.8 MB") + 16.0, w("8888-88-88 88:88").max(w(&tr!("column-modified")) + 14.0) + 28.0)
        });
        let date = set.date.unwrap_or(fit_date);
        let widths = ColWidths {
            size: set.size.unwrap_or(fit_size),
            date,
            // Too narrow for the time: show the day alone.
            date_format: if date < fit_date - 16.0 { "%Y-%m-%d" } else { "%Y-%m-%d %H:%M" },
        };

        // --- column headers ---
        let (head_rect, _) = ui.allocate_exact_size(vec2(full_w, theme::row_height(body_size)), Sense::hover());
        let cols = columns(head_rect, &widths);
        for (rect, key, label, left) in [
            (cols.0, SortKey::Name, tr!("column-name"), true),
            (cols.1, SortKey::Size, tr!("column-size"), false),
            (cols.2, SortKey::Modified, tr!("column-modified"), false),
        ] {
            let r = ui.interact(rect, egui::Id::unique(("head", idx, key as u8)), Sense::click());
            // The Name column also stands for "type" (sorting by type keeps names in view).
            let here = |k: SortKey| k == key || (left && k == SortKey::Extension);
            let sorted = here(pane.sort);
            let second = pane.then.filter(|(k, _)| !sorted && here(*k));
            // Leave room on the right of right-aligned labels for the sort arrow (and the "2").
            let (x, align) = if left {
                (rect.left() + name_indent(body_size), Align2::LEFT_CENTER)
            } else {
                (rect.right() - if sorted { 16.0 } else if second.is_some() { 26.0 } else { 4.0 }, Align2::RIGHT_CENTER)
            };
            let color = if r.hovered() || sorted { theme::c().text } else { theme::c().dim };
            let shown = match (left, pane.sort, pane.then) {
                (true, SortKey::Extension, _) => tr!("column-name-by-type"),
                (true, _, Some((SortKey::Extension, _))) => tr!("column-name-then-type"),
                _ => label.clone(),
            };
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            let text_rect = painter.text(pos2(x, rect.center().y), align, shown, small.clone(), color);
            let arrow_at = pos2(text_rect.right() + 8.0, rect.center().y);
            if sorted {
                sort_arrow(&painter, arrow_at, pane.ascending, color);
            } else if let Some((_, up)) = second {
                // The second sort: a dimmer arrow with a small 2.
                let dim = theme::c().dim;
                sort_arrow(&painter, arrow_at, up, dim);
                let tiny = FontId::proportional(small.size * 0.75);
                painter.text(arrow_at + vec2(5.0, -2.0), Align2::LEFT_CENTER, "2", tiny, dim);
            }
            let r = r.on_hover_text(tr!("column-tip"));
            if r.clicked() {
                actions.push(Action::Activate(idx));
                if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                    actions.push(Action::RunId(match key {
                        SortKey::Name => "then_sort_name",
                        SortKey::Size => "then_sort_size",
                        SortKey::Modified => "then_sort_modified",
                        SortKey::Extension => "then_sort_extension",
                    }));
                } else {
                    pane.set_sort(key);
                }
            }
        }
        column_handles(ui, head_rect, &cols, set, idx, actions);
        ui.painter().hline(head_rect.x_range(), head_rect.bottom(), Stroke::new(1.0_f32, theme::c().border));

        // --- the list ---
        let footer_h = 22.0;
        let row_h = theme::row_height(body_size);
        // The list fills the room down to the footer; the last row may be cut off
        // (scrolling to the cursor always shows its row whole). It stops a few
        // pixels short of the footer's line, so the line never crosses a name.
        let gap = 4.0;
        let list_h = (ui.available_height() - footer_h - gap).max(row_h);
        let n = pane.entries.len();
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("list", idx))
            .auto_shrink([false, false])
            .max_height(list_h)
            .min_scrolled_height(list_h);
        if pane.scroll_to_cursor || pane.scroll_to.is_some() {
            // Scroll just enough to keep the cursor row visible.
            let off = if pane.scroll_to_cursor { pane.offset_showing_cursor(row_h) } else { pane.scroll_to.unwrap_or_default() };
            area = area.vertical_scroll_offset(off.max(0.0));
            pane.scroll_to_cursor = false;
            pane.scroll_to = None;
        }
        let out = area.show_rows(ui, row_h, n.max(1), |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            if n == 0 {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                let (msg, color) = match &pane.error {
                    Some(e) => (e.clone(), theme::c().error),
                    None => (tr!("folder-empty"), theme::c().dim),
                };
                ui.painter().text(pos2(rect.left() + name_indent(body_size), rect.center().y), Align2::LEFT_CENTER, msg, small.clone(), color);
                return;
            }
            pane.cursor_rect = None;
            for i in range {
                row_ui(ui, pane, i, idx, active && keys, on_stack, &font, &small, &widths, row_h, actions);
            }
        });
        pane.scroll_offset = out.state.clamped_offset().y;
        pane.view_height = out.inner_rect.height();
        pane.list_rect = Some(out.inner_rect);

        // --- footer ---
        ui.add_space(gap);
        let (foot_rect, _) = ui.allocate_exact_size(vec2(full_w, footer_h), Sense::hover());
        ui.painter().hline(foot_rect.x_range(), foot_rect.top(), Stroke::new(1.0_f32, theme::c().border));
        pane.count_folders();
        let (dirs, files, sel, bytes, counting) = pane.summary();
        let text = if sel > 0 {
            // While folders are still being counted, the size so far, with "…".
            let size = if counting { format!("{}…", human_size(bytes)) } else { human_size(bytes) };
            tr!("footer-selected", selected = sel, count = dirs + files, size = size)
        } else {
            format!("{}, {}", tr!("count-folders", count = dirs), tr!("count-files", count = files))
        };
        let hidden = if pane.show_hidden { String::new() } else { format!("   {}", tr!("footer-hidden")) };
        let (text, hidden) = match (pane.loading_path(), pane.counting_all_left()) {
            (Some(p), _) => (format!("{}  {}", tr!("footer-loading", path = crate::app::tilde(p)), tr!("footer-esc-stops")), String::new()),
            (None, Some(left)) => (format!("{}  {}", tr!("footer-counting", left = left), tr!("footer-esc-stops")), String::new()),
            (None, None) => (text, hidden),
        };
        // The Ctrl+S filter comes first, with a text cursor while it's being typed.
        let mut x = foot_rect.left() + 10.0;
        if pane.filtering || !pane.filter.is_empty() {
            let typing = if pane.filtering { "▏" } else { "" };
            let r = ui.painter().text(
                pos2(x, foot_rect.center().y),
                Align2::LEFT_CENTER,
                format!("{}{typing}", tr!("footer-filter", text = &pane.filter)),
                small.clone(),
                theme::c().accent,
            );
            x = r.right() + 14.0;
        }
        let hidden = if pane.filter.is_empty() { hidden } else { format!("   {}", tr!("footer-esc-shows-all")) };
        let left = ui.painter().text(
            pos2(x, foot_rect.center().y),
            Align2::LEFT_CENTER,
            format!("{text}{hidden}"),
            small.clone(),
            if sel > 0 { theme::c().selected } else { theme::c().dim },
        );
        // Free space on this drive at the right, when there's room for it
        // beside what's at the left (that comes first).
        if let Some((free, total)) = pane.disk_space(ui.ctx()) {
            let text = tr!("places-free-of", free = human_size(free), total = human_size(total));
            let galley = ui.painter().layout_no_wrap(text, small.clone(), theme::c().dim);
            let at = pos2(foot_rect.right() - 10.0 - galley.size().x, foot_rect.center().y - galley.size().y / 2.0);
            if at.x > left.right() + 20.0 {
                ui.painter().galley(at, galley, theme::c().dim);
            }
        }
    });
    if resp.response.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
        actions.push(Action::Activate(idx));
    }
    // Files dragged over from the other pane (or from another app) go into this
    // pane's folder. Folder rows take drops themselves (see `row_ui`).
    let from_other = |p: &DragPayload| p.from != idx;
    let incoming = resp.response.dnd_hover_payload::<DragPayload>().is_some_and(|p| from_other(&p))
        || (resp.response.contains_pointer() && ui.input(|i| !i.raw.hovered_files.is_empty()));
    if incoming && pane.archive.is_none() {
        ui.painter().rect_stroke(resp.response.rect, 0.0, Stroke::new(2.0_f32, theme::c().accent), egui::StrokeKind::Inside);
    }
    if let Some(p) = resp.response.dnd_release_payload::<DragPayload>().filter(|p| from_other(p)) {
        let mv = ui.input(|i| i.modifiers.shift);
        actions.push(Action::Drop { from: (p.from != FROM_VIEWER).then_some(p.from), to: idx, paths: p.paths.clone(), dest: pane.path.clone(), mv });
    }
}

/// While files are dragged, a small label by the pointer says what's dragged, and
/// the pointer says whether a drop copies (with a plus) or moves (Shift held),
/// like Double Commander. The label never changes size, so it doesn't jump.
/// (egui itself cancels the drag on Escape or a release over nothing. During a
/// drag run by the desktop, the desktop draws the pointer; see `native_drag.rs`.)
fn drag_label(ctx: &egui::Context) {
    let Some(p) = egui::DragAndDrop::payload::<DragPayload>(ctx) else { return };
    let Some(pos) = ctx.pointer_interact_pos() else { return };
    let mv = ctx.input(|i| i.modifiers.shift);
    ctx.set_cursor_icon(if mv { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Copy });
    let what = crate::app::describe(&p.paths);
    egui::Area::new(egui::Id::unique("drag_label"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos + vec2(16.0, 12.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(theme::c().header).show(ui, |ui| {
                ui.label(egui::RichText::new(what).color(theme::c().text));
            });
        });
}

/// The home folder, as a real path (it may be reached through a link, e.g.
/// /home -> /var/home), so it matches the panes' paths.
fn home_dir() -> Option<&'static Path> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| dirs::home_dir().map(|h| std::fs::canonicalize(&h).unwrap_or(h))).as_deref()
}

/// The clickable folder path at the top of a pane (Ctrl+L to type one).
fn path_bar(ui: &mut egui::Ui, pane: &mut Pane, idx: usize, active: bool, bookmarked: bool, w: f32, actions: &mut Vec<Action>) {
    let (bar_rect, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    ui.painter().rect_filled(bar_rect, 0.0, theme::c().header);
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect.shrink2(vec2(8.0, 3.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if let Some(text) = &mut pane.editing_path {
        let r = bar.add(egui::TextEdit::singleline(text).id(egui::Id::unique(("path_edit", idx))).desired_width(f32::INFINITY));
        let (enter, esc) = bar.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if r.lost_focus() || esc {
            if enter && !esc {
                actions.push(Action::Navigate(idx, crate::app::expand_tilde(text.trim())));
            }
            pane.editing_path = None;
        } else if !r.has_focus() {
            r.request_focus();
        }
        return;
    }
    if let Some(r) = &pane.results {
        let n = pane.entries.iter().filter(|e| !e.is_up()).count();
        let title = if r.flat {
            let all = tr!("flat-title", folder = crate::app::tilde(&r.root), count = n);
            if r.cut { format!("{all}  {}", tr!("flat-cut", limit = FLAT_LIMIT)) } else { all }
        } else {
            format!("🔍  {}", tr!("results-title", text = &r.query, folder = crate::app::tilde(&r.root), count = n))
        };
        let text = egui::RichText::new(title)
            .color(if active { theme::c().text } else { theme::c().dim });
        let b = bar.add(egui::Button::new(text).frame(false)).on_hover_text(tr!("results-back"));
        if b.clicked() {
            actions.push(Action::Navigate(idx, r.root.clone()));
        }
        return;
    }
    // The start of a long path scrolls out of sight; hovering shows all of it.
    let cut_id = egui::Id::unique(("crumbs_cut", idx));
    let cut = ui.ctx().data(|d| d.get_temp::<bool>(cut_id)).unwrap_or(false);
    let whole = crate::app::tilde(&pane.path);
    let out = egui::ScrollArea::horizontal()
        .id_salt(("crumbs", idx))
        .stick_to_right(true)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut bar, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let parts: Vec<PathBuf> = pane.path.ancestors().map(Path::to_path_buf).collect();
                let n = parts.len();
                // Inside the home folder the path starts at "~" (like everywhere else in
                // Duopane), rather than spelling out /home/<name>.
                let home = home_dir().filter(|h| pane.path.starts_with(h) && h.parent().is_some());
                let skip = home.map_or(0, |h| h.ancestors().count() - 1);
                for (i, p) in parts.into_iter().rev().enumerate().skip(skip) {
                    let label = if i == 0 {
                        "/".to_string()
                    } else if i == skip {
                        "~".to_string()
                    } else {
                        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    };
                    let last = i + 1 == n;
                    let color = if last && active { theme::c().text } else { theme::c().dim };
                    let mut text = egui::RichText::new(label).color(color);
                    if last {
                        text = text.strong();
                    }
                    let b = ui.add(egui::Button::new(text).frame(false));
                    let b = if cut { b.on_hover_text(&whole) } else { b };
                    if b.clicked() {
                        actions.push(Action::Navigate(idx, p.clone()));
                    }
                    if !last && i > 0 {
                        ui.label(egui::RichText::new("›").color(theme::c().dim));
                    }
                }
                if bookmarked {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("★").color(theme::c().selected)).on_hover_text(tr!("bookmarked"));
                }
            });
        });
    let cut_now = out.content_size.x > out.inner_rect.width() + 0.5;
    if cut_now != cut {
        ui.ctx().data_mut(|d| d.insert_temp(cut_id, cut_now));
    }
}

/// A file row's tooltip: kind, size, date, and where a link points.
fn file_tip(e: &crate::pane::Entry, whole_name: bool, in_archive: bool) -> String {
    let mut lines = Vec::new();
    if whole_name {
        lines.push(e.name.clone());
    }
    let kind = crate::quickview::kind(&e.path, e.is_dir);
    lines.push(if e.is_dir { kind } else { format!("{kind}, {}", human_size(e.size)) });
    if let Some(t) = e.modified {
        let dt: chrono::DateTime<chrono::Local> = t.into();
        lines.push(tr!("tip-modified", date = dt.format("%Y-%m-%d %H:%M").to_string()));
    }
    if e.is_symlink && !in_archive {
        if let Ok(to) = std::fs::read_link(&e.path) {
            lines.push(tr!("tip-link", target = to.display().to_string()));
        }
    }
    lines.join("\n")
}

/// The right-click menu of a file or folder (also Shift+Enter), as command IDs and
/// titles. "Open" names the app Enter will use.
pub(crate) fn row_menu(name: &str, is_dir: bool, in_archive: bool) -> Vec<(&'static str, String)> {
    let mut items = Vec::new();
    if is_dir {
        items.push(("open", tr!("menu-open")));
    } else if !in_archive && crate::archive::is_archive(std::path::Path::new(name)) {
        // Enter steps inside; the archive app is one item further down.
        items.push(("open", tr!("menu-open-inside")));
        let app = crate::open_with::default_app(name, false).map_or_else(|| tr!("menu-system-app"), |a| a.name.clone());
        items.push(("open_external", tr!("menu-open-in", app = &app)));
    } else {
        items.push(("open", crate::open_with::default_app(name, false).map_or_else(|| tr!("menu-open"), |a| tr!("menu-open-in", app = &a.name))));
    }
    items.extend(ROW_MENU.iter().map(|&(id, t)| (id, tr(t))));
    if !is_dir {
        items.push(("checksum", tr!("menu-checksum")));
    }
    items.push(("properties", tr!("menu-properties")));
    items
}

/// Command IDs and their text keys.
const ROW_MENU: &[(&str, &str)] = &[
    ("open_with", "menu-open-with"),
    ("edit", "menu-edit"),
    ("rename", "menu-rename"),
    ("copy_in_place", "menu-copy-in-place"),
    ("make_link", "menu-make-link"),
    ("copy", "menu-copy"),
    ("move", "menu-move"),
    ("clip_copy", "menu-clip-copy"),
    ("clip_cut", "menu-clip-cut"),
    ("clip_paste", "menu-clip-paste"),
    ("copy_path", "menu-copy-path"),
    ("drag_out", "menu-drag-out"),
    ("pack", "menu-pack"),
    ("unpack", "menu-unpack"),
    ("delete", "menu-delete"),
];

#[allow(clippy::too_many_arguments)]
fn row_ui(
    ui: &mut egui::Ui,
    pane: &mut Pane,
    i: usize,
    idx: usize,
    active: bool,
    on_stack: &HashSet<&Path>,
    font: &FontId,
    small: &FontId,
    widths: &ColWidths,
    row_h: f32,
    actions: &mut Vec<Action>,
) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click_and_drag());
    let Some(e) = pane.entries.get(i) else { return };
    let selected = pane.selected.contains(&e.name);
    let stacked = !e.is_up() && on_stack.contains(e.path.as_path());
    let painter = ui.painter_at(rect);
    let bg = rect.shrink2(vec2(2.0, 0.0));
    if let Some(stripe) = theme::c().stripe.filter(|_| i % 2 == 1) {
        painter.rect_filled(rect, 0.0, stripe);
    }
    // On a bright bar (see `Theme::cursor_text`) the text goes dark, except a
    // selected item's, which keeps the selection colour.
    let bright_bar = i == pane.cursor && active && theme::c().cursor_text.is_some();
    if i == pane.cursor {
        painter.rect_filled(bg, 0.0, if active { theme::c().cursor } else { theme::c().cursor_inactive });
        if active && selected && theme::c().cursor_frame {
            painter.rect_stroke(bg, 0.0, Stroke::new(2.0_f32, theme::c().selected), egui::StrokeKind::Inside);
        }
    } else if selected {
        painter.rect_filled(bg, 0.0, theme::c().selected.gamma_multiply(0.12));
    } else if r.hovered() {
        painter.rect_filled(bg, 0.0, theme::c().text.gamma_multiply(0.05));
    }
    // On the stack: a mark down the left edge, apart from the colours, which
    // already tell selection and kinds of file.
    if stacked {
        let mark = Rect::from_min_size(pos2(bg.left(), rect.top() + 3.0), vec2(3.0, rect.height() - 6.0));
        painter.rect_filled(mark, 1.0, if bright_bar { theme::on_bar(theme::c().accent) } else { theme::c().accent });
    }
    let kind = || theme::name_color(&e.name, e.executable);
    let color = if selected {
        theme::c().selected
    } else if e.is_dir {
        theme::c().folder
    } else if e.is_symlink {
        theme::c().symlink
    } else {
        kind().unwrap_or(theme::c().text)
    };
    let dim = if bright_bar { theme::on_bar(theme::c().dim) } else { theme::c().dim };
    let color = if bright_bar && !selected { theme::on_bar(color) } else { color };
    let y = rect.center().y;
    let (c_name, c_size, c_date) = columns(rect, widths);
    match theme::icon_font(ui.ctx(), font.size) {
        Some(icons) => {
            let icon = crate::icons::icon(&e.name, e.is_dir, e.executable, e.is_symlink);
            painter.text(pos2(c_name.left() + 8.0, y), Align2::LEFT_CENTER, icon, icons, color.gamma_multiply(0.85));
        }
        None => {
            painter.text(pos2(c_name.left() + 8.0, y), Align2::LEFT_CENTER, if e.is_dir { "🗀" } else { "🗋" }, font.clone(), color.gamma_multiply(0.8));
        }
    }
    let name_x = c_name.left() + name_indent(font.size);
    let suffix = if e.is_symlink { " ↗" } else { "" };
    let (shown, truncated) = fit_name(ui, &e.name, suffix, e.is_dir, c_name.right() - name_x - 4.0, font);
    painter.with_clip_rect(c_name).text(pos2(name_x, y), Align2::LEFT_CENTER, shown, font.clone(), color);
    // What it is, in short (the whole name too, when it doesn't fit).
    let r = if e.is_up() {
        r
    } else {
        r.on_hover_ui(|ui| {
            ui.label(file_tip(e, truncated, pane.archive.is_some()));
            if stacked {
                ui.label(egui::RichText::new(tr!("on-the-stack")).color(theme::c().accent));
            }
        })
    };
    // Read out by screen readers.
    crate::a11y::row(
        &r,
        || {
            if e.is_up() {
                return tr!("a11y-up");
            }
            let stack = if stacked { format!(", {}", tr!("on-the-stack")) } else { String::new() };
            format!("{}, {}{stack}", e.name, file_tip(e, false, pane.archive.is_some()).replace('\n', ", "))
        },
        Some(selected),
    );
    let size = if !e.is_dir {
        Some(human_size(e.size))
    } else {
        // Folders once counted (selected, or all with Alt+Shift+Enter).
        match pane.folder_size(&e.path) {
            (Some(n), _) => Some(human_size(n)),
            (None, true) => Some("…".to_string()),
            (None, false) => None,
        }
    };
    if let Some(s) = size {
        painter.with_clip_rect(c_size).text(pos2(c_size.right() - 4.0, y), Align2::RIGHT_CENTER, s, small.clone(), dim);
    }
    if let Some(t) = e.modified {
        let dt: chrono::DateTime<chrono::Local> = t.into();
        let s = dt.format(widths.date_format).to_string();
        painter.with_clip_rect(c_date).text(pos2(c_date.right() - 4.0, y), Align2::RIGHT_CENTER, s, small.clone(), dim);
    }

    // Dragging a selected row takes the whole selection; any other row goes alone.
    if r.drag_started() {
        let paths = if selected { pane.targets() } else if e.is_up() { Vec::new() } else { vec![e.path.clone()] };
        if !paths.is_empty() {
            egui::DragAndDrop::set_payload(ui.ctx(), DragPayload { from: idx, paths });
        }
    }
    // A folder row takes a drop into that folder ("..": into the parent).
    if e.is_dir {
        let into_itself = |p: &DragPayload| p.paths.contains(&e.path);
        if r.dnd_hover_payload::<DragPayload>().is_some_and(|p| !into_itself(&p)) {
            painter.rect_stroke(bg, 0.0, Stroke::new(2.0_f32, theme::c().accent), egui::StrokeKind::Inside);
        }
        if let Some(p) = r.dnd_release_payload::<DragPayload>().filter(|p| !into_itself(p)) {
            let mv = ui.input(|i| i.modifiers.shift);
            actions.push(Action::Drop { from: (p.from != FROM_VIEWER).then_some(p.from), to: idx, paths: p.paths.clone(), dest: e.path.clone(), mv });
        }
    }
    if r.clicked() {
        actions.push(Action::Activate(idx));
        let m = ui.input(|inp| inp.modifiers);
        if m.command || m.ctrl {
            pane.toggle_selected(i);
        } else if m.shift {
            let c = pane.cursor;
            pane.select_range(c, i);
        }
        pane.cursor = i;
    }
    if r.double_clicked() {
        pane.cursor = i;
        actions.push(Action::RunId("open"));
    }
    if r.secondary_clicked() {
        pane.cursor = i;
        actions.push(Action::Activate(idx));
    }
    if i == pane.cursor {
        // Where the keyboard's menu (Shift+Enter) opens.
        pane.cursor_rect = Some(bg.intersect(ui.clip_rect()));
        if active {
            crate::a11y::cursor(ui.ctx(), r.id, false);
        }
    }
    r.context_menu(|ui| {
        let Some(e) = pane.entries.get(i) else { return };
        for (id, title) in row_menu(&e.name, e.is_dir, pane.archive.is_some()) {
            if ui.button(title).clicked() {
                actions.push(Action::RunId(id));
                ui.close();
            }
        }
    });
}

/// The size of a line of text (a small button is exactly this tall).
/// Sizes `fit_keys` works with: a button's padding, the gap between items, the
/// narrowest a label may be cut to, and the room for "…".
#[derive(Clone, Copy)]
struct KeySizes {
    pad: f32,
    gap: f32,
    min_label: f32,
    more: f32,
}

/// The compact key bar: button padding (each side) and gap between items.
const COMPACT_PAD: f32 = 3.0;
const COMPACT_GAP: f32 = 3.0;

/// How the key bar fits its width.
#[derive(Clone, Copy, Debug, PartialEq)]
enum KeyFit {
    /// Key and label pairs, with `space` after each, labels cut to `max_label`
    /// (infinite when none needs cutting); `compact`: with less padding and gaps.
    Labels { space: f32, max_label: f32, compact: bool },
    /// Only the keys, as buttons (the label shows on hover); the first `shown`
    /// of them, the rest behind "…".
    KeysOnly { shown: usize },
}

/// Shrinks the key bar step by step so every key stays: first the spacing
/// between pairs, then the padding in the buttons and the gaps, then the
/// labels (the longest cut first, so short ones stay whole), and only then do
/// the labels go and the keys become the buttons. `keys` and `labels` are the
/// widths of the key names (small text) and the labels.
fn fit_keys(avail: f32, keys: &[f32], labels: &[f32], sz: KeySizes) -> KeyFit {
    for (space, compact) in [(8.0, false), (2.0, false), (2.0, true)] {
        if labels_width(keys, labels, f32::INFINITY, space, compact, sz) <= avail {
            return KeyFit::Labels { space, max_label: f32::INFINITY, compact };
        }
    }
    // The widest every label may be so they all fit: shorter ones keep their width.
    let fits = |cap: f32| labels_width(keys, labels, cap, 2.0, true, sz) <= avail;
    let (mut lo, mut hi) = (0.0f32, labels.iter().cloned().fold(0.0, f32::max));
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if fits(lo) && lo >= sz.min_label {
        return KeyFit::Labels { space: 2.0, max_label: lo, compact: true };
    }
    let shown = (0..=keys.len()).rev().find(|&n| keys_width(&keys[..n]) + if n < keys.len() { sz.more } else { 0.0 } <= avail).unwrap_or(0);
    KeyFit::KeysOnly { shown }
}

/// How wide `draw_keys` draws the pairs: each is key, gap, button (label and
/// padding), with `space` and a gap between pairs. Labels wider than `cap` are cut to it.
fn labels_width(keys: &[f32], labels: &[f32], cap: f32, space: f32, compact: bool, sz: KeySizes) -> f32 {
    let (pad, gap) = if compact { (COMPACT_PAD * 2.0, COMPACT_GAP) } else { (sz.pad, sz.gap) };
    let n = keys.len() as f32;
    let each: f32 = keys.iter().zip(labels).map(|(k, l)| k + l.min(cap) + pad + gap).sum();
    each + (n - 1.0).max(0.0) * (gap + space)
}

/// How wide `draw_keys` draws bare keys: buttons, with a gap and 2 points between.
fn keys_width(keys: &[f32]) -> f32 {
    let n = keys.len() as f32;
    keys.iter().map(|k| k + COMPACT_PAD * 2.0).sum::<f32>() + (n - 1.0).max(0.0) * (COMPACT_GAP + 2.0)
}

/// How wide each button of the key bar is drawn so the bar fills `avail`:
/// the room left over goes first to the narrowest buttons, so they come out
/// alike when there's enough, and the wide ones never shrink.
fn button_widths(avail: f32, keys: &[f32], labels: &[f32], fit: KeyFit, sz: KeySizes) -> Vec<f32> {
    let (own, used): (Vec<f32>, f32) = match fit {
        KeyFit::Labels { space, max_label, compact } => {
            let pad = if compact { COMPACT_PAD * 2.0 } else { sz.pad };
            (labels.iter().map(|l| l.min(max_label) + pad).collect(), labels_width(keys, labels, max_label, space, compact, sz))
        }
        KeyFit::KeysOnly { shown } => {
            let more = if shown < keys.len() { sz.more } else { 0.0 };
            (keys[..shown].iter().map(|k| k + COMPACT_PAD * 2.0).collect(), keys_width(&keys[..shown]) + more)
        }
    };
    // Half a point short, so rounding never pushes the bar past the edge.
    let total = own.iter().sum::<f32>() + (avail - used - 0.5).max(0.0);
    // The width `w` that, given to every button narrower than it, uses up the room.
    let filled = |w: f32| own.iter().map(|o| o.max(w)).sum::<f32>();
    let (mut lo, mut hi) = (0.0f32, total);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if filled(mid) <= total {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    own.iter().map(|o| o.max(lo)).collect()
}

/// Draws the key bar's key and label pairs as `fit` says (`labels`: the
/// labels' widths, `buttons`: how wide to make each button); returns which
/// one was clicked.
fn draw_keys(ui: &mut egui::Ui, pairs: &[(&str, &str)], labels: &[f32], fit: KeyFit, buttons: &[f32]) -> Option<usize> {
    let th = theme::c();
    let body = egui::TextStyle::Body.resolve(ui.style());
    if !matches!(fit, KeyFit::Labels { compact: false, .. }) {
        ui.spacing_mut().button_padding.x = COMPACT_PAD;
        ui.spacing_mut().item_spacing.x = COMPACT_GAP;
    }
    let mut clicked = None;
    for (i, &(k, label)) in pairs.iter().enumerate() {
        let r = match fit {
            KeyFit::Labels { space, max_label, .. } => {
                if i > 0 {
                    ui.add_space(space);
                }
                ui.label(egui::RichText::new(k).color(th.dim).small());
                let shown = if labels[i] > max_label { elide(ui, label, &body, max_label) } else { label.to_string() };
                let cut = shown != label;
                let r = centred_button(ui, egui::Button::new(shown).small(), buttons.get(i));
                if cut { r.on_hover_text(label) } else { r }
            }
            KeyFit::KeysOnly { shown } => {
                if i >= shown {
                    ui.label(egui::RichText::new("…").color(th.dim));
                    break;
                }
                if i > 0 {
                    ui.add_space(2.0);
                }
                centred_button(ui, egui::Button::new(egui::RichText::new(k).small()), buttons.get(i)).on_hover_text(label)
            }
        };
        if r.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A button at least `width` wide, its text in the middle.
fn centred_button(ui: &mut egui::Ui, button: egui::Button, width: Option<&f32>) -> egui::Response {
    let Some(&w) = width else { return ui.add(button) };
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Center);
    ui.with_layout(layout, |ui| ui.add(button.min_size(egui::vec2(w, 0.0)))).inner
}

/// `text` cut with "…" to at most `max_w` wide (at least one letter stays).
fn elide(ui: &egui::Ui, text: &str, font: &FontId, max_w: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
        if width_height(ui, &s, font).0 <= max_w {
            return s;
        }
    }
    chars.first().map(|c| format!("{c}…")).unwrap_or_default()
}

fn width_height(ui: &egui::Ui, text: &str, font: &FontId) -> (f32, f32) {
    let s = ui.ctx().fonts_mut(|f| f.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size());
    (s.x, s.y)
}

/// Shortens a name to fit `max_w`, cutting the start of the name so the end and the
/// extension stay visible ("holiday-pho…summer.jpg"). Returns (text, was shortened).
pub(crate) fn fit_name(ui: &egui::Ui, name: &str, suffix: &str, is_dir: bool, max_w: f32, font: &FontId) -> (String, bool) {
    let width = |s: &str| ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x);
    let full = format!("{name}{suffix}");
    if max_w <= 0.0 || width(&full) <= max_w {
        return (full, false);
    }
    let chars: Vec<char> = name.chars().collect();
    // Keep the extension (files only) plus a few characters before it.
    let ext_len = if is_dir {
        0
    } else {
        name.rfind('.').filter(|&i| i > 0).map(|i| name[i..].chars().count()).unwrap_or(0)
    };
    let build = |head: usize, tail: usize| -> String {
        let h: String = chars[..head].iter().collect();
        let t: String = chars[chars.len() - tail..].iter().collect();
        format!("{h}…{t}{suffix}")
    };
    // The most characters of the start that fit while keeping `tail` characters of the end.
    let best_head = |tail: usize| -> Option<usize> {
        if width(&build(0, tail)) > max_w {
            return None;
        }
        let (mut lo, mut hi) = (0usize, chars.len().saturating_sub(tail));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if width(&build(mid, tail)) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        Some(lo)
    };
    // Prefer keeping a bit of the end with the extension; when space is tight keep
    // fewer end characters (down to just the extension) so the start stays readable.
    let len = chars.len();
    let mut tails = vec![(ext_len + 6).min(len), (ext_len + 2).min(len), ext_len.min(len)];
    tails.dedup();
    for &tail in &tails {
        if let Some(head) = best_head(tail) {
            if head >= 4.min(len - tail) {
                return (build(head, tail), true);
            }
        }
    }
    // Very little room: as much of the start as fits, then the extension if possible.
    for &tail in tails.iter().rev() {
        if let Some(head) = best_head(tail) {
            return (build(head, tail), true);
        }
    }
    let (mut lo, mut hi) = (0usize, len);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect();
        if width(&format!("{t}…")) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (format!("{}…", chars[..lo].iter().collect::<String>()), true)
}

/// A small triangle pointing up (ascending) or down.
fn sort_arrow(painter: &egui::Painter, c: egui::Pos2, up: bool, color: Color32) {
    let (w, h) = (4.0, 3.5);
    let pts = if up {
        vec![pos2(c.x - w, c.y + h), pos2(c.x + w, c.y + h), pos2(c.x, c.y - h)]
    } else {
        vec![pos2(c.x - w, c.y - h), pos2(c.x + w, c.y - h), pos2(c.x, c.y + h)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Where names start, leaving room for the icon at any text size.
fn name_indent(font_size: f32) -> f32 {
    10.0 + font_size * 1.3
}

/// Widths of the size and date columns, and how dates are written.
struct ColWidths {
    size: f32,
    date: f32,
    date_format: &'static str,
}

/// The narrowest a column can be dragged, and the least room left for names.
const MIN_COLUMN: f32 = 20.0;
const MIN_NAMES: f32 = 80.0;

/// The edges between the header's columns: dragging one sets the width of the
/// column on its right (names take what's left); a double click fits it to its text.
fn column_handles(ui: &mut egui::Ui, head: egui::Rect, cols: &(egui::Rect, egui::Rect, egui::Rect), set: &mut ColumnWidths, idx: usize, actions: &mut Vec<Action>) {
    let right = head.right() - 6.0;
    for (n, x) in [(0, cols.1.left()), (1, cols.2.left())] {
        let handle = egui::Rect::from_center_size(pos2(x, head.center().y), vec2(8.0, head.height()));
        let r = ui.interact(handle, egui::Id::unique(("column_edge", idx, n)), Sense::click_and_drag());
        let strong = r.hovered() || r.dragged();
        let color = if strong { theme::c().text.gamma_multiply(0.6) } else { theme::c().border };
        ui.painter().vline(x, head.y_range().shrink(head.height() * 0.25), Stroke::new(1.0_f32, color));
        if strong {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if r.dragged() {
            if let Some(p) = r.interact_pointer_pos() {
                let room = right - head.left() - MIN_NAMES - 8.0;
                if n == 0 {
                    let most = (room - (right - cols.2.left())).max(MIN_COLUMN);
                    set.size = Some((cols.2.left() - p.x).clamp(MIN_COLUMN, most).round());
                } else {
                    let most = (room - cols.1.width()).max(MIN_COLUMN);
                    set.date = Some((right - p.x).clamp(MIN_COLUMN, most).round());
                }
            }
        }
        if r.double_clicked() {
            if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                actions.push(Action::RunId("reset_layout"));
            }
            if n == 0 {
                set.size = None;
            } else {
                set.date = None;
            }
        }
        let _ = r.on_hover_text_at_pointer(tr!("column-edge-tip"));
    }
}

/// Splits a row into the name, size and date columns.
fn columns(rect: egui::Rect, w: &ColWidths) -> (egui::Rect, egui::Rect, egui::Rect) {
    let date_left = rect.right() - w.date - 6.0;
    let size_left = date_left - w.size;
    let name = egui::Rect::from_min_max(rect.min, pos2((size_left - 8.0).max(rect.left() + 40.0), rect.bottom()));
    let size = egui::Rect::from_min_max(pos2(size_left, rect.top()), pos2(date_left, rect.bottom()));
    let date = egui::Rect::from_min_max(pos2(date_left, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
    (name, size, date)
}

/// Short names for the function-key bar (other commands use their title):
/// `keybar-<id>` in lang/en.ftl.
fn short_label(id: &str) -> Option<String> {
    const SHORT: &[&str] = &[
        "help",
        "about",
        "rename",
        "view",
        "edit",
        "copy",
        "move",
        "new_folder",
        "new_file",
        "delete",
        "delete_permanently",
        "pack",
        "unpack",
        "places_left",
        "places_right",
        "open_terminal",
        "quit",
        "appearance",
        "sort_name",
        "sort_extension",
        "sort_modified",
        "sort_size",
        "then_sort_name",
        "then_sort_extension",
        "then_sort_modified",
        "then_sort_size",
        "compare",
        "copy_in_place",
    ];
    SHORT.contains(&id).then(|| crate::i18n::tr(&format!("keybar-{}", id.replace('_', "-"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::SortKey;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect};

    /// Draws both panes for one frame (no window needed) with the given input events.
    fn frame(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<Event>) {
        frame_with(ctx, panes, actions, events, egui::Modifiers::NONE);
    }

    fn frame_with(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<Event>, modifiers: egui::Modifiers) {
        // The held keys come as an event now, ahead of the rest.
        let events = std::iter::once(Event::ModifiersChanged(modifiers)).chain(events).collect();
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let (l, r) = panes.split_at_mut(1);
                let mut widths = ColumnWidths::default();
                ui.columns(2, |cols| {
                    pane_ui(&mut cols[0], &mut l[0], 0, true, true, false, &HashSet::new(), &mut widths, actions);
                    pane_ui(&mut cols[1], &mut r[0], 1, false, true, false, &HashSet::new(), &mut widths, actions);
                });
            });
            drag_label(ctx);
        }).drop_without_applying_deltas();
    }

    /// The footer's right side: free space on the drive, when there's room
    /// beside the counts at the left (never over them).
    #[cfg(unix)]
    #[test]
    fn footer_shows_free_space_when_theres_room() {
        let dir = std::env::temp_dir().join(format!("duopane-space-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let mut pane = Pane::new(&dir, false, false, SortKey::Name, true);
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &crate::settings::Settings::default());
        // The footer's texts, drawn in a pane `w` wide.
        let texts = |pane: &mut Pane, w: f32| -> Vec<String> {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 400.0))), ..Default::default() };
            let out = ctx.run_ui(input, |root| {
                let mut widths = ColumnWidths::default();
                egui::CentralPanel::default().show(root, |ui| pane_ui(ui, pane, 0, true, true, false, &HashSet::new(), &mut widths, &mut Vec::new()));
            });
            let t = out.shapes.iter().filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            }).collect();
            out.drop_without_applying_deltas();
            t
        };
        let free = tr!("places-free-of", free = "", total = "");
        let shows = |t: &[String]| t.iter().any(|s| free.split_whitespace().all(|w| s.contains(w)) && s.contains('B'));
        let start = std::time::Instant::now();
        while !shows(&texts(&mut pane, 700.0)) {
            assert!(start.elapsed() < Duration::from_secs(5), "free space never showed");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!shows(&texts(&mut pane, 230.0)), "too narrow: the counts come first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Presses at `from`, moves in steps to `to`, releases there (Shift held when `shift`).
    fn drag(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, from: Pos2, to: Pos2, shift: bool) {
        let modifiers = egui::Modifiers { shift, ..Default::default() };
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
        frame_with(ctx, panes, actions, vec![Event::PointerMoved(from), button(from, true)], modifiers);
        for k in 1..=5 {
            let p = from + (to - from) * (k as f32 / 5.0);
            frame_with(ctx, panes, actions, vec![Event::PointerMoved(p)], modifiers);
        }
        frame_with(ctx, panes, actions, vec![button(to, false)], modifiers);
        frame(ctx, panes, actions, vec![]);
    }

    /// Going into a folder and back out again leaves the folder on the same row
    /// on screen, not wherever the least scrolling would put it.
    /// `fit_keys` reckons with exactly the width `draw_keys` takes, at every
    /// step (too much, and the bar shrank with room to spare).
    #[test]
    fn key_bar_widths_match_what_is_drawn() {
        let ctx = egui::Context::default();
        let pairs = [("F1", "Help"), ("F2", "Rename"), ("F3", "View"), ("F7", "New folder"), ("F10", "Quit"), ("F12", "Appearance")];
        let fits = [
            KeyFit::Labels { space: 8.0, max_label: f32::INFINITY, compact: false },
            KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: false },
            KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: true },
            KeyFit::Labels { space: 2.0, max_label: 40.0, compact: true },
            KeyFit::KeysOnly { shown: 6 },
        ];
        for fit in fits {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(3000.0, 600.0))), ..Default::default() };
            ctx.run_ui(input, |root| {
                egui::Panel::bottom("keys").show(root, |ui| {
                    ui.horizontal(|ui| {
                        let small = egui::TextStyle::Small.resolve(ui.style());
                        let body = egui::TextStyle::Body.resolve(ui.style());
                        let sz = KeySizes { pad: ui.spacing().button_padding.x * 2.0, gap: ui.spacing().item_spacing.x, min_label: 0.0, more: 0.0 };
                        let keys: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.0, &small).0).collect();
                        let labels: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.1, &body).0).collect();
                        let x0 = ui.cursor().left();
                        draw_keys(ui, &pairs, &labels, fit, &[]);
                        let drawn = ui.min_rect().right() - x0;
                        let reckoned = match fit {
                            KeyFit::Labels { space, max_label, compact } => labels_width(&keys, &labels, max_label, space, compact, sz),
                            KeyFit::KeysOnly { .. } => keys_width(&keys),
                        };
                        // Cut labels end in "…", which may come out a little narrower than the cap.
                        let slack = if matches!(fit, KeyFit::Labels { max_label: 40.0, .. }) { 12.0 } else { 0.5 };
                        assert!(drawn <= reckoned + 0.5 && drawn >= reckoned - slack, "{fit:?}: drawn {drawn}, reckoned {reckoned}");
                    });
                });
            })
            .drop_without_applying_deltas();
        }
    }

    /// The key bar reaches the right edge at any width, whatever step it is
    /// on, with the text of each widened button in its middle.
    #[test]
    fn key_bar_fills_the_width() {
        let ctx = egui::Context::default();
        let pairs = [("F1", "Help"), ("F2", "Rename"), ("F3", "View"), ("F7", "New folder"), ("F10", "Quit"), ("F12", "Appearance")];
        for avail in [2500.0, 900.0, 520.0, 400.0, 300.0, 200.0, 120.0] {
            let mut help = None;
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(3000.0, 600.0))), ..Default::default() };
            let out = ctx.run_ui(input, |root| {
                egui::Panel::bottom("keys").show(root, |ui| {
                    ui.horizontal(|ui| {
                        let small = egui::TextStyle::Small.resolve(ui.style());
                        let body = egui::TextStyle::Body.resolve(ui.style());
                        let sz = KeySizes { pad: ui.spacing().button_padding.x * 2.0, gap: ui.spacing().item_spacing.x, min_label: width_height(ui, "Ab…", &body).0, more: width_height(ui, "…", &body).0 + ui.spacing().item_spacing.x + 4.0 };
                        let keys: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.0, &small).0).collect();
                        let labels: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.1, &body).0).collect();
                        let fit = fit_keys(avail, &keys, &labels, sz);
                        let x0 = ui.cursor().left();
                        draw_keys(ui, &pairs, &labels, fit, &button_widths(avail, &keys, &labels, fit, sz));
                        let drawn = ui.min_rect().right() - x0;
                        // "…" has a little room kept around it.
                        let slack = if matches!(fit, KeyFit::KeysOnly { shown } if shown < pairs.len()) { sz.more } else { 1.5 };
                        assert!(drawn <= avail + 0.5 && drawn >= avail - slack, "{fit:?} at {avail}: drawn {drawn}");
                        if avail == 2500.0 {
                            help = Some(x0);
                        }
                    });
                });
            });
            // The widest pair sets nothing apart at this width: all buttons alike,
            // and "Help" sits in the middle of the first.
            if let Some(x0) = help {
                let texts: Vec<Rect> = out
                    .shapes
                    .iter()
                    .filter_map(|c| match &c.shape {
                        egui::Shape::Text(t) if t.galley.text() == "Help" => Some(t.visual_bounding_rect()),
                        _ => None,
                    })
                    .collect();
                let text = texts[0];
                let cell = (avail - 0.5 - 5.0 * (ctx.global_style().spacing.item_spacing.x + 8.0)) / 6.0;
                assert!(text.center().x > x0 + cell / 2.0 - 10.0, "Help centred in its button: {text:?}, cell {cell}");
            }
            out.drop_without_applying_deltas();
        }
    }

    /// The key bar keeps every key as the window narrows: less space, then
    /// the longest labels cut, then only the keys; it leaves some out only when
    /// even the keys don't fit.
    #[test]
    fn key_bar_shrinks_before_leaving_keys_out() {
        let sz = KeySizes { pad: 16.0, gap: 8.0, min_label: 27.0, more: 15.0 };
        // Measured from the real bar: F1–F10 and F12, Help … Appearance.
        let keys = [9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 14.8, 14.8];
        let labels = [27.0, 47.5, 28.4, 22.8, 29.2, 32.2, 64.7, 31.2, 50.2, 25.6, 69.2];
        let whole = |fit| matches!(fit, KeyFit::Labels { max_label, .. } if max_label == f32::INFINITY);
        // Whole, with these sizes: 969 roomy, 909 tighter, 694 compact.
        assert_eq!(fit_keys(1000.0, &keys, &labels, sz), KeyFit::Labels { space: 8.0, max_label: f32::INFINITY, compact: false });
        assert_eq!(fit_keys(940.0, &keys, &labels, sz), KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: false }, "tighter first");
        assert!(whole(fit_keys(800.0, &keys, &labels, sz)), "then compact, every label whole at 800");
        match fit_keys(650.0, &keys, &labels, sz) {
            KeyFit::Labels { max_label, compact: true, .. } => {
                assert!(max_label < 64.7 && max_label > 30.0, "only the long labels are cut: {max_label}");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(fit_keys(570.0, &keys, &labels, sz), KeyFit::Labels { .. }), "still labels at under half a wide window");
        // Too narrow for two letters each: the keys alone, all of them.
        assert_eq!(fit_keys(500.0, &keys, &labels, sz), KeyFit::KeysOnly { shown: 11 });
        // Too narrow for even that: as many as fit, and "…".
        assert_eq!(fit_keys(150.0, &keys, &labels, sz), KeyFit::KeysOnly { shown: 6 });
    }


    /// What's on the stack gets a mark at the left edge of its row, and
    /// nothing else does.
    #[test]
    fn stacked_items_are_marked() {
        let base = std::env::temp_dir().join(format!("duopane-stackmark-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(base.join(name), b"").unwrap();
        }
        let mut pane = Pane::new(&base, false, false, SortKey::Name, true);
        while pane.is_loading() {
            let _ = pane.poll_loading();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let stacked = base.join("b.txt");
        let ctx = egui::Context::default();
        let marks = |on_stack: &HashSet<&Path>, pane: &mut Pane| {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))), ..Default::default() };
            let out = ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    pane_ui(ui, pane, 0, false, true, false, on_stack, &mut ColumnWidths::default(), &mut Vec::new());
                });
            });
            let n = out
                .shapes
                .iter()
                .filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill == theme::c().accent && (r.rect.width() - 3.0).abs() < 0.01))
                .count();
            out.drop_without_applying_deltas();
            n
        };
        assert_eq!(marks(&HashSet::new(), &mut pane), 0);
        assert_eq!(marks(&HashSet::from([stacked.as_path()]), &mut pane), 1, "just b.txt");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn coming_back_up_keeps_the_folder_in_place() {
        let base = std::env::temp_dir().join(format!("duopane-scrollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for i in 0..120 {
            std::fs::create_dir_all(base.join(format!("folder {i:03}"))).unwrap();
        }
        // The folder we step into scrolls too, but not as far: coming back up, the
        // remembered position is past its end until the longer list has been
        // drawn once. (egui used to spring that back, sending the list racing off.)
        for i in 0..40 {
            std::fs::write(base.join(format!("folder 050/file {i:02}")), b"").unwrap();
        }
        let base = base.canonicalize().unwrap();
        let mut panes = [Pane::new(&base, false, false, SortKey::Name, true), Pane::new(&base, false, false, SortKey::Name, true)];
        let ctx = egui::Context::default();
        crate::theme::no_rubber_band(&ctx);
        let mut actions = Vec::new();
        let settle = |panes: &mut [Pane; 2], actions: &mut Vec<Action>| {
            while panes[0].is_loading() {
                let _ = panes[0].poll_loading();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            for _ in 0..3 {
                frame(&ctx, panes, actions, vec![]);
            }
        };
        settle(&mut panes, &mut actions);
        // Move down a screenful and a half: the cursor ends up at the bottom edge,
        // then scroll so it sits higher up, as after paging back up a little.
        panes[0].set_cursor(60);
        settle(&mut panes, &mut actions);
        panes[0].set_cursor(50);
        settle(&mut panes, &mut actions);
        let before = (panes[0].cursor, panes[0].scroll_offset);
        assert!(before.1 > 0.0, "the list is scrolled");
        assert!(panes[0].cursor_rect.is_some(), "the keyboard menu knows where the cursor row is");
        let name = panes[0].entries[50].name.clone();
        let _ = panes[0].navigate(&base.join(&name));
        settle(&mut panes, &mut actions);
        let _ = panes[0].go_up();
        settle(&mut panes, &mut actions);
        assert_eq!(panes[0].entries[panes[0].cursor].name, name, "the cursor is on the folder we left");
        assert_eq!((panes[0].cursor, panes[0].scroll_offset), before, "and the list is scrolled as it was");
        // A folder entered afresh still starts at the top.
        let _ = panes[0].navigate(&base.join("folder 119"));
        settle(&mut panes, &mut actions);
        assert_eq!(panes[0].scroll_offset, 0.0);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A screen reader hears the folder each pane shows, every row's name and
    /// kind, which rows are selected, and the cursor row as the one in focus.
    #[test]
    fn screen_readers_hear_the_rows() {
        let base = std::env::temp_dir().join(format!("duopane-a11y-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Music")).unwrap();
        std::fs::write(base.join("notes.txt"), b"hello").unwrap();
        let base = base.canonicalize().unwrap();
        let mut panes = [Pane::new(&base, false, false, SortKey::Name, true), Pane::new(&base, false, false, SortKey::Name, true)];
        for p in &mut panes {
            while p.is_loading() {
                let _ = p.poll_loading();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let notes = panes[0].entries.iter().position(|e| e.name == "notes.txt").unwrap();
        panes[0].set_cursor(notes);
        panes[0].toggle_selected(notes);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut actions = Vec::new();
        frame(&ctx, &mut panes, &mut actions, vec![]);
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let (l, r) = panes.split_at_mut(1);
                let mut widths = ColumnWidths::default();
                ui.columns(2, |cols| {
                    pane_ui(&mut cols[0], &mut l[0], 0, true, true, false, &HashSet::new(), &mut widths, &mut actions);
                    pane_ui(&mut cols[1], &mut r[0], 1, false, true, false, &HashSet::new(), &mut widths, &mut actions);
                });
            });
        });
        let tree = out.platform_output.accesskit_update.take().unwrap();
        out.drop_without_applying_deltas();
        let node = |id| tree.nodes.iter().find(|(n, _)| *n == id).map(|(_, n)| n);
        let label = |n: &egui::accesskit::Node| n.label().unwrap_or_default().to_string();
        let focused = node(egui::accesskit_root_id().accesskit_id()).and_then(|r| r.active_descendant()).and_then(node).expect("the cursor row is in focus");
        assert!(label(focused).starts_with("notes.txt, "), "{}", label(focused));
        assert!(label(focused).contains("5 B"), "{}", label(focused));
        assert_eq!(focused.is_selected(), Some(true));
        let rows: Vec<String> = tree.nodes.iter().filter(|(_, n)| n.role() == egui::Role::ListBoxOption).map(|(_, n)| label(n)).collect();
        assert!(rows.iter().any(|r| r.starts_with("Music, ")), "{rows:?}");
        let where_ = crate::app::tilde(&base);
        assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::Role::ListBox && label(n) == tr!("a11y-left-pane", path = &where_)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn drag_rows_between_panes_and_onto_folders() {
        let base = std::env::temp_dir().join(format!("duopane-dnd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("left/sub")).unwrap();
        std::fs::write(base.join("left/b.txt"), b"b").unwrap();
        std::fs::create_dir_all(base.join("right")).unwrap();
        let base = base.canonicalize().unwrap();
        let mut panes = [
            Pane::new(&base.join("left"), false, false, SortKey::Name, true),
            Pane::new(&base.join("right"), false, false, SortKey::Name, true),
        ];
        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        frame(&ctx, &mut panes, &mut actions, vec![]);

        // Rows: "sub" then "b.txt", below the path bar and the column headers.
        let row_h = theme::row_height(ctx.global_style().text_styles[&egui::TextStyle::Body].size);
        let row = |i: usize| pos2(150.0, 8.0 + 30.0 + row_h + (i as f32 + 0.5) * row_h);
        // Make sure the rows are where this test thinks: clicking row 1 puts the cursor there.
        let click = |pressed| Event::PointerButton { pos: row(1), button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row(1)), click(true)]);
        frame(&ctx, &mut panes, &mut actions, vec![click(false)]);
        assert_eq!(panes[0].cursor_entry().unwrap().name, "b.txt");
        actions.clear();

        // b.txt onto the right pane: copy there.
        drag(&ctx, &mut panes, &mut actions, row(1), pos2(750.0, 400.0), false);
        let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { from, to, paths, dest, mv } => Some((*from, *to, paths.clone(), dest.clone(), *mv)), _ => None }).collect();
        assert_eq!(drops, vec![(Some(0), 1, vec![base.join("left/b.txt")], base.join("right"), false)]);
        actions.clear();

        // b.txt onto the "sub" folder row with Shift: move into it.
        drag(&ctx, &mut panes, &mut actions, row(1), row(0), true);
        let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { to, dest, mv, .. } => Some((*to, dest.clone(), *mv)), _ => None }).collect();
        assert_eq!(drops, vec![(0, base.join("left/sub"), true)]);
        actions.clear();

        // Released over its own pane's empty area: nothing happens, and no drag is left hanging.
        drag(&ctx, &mut panes, &mut actions, row(1), pos2(150.0, 450.0), false);
        assert!(!actions.iter().any(|a| matches!(a, Action::Drop { .. })));
        assert!(!egui::DragAndDrop::has_any_payload(&ctx));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Once a drag is in the desktop's hands, egui only sees what
    /// `drag_events_to_input` makes of the desktop's events.
    #[cfg(target_os = "linux")]
    #[test]
    fn drags_run_by_the_desktop() {
        use crate::native_drag::DragEvent;
        let base = std::env::temp_dir().join(format!("duopane-dnd-native-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("left")).unwrap();
        std::fs::write(base.join("left/b.txt"), b"b").unwrap();
        std::fs::create_dir_all(base.join("right")).unwrap();
        let base = base.canonicalize().unwrap();
        let mut panes = [
            Pane::new(&base.join("left"), false, false, SortKey::Name, true),
            Pane::new(&base.join("right"), false, false, SortKey::Name, true),
        ];
        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        frame(&ctx, &mut panes, &mut actions, vec![]);
        let row_h = theme::row_height(ctx.global_style().text_styles[&egui::TextStyle::Body].size);
        let row0 = pos2(150.0, 8.0 + 30.0 + row_h * 1.5);
        let press = |pressed| Event::PointerButton { pos: row0, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        // The desktop's events, as egui input for one frame.
        let desktop = |ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<DragEvent>, dragging: &mut bool| {
            let mut raw = RawInput::default();
            crate::app::drag_events_to_input(events, &mut raw, egui::Modifiers::NONE, 1.0, dragging, &mut false);
            frame(ctx, panes, actions, raw.events);
        };

        for (end, expect_drop) in [(DragEvent::DropOurs { x: 750.0, y: 300.0 }, true), (DragEvent::Ended, false)] {
            actions.clear();
            // Start dragging b.txt in egui; the desktop then takes over (the window
            // loses the pointer), the drag comes back over the right pane, and ends.
            frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0), press(true)]);
            frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0 + vec2(30.0, 0.0))]);
            assert!(egui::DragAndDrop::has_any_payload(&ctx));
            let mut dragging = true;
            desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Leave], &mut dragging);
            desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Motion { x: 700.0, y: 300.0, ours: true }], &mut dragging);
            assert!(egui::DragAndDrop::has_any_payload(&ctx), "the drag survives the desktop taking over");
            if !expect_drop {
                // Dropped in an app on top of ours: the desktop says Leave, then Ended.
                desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Leave], &mut dragging);
            }
            desktop(&ctx, &mut panes, &mut actions, vec![end], &mut dragging);
            frame(&ctx, &mut panes, &mut actions, vec![]);
            let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { to, dest, .. } => Some((*to, dest.clone())), _ => None }).collect();
            if expect_drop {
                assert_eq!(drops, vec![(1, base.join("right"))]);
            } else {
                assert!(drops.is_empty(), "{drops:?}");
            }
            assert!(!dragging);
            assert!(!egui::DragAndDrop::has_any_payload(&ctx), "nothing left hanging");
            // And the next click is an ordinary click again.
            actions.clear();
            frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0), press(true)]);
            frame(&ctx, &mut panes, &mut actions, vec![press(false)]);
            assert!(actions.iter().any(|a| matches!(a, Action::Activate(0))));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Presses at `from`, drags to `to` and lets go, one frame per step, drawing `draw` each time.
    fn drag_across(ctx: &egui::Context, from: Pos2, to: Pos2, mut draw: impl FnMut(&mut egui::Ui)) {
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let steps = [vec![Event::PointerMoved(from)], vec![button(from, true)], vec![Event::PointerMoved(from.lerp(to, 0.5))], vec![Event::PointerMoved(to)], vec![button(to, false)]];
        for events in steps {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), events, ..Default::default() };
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| draw(ui));
            }).drop_without_applying_deltas();
        }
    }

    #[test]
    fn moving_the_pane_divider() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let mut split = 0.5;
        let at = pane_rects(area, split, false).1.center();
        drag_across(&ctx, at, at - vec2(200.0, 0.0), |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut Vec::new()));
        let left = pane_rects(area, split, false).0;
        assert!((left.width() - 297.0).abs() < 2.0, "left pane is {}", left.width());
        // It can't squeeze a pane to nothing.
        let at = pane_rects(area, split, false).1.center();
        drag_across(&ctx, at, pos2(5.0, at.y), |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut Vec::new()));
        assert!(pane_rects(area, split, false).0.width() >= MIN_PANE - 1.0);
    }

    #[test]
    fn stacked_panes_divide_up_and_down() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let (top, gap, bottom) = pane_rects(area, 0.5, true);
        assert_eq!((top.width(), bottom.width()), (1000.0, 1000.0));
        assert!(top.bottom() <= gap.top() && gap.bottom() <= bottom.top());
        let mut split = 0.5;
        let at = pane_rects(area, split, true).1.center();
        drag_across(&ctx, at, at - vec2(0.0, 100.0), |ui| pane_divider(ui, pane_rects(area, split, true).1, area, true, &mut split, &mut Vec::new()));
        let top = pane_rects(area, split, true).0;
        assert!((top.height() - 197.0).abs() < 2.0, "top pane is {}", top.height());
        let at = pane_rects(area, split, true).1.center();
        drag_across(&ctx, at, pos2(at.x, 5.0), |ui| pane_divider(ui, pane_rects(area, split, true).1, area, true, &mut split, &mut Vec::new()));
        assert!(pane_rects(area, split, true).0.height() >= MIN_PANE_HEIGHT - 1.0);
    }

    #[test]
    fn dragging_column_edges() {
        let ctx = egui::Context::default();
        let head = Rect::from_min_size(pos2(0.0, 100.0), vec2(500.0, 20.0));
        let mut set = ColumnWidths::default();
        let fit = |set: &ColumnWidths| ColWidths { size: set.size.unwrap_or(70.0), date: set.date.unwrap_or(120.0), date_format: "" };
        // The edge between names and sizes, dragged left: a wider Size column.
        let edge = columns(head, &fit(&set)).1.left_center();
        drag_across(&ctx, edge, edge - vec2(30.0, 0.0), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
        assert_eq!(set, ColumnWidths { size: Some(100.0), date: None });
        // The edge between sizes and dates, dragged right: a narrower date column, same size column.
        let edge = columns(head, &fit(&set)).2.left_center();
        drag_across(&ctx, edge, edge + vec2(50.0, 0.0), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
        assert_eq!(set, ColumnWidths { size: Some(100.0), date: Some(70.0) });
        // Names always keep some room.
        let edge = columns(head, &fit(&set)).1.left_center();
        drag_across(&ctx, edge, pos2(0.0, edge.y), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
        assert!(columns(head, &fit(&set)).0.width() >= MIN_NAMES);
    }


    #[test]
    fn ctrl_double_click_resets_everything() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let mut split = 0.3;
        let mut actions = Vec::new();
        let at = pane_rects(area, split, false).1.center();
        let ctrl = egui::Modifiers::CTRL;
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: ctrl };
        for (n, events) in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![button(true)], vec![button(false)]].into_iter().enumerate() {
            let events = std::iter::once(Event::ModifiersChanged(ctrl)).chain(events).collect();
            let input = RawInput { screen_rect: Some(area), events, time: Some(n as f64 * 0.05), ..Default::default() };
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut actions));
            }).drop_without_applying_deltas();
        }
        assert_eq!(split, 0.5);
        assert!(matches!(actions[..], [Action::RunId("reset_layout")]));
    }

}

