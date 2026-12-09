//! One row of a pane: its name (shortened to fit), tip, marks and right-click menu.

use super::*;
use crate::git::Mark;

/// A file row's tooltip: kind, size, date, and where a link points.
pub(super) fn file_tip(e: &crate::pane::Entry, whole_name: bool, in_archive: bool) -> String {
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
pub(super) const ROW_MENU: &[(&str, &str)] = &[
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

/// The letter after a name, and its colour (from the scheme, so every scheme
/// has them): M changed, N new, ! conflict, a dot for a folder with changes.
fn git_letter(m: Mark) -> Option<(&'static str, Color32)> {
    let c = theme::c();
    match m {
        Mark::Changed => Some(("M", c.accent)),
        Mark::New => Some(("N", c.ok)),
        Mark::Conflict => Some(("!", c.error)),
        Mark::Inside => Some(("●", c.accent.gamma_multiply(0.8))),
        Mark::Ignored => None,
    }
}

/// The same, in words (tooltips and screen readers).
fn git_words(m: Mark) -> String {
    match m {
        Mark::Changed => tr("git-changed"),
        Mark::New => tr("git-new"),
        Mark::Conflict => tr("git-conflict"),
        Mark::Inside => tr("git-inside"),
        Mark::Ignored => tr("git-ignored"),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn row_ui(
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
    // Git: what git ignores is dimmed; the rest may get a letter after the name.
    let git = if e.is_up() { None } else { pane.git.mark(&e.path) };
    let color = if git == Some(Mark::Ignored) && !selected { color.gamma_multiply(0.45) } else { color };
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
    // Room for the git letter in every row of a repository, so names line up.
    let letter_w = if pane.git.marks.is_some() && crate::git::enabled() { small.size * 1.4 } else { 0.0 };
    let (shown, truncated) = fit_name(ui, &e.name, suffix, e.is_dir, c_name.right() - name_x - 4.0 - letter_w, font);
    painter.with_clip_rect(c_name).text(pos2(name_x, y), Align2::LEFT_CENTER, shown, font.clone(), color);
    if let Some((letter, c)) = git.and_then(git_letter) {
        let c = if bright_bar { theme::on_bar(c) } else { c };
        painter.with_clip_rect(c_name).text(pos2(c_name.right() - 4.0 - letter_w / 2.0, y), Align2::CENTER_CENTER, letter, small.clone(), c);
    }
    // What it is, in short (the whole name too, when it doesn't fit).
    let r = if e.is_up() {
        r
    } else {
        r.on_hover_ui(|ui| {
            ui.label(file_tip(e, truncated, pane.archive.is_some()));
            if stacked {
                ui.label(egui::RichText::new(tr!("on-the-stack")).color(theme::c().accent));
            }
            if let Some(m) = git {
                let c = git_letter(m).map_or(theme::c().dim, |(_, c)| c);
                ui.label(egui::RichText::new(git_words(m)).color(c));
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
            let stack = match git {
                Some(m) => format!("{stack}, {}", git_words(m)),
                None => stack,
            };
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

/// `text` cut with "…" to at most `max_w` wide (at least one letter stays).
pub(super) fn elide(ui: &egui::Ui, text: &str, font: &FontId, max_w: f32) -> String {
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

pub(super) fn width_height(ui: &egui::Ui, text: &str, font: &FontId) -> (f32, f32) {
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

/// Where names start, leaving room for the icon at any text size.
pub(super) fn name_indent(font_size: f32) -> f32 {
    10.0 + font_size * 1.3
}
