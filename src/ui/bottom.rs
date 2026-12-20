//! The bottom of the window: the status line, the job queue and the key bar (fitted to the width).

use super::*;

/// How long a User Menu takes to turn to the next.
const ROLL_SECS: f32 = 0.28;

/// The key bar's height: as tall as the buttons, also when there are none,
/// so the panes above don't move when a modifier key changes what it shows.
fn bar_height(ui: &egui::Ui) -> f32 {
    ui.spacing().interact_size.y.max(width_height(ui, "Cp", &egui::TextStyle::Body.resolve(ui.style())).1)
}

impl App {
    pub(crate) fn bottom_bar(&mut self, root: &mut egui::Ui) {
        if self.settings.show_key_bar {
            self.key_bar(root);
        }
        self.status_bar(&root.ctx().clone());
    }

    /// The function-key bar at the very bottom (can be hidden in Settings).
    pub(super) fn key_bar(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("keys")
            .frame(egui::Frame::default().fill(theme::c().header).inner_margin(egui::Margin::symmetric(8, 4)))
            .show(root, |ui| {
                // Holding Alt, Shift or Ctrl shows what the F-keys do with that key,
                // like Double Commander's function-key bar.
                let m = ui.input(|i| i.modifiers);
                self.modifier_key_bar(ui, m);
            });
    }

