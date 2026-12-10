//! Other programs: opening files, the editor and terminal, custom commands, and being the default file manager.

use super::*;

impl App {
    /// Open with the system's app, even archives (in the Shift+Enter menu).
    pub fn open_external(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        if e.is_dir {
            return self.open_folder(&e.path);
        }
        self.open_external_entry(&e);
    }

    pub(super) fn open_external_entry(&mut self, e: &crate::pane::Entry) {
        let Some(path) = self.materialize(&e.path) else { return };
        // The app the menus name as "Open (…)", so what they say is what happens.
        if let Some(app) = crate::open_with::default_app(&e.name, e.is_dir) {
            return self.launch_with(&app, &[path]);
        }
        match open::that_detached(&path) {
            Ok(()) => {},
            Err(err) => self.set_status(tr!("couldnt-open", name = &e.name, error = err.to_string()), true),
        }
    }

    /// "Open with": the apps for the selected files (or the one under the cursor),
    /// the default first, then every other app.
    pub fn open_with(&mut self) {
        let pane = &self.panes[self.active];
        let on_stack = self.on_stack();
        let picked: Vec<(PathBuf, String, bool)> = self
            .picked()
            .into_iter()
            .map(|p| {
                let known = if on_stack { self.stack_view.known(&p).flatten() } else { pane.entries.iter().find(|e| e.path == p).cloned() };
                let is_dir = known.map_or_else(|| p.is_dir(), |e| e.is_dir);
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (p, name, is_dir)
            })
            .collect();
        if picked.is_empty() {
            return;
        }
        let mut files = Vec::new();
        for (p, _, _) in &picked {
            let Some(real) = self.materialize(p) else { return };
            files.push(real);
        }
        let types: Vec<(String, bool)> = picked.iter().map(|(_, n, d)| (n.clone(), *d)).collect();
        let c = crate::open_with::choices(&crate::open_with::Dirs::system(), &types);
        if c.suggested.is_empty() && c.others.is_empty() {
            return self.set_status(tr!("open-with-no-apps"), true);
        }
        let files = std::sync::Arc::new(files);
        let mut base = Vec::new();
        for (i, app) in c.suggested.iter().enumerate() {
            let detail = if i == 0 && c.has_default { tr!("open-with-default") } else { tr!("open-with-suggested") };
            base.push(PaletteItem { title: app.name.clone(), detail, target: PaletteTarget::App(app.clone(), files.clone()), boost: 1000 - i as i32 });
        }
        for app in &c.others {
            base.push(PaletteItem { title: app.name.clone(), detail: String::new(), target: PaletteTarget::App(app.clone(), files.clone()), boost: 0 });
        }
        let what = if picked.len() == 1 { format!("\"{}\"", picked[0].1) } else { tr!("count-items", count = picked.len()) };
        let mut st = PaletteState::new(PaletteKind::OpenWith, base);
        st.hint = Some(tr!("open-with-hint", what = what));
        self.modal = Some(Modal::Palette(st));
    }

    pub(crate) fn launch_with(&mut self, app: &crate::open_with::DesktopApp, files: &[PathBuf]) {
        let dir = files.first().and_then(|f| f.parent()).map(Path::to_path_buf).unwrap_or_else(|| self.panes[self.active].real_dir());
        for argv in crate::open_with::command_lines(app, files) {
            let argv = if crate::open_with::needs_terminal(app) {
                match self.in_terminal(argv) {
                    Some(a) => a,
                    None => return self.set_status(tr!("no-terminal"), true),
                }
            } else {
                argv
            };
            let mut cmd = Process::new(&argv[0]);
            cmd.args(&argv[1..]).current_dir(&dir);
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
            if let Err(e) = cmd.spawn_reaped() {
                return self.set_status(tr!("couldnt-start", name = &app.name, error = e.to_string()), true);
            }
        }
    }

