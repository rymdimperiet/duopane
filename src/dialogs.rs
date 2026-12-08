//! Pop-up dialogs: text input, confirmations, messages and the
//! searchable list used by "Go to" and the command palette.

use crate::i18n::tr;
use crate::app::{expand_tilde, subdirs, tilde, Action, App, CmdRef, InputPurpose, Modal};
use crate::fs_ops::{ConflictPolicy, FileInfo, Reply};
use crate::fuzzy;
use crate::theme;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Modifiers, Sense};
use std::path::{Path, PathBuf};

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
    query: String,
    computed_for: Option<String>,
    selected: usize,
    first: bool,
    base: Vec<PaletteItem>,
    shown: Vec<PaletteItem>,
    /// Hint in the empty search box, when the kind's own isn't enough.
    pub hint: Option<String>,
    /// Commands: F2 on one waits for the new key (see `palette_ui`).
    capture: Option<CmdRef>,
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
fn complete_path(q: &str) -> Vec<PaletteItem> {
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

/// How far below the window's top edge dialogs start: 120 points, less in a short window.
pub(crate) fn dialog_top(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().height() * 0.1).clamp(12.0, 120.0)
}

pub(crate) fn dialog<'a>(ctx: &egui::Context, title: &str) -> egui::Window<'a> {
    keep_focus_in(ctx, egui::Id::unique("modal_dialog"));
    egui::Window::new(title.to_string())
        .id(egui::Id::unique("modal_dialog"))
        .collapsible(false)
        .resizable(false)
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

impl App {
    pub(crate) fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(mut modal) = self.modal.take() else { return };
        // Dim the window behind the dialog (not behind the drive menu, which
        // marks the panes' places and is better read next to them).
        if !matches!(modal, Modal::Places(_) | Modal::RowMenu { .. }) {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("dim")))
                .rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(110));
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
            Modal::BatchRename { items, others, rules, editor, first, .. } => {
                let (enter, esc) = enter_esc(ctx);
                close = esc;
                let mut to_editor = ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::E));
                let mut back_to_rules = false;
                // Each save in the editor shows here.
                if let Some(e) = editor.as_mut() {
                    e.poll(items.len());
                    ctx.request_repaint_after(std::time::Duration::from_millis(300));
                }
                let name_id = egui::Id::unique("batch_name");
                if std::mem::take(first) || ctx.memory(|m| m.focused().is_none()) {
                    // Windows spend their first frame measuring themselves; keep asking.
                    ctx.memory_mut(|m| m.request_focus(name_id));
                }
                let th = theme::c();
                let title = tr!("batch-title", count = items.len());
                dialog(ctx, &title).show(ctx, |ui| {
                    ui.set_width((ctx.content_rect().width() - 60.0).clamp(400.0, 900.0));
                    // The rules don't apply while the names come from the editor.
                    ui.add_enabled_ui(editor.is_none(), |ui| egui::Grid::new("batch").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                        ui.label(tr!("batch-name"));
                        ui.add(egui::TextEdit::singleline(&mut rules.name_mask).id(name_id).desired_width(300.0));
                        ui.end_row();
                        ui.label(tr!("batch-extension"));
                        ui.add(egui::TextEdit::singleline(&mut rules.ext_mask).desired_width(300.0));
                        ui.end_row();
                        ui.label(tr!("batch-find"));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut rules.find).desired_width(200.0));
                            ui.label(tr!("batch-replace"));
                            ui.add(egui::TextEdit::singleline(&mut rules.replace).desired_width(200.0));
                            ui.checkbox(&mut rules.regex, tr!("batch-regex"));
                        });
                        ui.end_row();
                        ui.label(tr!("batch-case"));
                        egui::ComboBox::from_id_salt("batch_case").selected_text(rules.case.label()).show_ui(ui, |ui| {
                            for c in crate::rename::Case::ALL {
                                ui.selectable_value(&mut rules.case, c, c.label());
                            }
                        });
                        ui.end_row();
                        ui.label(tr!("batch-counter"));
                        ui.horizontal(|ui| {
                            ui.label(tr!("batch-start"));
                            number_field(ui, egui::DragValue::new(&mut rules.counter_start));
                            ui.label(tr!("batch-step"));
                            number_field(ui, egui::DragValue::new(&mut rules.counter_step));
                            ui.label(tr!("batch-digits"));
                            number_field(ui, egui::DragValue::new(&mut rules.counter_width).range(1..=12));
                        });
                        ui.end_row();
                    }));
                    ui.label(
                        egui::RichText::new(tr!("batch-patterns"))
                            .color(th.dim)
                            .small(),
                    );
                    ui.horizontal(|ui| match editor.as_ref() {
                        None => to_editor |= ui.small_button(tr!("batch-to-editor")).on_hover_text(tr!("batch-to-editor-tip")).clicked(),
                        Some(e) => {
                            back_to_rules = ui.small_button(tr!("batch-back-to-rules")).clicked();
                            ui.label(egui::RichText::new(tr!("batch-from-editor", file = tilde(&e.file))).color(th.dim).small());
                        }
                    });
                    ui.separator();
                    let olds: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
                    let preview = match editor.as_ref() {
                        Some(e) => e.names.clone(),
                        None => crate::rename::new_names(items, rules),
                    };
                    let probs = match &preview {
                        Ok(n) => crate::rename::problems(&olds, n, others),
                        Err(_) => vec![Some("batch-error"); olds.len()],
                    };
                    let ok = preview.is_ok() && probs.iter().all(|p| p.is_none());
                    // Two fixed columns; long names are shortened (hover for the whole name).
                    let total = ui.available_width();
                    let note_w = 170.0;
                    let col = ((total - note_w - 16.0) / 2.0).max(80.0);
                    let row = |ui: &mut egui::Ui, a: egui::RichText, b: egui::RichText, c: egui::RichText| {
                        ui.horizontal(|ui| {
                            let left = egui::Layout::left_to_right(egui::Align::Center);
                            for (text, w) in [(a, col), (b, col), (c, note_w)] {
                                ui.allocate_ui_with_layout(egui::vec2(w, 20.0), left, |ui| {
                                    ui.set_width(w);
                                    ui.add(egui::Label::new(text).truncate());
                                });
                            }
                        });
                    };
                    row(ui, egui::RichText::new(tr!("batch-old-name")).color(th.dim), egui::RichText::new(tr!("batch-new-name")).color(th.dim), egui::RichText::new(""));
                    egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (i, old) in olds.iter().enumerate() {
                            let new = match &preview {
                                Ok(new) => {
                                    let color = if probs[i].is_some() { th.error } else if new[i] != *old { th.ok } else { th.text };
                                    egui::RichText::new(&new[i]).color(color)
                                }
                                Err(_) => egui::RichText::new(""),
                            };
                            let note = egui::RichText::new(probs.get(i).copied().flatten().map(tr).unwrap_or_default()).color(th.error).small();
                            row(ui, egui::RichText::new(old), new, note);
                        }
                    });
                    if let Err(e) = &preview {
                        ui.colored_label(th.error, e);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ok, dialog_button(ui, tr!("batch-rename"))).clicked() {
                            batch_ok = true;
                        }
                        if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                            close = true;
                        }
                        ui.label(egui::RichText::new(tr!("batch-hint")).color(th.dim).small());
                    });
                    if enter && ok {
                        batch_ok = true;
                    }
                });
                if back_to_rules {
                    *editor = None;
                } else if to_editor && editor.is_none() {
                    // What the rules make now (or the names as they are) is where the editing starts.
                    let names = crate::rename::new_names(items, rules).unwrap_or_else(|_| items.iter().map(|i| i.name.clone()).collect());
                    match crate::actions::temp_area().and_then(|dir| crate::rename::EditorList::start(&dir, &names)) {
                        Ok(e) => {
                            self.edit_in_editor(&e.file);
                            *editor = Some(e);
                        }
                        Err(e) => self.set_status(tr!("batch-editor-failed", error = e), true),
                    }
                }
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
                let (_, esc) = enter_esc(ctx);
                close = esc;
                let mut changed = false;
                let (mut save_scheme, mut open_folder) = (false, false);
                dialog(ctx, &tr!("look-title")).show(ctx, |ui| {
                    ui.set_width(520.0);
                    // Scrolls when the window is too short for all of it.
                    let room = (ctx.content_rect().height() - dialog_top(ctx) - 110.0).max(160.0);
                    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                        egui::Grid::new("appearance").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                            ui.label(tr!("look-scheme"));
                            ui.vertical(|ui| {
                                egui::ComboBox::from_id_salt("scheme").width(300.0).selected_text(self.settings.color_scheme.clone()).show_ui(ui, |ui| {
                                    let all = crate::schemes::all();
                                    for (i, s) in all.iter().enumerate() {
                                        // Your own after the built-in ones, below a line.
                                        if i > 0 && s.file.is_some() && all[i - 1].file.is_none() {
                                            ui.separator();
                                        }
                                        let r = ui.selectable_label(self.settings.color_scheme == s.name, s.name.as_str());
                                        let r = match &s.file {
                                            Some(f) => r.on_hover_text(tilde(f)),
                                            None => r,
                                        };
                                        if r.clicked() {
                                            self.settings.color_scheme = s.name.clone();
                                            changed = true;
                                        }
                                    }
                                });
                                ui.horizontal(|ui| {
                                    save_scheme = ui.small_button(tr!("look-save-scheme")).on_hover_text(tr!("look-save-scheme-tip")).clicked();
                                    open_folder = ui.small_button(tr!("look-schemes-folder")).on_hover_text(tr!("look-schemes-folder-tip", path = crate::schemes::user_dir().map(|d| tilde(&d)).unwrap_or_default())).clicked();
                                });
                                for p in crate::schemes::problems().iter() {
                                    ui.label(egui::RichText::new(p).color(theme::c().error).small());
                                }
                            });
                            ui.end_row();

                            // Stored like any other single colour, under custom_colors.
                            for (key, label) in [("accent", "look-accent"), ("cursor", "look-cursor")] {
                                ui.label(tr(label));
                                ui.horizontal(|ui| {
                                    let th = theme::c();
                                    let mut col = if key == "accent" { th.accent } else { th.cursor };
                                    if ui.color_edit_button_srgba(&mut col).changed() {
                                        self.settings.custom_colors.insert(key.into(), hex_of(col));
                                        changed = true;
                                    }
                                    if self.settings.custom_colors.contains_key(key) && ui.small_button(tr!("look-default")).clicked() {
                                        self.settings.custom_colors.remove(key);
                                        changed = true;
                                    }
                                });
                                ui.end_row();
                            }

                            let s = &mut self.settings;
                            ui.label(tr!("look-ui-font"));
                            ui.horizontal(|ui| {
                                changed |= font_picker(ui, "ui_font", &mut s.ui_font, ui_filter, false);
                                changed |= weight_picker(ui, "ui_weight", &s.ui_font, &mut s.ui_font_weight);
                            });
                            ui.end_row();

                            ui.label(tr!("look-mono-font"));
                            ui.horizontal(|ui| {
                                changed |= font_picker(ui, "mono_font", &mut s.mono_font, mono_filter, true);
                                changed |= weight_picker(ui, "mono_weight", &s.mono_font, &mut s.mono_font_weight);
                            });
                            ui.end_row();

                            ui.label(tr!("look-text-size"));
                            // Apply the size when the slider is let go: resizing while dragging moves
                            // the slider under the mouse and makes the window flicker.
                            let r = ui.add(egui::Slider::new(&mut self.settings.font_size, 9.0..=32.0).step_by(1.0));
                            changed |= r.drag_stopped() || (r.changed() && !r.dragged());
                            ui.end_row();

                            ui.label(tr!("look-rows"));
                            ui.vertical(|ui| {
                            changed |= ui.checkbox(&mut self.settings.striped_rows, tr!("look-striped")).changed();
                            changed |= ui.checkbox(&mut self.settings.cursor_frame, tr!("look-cursor-frame")).changed();
                        });
                            ui.end_row();

                            ui.label(tr!("look-tooltips"));
                            changed |= ui.checkbox(&mut self.settings.tooltips, tr!("look-tooltips-show")).changed();
                            ui.end_row();

                            ui.label(tr!("look-contrast"));
                            ui.add_enabled_ui(self.settings.striped_rows, |ui| {
                                ui.horizontal(|ui| {
                                    let mut pct = theme::stripe_percent(&self.settings, theme::c().light);
                                    let slider = egui::Slider::new(&mut pct, crate::settings::STRIPE_MIN..=crate::settings::STRIPE_MAX)
                                        .step_by(1.0)
                                        .suffix(" %");
                                    if ui.add(slider).changed() {
                                        self.settings.stripe_percent = Some(pct);
                                        changed = true;
                                    }
                                    if self.settings.stripe_percent.is_some() && ui.small_button(tr!("look-default")).clicked() {
                                        self.settings.stripe_percent = None;
                                        changed = true;
                                    }
                                });
                            });
                            ui.end_row();

                            ui.label(tr!("look-bottom-bar"));
                            if ui.checkbox(&mut self.settings.show_key_bar, tr!("look-key-bar")).changed() {
                                self.dirty = true;
                            }
                            ui.end_row();

                            ui.label(tr!("look-panes"));
                            if ui.checkbox(&mut self.settings.stacked_panes, tr!("look-stacked")).changed() {
                                self.dirty = true;
                            }
                            ui.end_row();

                            ui.label(tr!("look-stack"));
                            if ui.checkbox(&mut self.settings.keep_stack, tr!("look-keep-stack")).changed() {
                                self.dirty = true;
                            }
                            ui.end_row();

                            ui.label(tr!("look-folders"));
                            if ui.checkbox(&mut self.settings.show_dotdot, tr!("look-dotdot")).changed() {
                                for p in &mut self.panes {
                                    p.show_dotdot = self.settings.show_dotdot;
                                    p.apply_view();
                                }
                                self.dirty = true;
                            }
                            ui.end_row();
                            ui.label("zoxide");
                            ui.vertical(|ui| {
                                let a = ui.checkbox(&mut self.settings.zoxide_in_go_to, tr!("look-zoxide-go-to")).on_hover_text(tr!("look-zoxide-go-to-tip"));
                                let b = ui.checkbox(&mut self.settings.zoxide_add_visits, tr!("look-zoxide-add")).on_hover_text(tr!("look-zoxide-add-tip"));
                                if a.changed() || b.changed() {
                                    self.dirty = true;
                                }
                            });
                            ui.end_row();

                            ui.label(tr!("look-language"));
                            let lang_name = |code: &str| crate::i18n::BUILT_IN.iter().find(|(c, _, _)| *c == code).map(|(_, n, _)| n.to_string());
                            let shown = if self.settings.language.is_empty() {
                                tr!("look-system-default")
                            } else {
                                lang_name(&self.settings.language).unwrap_or_else(|| self.settings.language.clone())
                            };
                            let mut choice = self.settings.language.clone();
                            egui::ComboBox::from_id_salt("language").width(300.0).selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(&mut choice, String::new(), tr!("look-system-default"));
                                for (code, name, _) in crate::i18n::BUILT_IN {
                                    ui.selectable_value(&mut choice, code.to_string(), *name);
                                }
                            });
                            if choice != self.settings.language {
                                self.settings.language = choice;
                                self.set_language();
                                self.dirty = true;
                            }
                            ui.end_row();

                            ui.label(tr!("look-sort-names"));
                            let shown = self.settings.sort_language.map_or_else(|| tr!("look-system-default"), |c| c.label().to_string());
                            let mut choice = self.settings.sort_language;
                            egui::ComboBox::from_id_salt("sort_language").width(300.0).selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(&mut choice, None, tr!("look-system-default"));
                                for c in crate::pane::Collation::ALL {
                                    ui.selectable_value(&mut choice, Some(c), c.label());
                                }
                            });
                            if choice != self.settings.sort_language {
                                self.settings.sort_language = choice;
                                crate::pane::set_collation(choice);
                                for p in &mut self.panes {
                                    p.resort_names();
                                }
                                self.dirty = true;
                            }
                            ui.end_row();
                            ui.label(tr!("look-files"));
                            changed |= ui.checkbox(&mut self.settings.color_file_types, tr!("look-color-kinds")).changed();
                            ui.end_row();
                        });
                        ui.add_space(10.0);
                        changed |= file_colors(ui, &mut self.settings);
                        extras_ui(ui);
                    });
                    ui.add_space(6.0);
                    if ui.add(dialog_button(ui, tr!("close"))).clicked() {
                        close = true;
                    }
                });
                if save_scheme {
                    changed |= self.save_scheme();
                }
                if open_folder {
                    self.open_schemes_folder();
                }
                if changed {
                    theme::apply(ctx, &self.settings);
                    self.dirty = true;
                }
            }
            Modal::Search(d) => {
                use crate::search_ui::SearchOutcome;
                match d.ui(ctx) {
                    None => {}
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
                            SearchOutcome::Close => {}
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

/// "Overwrite: … With file: …", asked while a copy, move or unpack runs, with
/// Double Commander's choices. Arrow keys move between the buttons, Enter picks,
/// Esc cancels the job. The focus starts on Skip, so a stray Enter loses nothing.
pub struct ConflictDialog {
    pub q: crate::fs_ops::Conflict,
    /// The button with the keyboard focus (see [`CHOICES`]).
    focus: usize,
    /// Showing the less common choices under "Other".
    more: bool,
    /// `Some(name)` while typing a new name for the incoming file.
    rename: Option<String>,
    compare: Compare,
}

enum Compare {
    NotYet,
    Running(std::sync::mpsc::Receiver<String>),
    Done(String),
}

#[derive(Clone, Copy)]
enum Choice {
    Reply(fn() -> Reply),
    Rename,
    Compare,
    Other,
}

/// Where the keyboard focus starts: the "Skip" button.
const SKIP: usize = 1;

/// The buttons, three to a row like Double Commander's; the last row shows under "Other".
/// (Text keys in lang/en.ftl.)
const CHOICES: [(&str, Choice); 13] = [
    ("conflict-overwrite", Choice::Reply(|| Reply::Overwrite)),
    ("conflict-skip", Choice::Reply(|| Reply::Skip)),
    ("conflict-rename", Choice::Rename),
    ("conflict-overwrite-all", Choice::Reply(|| Reply::All(ConflictPolicy::Overwrite))),
    ("conflict-skip-all", Choice::Reply(|| Reply::All(ConflictPolicy::Skip))),
    ("conflict-compare", Choice::Compare),
    ("conflict-overwrite-older", Choice::Reply(|| Reply::All(ConflictPolicy::OverwriteOlder))),
    ("cancel", Choice::Reply(|| Reply::Cancel)),
    ("conflict-other", Choice::Other),
    ("conflict-overwrite-smaller", Choice::Reply(|| Reply::All(ConflictPolicy::OverwriteSmaller))),
    ("conflict-overwrite-larger", Choice::Reply(|| Reply::All(ConflictPolicy::OverwriteLarger))),
    ("conflict-rename-new", Choice::Reply(|| Reply::All(ConflictPolicy::RenameNew))),
    ("conflict-rename-existing", Choice::Reply(|| Reply::All(ConflictPolicy::RenameExisting))),
];

/// Tooltips for the last row (text keys).
const MORE_HINTS: [&str; 4] = ["conflict-smaller-tip", "conflict-larger-tip", "conflict-rename-new-tip", "conflict-rename-existing-tip"];

impl ConflictDialog {
    pub fn new(q: crate::fs_ops::Conflict) -> Self {
        ConflictDialog { q, focus: SKIP, more: false, rename: None, compare: Compare::NotYet }
    }

    fn can_compare(&self) -> bool {
        let (a, b) = (&self.q.new, &self.q.existing);
        a.real.is_some() && b.real.is_some() && !a.is_dir && !b.is_dir
    }

    fn visible(&self) -> usize {
        if self.more { CHOICES.len() } else { 9 }
    }

    /// Draws the dialog. Returns the answer once one is picked.
    pub fn ui(&mut self, ctx: &egui::Context) -> Option<Reply> {
        if let Compare::Running(rx) = &self.compare {
            match rx.try_recv() {
                Ok(msg) => self.compare = Compare::Done(msg),
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            }
        }
        if self.rename.is_some() {
            return self.rename_ui(ctx);
        }
        let n = self.visible();
        let mut picked = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowRight) || i.consume_key(Modifiers::NONE, Key::Tab) {
                self.focus = (self.focus + 1) % n;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) || i.consume_key(Modifiers::SHIFT, Key::Tab) {
                self.focus = (self.focus + n - 1) % n;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) && self.focus + 3 < n {
                self.focus += 3;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) && self.focus >= 3 {
                self.focus -= 3;
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                return Some(7); // Cancel
            }
            (i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Space)).then_some(self.focus)
        });
        let title = if self.q.existing.is_dir { tr!("conflict-folder-exists") } else { tr!("conflict-file-exists") };
        dialog(ctx, &title).show(ctx, |ui| {
            ui.set_width(620.0);
            describe_side(ui, &tr!("conflict-overwrite-side"), &self.q.existing);
            ui.add_space(10.0);
            describe_side(ui, &tr!("conflict-with-side"), &self.q.new);
            match &self.compare {
                Compare::NotYet => {}
                Compare::Running(_) => {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(tr!("conflict-comparing")).color(theme::c().dim));
                }
                Compare::Done(msg) => {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(msg).color(theme::c().accent));
                }
            }
            ui.add_space(14.0);
            let w = (ui.available_width() - 2.0 * 10.0) / 3.0;
            egui::Grid::new("conflict_buttons").spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                for (i, (label, choice)) in CHOICES.iter().enumerate().take(self.visible()) {
                    let enabled = !matches!(choice, Choice::Compare) || self.can_compare();
                    let label = if matches!(choice, Choice::Other) { format!("{} {}", tr(label), if self.more { "▴" } else { "▾" }) } else { tr(label) };
                    let label = if i == self.focus { egui::RichText::new(label).color(theme::on_bar(theme::c().text)) } else { egui::RichText::new(label) };
                    let mut r = add_button(ui, enabled, egui::Button::new(label).min_size(vec2(w, 30.0)), i == self.focus);
                    if i >= 9 {
                        r = r.on_hover_text(tr(MORE_HINTS[i - 9]));
                    }
                    if r.clicked() {
                        picked = Some(i);
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr!("conflict-hint")).color(theme::c().dim).small());
        });
        match CHOICES.get(picked?)?.1 {
            Choice::Reply(r) => Some(r()),
            Choice::Rename => {
                let name = crate::fs_ops::unique_copy_name(&self.q.target).file_name().map(|n| n.to_string_lossy().into_owned());
                self.rename = Some(name.unwrap_or_default());
                None
            }
            Choice::Compare => {
                if self.can_compare() {
                    self.start_compare();
                }
                None
            }
            Choice::Other => {
                self.more = !self.more;
                self.focus = if self.more { 9 } else { 8 };
                None
            }
        }
    }

    fn start_compare(&mut self) {
        let (Some(a), Some(b)) = (self.q.new.real.clone(), self.q.existing.real.clone()) else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use crate::fs_ops::Sameness;
            let msg = match crate::fs_ops::compare_files(&a, &b) {
                Ok(Sameness::Identical) => tr!("compare-identical"),
                Ok(Sameness::DifferentSize) => tr!("compare-size"),
                Ok(Sameness::DifferAt(at)) => tr!("compare-differ-at", byte = group_digits(at)),
                Err(e) => tr!("compare-failed", error = e.to_string()),
            };
            let _ = tx.send(msg);
        });
        self.compare = Compare::Running(rx);
    }

    /// Typing a new name for the incoming file.
    fn rename_ui(&mut self, ctx: &egui::Context) -> Option<Reply> {
        let (enter, esc) = enter_esc(ctx);
        let text = self.rename.as_mut()?;
        let bad = text.contains('/') || text.trim().is_empty();
        let mut ok = enter && !bad;
        let mut back = esc;
        dialog(ctx, &tr!("conflict-rename-title")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(tr!("conflict-rename-text", name = self.q.target.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(text).id(egui::Id::unique("conflict_rename")).desired_width(f32::INFINITY));
            if !r.has_focus() {
                r.request_focus();
            }
            if bad && !text.is_empty() {
                ui.label(egui::RichText::new(tr!("name-no-slash")).color(theme::c().error).small());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!bad, dialog_button(ui, tr!("ok"))).clicked() {
                    ok = true;
                }
                if ui.add(dialog_button(ui, tr!("back"))).clicked() {
                    back = true;
                }
            });
        });
        if back {
            self.rename = None;
            return None;
        }
        if ok {
            let name = self.rename.take()?;
            let dir = self.q.target.parent().map(Path::to_path_buf).unwrap_or_default();
            return Some(Reply::RenameTo(dir.join(name.trim())));
        }
        None
    }
}

