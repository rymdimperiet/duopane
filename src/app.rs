//! The app state and the per-frame loop. Commands live in `actions.rs`,
//! drawing in `ui.rs` and dialogs in `dialogs.rs`.

use crate::commands::{self, Command, Shortcut};
use crate::fs_ops::{self, JobHandle, JobSpec};
use crate::pane::Pane;
use crate::settings::Settings;
use crate::theme;
use eframe::egui::{self, Event, Key};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdRef {
    Builtin(usize),
    Custom(usize),
}

pub enum Action {
    Activate(usize),
    Run(CmdRef),
    RunId(&'static str),
    Navigate(usize, PathBuf),
    /// Files dropped with the mouse: (from pane, onto pane, files, destination folder, move).
    Drop { from: Option<usize>, to: usize, paths: Vec<PathBuf>, dest: PathBuf, mv: bool },
}

pub enum InputPurpose {
    Rename(PathBuf),
    NewFolder,
    NewFile,
    /// `from_stack`: copies taken from the stack come off it once they're done.
    Transfer { mv: bool, sources: Vec<PathBuf>, from_stack: bool },
    /// Shift+F5: a copy of this, next to it, under the name typed.
    CopyInPlace(PathBuf),
    /// Ctrl+Shift+S: symbolic links to these, in the folder typed (or under
    /// the name typed, for one).
    Link(Vec<PathBuf>),
    /// Select (or deselect) by mask.
    Mask { select: bool },
    /// Copy entries out of the archive being browsed.
    Extract { archive: PathBuf, items: Vec<String>, base: String },
    /// "Connect to SFTP…" or "Connect to Windows share…" from the drive menu, for this pane.
    Sftp { pane: usize },
    /// The password for an SFTP server (shown as dots, never saved).
    SftpPassword { pane: usize, target: String },
}

/// What a Confirm dialog's button does.
pub enum Confirmed {
    Job(JobSpec),
    ClearStack,
}

pub enum Modal {
    Input { title: String, hint: String, text: String, purpose: InputPurpose, select_chars: Option<usize>, first: bool },
    /// A question with buttons; `focus` is the one Enter presses (arrows / Tab move it).
    Confirm { title: String, message: String, buttons: Vec<(String, Option<Confirmed>)>, focus: usize },
    Palette(crate::dialogs::PaletteState),
    Message { title: String, text: String },
    /// What a custom command printed (`show_output`).
    Output { title: String, out: String, err: String },
    /// Making and changing custom commands: a working copy, the one picked, its keys as typed.
    CustomCommands(Box<crate::dialogs::MenuEdit>),
    /// A custom command's own questions, before it runs (see `custom::Ask`).
    Ask { index: usize, title: String, questions: Vec<crate::custom::Ask>, answers: Vec<String>, cx: crate::custom::Context },
    /// Colour scheme and fonts.
    Appearance { ui_filter: String, mono_filter: String },
    /// Pack files into an archive (Alt+F5).
    Pack {
        path: String,
        format: crate::archive::Format,
        level: u32,
        separate: bool,
        delete_after: bool,
        sources: Vec<PathBuf>,
        first: bool,
    },
    /// Batch rename (Ctrl+M).
    BatchRename {
        dir: PathBuf,
        items: Vec<crate::rename::Item>,
        others: std::collections::HashSet<String>,
        rules: crate::rename::Rules,
        /// The names out in a file for your editor (Ctrl+E), once they are.
        editor: Option<crate::rename::EditorList>,
        first: bool,
    },
    /// Unpack archives (Alt+F9).
    Unpack { archives: Vec<PathBuf>, dest: String, into_folder: bool, first: bool },
    /// A running job found a file already where it's going.
    Conflict(crate::dialogs::ConflictDialog),
    /// Find files (Ctrl+F).
    Search(crate::search_ui::SearchDialog),
    /// About Duopane (Shift+F1).
    About,
    /// The first start: the keys to know.
    Welcome,
    /// The drive menu (Alt+F1 / Alt+F2).
    Places(crate::places::PlacesMenu),
    /// The right-click menu opened from the keyboard (Shift+Enter), with each item's keys.
    RowMenu { at: egui::Pos2, selected: usize, items: Vec<crate::dialogs::MenuItem> },
    /// Alt+Enter.
    Properties(crate::properties::Properties),
}

/// Mounting or unmounting in the background (see `places.rs`).
pub(crate) struct MountJob {
    /// The pane to open it in.
    pub pane: usize,
    pub name: String,
    /// The SFTP server, as typed (to remember it, or to ask for a password).
    pub sftp: Option<String>,
    pub rx: crate::places::MountAnswer,
}

/// Files on Duopane's clipboard, and whether they were cut (to be moved).
#[derive(Clone, Debug)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

pub struct Status {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub panes: [Pane; 2],
    pub active: usize,
    pub settings: Settings,
    /// What Duopane remembers by itself: open folders, the stack, history (state.rs).
    pub state: crate::state::State,
    /// The settings and state files (see shared_file.rs).
    pub(crate) files: (crate::shared_file::SharedFile, crate::shared_file::SharedFile),
    /// The custom commands, a file each (command_files.rs).
    pub(crate) custom_commands: crate::command_files::Commands,
    /// When the commands' folder was last looked at for changed files.
    custom_checked: Instant,
    /// A User Menu switch being shown: when, the menu before, and whether it
    /// turns up (Shift+Alt+↑) or down.
    pub(crate) menu_roll: Option<(Instant, Option<String>, bool)>,
    /// Another window or an editor changed the settings: apply them next frame.
    pub(crate) settings_merged: bool,
    pub(crate) commands: Vec<Command>,
    pub(crate) bindings: HashMap<Shortcut, CmdRef>,
    pub(crate) modal: Option<Modal>,
    pub(crate) job: Option<JobHandle>,
    /// Jobs waiting their turn; an undo's carries what it says when done.
    pub(crate) queue: VecDeque<(JobSpec, Option<(u64, String)>)>,
    /// The progress note is opened up to list what's left (a click, or Ctrl+J).
    pub(crate) queue_open: bool,
    pub(crate) status: Option<Status>,
    pub(crate) quick: String,
    pub(crate) quick_at: Instant,
    last_check: Instant,
    pub(crate) dirty: bool,
    last_save: Instant,
    title: String,
    pub(crate) actions: Vec<Action>,
    /// A drive being mounted or unmounted, or an SFTP server being connected.
    pub(crate) mount_job: Option<MountJob>,
    /// Custom commands running in the background.
    pub(crate) custom_runs: Vec<crate::custom::Running>,
    /// A newer release, once known (shown in the key bar and the About box).
    pub(crate) update: Option<crate::update::Release>,
    update_rx: Option<std::sync::mpsc::Receiver<Option<crate::update::Release>>>,
    /// What Ctrl+Z can take back, and what Ctrl+Shift+Z can do again, the latest last.
    pub(crate) undo: Vec<crate::undo::Entry>,
    pub(crate) redo: Vec<crate::undo::Entry>,
    /// A checksum being worked out, and how to stop it.
    pub(crate) checksum: Option<(mpsc::Receiver<crate::checksum::Report>, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    /// The F3 viewer, when open (it takes over the window).
    pub(crate) lister: Option<crate::lister::Lister>,
    /// Viewers detached into windows of their own; they close with Duopane.
    pub(crate) detached: Vec<Detached>,
    /// How many have been detached, to tell their windows apart.
    pub(crate) detached_count: u64,
    /// The window F3 in Find files shows files in, reused while it's open.
    pub(crate) search_viewer: Option<egui::ViewportId>,
    /// DUOPANE_SCRIPT's steps (debug builds), see `script.rs`.
    #[cfg(debug_assertions)]
    script: Option<crate::script::Script>,
    /// Where the two panes were drawn last frame (the status note floats over it).
    pub(crate) panes_rect: Option<egui::Rect>,
    /// Drags out of the window into other apps (Wayland only; see `native_drag.rs`).
    #[cfg(target_os = "linux")]
    pub(crate) native_drag: Option<crate::native_drag::NativeDrag>,
    /// Answering other apps' "Show in folder" (see `filemanager1.rs`), and the
    /// answer to whether it should, while that's being found out.
    #[cfg(target_os = "linux")]
    pub(crate) file_manager: Option<crate::filemanager1::Service>,
    #[cfg(target_os = "linux")]
    pub(crate) file_manager_rx: Option<mpsc::Receiver<crate::filemanager1::Service>>,
    /// Files copied or cut with Ctrl+C / Ctrl+X (also put on the system clipboard
    /// where possible; this copy serves pasting where it isn't).
    pub(crate) clip: Option<Clip>,
    /// A paste waiting for the clipboard's contents: (destination folder, answer).
    #[cfg(target_os = "linux")]
    pub(crate) paste_rx: Option<(PathBuf, mpsc::Receiver<Option<crate::native_drag::Clip>>)>,
    /// When the last paste started (Ctrl+V can be reported twice; see `paste_files`).
    pub(crate) last_paste: Instant,
    /// Quick view (Ctrl+Q): shown in place of one pane, following the other's cursor.
    pub(crate) quick_view: Option<crate::quickview::QuickView>,
    pub(crate) stack_view: crate::stack::StackView,
    /// Being copied from the stack: they come off it once copied.
    pub(crate) stack_copying: std::collections::HashSet<PathBuf>,
    /// Tab presses kept from egui's own focus handling (see `raw_input_hook`).
    held_keys: Vec<Event>,
    /// Until when (egui time) the panes scroll together: a little after the
    /// last Ctrl+Shift scroll, so the end of a wheel turn, after Ctrl or Shift
    /// has come up, still moves both, and the rows are kept lined up.
    pub(crate) linked_until: f64,
    /// Wheel turned so far that hasn't made a whole row yet (touchpads).
    wheel_rows: f32,
    /// What was last searched for (Ctrl+F starts with it).
    pub(crate) last_search: String,
    /// A drag of ours is in the desktop's hands (see `hand_drag_to_desktop`).
    native_dragging: bool,
    /// Files from another app are being dragged over the window.
    foreign_hover: bool,
}

/// How long typing a name to jump to lasts after the last letter: until then,
/// Backspace takes a letter off it rather than going up a folder.
pub(crate) const QUICK_SEARCH_MS: u64 = 1500;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        // Neither file yet: Duopane has never run here.
        let first_run = !Settings::file().exists() && !crate::state::State::file().exists();
        let new_settings = !Settings::file().exists();
        let (settings, settings_error) = Settings::load();
        let mut state = crate::state::State::load();
        if first_run {
            // Written now, so the welcome shows only once.
            let _ = crate::settings::write_file(&crate::state::State::file(), &state.to_text());
        }
        if let Some(dir) = crate::state::State::file().parent() {
            fs_ops::start_journal(&dir.join("parts"));
        }
        if !settings.keep_stack {
            state.stack.clear();
        }
        let files = (
            crate::shared_file::SharedFile::new(Settings::file(), &settings, &[], false),
            crate::shared_file::SharedFile::new(crate::state::State::file(), &state, &["folders"], true),
        );
        crate::i18n::set_language(&settings.language);
        crate::pane::set_collation(settings.sort_language);
        crate::git::set_enabled(settings.git_marks);
        theme::apply(&cc.egui_ctx, &settings);
        // Ready before the first Go to (zoxide's first run can be slow).
        if settings.zoxide_in_go_to {
            crate::zoxide::refresh();
        }
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        // Lets the lister's Markdown view show pictures from files.
        egui_extras::install_image_loaders(&cc.egui_ctx);

        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let abs = |p: &PathBuf| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        // A file to start at (`duopane ~/Downloads/a.pdf`): its folder, with the cursor on it.
        let start_at = args.first().map(abs).filter(|p| p.is_file());
        let left = args
            .first()
            .map(abs)
            .map(|p| if p.is_file() { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p })
            .or_else(|| state.left_path.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| home.clone());
        let right = args.get(1).map(abs).or_else(|| state.right_path.clone()).unwrap_or_else(|| home.clone());

