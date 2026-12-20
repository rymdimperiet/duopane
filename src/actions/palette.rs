//! The command palette, Go to, help and key bindings.

use super::*;

impl App {
    pub fn show_help(&mut self) {
        let mut lines = vec![
            tr!("help-move"),
            tr!("help-select"),
            tr!("help-numpad"),
            tr!("help-mouse-buttons"),
            tr!("help-type"),
            tr!("help-escape"),
            tr!("help-click"),
            String::new(),
        ];
        for (i, c) in self.commands.iter().enumerate() {
            let keys = self.keys_for(CmdRef::Builtin(i));
            if !keys.is_empty() {
                lines.push(format!("{keys}: {}", c.title));
            }
        }
        lines.push(String::new());
        lines.push(tr!("help-settings-file", path = Settings::file().display().to_string()));
        self.modal = Some(Modal::Message { title: tr!("help-title"), text: lines.join("\n") });
    }

    pub fn open_palette(&mut self) {
        let mut base = Vec::new();
        for (i, c) in self.commands.iter().enumerate() {
            let r = CmdRef::Builtin(i);
            base.push(PaletteItem { title: c.title.to_string(), detail: self.keys_for(r), target: PaletteTarget::Cmd(r), boost: 0 });
        }
        for (i, c) in self.custom_commands.list.iter().enumerate().filter(|(_, c)| !c.off) {
            let r = CmdRef::Custom(i);
            // Menus may each have a "Convert": which one is in the title.
            let title = c.menu.as_ref().map_or_else(|| c.title.clone(), |m| format!("{m}: {}", c.title));
            let mut detail = self.keys_for(r);
            if let (Some(n), true) = (c.slot, c.menu.is_some() && c.menu.as_deref() == self.user_menu()) {
                detail = [format!("Alt+Shift+F{n}"), detail].join("  ").trim().to_string();
            }
            base.push(PaletteItem { title, detail, target: PaletteTarget::Cmd(r), boost: 0 });
        }
        self.modal = Some(Modal::Palette(PaletteState::new(PaletteKind::Commands, base)));
    }

    /// A new key for a command, from the palette (F2). Only keys that differ from
    /// the defaults go into the settings file, so later versions' new defaults
    /// still arrive. A key another command had is taken from it.
    pub(crate) fn rebind(&mut self, cmd: CmdRef, r: crate::dialogs::Rebind) {
        use crate::dialogs::Rebind;
        let mut note = None;
        let keys = match r {
            Rebind::Default => None,
            Rebind::Clear => Some(Vec::new()),
            Rebind::Set(s) => {
                if let Some(&other) = self.bindings.get(&s).filter(|&&o| o != cmd) {
                    let label = s.label();
                    let rest: Vec<String> = self.current_keys(other).into_iter().filter(|k| crate::commands::Shortcut::parse(k) != Some(s)).collect();
                    self.set_keys(other, Some(rest));
                    note = Some(tr!("key-taken-from", key = &label, command = self.command_title(other)));
                }
                Some(vec![s.label()])
            }
        };
        self.set_keys(cmd, keys);
        self.rebuild_bindings();
        self.dirty = true;
        let shown = self.keys_for(cmd);
        let msg = tr!("keys-now", command = self.command_title(cmd), keys = if shown.is_empty() { tr!("keys-none") } else { shown });
        self.set_status(note.map_or(msg.clone(), |n| format!("{msg}. {n}")), false);
    }

    pub(super) fn command_title(&self, c: CmdRef) -> String {
        match c {
            CmdRef::Builtin(i) => self.commands[i].title.clone(),
            CmdRef::Custom(i) => self.custom_commands.list.get(i).map(|c| c.title.clone()).unwrap_or_default(),
        }
    }

    /// A command's keys as written (its own, or the defaults).
    pub(super) fn current_keys(&self, c: CmdRef) -> Vec<String> {
        match c {
            CmdRef::Builtin(i) => {
                let cmd = &self.commands[i];
                self.settings.key_bindings.get(cmd.id).cloned().unwrap_or_else(|| cmd.keys.iter().map(|k| k.to_string()).collect())
            }
            CmdRef::Custom(i) => self.custom_commands.list.get(i).map(|c| c.keys.clone()).unwrap_or_default(),
        }
    }