    /// The function-key bar: every F-key that has a command with exactly the
    /// modifiers held (from the current key bindings). Other shortcuts are in F1.
    /// Just after Shift+Alt+↑ / ↓, the User Menu before turns away and the
    /// new one comes round, as if they were on a drum.
    pub(super) fn modifier_key_bar(&mut self, ui: &mut egui::Ui, m: egui::Modifiers) {
        // With Shift+Alt, the User Menu showing on the F-keys, by name.
        let menu_row = m.shift && m.alt && !m.ctrl && !m.command;
        let menu = self.user_menu().map(str::to_string);
        let roll = self.menu_roll.clone().map(|(at, from, up)| (at.elapsed().as_secs_f32() / ROLL_SECS, from, up));
        let Some((t, from, up)) = roll.filter(|(t, ..)| *t < 1.0 && menu_row) else {
            self.menu_roll = None;
            let (entries, empty) = self.key_entries(m, menu.as_deref());
            return self.key_row(ui, menu.filter(|_| menu_row), entries, empty);
        };
        ui.ctx().request_repaint();
        let height = bar_height(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let clip = rect.expand2(vec2(0.0, 2.0)).intersect(ui.clip_rect());
        // Turned a quarter round, eased so it slows as it settles.
        let turn = (1.0 - (1.0 - t).powi(3)) * std::f32::consts::FRAC_PI_2;
        let away = if up { -1.0 } else { 1.0 } * height;
        for (name, offset, opacity, old) in [(from, away * turn.sin(), turn.cos(), true), (menu, -away * turn.cos(), turn.sin(), false)] {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.translate(vec2(0.0, offset))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            child.set_clip_rect(clip);
            child.multiply_opacity(opacity);
            if old {
                child.disable();
            }
            let (entries, empty) = self.key_entries(m, name.as_deref());
            self.key_row(&mut child, name, entries, empty);
        }
    }

    /// The keys held's row with `menu` the User Menu showing, or what to say
    /// when there's nothing on them.
    fn key_entries(&self, m: egui::Modifiers, menu: Option<&str>) -> (Vec<(String, String, Action)>, Option<String>) {
        use crate::app::CmdRef;
        use crate::commands::Shortcut;
        use egui::Key;
        // F-keys, then number keys for commands no F-key has.
        const KEYS: [Key; 22] = [
            Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12,
            Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0,
        ];
        let mut entries: Vec<(String, String, CmdRef)> = Vec::new();
        let plain = !(m.alt || m.shift || m.ctrl || m.command);
        for key in KEYS {
            // Bare number keys type into the name search.
            if plain && !matches!(key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12) {
                continue;
            }
            let sc = Shortcut::from_event(key, m);
            if let Some(cmd) = self.binding_in(sc, menu).filter(|c| !entries.iter().any(|e| e.2 == *c)) {
                let label = match cmd {
                    CmdRef::Builtin(i) => short_label(self.commands[i].id).unwrap_or_else(|| {
                        self.commands[i].title.trim_end_matches('…').to_string()
                    }),
                    CmdRef::Custom(i) => self.custom_commands.list.get(i).map(|c| c.title.clone()).unwrap_or_default(),
                };
                entries.push((sc.label(), label, cmd));
            }
        }
        let empty = entries.is_empty().then(|| {
            let held = Shortcut { key: Key::F1, ctrl: m.ctrl || m.command, shift: m.shift, alt: m.alt }.label();
            let held = held.trim_end_matches("F1").trim_end_matches('+').to_string();
            tr!("keybar-nothing-held", keys = &held)
        });
        (entries.into_iter().map(|(k, label, cmd)| (k, label, Action::Run(cmd))).collect(), empty)
    }

    /// One line of key + button pairs, always the same height, spread over the
    /// whole width (the buttons widen, alike where they can). When they don't
    /// all fit, every key stays and they shrink together (see `fit_keys`); only
    /// when even the bare keys don't fit are the last ones left out, and "…"
    /// shows there are more. `menu` (a User Menu's name) goes at the right
    /// end; a click on it shows the next.
    pub(super) fn key_row(&mut self, ui: &mut egui::Ui, menu: Option<String>, entries: Vec<(String, String, Action)>, empty: Option<String>) {
        let th = theme::c();
        let small = egui::TextStyle::Small.resolve(ui.style());
        let body = egui::TextStyle::Body.resolve(ui.style());
        let gap = ui.spacing().item_spacing.x;
        let pad = ui.spacing().button_padding.x * 2.0;
        let width = |ui: &egui::Ui, t: &str, f: &FontId| width_height(ui, t, f).0;
        let more_w = width(ui, "…", &body) + gap + 4.0;
        let height = bar_height(ui);
        // A newer version shows at the right end.
        let update = self.update.as_ref().map(|u| (tr!("update-out", version = &u.version), u.url.clone()));
        let update_w = update.as_ref().map_or(0.0, |(t, _)| width(ui, t, &body) + pad + gap * 2.0);
        let menu = menu.map(|n| format!("{n} ▴▾"));
        let menu_w = menu.as_ref().map_or(0.0, |n| width(ui, n, &body) + gap * 3.0);
        ui.horizontal(|ui| {
            ui.set_min_height(height);
            if let Some(msg) = empty {
                ui.label(egui::RichText::new(msg).color(th.dim).small());
            } else {
                let keys: Vec<f32> = entries.iter().map(|(k, ..)| width(ui, k, &small)).collect();
                let labels: Vec<f32> = entries.iter().map(|(_, l, _)| width(ui, l, &body)).collect();
                // A label cut to fewer than two letters says nothing.
                let min_label = width(ui, "Ab…", &body);
                let avail = ui.available_width() - update_w - menu_w;
                let sz = KeySizes { pad, gap, min_label, more: more_w };
                let fit = fit_keys(avail, &keys, &labels, sz);
                let pairs: Vec<(&str, &str)> = entries.iter().map(|(k, l, _)| (k.as_str(), l.as_str())).collect();
                let buttons = button_widths(row_room(avail, entries.len()), &keys, &labels, fit, sz);
                if let Some(i) = draw_keys(ui, &pairs, &labels, fit, &buttons) {
                    if let Some((.., action)) = entries.into_iter().nth(i) {
                        self.actions.push(action);
                    }
                }
            }
            if menu.is_some() || update.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(name) = menu {
                        let text = egui::RichText::new(name).color(th.accent).strong();
                        if ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_text(tr("keybar-user-menu-tip")).clicked() {
                            self.actions.push(Action::RunId("user_menu_next"));
                        }
                        ui.add_space(gap);
                    }
                    if let Some((text, url)) = &update {
                        let b = egui::Button::new(egui::RichText::new(text).color(th.accent)).small();
                        if ui.add(b).on_hover_text(tr!("update-tip")).clicked() {
                            let _ = open::that_detached(url);
                        }
                    }
                });
            }
        });
    }

    /// What the active pane's footer says for a moment instead of its counts:
    /// the name being searched for, or a message (true: read out to screen
    /// readers, as an error or not). In the footer, it never covers a row.
    pub(crate) fn footer_note(&self) -> Option<(String, egui::Color32, Option<bool>)> {
        if !self.quick.is_empty() && self.quick_at.elapsed() < Duration::from_millis(crate::app::QUICK_SEARCH_MS) {
            return Some((tr!("quick-find", text = &self.quick), theme::c().accent, None));
        }
        let s = self.status.as_ref().filter(|s| s.at.elapsed() < Duration::from_secs(if s.error { 8 } else { 5 }))?;
        Some((s.text.clone(), if s.error { theme::c().error } else { theme::c().ok }, Some(s.error)))
    }

    /// The progress of file operations, floating over the panes (it has a
    /// bar to click and a Cancel button). Messages go in the footer.
    pub(super) fn status_bar(&mut self, ctx: &egui::Context) {
        if self.job.is_none() {
            self.queue_open = false;
            return;
        }
        // A small note floating over the bottom-left of the panes, so nothing in the
        // window moves when a message comes and goes.
        let area = self.panes_rect.unwrap_or_else(|| ctx.content_rect());
        let pos = egui::pos2(area.left() + 16.0, area.bottom() - 34.0);
        egui::Area::new(egui::Id::unique("status_note"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(theme::c().header)
                    .inner_margin(egui::Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                if self.queue_open {
                    self.queue_list(ui);
                }
                ui.horizontal(|ui| {
                    if let Some(job) = &self.job {
                        let text = if job.in_bytes {
                            tr!("job-progress", job = &job.label, done = human_size(job.done), total = human_size(job.total))
                        } else {
                            tr!("job-progress", job = &job.label, done = job.done.to_string(), total = job.total.to_string())
                        };
                        // A click on the bar opens up the list of what's left.
                        let bar = ui.add(egui::ProgressBar::new(job.fraction()).desired_width(320.0).text(text));
                        let bar = ui.interact(bar.rect, bar.id.with("open"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let bar = if self.queue_open { bar } else { bar.on_hover_text(tr!("queue-show-tip")) };
                        if bar.clicked() {
                            self.actions.push(Action::RunId("show_queue"));
                        }
                        let current = Path::new(&job.current)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(egui::RichText::new(current).color(theme::c().dim).small());
                        if ui.button(tr!("cancel")).clicked() {
                            self.actions.push(Action::RunId("cancel_job"));
                        }
                        if !self.queue.is_empty() {
                            ui.label(egui::RichText::new(tr!("job-queued", count = self.queue.len())).color(theme::c().dim));
                        }
                    }
                });
                    });
            });
    }

    /// What the running job has left and the jobs queued after it, above the
    /// progress bar. Scrolls when long; only the rows in view are drawn.
    pub(super) fn queue_list(&self, ui: &mut egui::Ui) {
        let Some(job) = &self.job else { return };
        let th = theme::c();
        let queued: Vec<(String, Vec<PathBuf>)> = self.queue.iter().map(|(spec, _)| (spec.label(false), spec.items())).collect();
        // Headings and items in one list, so a long queue can scroll as one.
        let mut rows: Vec<(&str, Option<&Path>)> = vec![(job.label.as_str(), None)];
        rows.extend(job.left().iter().map(|p| ("", Some(p.as_path()))));
        for (label, items) in &queued {
            rows.push((label.as_str(), None));
            rows.extend(items.iter().map(|p| ("", Some(p.as_path()))));
        }
        let first = rows.iter().position(|r| r.1.is_some());
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
        ui.set_min_width(320.0);
        egui::ScrollArea::vertical().id_salt("queue_list").max_height(row_h * 12.0).auto_shrink([false, true]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for i in range {
                let (label, path) = rows[i];
                let Some(path) = path else {
                    ui.label(egui::RichText::new(label).color(th.dim).small());
                    continue;
                };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
                // The first item is the one being worked on.
                let now = Some(i) == first;
                let text = egui::RichText::new(if now { format!("▶ {name}") } else { format!("   {name}") });
                ui.add(egui::Label::new(if now { text.color(th.accent) } else { text }).truncate()).on_hover_text(path.display().to_string());
            }
        });
        ui.separator();
    }
}

