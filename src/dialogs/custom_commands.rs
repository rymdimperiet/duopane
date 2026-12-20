//! Making and changing custom commands, without editing the settings file.

use super::*;
use crate::commands::Shortcut;
use crate::custom::Ask;
use crate::settings::CustomCommand;
use super::menu_tree::{self, MenuEdit, Sel};

/// A command's questions as rows of a grid: a label and its checkbox,
/// dropdown or text field. A focused dropdown also changes with ↑ and ↓.
/// Gives the first row's response, to put the focus there.
pub(super) fn ask_rows(ui: &mut egui::Ui, salt: &str, questions: &[Ask], answers: &mut [String], field_w: f32) -> Option<egui::Response> {
    let mut first = None;
    egui::Grid::new(("ask_grid", salt)).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        for (i, (q, a)) in questions.iter().zip(answers.iter_mut()).enumerate() {
            let r = match q {
                Ask::Check { label, .. } => {
                    ui.label("");
                    let mut on = !a.is_empty();
                    let r = ui.checkbox(&mut on, label.as_str());
                    *a = if on { "1".into() } else { String::new() };
                    r
                }
                Ask::Choose { label, choices } => {
                    ui.label(label.as_str());
                    let r = egui::ComboBox::from_id_salt(("ask", salt, i)).selected_text(a.as_str()).width(field_w).show_ui(ui, |ui| {
                        for (shown, _) in choices {
                            ui.selectable_value(a, shown.clone(), shown.as_str());
                        }
                    });
                    let r = r.response;
                    if r.has_focus() && !choices.is_empty() {
                        // ↑ and ↓ are the dropdown's, not for moving the focus (Tab does that).
                        let keep = egui::EventFilter { vertical_arrows: true, ..Default::default() };
                        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keep));
                        let at = choices.iter().position(|c| c.0 == *a).unwrap_or(0);
                        let step = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown) as isize - i.consume_key(Modifiers::NONE, Key::ArrowUp) as isize);
                        let to = (at as isize + step).clamp(0, choices.len() as isize - 1) as usize;
                        choices[to].0.clone_into(a);
                    }
                    r
                }
                Ask::Text { label, .. } => {
                    ui.label(label.as_str());
                    ui.add(egui::TextEdit::singleline(a).desired_width(field_w))
                }
            };
            ui.end_row();
            first.get_or_insert(r);
        }
    });
    first
}

/// The dialog a command with questions opens before it runs. `what` says
/// which files, `line` is the command as it will run. Gives (close, run).
pub(super) fn ask_ui(ctx: &egui::Context, title: &str, what: Option<String>, questions: &[Ask], answers: &mut [String], line: &str) -> (bool, bool) {
    let (enter, esc) = enter_esc(ctx);
    let (mut close, mut run) = (esc, enter);
    dialog(ctx, title).show(ctx, |ui| {
        ui.set_width(520.0);
        if let Some(what) = what {
            ui.label(egui::RichText::new(tr!("custom-ask-for", what = what)).color(theme::c().dim));
            ui.add_space(6.0);
        }
        let first = ask_rows(ui, "run", questions, answers, 280.0);
        match first {
            Some(r) if ctx.memory(|m| m.focused().is_none()) => r.request_focus(),
            _ => {}
        }
        ui.add_space(8.0);
        // What will run, for checking.
        egui::ScrollArea::vertical().max_height(90.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(line).monospace().small().color(theme::c().dim)).wrap());
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add(dialog_button(ui, tr!("custom-ask-run"))).clicked() {
                run = true;
            }
            if ui.add(dialog_button(ui, tr!("cancel"))).clicked() {
                close = true;
            }
        });
    });
    (close || run, run)
}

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

/// The dialog's largest size; on a smaller window it takes what there is.
const MAX_W: f32 = 1100.0;
const MAX_H: f32 = 700.0;

