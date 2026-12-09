//! Making and changing custom commands, without editing the settings file.

use super::*;
use crate::commands::Shortcut;
use crate::settings::CustomCommand;

/// What's wrong with a key as typed, if anything: it doesn't read as a key
/// (true: it can't be saved), or another command has it (then this one takes
/// it). `builtin` names the built-in command a key belongs to.
pub(super) fn key_problem(builtin: &impl Fn(Shortcut) -> Option<String>, list: &[CustomCommand], at: usize, text: &str) -> Option<(String, bool)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let Some(s) = Shortcut::parse(text) else {
        return Some((tr!("custom-edit-bad-key", key = text), true));
    };
    let other = list.iter().enumerate().find(|(i, c)| *i != at && c.keys.iter().any(|k| Shortcut::parse(k) == Some(s))).map(|(_, c)| c.title.clone());
    let other = other.or_else(|| builtin(s));
    other.map(|o| (tr!("custom-edit-key-used", key = s.label(), command = o), false))
}

/// The dialog's width, and the list's within it.
const WIDTH: f32 = 720.0;
const LIST_W: f32 = 200.0;

/// Draws the dialog. Gives (close, save).
pub(super) fn custom_commands_ui(ctx: &egui::Context, list: &mut Vec<CustomCommand>, at: &mut usize, keys: &mut String, builtin: impl Fn(Shortcut) -> Option<String>) -> (bool, bool) {
    let (_, esc) = enter_esc(ctx);
    let mut close = esc;
    let mut save = false;
    let mut pick: Option<usize> = None;
    dialog(ctx, &tr!("custom-edit-title")).show(ctx, |ui| {
        ui.set_width(WIDTH);
        // Scrolls when the window is too short for all of it; the buttons stay in sight.
        let room = (ctx.content_rect().height() - dialog_top(ctx) - 120.0).max(160.0);
        let problems = egui::ScrollArea::vertical().id_salt("custom_cmds_all").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                // The list, and adding, removing and ordering.
                ui.vertical(|ui| {
                    ui.set_width(LIST_W);
                    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (i, c) in list.iter().enumerate() {
                            let title = if c.title.trim().is_empty() { tr!("custom-edit-untitled") } else { c.title.clone() };
                            if ui.add(egui::Button::selectable(i == *at, title).truncate()).clicked() {
                                pick = Some(i);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(dialog_button(ui, tr!("custom-edit-new"))).clicked() {
                            list.push(CustomCommand { title: tr!("custom-edit-new-title"), ..CustomCommand::default() });
                            pick = Some(list.len() - 1);
                        }
                        if ui.add_enabled(!list.is_empty(), dialog_button(ui, tr!("custom-edit-remove"))).clicked() {
                            list.remove(*at);
                            pick = Some(at.saturating_sub(1).min(list.len().saturating_sub(1)));
                        }
                        if ui.add_enabled(*at > 0, dialog_button(ui, "↑")).on_hover_text(tr!("custom-edit-up")).clicked() {
                            list.swap(*at, *at - 1);
                            *at -= 1;
                        }
                        if ui.add_enabled(*at + 1 < list.len(), dialog_button(ui, "↓")).on_hover_text(tr!("custom-edit-down")).clicked() {
                            list.swap(*at, *at + 1);
                            *at += 1;
                        }
                    });
                });
                ui.separator();
                // The one picked: each label above its field, so nothing pushes the dialog wider.
                ui.vertical(|ui| {
                    let w = ui.available_width();
                    ui.set_width(w);
                    let Some(c) = list.get_mut(*at) else {
                        ui.add(egui::Label::new(egui::RichText::new(tr!("custom-edit-empty")).color(theme::c().dim)).wrap());
                        return;
                    };
                    ui.label(tr!("custom-edit-name"));
                    ui.add(egui::TextEdit::singleline(&mut c.title).desired_width(w));
                    ui.add_space(4.0);
                    ui.label(tr!("custom-edit-run"));
                    // A long script scrolls inside its box.
                    egui::ScrollArea::vertical().id_salt("custom_cmd_run").max_height(140.0).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut c.run).code_editor().desired_rows(3).desired_width(w).hint_text("ffmpeg -n -i {path} {stem}.mp3"));
                    });
                    ui.add(egui::Label::new(egui::RichText::new(tr!("custom-edit-placeholders")).small().color(theme::c().dim)).wrap());
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(tr!("custom-edit-key"));
                        ui.add(egui::TextEdit::singleline(keys).desired_width((w * 0.5).min(220.0)).hint_text("Ctrl+Shift+E"));
                    });
                    c.keys = keys.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
                    ui.add_space(4.0);
                    ui.checkbox(&mut c.each, tr!("custom-edit-each")).on_hover_text(tr!("custom-edit-each-tip"));
                    ui.checkbox(&mut c.show_output, tr!("custom-edit-show-output"));
                    ui.checkbox(&mut c.terminal, tr!("custom-edit-terminal"));
                });
            });
            // What's wrong with the keys, if anything.
            let problems: Vec<(String, bool)> = keys.split(',').filter_map(|k| key_problem(&builtin, list, *at, k)).collect();
            for (p, bad) in &problems {
                ui.add(egui::Label::new(egui::RichText::new(p).color(if *bad { theme::c().error } else { theme::c().dim })).wrap());
            }
            problems
        }).inner;
        let can_save = !problems.iter().any(|(_, bad)| *bad);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(can_save, dialog_button(ui, tr!("custom-edit-save"))).clicked() {
                save = true;
            }
            if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                close = true;
            }
        });
    });
    if let Some(i) = pick {
        *at = i;
        *keys = list.get(i).map(|c| c.keys.join(", ")).unwrap_or_default();
    }
    (close, save)
}

