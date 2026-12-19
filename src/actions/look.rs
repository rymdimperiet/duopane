//! Settings, colour schemes and text size.

use super::*;

impl App {
    /// "Save as a scheme" in Settings: what's on screen (the scheme and your
    /// own colours over it) becomes a scheme file of its own, which is then
    /// picked, and your own colours (now in it) are cleared. Returns whether the
    /// settings changed.
    pub(crate) fn save_scheme(&mut self) -> bool {
        let scheme = crate::theme::scheme_in_use(&self.settings);
        match crate::schemes::save_new(&scheme) {
            Ok((name, file)) => {
                crate::schemes::reload();
                self.settings.color_scheme = name;
                let mut probe = scheme;
                self.settings.custom_colors.retain(|k, _| !probe.set(k, egui::Color32::BLACK));
                self.set_status(tr!("scheme-saved", file = crate::app::tilde(&file)), false);
                true
            }
            Err(e) => {
                self.set_status(tr!("scheme-save-failed", error = e), true);
                false
            }
        }
    }

    /// Opens the folder for your own scheme files (made if it isn't there).
    pub(crate) fn open_schemes_folder(&mut self) {
        let Some(dir) = crate::schemes::user_dir() else { return };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return self.set_status(tr!("scheme-save-failed", error = e.to_string()), true);
        }
        let _ = open::that_detached(&dir);
    }

    /// F12: colour scheme and fonts.
    pub fn open_appearance(&mut self, ctx: &egui::Context) {
        // Scheme files, and the extras, may have been added or changed since.
        crate::schemes::reload();
        crate::extras::check(ctx);
        self.modal = Some(Modal::Appearance { ui_filter: String::new(), mono_filter: String::new() });
    }

    pub fn edit_settings(&mut self) {
        if let Err(e) = self.save_files() {
            self.set_status(e, true);
        }
        self.edit_in_editor(&Settings::file());
    }

    pub fn reload_settings(&mut self, ctx: &egui::Context) {
        crate::schemes::reload();
        let (s, err) = Settings::load();
        self.files.0.reset(&s);
        self.settings = s;
        self.take_in_old_commands();
        self.rebuild_bindings();
        self.apply_settings(ctx);
        if let Some(e) = err {
            self.set_status(e, true);
        }
    }

    /// Settings another window or an editor changed, found while saving.
    pub(crate) fn apply_merged_settings(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.settings_merged) {
            self.apply_settings(ctx);
        }
    }

    /// Brings everything in line with `self.settings` after it was replaced.
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context) {
        theme::apply(ctx, &self.settings);
        crate::pane::set_collation(self.settings.sort_language);
        crate::git::set_enabled(self.settings.git_marks);
        self.set_language();
        for p in &mut self.panes {
            p.refresh_git();
        }
        let show = self.settings.show_hidden;
        for p in &mut self.panes {
            p.show_dotdot = self.settings.show_dotdot;
            p.resort_names();
            p.set_show_hidden(show);
        }
        self.rebuild_bindings();
    }

    pub fn change_font(&mut self, ctx: &egui::Context, delta: f32) {
        self.settings.font_size = (self.settings.font_size + delta).clamp(9.0, 32.0);
        theme::apply(ctx, &self.settings);
        self.dirty = true;
    }
}
