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

mod bottom;
mod columns;
mod path_bar;
mod rows;
#[cfg(test)]
mod tests;
use columns::*;
use path_bar::*;
pub(crate) use rows::*;

/// Files being dragged with the mouse from one of the panes.
pub(crate) struct DragPayload {
    /// The pane it came from, or `FROM_VIEWER`.
    pub from: usize,
    pub paths: Vec<PathBuf>,
}

/// `DragPayload::from` for a file dragged out of the viewer.
pub(crate) const FROM_VIEWER: usize = usize::MAX;

impl App {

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
                // The note goes in the active pane's footer (the other one's, when
                // Quick view stands in for the active pane).
                let note = self.footer_note();
                let noted = if self.quick_view.as_ref().is_some_and(|q| q.slot == active) { 1 - active } else { active };
                for (i, p) in self.panes.iter_mut().enumerate() {
                    p.footer_note = if i == noted { note.clone() } else { None };
                }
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
        let (foot_rect, foot) = ui.allocate_exact_size(vec2(full_w, footer_h), Sense::hover());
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
        // A note (the name being searched for, a message) stands in for the counts for a moment.
        let (line, color) = match &pane.footer_note {
            Some((note, color, announce)) => {
                if let Some(error) = announce {
                    crate::a11y::announce(&foot, note, *error);
                }
                (note.clone(), *color)
            }
            None => (format!("{text}{hidden}"), if sel > 0 { theme::c().selected } else { theme::c().dim }),
        };
        let left = ui.painter().with_clip_rect(foot_rect).text(pos2(x, foot_rect.center().y), Align2::LEFT_CENTER, line, small.clone(), color);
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
