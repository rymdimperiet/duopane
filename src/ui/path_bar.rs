//! The path bar above each pane.

use super::*;

/// The home folder, as a real path (it may be reached through a link, e.g.
/// /home -> /var/home), so it matches the panes' paths.
pub(super) fn home_dir() -> Option<&'static Path> {
    static HOME: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    HOME.get_or_init(|| dirs::home_dir().map(|h| std::fs::canonicalize(&h).unwrap_or(h))).as_deref()
}

/// The clickable folder path at the top of a pane (Ctrl+L to type one).
pub(super) fn path_bar(ui: &mut egui::Ui, pane: &mut Pane, idx: usize, active: bool, bookmarked: bool, w: f32, actions: &mut Vec<Action>) {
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
                // The git branch, inside a repository.
                if let Some(branch) = pane.git.branch() {
                    ui.add_space(10.0);
                    if let Some(icons) = theme::icon_font(ui.ctx(), ui.style().text_styles[&egui::TextStyle::Body].size) {
                        ui.label(egui::RichText::new("\u{f1d3}").font(icons).color(theme::c().dim));
                    }
                    ui.label(egui::RichText::new(branch).color(theme::c().dim)).on_hover_text(tr!("git-branch-tip"));
                }
            });
        });
    let cut_now = out.content_size.x > out.inner_rect.width() + 0.5;
    if cut_now != cut {
        ui.ctx().data_mut(|d| d.insert_temp(cut_id, cut_now));
    }
}