        let panes = [
            Pane::new(&left, settings.show_hidden, settings.show_dotdot, state.left_sort, state.left_ascending),
            Pane::new(&right, settings.show_hidden, settings.show_dotdot, state.right_sort, state.right_ascending),
        ];
        let mut panes = panes;
        if let Some(name) = start_at.as_ref().and_then(|p| p.file_name()) {
            panes[0].set_cursor_to_name(&name.to_string_lossy());
        }
        for (p, then) in panes.iter_mut().zip([state.left_then, state.right_then]) {
            if then.is_some_and(|(k, _)| k != p.sort) {
                p.then = then;
                p.apply_view();
            }
        }
        let mut app = App {
            panes,
            active: 0,
            settings,
            state,
            files,
            custom_commands: crate::command_files::Commands::load(crate::command_files::dir(), &[], &[]),
            custom_checked: Instant::now(),
            menu_roll: None,
            settings_merged: false,
            commands: commands::builtin(),
            bindings: HashMap::new(),
            modal: if first_run {
                Some(Modal::Welcome)
            } else {
                crate::crash::since_last_time().map(|log| Modal::Message { title: tr!("crash-title"), text: tr!("crash-text", path = tilde(&log)) })
            },
            job: None,
            queue: VecDeque::new(),
            queue_open: false,
            status: None,
            quick: String::new(),
            quick_at: Instant::now(),
            last_check: Instant::now(),
            dirty: false,
            last_save: Instant::now(),
            title: String::new(),
            actions: Vec::new(),
            mount_job: None,
            custom_runs: Vec::new(),
            update: None,
            update_rx: None,
            undo: Vec::new(),
            redo: Vec::new(),
            checksum: None,
            lister: None,
            detached: Vec::new(),
            detached_count: 0,
            search_viewer: None,
            #[cfg(debug_assertions)]
            script: crate::script::Script::from_env(),
            panes_rect: None,
            #[cfg(target_os = "linux")]
            native_drag: native_drag(cc),
            #[cfg(target_os = "linux")]
            file_manager: None,
            #[cfg(target_os = "linux")]
            // Started in main(), before the window (see filemanager1::start).
            file_manager_rx: None,
            held_keys: Vec::new(),
            linked_until: 0.0,
            wheel_rows: 0.0,
            last_search: String::new(),
            quick_view: None,
            stack_view: Default::default(),
            stack_copying: Default::default(),
            clip: None,
            #[cfg(target_os = "linux")]
            paste_rx: None,
            last_paste: Instant::now() - Duration::from_secs(10),
            native_dragging: false,
            foreign_hover: false,
        };
        // A new Duopane starts with an example command.
        let dir = crate::command_files::dir();
        if new_settings && !dir.exists() {
            let _ = crate::command_files::move_in(&dir, &[crate::command_files::example()]);
        }
        app.take_in_old_commands();
        app.rebuild_bindings();
        if let Some(e) = settings_error {
            app.set_status(e, true);
        }
        app.start_update_check(&cc.egui_ctx);
        app
    }