    /// A command line wrapped to run in a terminal window (for apps marked Terminal=true).
    pub(super) fn in_terminal(&self, argv: Vec<String>) -> Option<Vec<String>> {
        let configured = if !self.settings.terminal.trim().is_empty() {
            Some(self.settings.terminal.clone())
        } else {
            std::env::var("TERMINAL").ok().filter(|t| !t.is_empty())
        };
        if let Some(t) = configured {
            let script = format!("{t} -e \"$@\"");
            return Some(["sh", "-c", &script, "sh"].iter().map(|s| s.to_string()).chain(argv).collect());
        }
        let (term, flag): (&str, &[&str]) = [
            ("xdg-terminal-exec", &[][..]),
            ("konsole", &["-e"][..]),
            ("kgx", &["--"][..]),
            ("gnome-terminal", &["--"][..]),
            ("xfce4-terminal", &["-x"][..]),
            ("kitty", &[][..]),
            ("alacritty", &["-e"][..]),
            ("foot", &[][..]),
            ("wezterm", &["start", "--"][..]),
            ("tilix", &["-e"][..]),
            ("xterm", &["-e"][..]),
        ]
        .into_iter()
        .find(|(t, _)| crate::lister_load::have(t))?;
        Some(std::iter::once(term).chain(flag.iter().copied()).map(String::from).chain(argv).collect())
    }

    /// A real file for an entry: entries inside an archive are unpacked to a temporary folder.
    pub(crate) fn materialize(&mut self, path: &Path) -> Option<PathBuf> {
        let pane = &self.panes[self.active];
        let Some(a) = &pane.archive else { return Some(path.to_path_buf()) };
        let inner = pane.inner_path(path)?;
        let file = a.file.clone();
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        let out = match temp_area() {
            Ok(t) => t.join(n.to_string()).join(name),
            Err(e) => {
                self.set_status(tr!("couldnt-unpack-it", error = e.to_string()), true);
                return None;
            }
        };
        match crate::archive::extract_one(&file, &inner, &out) {
            Ok(()) => Some(out),
            Err(e) => {
                self.set_status(tr!("couldnt-unpack-it", error = e.to_string()), true);
                None
            }
        }
    }

    pub fn edit_cursor(&mut self) {
        let Some(e) = self.cursor_item() else { return };
        if e.is_dir {
            return self.set_status(tr!("folder-enter"), true);
        }
        let in_archive = self.in_archive();
        let Some(path) = self.materialize(&e.path) else { return };
        self.edit_in_editor(&path);
        if in_archive {
            self.set_status(tr!("edit-temp-copy"), false);
        }
    }

    pub(crate) fn edit_in_editor(&mut self, path: &Path) {
        let res = if self.settings.editor.trim().is_empty() {
            open::that_detached(path).map_err(|e| e.to_string())
        } else {
            Process::new("sh")
                .arg("-c")
                .arg(format!("{} \"$1\"", self.settings.editor))
                .arg("sh")
                .arg(path)
                .spawn_reaped()
                .map_err(|e| e.to_string())
        };
        if let Err(e) = res {
            self.set_status(tr!("couldnt-open-editor", error = e.to_string()), true);
        }
    }

    pub fn open_terminal(&mut self) {
        let dir = self.panes[self.active].real_dir();
        let configured = if !self.settings.terminal.trim().is_empty() {
            Some(self.settings.terminal.clone())
        } else {
            std::env::var("TERMINAL").ok().filter(|t| !t.is_empty())
        };
        let res = match configured {
            Some(t) => Process::new("sh").arg("-c").arg(t).current_dir(&dir).spawn_reaped(),
            None => {
                let candidates = [
                    "x-terminal-emulator", "kgx", "gnome-terminal", "konsole", "xfce4-terminal", "kitty",
                    "alacritty", "foot", "wezterm", "tilix", "xterm",
                ];
                match candidates.iter().find(|c| crate::lister_load::have(c)) {
                    Some(t) => Process::new(t).current_dir(&dir).spawn_reaped(),
                    None => return self.set_status(tr!("no-terminal"), true),
                }
            }
        };
        if let Err(e) = res {
            self.set_status(tr!("couldnt-open-terminal", error = e.to_string()), true);
        }
    }

    /// Runs one of the user's own commands from the settings file: in the
    /// background (see `custom.rs`), or in a terminal window with `terminal`.
    pub(crate) fn run_custom(&mut self, i: usize) {
        let Some(c) = self.settings.custom_commands.get(i).cloned().filter(|c| !c.off) else { return };
        let cx = self.custom_context();
        if c.each && cx.selected.is_empty() {
            return self.set_status(tr!("custom-nothing-picked", name = &c.title), true);
        }
        if self.custom_runs.iter().any(|r| r.index == i) {
            return self.set_status(tr!("custom-still-running", name = &c.title), true);
        }
        let questions = crate::custom::distinct_questions(&c.run);
        if questions.is_empty() {
            return self.start_custom(i, cx, &Default::default());
        }
        // Asked first, with the answers given last time.
        let remembered = self.state.answers.get(&c.title);
        let answers = questions.iter().map(|q| q.take_answer(remembered.and_then(|r| r.get(q.label())))).collect();
        self.modal = Some(crate::app::Modal::Ask { index: i, title: c.title, questions, answers, cx });
    }