/// A full key bar has this many keys (F1 to F10, and more).
pub(super) const FULL_ROW: usize = 10;

/// How much of the width a row of `n` keys fills: all of it when it's a full
/// row, but a few keys (Shift+Alt, say) only get the room they'd have in a
/// full row, from the left, rather than stretching over the whole width.
pub(super) fn row_room(avail: f32, n: usize) -> f32 {
    if n >= FULL_ROW { avail } else { avail * n as f32 / FULL_ROW as f32 }
}

/// The size of a line of text (a small button is exactly this tall).
/// Sizes `fit_keys` works with: a button's padding, the gap between items, the
/// narrowest a label may be cut to, and the room for "…".
#[derive(Clone, Copy)]
pub(super) struct KeySizes {
    pub(super) pad: f32,
    pub(super) gap: f32,
    pub(super) min_label: f32,
    pub(super) more: f32,
}

/// The compact key bar: button padding (each side) and gap between items.
pub(super) const COMPACT_PAD: f32 = 3.0;

pub(super) const COMPACT_GAP: f32 = 3.0;

/// How the key bar fits its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum KeyFit {
    /// Key and label pairs, with `space` after each, labels cut to `max_label`
    /// (infinite when none needs cutting); `compact`: with less padding and gaps.
    Labels { space: f32, max_label: f32, compact: bool },
    /// Only the keys, as buttons (the label shows on hover); the first `shown`
    /// of them, the rest behind "…".
    KeysOnly { shown: usize },
}

