//! The welcome box (first start) and About.

use super::*;

/// Where the source lives (shown as a link in the About box).
pub(super) const REPOSITORY: &str = "https://github.com/rymdimperiet/duopane";

/// The About box: icon, version, build details, credits. Returns true when closed.
/// The keys worth knowing first, and what they do.
pub(super) const WELCOME_KEYS: [(&str, &str); 9] = [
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
pub(super) fn welcome_ui(ctx: &egui::Context) -> Option<bool> {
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

pub(super) fn about_ui(ctx: &egui::Context, update: Option<&crate::update::Release>) -> bool {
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
                ui.add(egui::Image::from_bytes("bytes://duopane-icon.png", include_bytes!("../../packaging/duopane.png")).fit_to_exact_size(vec2(96.0, 96.0)));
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
