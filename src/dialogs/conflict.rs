//! "Overwrite: … With file: …": asked while a copy, move or unpack runs.

use super::*;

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

pub(super) enum Compare {
    NotYet,
    Running(std::sync::mpsc::Receiver<String>),
    Done(String),
}

#[derive(Clone, Copy)]
pub(super) enum Choice {
    Reply(fn() -> Reply),
    Rename,
    Compare,
    Other,
}

/// Where the keyboard focus starts: the "Skip" button.
pub(super) const SKIP: usize = 1;

/// The buttons, three to a row like Double Commander's; the last row shows under "Other".
/// (Text keys in lang/en.ftl.)
pub(super) const CHOICES: [(&str, Choice); 13] = [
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
pub(super) const MORE_HINTS: [&str; 4] = ["conflict-smaller-tip", "conflict-larger-tip", "conflict-rename-new-tip", "conflict-rename-existing-tip"];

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
pub(super) fn describe_side(ui: &mut egui::Ui, heading: &str, f: &FileInfo) {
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