/// "Overwrite:" + path + "77 232 bytes, 2026-11-18 14:59:18".
fn describe_side(ui: &mut egui::Ui, heading: &str, f: &FileInfo) {
    ui.label(egui::RichText::new(heading).color(theme::c().dim));
    ui.add(egui::Label::new(egui::RichText::new(&f.shown).color(theme::c().text)).wrap());
    let what = if f.is_dir { tr!("conflict-folder") } else { tr!("conflict-bytes", bytes = group_digits(f.size)) };
    let when = f
        .modified
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| tr!("unknown-date"));
    ui.label(egui::RichText::new(format!("{what}, {when}")).color(theme::c().dim));
}

/// 77232 -> "77 232" (thin groups, like Double Commander shows sizes).
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

/// Draws the searchable list. Returns (close, picked item).
fn palette_ui(ctx: &egui::Context, st: &mut PaletteState) -> (bool, Option<PaletteTarget>) {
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

/// A searchable list of installed fonts. Returns true when the choice changed.
/// One entry in the keyboard's row menu: the command, its title and its keys.
pub struct MenuItem {
    pub id: &'static str,
    pub title: String,
    pub keys: String,
}

/// The keyboard's version of a row's right-click menu: arrows, Enter, Esc, or the
/// first letter of an item. Returns (close, the command chosen).
fn row_menu_ui(ctx: &egui::Context, at: egui::Pos2, selected: &mut usize, items: &[MenuItem]) -> (bool, Option<&'static str>) {
    let n = items.len();
    if n == 0 {
        return (true, None);
    }
    let (esc, enter, up, down, home, end, typed) = ctx.input_mut(|i| {
        let mut k = |key| i.consume_key(Modifiers::NONE, key);
        let keys = (k(Key::Escape), k(Key::Enter), k(Key::ArrowUp), k(Key::ArrowDown), k(Key::Home) || k(Key::PageUp), k(Key::End) || k(Key::PageDown));
        let typed = i.events.iter().find_map(|e| match e {
            egui::Event::Text(t) => t.chars().next(),
            _ => None,
        });
        (keys.0, keys.1, keys.2, keys.3, keys.4, keys.5, typed)
    });
    if esc {
        return (true, None);
    }
    if enter {
        return (true, Some(items[*selected].id));
    }
    if down {
        *selected = (*selected + 1) % n;
    }
    if up {
        *selected = (*selected + n - 1) % n;
    }
    if home {
        *selected = 0;
    }
    if end {
        *selected = n - 1;
    }
    // A letter moves to the next item starting with it.
    if let Some(c) = typed.filter(|c| c.is_alphanumeric()).map(|c| c.to_lowercase().next().unwrap_or(c)) {
        let starts = |i: usize| items[i].title.to_lowercase().starts_with(c);
        if let Some(i) = (1..=n).map(|d| (*selected + d) % n).find(|&i| starts(i)) {
            *selected = i;
        }
    }
    let th = theme::c();
    let mut chosen = None;
    let r = egui::Area::new(egui::Id::unique("row_menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(340.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let font = FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size);
            let small = egui::TextStyle::Small.resolve(ui.style());
            let row_h = theme::row_height(font.size);
            for (i, item) in items.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let paint = ui.painter_at(rect);
                if i == *selected {
                    paint.rect_filled(rect, 0.0, th.cursor);
                } else if resp.hovered() {
                    paint.rect_filled(rect, 0.0, th.text.gamma_multiply(0.05));
                }
                let on = |c| if i == *selected { theme::on_bar(c) } else { c };
                paint.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, &item.title, font.clone(), on(th.text));
                paint.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, &item.keys, small.clone(), on(th.dim));
                crate::a11y::row(&resp, || if item.keys.is_empty() { item.title.clone() } else { format!("{}, {}", item.title, item.keys) }, None);
                if i == *selected {
                    crate::a11y::cursor(ui.ctx(), resp.id, true);
                }
                if resp.clicked() {
                    chosen = Some(item.id);
                }
            }
        });
    });
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p)));
    (outside || chosen.is_some(), chosen)
}