    /// What a custom command run now would be given.
    pub(crate) fn custom_context(&self) -> crate::custom::Context {
        crate::custom::Context {
            path: self.cursor_item().map(|e| e.path).unwrap_or_default(),
            dir: self.panes[self.active].path.clone(),
            other: self.panes[self.other()].path.clone(),
            selected: self.picked(),
        }
    }

    /// The answers to a custom command's questions: remembered, and the command run.
    pub(crate) fn answered_custom(&mut self, i: usize, questions: &[crate::custom::Ask], answers: &[String], cx: crate::custom::Context) {
        let Some(c) = self.settings.custom_commands.get(i) else { return };
        let by_label: std::collections::BTreeMap<String, String> = questions.iter().zip(answers).map(|(q, a)| (q.label().to_string(), a.clone())).collect();
        self.state.answers.insert(c.title.clone(), by_label.clone());
        self.start_custom(i, cx, &by_label);
    }

    fn start_custom(&mut self, i: usize, cx: crate::custom::Context, answers: &std::collections::BTreeMap<String, String>) {
        let Some(c) = self.settings.custom_commands.get(i).cloned() else { return };
        let jobs = crate::custom::command_lines(&c.run, c.each, &cx, answers)
            .into_iter()
            .map(|(line, env)| {
                let argv = if c.terminal {
                    // Stays open at the end, so what it printed can be read.
                    let line = format!("{line}\nprintf '\\n%s ' {}; read _", crate::custom::shell_quote(&tr("custom-press-enter")));
                    self.in_terminal(vec!["sh".into(), "-c".into(), line]).unwrap_or_default()
                } else {
                    vec!["sh".into(), "-c".into(), line]
                };
                crate::custom::Job { argv, dir: cx.dir.clone(), env }
            })
            .collect::<Vec<_>>();
        if jobs.iter().any(|j| j.argv.is_empty()) {
            return self.set_status(tr("no-terminal"), true);
        }
        self.set_status(tr!("custom-running", name = &c.title), false);
        self.custom_runs.push(crate::custom::start(i, c.title.clone(), c.show_output && !c.terminal, jobs));
    }

    /// The dialog for making and changing custom commands.
    pub fn open_custom_commands(&mut self) {
        let list = self.settings.custom_commands.clone();
        let keys = list.first().map(|c| c.keys.join(", ")).unwrap_or_default();
        self.modal = Some(crate::app::Modal::CustomCommands { list, at: 0, keys });
    }

    /// Custom commands that ended: the panes are read again (the command may
    /// have made or changed files), and failures and output are shown.
    pub(crate) fn custom_finished(&mut self) {
        let mut i = 0;
        while i < self.custom_runs.len() {
            let Some(f) = self.custom_runs[i].finished() else {
                i += 1;
                continue;
            };
            let r = self.custom_runs.remove(i);
            for p in &mut self.panes {
                if p.results.is_none() && p.archive.is_none() {
                    p.reload();
                }
            }
            match &f.first_failure {
                Some(why) if f.runs > 1 => self.set_status(tr!("custom-some-failed", name = &r.title, failed = f.failures, runs = f.runs, error = why.as_str()), true),
                Some(why) => self.set_status(tr!("custom-failed", name = &r.title, error = why.as_str()), true),
                None => self.set_status(tr!("custom-done", name = &r.title), false),
            }
            let has_output = !f.out.trim().is_empty() || !f.err.trim().is_empty();
            if r.show_output && has_output && self.modal.is_none() {
                self.modal = Some(crate::app::Modal::Output { title: r.title, out: f.out, err: f.err });
            }
        }
    }

