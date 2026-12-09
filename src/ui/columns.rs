//! The column headings: widths, dragging their edges, and the sort arrows.

use super::*;

/// A small triangle pointing up (ascending) or down.
pub(super) fn sort_arrow(painter: &egui::Painter, c: egui::Pos2, up: bool, color: Color32) {
    let (w, h) = (4.0, 3.5);
    let pts = if up {
        vec![pos2(c.x - w, c.y + h), pos2(c.x + w, c.y + h), pos2(c.x, c.y - h)]
    } else {
        vec![pos2(c.x - w, c.y - h), pos2(c.x + w, c.y - h), pos2(c.x, c.y + h)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Widths of the size and date columns, and how dates are written.
pub(super) struct ColWidths {
    pub(super) size: f32,
    pub(super) date: f32,
    pub(super) date_format: &'static str,
}

/// The narrowest a column can be dragged, and the least room left for names.
pub(super) const MIN_COLUMN: f32 = 20.0;
pub(super) const MIN_NAMES: f32 = 80.0;

/// The edges between the header's columns: dragging one sets the width of the
/// column on its right (names take what's left); a double click fits it to its text.
pub(super) fn column_handles(ui: &mut egui::Ui, head: egui::Rect, cols: &(egui::Rect, egui::Rect, egui::Rect), set: &mut ColumnWidths, idx: usize, actions: &mut Vec<Action>) {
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
pub(super) fn columns(rect: egui::Rect, w: &ColWidths) -> (egui::Rect, egui::Rect, egui::Rect) {
    let date_left = rect.right() - w.date - 6.0;
    let size_left = date_left - w.size;
    let name = egui::Rect::from_min_max(rect.min, pos2((size_left - 8.0).max(rect.left() + 40.0), rect.bottom()));
    let size = egui::Rect::from_min_max(pos2(size_left, rect.top()), pos2(date_left, rect.bottom()));
    let date = egui::Rect::from_min_max(pos2(date_left, rect.top()), pos2(rect.right() - 6.0, rect.bottom()));
    (name, size, date)
}