/// The script with what Duopane reads in it coloured: placeholders, questions
/// (red when one doesn't read), and `#` comments.
fn highlight(text: &str, font: egui::FontId, wrap: f32) -> egui::text::LayoutJob {
    const PLAIN: u8 = 0;
    const PLACEHOLDER: u8 = 1;
    const QUESTION: u8 = 2;
    const BROKEN: u8 = 3;
    const COMMENT: u8 = 4;
    let mut kind = vec![PLAIN; text.len()];
    for (whole, a) in crate::custom::questions(text) {
        let at = whole.as_ptr() as usize - text.as_ptr() as usize;
        kind[at..at + whole.len()].fill(if a.is_ok() { QUESTION } else { BROKEN });
    }
    for p in ["{path}", "{selected}", "{name}", "{stem}", "{dir}", "{other}"] {
        for (at, _) in text.match_indices(p) {
            if kind[at] == PLAIN {
                kind[at..at + p.len()].fill(PLACEHOLDER);
            }
        }
    }
    // A `#` starting a word, outside quotes, comments out the rest of the line.
    let (mut single, mut double, mut prev) = (false, false, '\n');
    for (at, c) in text.char_indices() {
        match c {
            '\n' => (single, double) = (false, false),
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '#' if !single && !double && prev.is_whitespace() => {
                let end = text[at..].find('\n').map_or(text.len(), |e| at + e);
                kind[at..end].fill(COMMENT);
            }
            _ => {}
        }
        prev = c;
    }
    let th = theme::c();
    let color = |k: u8| match k {
        PLACEHOLDER => th.accent,
        QUESTION => th.ok,
        BROKEN => th.error,
        COMMENT => th.dim,
        _ => th.text,
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut start = 0;
    for i in 1..=text.len() {
        if i == text.len() || (kind[i] != kind[start] && text.is_char_boundary(i)) {
            job.append(&text[start..i], 0.0, egui::TextFormat { font_id: font.clone(), color: color(kind[start]), ..Default::default() });
            start = i;
        }
    }
    job
}

/// Draws the dialog: the menus and commands, the picked command's script,
/// and how it runs with a working preview of what it asks (or the picked
/// menu's name). `cx` is what it would be given now, for the preview. Gives
/// (close, save).
pub(super) fn custom_commands_ui(ctx: &egui::Context, e: &mut MenuEdit, cx: &crate::custom::Context, builtin: impl Fn(Shortcut) -> Option<String>) -> (bool, bool) {
    let (_, esc) = enter_esc(ctx);
    let mut close = esc;
    let mut save = false;
    let screen = ctx.content_rect();
    let width = MAX_W.min(screen.width() - 60.0).max(480.0);
    // Room for the title bar and the buttons below.
    let body = MAX_H.min(screen.height() - dialog_top(ctx) - 130.0).max(220.0);
    let list_w = (width * 0.24).clamp(180.0, 270.0);
    let side_w = (width * 0.3).clamp(220.0, 340.0);
    let gap = 3.0 * ctx.global_style().spacing.item_spacing.x + 2.0;
    let script_w = (width - list_w - side_w - 2.0 * gap).max(160.0);
    // The list's keys, while no text field has them.
    if ctx.memory(|m| m.focused().is_none()) {
        use egui::{Key, Modifiers};
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::ArrowUp) {
                e.shift(-1);
            } else if i.consume_key(Modifiers::COMMAND, Key::ArrowDown) {
                e.shift(1);
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                e.step(-1);
            } else if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                e.step(1);
            } else if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                e.fold(false);
            } else if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                e.fold(true);
            } else if i.consume_key(Modifiers::SHIFT, Key::Insert) {
                e.new_menu(&tr("user-menu-new-name"));
            } else if i.consume_key(Modifiers::NONE, Key::Insert) {
                e.new_command(tr!("custom-edit-new-title"));
            } else if i.consume_key(Modifiers::NONE, Key::Delete) {
                e.remove();
            }
        });
    }
    // What's wrong with the keys as typed, if anything.
    let problems: Vec<(String, bool)> = match e.sel {
        Sel::Cmd(i) => e.keys.split(',').filter_map(|k| key_problem(&builtin, &e.list, i, k)).collect(),
        _ => Vec::new(),
    };
    // Two menus can't share a folder.
    let names: Vec<String> = e.menus.iter().map(|m| crate::command_files::menu_name(m).to_lowercase()).collect();
    let menu_clash = names.iter().enumerate().find(|(i, n)| names[..*i].contains(n)).map(|(i, _)| e.menus[i].clone());
    dialog(ctx, &tr!("custom-edit-title")).show(ctx, |ui| {
        ui.set_width(width);
        ui.horizontal_top(|ui| {
            ui.set_height(body);
            // The menus and commands, and adding, removing and moving.
            ui.vertical(|ui| {
                ui.set_width(list_w);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().button_padding.x = 6.0;
                    let small = |ui: &egui::Ui, t: &str| egui::Button::new(t.to_string()).min_size(vec2(ui.spacing().interact_size.y, 0.0));
                    if ui.add(small(ui, "+")).on_hover_text(tr!("custom-edit-new")).clicked() {
                        e.new_command(tr!("custom-edit-new-title"));
                    }
                    if ui.add(small(ui, &tr("user-menu-new"))).on_hover_text(tr("user-menu-new-tip")).clicked() {
                        e.new_menu(&tr("user-menu-new-name"));
                    }
                    if ui.add_enabled(!matches!(e.sel, Sel::Empty(..)) && !e.rows().is_empty(), small(ui, "−")).on_hover_text(tr!("custom-edit-remove")).clicked() {
                        e.remove();
                    }
                    if ui.add(small(ui, "↑")).on_hover_text(tr!("custom-edit-up")).clicked() {
                        e.shift(-1);
                    }
                    if ui.add(small(ui, "↓")).on_hover_text(tr!("custom-edit-down")).clicked() {
                        e.shift(1);
                    }
                });
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    let h = ui.available_height();
                    egui::ScrollArea::vertical().id_salt("custom_cmd_list").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                        let (picked, dropped, folded) = menu_tree::tree_ui(ui, e);
                        if let Some(r) = picked {
                            e.pick(r);
                            // The list's keys work again.
                            ui.memory_mut(|m| {
                                if let Some(f) = m.focused() {
                                    m.surrender_focus(f);
                                }
                            });
                        }
                        if let Some((i, on)) = dropped {
                            e.drop_on(i, on);
                        }
                        if let Some(mi) = folded {
                            let open = !e.open[mi];
                            e.pick(Sel::Menu(mi));
                            e.fold(open);
                        }
                    });
                });
            });
            let i = match e.sel {
                Sel::Cmd(i) if i < e.list.len() => i,
                Sel::Menu(mi) | Sel::Empty(mi, _) if mi < e.menus.len() => {
                    menu_side(ui, e, mi, menu_clash.as_deref(), script_w + side_w + gap);
                    return;
                }
                _ => {
                    ui.add(egui::Label::new(egui::RichText::new(tr!("custom-edit-empty")).color(theme::c().dim)).wrap());
                    return;
                }
            };
            let place = e.list[i].menu.clone().zip(e.list[i].slot);
            let (c, keys) = (&mut e.list[i], &mut e.keys);
            // Its name and script.
            ui.vertical(|ui| {
                ui.set_width(script_w);
                ui.horizontal(|ui| {
                    ui.label(tr!("custom-edit-name"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = !c.off;
                        ui.checkbox(&mut on, tr!("custom-edit-active")).on_hover_text(tr!("custom-edit-active-tip"));
                        c.off = !on;
                    });
                });
                ui.add(egui::TextEdit::singleline(&mut c.title).desired_width(script_w));
                ui.add_space(4.0);
                ui.label(tr!("custom-edit-run"));
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| ui.painter().layout_job(highlight(text.as_str(), font.clone(), wrap));
                let h = ui.available_height();
                egui::ScrollArea::vertical().id_salt("custom_cmd_run").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut c.run)
                            .code_editor()
                            .desired_width(script_w)
                            .min_size(vec2(script_w, h - 8.0))
                            .hint_text("ffmpeg -n -i {path} {stem}.mp3")
                            .layouter(&mut layouter),
                    );
                });
            });
            // How it runs, and what it asks.
            ui.vertical(|ui| {
                ui.set_width(side_w);
                egui::ScrollArea::vertical().id_salt("custom_cmd_side").max_height(body).auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr!("custom-edit-key"));
                        ui.add(egui::TextEdit::singleline(keys).desired_width(ui.available_width()).hint_text("Ctrl+Shift+E"));
                    });
                    c.keys = keys.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
                    if let Some((menu, n)) = &place {
                        ui.add(egui::Label::new(egui::RichText::new(tr!("user-menu-place", menu = menu.as_str(), key = format!("Shift+Alt+F{n}"))).small().color(theme::c().dim)).wrap());
                    }
                    for (p, bad) in &problems {
                        ui.add(egui::Label::new(egui::RichText::new(p).small().color(if *bad { theme::c().error } else { theme::c().dim })).wrap());
                    }
                    ui.add_space(4.0);
                    ui.checkbox(&mut c.each, tr!("custom-edit-each")).on_hover_text(tr!("custom-edit-each-tip"));
                    ui.checkbox(&mut c.show_output, tr!("custom-edit-show-output"));
                    ui.checkbox(&mut c.terminal, tr!("custom-edit-terminal"));
                    ui.add_space(8.0);
                    // What it asks, working, and the line that would run now.
                    let questions = crate::custom::distinct_questions(&c.run);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let id = egui::Id::unique("custom_preview").with(i);
                        // Kept by label, so they survive the script being edited.
                        let mut kept: std::collections::BTreeMap<String, String> = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
                        let mut answers: Vec<String> = questions.iter().map(|q| q.take_answer(kept.get(q.label()))).collect();
                        for (text, _) in crate::custom::questions(&c.run).iter().filter(|(_, a)| a.is_err()) {
                            ui.add(egui::Label::new(egui::RichText::new(tr!("custom-edit-ask-broken", text = *text)).small().color(theme::c().error)).wrap());
                        }
                        if questions.is_empty() {
                            ui.label(egui::RichText::new(tr!("custom-edit-asks-nothing")).color(theme::c().dim));
                        } else {
                            ui.label(egui::RichText::new(tr!("custom-edit-asks")).color(theme::c().dim));
                            ask_rows(ui, "preview", &questions, &mut answers, side_w * 0.5);
                        }
                        kept.extend(questions.iter().zip(&answers).map(|(q, a)| (q.label().to_string(), a.clone())));
                        let line = crate::custom::command_lines(&c.run, c.each && !cx.selected.is_empty(), cx, &kept).into_iter().next().map(|l| crate::custom::display_line(&l.0)).unwrap_or_default();
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(egui::RichText::new(line).monospace().small().color(theme::c().dim)).wrap());
                        ui.data_mut(|d| d.insert_temp(id, kept));
                    });
                    ui.add_space(8.0);
                    let dir = crate::app::tilde(&crate::command_files::dir());
                    for t in [tr!("custom-edit-placeholders"), tr!("custom-edit-questions"), tr!("custom-edit-where", dir = dir)] {
                        ui.add(egui::Label::new(egui::RichText::new(t).small().color(theme::c().dim)).wrap());
                        ui.add_space(4.0);
                    }
                });
            });
        });
        let can_save = !problems.iter().any(|(_, bad)| *bad) && menu_clash.is_none();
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
    (close, save)
}