    /// Shows what the last check found, and asks again when a day has passed.
    fn start_update_check(&mut self, ctx: &egui::Context) {
        use crate::update;
        if !self.settings.check_for_updates {
            return;
        }
        if let Some(v) = self.state.newest_release.clone().filter(|v| update::is_newer(v, env!("CARGO_PKG_VERSION"))) {
            self.update = Some(update::Release { version: v, url: update::RELEASES.into() });
        }
        let now = chrono::Utc::now().timestamp();
        let due = self.state.last_update_check.is_none_or(|t| t > now || now - t >= update::EVERY.as_secs() as i64);
        if due {
            self.update_rx = Some(update::check(ctx.clone()));
            self.state.last_update_check = Some(now);
            self.dirty = true;
        }
    }

    pub fn active_pane(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }

    pub(crate) fn other(&self) -> usize {
        1 - self.active
    }

    /// Switches to the language in the settings; text drawn from now on uses it.
    pub(crate) fn set_language(&mut self) {
        crate::i18n::set_language(&self.settings.language);
        for c in &mut self.commands {
            c.title = commands::title_of(c.id);
        }
    }

    pub(crate) fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(Status { text: text.into(), error, at: Instant::now() });
    }

    pub(crate) fn rebuild_bindings(&mut self) {
        self.bindings.clear();
        let mut bad = Vec::new();
        for (i, c) in self.commands.iter().enumerate() {
            let keys: Vec<String> = self
                .settings
                .key_bindings
                .get(c.id)
                .cloned()
                .unwrap_or_else(|| c.keys.iter().map(|s| s.to_string()).collect());
            for k in keys {
                match Shortcut::parse(&k) {
                    Some(s) => {
                        self.bindings.insert(s, CmdRef::Builtin(i));
                    }
                    None => bad.push(k),
                }
            }
        }
        for (i, c) in self.custom_commands.list.iter().enumerate().filter(|(_, c)| !c.off) {
            for k in &c.keys {
                match Shortcut::parse(k) {
                    Some(s) => {
                        self.bindings.insert(s, CmdRef::Custom(i));
                    }
                    None => bad.push(k.clone()),
                }
            }
        }
        if !bad.is_empty() {
            self.set_status(tr!("unknown-keys", keys = bad.join(", ")), true);
        }
    }

    /// The User Menu on Shift+Alt+F1–F12: the one picked last, or the first.
    pub(crate) fn user_menu(&self) -> Option<&str> {
        let menus = &self.custom_commands.menus;
        self.state.user_menu.as_ref().and_then(|m| menus.iter().find(|x| *x == m)).or(menus.first()).map(|m| m.as_str())
    }

    /// What a key runs: Shift+Alt+F1–F12 are the User Menu's places first,
    /// then whatever has the key (an empty place leaves it to them).
    pub(crate) fn binding(&self, s: Shortcut) -> Option<CmdRef> {
        self.binding_in(s, self.user_menu())
    }

    /// What a key runs with `menu` the User Menu showing.
    pub(crate) fn binding_in(&self, s: Shortcut, menu: Option<&str>) -> Option<CmdRef> {
        let fkeys = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12];
        let slot = fkeys.iter().position(|k| *k == s.key).filter(|_| s.shift && s.alt && !s.ctrl);
        let in_menu = slot.and_then(|n| self.custom_commands.in_slot(menu?, n as u8 + 1));
        in_menu.map(CmdRef::Custom).or_else(|| self.bindings.get(&s).copied())
    }

    /// Shift+Alt+↓ / ↑: the next or previous User Menu.
    pub(crate) fn switch_user_menu(&mut self, step: isize) {
        let menus = &self.custom_commands.menus;
        if menus.is_empty() {
            return self.set_status(tr!("user-menu-none"), false);
        }
        let at = self.user_menu().and_then(|m| menus.iter().position(|x| x == m)).unwrap_or(0) as isize;
        let next = menus[(at + step).rem_euclid(menus.len() as isize) as usize].clone();
        self.menu_roll = Some((Instant::now(), self.user_menu().map(str::to_string), step < 0));
        self.state.user_menu = Some(next);
        self.dirty = true;
    }

    pub(crate) fn keys_for(&self, c: CmdRef) -> String {
        let mut labels: Vec<String> =
            self.bindings.iter().filter(|(_, v)| **v == c).map(|(k, _)| k.label()).collect();
        labels.sort_by_key(|l| (l.len(), l.clone()));
        labels.join("  ")
    }

    pub(crate) fn navigate(&mut self, idx: usize, path: &Path) {
        let r = self.panes[idx].navigate(path);
        self.after_move(idx, r);
    }

    /// A pane's folder is on a network mount that has stopped answering: go home
    /// rather than sit in it, and say how to let go of the connection.
    fn leave_dead_connection(&mut self, idx: usize, dir: &Path) {
        let Some((_, what)) = crate::places::network_mount_of(dir) else { return };
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        self.navigate(idx, &home);
        self.set_status(tr!("connection-dead", name = &what), true);
    }

    pub(crate) fn after_move(&mut self, idx: usize, res: Result<(), String>) {
        match res {
            // Still reading in the background: this runs again when it arrives.
            Ok(()) if self.panes[idx].is_loading() => {}
            Ok(()) => {
                if self.panes[idx].archive.is_none() {
                    let p = self.panes[idx].path.clone();
                    self.state.visit(&p, crate::state::now());
                    if self.settings.zoxide_add_visits {
                        crate::zoxide::add(&p);
                    }
                    self.dirty = true;
                }
                self.dirty = true;
            }
            Err(e) => self.set_status(e, true),
        }
    }

    pub(crate) fn run(&mut self, ctx: &egui::Context, c: CmdRef) {
        match c {
            CmdRef::Builtin(i) => {
                let f = self.commands[i].run;
                f(self, ctx);
            }
            CmdRef::Custom(i) => self.run_custom(i),
        }
    }

    pub(crate) fn run_id(&mut self, ctx: &egui::Context, id: &str) {
        if let Some(i) = self.commands.iter().position(|c| c.id == id) {
            self.run(ctx, CmdRef::Builtin(i));
        }
    }

    pub(crate) fn start_job(&mut self, spec: JobSpec) {
        self.queue_job(spec, None);
    }

    /// A job that's part of undo or redo entry `id`: its steps go to that
    /// entry, and it says `done` when it ends.
    pub(crate) fn start_undo_job(&mut self, spec: JobSpec, id: u64, done: String) {
        self.queue_job(spec, Some((id, done)));
    }

    fn queue_job(&mut self, spec: JobSpec, undoing: Option<(u64, String)>) {
        if self.job.is_some() {
            self.queue.push_back((spec, undoing));
        } else {
            self.job = Some(Self::begin(spec, undoing));
        }
    }

    fn begin(spec: JobSpec, undoing: Option<(u64, String)>) -> fs_ops::JobHandle {
        let mut h = fs_ops::start(spec);
        if let Some((id, done)) = undoing {
            h.undoing = Some(id);
            h.done_label = done;
        }
        h
    }

    pub(crate) fn resolve_input_path(&self, text: &str) -> PathBuf {
        let p = expand_tilde(text.trim());
        if p.is_absolute() {
            p
        } else {
            self.panes[self.active].real_dir().join(p)
        }
    }

    pub(crate) fn store_pane_state(&mut self) {
        self.state.left_path = Some(self.panes[0].real_dir());
        self.state.right_path = Some(self.panes[1].real_dir());
        self.state.left_sort = self.panes[0].sort;
        self.state.left_ascending = self.panes[0].ascending;
        self.state.right_sort = self.panes[1].sort;
        self.state.right_ascending = self.panes[1].ascending;
        self.state.left_then = self.panes[0].then;
        self.state.right_then = self.panes[1].then;
    }

    /// Moves the custom commands an older version kept in the settings file
    /// into files of their own, then reads the commands' folder.
    pub(crate) fn take_in_old_commands(&mut self) {
        let old = std::mem::take(&mut self.settings.custom_commands);
        let mut failed = Vec::new();
        if !old.is_empty() {
            match crate::command_files::move_in(&crate::command_files::dir(), &old) {
                // Saved without them now (they're in the files), listed as they were.
                Ok(names) => {
                    let order = &mut self.settings.custom_command_order;
                    for n in names {
                        if !order.contains(&n) {
                            order.push(n);
                        }
                    }
                    self.dirty = true;
                }
                Err(e) => {
                    self.set_status(tr!("custom-not-moved", error = e), true);
                    self.settings.custom_commands = old.clone();
                    failed = old;
                }
            }
        }
        self.custom_commands.reload(&self.settings.custom_command_order, &self.settings.user_menus);
        // Ones that couldn't be moved still work from the settings meanwhile.
        self.custom_commands.list.extend(failed);
    }

    /// Commands' files added, changed or removed (copied in, edited, another
    /// window): read again, at most once a second.
    fn notice_command_files(&mut self) {
        if self.custom_checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.custom_checked = Instant::now();
        if self.custom_commands.changed_on_disk() {
            self.custom_commands.reload(&self.settings.custom_command_order, &self.settings.user_menus);
            self.rebuild_bindings();
        }
    }

    /// Writes the custom commands as edited (see command_files.rs).
    pub(crate) fn save_custom_commands(&mut self, list: &[crate::settings::CustomCommand], menus: &[String]) -> bool {
        let r = self.custom_commands.save(list, menus);
        self.settings.custom_command_order = self.custom_commands.order();
        self.settings.user_menus = self.custom_commands.menus.clone();
        self.rebuild_bindings();
        self.dirty = true;
        match r {
            Ok(()) => true,
            Err(e) => {
                self.set_status(tr!("custom-edit-not-saved", error = e), true);
                false
            }
        }
    }

    fn save_if_dirty(&mut self) {
        if self.dirty && self.last_save.elapsed() > Duration::from_secs(2) {
            if let Err(e) = self.save_files() {
                self.set_status(e, true);
            }
            self.dirty = false;
            self.last_save = Instant::now();
        }
    }

    /// Writes the settings and the state, each only if it has changed, keeping
    /// what other windows changed meanwhile (see shared_file.rs).
    pub(crate) fn save_files(&mut self) -> Result<(), String> {
        self.store_pane_state();
        let mut err = None;
        match self.files.0.save(&self.settings) {
            Ok(Some(merged)) => {
                self.settings = merged;
                self.settings_merged = true;
            }
            Ok(None) => {}
            Err(e) => err = Some(tr!("settings-not-saved", error = e)),
        }
        match self.files.1.save(&self.state) {
            Ok(Some(merged)) => self.state = merged,
            Ok(None) => {}
            Err(e) => err = err.or(Some(tr!("couldnt-save-settings", error = e))),
        }
        err.map_or(Ok(()), Err)
    }

    /// Finished copies, size calculations and folders changed on disk.
    fn poll_background(&mut self) {
        if let Some(job) = &mut self.job {
            if job.poll() {
                let (errors, cancelled) = job.finished.take().unwrap_or_default();
                let label = std::mem::take(&mut job.done_label);
                let moved = std::mem::take(&mut job.moved);
                let (sources, copied) = (std::mem::take(&mut job.sources), std::mem::take(&mut job.copied));
                let steps = std::mem::take(&mut job.steps);
                match job.undoing {
                    Some(id) => self.add_undo_steps(id, steps),
                    None => self.remember_undo(crate::undo::Undo::Steps { what: label.clone(), steps }),
                }
                self.job = None;
                // Its part files are all renamed or removed by now.
                fs_ops::clear_journal();
                self.stack_forget_moved(moved);
                self.stack_put_down(&sources, &copied);
                if cancelled {
                    self.set_status(tr!("cancelled"), true);
                } else if errors.is_empty() {
                    self.set_status(label, false);
                } else {
                    self.set_status(tr!("job-with-problems", job = &label, count = errors.len()), true);
                    if self.modal.is_none() {
                        self.modal = Some(Modal::Message {
                            title: tr!("job-problems-title"),
                            text: errors.join("\n"),
                        });
                    }
                }
                if matches!(self.modal, Some(Modal::Conflict(_))) {
                    self.modal = None; // the job ended (e.g. cancelled) while asking
                }
                self.reload_all();
                if let Some((next, undoing)) = self.queue.pop_front() {
                    self.job = Some(Self::begin(next, undoing));
                }
            }
        }
        // A job asks about a file that's already there. (If another dialog is open,
        // the question waits until it closes; the job waits too.)
        if let (Some(job), None) = (&mut self.job, &self.modal) {
            if let Some(q) = job.conflict.take() {
                self.modal = Some(Modal::Conflict(crate::dialogs::ConflictDialog::new(q)));
            }
        }
        #[cfg(target_os = "linux")]
        if let Some((dest, rx)) = &self.paste_rx {
            if let Ok(clip) = rx.try_recv() {
                let dest = dest.clone();
                self.paste_rx = None;
                match clip {
                    Some(c) => self.paste_into(Clip { paths: c.paths, cut: c.cut }, &dest),
                    None => self.set_status(tr!("clipboard-empty"), true),
                }
            }
        }
        if let Some(report) = self.checksum.as_ref().and_then(|(rx, _)| rx.try_recv().ok()) {
            self.checksum = None;
            self.status = None;
            if self.modal.is_none() {
                self.modal = Some(Modal::Message { title: report.title, text: report.text });
            }
        }
        if let Some(found) = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.update_rx = None;
            self.state.newest_release = found.as_ref().map(|r| r.version.clone());
            self.update = found;
            self.dirty = true;
        }
        if let Some(r) = self.mount_job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            if let Some(job) = self.mount_job.take() {
                self.mount_done(job, r);
            }
        }
        self.custom_finished();
        for i in 0..2 {
            self.panes[i].git.poll();
            match self.panes[i].poll_loading() {
                Some(Ok(true)) => self.after_move(i, Ok(())),
                Some(Ok(false)) | None => {}
                Some(Err(e)) => self.set_status(e, true),
            }
        }
        if self.last_check.elapsed() > Duration::from_millis(1000) {
            self.last_check = Instant::now();
            for i in 0..2 {
                if let Some((dir, _)) = self.panes[i].watch_disk().filter(|(_, w)| *w > DEAD_CONNECTION) {
                    self.leave_dead_connection(i, &dir);
                }
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        // Ctrl+V seen on the Wayland keyboard (egui misses it when the clipboard
        // holds files but no text). Taken every frame so none is left for later.
        #[cfg(target_os = "linux")]
        let native_paste = self.native_drag.as_ref().is_some_and(|nd| nd.paste_pressed());
        #[cfg(not(target_os = "linux"))]
        let native_paste = false;
        // Tab, kept from egui's focus handling (see `raw_input_hook`).
        let held = std::mem::take(&mut self.held_keys);
        if !held.is_empty() {
            ctx.input_mut(|i| {
                for (k, e) in held.into_iter().enumerate() {
                    i.events.insert(k, e);
                }
            });
        }
        let editing = self.panes.iter().any(|p| p.editing_path.is_some());
        if self.modal.is_some() || editing {
            return;
        }
        // Keep keyboard focus off buttons so arrows, Space and Tab drive the panes.
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        // The mouse's back / forward buttons go up / down the folder tree.
        let (mouse_back, mouse_fwd) = ctx.input(|i| {
            (i.pointer.button_pressed(egui::PointerButton::Extra1), i.pointer.button_pressed(egui::PointerButton::Extra2))
        });
        if mouse_back {
            self.actions.push(Action::RunId("go_up"));
        }
        if mouse_fwd {
            self.actions.push(Action::RunId("enter_folder"));
        }
        let (events, mods_now) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let mut searching = !self.quick.is_empty() && self.quick_at.elapsed() < Duration::from_millis(QUICK_SEARCH_MS);
        // Keys can arrive in bursts (fast typing, a slow frame): handle them in order,
        // and once a dialog opens, leave the rest of the burst for the dialog.
        let mut consumed = 0;
        let mut skip_text = false;
        while consumed < events.len() {
            let ev = events[consumed].clone();
            consumed += 1;
            match ev {
                // Ctrl, Shift and Alt pressed on their own (egui reports those too).
                Event::Key { key, .. } if Shortcut::is_modifier(key) => {}
                Event::Key { key, pressed: true, modifiers, .. } if self.stack_view.focused => {
                    skip_text = true;
                    let shortcut = Shortcut::from_event(key, modifiers);
                    let bound = self.binding(shortcut);
                    if let Some(a) = self.stack_view.key(&mut self.state.stack, key, modifiers, self.active, self.settings.stacked_panes) {
                        self.stack_action(a);
                    } else if let Some(cmd) = bound {
                        // What works on the stack's items, and the window-wide commands.
                        let id = match cmd {
                            CmdRef::Builtin(i) => self.commands[i].id,
                            CmdRef::Custom(_) => "",
                        };
                        if matches!(cmd, CmdRef::Custom(_)) || crate::stack::WORKS_HERE.contains(&id) {
                            if id == "switch_pane" {
                                self.stack_view.focused = false;
                            } else {
                                // Go to opens a folder in the pane: the keyboard goes along.
                                if id == "go_to" {
                                    self.stack_view.focused = false;
                                }
                                self.run(ctx, cmd);
                            }
                        }
                    }
                    if self.modal.is_some() {
                        break;
                    }
                }
                Event::Key { key, pressed: true, modifiers, .. } => {
                    skip_text = false;
                    let plain = !modifiers.command && !modifiers.ctrl && !modifiers.alt;
                    if plain && !modifiers.shift && self.filter_key(key) {
                        continue;
                    }
                    // While typing a name to jump to, Space is part of the name, not "select".
                    if plain && searching && key == Key::Space {
                        continue;
                    }
                    // While typing a name to jump to, ↓ / ↑ go to the next or previous
                    // name that matches, and the search goes on.
                    if plain && !modifiers.shift && searching && matches!(key, Key::ArrowDown | Key::ArrowUp) {
                        let q = self.quick.clone();
                        self.panes[self.active].quick_step(&q, if key == Key::ArrowDown { 1 } else { -1 });
                        self.quick_at = Instant::now();
                        continue;
                    }
                    if plain && self.move_key(key, modifiers.shift) {
                        self.quick.clear();
                        searching = false;
                        continue;
                    }
                    // While typing a name to jump to, Backspace takes a letter off it
                    // (rather than going up a folder).
                    if plain && !modifiers.shift && searching && key == Key::Backspace {
                        self.quick.pop();
                        self.quick_at = Instant::now();
                        if self.quick.is_empty() {
                            searching = false;
                            self.status = None;
                        } else {
                            let q = self.quick.clone();
                            self.panes[self.active].quick_find(&q);
                        }
                        continue;
                    }
                    // While typing a name to jump to, "+" and "-" are part of the name.
                    if plain && searching && matches!(key, Key::Plus | Key::Minus) {
                        continue;
                    }
                    if let Some(cmd) = self.binding(Shortcut::from_event(key, modifiers)) {
                        self.quick.clear();
                        searching = false;
                        self.run(ctx, cmd);
                        // The key's own character (like "+") isn't a name search.
                        skip_text = true;
                        if self.modal.is_some() || self.panes.iter().any(|p| p.editing_path.is_some()) {
                            if matches!(events.get(consumed), Some(Event::Text(_))) {
                                consumed += 1;
                            }
                            break;
                        }
                    }
                }
                // egui reports Ctrl+C / X / V as these rather than as keys.
                Event::Copy => self.run_id(ctx, "clip_copy"),
                Event::Cut => self.run_id(ctx, "clip_cut"),
                Event::Paste(_) => self.run_id(ctx, "clip_paste"),
                Event::Text(t) => {
                    // Typing a name jumps in a pane, not in the stack.
                    if std::mem::take(&mut skip_text) || self.stack_view.focused {
                        continue;
                    }
                    // Some systems send invisible codes with Alt and similar keys: those aren't a name search.
                    let space_in_name = searching && t == " ";
                    if mods_now.command || mods_now.ctrl || mods_now.alt || (t.trim().is_empty() && !space_in_name) || t.chars().any(char::is_control) {
                        continue;
                    }
                    let pane = &mut self.panes[self.active];
                    if pane.filtering {
                        let text = format!("{}{t}", pane.filter);
                        pane.set_filter(&text);
                        continue;
                    }
                    // Numpad * inverts the selection, like Double Commander.
                    if t == "*" && !searching {
                        self.panes[self.active].invert_selection();
                        continue;
                    }
                    if self.quick_at.elapsed() > Duration::from_millis(QUICK_SEARCH_MS) {
                        self.quick.clear();
                    }
                    self.quick.push_str(&t);
                    self.quick_at = Instant::now();
                    searching = true;
                    let q = self.quick.clone();
                    if !self.panes[self.active].quick_find(&q) {
                        self.set_status(tr!("quick-no-match", text = &q), true);
                    }
                }
                _ => {}
            }
        }
        if native_paste && self.modal.is_none() {
            self.run_id(ctx, "clip_paste");
        }
        // Don't let scroll areas or buttons react to the keys handled here.
        ctx.input_mut(|i| {
            let rest = i.events.split_off(consumed.min(i.events.len()));
            i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)));
            i.events.extend(rest);
        });
    }

    /// Keys that edit the Ctrl+S filter: Backspace takes a letter off, Esc clears it,
    /// Enter stops typing into it (and goes on to open as usual). "+" and "-" are
    /// part of the text while typing. Returns true when the key was used up.
    fn filter_key(&mut self, key: Key) -> bool {
        let pane = &mut self.panes[self.active];
        match key {
            Key::Escape if pane.filtering || !pane.filter.is_empty() => {
                pane.filtering = false;
                pane.set_filter("");
                true
            }
            Key::Backspace if pane.filtering => {
                let mut text = pane.filter.clone();
                text.pop();
                pane.set_filter(&text);
                true
            }
            Key::Enter if pane.filtering => {
                pane.filtering = false;
                false
            }
            Key::Plus | Key::Minus => pane.filtering,
            _ => false,
        }
    }

    /// Cursor movement and selection keys. Returns true when the key was used.
    fn move_key(&mut self, key: Key, shift: bool) -> bool {
        let quick_empty = self.quick.is_empty();
        let pane = &mut self.panes[self.active];
        let n = pane.entries.len() as isize;
        let page = ((pane.view_height / theme::row_height(self.settings.font_size)) as isize - 1).max(1);
        match key {
            Key::ArrowUp => pane.move_cursor(-1, shift),
            Key::ArrowDown => pane.move_cursor(1, shift),
            Key::PageUp => pane.move_cursor(-page, shift),
            Key::PageDown => pane.move_cursor(page, shift),
            Key::Home => pane.move_cursor(-n, shift),
            Key::End => pane.move_cursor(n, shift),
            Key::Space | Key::Insert if !shift => {
                let c = pane.cursor;
                pane.toggle_selected(c);
                pane.move_cursor(1, false);
            }
            // A slow read (a big flat view, a sleepy network drive) can be given up.
            Key::Escape if !shift && pane.stop_loading() => {}
            Key::Escape if !shift && pane.stop_counting() => {}
            Key::Escape if !shift => {
                if quick_empty {
                    pane.selected.clear();
                }
            }
            _ => return false,
        }
        true
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Activate(i) => {
                self.stack_view.focused = false;
                if self.active != i {
                    self.active = i;
                    self.quick.clear();
                }
            }
            Action::Run(c) => {
                // From the palette or the key bar: a command that works on a pane
                // takes the keyboard back there first.
                if let CmdRef::Builtin(i) = c {
                    if self.stack_view.focused && !crate::stack::WORKS_HERE.contains(&self.commands[i].id) {
                        self.stack_view.focused = false;
                    }
                }
                self.run(ctx, c);
            }
            Action::RunId(id) => self.run_id(ctx, id),
            Action::Navigate(i, p) => {
                self.stack_view.focused = false;
                self.active = i;
                self.navigate(i, &p);
            }
            Action::Drop { from, to, paths, dest, mv } => self.drop_files(from, to, paths, dest, mv),
        }
    }

    /// Keeps what was changed in a viewer (volume, wrapping, strip, minimap)
    /// for the next one.
    fn keep_lister_settings(&mut self, volume: f32, l: &crate::lister::Lister) {
        if let Some(s) = l.strip.as_ref().filter(|s| s.delay != self.settings.slideshow_secs) {
            self.settings.slideshow_secs = s.delay;
            self.dirty = true;
        }
        if let Some(p) = l.playlist.as_ref().filter(|p| p.mode != self.settings.play_mode) {
            self.settings.play_mode = p.mode;
            self.dirty = true;
        }
        let (wrap, strip, map) = (l.wrap, l.show_strip, l.show_map);
        if volume != self.state.volume || wrap != self.settings.lister_wrap || strip != self.settings.lister_strip || map != self.settings.lister_map {
            self.state.volume = volume;
            self.settings.lister_wrap = wrap;
            self.settings.lister_strip = strip;
            self.settings.lister_map = map;
            self.dirty = true;
        }
    }

    /// Each detached viewer in its window, drawn along with Duopane's own.
    fn detached_frames(&mut self, ctx: &egui::Context) {
        for d in std::mem::take(&mut self.detached) {
            let title = format!("{} – Duopane", d.lister.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let mut builder = egui::ViewportBuilder::default().with_title(title).with_app_id("duopane").with_inner_size([1000.0, 720.0]).with_min_inner_size([400.0, 300.0]);
            if let Some(icon) = crate::icon() {
                builder = builder.with_icon(icon);
            }
            let mut d = d;
            let (action, closed) = ctx.show_viewport_immediate(d.viewport, builder, |ui, _| {
                let action = d.lister.ui(ui, &mut d.volume);
                ui.ctx().request_repaint_after(Duration::from_millis(500));
                (action, ui.ctx().input(|i| i.viewport().close_requested()))
            });
            self.keep_lister_settings(self.state.volume, &d.lister);
            if closed || action == crate::lister::ListerAction::Close {
                continue;
            }
            if action == crate::lister::ListerAction::CopyFile {
                self.clip_paths(ctx, vec![d.lister.path.clone()], false);
            } else if action != crate::lister::ListerAction::None {
                ctx.forget_all_images();
            }
            if let Some((path, mode)) = App::detached_next(&mut d, &action) {
                let Detached { viewport, lister, folder, volume } = d;
                let lister = self.new_lister(&path, mode, Some(lister), folder.as_ref());
                d = Detached { viewport, lister, folder, volume };
            }
            self.detached.push(d);
        }
    }

    fn lister_frame(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        let Some(mut l) = self.lister.take() else { return };
        let mut volume = self.state.volume;
        let action = l.ui(root, &mut volume);
        self.keep_lister_settings(volume, &l);
        self.lister = Some(l);
        if !matches!(action, crate::lister::ListerAction::None | crate::lister::ListerAction::CopyFile) {
            // Pictures in Markdown and web pages stay in egui's cache until
            // forgotten, which adds up over a long session.
            root.ctx().forget_all_images();
        }
        match action {
            crate::lister::ListerAction::None => {}
            crate::lister::ListerAction::Close => self.lister = None,
            crate::lister::ListerAction::Next | crate::lister::ListerAction::Prev | crate::lister::ListerAction::Show(_) | crate::lister::ListerAction::Track(_) => self.lister_go(&action),
            crate::lister::ListerAction::Detach => self.detach_lister(),
            crate::lister::ListerAction::CopyFile => {
                if let Some(path) = self.lister.as_ref().map(|l| l.path.clone()) {
                    self.clip_paths(ctx, vec![path], false);
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    /// A file drag that starts in a pane is handed to the desktop straight away,
    /// so the compositor decides where it's dropped: on another app (even one
    /// overlapping ours) or back on a pane (which `raw_input_hook` passes on).
    fn hand_drag_to_desktop(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "linux")]
        {
            let Some(nd) = &self.native_drag else { return };
            if self.native_dragging || !nd.can_start() {
                return;
            }
            let Some(p) = egui::DragAndDrop::payload::<crate::ui::DragPayload>(ctx) else { return };
            // Files inside an archive aren't real files yet: those drags stay in the window.
            if self.panes.get(p.from).is_none_or(|pane| pane.archive.is_none()) && nd.start(&p.paths) {
                self.native_dragging = true;
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = ctx;
    }

    /// Ctrl+Q: shows details of what the cursor is on in the other pane (or stops).
    pub(crate) fn toggle_quick_view(&mut self) {
        self.quick_view = match self.quick_view {
            Some(_) => None,
            None => Some(crate::quickview::QuickView::new(self.other())),
        };
    }

    /// Keeps Quick View on the cursor of the pane it watches. Moving into the pane
    /// it covers (Tab, a click) closes it.
    fn follow_quick_view(&mut self, ctx: &egui::Context) {
        use crate::quickview::Target;
        let Some(qv) = &mut self.quick_view else { return };
        if qv.slot == self.active {
            self.quick_view = None;
            return;
        }
        let pane = &self.panes[1 - qv.slot];
        let target = pane.cursor_entry().map(|e| match &pane.archive {
            Some(a) => Target::InArchive { archive: a.file.clone(), entry: e.clone() },
            None => Target::Disk { path: e.path.clone(), up: e.is_up() },
        });
        qv.follow(target, ctx);
    }

    /// Files dropped onto the window from another app go to the pane they were
    /// dropped on (or the active pane when the position isn't known).
    /// Only some systems deliver these; see the README.
    fn files_dropped_in(&mut self, ctx: &egui::Context) {
        let (paths, pos) = ctx.input(|i| {
            (i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect::<Vec<_>>(), i.pointer.hover_pos())
        });
        if paths.is_empty() || self.modal.is_some() {
            return;
        }
        let to = pos.and_then(|p| self.pane_at(p)).unwrap_or(self.active);
        let dest = self.panes[to].path.clone();
        self.actions.push(Action::Drop { from: None, to, paths, dest, mv: false });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        if let Some(l) = &self.lister {
            let name = l.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let title = tr!("window-title-lister", name = &name);
            if title != self.title {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
                self.title = title;
            }
            return;
        }
        let p = &self.panes[self.active].path;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
        let title = format!("{name} - Duopane");
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// A viewer in a window of its own (the Detach button).
pub(crate) struct Detached {
    pub viewport: egui::ViewportId,
    pub lister: crate::lister::Lister,
    /// The folder and its files as they were when it was detached.
    pub folder: Option<(std::path::PathBuf, Vec<std::path::PathBuf>)>,
    /// Its own volume, so music in one window and a video in another can each
    /// be set (and don't change what the next viewer starts at).
    pub volume: f32,
}

impl eframe::App for App {
    /// Runs while the window still exists: the Wayland thread has to finish (and
    /// its objects go) before winit closes the connection they use.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(target_os = "linux")]
        if let Some(mut nd) = self.native_drag.take() {
            nd.shutdown();
        }
    }

    /// While the desktop runs a drag, the window gets no pointer events; the
    /// drag's own events are turned into them here, so egui sees the drag move
    /// over the panes and be dropped (or end elsewhere) as if it were its own.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        #[cfg(debug_assertions)]
        if let Some(script) = &mut self.script {
            script.feed(ctx, raw);
            if script.done() {
                self.script = None;
            }
        }
        // DUOPANE_KEYS=1: print the keys as they arrive, to find out where one
        // goes missing (a desktop shortcut, the keyboard layout, egui).
        if std::env::var_os("DUOPANE_KEYS").is_some() {
            for e in &raw.events {
                if matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) | Event::ModifiersChanged(_)) {
                    eprintln!("{e:?}");
                }
            }
        }
        // In the main window, Tab switches panes. egui would also move its keyboard
        // focus to the first button on screen (F2 Rename) and flash a frame round
        // it, so Tab is held back from egui here and handed to `handle_keys`.
        let main_window = self.modal.is_none() && self.lister.is_none() && self.panes.iter().all(|p| p.editing_path.is_none());
        if main_window {
            let (tabs, rest) = std::mem::take(&mut raw.events).into_iter().partition(|e| matches!(e, Event::Key { key: Key::Tab, .. }));
            raw.events = rest;
            self.held_keys = tabs;
            // The wheel scrolls the lists by whole rows, `wheel_rows` a notch
            // (touchpads, a row for each row's height moved), so rows always start at the top
            // and the two panes' rows stay in line. With Ctrl+Shift, both
            // lists together; taken out before egui, which would zoom on Ctrl+wheel.
            let row = theme::row_height(self.settings.font_size);
            let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
            let linked = now < self.linked_until;
            let pointer = ctx.input(|i| i.pointer.hover_pos());
            let over = pointer.and_then(|p| (0..2).find(|&i| self.panes[i].list_rect.is_some_and(|r| r.contains(p))));
            let (mut both, mut one) = (false, None);
            let mut rows = self.wheel_rows;
            let per_notch = self.settings.wheel_rows.clamp(1, 50) as f32;
            raw.events.retain(|e| match e {
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let together = linked || (modifiers.ctrl && modifiers.shift);
                    let (Some(i), false) = (over, modifiers.any()) else {
                        if !together {
                            return true;
                        }
                        both = true;
                        rows -= wheel_rows(*unit, *delta, row, per_notch, self.panes[self.active].view_height);
                        return false;
                    };
                    if together {
                        both = true;
                    } else {
                        one = Some(i);
                    }
                    rows -= wheel_rows(*unit, *delta, row, per_notch, self.panes[i].view_height);
                    false
                }
                _ => true,
            });
            let whole = rows.trunc();
            self.wheel_rows = rows - whole;
            if whole != 0.0 {
                if both {
                    for p in &mut self.panes {
                        p.scroll_rows(whole, row);
                    }
                    self.line_up_rows(row);
                    self.linked_until = now + 0.5;
                } else if let Some(i) = one {
                    self.panes[i].scroll_rows(whole, row);
                }
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(nd) = &self.native_drag {
            // Raw input no longer carries the held keys: last frame's, plus any change since.
            let mut mods = ctx.input(|i| i.modifiers);
            for e in &raw.events {
                if let Event::ModifiersChanged(m) = e {
                    mods = *m;
                }
            }
            nd.set_move(mods.shift);
            let events = nd.events();
            drag_events_to_input(events, raw, mods, ctx.zoom_factor(), &mut self.native_dragging, &mut self.foreign_hover);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (ctx, raw);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        // Pictures in the viewer are scaled to what the graphics card can hold.
        crate::lister_load::set_max_texture_side(ctx.input(|i| i.max_texture_side));
        self.poll_background();
        // Set again as each list is drawn (a pane showing Quick view has none).
        for p in &mut self.panes {
            p.list_rect = None;
        }
        // Just after scrolling both panes, rows that drifted apart (egui still
        // easing out an earlier wheel turn) are lined up again.
        let now = ctx.input(|i| i.time);
        if now < self.linked_until + 0.3 {
            self.line_up_rows(theme::row_height(self.settings.font_size));
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        #[cfg(target_os = "linux")]
        self.requests_from_other_apps(ctx);
        self.detached_frames(ctx);
        if self.lister.is_some() {
            self.lister_frame(root);
            self.update_title(ctx);
            self.notice_command_files();
            self.save_if_dirty();
            self.apply_merged_settings(ctx);
            return;
        }
        self.handle_keys(ctx);
        self.files_dropped_in(ctx);
        self.follow_quick_view(ctx);
        self.bottom_bar(root);
        self.stack_ui(root);
        self.panes_ui(root);
        self.modal_ui(ctx);
        self.hand_drag_to_desktop(ctx);
        for a in std::mem::take(&mut self.actions) {
            self.apply(ctx, a);
        }
        self.update_title(ctx);
        self.notice_command_files();
        self.save_if_dirty();
        self.apply_merged_settings(ctx);
        let busy = self.job.is_some()
            || self.panes.iter().any(Pane::is_loading)
            || self.panes.iter().any(Pane::counting_folders)
            || self.panes.iter().any(|p| p.git.asking())
            || !self.custom_runs.is_empty()
            || self.quick_view.as_ref().is_some_and(|q| q.busy());
        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 1000 }));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // Files unpacked from archives for viewing are only needed while we run.
        if let Some(t) = crate::actions::temp_area_made() {
            let _ = std::fs::remove_dir_all(t);
        }
        let _ = self.save_files();
    }
}

/// A file dropped in from another app, as egui takes it.
#[derive(Debug)]
struct DroppedPath(PathBuf);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Turns the desktop's drag events into egui input (see `App::raw_input_hook`).
/// `dragging`: one of our drags is in the desktop's hands; `hover`: files from
/// another app are over the window.
#[cfg(target_os = "linux")]
pub(crate) fn drag_events_to_input(
    events: Vec<crate::native_drag::DragEvent>,
    raw: &mut egui::RawInput,
    mods: egui::Modifiers,
    zoom: f32,
    dragging: &mut bool,
    hover: &mut bool,
) {
    use crate::native_drag::DragEvent;
    let to_points = |x: f64, y: f64| egui::pos2(x as f32, y as f32) / zoom;
    let release = |pos| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: mods };
    for e in events {
        match e {
            DragEvent::Motion { x, y, ours } => {
                raw.events.push(Event::PointerMoved(to_points(x, y)));
                *hover = !ours;
            }
            DragEvent::Leave => {
                raw.events.push(Event::PointerGone);
                *hover = false;
            }
            DragEvent::DropOurs { x, y } => {
                let pos = to_points(x, y);
                raw.events.push(Event::PointerMoved(pos));
                raw.events.push(release(pos));
                *dragging = false;
            }
            DragEvent::DropFiles { paths, x, y } => {
                raw.events.push(Event::PointerMoved(to_points(x, y)));
                raw.dropped_files.extend(paths.into_iter().map(|p| std::sync::Arc::new(DroppedPath(p)) as egui::DroppedFileHandle));
                *hover = false;
            }
            // Dropped in another app or cancelled: end egui's side of the drag,
            // released far away so no pane takes it.
            DragEvent::Ended if *dragging => {
                raw.events.push(Event::PointerGone);
                raw.events.push(release(egui::pos2(-10_000.0, -10_000.0)));
                *dragging = false;
            }
            DragEvent::Ended => {}
        }
    }
    if *hover {
        raw.hovered_files.push(egui::HoveredFile::default());
    }
}

/// Sets up dragging into other apps, when on Wayland (and not turned off with
/// `DUOPANE_NO_NATIVE_DRAG=1`).
#[cfg(target_os = "linux")]
fn native_drag(cc: &eframe::CreationContext<'_>) -> Option<crate::native_drag::NativeDrag> {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    if std::env::var_os("DUOPANE_NO_NATIVE_DRAG").is_some_and(|v| v != "0") {
        return None;
    }
    let display = cc.display_handle().ok()?.as_raw();
    let window = cc.window_handle().ok()?.as_raw();
    crate::native_drag::NativeDrag::new(display, window, cc.egui_ctx.clone())
}

