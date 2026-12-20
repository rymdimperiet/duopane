//! Every command the app knows, with its default shortcuts.
//!
//! To add a command: add an entry to `builtin()` with a unique `id` and a
//! function that receives the app, and its title (shown in the command palette)
//! as `cmd-<id>` in lang/en.ftl, with dashes for the underscores.
//! Shortcuts can be overridden in the settings file under `key_bindings`.

use crate::app::App;
use crate::pane::SortKey;
use eframe::egui::{self, Key, Modifiers};

pub type Run = fn(&mut App, &egui::Context);

pub struct Command {
    pub id: &'static str,
    /// Shown in the command palette and the help: `cmd-<id>` in lang/en.ftl.
    pub title: String,
    pub keys: &'static [&'static str],
    pub run: Run,
}

/// A command's title, in the language chosen.
pub fn title_of(id: &str) -> String {
    crate::i18n::tr(&format!("cmd-{}", id.replace('_', "-")))
}

pub fn builtin() -> Vec<Command> {
    macro_rules! cmd {
        ($id:expr, [$($k:expr),*], $run:expr) => {
            Command { id: $id, title: title_of($id), keys: &[$($k),*], run: $run }
        };
    }
    vec![
        cmd!("open", ["Enter"], |a, ctx| a.open_cursor(ctx)),
        cmd!("open_external", [], |a, _| a.open_external()),
        cmd!("row_menu", ["Shift+Enter", "Shift+F10"], |a, _| a.open_row_menu()),
        cmd!("open_with", ["Ctrl+Enter"], |a, _| a.open_with()),
        // Back/forward keys (and the mouse's back/forward buttons) move up and down the folder tree.
        cmd!("go_up", ["Backspace", "Alt+Up", "Left", "Alt+Left"], |a, _| a.go_up()),
        cmd!("enter_folder", ["Right", "Alt+Right"], |a, _| a.enter_folder()),
        cmd!("switch_pane", ["Tab"], |a, _| a.switch_pane()),
        cmd!("go_to", ["Ctrl+P", "Ctrl+D"], |a, ctx| a.open_goto(ctx)),
        cmd!("command_palette", ["Ctrl+Shift+P"], |a, _| a.open_palette()),
        cmd!("copy", ["F5"], |a, _| a.ask_transfer(false)),
        cmd!("move", ["F6"], |a, _| a.ask_transfer(true)),
        cmd!("rename", ["F2", "Shift+F6"], |a, _| a.ask_rename()),
        cmd!("pack", ["Alt+F5"], |a, _| a.ask_pack()),
        cmd!("unpack", ["Alt+F9"], |a, _| a.ask_unpack()),
        cmd!("new_folder", ["F7"], |a, _| a.ask_new_folder()),
        cmd!("search", ["Ctrl+F", "Alt+F7"], |a, _| a.open_search()),
        cmd!("quick_view", ["Ctrl+Q"], |a, _| a.toggle_quick_view()),
        cmd!("new_file", ["Shift+F4"], |a, _| a.ask_new_file()),
        cmd!("view", ["F3"], |a, _| a.view_file()),
        cmd!("edit", ["F4"], |a, _| a.edit_cursor()),
        cmd!("delete", ["F8", "Delete"], |a, _| a.ask_delete(false)),
        cmd!("delete_permanently", ["Shift+F8", "Shift+Delete"], |a, _| a.ask_delete(true)),
        cmd!("toggle_key_bar", [], |a, _| {
            a.settings.show_key_bar = !a.settings.show_key_bar;
            a.dirty = true;
        }),
        cmd!("toggle_stacked", [], |a, _| {
            a.settings.stacked_panes = !a.settings.stacked_panes;
            a.dirty = true;
        }),
        cmd!("reset_layout", [], |a, _| {
            a.state.pane_split = 0.5;
            a.state.columns = Default::default();
            a.dirty = true;
        }),
        cmd!("filter", ["Ctrl+S"], |a, _| a.toggle_filter()),
        cmd!("compare", ["Shift+F2"], |a, _| a.compare_panes()),
        cmd!("select_type", ["Alt+Plus"], |a, _| a.select_same_type(true)),
        cmd!("unselect_type", ["Alt+Minus"], |a, _| a.select_same_type(false)),
        cmd!("copy_in_place", ["Shift+F5"], |a, _| a.ask_copy_in_place()),
        cmd!("undo", ["Ctrl+Z"], |a, _| a.undo()),
        cmd!("redo", ["Ctrl+Shift+Z", "Ctrl+Y"], |a, _| a.redo()),
        cmd!("checksum", [], |a, ctx| a.checksum(ctx)),
        cmd!("properties", ["Alt+Enter"], |a, _| a.properties()),
        cmd!("toggle_hidden", ["Ctrl+Period", "Ctrl+H"], |a, _| a.toggle_hidden()),
        cmd!("reload", ["Ctrl+R"], |a, _| a.reload_all()),
        cmd!("both_up", ["Ctrl+Shift+Up"], |a, _| a.move_both(-1)),
        cmd!("both_down", ["Ctrl+Shift+Down"], |a, _| a.move_both(1)),
        cmd!("stack", ["Ctrl+G", "Ctrl+Down"], |a, _| a.stack_toggle()),
        cmd!("stack_focus", ["Ctrl+Tab"], |a, _| a.stack_focus()),
        cmd!("stack_reveal", [], |a, _| a.stack_reveal()),
        cmd!("stack_clear", ["Ctrl+Shift+G"], |a, _| a.ask_clear_stack()),
        cmd!("select_all", ["Ctrl+A"], |a, _| a.active_pane().select_all()),
        cmd!("deselect_all", ["Ctrl+Shift+A"], |a, _| a.active_pane().selected.clear()),
        cmd!("invert_selection", ["Ctrl+I"], |a, _| a.active_pane().invert_selection()),
        // Like Double Commander: numpad + selects by mask, numpad - deselects, numpad * inverts.
        cmd!("select_mask", ["Plus"], |a, _| a.ask_mask(true)),
        cmd!("unselect_mask", ["Minus"], |a, _| a.ask_mask(false)),
        cmd!("back", [], |a, _| a.back()),
        cmd!("forward", [], |a, _| a.forward()),
        cmd!("open_in_left", ["Ctrl+Left"], |a, _| a.open_in(0)),
        cmd!("open_in_right", ["Ctrl+Right"], |a, _| a.open_in(1)),
        cmd!("mirror", ["Ctrl+Shift+M"], |a, _| a.mirror()),
        cmd!("batch_rename", ["Ctrl+M"], |a, _| a.ask_batch_rename()),
        cmd!("flat_view", ["Ctrl+Shift+B"], |a, _| a.flat_view()),
        cmd!("count_folder_sizes", ["Alt+Shift+Enter"], |a, _| a.count_folder_sizes()),
        cmd!("swap_panes", ["Ctrl+U"], |a, _| a.swap_panes()),
        cmd!("edit_path", ["Ctrl+L"], |a, _| a.edit_path()),
        cmd!("copy_path", ["Ctrl+Shift+C"], |a, ctx| a.copy_paths(ctx)),
        cmd!("clip_copy", ["Ctrl+C"], |a, ctx| a.clip_files(ctx, false)),
        cmd!("clip_cut", ["Ctrl+X"], |a, ctx| a.clip_files(ctx, true)),
        cmd!("clip_paste", ["Ctrl+V"], |a, _| a.paste_files()),
        cmd!("drag_out", [], |a, _| a.drag_out()),
        cmd!("open_terminal", ["F9"], |a, _| a.open_terminal()),
        cmd!("add_bookmark", ["Ctrl+B"], |a, _| a.toggle_bookmark()),
        cmd!("remove_bookmark", ["Ctrl+Alt+B"], |a, _| a.remove_bookmark()),
        // The old commanders' drive menus. Some desktops take these keys (KDE's
        // launcher widget likes Alt+F1); free them there, or rebind these.
        cmd!("places_left", ["Alt+F1"], |a, ctx| a.open_places(ctx, 0)),
        cmd!("places_right", ["Alt+F2"], |a, ctx| a.open_places(ctx, 1)),
        cmd!("home", ["Alt+Home"], |a, _| a.go_home()),
        // Same keys as Double Commander; pressing one again reverses the order.
        // Ctrl+3–6 as well as Double Commander's Ctrl+F3–F6 (same numbers): KDE Plasma
        // (and others) switch virtual desktops with Ctrl+F1–F4, so those never reach
        // the app there. The second sort adds Shift (not Alt: Ctrl+Alt+F-keys switch
        // to the text consoles on Linux).
        cmd!("sort_name", ["Ctrl+3", "Ctrl+F3"], |a, _| a.sort_by(SortKey::Name)),
        cmd!("sort_extension", ["Ctrl+4", "Ctrl+F4"], |a, _| a.sort_by(SortKey::Extension)),
        cmd!("sort_modified", ["Ctrl+5", "Ctrl+F5"], |a, _| a.sort_by(SortKey::Modified)),
        cmd!("sort_size", ["Ctrl+6", "Ctrl+F6"], |a, _| a.sort_by(SortKey::Size)),
        cmd!("then_sort_name", ["Ctrl+Shift+3", "Ctrl+Shift+F3"], |a, _| a.then_sort_by(SortKey::Name)),
        cmd!("then_sort_extension", ["Ctrl+Shift+4", "Ctrl+Shift+F4"], |a, _| a.then_sort_by(SortKey::Extension)),
        cmd!("then_sort_modified", ["Ctrl+Shift+5", "Ctrl+Shift+F5"], |a, _| a.then_sort_by(SortKey::Modified)),
        cmd!("then_sort_size", ["Ctrl+Shift+6", "Ctrl+Shift+F6"], |a, _| a.then_sort_by(SortKey::Size)),
        cmd!("make_link", ["Ctrl+Shift+S"], |a, _| a.ask_link()),
        cmd!("cancel_job", [], |a, _| a.cancel_job()),
        cmd!("show_queue", ["Ctrl+J"], |a, _| a.toggle_queue()),
        cmd!("edit_settings", ["Ctrl+Comma"], |a, _| a.edit_settings()),
        cmd!("reload_settings", [], |a, ctx| a.reload_settings(ctx)),
        cmd!("font_bigger", ["Ctrl+Plus", "Ctrl+Equals"], |a, ctx| a.change_font(ctx, 1.0)),
        cmd!("font_smaller", ["Ctrl+Minus"], |a, ctx| a.change_font(ctx, -1.0)),
        cmd!("appearance", ["F12"], |a, ctx| a.open_appearance(ctx)),
        cmd!("custom_commands", [], |a, _| a.open_custom_commands()),
        cmd!("user_menu_next", ["Shift+Alt+Down"], |a, _| a.switch_user_menu(1)),
        cmd!("user_menu_previous", ["Shift+Alt+Up"], |a, _| a.switch_user_menu(-1)),
        cmd!("help", ["F1"], |a, _| a.show_help()),
        cmd!("make_default_file_manager", [], |a, _| a.make_default_file_manager()),
        cmd!("stop_default_file_manager", [], |a, _| a.stop_default_file_manager()),
        cmd!("welcome", [], |a, _| a.modal = Some(crate::app::Modal::Welcome)),
        // Not Alt+F1: many desktops (KDE Plasma among them) open their launcher with it.
        cmd!("about", ["Shift+F1"], |a, _| a.modal = Some(crate::app::Modal::About)),
        cmd!("quit", ["F10"], |_, ctx| ctx.send_viewport_cmd(egui::ViewportCommand::Close)),
    ]
}

