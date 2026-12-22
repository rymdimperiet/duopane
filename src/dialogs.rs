//! Pop-up dialogs: text input, confirmations, messages and the
//! searchable list used by "Go to" and the command palette.

use crate::i18n::tr;
use crate::app::{expand_tilde, subdirs, tilde, Action, App, CmdRef, InputPurpose, Modal};
use crate::fs_ops::{ConflictPolicy, FileInfo, Reply};
use crate::fuzzy;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Modifiers, Sense};
use std::path::{Path, PathBuf};

mod about;
mod batch_rename;
mod custom_commands;
pub mod menu_tree;
mod conflict;
mod menu;
mod palette;
mod settings;
#[cfg(test)]
mod tests;
use about::*;
pub use conflict::*;
use custom_commands::ask_ui;
pub use menu_tree::MenuEdit;
pub use menu::*;
pub use palette::*;

/// How far below the window's top edge dialogs start: 120 points, less in a short window.
pub(crate) fn dialog_top(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() * 0.1).clamp(12.0, 120.0)
}

pub(crate) fn dialog<'a>(ctx: &egui::Context, title: &str) -> egui::Window<'a> {
    keep_focus_in(ctx, egui::Id::unique("modal_dialog"));
    egui::Window::new(title.to_string())
        .id(egui::Id::unique("modal_dialog"))
        .collapsible(false)
        // Sized to what's in it each time: all dialogs share this window, and
        // a remembered size kept a narrow dialog as wide as the last wide one.
        .auto_sized()
        .order(egui::Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_TOP, vec2(0.0, dialog_top(ctx)))
}

/// Tab moves focus only among the widgets of the window with this id (and
/// what opens over it, like a drop-down list), never out to the panes or the
/// key bar behind it; clicks behind it don't reach them either.
fn keep_focus_in(ctx: &egui::Context, id: egui::Id) {
    ctx.memory_mut(|m| m.set_modal_layer(egui::LayerId::new(egui::Order::Foreground, id)));
}

/// A number to drag or type, looking like the text boxes beside it. Focused
/// (Tab), egui turns it into a text box, whose height is the font's line plus
/// a margin, a fraction of a pixel more than the usual widget height; that
/// made the row, and so the whole dialog, grow a little as Tab went past. Both
/// are the text box's height here. Unfocused it's drawn like a button, so it
/// gets the text boxes' background too.
pub(crate) fn number_field(ui: &mut egui::Ui, value: egui::DragValue) -> egui::Response {
    ui.scope(|ui| {
        let h = ui.text_style_height(&egui::TextStyle::Body) + 4.0; // 2 above, 2 below
        let s = ui.spacing_mut();
        s.interact_size.y = s.interact_size.y.max(h.ceil());
        let v = ui.visuals_mut();
        let field = v.text_edit_bg_color();
        v.widgets.inactive.weak_bg_fill = field;
        v.widgets.inactive.bg_fill = field;
        ui.add(value)
    })
    .inner
}

/// A button for a dialog's row of answers. They share a minimum width, so a
/// short "OK" is as wide as "Cancel" and the row looks even; longer labels
/// still grow to fit.
pub(crate) fn dialog_button<'a>(ui: &egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    egui::Button::new(text).min_size(vec2(6.0 * size, 0.0))
}

/// Adds a button, filled and outlined when it has the keyboard focus. The
/// outline is drawn over the button rather than set on it: egui makes room for
/// a button's own outline by trimming its margin, and only while hovered, so a
/// set one made the button shrink under the mouse and the dialog jump.
pub(crate) fn add_button(ui: &mut egui::Ui, enabled: bool, button: egui::Button, focused: bool) -> egui::Response {
    let th = theme::c();
    let r = ui.add_enabled(enabled, if focused { button.fill(th.cursor) } else { button });
    if focused {
        ui.painter().rect_stroke(r.rect, 0.0, egui::Stroke::new(1.0_f32, th.accent), egui::StrokeKind::Inside);
    }
    r
}

