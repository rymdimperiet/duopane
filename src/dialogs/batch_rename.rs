//! Batch rename (Ctrl+M).

use super::*;

impl App {
    /// Batch rename (Ctrl+M): the rules, the list of new names, and Ctrl+E for your editor.
    /// Gives (close, rename).
    pub(super) fn batch_rename_dialog(&mut self, ctx: &egui::Context, items: &mut [crate::rename::Item], others: &mut std::collections::HashSet<String>, rules: &mut crate::rename::Rules, editor: &mut Option<crate::rename::EditorList>, first: &mut bool) -> (bool, bool) {
        let mut batch_ok = false;
        let (enter, esc) = enter_esc(ctx);
        let mut close = esc;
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
        (close, batch_ok)
    }
}