/// A key plus modifiers, e.g. "Ctrl+Shift+P".
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Shortcut {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Shortcut {
    /// Ctrl, Shift, Alt and Super, which egui also reports as keys of their own
    /// when pressed. They only ever go with another key.
    pub fn is_modifier(key: Key) -> bool {
        matches!(
            key,
            Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight
        )
    }

    pub fn from_event(key: Key, m: Modifiers) -> Self {
        Shortcut { key, ctrl: m.command || m.ctrl, shift: m.shift, alt: m.alt }
    }

    pub fn parse(text: &str) -> Option<Self> {
        // "Shift-Alt-F1" is written with dashes in many places; "Ctrl+-" keeps its minus.
        if !text.contains('+') && text.trim().len() > 1 && text.contains('-') && !text.trim().ends_with('-') {
            return Self::parse(&text.replace('-', "+"));
        }
        let mut s = Shortcut { key: Key::Escape, ctrl: false, shift: false, alt: false };
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        // "Ctrl++" means Ctrl and the plus key, "+" the plus key alone.
        let (mods, key) = if text.ends_with("++") || text.trim() == "+" {
            (&parts[..parts.len().saturating_sub(2)], "Plus")
        } else {
            let (k, m) = parts.split_last()?;
            (m, *k)
        };
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => s.ctrl = true,
                "shift" => s.shift = true,
                "alt" | "option" => s.alt = true,
                "" => {}
                _ => return None,
            }
        }
        let alias = match key.to_ascii_lowercase().as_str() {
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            "del" => "Delete",
            "esc" => "Escape",
            "ins" => "Insert",
            "pgup" => "PageUp",
            "pgdn" | "pgdown" => "PageDown",
            "return" => "Enter",
            "." | "period" => "Period",
            "," | "comma" => "Comma",
            "-" | "minus" => "Minus",
            "=" | "equals" => "Equals",
            "plus" => "Plus",
            _ => key,
        };
        s.key = Key::from_name(alias).or_else(|| {
            // Accept lowercase letters and names like "f5".
            let upper = alias.to_ascii_uppercase();
            Key::from_name(&upper).or_else(|| {
                let mut c = alias.chars();
                let cap: String = c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default();
                Key::from_name(&cap)
            })
        })?;
        Some(s)
    }

    pub fn label(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        let k = match self.key {
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            Key::Period => ".",
            Key::Comma => ",",
            Key::Plus => "+",
            Key::Minus => "-",
            Key::Equals => "=",
            other => other.name(),
        };
        out.push_str(k);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys set from the palette are written by their label, which must read back the same.
    #[test]
    fn every_key_label_reads_back() {
        for &key in Key::ALL {
            for (ctrl, shift, alt) in [(false, false, false), (true, false, false), (true, true, false), (false, false, true), (true, true, true)] {
                let s = Shortcut { key, ctrl, shift, alt };
                assert_eq!(Shortcut::parse(&s.label()), Some(s), "{}", s.label());
            }
        }
    }

    #[test]
    fn parses_shortcuts() {
        let s = Shortcut::parse("Ctrl+Shift+P").unwrap();
        assert!(s.ctrl && s.shift && !s.alt);
        assert_eq!(s.key, Key::P);
        assert_eq!(Shortcut::parse("F5").unwrap().key, Key::F5);
        assert_eq!(Shortcut::parse("Shift-Alt-F1"), Shortcut::parse("Shift+Alt+F1"), "dashes between keys");
        assert!(Shortcut::parse("Shift-Alt-F1").is_some());
        assert_eq!(Shortcut::parse("Ctrl+.").unwrap().key, Key::Period);
        assert_eq!(Shortcut::parse("Alt+Left").unwrap().key, Key::ArrowLeft);
        assert_eq!(Shortcut::parse("Ctrl+Period").unwrap().label(), "Ctrl+.");
        let s = Shortcut::parse("Ctrl+Alt+4").unwrap();
        assert_eq!((s.key, s.label().as_str()), (Key::Num4, "Ctrl+Alt+4"));
    }

    #[test]
    fn every_default_shortcut_parses() {
        for c in builtin() {
            for k in c.keys {
                assert!(Shortcut::parse(k).is_some(), "{} has bad key {k}", c.id);
            }
        }
    }
}