/// The right side with a menu (or an empty place in it) picked: its name,
/// and how menus work.
fn menu_side(ui: &mut egui::Ui, e: &mut MenuEdit, mi: usize, clash: Option<&str>, w: f32) {
    ui.vertical(|ui| {
        ui.set_width(w.min(420.0));
        ui.label(tr("user-menu-name"));
        let mut name = e.menus[mi].clone();
        if ui.add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width())).changed() {
            e.rename_menu(mi, name);
        }
        if let Some(c) = clash {
            ui.label(egui::RichText::new(tr!("user-menu-clash", name = c)).small().color(theme::c().error));
        }
        ui.add_space(8.0);
        let dim = |ui: &mut egui::Ui, t: String| {
            ui.add(egui::Label::new(egui::RichText::new(t).color(theme::c().dim)).wrap());
            ui.add_space(4.0);
        };
        if let Sel::Empty(_, n) = e.sel {
            dim(ui, tr!("user-menu-empty-place", key = format!("Shift+Alt+F{n}")));
        }
        dim(ui, tr("user-menu-about"));
        dim(ui, tr("user-menu-list-keys"));
        dim(ui, tr!("custom-edit-where", dir = crate::app::tilde(&crate::command_files::dir())));
    });
}

impl App {
    /// The User Menu dialog. Gives whether to close.
    pub(super) fn custom_commands_dialog(&mut self, ctx: &egui::Context, e: &mut MenuEdit) -> bool {
        let builtin = |s: Shortcut| match self.bindings.get(&s) {
            Some(CmdRef::Builtin(i)) => Some(self.commands[*i].title.clone()),
            _ => None,
        };
        let cx = self.custom_context();
        let (close, save) = custom_commands_ui(ctx, e, &cx, builtin);
        if save {
            // Commands with nothing to run are left out.
            let list: Vec<CustomCommand> = e.list.iter().filter(|c| !c.run.trim().is_empty()).cloned().collect();
            if self.save_custom_commands(&list, &e.menus) {
                self.set_status(tr!("custom-edit-saved"), false);
            }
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
        let long = "x ".repeat(200) + "{choose:Paper:Sheet=|Roll=-R} {check:Photo black:-k} {text:Copies:1} {check:broken}";
        let list = vec![CustomCommand { title: long.clone(), run: long, keys: vec!["Shift-Alt-F1".into()], menu: Some("Music".into()), slot: Some(2), ..Default::default() }];
        let mut e = MenuEdit::new(list, vec!["Music".into()], None);
        e.keys = "Shift-Alt-F1, nonsense".into();
        for size in [egui::vec2(1280.0, 800.0), egui::vec2(800.0, 560.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let file = std::path::PathBuf::from("/x/poster.jpg");
        let cx = crate::custom::Context { path: file.clone(), dir: "/x".into(), other: "/y".into(), selected: vec![file] };
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |_| {
                custom_commands_ui(&ctx, &mut e, &cx, |_| None);
            })
            .drop_without_applying_deltas();
        }
        let r = ctx.memory(|m| m.area_rect(egui::Id::unique("modal_dialog"))).expect("drawn");
        assert!(r.width() <= MAX_W + 40.0, "{r:?}");
        assert!(screen.contains_rect(r), "inside the window: {r:?}");
        }
    }