impl App {
    /// The custom commands dialog. Gives whether to close.
    pub(super) fn custom_commands_dialog(&mut self, ctx: &egui::Context, list: &mut Vec<CustomCommand>, at: &mut usize, keys: &mut String) -> bool {
        let builtin = |s: Shortcut| match self.bindings.get(&s) {
            Some(CmdRef::Builtin(i)) => Some(self.commands[*i].title.clone()),
            _ => None,
        };
        let (close, save) = custom_commands_ui(ctx, list, at, keys, builtin);
        if save {
            // Commands with nothing to run are left out.
            self.settings.custom_commands = list.iter().filter(|c| !c.run.trim().is_empty()).cloned().collect();
            self.rebuild_bindings();
            self.dirty = true;
            self.set_status(tr!("custom-edit-saved"), false);
        }
        close || save
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_checked_as_typed() {
        let list = vec![
            CustomCommand { title: "Mine".into(), run: "x".into(), keys: vec!["Ctrl+Shift+E".into()], ..Default::default() },
            CustomCommand { title: "New".into(), run: "y".into(), ..Default::default() },
        ];
        let builtin = &|s: Shortcut| (s == Shortcut::parse("F5").unwrap()).then(|| "Copy".to_string());
        assert_eq!(key_problem(builtin, &list, 1, ""), None);
        assert_eq!(key_problem(builtin, &list, 1, "Ctrl+Shift+Y"), None, "a free key");
        let (_, bad) = key_problem(builtin, &list, 1, "Ctrl+Shfit+Y").unwrap();
        assert!(bad, "a typo can't be saved");
        let (why, bad) = key_problem(builtin, &list, 1, "ctrl+shift+e").unwrap();
        assert!(!bad && why.contains("Mine"), "another custom command's key: {why}");
        let (why, bad) = key_problem(builtin, &list, 1, "F5").unwrap();
        assert!(!bad && why.contains("Copy"), "a built-in command's key: {why}");
        assert_eq!(key_problem(builtin, &list, 0, "Ctrl+Shift+E"), None, "its own key");
    }

    /// The dialog stays inside the window, whatever the font and however long
    /// a command is.
    #[test]
    fn the_dialog_fits_in_the_window() {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|s| {
            for f in s.text_styles.values_mut() {
                *f = egui::FontId::monospace(f.size * 1.6);
            }
        });
        let long = "x ".repeat(200);
        let mut list = vec![CustomCommand { title: long.clone(), run: long, keys: vec!["Shift-Alt-F1".into()], ..Default::default() }];
        let (mut at, mut keys) = (0, "Shift-Alt-F1, nonsense".to_string());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |_| {
                custom_commands_ui(&ctx, &mut list, &mut at, &mut keys, |_| None);
            })
            .drop_without_applying_deltas();
        }
        let r = ctx.memory(|m| m.area_rect(egui::Id::unique("modal_dialog"))).expect("drawn");
        assert!(r.width() <= WIDTH + 40.0, "{r:?}");
        assert!(screen.contains_rect(r), "inside the window: {r:?}");
    }
}