    /// Another app's "Show in folder" (see `filemanager1.rs`): the folder in
    /// the active pane, the cursor on the file, and the window brought forward.
    #[cfg(target_os = "linux")]
    pub(crate) fn requests_from_other_apps(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.file_manager_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.file_manager = Some(s);
            self.file_manager_rx = None;
        }
        let asked: Vec<crate::filemanager1::Asked> = self.file_manager.as_ref().map(|s| s.rx.try_iter().collect()).unwrap_or_default();
        for (r, token) in asked {
            use crate::filemanager1::Request;
            let (folder, select, props) = match r {
                Request::Show { folder, select } => (folder, select, None),
                Request::Properties(p) => match crate::filemanager1::show_item(&p) {
                    Some(Request::Show { folder, select }) => (folder, select, Some(p)),
                    _ => continue,
                },
            };
            // The viewer takes the whole window: back to the panes.
            self.lister = None;
            if matches!(self.modal, Some(Modal::Message { .. } | Modal::Properties(_))) {
                self.modal = None;
            }
            let i = self.active;
            self.stack_view.focused = false;
            if let Some(name) = select {
                self.panes[i].want_cursor = Some(name);
            }
            self.navigate(i, &folder);
            if let Some(p) = props.filter(|_| self.modal.is_none()) {
                self.modal = Some(Modal::Properties(crate::properties::Properties::new(p)));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            // On Wayland only the asking app's token lets the window come forward;
            // without one the desktop at most marks it as wanting attention.
            let activated = !token.is_empty() && self.native_drag.as_ref().is_some_and(|nd| nd.activate(&token));
            if !activated {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
    }

    /// Makes Duopane the default file manager (folders opened from other apps,
    /// their "Show in folder"), remembering the one before.
    pub fn make_default_file_manager(&mut self) {
        #[cfg(target_os = "linux")]
        match crate::filemanager1::make_default() {
            Ok(before) => {
                if before.is_some() {
                    self.state.previous_file_manager = before;
                    self.dirty = true;
                }
                self.set_status(tr!("default-fm-now"), false);
                // Start answering at once (the check sees the new default).
                if self.file_manager.is_none() {
                    self.file_manager_rx = Some(crate::filemanager1::start());
                }
            }
            Err(e) => self.set_status(e, true),
        }
        #[cfg(not(target_os = "linux"))]
        self.set_status(tr!("default-fm-linux-only"), true);
    }

    pub fn stop_default_file_manager(&mut self) {
        #[cfg(target_os = "linux")]
        match crate::filemanager1::stop_default(self.state.previous_file_manager.as_deref()) {
            Ok(()) => {
                self.file_manager = None;
                self.state.previous_file_manager = None;
                self.dirty = true;
                self.set_status(tr!("default-fm-stopped"), false);
            }
            Err(e) => self.set_status(e, true),
        }
        #[cfg(not(target_os = "linux"))]
        self.set_status(tr!("default-fm-linux-only"), true);
    }
}

/// Starts a program that runs on its own (terminal, editor, custom command).
pub(crate) trait SpawnReaped {
    /// Like `spawn`, but waits for the program on a small thread, so it doesn't
    /// linger as a zombie process after it exits.
    fn spawn_reaped(&mut self) -> std::io::Result<()>;
}

impl SpawnReaped for Process {
    fn spawn_reaped(&mut self) -> std::io::Result<()> {
        let mut child = self.spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}


/// Where files unpacked from archives (for viewing or opening) go; removed on exit.
/// A new folder only we can enter, with a name nobody can guess: in a shared
/// /tmp, another user could otherwise make it first and plant links in it.
pub fn temp_area() -> Result<PathBuf, String> {
    TEMP_AREA.get_or_init(make_temp_area).clone()
}

static TEMP_AREA: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// The temporary folder, if one was made (for removing it on exit).
pub fn temp_area_made() -> Option<PathBuf> {
    TEMP_AREA.get().and_then(|r| r.as_ref().ok().cloned())
}

pub(super) fn make_temp_area() -> Result<PathBuf, String> {
    use std::hash::{BuildHasher, Hasher};
    // The user's own runtime folder when there is one; it's private already.
    let root = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
    let mut err = String::new();
    for _ in 0..10 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
        let dir = root.join(format!("duopane-{}-{:016x}", std::process::id(), h.finish()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        // `create`, not `create_dir_all`: a folder that's already there isn't ours.
        match b.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) => err = e.to_string(),
        }
    }
    Err(tr!("couldnt-make-temp", error = err.to_string()))
}


#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_temporary_folder_is_new_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let a = make_temp_area().unwrap();
        let b = make_temp_area().unwrap();
        assert_ne!(a, b, "names can't be guessed from the process id alone");
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(&a).unwrap();
        std::fs::remove_dir(&b).unwrap();
    }

}
