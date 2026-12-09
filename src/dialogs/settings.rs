//! Settings (F12): colours, fonts, file types, folders, language, and the extras.

use super::*;

impl App {
    /// Settings (F12): colours, fonts, file types, folders, language, and the extras.
    /// Gives whether to close.
    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context, ui_filter: &mut String, mono_filter: &mut String) -> bool {
        let (_, esc) = enter_esc(ctx);
        let mut close = esc;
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
                    ui.label(tr!("look-git"));
                    if ui.checkbox(&mut self.settings.git_marks, tr!("look-git-marks")).on_hover_text(tr!("look-git-marks-tip")).changed() {
                        crate::git::set_enabled(self.settings.git_marks);
                        for p in &mut self.panes {
                            p.refresh_git();
                        }
                        self.dirty = true;
                    }
                    ui.end_row();
                    ui.label(tr!("look-commands"));
                    if ui.button(tr!("cmd-custom-commands")).on_hover_text(tr!("look-commands-tip")).clicked() {
                        if let Some(i) = self.commands.iter().position(|c| c.id == "custom_commands") {
                            self.actions.push(Action::Run(CmdRef::Builtin(i)));
                        }
                        close = true;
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
        close
    }
}

/// A colour as the settings file writes it: "#rrggbb".
pub(super) fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The kinds of file as named in Settings, in `Category::ALL` order.
/// A made-up file of each kind, for the colour list in Settings.
pub(super) const KIND_SAMPLES: [&str; 8] = ["photo.jpg", "Boat trip.mp4", "Night Train.flac", "report.pdf", "backup.zip", "main.rs", "Duopane.AppImage", "notes.txt~"];

/// The colour list in Settings: made-up files in their colours, each with a
/// colour button, then the user's own file types. Returns true when something changed.
pub(super) fn file_colors(ui: &mut egui::Ui, s: &mut crate::settings::Settings) -> bool {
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
pub(super) fn preview_row(ui: &mut egui::Ui, i: usize, h: f32) -> egui::Ui {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::hover());
    if let Some(c) = theme::c().stripe.filter(|_| i % 2 == 1) {
        ui.painter().rect_filled(r, 0.0, c);
    }
    let inner = r.shrink2(egui::vec2(8.0, 0.0));
    ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)))
}

pub(super) const FILE_KIND_NAMES: [&str; 8] = ["kind-pictures", "kind-video", "kind-music", "kind-documents", "kind-archives", "kind-code", "kind-programs", "kind-temporary"];

/// What Duopane can use when it's installed, and whether it is.
pub(super) fn extras_ui(ui: &mut egui::Ui) {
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

/// The weight of a chosen font (Light, Regular, Bold…), from those installed.
/// Hidden for the built-in font and for families with a single weight.
pub(super) fn weight_picker(ui: &mut egui::Ui, id: &str, family: &str, weight: &mut u16) -> bool {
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

pub(super) fn font_picker(ui: &mut egui::Ui, id: &str, value: &mut String, filter: &mut String, mono: bool) -> bool {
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