    /// Sets a command's keys; None means the defaults. Keys the same as the
    /// defaults aren't written down.
    pub(super) fn set_keys(&mut self, c: CmdRef, keys: Option<Vec<String>>) {
        match c {
            CmdRef::Builtin(i) => {
                let cmd = &self.commands[i];
                let default: Vec<String> = cmd.keys.iter().map(|k| k.to_string()).collect();
                match keys.filter(|k| *k != default) {
                    Some(k) => self.settings.key_bindings.insert(cmd.id.to_string(), k),
                    None => self.settings.key_bindings.remove(cmd.id),
                };
            }
            CmdRef::Custom(i) => {
                let mut list = self.custom_commands.list.clone();
                if let Some(cc) = list.get_mut(i) {
                    cc.keys = keys.unwrap_or_default();
                    let menus = self.custom_commands.menus.clone();
                    self.save_custom_commands(&list, &menus);
                }
            }
        }
    }

    /// "Go to": bookmarks and often-visited folders rank first.
    pub fn open_goto(&mut self, _ctx: &egui::Context) {
        fn add(found: &mut BTreeMap<PathBuf, i32>, p: PathBuf, boost: i32) {
            let e = found.entry(p).or_insert(i32::MIN);
            *e = (*e).max(boost);
        }
        let mut found: BTreeMap<PathBuf, i32> = BTreeMap::new();
        for b in &self.settings.bookmarks {
            add(&mut found, b.clone(), 400);
        }
        let now = crate::state::now();
        for (k, v) in &self.state.folders {
            let rank = crate::state::State::rank(v, now);
            add(&mut found, PathBuf::from(k), 40 + ((1.0 + rank).ln() * 60.0) as i32);
        }
        let home = dirs::home_dir();
        if let Some(h) = &home {
            add(&mut found, h.clone(), 60);
        }
        for pane in &self.panes {
            for a in pane.path.ancestors().skip(1) {
                add(&mut found, a.to_path_buf(), 25);
            }
        }
        add(&mut found, PathBuf::from("/"), 0);
        // zoxide's folders, ranked like our own by its scores: the copy read
        // in the background (at start, and after each Go to, for the next).
        if self.settings.zoxide_in_go_to {
            for (p, score) in crate::zoxide::known(std::time::Duration::from_millis(300)) {
                add(&mut found, p, 40 + ((1.0 + score).ln() * 60.0) as i32);
            }
            crate::zoxide::refresh();
        }
        // Subfolders, and leaving out folders that are gone, need the disk, which
        // can hang on a network folder whose server has gone: then the list is
        // shown without them.
        let panes: Vec<(PathBuf, bool)> = self.panes.iter().map(|p| (p.path.clone(), p.show_hidden)).collect();
        let quick = found.clone();
        let looked = crate::pane::within(std::time::Duration::from_millis(400), move || {
            if let Some(h) = &home {
                for d in subdirs(h, false) {
                    add(&mut found, d, 20);
                }
            }
            for (path, hidden) in &panes {
                for d in subdirs(path, *hidden) {
                    add(&mut found, d, 30);
                }
            }
            for root in ["/media", "/mnt", "/run/media"] {
                for d in subdirs(Path::new(root), false) {
                    add(&mut found, d.clone(), 15);
                    for dd in subdirs(&d, false) {
                        add(&mut found, dd, 15);
                    }
                }
            }
            found.into_iter().filter(|(p, _)| p.is_dir()).collect::<Vec<_>>()
        });
        let found = looked.unwrap_or_else(|| quick.into_iter().collect());
        let base: Vec<PaletteItem> = found.into_iter().map(|(p, boost)| dir_item(p, boost)).collect();
        self.modal = Some(Modal::Palette(PaletteState::new(PaletteKind::GoTo, base)));
    }
}
