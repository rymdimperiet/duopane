//! The stack (Ctrl+G): a place to gather files from anywhere.

use super::*;

impl App {
    /// Ctrl+G: the selected files (or the one under the cursor) go on the stack,
    /// or come off it when they're all on it already.
    pub fn stack_toggle(&mut self) {
        if self.on_stack() {
            let paths = self.picked();
            self.state.stack.retain(|p| !paths.contains(p));
            self.dirty = true;
            return;
        }
        if self.refuse_in_archive("doing-stacking") {
            return;
        }
        let paths = self.panes[self.active].targets();
        let (added, removed) = crate::stack::toggle(&mut self.state.stack, paths);
        if added + removed > 0 {
            self.dirty = true;
        }
    }

    /// Ctrl+Tab: the keyboard goes to the stack's frame, or back to the panes.
    pub fn stack_focus(&mut self) {
        if self.stack_view.focused {
            self.stack_view.focused = false;
        } else if self.state.stack.is_empty() {
            self.set_status(tr!("stack-empty"), true);
        } else {
            self.stack_view.focused = true;
            self.quick.clear();
        }
    }

    /// The stack's frame under the panes.
    pub(crate) fn stack_ui(&mut self, root: &mut egui::Ui) {
        // Things from the stack go to the active pane, when it's a plain folder.
        let pane = &self.panes[self.active];
        let side = match (self.settings.stacked_panes, self.active) {
            (false, 0) => tr!("pane-left"),
            (false, _) => tr!("pane-right"),
            (true, 0) => tr!("pane-top"),
            (true, _) => tr!("pane-bottom"),
        };
        let dest = (pane.archive.is_none() && pane.results.is_none()).then(|| crate::stack::Dest { path: pane.path.clone(), side });
        let (changed, action) = self.stack_view.ui(root, &mut self.state.stack, self.settings.font_size, dest);
        if changed {
            self.dirty = true;
        }
        if let Some(a) = action {
            self.stack_action(a);
        }
    }

    /// What a key or click in the stack's frame asked for.
    pub(crate) fn stack_action(&mut self, action: crate::stack::StackAction) {
        use crate::stack::StackAction;
        match action {
            StackAction::Used => {}
            StackAction::Changed => self.dirty = true,
            StackAction::Leave => self.stack_view.focused = false,
            StackAction::Clear => self.ask_clear_stack(),
            StackAction::Focus => self.stack_view.focused = true,
            StackAction::Open => {
                self.stack_view.focused = true;
                self.open_item();
            }
            StackAction::Menu(at) => {
                self.stack_view.focused = true;
                self.open_row_menu_at(at);
            }
            StackAction::Reveal(p) => {
                if let Some((dir, name)) = crate::stack::reveal_target(&p) {
                    self.stack_view.focused = false;
                    let i = self.active;
                    self.panes[i].want_cursor = Some(name);
                    self.navigate(i, &dir);
                }
            }
            StackAction::Send { to, mv, paths } => {
                if paths.is_empty() {
                    return;
                }
                if self.panes[to].archive.is_some() {
                    return self.set_status(tr!("that-pane-in-archive"), true);
                }
                if self.panes[to].results.is_some() {
                    return self.set_status(tr!("that-pane-results"), true);
                }
                let dest = self.panes[to].path.clone();
                // Already in that folder: nothing to copy or move.
                let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.parent() != Some(dest.as_path())).collect();
                if paths.is_empty() {
                    return self.set_status(tr!("stack-already-in-folder"), true);
                }
                self.ask_transfer_to(mv, paths, &dest, None, true);
            }
        }
    }

    /// Ctrl+Shift+G: empties the stack, after a quick Enter (Esc keeps it).
    pub fn ask_clear_stack(&mut self) {
        let n = self.state.stack.len();
        if n == 0 {
            return self.set_status(tr!("stack-already-empty"), false);
        }
        self.modal = Some(Modal::Confirm {
            title: tr!("stack-clear-title"),
            message: if self.stack_copying.is_empty() {
                tr!("stack-clear-question", count = n)
            } else {
                // Clearing doesn't reach into a copy already under way: say so.
                format!("{} {}", tr!("stack-clear-question", count = n), tr!("stack-clear-copying"))
            },
            buttons: vec![(tr!("stack-clear"), Some(crate::app::Confirmed::ClearStack)), (tr!("cancel"), None)],
            focus: 0,
        });
    }

    /// "Show it in the pane" (the stack's menu): its folder in the active pane,
    /// with the cursor on it.
    pub fn stack_reveal(&mut self) {
        if let Some(p) = self.state.stack.get(self.stack_view.cursor).cloned().filter(|_| self.on_stack()) {
            self.stack_action(crate::stack::StackAction::Reveal(p));
        }
    }

    /// A finished copy: what came from the stack and was copied whole has been
    /// put down, so it comes off. Anything skipped or failed stays on.
    pub(crate) fn stack_put_down(&mut self, sources: &[PathBuf], copied: &[PathBuf]) {
        let before = self.state.stack.len();
        let copying = &self.stack_copying;
        self.state.stack.retain(|p| !(copied.contains(p) && copying.contains(p)));
        for s in sources {
            self.stack_copying.remove(s);
        }
        if self.state.stack.len() != before {
            self.dirty = true;
        }
    }

    /// A finished move or delete: what's gone from where it was comes off the stack too.
    pub(crate) fn stack_forget_moved(&mut self, moved: Vec<PathBuf>) {
        let on: Vec<PathBuf> = moved.into_iter().filter(|p| self.state.stack.contains(p)).collect();
        if on.is_empty() {
            return;
        }
        // Asked off the UI thread: the old place may be a slow network folder.
        let gone = crate::pane::within(std::time::Duration::from_millis(500), move || {
            on.into_iter().filter(|p| std::fs::symlink_metadata(p).is_err()).collect::<Vec<_>>()
        });
        if let Some(gone) = gone.filter(|g| !g.is_empty()) {
            self.state.stack.retain(|p| !gone.contains(p));
            self.dirty = true;
        }
    }
}