fn enter_esc(ctx: &egui::Context) -> (bool, bool) {
    ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape)))
}

/// Dims the window behind a dialog. The dimming also takes the pointer, so
/// the panes below show no tooltips or hover marks while a dialog is up.
pub(crate) fn dim_behind(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(110));
        ui.allocate_rect(screen, Sense::click());
    });
}

impl App {
    pub(crate) fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.modal.take() else { return };
        // Dim the window behind the dialog (not behind the drive menu, which
        // marks the panes' places and is better read next to them).
        if !matches!(modal, Modal::Places(_) | Modal::RowMenu { .. }) {
            dim_behind(ctx);
        }

        let mut close = false;
        let mut input_ok = false;
        let mut pack_ok = false;
        let mut batch_ok = false;
        let mut unpack_ok = false;
        let mut start: Option<crate::app::Confirmed> = None;
        let mut pick: Option<PaletteTarget> = None;
        let mut places_pick = None;
        let mut permissions: Option<(PathBuf, u32)> = None;

        match &mut modal {
            Modal::Input { title, hint, text, select_chars, first, purpose } => {
                let password = matches!(purpose, InputPurpose::SftpPassword { .. });
                let (enter, esc) = enter_esc(ctx);
                input_ok = enter;
                close = esc;
                let id = egui::Id::unique("modal_input");
                if *first {
                    // Focus and pre-select before drawing, so keys typed straight
                    // after opening the dialog land in it.
                    let end = text.chars().count();
                    let (a, b) = match select_chars {
                        Some(n) => (0, *n),
                        None => (end, end),
                    };
                    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(a),
                        egui::text::CCursor::new(b),
                    )));
                    st.store(ctx, id);
                    ctx.memory_mut(|m| m.request_focus(id));
                    *first = false;
                }
                dialog(ctx, title).show(ctx, |ui| {
                    ui.set_width(520.0);
                    let out = egui::TextEdit::singleline(text)
                        .id(id)
                        .password(password)
                        .hint_text(hint.as_str())
                        .desired_width(f32::INFINITY)
                        .show(ui);
                    if !out.response.has_focus() {
                        out.response.request_focus();
                    }
                    if !text.is_empty() || password {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(hint.as_str()).color(theme::c().dim).small());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(dialog_button(ui, tr!("ok"))).clicked() {
                            input_ok = true;
                        }
                        if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                            close = true;
                        }
                        ui.label(egui::RichText::new(tr!("input-hint")).color(theme::c().dim).small());
                    });
                });
            }
            Modal::Confirm { title, message, buttons, focus } => {
                let (enter, esc) = enter_esc(ctx);
                let n = buttons.len().max(1);
                ctx.input_mut(|i| {
                    if i.consume_key(Modifiers::NONE, Key::ArrowRight) || i.consume_key(Modifiers::NONE, Key::Tab) {
                        *focus = (*focus + 1) % n;
                    }
                    if i.consume_key(Modifiers::NONE, Key::ArrowLeft) || i.consume_key(Modifiers::SHIFT, Key::Tab) {
                        *focus = (*focus + n - 1) % n;
                    }
                });
                let mut chosen: Option<usize> = if enter { Some(*focus) } else { None };
                dialog(ctx, title).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(message.as_str());
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        for (i, (label, _)) in buttons.iter().enumerate() {
                            let focused = i == *focus;
                            let text = if focused { egui::RichText::new(label.as_str()).strong().color(theme::on_bar(theme::c().text)) } else { egui::RichText::new(label.as_str()) };
                            if add_button(ui, true, dialog_button(ui, text), focused).clicked() {
                                chosen = Some(i);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(tr!("confirm-hint")).color(theme::c().dim).small());
                });
                if esc {
                    close = true;
                } else if let Some(i) = chosen {
                    close = true;
                    start = buttons.get_mut(i).and_then(|(_, s)| s.take());
                }
            }
            Modal::Places(m) => {
                let r = self.panes_rect.unwrap_or(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0)));
                // Just below the path bar, at each pane's left edge.
                let second = crate::ui::pane_rects(r, self.state.pane_split, self.settings.stacked_panes).2;
                let at = [r.min + vec2(8.0, 34.0), second.min + vec2(8.0, 34.0)];
                if let Some(o) = m.ui(ctx, at) {
                    close = true;
                    places_pick = Some(o);
                }
            }
            Modal::RowMenu { at, selected, items } => {
                let (done, chosen) = row_menu_ui(ctx, *at, selected, items);
                close = done;
                if let Some(id) = chosen {
                    self.actions.push(Action::RunId(id));
                }
            }
            Modal::Welcome => {
                let (enter, esc) = enter_esc(ctx);
                close = enter || esc;
                match welcome_ui(ctx) {
                    Some(true) => {
                        self.actions.push(Action::RunId("appearance"));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Modal::About => {
                let (enter, esc) = enter_esc(ctx);
                close = enter || esc;
                close |= about_ui(ctx, self.update.as_ref());
            }
            Modal::Message { title, text } => {
                let (enter, esc) = enter_esc(ctx);
                close = enter || esc;
                dialog(ctx, title).show(ctx, |ui| {
                    ui.set_width(560.0);
                    // Full width, so the scroll bar sits at the dialog's edge.
                    egui::ScrollArea::vertical().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.label(text.as_str());
                    });
                    ui.add_space(8.0);
                    if ui.add(dialog_button(ui, tr!("close"))).clicked() {
                        close = true;
                    }
                });
            }
            Modal::CustomCommands(e) => {
                close = self.custom_commands_dialog(ctx, e);
            }
            Modal::Ask { index, title, questions, answers, cx } => {
                let line = self.custom_commands.list.get(*index).map(|c| {
                    let lines = crate::custom::command_lines(&c.run, c.each, cx, &questions.iter().zip(answers.iter()).map(|(q, a)| (q.label().to_string(), a.clone())).collect());
                    let more = lines.len().saturating_sub(1);
                    let first = lines.into_iter().next().map(|l| crate::custom::display_line(&l.0)).unwrap_or_default();
                    if more > 0 { format!("{first}\n{}", tr!("custom-ask-more", count = more)) } else { first }
                });
                let what = (!cx.selected.is_empty()).then(|| crate::app::describe(&cx.selected));
                let run;
                (close, run) = ask_ui(ctx, title, what, questions, answers, line.as_deref().unwrap_or_default());
                if run {
                    self.answered_custom(*index, questions, answers, cx.clone());
                }
            }
            Modal::Output { title, out, err } => {
                let (enter, esc) = enter_esc(ctx);
                close = enter || esc;
                dialog(ctx, title).show(ctx, |ui| {
                    ui.set_width(680.0);
                    egui::ScrollArea::both().max_height(440.0).auto_shrink([false, true]).show(ui, |ui| {
                        let mono = |s: &str| egui::RichText::new(s.trim_end()).monospace();
                        if !out.trim().is_empty() {
                            ui.add(egui::Label::new(mono(out)).selectable(true).extend());
                        }
                        if !err.trim().is_empty() {
                            ui.add(egui::Label::new(mono(err).color(theme::c().error)).selectable(true).extend());
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(dialog_button(ui, tr!("close"))).clicked() {
                            close = true;
                        }
                        if ui.add(dialog_button(ui, tr!("custom-copy-output"))).clicked() {
                            let both = [out.trim_end(), err.trim_end()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n");
                            ui.ctx().copy_text(both);
                        }
                    });
                });
            }
            Modal::BatchRename { items, others, rules, editor, first, .. } => {
                (close, batch_ok) = self.batch_rename_dialog(ctx, items, others, rules, editor, first);
            }
            Modal::Pack { path, format, level, separate, delete_after, sources, first } => {
                let (enter, esc) = enter_esc(ctx);
                close = esc;
                pack_ok = enter;
                let id = egui::Id::unique("pack_path");
                if std::mem::take(first) || ctx.memory(|m| m.focused().is_none()) {
                    // Windows spend their first frame measuring themselves; keep asking.
                    ctx.memory_mut(|m| m.request_focus(id));
                }
                let title = tr!("pack-title", what = crate::app::describe(sources));
                dialog(ctx, &title).show(ctx, |ui| {
                    ui.set_width(560.0);
                    ui.label(tr!("pack-archive"));
                    ui.add(egui::TextEdit::singleline(path).id(id).desired_width(f32::INFINITY));
                    ui.add_space(8.0);
                    egui::Grid::new("pack").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                        ui.label(tr!("pack-format"));
                        ui.horizontal(|ui| {
                            for f in crate::archive::Format::ALL {
                                if ui.radio(*format == f, f.label()).clicked() && *format != f {
                                    *format = f;
                                    let stem = crate::archive::strip_archive_ext(path.trim()).to_string();
                                    *path = format!("{stem}.{}", f.ext());
                                }
                            }
                        });
                        ui.end_row();
                        if format.compresses() {
                            ui.label(tr!("pack-compression"));
                            ui.horizontal(|ui| {
                                for (l, name) in [(1, tr!("pack-fast")), (6, tr!("pack-normal")), (9, tr!("pack-best"))] {
                                    if ui.radio(*level == l, name).clicked() {
                                        *level = l;
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    if sources.len() > 1 {
                        ui.checkbox(separate, tr!("pack-separate"));
                    }
                    ui.checkbox(delete_after, tr!("pack-delete-after"));
                    let th = theme::c();
                    if !*separate && expand_tilde(path.trim()).exists() {
                        ui.label(egui::RichText::new(tr!("pack-exists")).color(th.error).small());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(dialog_button(ui, tr!("pack-button"))).clicked() {
                            pack_ok = true;
                        }
                        if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                            close = true;
                        }
                        ui.label(egui::RichText::new(tr!("pack-hint")).color(th.dim).small());
                    });
                });
            }
            Modal::Unpack { archives, dest, into_folder, first } => {
                let (enter, esc) = enter_esc(ctx);
                close = esc;
                unpack_ok = enter;
                let id = egui::Id::unique("unpack_dest");
                if std::mem::take(first) || ctx.memory(|m| m.focused().is_none()) {
                    // Windows spend their first frame measuring themselves; keep asking.
                    ctx.memory_mut(|m| m.request_focus(id));
                }
                let title = tr!("unpack-title", what = crate::app::describe(archives));
                dialog(ctx, &title).show(ctx, |ui| {
                    ui.set_width(560.0);
                    ui.label(tr!("unpack-to"));
                    ui.add(egui::TextEdit::singleline(dest).id(id).desired_width(f32::INFINITY));
                    ui.add_space(6.0);
                    ui.checkbox(into_folder, tr!("unpack-into-folder"));
                    let th = theme::c();
                    if !*into_folder {
                        ui.label(egui::RichText::new(tr!("unpack-replaces")).color(th.dim).small());
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(dialog_button(ui, tr!("unpack-button"))).clicked() {
                            unpack_ok = true;
                        }
                        if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::Appearance { ui_filter, mono_filter } => {
                close = self.settings_dialog(ctx, ui_filter, mono_filter);
            }
            Modal::Search(d) => {
                use crate::search_ui::SearchOutcome;
                match d.ui(ctx) {
                    None => {}
                    // The dialog stays open, and the search goes on.
                    Some(SearchOutcome::Peek { path, found, root, results }) => self.peek_found(&path, found, (root, results)),
                    Some(o) => {
                        self.last_search = d.text.clone();
                        close = true;
                        match o {
                            SearchOutcome::Jump(p) => self.jump_to(&p),
                            SearchOutcome::View(p, line, text) => {
                                self.jump_to(&p);
                                self.view_found(&p, line, text);
                            }
                            SearchOutcome::Feed(set) => {
                                let r = self.panes[self.active].show_results(set);
                                self.after_move(self.active, r);
                            }
                            SearchOutcome::Close | SearchOutcome::Peek { .. } => {}
                        }
                    }
                }
            }
            Modal::Palette(st) => {
                let (c, p) = palette_ui(ctx, st);
                close = c;
                pick = p;
                if let Some((cmd, r)) = st.rebind.take() {
                    self.rebind(cmd, r);
                    st.update_keys(|c| self.keys_for(c));
                }
            }
            Modal::Conflict(d) => {
                if let Some(reply) = d.ui(ctx) {
                    d.q.answer(reply);
                    close = true;
                }
            }
            Modal::Properties(p) => match p.ui(ctx) {
                crate::properties::Outcome::Stay => {}
                crate::properties::Outcome::Close => close = true,
                crate::properties::Outcome::Apply(mode) => {
                    close = true;
                    permissions = Some((p.path.clone(), mode));
                }
            },
        }
        if let Some((path, mode)) = permissions {
            match crate::properties::apply(&path, mode) {
                Ok(()) => self.reload_all(),
                Err(e) => self.set_status(tr!("props-chmod-failed", error = e.to_string()), true),
            }
        }

        if batch_ok && !close {
            if let Modal::BatchRename { dir, items, rules, editor, .. } = modal {
                let news = match &editor {
                    Some(e) => e.names.clone(),
                    None => crate::rename::new_names(&items, &rules),
                };
                if let Ok(news) = news {
                    let olds = items.into_iter().map(|i| i.name).collect();
                    self.apply_batch_rename(dir, olds, news);
                }
            }
            return;
        }
        if pack_ok && !close {
            if let Modal::Pack { path, format, level, separate, delete_after, sources, .. } = modal {
                self.submit_pack(&path, format, level, separate, delete_after, sources);
            }
            return;
        }
        if unpack_ok && !close {
            if let Modal::Unpack { archives, dest, into_folder, .. } = modal {
                self.submit_unpack(archives, &dest, into_folder);
            }
            return;
        }
        if input_ok && !close {
            if let Modal::Input { purpose, text, .. } = modal {
                self.submit_input(purpose, text);
            }
            return;
        }
        if !close {
            self.modal = Some(modal);
        }
        match start {
            Some(crate::app::Confirmed::Job(spec)) => self.start_job(spec),
            Some(crate::app::Confirmed::ClearStack) => {
                self.state.stack.clear();
                self.dirty = true;
            }
            None => {}
        }
        if let Some(o) = places_pick {
            self.places_outcome(o);
        }
        match pick {
            Some(PaletteTarget::Cmd(c)) => self.actions.push(Action::Run(c)),
            Some(PaletteTarget::Dir(p)) => self.actions.push(Action::Navigate(self.active, p)),
            Some(PaletteTarget::App(app, files)) => self.launch_with(&app, &files),
            None => {}
        }
    }

}

fn text_width(ui: &egui::Ui, s: &str, font: &FontId) -> f32 {
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x)
}

/// Shortens text to fit `max_w` by cutting its start ("…/photos/2024"); empty if nothing fits.
pub(crate) fn fit_end(ui: &egui::Ui, text: &str, max_w: f32, font: &FontId) -> String {
    if text_width(ui, text, font) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let tail = |n: usize| format!("…{}", chars[chars.len() - n..].iter().collect::<String>());
    // The most characters of the end that fit.
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if text_width(ui, &tail(mid), font) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 { String::new() } else { tail(lo) }
}