/// Shrinks the key bar step by step so every key stays: first the spacing
/// between pairs, then the padding in the buttons and the gaps, then the
/// labels (the longest cut first, so short ones stay whole), and only then do
/// the labels go and the keys become the buttons. `keys` and `labels` are the
/// widths of the key names (small text) and the labels.
pub(super) fn fit_keys(avail: f32, keys: &[f32], labels: &[f32], sz: KeySizes) -> KeyFit {
    for (space, compact) in [(8.0, false), (2.0, false), (2.0, true)] {
        if labels_width(keys, labels, f32::INFINITY, space, compact, sz) <= avail {
            return KeyFit::Labels { space, max_label: f32::INFINITY, compact };
        }
    }
    // The widest every label may be so they all fit: shorter ones keep their width.
    let fits = |cap: f32| labels_width(keys, labels, cap, 2.0, true, sz) <= avail;
    let (mut lo, mut hi) = (0.0f32, labels.iter().cloned().fold(0.0, f32::max));
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if fits(lo) && lo >= sz.min_label {
        return KeyFit::Labels { space: 2.0, max_label: lo, compact: true };
    }
    let shown = (0..=keys.len()).rev().find(|&n| keys_width(&keys[..n]) + if n < keys.len() { sz.more } else { 0.0 } <= avail).unwrap_or(0);
    KeyFit::KeysOnly { shown }
}

/// How wide `draw_keys` draws the pairs: each is key, gap, button (label and
/// padding), with `space` and a gap between pairs. Labels wider than `cap` are cut to it.
pub(super) fn labels_width(keys: &[f32], labels: &[f32], cap: f32, space: f32, compact: bool, sz: KeySizes) -> f32 {
    let (pad, gap) = if compact { (COMPACT_PAD * 2.0, COMPACT_GAP) } else { (sz.pad, sz.gap) };
    let n = keys.len() as f32;
    let each: f32 = keys.iter().zip(labels).map(|(k, l)| k + l.min(cap) + pad + gap).sum();
    each + (n - 1.0).max(0.0) * (gap + space)
}

/// How wide `draw_keys` draws bare keys: buttons, with a gap and 2 points between.
pub(super) fn keys_width(keys: &[f32]) -> f32 {
    let n = keys.len() as f32;
    keys.iter().map(|k| k + COMPACT_PAD * 2.0).sum::<f32>() + (n - 1.0).max(0.0) * (COMPACT_GAP + 2.0)
}