/// A colour as the settings file writes it: "#rrggbb".
fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The kinds of file as named in Settings, in `Category::ALL` order.
/// A made-up file of each kind, for the colour list in Settings.
const KIND_SAMPLES: [&str; 8] = ["photo.jpg", "Boat trip.mp4", "Night Train.flac", "report.pdf", "backup.zip", "main.rs", "Duopane.AppImage", "notes.txt~"];

/// The colour list in Settings: made-up files in their colours, each with a
/// colour button, then the user's own file types. Returns true when something changed.
fn file_colors(ui: &mut egui::Ui, s: &mut crate::settings::Settings) -> bool {
    use crate::filetypes::Category;
    use egui::{Align, Layout, RichText};
    let th = theme::c();
    let kinds = s.color_file_types;
    let font = FontId::proportional(s.font_size);
    let row_h = theme::row_height(s.font_size);
    let mut changed = false;
    // Name, colour, and the custom_colors key and tooltip for its colour button.
    let mut rows: Vec<(String, Color32, Option<&str>, String)> = vec![
        (format!("🗀  {}", tr!("look-folder")), th.folder, Some("folder"), tr!("look-folders")),
    ];
    for ((cat, name), label) in Category::ALL.into_iter().zip(KIND_SAMPLES).zip(FILE_KIND_NAMES) {
        rows.push((format!("🗋  {name}"), theme::file_color(cat).unwrap_or(th.text), kinds.then_some(cat.key()), tr(label)));
    }
    rows.push(("🗋  link ↗".into(), th.symlink, Some("symlink"), tr!("look-links")));

    let focus_new = egui::Id::unique("focus_new_file_type");
    let mut remove = None;
    egui::Frame::new().fill(th.pane).inner_margin(4.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, (name, col, key, tip)) in rows.iter().enumerate() {
            let mut row = preview_row(ui, i, row_h);
            row.label(RichText::new(name).font(font.clone()).color(*col));
            if let Some(key) = key {
                row.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut c = *col;
                    if ui.color_edit_button_srgba(&mut c).on_hover_text(tip).changed() {
                        s.custom_colors.insert(key.to_string(), hex_of(c));
                        changed = true;
                    }
                });
            }
        }
        if !kinds {
            return;
        }
        let last = s.file_type_colors.len().saturating_sub(1);
        for (j, f) in s.file_type_colors.iter_mut().enumerate() {
            let mut row = preview_row(ui, rows.len() + j, row_h);
            let mut col = theme::parse_hex(&f.color).unwrap_or(th.text);
            row.label(RichText::new("🗋 ").font(font.clone()).color(col));
            row.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("×").on_hover_text(tr!("look-type-remove")).clicked() {
                    remove = Some(j);
                }
                if ui.color_edit_button_srgba(&mut col).changed() {
                    f.color = hex_of(col);
                    changed = true;
                }
                let edit = egui::TextEdit::singleline(&mut f.extensions)
                    .hint_text(tr!("look-type-hint"))
                    .frame(egui::Frame::NONE)
                    .font(font.clone())
                    .text_color(col)
                    .desired_width(ui.available_width());
                let r = ui.add(edit);
                changed |= r.changed();
                // A row just added gets the keyboard, ready for the extensions.
                if j == last && ui.data_mut(|d| d.remove_temp::<bool>(focus_new)).is_some() {
                    r.request_focus();
                }
            });
        }
    });
    if let Some(j) = remove {
        s.file_type_colors.remove(j);
        changed = true;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if kinds && ui.small_button(tr!("look-add-type")).clicked() {
            let color = hex_of(th.accent);
            s.file_type_colors.push(crate::settings::FileTypeColor { extensions: String::new(), color });
            ui.data_mut(|d| d.insert_temp(focus_new, true));
            changed = true;
        }
        let keys = || ["folder", "symlink"].into_iter().chain(Category::ALL.iter().map(|c| c.key()));
        if keys().any(|k| s.custom_colors.contains_key(k)) && ui.small_button(tr!("look-default")).clicked() {
            for k in keys() {
                s.custom_colors.remove(k);
            }
            changed = true;
        }
    });
    changed
}

