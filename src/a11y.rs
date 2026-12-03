//! What screen readers see (through AccessKit, which egui feeds when a screen
//! reader asks for it). egui's own widgets describe themselves, but the file
//! lists are painted, so they're described here.
//!
//! Duopane moves its cursors itself instead of through egui's keyboard focus
//! (which would also take the arrow keys and Esc). So the row under a cursor is
//! made the "active descendant" of whatever has the focus: of the window when
//! nothing does (the panes, the stack), or of the text box a list belongs to
//! (Go to, the command palette, Find files). Screen readers read that row as
//! the one in focus.
//!
//! None of this costs anything without a screen reader: egui skips the closures.

use eframe::egui::{self, accesskit, Id, Response, Role, WidgetInfo};

/// A row in a list: read out as `label`, and as selected when it is.
pub fn row(r: &Response, label: impl Fn() -> String, selected: Option<bool>) {
    r.widget_info(|| WidgetInfo::labeled(Role::ListBoxOption, true, label()));
    if let Some(sel) = selected {
        r.ctx.accesskit_node_builder(r.id, |n| n.set_selected(sel));
    }
}

/// Names the list a `Ui` holds ("Left pane, ~/Music").
pub fn list(ui: &egui::Ui, label: impl FnOnce() -> String) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_role(Role::ListBox);
        n.set_label(label());
    });
}

/// Makes `row` the one read as focused. A list in a dialog (`with_box`) hands
/// it to its text box, or to the window when it has none. A pane's or the
/// stack's only does it while nothing else has the focus, so a dialog's text
/// box keeps it.
pub fn cursor(ctx: &egui::Context, row: Id, with_box: bool) {
    let on = match ctx.memory(|m| m.focused()) {
        Some(f) if with_box => f,
        Some(_) => return,
        None => egui::accesskit_root_id(),
    };
    ctx.accesskit_node_builder(on, |n| n.set_active_descendant(row.accesskit_id()));
}

/// Has a message read out as soon as it shows (errors interrupt).
pub fn announce(r: &Response, text: &str, urgent: bool) {
    r.ctx.accesskit_node_builder(r.id, |n| {
        n.set_label(text);
        n.set_live(if urgent { accesskit::Live::Assertive } else { accesskit::Live::Polite });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame with AccessKit on; returns the tree update.
    pub(crate) fn tree(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) -> accesskit::TreeUpdate {
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
        let update = out.platform_output.accesskit_update.take().expect("AccessKit is on");
        out.drop_without_applying_deltas();
        update
    }

    #[test]
    fn the_cursor_row_is_read_as_focused() {
        let ctx = egui::Context::default();
        let mut row_id = None;
        let update = tree(&ctx, |ui| {
            list(ui, || "Left pane, ~/Music".into());
            for (i, name) in ["a.flac", "b.flac"].iter().enumerate() {
                let (_, r) = ui.allocate_exact_size(egui::vec2(100.0, 20.0), egui::Sense::click());
                row(&r, || name.to_string(), Some(i == 1));
                if i == 1 {
                    cursor(ui.ctx(), r.id, false);
                    row_id = Some(r.id.accesskit_id());
                }
            }
        });
        let node = |id| update.nodes.iter().find(|(n, _)| *n == id).map(|(_, n)| n).unwrap();
        let root = node(egui::accesskit_root_id().accesskit_id());
        assert_eq!(root.active_descendant(), row_id);
        let r = node(row_id.unwrap());
        assert_eq!((r.role(), r.label(), r.is_selected()), (Role::ListBoxOption, Some("b.flac"), Some(true)));
        assert!(update.nodes.iter().any(|(_, n)| n.role() == Role::ListBox && n.label() == Some("Left pane, ~/Music")));
    }
}