/// How wide each button of the key bar is drawn so the bar fills `avail`:
/// the room left over goes first to the narrowest buttons, so they come out
/// alike when there's enough, and the wide ones never shrink.
pub(super) fn button_widths(avail: f32, keys: &[f32], labels: &[f32], fit: KeyFit, sz: KeySizes) -> Vec<f32> {
    let (own, used): (Vec<f32>, f32) = match fit {
        KeyFit::Labels { space, max_label, compact } => {
            let pad = if compact { COMPACT_PAD * 2.0 } else { sz.pad };
            (labels.iter().map(|l| l.min(max_label) + pad).collect(), labels_width(keys, labels, max_label, space, compact, sz))
        }
        KeyFit::KeysOnly { shown } => {
            let more = if shown < keys.len() { sz.more } else { 0.0 };
            (keys[..shown].iter().map(|k| k + COMPACT_PAD * 2.0).collect(), keys_width(&keys[..shown]) + more)
        }
    };
    // Half a point short, so rounding never pushes the bar past the edge.
    let total = own.iter().sum::<f32>() + (avail - used - 0.5).max(0.0);
    // The width `w` that, given to every button narrower than it, uses up the room.
    let filled = |w: f32| own.iter().map(|o| o.max(w)).sum::<f32>();
    let (mut lo, mut hi) = (0.0f32, total);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if filled(mid) <= total {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    own.iter().map(|o| o.max(lo)).collect()
}

/// Draws the key bar's key and label pairs as `fit` says (`labels`: the
/// labels' widths, `buttons`: how wide to make each button); returns which
/// one was clicked.
pub(super) fn draw_keys(ui: &mut egui::Ui, pairs: &[(&str, &str)], labels: &[f32], fit: KeyFit, buttons: &[f32]) -> Option<usize> {
    let th = theme::c();
    let body = egui::TextStyle::Body.resolve(ui.style());
    if !matches!(fit, KeyFit::Labels { compact: false, .. }) {
        ui.spacing_mut().button_padding.x = COMPACT_PAD;
        ui.spacing_mut().item_spacing.x = COMPACT_GAP;
    }
    let mut clicked = None;
    for (i, &(k, label)) in pairs.iter().enumerate() {
        let r = match fit {
            KeyFit::Labels { space, max_label, .. } => {
                if i > 0 {
                    ui.add_space(space);
                }
                ui.label(egui::RichText::new(k).color(th.dim).small());
                let shown = if labels[i] > max_label { elide(ui, label, &body, max_label) } else { label.to_string() };
                let cut = shown != label;
                let r = centred_button(ui, egui::Button::new(shown).small(), buttons.get(i));
                if cut { r.on_hover_text(label) } else { r }
            }
            KeyFit::KeysOnly { shown } => {
                if i >= shown {
                    ui.label(egui::RichText::new("…").color(th.dim));
                    break;
                }
                if i > 0 {
                    ui.add_space(2.0);
                }
                centred_button(ui, egui::Button::new(egui::RichText::new(k).small()), buttons.get(i)).on_hover_text(label)
            }
        };
        if r.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// A button at least `width` wide, its text in the middle.
pub(super) fn centred_button(ui: &mut egui::Ui, button: egui::Button, width: Option<&f32>) -> egui::Response {
    let Some(&w) = width else { return ui.add(button) };
    let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Center);
    ui.with_layout(layout, |ui| ui.add(button.min_size(egui::vec2(w, 0.0)))).inner
}

/// Short names for the function-key bar (other commands use their title):
/// `keybar-<id>` in lang/en.ftl.
pub(super) fn short_label(id: &str) -> Option<String> {
    const SHORT: &[&str] = &[
        "help",
        "about",
        "rename",
        "view",
        "edit",
        "copy",
        "move",
        "new_folder",
        "new_file",
        "delete",
        "delete_permanently",
        "pack",
        "unpack",
        "places_left",
        "places_right",
        "open_terminal",
        "quit",
        "appearance",
        "sort_name",
        "sort_extension",
        "sort_modified",
        "sort_size",
        "then_sort_name",
        "then_sort_extension",
        "then_sort_modified",
        "then_sort_size",
        "compare",
        "copy_in_place",
    ];
    SHORT.contains(&id).then(|| crate::i18n::tr(&format!("keybar-{}", id.replace('_', "-"))))
}