/// One row of the colour list: its stripe painted, and a place for its contents.
fn preview_row(ui: &mut egui::Ui, i: usize, h: f32) -> egui::Ui {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::hover());
    if let Some(c) = theme::c().stripe.filter(|_| i % 2 == 1) {
        ui.painter().rect_filled(r, 0.0, c);
    }
    let inner = r.shrink2(egui::vec2(8.0, 0.0));
    ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)))
}

const FILE_KIND_NAMES: [&str; 8] = ["kind-pictures", "kind-video", "kind-music", "kind-documents", "kind-archives", "kind-code", "kind-programs", "kind-temporary"];

/// Where the source lives (shown as a link in the About box).
const REPOSITORY: &str = "https://github.com/rymdimperiet/duopane";

/// What Duopane can use when it's installed, and whether it is.
fn extras_ui(ui: &mut egui::Ui) {
    let th = theme::c();
    ui.add_space(14.0);
    ui.label(egui::RichText::new(tr("extras-heading")).strong().color(th.text));
    ui.label(egui::RichText::new(tr("extras-intro")).color(th.dim));
    ui.add_space(4.0);
    let found = crate::extras::found();
    egui::Grid::new("extras").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
        for (i, e) in crate::extras::list().iter().enumerate() {
            ui.label(egui::RichText::new(e.name).color(th.text));
            match found.as_ref().map(|f| f[i]) {
                Some(true) => ui.label(egui::RichText::new(tr("extras-installed")).color(th.ok)),
                Some(false) => ui.label(egui::RichText::new(tr("extras-missing")).color(th.error)),
                None => ui.label(egui::RichText::new(tr("extras-checking")).color(th.dim)),
            };
            ui.label(egui::RichText::new(&e.what).color(th.dim));
            ui.end_row();
        }
    });
    ui.add_space(4.0);
    ui.hyperlink_to(tr("extras-packages"), format!("{REPOSITORY}#extras"));
}