/// How long a network folder may keep us waiting before the pane leaves it.
const DEAD_CONNECTION: Duration = Duration::from_secs(8);

// ----- small utilities -----------------------------------------------------

pub fn subdirs(p: &Path, include_hidden: bool) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(p) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| include_hidden || !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .take(2000)
        .collect();
    v.sort();
    v
}

pub fn tilde(p: &Path) -> String {
    if let Some(h) = dirs::home_dir() {
        if let Ok(rest) = p.strip_prefix(&h) {
            return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
        }
    }
    p.display().to_string()
}

pub fn expand_tilde(s: &str) -> PathBuf {
    if s == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    }
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

pub fn describe(paths: &[PathBuf]) -> String {
    if paths.len() == 1 {
        let name = paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        format!("\"{name}\"")
    } else {
        tr!("count-items", count = paths.len())
    }
}


/// How many rows a wheel event scrolls: `per_notch` for each notch.
fn wheel_rows(unit: egui::MouseWheelUnit, delta: egui::Vec2, row: f32, per_notch: f32, page: f32) -> f32 {
    // Some systems turn Shift+wheel into sideways scrolling.
    let d = if delta.y != 0.0 { delta.y } else { delta.x };
    match unit {
        egui::MouseWheelUnit::Line => d * per_notch,
        egui::MouseWheelUnit::Point => d / row,
        egui::MouseWheelUnit::Page => (d * page / row).trunc(),
    }
}