    /// The questions dialog: ↓ changes the dropdown that has the focus (the
    /// first row, at once), and Enter runs.
    #[test]
    fn asking_with_the_keyboard() {
        let ctx = egui::Context::default();
        let questions = crate::custom::distinct_questions("x {choose:Paper:Sheet=|Short=-P|Roll=-R} {check:Black:-k}");
        let mut answers: Vec<String> = questions.iter().map(|q| q.first_answer()).collect();
        let key = |k: Key| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let mut frame = |events: Vec<egui::Event>| {
            let mut got = (false, false);
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |_| {
                got = ask_ui(&ctx, "Print", Some("\"poster.jpg\"".into()), &questions, &mut answers, "somprint.sh 'poster.jpg'");
            })
            .drop_without_applying_deltas();
            (got, answers.clone())
        };
        for _ in 0..2 {
            assert_eq!(frame(vec![]).0, (false, false));
        }
        assert_eq!(frame(vec![key(Key::ArrowDown)]).1, ["Short", ""]);
        assert_eq!(frame(vec![key(Key::ArrowDown)]).1, ["Roll", ""]);
        assert_eq!(frame(vec![key(Key::Enter)]).0, (true, true), "Enter runs");
        assert_eq!(frame(vec![key(Key::Escape)]).0, (true, false), "Escape doesn't");
    }

    /// What Duopane reads in a script is coloured: placeholders, questions,
    /// broken questions and comments, but not a `#` inside quotes.
    #[test]
    fn the_script_is_coloured() {
        let th = theme::c();
        let job = highlight("echo '#no' {path} {check:A:-a} {choose:B} # done", egui::FontId::monospace(14.0), f32::INFINITY);
        let parts: Vec<(&str, Color32)> = job.sections.iter().map(|s| (&job.text[s.byte_range.start.0..s.byte_range.end.0], s.format.color)).collect();
        assert_eq!(parts, [("echo '#no' ", th.text), ("{path}", th.accent), (" ", th.text), ("{check:A:-a}", th.ok), (" ", th.text), ("{choose:B}", th.error), (" ", th.text), ("# done", th.dim)]);
    }
}