/// The About box: icon, version, build details, credits. Returns true when closed.
/// The keys worth knowing first, and what they do.
const WELCOME_KEYS: [(&str, &str); 9] = [
    ("Tab", "welcome-panes"),
    ("Enter, Backspace", "welcome-open"),
    ("Insert", "welcome-select"),
    ("F5, F6", "welcome-copy"),
    ("Ctrl+P", "welcome-go-to"),
    ("Ctrl+F", "welcome-find"),
    ("Ctrl+G", "welcome-stack"),
    ("Ctrl+Shift+P", "welcome-palette"),
    ("F1", "welcome-help"),
];

/// The first start. Returns Some once a button is pressed: true for Settings.
fn welcome_ui(ctx: &egui::Context) -> Option<bool> {
    let th = theme::c();
    let mut pressed = None;
    dialog(ctx, &tr!("welcome-title")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.label(egui::RichText::new(tr!("welcome-intro")).color(th.text));
        ui.add_space(10.0);
        egui::Grid::new("welcome_keys").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
            for (key, what) in WELCOME_KEYS {
                ui.label(egui::RichText::new(key).color(th.accent));
                ui.label(tr(what));
                ui.end_row();
            }
        });
        ui.add_space(10.0);
        ui.label(egui::RichText::new(tr!("welcome-more")).color(th.dim));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(tr!("welcome-again")).color(th.dim));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.add(dialog_button(ui, tr!("welcome-start"))).clicked() {
                pressed = Some(false);
            }
            if ui.add(dialog_button(ui, tr!("welcome-appearance"))).clicked() {
                pressed = Some(true);
            }
        });
    });
    pressed
}

fn about_ui(ctx: &egui::Context, update: Option<&crate::update::Release>) -> bool {
    let th = theme::c();
    let mut close = false;
    keep_focus_in(ctx, egui::Id::unique("modal_dialog"));
    egui::Window::new(tr!("about-title"))
        .id(egui::Id::unique("modal_dialog"))
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .order(egui::Order::Foreground)
        .fade_in(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(340.0);
            ui.vertical_centered(|ui| {
                ui.add_space(14.0);
                ui.add(egui::Image::from_bytes("bytes://duopane-icon.png", include_bytes!("../packaging/duopane.png")).fit_to_exact_size(vec2(96.0, 96.0)));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Duopane").heading().strong().color(th.text));
                ui.label(egui::RichText::new(tr!("about-version", version = env!("CARGO_PKG_VERSION"))).color(th.text));
                if let Some(u) = update {
                    if ui.link(tr!("about-newer", version = &u.version)).on_hover_text(&u.url).clicked() {
                        let _ = open::that_detached(&u.url);
                    }
                }
                ui.label(egui::RichText::new(tr!("about-tagline")).color(th.dim));
                ui.add_space(10.0);
                for line in [
                    tr!("about-commit", commit = env!("DUOPANE_COMMIT"), date = env!("DUOPANE_BUILD_DATE")),
                    tr!("about-build", profile = env!("DUOPANE_PROFILE"), target = env!("DUOPANE_TARGET")),
                    env!("DUOPANE_RUSTC").to_string(),
                ] {
                    ui.label(egui::RichText::new(line).small().color(th.dim));
                }
                ui.add_space(10.0);
                if ui.link(tr!("about-source")).on_hover_text(REPOSITORY).clicked() {
                    let _ = open::that_detached(REPOSITORY);
                }
                ui.add_space(10.0);
                ui.label(egui::RichText::new(tr!("about-coded-with")).color(th.text));
                ui.label(
                    egui::RichText::new(tr!("about-shoulders"))
                        .italics()
                        .color(th.dim),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new(tr!("about-licence")).small().color(th.dim));
                ui.add_space(12.0);
                if ui.add(dialog_button(ui, tr!("close"))).clicked() {
                    close = true;
                }
                ui.add_space(8.0);
            });
        });
    close
}

/// The weight of a chosen font (Light, Regular, Bold…), from those installed.
/// Hidden for the built-in font and for families with a single weight.
fn weight_picker(ui: &mut egui::Ui, id: &str, family: &str, weight: &mut u16) -> bool {
    let weights = if family.is_empty() { Vec::new() } else { theme::font_weights(family) };
    if weights.len() < 2 {
        return false;
    }
    // Show what will actually be used: the installed weight nearest the setting.
    let nearest = *weights.iter().min_by_key(|w| w.abs_diff(*weight)).unwrap_or(&400);
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(theme::weight_name(nearest)).show_ui(ui, |ui| {
        for w in weights {
            if ui.selectable_label(w == nearest, format!("{} ({w})", theme::weight_name(w))).clicked() {
                *weight = w;
                changed = true;
            }
        }
    });
    changed
}

fn font_picker(ui: &mut egui::Ui, id: &str, value: &mut String, filter: &mut String, mono: bool) -> bool {
    let mut changed = false;
    let shown = if value.is_empty() { tr!("font-built-in") } else { value.clone() };
    egui::ComboBox::from_id_salt(id).width(300.0).height(360.0).selected_text(shown).show_ui(ui, |ui| {
        ui.add(egui::TextEdit::singleline(filter).hint_text(tr!("font-filter")).desired_width(f32::INFINITY));
        if ui.selectable_label(value.is_empty(), tr!("font-built-in")).clicked() {
            value.clear();
            changed = true;
        }
        let f = filter.to_lowercase();
        let mut list = theme::font_families(mono);
        if list.is_empty() {
            list = theme::font_families(false);
        }
        for name in list.iter().filter(|n| f.is_empty() || n.to_lowercase().contains(&f)).take(400) {
            if ui.selectable_label(value == name, name.as_str()).clicked() {
                *value = name.clone();
                changed = true;
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs_ops::Conflict;

    /// F2 in the command palette waits for a key; Ctrl+C comes as a clipboard
    /// event and still counts, Del and Backspace clear and reset, Esc leaves it.
    #[test]
    fn palette_takes_a_new_key() {
        use crate::app::CmdRef;
        use crate::commands::Shortcut;
        let ctx = egui::Context::default();
        let item = |i: usize, t: &str| PaletteItem { title: t.into(), detail: String::new(), target: PaletteTarget::Cmd(CmdRef::Builtin(i)), boost: 0 };
        let mut st = PaletteState::new(PaletteKind::Commands, vec![item(0, "Copy"), item(1, "Move")]);
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let frame = |st: &mut PaletteState, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 700.0))), events, ..Default::default() };
            let mut out = (false, None);
            ctx.run_ui(input, |ui| out = palette_ui(ui.ctx(), st)).drop_without_applying_deltas();
            out
        };
        frame(&mut st, vec![]);
        frame(&mut st, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        frame(&mut st, vec![key(Key::F2, Modifiers::NONE)]);
        assert_eq!(st.capture, Some(CmdRef::Builtin(1)));
        // Ctrl and Shift come as keys of their own first, as from a real keyboard.
        frame(&mut st, vec![key(Key::ControlLeft, Modifiers::NONE)]);
        frame(&mut st, vec![key(Key::ShiftLeft, Modifiers::CTRL), key(Key::AltLeft, Modifiers::CTRL | Modifiers::SHIFT)]);
        assert_eq!(st.capture, Some(CmdRef::Builtin(1)), "still waiting for the key itself");
        let (close, pick) = frame(&mut st, vec![key(Key::K, Modifiers::CTRL | Modifiers::SHIFT | Modifiers::ALT), egui::Event::Text("K".into())]);
        assert!(!close && pick.is_none(), "the palette stays open");
        assert!(st.query.is_empty(), "the key didn't land in the search box");
        match st.rebind.take() {
            Some((CmdRef::Builtin(1), Rebind::Set(s))) => assert_eq!(s, Shortcut::parse("Ctrl+Alt+Shift+K").unwrap()),
            _ => panic!("no new key"),
        }
        let mut press = |e: egui::Event| {
            frame(&mut st, vec![key(Key::F2, Modifiers::NONE)]);
            frame(&mut st, vec![e]);
            st.rebind.take().map(|(_, r)| r)
        };
        assert!(matches!(press(egui::Event::Copy), Some(Rebind::Set(s)) if s.label() == "Ctrl+C"));
        assert!(matches!(press(key(Key::Delete, Modifiers::NONE)), Some(Rebind::Clear)));
        assert!(matches!(press(key(Key::Backspace, Modifiers::NONE)), Some(Rebind::Default)));
        assert!(press(key(Key::Escape, Modifiers::NONE)).is_none());
        assert!(st.capture.is_none());
        // Esc out of key capture leaves the palette open; the next one closes it.
        assert!(frame(&mut st, vec![key(Key::Escape, Modifiers::NONE)]).0);
    }

    /// The focused button keeps its size under the mouse, so the dialog
    /// around it doesn't jump.
    #[test]
    fn focused_button_keeps_its_size_when_hovered() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &crate::settings::Settings::default());
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), events, ..Default::default() };
            let mut rect = egui::Rect::NOTHING;
            ctx.run_ui(input, |ui| rect = add_button(ui, true, egui::Button::new(egui::RichText::new("Clear").strong()), true).rect).drop_without_applying_deltas();
            rect
        };
        let idle = frame(vec![]);
        frame(vec![egui::Event::PointerMoved(idle.center())]);
        let hovered = frame(vec![egui::Event::PointerMoved(idle.center())]);
        assert_eq!(idle.size(), hovered.size());
    }

    /// Tab goes round the dialog's own fields and buttons, never out to the
    /// key bar (or anything else) behind it; a drop-down in the dialog still works.
    #[test]
    fn tab_stays_in_the_dialog() {
        struct Drawn {
            behind: Vec<egui::Id>,
            inside: Vec<egui::Id>,
            combo: egui::Rect,
            second: egui::Rect,
        }
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &crate::settings::Settings::default());
        let (mut a, mut b, mut pick) = (String::new(), String::new(), 0);
        let mut frame = |events: Vec<egui::Event>| -> Drawn {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 700.0))), events, ..Default::default() };
            let mut d = Drawn { behind: vec![], inside: vec![], combo: egui::Rect::NOTHING, second: egui::Rect::NOTHING };
            ctx.run_ui(input, |root| {
                // The key bar, under the dialog.
                d.behind = (0..3).map(|i| root.button(format!("F{i}")).id).collect();
                dialog(root.ctx(), "Test").show(root.ctx(), |ui| {
                    d.inside = vec![ui.text_edit_singleline(&mut a).id, ui.text_edit_singleline(&mut b).id];
                    d.combo = egui::ComboBox::from_id_salt("pick").selected_text(format!("{pick}")).show_ui(ui, |ui| {
                        d.second = ui.selectable_value(&mut pick, 2, "2").rect;
                    }).response.rect;
                    d.inside.push(ui.button("OK").id);
                });
            }).drop_without_applying_deltas();
            d
        };
        frame(vec![]);
        let d = frame(vec![]);
        let tab = egui::Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let mut seen = std::collections::HashSet::new();
        for _ in 0..12 {
            frame(vec![tab.clone()]);
            let f = ctx.memory(|m| m.focused());
            assert!(f.is_none_or(|f| !d.behind.contains(&f)), "Tab went out of the dialog");
            seen.extend(f);
        }
        assert!(d.inside.iter().any(|i| seen.contains(i)), "Tab went round the dialog's own fields");
        // The drop-down opens over the dialog, and its choices can be clicked.
        let click = |p: egui::Pos2| vec![
            egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
            egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
        ];
        frame(vec![egui::Event::PointerMoved(d.combo.center())]);
        frame(click(d.combo.center()));
        let open = frame(vec![]);
        frame(vec![egui::Event::PointerMoved(open.second.center())]);
        drop(frame(click(open.second.center())));
        frame(vec![]);
        drop(frame);
        assert_eq!(pick, 2, "a choice in the drop-down was picked");
    }

    /// Tab onto a number field (batch rename's counter) mustn't change its size.
    #[test]
    fn number_fields_keep_their_size_when_focused() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &crate::settings::Settings::default());
        let mut v: i64 = 1;
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), events, ..Default::default() };
            let mut out = (egui::Rect::NOTHING, false);
            ctx.run_ui(input, |ui| {
                let row = ui.horizontal(|ui| {
                    ui.label("start");
                    let r = number_field(ui, egui::DragValue::new(&mut v));
                    out.1 = r.has_focus();
                });
                out.0 = row.response.rect;
            }).drop_without_applying_deltas();
            out
        };
        let (idle, _) = frame(vec![]);
        let tab = egui::Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(vec![tab]);
        let (focused, has) = frame(vec![]);
        assert!(has, "Tab put the focus on it");
        assert_eq!(idle.size(), focused.size());
    }

    /// A number field has the same background as the text boxes beside it.
    #[test]
    fn number_fields_look_like_text_boxes() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, &crate::settings::Settings::default());
        let (mut text, mut v) = (String::from("a"), 1i64);
        let (mut t_rect, mut n_rect) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), ..Default::default() };
        let out = ctx.run_ui(input, |ui| {
            t_rect = ui.text_edit_singleline(&mut text).rect;
            n_rect = number_field(ui, egui::DragValue::new(&mut v)).rect;
        });
        // The fill of the box drawn where each one is.
        let fill = |r: egui::Rect| {
            out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Rect(s) if s.rect.intersects(r) && s.rect.area() >= r.area() * 0.5 && s.fill != egui::Color32::TRANSPARENT => Some(s.fill),
                _ => None,
            })
        };
        let (t, n) = (fill(t_rect), fill(n_rect));
        out.drop_without_applying_deltas();
        assert!(t.is_some(), "the text box has a background");
        assert_eq!(n, t);
    }

    /// Opens the conflict dialog, presses `keys` one frame each, and returns the
    /// answer it gave (if any).
    fn press(keys: &[Key]) -> Option<Reply> {
        let info = |p: &str| FileInfo::of(Path::new(p));
        let (q, _rx) = Conflict::for_test(info("/new/x.txt"), info("/old/x.txt"), PathBuf::from("/old/x.txt"));
        let mut d = ConflictDialog::new(q);
        let ctx = egui::Context::default();
        let mut answer = None;
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_pass(input, |ctx| {
                if let Some(r) = d.ui(ctx) {
                    answer = Some(r);
                }
            }).drop_without_applying_deltas();
        };
        frame(vec![]);
        for &key in keys {
            frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        }
        answer
    }

    #[test]
    fn keyboard_row_menu() {
        let ctx = egui::Context::default();
        let menu = crate::ui::row_menu("notes", false, false);
        let items: Vec<MenuItem> = menu.iter().map(|(id, t)| MenuItem { id, title: t.clone(), keys: String::new() }).collect();
        let run = |events: Vec<egui::Event>, selected: &mut usize| {
            let mut out = (false, None);
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_pass(input, |ctx| out = row_menu_ui(ctx, egui::pos2(10.0, 10.0), selected, &items)).drop_without_applying_deltas();
            out
        };
        let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let mut sel = 0;
        assert_eq!(run(vec![], &mut sel), (false, None));
        assert_eq!(run(vec![key(Key::ArrowDown)], &mut sel), (false, None));
        assert_eq!(run(vec![key(Key::Enter)], &mut sel), (true, Some("open_with")));
        // Up from the top wraps to the last item; a letter jumps to the next item starting with it.
        let mut sel = 0;
        run(vec![key(Key::ArrowUp)], &mut sel);
        assert_eq!(menu[sel].0, "properties");
        run(vec![egui::Event::Text("r".into())], &mut sel);
        assert_eq!(menu[sel].0, "rename");
        assert_eq!(run(vec![key(Key::Escape)], &mut sel), (true, None));
    }

    #[test]
    fn long_paths_lose_their_start() {
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let font = FontId::proportional(14.0);
                let path = "~/.cache/duopane/mounts/per@host/.cache/com.bitwarden.desktop";
                assert_eq!(fit_end(ui, path, 10_000.0, &font), path);
                let short = fit_end(ui, path, 250.0, &font);
                assert!(short.starts_with('…') && short.ends_with("com.bitwarden.desktop"), "{short}");
                assert!(text_width(ui, &short, &font) <= 250.0);
                assert_eq!(fit_end(ui, path, 1.0, &font), "");
            });
        }).drop_without_applying_deltas();
    }

    #[test]
    fn about_box() {
        let date = env!("DUOPANE_BUILD_DATE");
        assert!(date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-', "{date}");
        eprintln!("about: {} | {} | {} | {} | {}", env!("DUOPANE_COMMIT"), date, env!("DUOPANE_PROFILE"), env!("DUOPANE_TARGET"), env!("DUOPANE_RUSTC"));
        // It draws, and stays open until closed.
        let ctx = egui::Context::default();
        let mut closed = true;
        ctx.run_pass(egui::RawInput::default(), |ctx| closed = about_ui(ctx, None)).drop_without_applying_deltas();
        assert!(!closed);
    }

    #[test]
    fn conflict_dialog_keys() {
        // The focus starts on Skip: a stray Enter never overwrites.
        assert_eq!(press(&[Key::Enter]), Some(Reply::Skip));
        assert_eq!(press(&[Key::ArrowLeft, Key::Enter]), Some(Reply::Overwrite));
        assert_eq!(press(&[Key::ArrowDown, Key::Enter]), Some(Reply::All(ConflictPolicy::Skip)));
        assert_eq!(press(&[Key::ArrowLeft, Key::ArrowDown, Key::ArrowDown, Key::Enter]), Some(Reply::All(ConflictPolicy::OverwriteOlder)));
        assert_eq!(press(&[Key::Escape]), Some(Reply::Cancel));
        // "Other" opens the extra row with the focus on its first button.
        let other = [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight, Key::Enter];
        assert_eq!(press(&[&other[..], &[Key::Enter]].concat()), Some(Reply::All(ConflictPolicy::OverwriteSmaller)));
        assert_eq!(press(&[&other[..], &[Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::Enter]].concat()), Some(Reply::All(ConflictPolicy::RenameExisting)));
        // Rename suggests a free name; Enter accepts it, Esc goes back to the choices.
        assert_eq!(press(&[Key::ArrowRight, Key::Enter, Key::Enter]), Some(Reply::RenameTo(PathBuf::from("/old/x copy.txt"))));
        assert_eq!(press(&[Key::ArrowRight, Key::Enter, Key::Escape]), None);
        // Compare can't run on files that don't exist, so nothing happens.
        assert_eq!(press(&[Key::ArrowDown, Key::ArrowRight, Key::Enter]), None);
    }
}

