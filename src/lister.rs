//! The Lister (F3): a full-window viewer for text, code, documents, pictures,
//! PDFs, music and video, in the spirit of Total/Double Commander's lister.
//!
//! Keys: Esc/Q/F3 close, N/P next/previous file, 1 preview, 2 text, 3 hex ·
//! W wrap, Ctrl+F find (Enter / F3 next, Shift+Enter / Shift+F3 previous), +/-/0 zoom, PgUp/PgDn pages ·
//! Space play/pause, Left/Right seek, Up/Down volume (media).
//! Text: the mouse selects (Ctrl+C copies, Ctrl+A all), M shows/hides the minimap.
//! PDF: Up/Down scroll and run on into the next / previous page; Shift+Left/Right
//! scroll sideways. Zoomed pictures: the arrows, PgUp/PgDn, Home/End move round.

use crate::lister_load::{self, Loaded, Mode, TextDoc};
use crate::media::{fmt_time, Player};
use crate::pane::human_size;
use crate::theme;
use eframe::egui::{self, pos2, text::LayoutJob, vec2, Align2, Color32, ColorImage, FontId, Key, Modifiers, Rect, Sense, TextFormat, TextureHandle, TextureOptions, Vec2};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[derive(PartialEq, Eq, Debug)]
pub enum ListerAction {
    None,
    Close,
    Next,
    Prev,
    /// A picture clicked in the strip: its place in `Strip::pictures`.
    Show(usize),
    /// The Detach button: into a window of its own.
    Detach,
    /// A song to play from the playlist (clicked, or the next when one ends):
    /// its place in `Playlist::tracks`.
    Track(usize),
    /// Ctrl+C on a picture, song, video or PDF: the file goes on the clipboard.
    CopyFile,
}

enum Content {
    Loading(Receiver<Loaded>),
    Text(TextDoc),
    /// Markdown shown as a formatted page; `base` makes relative picture links work.
    /// `html`: made from a web page (`text` is then the Markdown made from it).
    Markdown { text: String, cache: Box<egui_commonmark::CommonMarkCache>, base: String, html: bool },
    Hex(Vec<u8>, bool),
    Image { tex: TextureHandle, orig: [u32; 2] },
    Pdf(PdfView),
    Media(Box<MediaView>),
    Error(String),
}

struct PdfView {
    pages: usize,
    page: usize,
    tex: Option<(usize, TextureHandle)>,
    pending: Option<(usize, Receiver<Result<ColorImage, String>>)>,
    error: Option<String>,
    /// Ctrl+F: the words on the pages, read the first time something is looked for.
    words: PdfWords,
    /// What was found, for which text, and the one shown.
    hits: Vec<crate::pdf_find::Hit>,
    hits_for: String,
    hit: Option<usize>,
    /// Scroll the hit into view once its page is drawn.
    show_hit: bool,
}

enum PdfWords {
    NotRead,
    Reading(Receiver<Option<Vec<crate::pdf_find::Page>>>),
    Read(Vec<crate::pdf_find::Page>),
    Unreadable,
}

struct MediaView {
    player: Player,
    tex: Option<TextureHandle>,
    cover: Option<TextureHandle>,
    cover_rx: Option<Receiver<ColorImage>>,
}

#[derive(Default)]
struct Find {
    query: String,
    /// Text: the match shown, as (line, column in characters).
    hit: Option<(usize, usize)>,
    message: String,
    focus: bool,
    /// Text: every match of `hits_for`, in order, and which of them is shown.
    hits: Vec<(usize, usize)>,
    hits_for: String,
    index: Option<usize>,
}

/// Wrapped text, worked out for one width: (columns, rows), where each row is
/// (line number, first character, end character) within that line.
type WrapRows = (usize, Vec<(usize, usize, usize)>);

pub struct Lister {
    pub path: PathBuf,
    /// What its widgets' ids are made from, different for each viewer in a
    /// window of its own, so two viewers never share scrolling or a search.
    pub uid: egui::Id,
    /// In a window of its own (no Detach button there).
    pub detached: bool,
    name: String,
    size: u64,
    pub mode: Mode,
    pub wrap: bool,
    dark: bool,
    content: Content,
    find: Option<Find>,
    /// From Find files: mark this text from this line once the file is loaded.
    found: Option<(usize, String)>,
    /// Pictures/PDF: None = fit to window, otherwise a scale factor.
    zoom: Option<f32>,
    /// Text: scroll here on the next frame.
    want_offset: Option<f32>,
    offset: f32,
    /// Text: how far it scrolls, as drawn last frame (End goes here).
    max_offset: f32,
    view_h: f32,
    wrap_rows: Option<WrapRows>,
    /// Text: how many characters fit across the window, so the minimap draws
    /// the text at the same proportions, wrapped or not.
    text_cols: usize,
    /// Text: (wrapped, columns) that `wrap_rows` was made for.
    laid_out: (bool, usize),
    /// Text: (line, first character) of the row at the top, as drawn last.
    top: (usize, usize),
    /// The scale used when fitting to the window (zooming starts from here).
    fit: f32,
    /// Pictures/PDF: where the view is scrolled to, for the arrow keys.
    scroll: Scroll,
    plugins: Vec<crate::settings::ListerPlugin>,
    /// Pictures: the others in the folder, along the top.
    pub strip: Option<crate::thumbs::Strip>,
    /// Whether the strip shows (T).
    pub show_strip: bool,
    /// Music: the other songs in the folder, beside the player.
    pub playlist: Option<crate::playlist::Playlist>,
    /// Text: the minimap down the right-hand side (M).
    pub show_map: bool,
    /// Text: the selection, from where the mouse went down to where it is now,
    /// as (line, character) in the file, so it outlives scrolling and wrapping.
    sel: Option<((usize, usize), (usize, usize))>,
    /// The mouse button is down, dragging out `sel`.
    selecting: bool,
    /// Text: the rows drawn last frame, to find the character under the mouse.
    drawn: Vec<DrawnRow>,
}

/// One row of text as drawn: which part of which line, and where.
struct DrawnRow {
    line: usize,
    /// Its first character within the line.
    a: usize,
    rect: Rect,
    /// Where the text starts (after the line number).
    text_at: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
}

/// The scroll position of a zoomed picture or a PDF page, as drawn last frame,
/// and where the keys want it next.
#[derive(Default)]
struct Scroll {
    offset: Vec2,
    /// How far it can scroll (content minus what fits in the window).
    max: Vec2,
    /// The size of the visible part.
    view: Vec2,
    /// Scroll here on the next frame (clamped by egui, so huge means "the end").
    want: Option<Vec2>,
    /// The scale a picture was drawn at last frame (0 before the first), to
    /// notice a zoom and keep the right spot in place.
    scale: f32,
}

impl Scroll {
    fn at_top(&self) -> bool {
        self.offset.y <= 0.5
    }

    fn at_bottom(&self) -> bool {
        self.offset.y >= self.max.y - 0.5
    }

    /// Moves by `d`, from wherever a move already asked for this frame would land.
    fn by(&mut self, d: Vec2) {
        let from = self.want.unwrap_or(self.offset);
        self.want = Some((from + d).clamp(Vec2::ZERO, self.max.max(Vec2::ZERO)));
    }

    /// One arrow-key step, and one screenful.
    fn step(&self) -> Vec2 {
        (self.view * 0.15).max(Vec2::splat(40.0))
    }

    fn screen(&self) -> Vec2 {
        self.view * 0.9
    }

    /// Takes the wanted position into a scroll area, and keeps what it reports.
    fn show<R>(&mut self, area: egui::ScrollArea, ui: &mut egui::Ui, apply: bool, add: impl FnOnce(&mut egui::Ui) -> R) {
        let area = match self.want.filter(|_| apply) {
            Some(w) => {
                self.want = None;
                area.scroll_offset(w)
            }
            None => area,
        };
        let out = area.show(ui, add);
        self.offset = out.state.clamped_offset();
        self.view = out.inner_rect.size();
        self.max = (out.content_size - out.inner_rect.size()).max(Vec2::ZERO);
    }
}

impl Lister {
    pub fn open(path: &Path, mode: Mode, wrap: bool, plugins: Vec<crate::settings::ListerPlugin>) -> Lister {
        let dark = !theme::c().light;
        let (tx, rx) = mpsc::channel();
        let p = path.to_path_buf();
        let plug = plugins.clone();
        std::thread::spawn(move || {
            let _ = tx.send(lister_load::load(&p, mode, dark, &plug));
        });
        Lister {
            path: path.to_path_buf(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            mode,
            wrap,
            dark,
            content: Content::Loading(rx),
            find: None,
            found: None,
            zoom: None,
            want_offset: Some(0.0),
            offset: 0.0,
            max_offset: 0.0,
            view_h: 400.0,
            wrap_rows: None,
            text_cols: 80,
            laid_out: (false, 0),
            top: (0, 0),
            fit: 1.0,
            scroll: Scroll::default(),
            plugins,
            strip: None,
            show_strip: true,
            playlist: None,
            uid: egui::Id::unique("lister"),
            detached: false,
            show_map: true,
            sel: None,
            selecting: false,
            drawn: Vec::new(),
        }
    }

    /// Into a window of its own, as `uid`: scrolled where it was.
    pub fn detach(&mut self, uid: egui::Id) {
        self.uid = uid;
        self.detached = true;
        self.want_offset = Some(self.offset);
        self.scroll.want = Some(self.scroll.offset);
    }

    fn reopen(&mut self, mode: Mode) {
        let (strip, show, map, playlist) = (self.strip.take(), self.show_strip, self.show_map, self.playlist.take());
        let (uid, detached) = (self.uid, self.detached);
        *self = Lister::open(&self.path.clone(), mode, self.wrap, self.plugins.clone());
        self.uid = uid;
        self.detached = detached;
        self.strip = strip;
        self.playlist = playlist;
        self.show_strip = show;
        self.show_map = map;
    }

    /// Draws the lister; returns what the app should do next.
    pub fn ui(&mut self, root: &mut egui::Ui, volume: &mut f32) -> ListerAction {
        let ctx = &root.ctx().clone();
        self.poll(ctx, *volume);
        if self.dark == theme::c().light {
            // Colour scheme switched between light and dark: re-colour the code.
            let mode = self.mode;
            self.reopen(mode);
        }
        let action = self.keys(ctx, volume);
        if action != ListerAction::None {
            return action;
        }
        if let Content::Pdf(pdf) = &mut self.content {
            if let PdfWords::Reading(rx) = &pdf.words {
                match rx.try_recv() {
                    Ok(words) => {
                        pdf.words = words.map_or(PdfWords::Unreadable, PdfWords::Read);
                        self.pdf_find_step(false);
                    }
                    Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                    Err(mpsc::TryRecvError::Disconnected) => pdf.words = PdfWords::Unreadable,
                }
            }
        }
        let th = theme::c();
        let mut action = ListerAction::None;

        egui::Panel::top(self.uid.with("top"))
            .frame(egui::Frame::default().fill(th.header).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(format!("{}  Esc", tr!("close"))).clicked() {
                            action = ListerAction::Close;
                        }
                        if !self.detached && ui.button(format!("{}  D", tr!("lister-detach"))).on_hover_text(tr!("lister-detach-tip")).clicked() {
                            action = ListerAction::Detach;
                        }
                        if ui.button(format!("{}  O", tr!("lister-open-in-app"))).on_hover_text(tr!("lister-open-in-app-tip")).clicked() {
                            let _ = open::that_detached(&self.path);
                        }
                        if matches!(self.content, Content::Text(_) | Content::Pdf(_) | Content::Markdown { .. }) && ui.button(format!("{}  Ctrl+F", tr!("lister-find"))).clicked() {
                            self.open_find();
                        }
                        if matches!(self.content, Content::Text(_)) {
                            ui.checkbox(&mut self.show_map, format!("{}  M", tr!("lister-map")));
                            let mut w = self.wrap;
                            if ui.checkbox(&mut w, format!("{}  W", tr!("lister-wrap"))).changed() {
                                self.wrap = w;
                                self.wrap_rows = None;
                            }
                        }
                        if matches!(self.content, Content::Image { .. } | Content::Pdf(_)) {
                            if ui.button(format!("{}  0", tr!("lister-fit"))).clicked() {
                                self.zoom = None;
                            }
                            if ui.button("+").clicked() {
                                self.zoom_by(1.25);
                            }
                            if ui.button("−").clicked() {
                                self.zoom_by(0.8);
                            }
                        }
                        ui.separator();
                        for (m, label) in [(Mode::Hex, format!("{}  3", tr!("lister-hex"))), (Mode::Text, format!("{}  2", tr!("lister-text"))), (Mode::Auto, format!("{}  1", tr!("lister-preview")))] {
                            if ui.selectable_label(self.mode == m, label).clicked() && self.mode != m {
                                self.reopen(m);
                            }
                        }
                        ui.separator();
                        // Whatever room is left goes to the file name (shortened in the
                        // middle, keeping its extension) and then the details.
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let room = ui.available_width();
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            let (shown, cut) = crate::ui::fit_name(ui, &self.name, "", false, (room * 0.65).max(60.0), &font);
                            // The name is a handle: drag it into another app.
                            let r = ui.add(egui::Label::new(egui::RichText::new(shown).strong()).truncate().sense(Sense::drag())).on_hover_cursor(egui::CursorIcon::Grab);
                            drag_out(ui, &r, &self.path);
                            if cut {
                                r.on_hover_text(&self.name);
                            }
                            ui.add(egui::Label::new(egui::RichText::new(self.describe()).color(th.dim).small()).truncate());
                        });
                    });
                });
            });

        if let Some(strip) = self.strip.as_mut().filter(|s| self.show_strip && s.pictures.len() > 1) {
            egui::Panel::top(self.uid.with("strip"))
                .frame(egui::Frame::default().fill(th.bg).inner_margin(egui::Margin::symmetric(10, 6)))
                .show(root, |ui| {
                    if let Some(i) = strip.ui(ui, drag_out) {
                        if i != strip.current {
                            action = ListerAction::Show(i);
                        }
                    }
                });
        }

        egui::Panel::bottom(self.uid.with("bottom"))
            .frame(egui::Frame::default().fill(th.bg).inner_margin(egui::Margin::symmetric(10, 4)))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    if let Some(f) = &mut self.find {
                        ui.label(tr!("lister-find-label"));
                        let r = ui.add(egui::TextEdit::singleline(&mut f.query).id(self.uid.with("find")).desired_width(240.0));
                        if f.focus {
                            r.request_focus();
                            f.focus = false;
                        }
                        // Enter ends the edit (with or without Shift), and steps on from there.
                        let go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let back = ui.input(|i| i.modifiers.shift);
                        ui.label(egui::RichText::new(&f.message).color(th.text).small());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(tr!("lister-find-keys")).color(th.dim).small());
                        });
                        if go {
                            self.find_step(back);
                            ctx.memory_mut(|m| m.request_focus(self.uid.with("find")));
                        }
                    } else {
                        let hint = match &self.content {
                            Content::Media(_) => tr!("lister-keys-media"),
                            Content::Pdf(_) => tr!("lister-keys-pdf"),
                            Content::Image { .. } => tr!("lister-keys-picture"),
                            Content::Markdown { .. } => tr!("lister-keys-markdown"),
                            _ => tr!("lister-keys-text"),
                        };
                        ui.label(egui::RichText::new(hint).color(th.dim).small());
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(th.pane).inner_margin(0.0))
            .show(root, |ui| match &mut self.content {
                Content::Loading(_) => {
                    ui.centered_and_justified(|ui| ui.label(egui::RichText::new(tr!("lister-loading")).color(th.dim)));
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                Content::Error(e) => {
                    ui.centered_and_justified(|ui| ui.label(egui::RichText::new(e.as_str()).color(th.error)));
                }
                Content::Text(_) | Content::Hex(..) => self.text_ui(ui),
                Content::Markdown { .. } => self.markdown_ui(ui),
                Content::Image { tex, .. } => image_ui(ui, tex, &mut self.zoom, &mut self.fit, &mut self.scroll, &self.path),
                Content::Pdf(pdf) => pdf_ui(ui, ctx, pdf, &self.path, &mut self.zoom, &mut self.fit, &mut self.scroll),
                Content::Media(m) => {
                    let list = self.playlist.as_mut().filter(|p| p.tracks.len() > 1 && !m.player.video);
                    let (v, track) = media_ui(ui, ctx, m, *volume, list);
                    if let Some(v) = v {
                        *volume = v;
                    }
                    if let Some(i) = track {
                        action = ListerAction::Track(i);
                    }
                }
            });
        action
    }

    fn describe(&self) -> String {
        let size = human_size(self.size);
        match &self.content {
            Content::Loading(_) => size,
            Content::Error(_) => size,
            Content::Markdown { html: true, .. } => tr!("lister-about-html", size = &size),
            Content::Markdown { text, .. } => tr!("lister-about-markdown", lines = text.lines().count(), size = &size),
            Content::Text(d) => {
                // A folder's own size means nothing here; the tree ends with the real total.
                let mut s = if d.kind == tr!("lister-kind-folder") {
                    tr!("lister-about-folder", kind = &d.kind, lines = d.lines.len())
                } else {
                    tr!("lister-about-text", kind = &d.kind, lines = d.lines.len(), size = &size)
                };
                if !d.note.is_empty() {
                    s.push_str(", ");
                    s.push_str(&d.note);
                }
                s
            }
            Content::Hex(_, cut) => format!("{}, {size}{}", tr!("lister-hex"), if *cut { format!(", {}", tr!("lister-first-16-mb")) } else { String::new() }),
            Content::Image { orig, .. } => {
                let z = self.zoom.map(|z| format!(", {:.0}%", z * 100.0)).unwrap_or_default();
                format!("{}, {}×{}, {size}{z}", tr!("lister-picture"), orig[0], orig[1])
            }
            Content::Pdf(p) => tr!("lister-about-pdf", page = p.page, pages = p.pages, size = &size),
            Content::Media(m) => {
                let kind = if m.player.video { tr!("qv-video") } else { tr!("qv-audio") };
                let len = m.player.duration().map(|d| format!(", {}", fmt_time(d))).unwrap_or_default();
                format!("{kind}{len}, {size}, {}", m.player.info.summary)
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context, volume: f32) {
        if let Content::Loading(rx) = &self.content {
            let Ok(loaded) = rx.try_recv() else { return };
            self.content = match loaded {
                Loaded::Text(d) => Content::Text(d),
                Loaded::Markdown { text, html } => {
                    let dir = self.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                    Content::Markdown { text, cache: Box::default(), base: format!("file://{dir}/"), html }
                }
                Loaded::Hex(b, cut) => Content::Hex(b, cut),
                Loaded::Error(e) => Content::Error(e),
                Loaded::Image(img, orig) => {
                    Content::Image { tex: ctx.load_texture("lister-image", img, TextureOptions::LINEAR), orig }
                }
                Loaded::Pdf { pages } => Content::Pdf(PdfView {
                    pages,
                    page: 1,
                    tex: None,
                    pending: None,
                    error: None,
                    words: PdfWords::NotRead,
                    hits: Vec::new(),
                    hits_for: String::new(),
                    hit: None,
                    show_hit: false,
                }),
                Loaded::Media { video } => {
                    let player = Player::new(&self.path, video, volume);
                    if !player.usable() {
                        Content::Error(player.error.clone().unwrap_or_else(|| tr!("lister-cant-play")))
                    } else {
                        let cover_rx = (!video && player.info.has_cover).then(|| {
                            let (tx, rx) = mpsc::channel();
                            let p = self.path.clone();
                            std::thread::spawn(move || {
                                if let Some(png) = crate::media::cover_art(&p) {
                                    if let Ok(img) = image::load_from_memory(&png) {
                                        let img = img.thumbnail(800, 800).to_rgba8();
                                        let size = [img.width() as usize, img.height() as usize];
                                        let _ = tx.send(ColorImage::from_rgba_unmultiplied(size, img.as_raw()));
                                    }
                                }
                            });
                            rx
                        });
                        Content::Media(Box::new(MediaView { player, tex: None, cover: None, cover_rx }))
                    }
                }
            };
            self.want_offset = Some(0.0);
            if let Some((line, text)) = self.found.take() {
                self.find = Some(Find { query: text, ..Default::default() });
                self.text_find(Some((line, 0)), false);
            }
        }
    }

    fn zoom_by(&mut self, f: f32) {
        let base = self.zoom.unwrap_or(self.fit);
        self.zoom = Some((base * f).clamp(0.05, 16.0));
    }

    fn open_find(&mut self) {
        match &mut self.find {
            Some(f) => f.focus = true,
            None => self.find = Some(Find { focus: true, ..Default::default() }),
        }
    }

    fn keys(&mut self, ctx: &egui::Context, volume: &mut f32) -> ListerAction {
        let typing = ctx.egui_wants_keyboard_input();
        // Keep focus off buttons so Space and Enter stay lister keys.
        if !typing {
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
        }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.find.is_some() {
                self.find = None;
                return ListerAction::None;
            }
            return ListerAction::Close;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if matches!(self.content, Content::Text(_) | Content::Pdf(_) | Content::Markdown { .. }) {
                self.open_find();
            }
            return ListerAction::None;
        }
        if typing {
            return ListerAction::None;
        }
        if pressed(Key::D) && !self.detached {
            return ListerAction::Detach;
        }
        if pressed(Key::O) {
            let _ = open::that_detached(&self.path);
        }
        // egui-winit turns Ctrl+C into a Copy event rather than a key.
        let copy = ctx.input_mut(|i| {
            let ev = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            i.consume_key(Modifiers::COMMAND, Key::C) || ev
        });
        // Markdown has egui's own text selection, which copies by itself.
        if copy && matches!(self.content, Content::Image { .. } | Content::Media(_) | Content::Pdf(_) | Content::Hex(..)) {
            return ListerAction::CopyFile;
        }
        if let Content::Text(doc) = &self.content {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
                let last = doc.lines.len().saturating_sub(1);
                self.sel = Some(((0, 0), (last, doc.lines.get(last).map_or(0, |l| l.chars().count()))));
            }
            if copy {
                match self.sel.map(|s| selected_text(&doc.lines, s)).filter(|t| !t.is_empty()) {
                    Some(text) => ctx.copy_text(text),
                    // Nothing selected: the file itself, as elsewhere.
                    None => return ListerAction::CopyFile,
                }
            }
            if pressed(Key::M) {
                self.show_map = !self.show_map;
            }
        }
        let finding = self.find.as_ref().is_some_and(|f| !f.query.is_empty());
        if finding && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F3)) {
            self.find_step(true);
            return ListerAction::None;
        }
        if pressed(Key::F3) {
            if finding {
                self.find_step(false);
                return ListerAction::None;
            }
            return ListerAction::Close;
        }
        if pressed(Key::Q) {
            return ListerAction::Close;
        }
        if pressed(Key::N) {
            return ListerAction::Next;
        }
        if pressed(Key::P) {
            return ListerAction::Prev;
        }
        for (k, m) in [(Key::Num1, Mode::Auto), (Key::Num2, Mode::Text), (Key::Num3, Mode::Hex)] {
            if pressed(k) && self.mode != m {
                self.reopen(m);
                return ListerAction::None;
            }
        }
        if pressed(Key::W) {
            self.wrap = !self.wrap;
            self.wrap_rows = None;
        }
        if pressed(Key::T) && self.strip.is_some() {
            self.show_strip = !self.show_strip;
        }
        let zoomable = matches!(self.content, Content::Image { .. } | Content::Pdf(_));
        if zoomable {
            if pressed(Key::Plus) || pressed(Key::Equals) {
                self.zoom_by(1.25);
            }
            if pressed(Key::Minus) {
                self.zoom_by(0.8);
            }
            if pressed(Key::Num0) {
                self.zoom = None;
            }
        }
        match &mut self.content {
            Content::Media(m) => {
                if pressed(Key::Space) {
                    m.player.toggle();
                }
                let p = m.player.position();
                if pressed(Key::ArrowLeft) {
                    m.player.seek(p - 5.0);
                }
                if pressed(Key::ArrowRight) {
                    m.player.seek(p + 5.0);
                }
                if pressed(Key::ArrowUp) {
                    *volume = (*volume + 0.1).min(1.0);
                    m.player.set_volume(*volume);
                }
                if pressed(Key::ArrowDown) {
                    *volume = (*volume - 0.1).max(0.0);
                    m.player.set_volume(*volume);
                }
            }
            Content::Pdf(pdf) => {
                let s = &mut self.scroll;
                let page = pdf.page;
                // ↑ / ↓ scroll within the page and run on into the next or previous one,
                // so a document reads straight through with one key.
                if pressed(Key::ArrowDown) {
                    if s.at_bottom() && pdf.page < pdf.pages {
                        pdf.page += 1;
                    } else {
                        s.by(vec2(0.0, s.step().y));
                    }
                }
                if pressed(Key::ArrowUp) {
                    if s.at_top() && pdf.page > 1 {
                        pdf.page -= 1;
                        s.want = Some(vec2(s.offset.x, f32::MAX)); // its bottom
                    } else {
                        s.by(vec2(0.0, -s.step().y));
                    }
                }
                // Shift+← / → scroll sideways when zoomed in wider than the window.
                if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::ArrowRight)) {
                    s.by(vec2(s.step().x, 0.0));
                }
                if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::ArrowLeft)) {
                    s.by(vec2(-s.step().x, 0.0));
                }
                if (pressed(Key::PageDown) || pressed(Key::ArrowRight) || pressed(Key::Space)) && pdf.page < pdf.pages {
                    pdf.page += 1;
                }
                if (pressed(Key::PageUp) || pressed(Key::ArrowLeft)) && pdf.page > 1 {
                    pdf.page -= 1;
                }
                if pressed(Key::Home) {
                    pdf.page = 1;
                }
                if pressed(Key::End) {
                    pdf.page = pdf.pages;
                }
                // A new page starts at its top (unless ↑ asked for its bottom).
                if pdf.page != page && s.want.is_none_or(|w| w.y != f32::MAX) {
                    s.want = Some(vec2(s.offset.x, 0.0));
                }
            }
            // A zoomed picture: the arrows move around it, PgUp/PgDn a screenful.
            Content::Image { .. } if self.zoom.is_some() => {
                let s = &mut self.scroll;
                let (step, screen) = (s.step(), s.screen());
                for (key, d) in [
                    (Key::ArrowDown, vec2(0.0, step.y)),
                    (Key::ArrowUp, vec2(0.0, -step.y)),
                    (Key::ArrowRight, vec2(step.x, 0.0)),
                    (Key::ArrowLeft, vec2(-step.x, 0.0)),
                    (Key::PageDown, vec2(0.0, screen.y)),
                    (Key::PageUp, vec2(0.0, -screen.y)),
                ] {
                    if pressed(key) {
                        s.by(d);
                    }
                }
                if pressed(Key::Home) {
                    s.want = Some(Vec2::ZERO);
                }
                if pressed(Key::End) {
                    s.want = Some(vec2(s.offset.x, f32::MAX));
                }
            }
            Content::Text(_) | Content::Hex(..) | Content::Markdown { .. } => {
                let row = 18.0;
                let page = (self.view_h - row).max(row);
                let mut target = None;
                if pressed(Key::ArrowDown) {
                    target = Some(self.offset + row * 3.0);
                }
                if pressed(Key::ArrowUp) {
                    target = Some(self.offset - row * 3.0);
                }
                if pressed(Key::PageDown) || pressed(Key::Space) {
                    target = Some(self.offset + page);
                }
                if pressed(Key::PageUp) {
                    target = Some(self.offset - page);
                }
                if pressed(Key::Home) {
                    target = Some(0.0);
                }
                // Not f32::MAX: egui works out the rows to draw from the offset
                // before clamping it, and that overflows.
                if pressed(Key::End) {
                    target = Some(self.max_offset);
                }
                if let Some(t) = target {
                    self.want_offset = Some(t.clamp(0.0, self.max_offset.max(0.0)));
                }
            }
            _ => {}
        }
        ListerAction::None
    }

    /// Opens with `text` found and marked, starting at `line` (from 0).
    pub fn show_found(&mut self, line: usize, text: String) {
        self.found = Some((line, text));
    }

    /// The next match (or with `back`, the previous one), going round at the ends.
    fn find_step(&mut self, back: bool) {
        match self.content {
            Content::Pdf(_) => self.pdf_find_step(back),
            Content::Markdown { .. } => self.markdown_find_step(back),
            _ => self.text_find(None, back),
        }
    }

    #[cfg(test)]
    fn find_next(&mut self) {
        self.find_step(false)
    }

    /// Markdown and web pages: egui_commonmark finds and marks the text in what
    /// it shows (not in links or markup), and scrolls to it.
    fn markdown_find_step(&mut self, back: bool) {
        let (Some(f), Content::Markdown { text, cache, .. }) = (&mut self.find, &mut self.content) else { return };
        let id = self.uid.with("markdown");
        if *cache.search_query_mut(&id) != f.query {
            // A new text: the nearest match from where the page is scrolled to.
            *cache.search_query_mut(&id) = f.query.clone();
            cache.update_search_matches(&id, text);
        } else {
            cache.go_to_match(&id, if back { -1 } else { 1 });
        }
        cache.search_cache_mut(&id).scroll_to_active_search_match();
        let count = cache.search_ranges(&id).len();
        f.message = match cache.active_match(&id) {
            Some(n) if count > 0 => tr!("lister-hit", n = n + 1, count = count),
            _ => tr!("lister-not-found"),
        };
    }

    /// The next place in the PDF with the text looked for, from the page shown.
    fn pdf_find_step(&mut self, back: bool) {
        let (Some(f), Content::Pdf(pdf)) = (&mut self.find, &mut self.content) else { return };
        let q = f.query.trim().to_lowercase();
        if q.is_empty() {
            return;
        }
        let pages = match &pdf.words {
            PdfWords::Read(p) => p,
            PdfWords::Reading(_) => return,
            PdfWords::Unreadable => {
                f.message = tr!("lister-not-found");
                return;
            }
            PdfWords::NotRead => {
                // Read in the background; `ui` comes back here once it's done.
                let (tx, rx) = mpsc::channel();
                let p = self.path.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::pdf_find::read(&p));
                });
                pdf.words = PdfWords::Reading(rx);
                f.message = tr!("lister-searching");
                return;
            }
        };
        if pdf.hits_for != q {
            pdf.hits = crate::pdf_find::find(pages, &q);
            pdf.hits_for = q;
            pdf.hit = None;
        }
        if pdf.hits.is_empty() {
            f.message = tr!("lister-not-found");
            return;
        }
        let n = pdf.hits.len();
        let next = match pdf.hit {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None if back => pdf.hits.iter().rposition(|h| h.0 <= pdf.page).unwrap_or(n - 1),
            None => pdf.hits.iter().position(|h| h.0 >= pdf.page).unwrap_or(0),
        };
        pdf.hit = Some(next);
        pdf.page = pdf.hits[next].0;
        pdf.show_hit = true;
        f.message = tr!("lister-pdf-hit", n = next + 1, count = n, page = pdf.page);
    }

    /// Text: steps to the next or previous match. A new text to look for starts
    /// from `from` (or the top of what's shown) instead.
    fn text_find(&mut self, from: Option<(usize, usize)>, back: bool) {
        let top = self.top_line();
        let (Some(f), Content::Text(doc)) = (&mut self.find, &self.content) else { return };
        let q = f.query.to_lowercase();
        if q.is_empty() {
            return;
        }
        if f.hits_for != q {
            f.hits = find_all(&doc.lines, &q);
            f.hits_for = q;
            f.index = None;
        }
        let n = f.hits.len();
        if n == 0 {
            f.hit = None;
            f.index = None;
            f.message = tr!("lister-not-found");
            return;
        }
        let i = match (f.index, from) {
            (Some(i), None) if back => (i + n - 1) % n,
            (Some(i), None) => (i + 1) % n,
            (_, from) => {
                let at = from.unwrap_or((top, 0));
                if back {
                    f.hits.iter().rposition(|&h| h < at).unwrap_or(n - 1)
                } else {
                    f.hits.iter().position(|&h| h >= at).unwrap_or(0)
                }
            }
        };
        let (l, col) = f.hits[i];
        f.index = Some(i);
        f.hit = Some((l, col));
        f.message = tr!("lister-text-hit", n = i + 1, count = n, line = l + 1);
        let row = self.row_of(l, col);
        self.want_offset = Some((row as f32 * self.row_h_guess() - self.view_h / 3.0).max(0.0));
    }

    /// The line at the top of the text as shown.
    fn top_line(&self) -> usize {
        let row = (self.offset / self.row_h_guess()).round() as usize;
        match &self.wrap_rows {
            Some((_, rows)) if self.wrap => rows.get(row).map_or(0, |r| r.0),
            _ => row,
        }
    }

    fn row_h_guess(&self) -> f32 {
        // text_ui's row height, with egui's spacing between rows (without it,
        // a jump far down the file lands short of the line).
        LAST_ROW_H.with(|r| r.get())
    }

    fn row_of(&self, line: usize, col: usize) -> usize {
        row_for(self.wrap_rows.as_ref().filter(|_| self.wrap).map(|(_, r)| r.as_slice()), line, col)
    }

    /// Markdown as a readable page, centred, at most about 900 points wide.
    fn markdown_ui(&mut self, ui: &mut egui::Ui) {
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(o) = self.want_offset.take() {
            area = area.vertical_scroll_offset(o);
        }
        let scrolled_by_keys = self.want_offset.is_some();
        let Content::Markdown { text, cache, base, .. } = &mut self.content else { return };
        let id = self.uid.with("markdown");
        let out = area.show(ui, |ui| {
            let w = ui.available_width();
            let col = w.min(900.0);
            ui.horizontal(|ui| {
                ui.add_space(((w - col) / 2.0).max(0.0) + 20.0);
                ui.vertical(|ui| {
                    ui.set_max_width(col - 40.0);
                    ui.add_space(16.0);
                    egui_commonmark::CommonMarkViewer::new()
                        .default_implicit_uri_scheme(base.as_str())
                        .max_image_width(Some((col - 40.0) as usize))
                        .search_match_color(theme::c().selected.gamma_multiply(0.35))
                        .search_active_match_color(theme::c().accent.gamma_multiply(0.6))
                        .show_with_id(id, ui, cache, text);
                    ui.add_space(32.0);
                });
            });
        });
        let wheel = ui.input(|i| i.smooth_scroll_delta != Vec2::ZERO);
        cache.sync_active_match(&id, wheel || scrolled_by_keys);
        self.offset = out.state.clamped_offset().y;
        self.view_h = out.inner_rect.height();
        self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
    }

    fn text_ui(&mut self, ui: &mut egui::Ui) {
        let th = theme::c();
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let row_h = ui.ctx().fonts_mut(|f| f.row_height(&font)) + 2.0;
        let row_full = row_h + ui.spacing().item_spacing.y;
        LAST_ROW_H.with(|r| r.set(row_full));
        let char_w = ui.ctx().fonts_mut(|f| f.glyph_width(&font, 'M')).max(1.0);
        let hit = self.find.as_ref().and_then(|f| f.hit.map(|h| (h, f.query.chars().count())));
        let full = ui.available_rect_before_wrap();
        let mut map_w = 0.0;
        let mut gutter = 0.0;
        if let Content::Text(doc) = &self.content {
            let digits = doc.lines.len().max(1).to_string().len();
            gutter = (digits as f32 + 1.0) * char_w + 12.0;
            let cols_in = |w: f32| (((w - gutter - 24.0) / char_w) as usize).max(10);
            // The minimap takes a strip on the right: about a point per character
            // of the text, so a narrow window gives the text the room back.
            if self.show_map {
                map_w = (cols_in(full.width() - MAP_W) as f32 + 10.0).clamp(MAP_MIN_W, MAP_W);
            }
            let cols = cols_in(full.width() - map_w);
            self.text_cols = cols;
            let layout = (self.wrap, cols);
            if layout != self.laid_out {
                // Wrapped differently (a new width, or wrap switched): keep the
                // line at the top where it is, rather than the scroll distance.
                let first = self.laid_out.1 == 0;
                self.laid_out = layout;
                self.wrap_rows = self.wrap.then(|| (cols, wrap_lines(&doc.lines, cols)));
                let rows = self.wrap_rows.as_ref().map(|(_, r)| r.as_slice());
                if let Some((line, col)) = self.find.as_ref().and_then(|f| f.hit).filter(|_| first) {
                    // Opened at a place found: the jump there was worked out before wrapping.
                    self.want_offset = Some((row_for(rows, line, col) as f32 * row_full - self.view_h / 3.0).max(0.0));
                } else if self.want_offset.is_none() {
                    let row = row_for(rows, self.top.0, self.top.1);
                    self.want_offset = Some(row as f32 * row_full);
                }
            }
        }
        let text_rect = full.with_max_x(full.right() - map_w);
        let avail_w = text_rect.width();

        let mut area = egui::ScrollArea::new([!self.wrap, true]).auto_shrink([false, false]);
        if let Some(o) = self.want_offset.take() {
            area = area.vertical_scroll_offset(o);
        }
        let mut drawn = Vec::new();
        // A press on the text this frame, and whether it was a double or triple click.
        let mut press: Option<u8> = None;
        let sel = self.sel.map(|(a, b)| if a <= b { (a, b) } else { (b, a) });
        let outer = ui;
        let mut text_ui = outer.new_child(egui::UiBuilder::new().max_rect(text_rect));
        let ui = &mut text_ui;
        // The lister sets the offset itself (re-wrapping, finding, End); egui's
        // spring at the ends would take it back when the new rows are longer
        // than the old ones were.
        ui.spacing_mut().scroll.kinetic.rubber_band = false;
        let out = match &self.content {
            Content::Hex(bytes, _) => {
                let rows = bytes.len().div_ceil(16);
                area.show_rows(ui, row_h, rows, |ui, range| {
                    for r in range {
                        let chunk = &bytes[r * 16..(r * 16 + 16).min(bytes.len())];
                        let mut s = format!("{:08x}  ", r * 16);
                        for i in 0..16 {
                            match chunk.get(i) {
                                Some(b) => s.push_str(&format!("{b:02x} ")),
                                None => s.push_str("   "),
                            }
                            if i == 7 {
                                s.push(' ');
                            }
                        }
                        s.push(' ');
                        s.extend(chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '·' }));
                        let (rect, _) = ui.allocate_exact_size(vec2(char_w * 80.0, row_h), Sense::hover());
                        ui.painter().text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, s, font.clone(), th.text);
                    }
                })
            }
            Content::Text(doc) => {
                let n_rows = if self.wrap { self.wrap_rows.as_ref().map_or(0, |(_, r)| r.len()) } else { doc.lines.len() };
                let wrap_rows = if self.wrap { self.wrap_rows.as_ref().map(|(_, r)| r) } else { None };
                let pressed = ui.input(|i| i.pointer.primary_pressed());
                area.show_rows(ui, row_h, n_rows, |ui, range| {
                    for r in range {
                        let (line, a, b) = match wrap_rows {
                            Some(rows) => rows[r],
                            None => (r, 0, usize::MAX),
                        };
                        let picked = sel.and_then(|(s, e)| {
                            (s.0..=e.0).contains(&line).then_some((if line == s.0 { s.1 } else { 0 }, if line == e.0 { e.1 } else { usize::MAX }))
                        });
                        let job = line_job(doc, line, a, b, &font, th.text, hit, picked);
                        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
                        let w = gutter + galley.size().x + 16.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(w.max(avail_w), row_h), Sense::click_and_drag());
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                            if pressed {
                                press = Some(1);
                            }
                        }
                        if resp.double_clicked() {
                            press = Some(2);
                        }
                        if resp.triple_clicked() {
                            press = Some(3);
                        }
                        if hit.is_some_and(|((l, _), _)| l == line) {
                            ui.painter().rect_filled(rect, 0.0, th.accent.gamma_multiply(0.15));
                        }
                        if a == 0 {
                            ui.painter().text(
                                pos2(rect.left() + gutter - 12.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                (line + 1).to_string(),
                                font.clone(),
                                th.dim.gamma_multiply(0.7),
                            );
                        }
                        let text_at = pos2(rect.left() + gutter, rect.top() + 1.0);
                        // A selection running on past the end of this line: a little
                        // block for its line break, so empty lines show as picked too.
                        let line_end = b >= doc.lines[line].chars().count();
                        if picked.is_some_and(|(_, to)| to == usize::MAX) && line_end {
                            let x = text_at.x + galley.size().x;
                            ui.painter().rect_filled(Rect::from_min_size(pos2(x, rect.top()), vec2(char_w * 0.6, row_h)), 0.0, sel_color());
                        }
                        drawn.push(DrawnRow { line, a, rect, text_at, galley: galley.clone() });
                        ui.painter().galley(text_at, galley, th.text);
                    }
                })
            }
            _ => return,
        };
        self.offset = out.state.clamped_offset().y;
        self.view_h = out.inner_rect.height();
        self.max_offset = (out.content_size.y - out.inner_rect.height()).max(0.0);
        let inner = out.inner_rect;
        drawn.retain(|d| d.rect.intersects(inner));
        // The row mostly in view at the top, to hold on to when re-wrapping.
        if let Some(d) = drawn.iter().find(|d| d.rect.center().y >= inner.top()) {
            self.top = (d.line, d.a);
        }
        self.drawn = drawn;
        self.mouse_select(ui, press, inner);
        if map_w > 0.0 {
            let map = Rect::from_min_max(pos2(text_rect.right(), full.top()), full.max);
            self.map_ui(outer, map, row_full);
        }
    }

    /// Selecting with the mouse: press and drag, Shift+click to extend, double
    /// click for a word and triple for the line. Dragging past the top or bottom
    /// scrolls.
    fn mouse_select(&mut self, ui: &egui::Ui, press: Option<u8>, inner: Rect) {
        let Content::Text(doc) = &self.content else { return };
        let (pos, down, shift) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down(), i.modifiers.shift));
        let Some(pos) = pos else { return };
        let Some(at) = self.char_at(pos) else { return };
        match press {
            Some(1) => {
                self.sel = match self.sel {
                    Some((anchor, _)) if shift => Some((anchor, at)),
                    _ => Some((at, at)),
                };
                self.selecting = true;
            }
            Some(2) => {
                let (a, b) = word_at(&doc.lines[at.0], at.1);
                self.sel = Some(((at.0, a), (at.0, b)));
                self.selecting = false;
            }
            Some(_) => {
                let next = (at.0 + 1).min(doc.lines.len());
                // The whole line with its line break, as editors do; the last one has none.
                self.sel = Some(if next < doc.lines.len() { ((at.0, 0), (next, 0)) } else { ((at.0, 0), (at.0, doc.lines[at.0].chars().count())) });
                self.selecting = false;
            }
            None if self.selecting && down => {
                if let Some(s) = &mut self.sel {
                    s.1 = at;
                }
                let past = if pos.y < inner.top() { pos.y - inner.top() } else { (pos.y - inner.bottom()).max(0.0) };
                if past != 0.0 {
                    self.want_offset = Some((self.offset + past * 0.5).clamp(0.0, self.max_offset));
                    ui.ctx().request_repaint();
                }
            }
            None => self.selecting = false,
        }
    }

    /// The (line, character) under a point, from the rows drawn last; above or
    /// below them, the nearest row.
    fn char_at(&self, pos: egui::Pos2) -> Option<(usize, usize)> {
        let row = self.drawn.iter().find(|d| pos.y < d.rect.bottom()).or(self.drawn.last())?;
        let y = row.galley.size().y / 2.0;
        let c = row.galley.cursor_from_pos(vec2(pos.x - row.text_at.x, y));
        Some((row.line, row.a + c.index.0))
    }

    /// The minimap: each row a sliver of coloured blocks, two points high with a
    /// gap, so the shape of the text shows (squeezing a long file in whole only
    /// makes a blur). A file longer than the strip scrolls along with the text,
    /// in proportion. The part on screen is boxed, and the places found are
    /// ticked along the edge for the whole file. Clicking jumps there, dragging
    /// the box scrolls, and so does the wheel over it.
    fn map_ui(&mut self, ui: &mut egui::Ui, rect: Rect, row_h: f32) {
        let Content::Text(doc) = &self.content else { return };
        let th = theme::c();
        let wrap_rows = self.wrap_rows.as_ref().filter(|_| self.wrap).map(|(_, r)| r.as_slice());
        let n = wrap_rows.map_or(doc.lines.len(), |r| r.len()).max(1);
        let h = rect.height();
        let total = n as f32 * MAP_ROW;
        let scroll = if total > h && self.max_offset > 0.0 { self.offset / self.max_offset * (total - h) } else { 0.0 };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, th.bg);
        let inner_w = rect.width() - 10.0;
        let char_px = (inner_w / self.text_cols.max(1) as f32).min(1.0);
        let max_chars = (inner_w / char_px) as usize;
        let first = (scroll / MAP_ROW) as usize;
        let last = (((scroll + h) / MAP_ROW).ceil() as usize + 1).min(n);
        for r in first..last {
            let (line, a, b) = wrap_rows.map_or((r, 0, usize::MAX), |rows| rows[r]);
            let Some(text) = doc.lines.get(line) else { break };
            let y = rect.top() + r as f32 * MAP_ROW - scroll;
            let block_h = MAP_ROW * 0.6;
            let end = b.min(a + max_chars);
            let blocks = |piece: &str, from: usize, color: Color32| {
                for (s, e) in runs(piece, from, a, end) {
                    let x0 = rect.left() + 4.0 + (s - a) as f32 * char_px;
                    let x1 = rect.left() + 4.0 + (e - a) as f32 * char_px;
                    painter.rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1.max(x0 + 0.5), y + block_h)), 0.0, color);
                }
            };
            match doc.spans.as_ref().and_then(|s| s.get(line)) {
                Some(pieces) => {
                    let mut from = 0;
                    for (color, piece) in pieces {
                        let len = piece.chars().count();
                        if from + len > a {
                            blocks(piece, from, color.gamma_multiply(0.6));
                        }
                        from += len;
                        if from >= end {
                            break;
                        }
                    }
                }
                None => blocks(text, 0, th.text.gamma_multiply(0.4)),
            }
        }
        // What's on screen.
        let top = rect.top() + self.offset / row_h * MAP_ROW - scroll;
        let boxed = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width() - 5.0, (self.view_h / row_h * MAP_ROW).max(4.0)));
        painter.rect_filled(boxed, 2.0, th.text.gamma_multiply(0.12));
        painter.rect_stroke(boxed, 2.0, egui::Stroke::new(1.0, th.dim), egui::StrokeKind::Inside);
        // Where the text looked for is, all through the file.
        if let Some(f) = &self.find {
            let per_row = total.min(h) / n as f32;
            let tick = |&(line, col): &(usize, usize)| rect.top() + row_for(wrap_rows, line, col) as f32 * per_row;
            // One tick per 2 pixels at most: after each, skip straight to the
            // first hit below it, so a million hits cost no more than a few.
            let mut i = 0;
            while let Some(h) = f.hits.get(i) {
                let y = tick(h);
                painter.rect_filled(Rect::from_min_size(pos2(rect.right() - 4.0, y), vec2(4.0, 2.0)), 0.0, th.accent.gamma_multiply(0.7));
                let next_row = (((y + 2.0 - rect.top()) / per_row).ceil() as usize).min(n);
                let next = wrap_rows.map_or((next_row, 0), |w| w.get(next_row).map_or((usize::MAX, 0), |r| (r.0, r.1)));
                i = f.hits.partition_point(|&h| h < next).max(i + 1);
            }
            if let Some(h) = f.hit {
                painter.rect_filled(Rect::from_min_size(pos2(rect.right() - 8.0, tick(&h)), vec2(8.0, 2.0)), 0.0, th.accent);
            }
        }
        let resp = ui.interact(rect, self.uid.with("map"), Sense::click_and_drag());
        let mut to = None;
        if resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(p) = resp.interact_pointer_pos().or(resp.hover_pos()).filter(|p| !boxed.contains(*p)) {
                // Centre the view on the row clicked.
                let row = (p.y - rect.top() + scroll) / MAP_ROW;
                to = Some(row * row_h - self.view_h / 2.0);
            }
        }
        if resp.dragged() {
            // Keep the box under the pointer: how far it moves on screen for each
            // point scrolled, less the map's own scrolling along.
            let k = MAP_ROW / row_h - if total > h && self.max_offset > 0.0 { (total - h) / self.max_offset } else { 0.0 };
            let k = if k > 1e-3 { k } else { (h - boxed.height()).max(1.0) / self.max_offset.max(1.0) };
            to = Some(self.offset + resp.drag_delta().y / k);
        }
        if resp.hovered() {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                to = Some(self.offset - d);
            }
        }
        if let Some(o) = to {
            self.want_offset = Some(o.clamp(0.0, self.max_offset));
            ui.ctx().request_repaint();
        }
    }
}

/// The minimap's width, and the height of a row in it.
const MAP_W: f32 = 110.0;
const MAP_MIN_W: f32 = 50.0;
const MAP_ROW: f32 = 2.0;

fn sel_color() -> Color32 {
    theme::c().selected.gamma_multiply(0.55)
}

/// The minimap's blocks for a piece of a line that starts at character `from`:
/// each run of non-blank characters within [a, end), as a character range.
fn runs(piece: &str, from: usize, a: usize, end: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut run: Option<usize> = None;
    // A blank after the piece closes a run that reaches its end, at its end.
    let mut chars = piece.chars().chain(std::iter::once(' '));
    for i in from.. {
        let Some(ch) = chars.next() else { break };
        if i >= a && i < end && !ch.is_whitespace() {
            run.get_or_insert(i);
        } else if let Some(s) = run.take() {
            out.push((s, i.min(end)));
        }
        if i >= end {
            break;
        }
    }
    out
}

/// Wraps each line into rows of at most `cols` characters, as (line, first,
/// end): after the last blank that fits, and mid-word only for a word longer
/// than a whole row.
fn wrap_lines(lines: &[String], cols: usize) -> Vec<(usize, usize, usize)> {
    let mut rows = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let chars: Vec<char> = l.chars().collect();
        let n = chars.len();
        if n == 0 {
            rows.push((i, 0, 0));
        }
        let mut a = 0;
        while a < n {
            let mut b = (a + cols).min(n);
            if b < n {
                // Break after a blank: the row ends with it, the next starts with the word.
                if let Some(k) = (a + 1..=b).rev().find(|&k| chars[k - 1].is_whitespace()) {
                    b = k;
                }
            }
            rows.push((i, a, b));
            a = b;
        }
    }
    rows
}

/// The row (wrapped or not) that character `col` of `line` is drawn on.
fn row_for(wrap_rows: Option<&[(usize, usize, usize)]>, line: usize, col: usize) -> usize {
    match wrap_rows {
        Some(rows) => rows.partition_point(|&(l, a, _)| (l, a) <= (line, col)).saturating_sub(1),
        None => line,
    }
}

/// The word around character `col`: letters, digits and underscores, or just
/// the one character if it's none of those.
fn word_at(line: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let at = if col < chars.len() && word(chars[col]) { col } else if col > 0 && col <= chars.len() && word(chars[col - 1]) { col - 1 } else { return (col.min(chars.len()), (col + 1).min(chars.len())) };
    let a = chars[..at].iter().rposition(|&c| !word(c)).map_or(0, |i| i + 1);
    let b = chars[at..].iter().position(|&c| !word(c)).map_or(chars.len(), |i| at + i);
    (a, b)
}

/// The text from `from` to `to` (in either order), lines joined with newlines.
fn selected_text(lines: &[String], (from, to): ((usize, usize), (usize, usize))) -> String {
    let (s, e) = if from <= to { (from, to) } else { (to, from) };
    let mut out = String::new();
    for (l, line) in lines.iter().enumerate().take(e.0 + 1).skip(s.0) {
        let a = if l == s.0 { s.1 } else { 0 };
        let b = if l == e.0 { e.1 } else { usize::MAX };
        out.push_str(slice_chars(line, a, b.min(line.chars().count())));
        if l != e.0 {
            out.push('\n');
        }
    }
    out
}

/// Where `q` (already lower case) is in the lines, ignoring case: (line, column
/// in characters), in order.
fn find_all(lines: &[String], q: &str) -> Vec<(usize, usize)> {
    let mut hits = Vec::new();
    for (l, line) in lines.iter().enumerate() {
        let line = line.to_lowercase();
        let (mut b, mut col) = (0, 0);
        while let Some(at) = line[b..].find(q) {
            col += line[b..b + at].chars().count();
            hits.push((l, col));
            col += q.chars().count();
            b += at + q.len();
        }
    }
    hits
}

thread_local! {
    static LAST_ROW_H: std::cell::Cell<f32> = const { std::cell::Cell::new(18.0) };
}

/// Builds the coloured text for characters [a, b) of one line; `picked` is the
/// part of the line that's selected.
#[allow(clippy::too_many_arguments)]
fn line_job(doc: &TextDoc, line: usize, a: usize, b: usize, font: &FontId, default: Color32, hit: Option<((usize, usize), usize)>, picked: Option<(usize, usize)>) -> LayoutJob {
    let mut job = LayoutJob::default();
    let hl = hit.and_then(|((l, c), len)| (l == line).then_some((c, c + len)));
    let mut push = |text: &str, color: Color32, start_char: usize| {
        // Split further around the find match and the selection so they can be marked.
        let n = text.chars().count();
        let (h0, h1) = hl.unwrap_or((usize::MAX, usize::MAX));
        let (p0, p1) = picked.unwrap_or((usize::MAX, usize::MAX));
        let mut cuts = vec![0, n];
        for x in [h0, h1, p0, p1] {
            if x > start_char && x < start_char + n {
                cuts.push(x - start_char);
            }
        }
        cuts.sort();
        cuts.dedup();
        for w in cuts.windows(2) {
            let piece = slice_chars(text, w[0], w[1]);
            let abs = start_char + w[0];
            let mut fmt = TextFormat::simple(font.clone(), color);
            if abs >= p0 && abs < p1 {
                fmt.background = sel_color();
            } else if abs >= h0 && abs < h1 {
                fmt.background = theme::c().accent.gamma_multiply(0.45);
            }
            job.append(piece, 0.0, fmt);
        }
    };
    match doc.spans.as_ref().and_then(|s| s.get(line)) {
        Some(pieces) => {
            let mut pos = 0;
            for (color, text) in pieces {
                let n = text.chars().count();
                let (s, e) = (pos.max(a), (pos + n).min(b));
                if s < e {
                    push(slice_chars(text, s - pos, e - pos), *color, s);
                }
                pos += n;
                if pos >= b {
                    break;
                }
            }
        }
        None => {
            let text = &doc.lines[line];
            let n = text.chars().count();
            let e = b.min(n);
            if a < e {
                push(slice_chars(text, a, e), default, a);
            }
        }
    }
    job
}

fn slice_chars(s: &str, a: usize, b: usize) -> &str {
    let mut it = s.char_indices().map(|(i, _)| i).chain(std::iter::once(s.len()));
    let start = it.clone().nth(a).unwrap_or(s.len());
    let end = it.nth(b).unwrap_or(s.len());
    &s[start..end.max(start)]
}

/// Starts a file drag from the viewer (the picture, a thumbnail, the name).
/// The app hands it to the desktop, so it can be dropped in another app, or
/// on a pane when the viewer has a window of its own.
pub(crate) fn drag_out(ui: &egui::Ui, r: &egui::Response, path: &Path) {
    if r.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), crate::ui::DragPayload { from: crate::ui::FROM_VIEWER, paths: vec![path.to_path_buf()] });
    }
}

/// Where to scroll so a picture of `img` pixels, zoomed from scale `s0` in a
/// view of `view0` scrolled to `offset`, to `s1` in a view of `view1` (scroll
/// bars can take some room), shows the spot that was at `at0` at `at1`.
/// A picture smaller than the view sits in its middle.
fn zoom_offset(img: Vec2, (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let layout = |s: f32, view: Vec2| {
        let content = (img * s).max(view);
        ((content - img * s) / 2.0, content)
    };
    zoom_offset_in(layout, (view0, at0), (view1, at1), offset, s0, s1)
}

/// The same for a PDF page: centred across, and from `PDF_PAD` below the top
/// with as much under it, however short it is.
fn pdf_zoom_offset(img: Vec2, (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let layout = |s: f32, view: Vec2| {
        let content = vec2((img.x * s).max(view.x), img.y * s + 2.0 * PDF_PAD);
        (vec2((content.x - img.x * s) / 2.0, PDF_PAD), content)
    };
    zoom_offset_in(layout, (view0, at0), (view1, at1), offset, s0, s1)
}

/// `layout(scale, view)` is where the page's corner sits in the scrolled
/// content, and the content's size.
fn zoom_offset_in(layout: impl Fn(f32, Vec2) -> (Vec2, Vec2), (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let (corner0, _) = layout(s0, view0);
    let (corner1, content1) = layout(s1, view1);
    // The spot in the page's own pixels, then where it lands at the new scale.
    let spot = (offset + at0 - corner0) / s0;
    let to = corner1 + spot * s1 - at1;
    to.clamp(Vec2::ZERO, (content1 - view1).max(Vec2::ZERO))
}

/// Room above and below a PDF page.
const PDF_PAD: f32 = 12.0;

fn image_ui(ui: &mut egui::Ui, tex: &TextureHandle, zoom: &mut Option<f32>, fit: &mut f32, scroll: &mut Scroll, path: &Path) {
    let size = tex.size_vec2();
    let avail = ui.available_rect_before_wrap();
    *fit = (avail.width() / size.x).min(avail.height() / size.y).min(1.0);
    // Ctrl + mouse wheel zooms in on the spot under the pointer; the keys and
    // buttons (which change `zoom` elsewhere) on the middle of the view.
    let zd = ui.input(|i| i.zoom_delta());
    let mut pointer = None;
    if zd != 1.0 && ui.rect_contains_pointer(avail) {
        *zoom = Some((zoom.unwrap_or(*fit) * zd).clamp(0.05, 16.0));
        pointer = ui.input(|i| i.pointer.hover_pos()).map(|p| p - avail.min);
    }
    let scale = zoom.unwrap_or(*fit);
    if zoom.is_some() && scroll.scale > 0.0 && scale != scroll.scale {
        // The view as it was (all of it when fitted) and as it will be (what
        // the scroll area reported, once there is one).
        let view0 = if scroll.offset == Vec2::ZERO && scroll.max == Vec2::ZERO { avail.size() } else { scroll.view };
        let view1 = if scroll.view.x > 0.0 { scroll.view } else { avail.size() };
        let (at0, at1) = pointer.map_or((view0 / 2.0, view1 / 2.0), |p| (p, p));
        scroll.want = Some(zoom_offset(size, (view0, at0), (view1, at1), scroll.offset, scroll.scale, scale));
    }
    scroll.scale = scale;
    match *zoom {
        None => {
            // Fitted, nothing scrolls, and all of the view shows the picture.
            scroll.offset = Vec2::ZERO;
            scroll.max = Vec2::ZERO;
            let s = (avail.width() / size.x).min(avail.height() / size.y).min(1.0);
            let rect = Rect::from_center_size(avail.center(), size * s);
            ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            ui.allocate_rect(avail, Sense::hover());
            // Fitted, the picture can be dragged out; zoomed in, dragging pans.
            let r = ui.interact(rect, ui.scope_id().with("picture"), Sense::drag());
            drag_out(ui, &r, path);
        }
        Some(z) => {
            scroll.show(egui::ScrollArea::both().auto_shrink([false, false]), ui, true, |ui| {
                let want = size * z;
                let w = want.x.max(ui.available_width());
                let h = want.y.max(ui.available_height());
                let (outer, _) = ui.allocate_exact_size(vec2(w, h), Sense::drag());
                let rect = Rect::from_center_size(outer.center(), want);
                ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            });
        }
    }
}

fn pdf_ui(ui: &mut egui::Ui, ctx: &egui::Context, pdf: &mut PdfView, path: &Path, zoom: &mut Option<f32>, fit: &mut f32, scroll: &mut Scroll) {
    let th = theme::c();
    // Collect a finished page.
    if let Some((page, rx)) = &pdf.pending {
        if let Ok(res) = rx.try_recv() {
            match res {
                Ok(img) => pdf.tex = Some((*page, ctx.load_texture("lister-pdf", img, TextureOptions::LINEAR))),
                Err(e) => pdf.error = Some(e),
            }
            pdf.pending = None;
        }
    }
    // Ask for the page being looked at.
    let have_page = pdf.tex.as_ref().is_some_and(|(p, _)| *p == pdf.page);
    if !have_page && pdf.pending.as_ref().is_none_or(|(p, _)| *p != pdf.page) {
        let (tx, rx) = mpsc::channel();
        let (p, page) = (path.to_path_buf(), pdf.page);
        let width = (ui.available_width() * ctx.pixels_per_point()).clamp(800.0, 2400.0) as u32;
        let max_side = ctx.input(|i| i.max_texture_side) as u32;
        std::thread::spawn(move || {
            let _ = tx.send(lister_load::render_pdf_page(&p, page, width, max_side));
        });
        pdf.pending = Some((pdf.page, rx));
    }
    if pdf.pending.is_some() {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
    if let Some(e) = &pdf.error {
        ui.colored_label(th.error, e.as_str());
    }
    let Some((_, tex)) = &pdf.tex else {
        ui.centered_and_justified(|ui| ui.label(egui::RichText::new(tr!("lister-rendering")).color(th.dim)));
        return;
    };
    let size = tex.size_vec2();
    let area = ui.available_rect_before_wrap();
    *fit = (area.width() - 2.0 * PDF_PAD) / size.x;
    // As for pictures: Ctrl + mouse wheel zooms in on the spot under the
    // pointer, the keys on the middle of the view.
    let zd = ui.input(|i| i.zoom_delta());
    let mut pointer = None;
    if zd != 1.0 && ui.rect_contains_pointer(area) {
        *zoom = Some((zoom.unwrap_or(*fit) * zd).clamp(0.05, 16.0));
        pointer = ui.input(|i| i.pointer.hover_pos()).map(|p| p - area.min);
    }
    let scale = zoom.unwrap_or(*fit);
    if have_page && zoom.is_some() && scroll.scale > 0.0 && scale != scroll.scale && scroll.view.x > 0.0 {
        let view = scroll.view;
        let (at0, at1) = pointer.map_or((view / 2.0, view / 2.0), |p| (p, p));
        scroll.want = Some(pdf_zoom_offset(size, (view, at0), (view, at1), scroll.offset, scroll.scale, scale));
    }
    if have_page {
        scroll.scale = scale;
    }
    // A move asked for while the next page is still rendering waits for that page.
    // The words found on this page, in page points.
    let page_size = match &pdf.words {
        PdfWords::Read(p) => p.get(pdf.page - 1).map(|p| p.size),
        _ => None,
    };
    let current = pdf.hit;
    let marks: Vec<(Rect, bool)> = pdf
        .hits
        .iter()
        .enumerate()
        .filter(|(_, h)| h.0 == pdf.page)
        .flat_map(|(i, h)| h.1.iter().map(move |r| (*r, Some(i) == current)))
        .collect();
    if have_page && std::mem::take(&mut pdf.show_hit) {
        if let (Some(ps), Some(h)) = (page_size, current.and_then(|i| pdf.hits.get(i))) {
            if let Some(r) = h.1.first() {
                let y = r.top() / ps.y * size.y * scale;
                let x = r.left() / ps.x * size.x * scale;
                scroll.want = Some(vec2((x - scroll.view.x / 3.0).max(0.0), (y - scroll.view.y / 3.0).max(0.0)));
            }
        }
    }
    scroll.show(egui::ScrollArea::both().auto_shrink([false, false]), ui, have_page, |ui| {
        let want = size * scale;
        let (outer, _) = ui.allocate_exact_size(vec2(want.x.max(ui.available_width()), want.y + 2.0 * PDF_PAD), Sense::hover());
        let rect = Rect::from_min_size(pos2(outer.center().x - want.x / 2.0, outer.top() + PDF_PAD), want);
        ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if let (Some(ps), true) = (page_size, have_page) {
            let to_screen = |r: &Rect| {
                let f = vec2(want.x / ps.x, want.y / ps.y);
                Rect::from_min_max(rect.min + r.min.to_vec2() * f, rect.min + r.max.to_vec2() * f).expand(2.0)
            };
            for (r, current) in &marks {
                let c = if *current { th.accent } else { th.selected };
                ui.painter().rect_filled(to_screen(r), 2.0, c.gamma_multiply(0.35));
                if *current {
                    ui.painter().rect_stroke(to_screen(r), 2.0, egui::Stroke::new(2.0_f32, c), egui::StrokeKind::Outside);
                }
            }
        }
    });
}

/// Draws the player, with the playlist beside it when there is one; returns
/// a new volume when the slider moved, and a song to play: the one clicked in
/// the list, or the next when this one has ended.
fn media_ui(ui: &mut egui::Ui, ctx: &egui::Context, m: &mut MediaView, volume: f32, mut list: Option<&mut crate::playlist::Playlist>) -> (Option<f32>, Option<usize>) {
    let th = theme::c();
    if let Some(frame) = m.player.poll() {
        let img = ColorImage::from_rgba_unmultiplied(m.player.frame_size, &frame);
        match &mut m.tex {
            Some(t) => t.set(img, TextureOptions::LINEAR),
            None => m.tex = Some(ctx.load_texture("lister-video", img, TextureOptions::LINEAR)),
        }
    }
    if let Some(rx) = &m.cover_rx {
        if let Ok(img) = rx.try_recv() {
            m.cover = Some(ctx.load_texture("lister-cover", img, TextureOptions::LINEAR));
            m.cover_rx = None;
        }
    }
    if m.player.playing || m.cover_rx.is_some() {
        ctx.request_repaint_after(Duration::from_millis(15));
    }
    let mut new_volume = None;
    let mut play = None;
    // Played to the end: on to the next song, if there is one.
    if std::mem::take(&mut m.player.ended) {
        if let Some(l) = list.as_deref().filter(|l| l.current + 1 < l.tracks.len()) {
            play = Some(l.current + 1);
        }
    }
    let controls_h = 64.0;
    let full = ui.available_rect_before_wrap();
    let stage = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - controls_h));
    let painter = ui.painter_at(full);
    if m.player.video {
        painter.rect_filled(stage, 0.0, Color32::BLACK);
        if let Some(t) = &m.tex {
            let size = t.size_vec2();
            let s = (stage.width() / size.x).min(stage.height() / size.y);
            let r = Rect::from_center_size(stage.center(), size * s);
            painter.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else {
        // Music: cover art (or a note symbol) and the tags, and the playlist
        // taking the right-hand side; in a narrow window the tags go under the cover.
        let stage = match list.as_deref_mut() {
            Some(list) => {
                let split = (stage.left() + stage.width() * 0.45).clamp(stage.left() + 200.0, stage.left() + 720.0).min(stage.right() - 200.0);
                let area = Rect::from_min_max(pos2(split, stage.top() + 24.0), pos2(stage.right() - 16.0, stage.bottom() - 12.0));
                let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
                if let Some(i) = list.ui(&mut lui, m.player.playing) {
                    play = Some(i);
                }
                Rect::from_min_max(stage.min, pos2(split - 16.0, stage.bottom()))
            }
            None => stage,
        };
        let side = 280.0f32.min(stage.width() - 80.0).min(stage.height() - 80.0).max(80.0);
        let left = Rect::from_min_size(stage.min + vec2(40.0, 40.0), vec2(side, side));
        let below = list.is_some() && stage.width() < side + 40.0 + 32.0 + 300.0;
        match &m.cover {
            Some(t) => {
                let size = t.size_vec2();
                let s = (left.width() / size.x).min(left.height() / size.y);
                painter.image(t.id(), Rect::from_min_size(left.min, size * s), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                painter.rect_filled(left, 0.0, th.header);
                painter.text(left.center(), Align2::CENTER_CENTER, "♫", FontId::proportional(96.0), th.dim);
            }
        }
        let (x, mut y) = if below { (left.left(), left.bottom() + 24.0) } else { (left.right() + 32.0, left.top()) };
        for (k, v) in &m.player.info.tags {
            ui.painter_at(stage).text(pos2(x, y), Align2::LEFT_TOP, k, FontId::proportional(13.0), th.dim);
            ui.painter_at(stage).text(pos2(x + 110.0, y), Align2::LEFT_TOP, v, FontId::proportional(16.0), th.text);
            y += 28.0;
        }
    }
    // Controls.
    let bar = Rect::from_min_max(pos2(full.min.x, full.max.y - controls_h), full.max);
    ui.painter().rect_filled(bar, 0.0, th.header);
    let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 10.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let label = if m.player.playing { "⏸" } else { "▶" };
    if cui.add(egui::Button::new(egui::RichText::new(label).size(20.0)).min_size(vec2(40.0, 32.0))).clicked() {
        m.player.toggle();
    }
    let pos = m.player.position();
    let dur = m.player.duration();
    cui.label(format!("{} / {}", fmt_time(pos), dur.map(fmt_time).unwrap_or_else(|| "–:––".into())));
    let vol_w = 150.0;
    let track_w = (cui.available_width() - vol_w - 40.0).max(60.0);
    let (track, resp) = cui.allocate_exact_size(vec2(track_w, 20.0), Sense::click_and_drag());
    let line = Rect::from_center_size(track.center(), vec2(track.width(), 6.0));
    cui.painter().rect_filled(line, 0.0, th.border);
    if let Some(d) = dur.filter(|d| *d > 0.0) {
        let frac = (pos / d).clamp(0.0, 1.0) as f32;
        let done = Rect::from_min_max(line.min, pos2(line.left() + line.width() * frac, line.bottom()));
        cui.painter().rect_filled(done, 0.0, th.accent);
        cui.painter().circle_filled(pos2(done.right(), line.center().y), 7.0, th.accent);
        if resp.clicked() || resp.drag_stopped() {
            if let Some(p) = resp.interact_pointer_pos() {
                let f = ((p.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64;
                m.player.seek(f * d);
            }
        }
    }
    cui.add_space(16.0);
    cui.label("🔊");
    let mut v = volume;
    if cui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).changed() {
        m.player.set_volume(v);
        new_volume = Some(v);
    }
    if let Some(e) = &m.player.error {
        let p = ui.painter_at(full);
        p.text(pos2(stage.left() + 12.0, stage.bottom() - 12.0), Align2::LEFT_BOTTOM, e, FontId::proportional(13.0), th.error);
    }
    ui.allocate_rect(full, Sense::hover());
    (new_volume, play)
}


#[cfg(test)]
mod scroll_tests {
    use super::*;

    /// When a song plays to the end the next one in the list starts; after
    /// the last, nothing.
    #[test]
    fn a_finished_song_goes_on_to_the_next() {
        let ctx = egui::Context::default();
        let tracks: Vec<PathBuf> = ["a.mp3", "b.mp3", "c.mp3"].iter().map(PathBuf::from).collect();
        let mut list = crate::playlist::Playlist::new(PathBuf::from("/nowhere"), tracks, 1);
        let mut m = MediaView { player: Player::failed(Path::new("b.mp3"), false, String::new()), tex: None, cover: None, cover_rx: None };
        let frame = |m: &mut MediaView, list: &mut crate::playlist::Playlist| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0))), ..Default::default() };
            let mut play = None;
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| play = media_ui(ui, &ctx, m, 1.0, Some(list)).1);
            })
            .drop_without_applying_deltas();
            play
        };
        assert_eq!(frame(&mut m, &mut list), None, "still playing");
        m.player.ended = true;
        assert_eq!(frame(&mut m, &mut list), Some(2));
        list.current = 2;
        m.player.ended = true;
        assert_eq!(frame(&mut m, &mut list), None, "the last song");
    }

    /// Draws a big picture zoomed in, `frames` times, moving by keys between frames.
    #[test]
    fn arrows_move_round_a_zoomed_picture() {
        let ctx = egui::Context::default();
        let img = ColorImage::filled([400, 300], Color32::GRAY);
        let tex = ctx.load_texture("t", img, TextureOptions::LINEAR);
        let (mut zoom, mut fit, mut scroll) = (Some(4.0), 1.0, Scroll::default());
        let mut frame = |scroll: &mut Scroll| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))), ..Default::default() };
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| image_ui(ui, &tex, &mut zoom, &mut fit, scroll, Path::new("x.png")));
            }).drop_without_applying_deltas();
        };
        frame(&mut scroll);
        assert!(scroll.max.x > 0.0 && scroll.max.y > 0.0, "1600×1200 doesn't fit in 800×600");
        assert!(scroll.at_top());
        scroll.by(vec2(0.0, scroll.step().y));
        scroll.by(vec2(scroll.step().x, 0.0));
        frame(&mut scroll);
        assert!(scroll.offset.y > 0.0 && scroll.offset.x > 0.0, "{:?}", scroll.offset);
        scroll.want = Some(vec2(0.0, f32::MAX));
        frame(&mut scroll);
        frame(&mut scroll);
        assert!(scroll.at_bottom(), "End reaches the bottom: {:?} of {:?}", scroll.offset, scroll.max);
        scroll.by(vec2(0.0, 1e6));
        assert!(scroll.want.unwrap().y <= scroll.max.y, "moves stay inside the picture");
    }

    /// ↓ at the bottom of a PDF page goes on to the top of the next; ↑ at the top
    /// goes back to the bottom of the previous one.
    /// Ctrl+F in Markdown finds the text as shown, not in links.
    #[test]
    fn finds_text_in_markdown() {
        let dir = std::env::temp_dir().join(format!("duopane-mdfind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.md");
        let mut md = String::from("# Budget\n\nSee [the plan](budget.html).\n\n");
        for i in 0..80 {
            md += &format!("Line {i}.\n\n");
        }
        md += "The budget is due.\n";
        std::fs::write(&path, md).unwrap();
        let ctx = egui::Context::default();
        let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
        let mut vol = 1.0;
        let mut frame = |l: &mut Lister| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            }).drop_without_applying_deltas();
        };
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Markdown { .. }) {
            frame(&mut l);
            assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut l);
        l.open_find();
        l.find.as_mut().unwrap().query = "budget".into();
        l.find_next();
        assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-hit", n = 1, count = 2), "the heading and the last line, not the link");
        for _ in 0..5 {
            frame(&mut l);
        }
        l.find_next();
        assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-hit", n = 2, count = 2));
        for _ in 0..40 {
            frame(&mut l);
        }
        assert!(l.offset > 100.0, "scrolled down to the last line: {}", l.offset);
        l.find.as_mut().unwrap().query = "nowhere".into();
        l.find_next();
        assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-not-found"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ctrl+F in a PDF goes to the page with the text and marks it there.
    #[test]
    fn finds_text_in_a_pdf() {
        if !lister_load::have("pdftoppm") || !lister_load::have("pdftotext") {
            return eprintln!("skipped: needs poppler");
        }
        let dir = std::env::temp_dir().join(format!("duopane-pdffind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("minutes.pdf");
        std::fs::write(&path, crate::pdf_find::tests::test_pdf(&["Opening remarks", "The harbour budget", "Any other business", "Harbour BUDGET again"])).unwrap();
        let ctx = egui::Context::default();
        let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
        let mut vol = 1.0;
        let mut frame = |l: &mut Lister, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            }).drop_without_applying_deltas();
        };
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Pdf(_)) {
            frame(&mut l, vec![]);
            assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        let ctrl_f = egui::Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        frame(&mut l, vec![ctrl_f]);
        assert!(l.find.is_some(), "Ctrl+F opens the find bar on a PDF");
        l.find.as_mut().unwrap().query = "harbour budget".into();
        l.find_next();
        let state = |l: &Lister| match &l.content {
            Content::Pdf(p) => (p.page, p.hit, p.hits.len()),
            _ => panic!(),
        };
        let t = std::time::Instant::now();
        while state(&l).1.is_none() {
            frame(&mut l, vec![]);
            assert!(t.elapsed() < Duration::from_secs(10), "never found");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(state(&l), (2, Some(0), 2));
        assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-pdf-hit", n = 1, count = 2, page = 2));
        l.find_next();
        assert_eq!(state(&l), (4, Some(1), 2), "any case, on to page 4");
        l.find_next();
        assert_eq!(state(&l).0, 2, "and round again");
        l.find.as_mut().unwrap().query = "nothing like it".into();
        l.find_next();
        assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-not-found"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ctrl + mouse wheel zooms a PDF in on the spot under the pointer, and
    /// the + key on the middle of the view, as with pictures.
    #[test]
    fn pdf_zoom_keeps_the_spot_in_place() {
        if !lister_load::have("pdftoppm") || !lister_load::have("pdfinfo") {
            return eprintln!("skipped: needs poppler");
        }
        let dir = std::env::temp_dir().join(format!("duopane-pdfzoom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("page.pdf");
        std::fs::write(&path, crate::pdf_find::tests::test_pdf(&["Zoom in here"])).unwrap();
        let ctx = egui::Context::default();
        crate::theme::no_rubber_band(&ctx);
        let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
        let mut vol = 1.0;
        // Runs a frame; returns where the page was drawn, and the view it's seen through.
        let mut frame = |l: &mut Lister, events: Vec<egui::Event>| -> Option<(Rect, Rect)> {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
            let out = ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            });
            let tex = match &l.content {
                Content::Pdf(p) => p.tex.as_ref().map(|t| t.1.id()),
                _ => None,
            };
            let found = out.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Mesh(m) if Some(m.texture_id) == tex => Some((m.calc_bounds(), c.clip_rect)),
                _ => None,
            });
            out.drop_without_applying_deltas();
            found
        };
        let t = std::time::Instant::now();
        while frame(&mut l, vec![]).is_none() {
            assert!(t.elapsed() < Duration::from_secs(20), "the page never showed");
            std::thread::sleep(Duration::from_millis(10));
        }
        let (r0, _) = frame(&mut l, vec![]).unwrap();
        // Where on the page (0–1 across and down) a point on screen is.
        let on_page = |r: Rect, p: egui::Pos2| vec2((p.x - r.left()) / r.width(), (p.y - r.top()) / r.height());

        let p = pos2(620.0, 420.0);
        let before = on_page(r0, p);
        frame(&mut l, vec![egui::Event::PointerMoved(p)]);
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 3.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::CTRL };
        frame(&mut l, vec![egui::Event::ModifiersChanged(Modifiers::CTRL), wheel]);
        frame(&mut l, vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
        // egui spreads a wheel zoom over a few frames; each keeps the spot.
        let mut last = frame(&mut l, vec![]);
        for _ in 0..100 {
            let scale = l.scroll.scale;
            last = frame(&mut l, vec![]);
            if l.scroll.scale == scale && l.scroll.want.is_none() {
                break;
            }
        }
        let (r1, view) = last.unwrap();
        assert!(r1.width() > r0.width() * 1.05, "Ctrl+wheel zooms in: {r0:?} then {r1:?}");
        let after = on_page(r1, p);
        assert!((after - before).length() < 0.005, "the spot under the pointer stays: {before:?} then {after:?}");

        // + zooms on the middle of the view.
        let mid = view.center();
        let before = on_page(r1, mid);
        frame(&mut l, vec![egui::Event::Key { key: Key::Plus, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        let mut last = None;
        for _ in 0..4 {
            last = frame(&mut l, vec![]);
        }
        let (r2, _) = last.unwrap();
        assert!(r2.width() > r1.width() * 1.2, "+ zooms in");
        let after = on_page(r2, mid);
        assert!((after - before).length() < 0.005, "the middle stays: {before:?} then {after:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_reads_straight_through() {
        if !lister_load::have("pdftoppm") || !lister_load::have("magick") {
            return eprintln!("skipped: needs poppler and ImageMagick");
        }
        let dir = std::env::temp_dir().join(format!("duopane-pdfkeys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = dir.join("tall.pdf");
        // Three tall pages: at window width each is taller than the window.
        let ok = std::process::Command::new("magick")
            .args(["-size", "600x1800", "xc:white", "xc:gray", "xc:white"])
            .arg(&pdf)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return eprintln!("skipped: couldn't make a test PDF");
        }
        let ctx = egui::Context::default();
        let mut l = Lister::open(&pdf, Mode::Auto, false, Vec::new());
        let mut vol = 1.0;
        let mut frame = |l: &mut Lister, key: Option<Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            }).drop_without_applying_deltas();
        };
        let page = |l: &Lister| match &l.content {
            Content::Pdf(p) => Some((p.page, p.tex.as_ref().map(|t| t.0))),
            _ => None,
        };
        // Wait until page `n` is rendered and shown (and a pending move applied).
        let settle = |l: &mut Lister, frame: &mut dyn FnMut(&mut Lister, Option<Key>), n: usize| {
            let t = std::time::Instant::now();
            while page(l) != Some((n, Some(n))) || l.scroll.want.is_some() {
                frame(l, None);
                assert!(t.elapsed() < Duration::from_secs(20), "page {n} never showed: {:?}", page(l));
                std::thread::sleep(Duration::from_millis(10));
            }
            frame(l, None);
        };
        settle(&mut l, &mut frame, 1);
        assert!(l.scroll.max.y > 0.0, "the page is taller than the window");
        // ↓ scrolls down the page, then on into page 2 at its top.
        let mut presses = 0;
        while page(&l).unwrap().0 == 1 {
            frame(&mut l, Some(Key::ArrowDown));
            frame(&mut l, None);
            presses += 1;
            assert!(presses < 200, "↓ never reached page 2");
        }
        assert!(presses > 1, "the first ↓ scrolls within the page");
        settle(&mut l, &mut frame, 2);
        assert!(l.scroll.at_top(), "page 2 starts at its top: {:?}", l.scroll.offset);
        // ↑ at the top goes back to the bottom of page 1.
        frame(&mut l, Some(Key::ArrowUp));
        settle(&mut l, &mut frame, 1);
        assert!(l.scroll.at_bottom(), "back on page 1 at its bottom: {:?} of {:?}", l.scroll.offset, l.scroll.max);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// From Find files: the viewer opens with the text marked on the line it was
    /// found on, even when it also appears earlier in the file.
    #[test]
    fn opens_at_the_found_line() {
        let dir = std::env::temp_dir().join(format!("duopane-found-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("log.txt");
        let text: Vec<String> = (0..300).map(|i| if i == 10 || i == 199 { format!("line {i}: the Needle") } else { format!("line {i}") }).collect();
        std::fs::write(&file, text.join("\n")).unwrap();
        let ctx = egui::Context::default();
        let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
        l.show_found(199, "Needle".into());
        let mut vol = 1.0;
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Text(_)) {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            }).drop_without_applying_deltas();
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        let f = l.find.as_ref().expect("the find bar is open with the text");
        assert_eq!((f.query.as_str(), f.hit), ("Needle", Some((199, 14))));
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        })
        .drop_without_applying_deltas();
        assert!(l.offset > 1000.0, "scrolled down to line 200: {}", l.offset);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// End goes to the very end of the text; Enter / Shift+Enter step through
    /// every match and back, counting them, and each lands on screen even far
    /// down a long file, wrapped or not.
    #[test]
    fn end_key_and_stepping_through_matches() {
        let dir = std::env::temp_dir().join(format!("duopane-textfind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("long.txt");
        let needles = [100, 1500, 1990];
        let text: Vec<String> = (0..2000).map(|i| if needles.contains(&i) { format!("line {i}: a needle {}", "x".repeat(150)) } else { format!("line {i} {}", "y".repeat(150)) }).collect();
        std::fs::write(&file, text.join("\n")).unwrap();
        for wrap in [false, true] {
            let ctx = egui::Context::default();
            let mut l = Lister::open(&file, Mode::Text, wrap, Vec::new());
            let mut vol = 1.0;
            let mut frame = |l: &mut Lister, key: Option<Key>| {
                let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
                ctx.run_ui(input, |root| {
                    l.ui(root, &mut vol);
                })
                .drop_without_applying_deltas();
            };
            let t = std::time::Instant::now();
            while !matches!(l.content, Content::Text(_)) {
                frame(&mut l, None);
                assert!(t.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
            frame(&mut l, None);
            frame(&mut l, Some(Key::End));
            frame(&mut l, None);
            assert!(l.max_offset > 1000.0 && (l.offset - l.max_offset).abs() < 1.0, "End goes to the end (wrap {wrap}): {} of {}", l.offset, l.max_offset);
            frame(&mut l, Some(Key::Home));
            frame(&mut l, None);
            l.open_find();
            l.find.as_mut().unwrap().query = "NEEDLE".into();
            // The row the hit is on must be inside the view once it's drawn,
            // going by the rows' real height as drawn (not the lister's own idea of it).
            let shows_hit = |l: &Lister| {
                let (line, col) = l.find.as_ref().unwrap().hit.unwrap();
                let rows = if wrap { l.wrap_rows.as_ref().unwrap().1.len() } else { 2000 };
                let row_h = (l.max_offset + l.view_h) / rows as f32;
                let y = l.row_of(line, col) as f32 * row_h;
                y >= l.offset && y + row_h <= l.offset + l.view_h
            };
            for (step, back, n, line) in [(0, false, 1, 100), (1, false, 2, 1500), (2, false, 3, 1990), (3, false, 1, 100), (4, true, 3, 1990), (5, true, 2, 1500)] {
                l.find_step(back);
                assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-text-hit", n = n, count = 3, line = line + 1), "step {step}");
                frame(&mut l, None);
                frame(&mut l, None);
                assert!(shows_hit(&l), "step {step} (wrap {wrap}): line {line} not shown at {}", l.offset);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The minimap's blocks end where the text does, also at the end of a
    /// coloured piece (they once ran on to the edge of the map).
    #[test]
    fn minimap_blocks_end_with_the_text() {
        assert_eq!(runs("copied = 0", 8, 0, 200), vec![(8, 14), (15, 16), (17, 18)]);
        assert_eq!(runs("  if x", 0, 0, 200), vec![(2, 4), (5, 6)]);
        assert_eq!(runs("abcdef", 0, 2, 4), vec![(2, 4)], "cut to the part shown");
        assert_eq!(runs("abc", 10, 0, 200), vec![(10, 13)]);
    }

    /// Runs lister frames with mouse and key events, at a steady clock (so
    /// double clicks count); returns what was put on the clipboard.
    struct Frames {
        ctx: egui::Context,
        time: f64,
    }

    impl Frames {
        fn run(&mut self, l: &mut Lister, events: Vec<egui::Event>, modifiers: Modifiers) -> Option<String> {
            self.time += 1.0 / 60.0;
            let events = std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, time: Some(self.time), ..Default::default() };
            let mut vol = 1.0;
            let out = self.ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            });
            let copied = out.platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t.clone()),
                _ => None,
            });
            out.drop_without_applying_deltas();
            copied
        }

        fn open(&mut self, l: &mut Lister) {
            let t = std::time::Instant::now();
            while !matches!(l.content, Content::Text(_)) {
                self.run(l, vec![], Modifiers::NONE);
                assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
                std::thread::sleep(Duration::from_millis(5));
            }
            self.run(l, vec![], Modifiers::NONE);
        }

        fn click(&mut self, l: &mut Lister, at: egui::Pos2, modifiers: Modifiers) {
            let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers };
            self.run(l, vec![egui::Event::PointerMoved(at), button(true)], modifiers);
            self.run(l, vec![button(false)], modifiers);
        }
    }

    /// Where character `col` of the `i`th row drawn starts (a little inside it).
    fn char_pos(l: &Lister, i: usize, col: usize) -> egui::Pos2 {
        let row = &l.drawn[i];
        let x = row.galley.pos_from_cursor(egui::text::CCursor::new(col)).min.x;
        pos2(row.text_at.x + x + 1.0, row.rect.center().y)
    }

    /// Zooming keeps the spot under the pointer (or the middle) where it was.
    #[test]
    fn zoom_keeps_the_spot_in_place() {
        let (img, view) = (vec2(2000.0, 1000.0), vec2(800.0, 600.0));
        let same = |at: Vec2| ((view, at), (view, at));
        // Fitted (0.4: 800 × 400, in the middle of the view), zoomed to 1:1
        // about the middle: the picture's middle stays in the middle.
        let (a, b) = same(view / 2.0);
        assert_eq!(zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0), vec2(600.0, 200.0));
        // About the pointer (300, 250 in the view: pixel 750, 375 of the
        // picture, which sits 100 down), which then stays under it.
        let at = vec2(300.0, 250.0);
        let (a, b) = same(at);
        let o = zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0);
        assert_eq!(o + at, vec2(750.0, 375.0));
        // Zoomed again from there, about the same spot.
        let o2 = zoom_offset(img, a, b, o, 1.0, 2.0);
        assert_eq!(o2 + at, vec2(1500.0, 750.0));
        // Near an edge it scrolls as far as it can, not past it.
        let (a, b) = same(vec2(100.0, 150.0));
        assert_eq!(zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0), vec2(150.0, 0.0));
        let (a, b) = same(view);
        assert_eq!(zoom_offset(img, a, b, vec2(1200.0, 400.0), 1.0, 1.25), vec2(2500.0 - 800.0, 1250.0 - 600.0));
        // Scroll bars narrowing the view: the middle is still the middle.
        let small = view - vec2(10.0, 10.0);
        assert_eq!(zoom_offset(img, (view, view / 2.0), (small, small / 2.0), Vec2::ZERO, 0.4, 1.0), vec2(605.0, 205.0));
    }

    /// A picture can be dragged out of the viewer (and so into another app),
    /// and Ctrl+C asks for the file to go on the clipboard. So does Ctrl+C on
    /// text with nothing selected.
    #[test]
    fn pictures_drag_out_and_copy_as_files() {
        let dir = std::env::temp_dir().join(format!("duopane-dragout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pic = dir.join("dot.png");
        image::RgbImage::from_pixel(1600, 1200, image::Rgb([200, 40, 40])).save(&pic).unwrap();
        let mut l = Lister::open(&pic, Mode::Auto, false, Vec::new());
        let ctx = egui::Context::default();
        // As in the app: a scroll position set past the old edge stays put.
        theme::no_rubber_band(&ctx);
        let mut time = 0.0;
        let mut frame = |l: &mut Lister, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, time: Some(time), ..Default::default() };
            let mut action = ListerAction::None;
            let mut vol = 1.0;
            ctx.run_ui(input, |root| action = l.ui(root, &mut vol)).drop_without_applying_deltas();
            action
        };
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Image { .. }) {
            frame(&mut l, vec![]);
            assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut l, vec![]);
        assert_eq!(frame(&mut l, vec![egui::Event::Copy]), ListerAction::CopyFile);

        // The + key zooms in on the middle of the view, not the top left.
        let plus = egui::Event::Key { key: Key::Plus, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        for _ in 0..3 {
            frame(&mut l, vec![plus.clone()]);
            frame(&mut l, vec![]);
            frame(&mut l, vec![]);
        }
        assert!(l.scroll.max.x > 100.0 && l.scroll.max.y > 100.0, "zoomed past the window");
        assert!((l.scroll.offset - l.scroll.max / 2.0).length() < 2.0, "off the middle: {:?} of {:?}", l.scroll.offset, l.scroll.max);

        let zero = egui::Event::Key { key: Key::Num0, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&mut l, vec![zero]);
        frame(&mut l, vec![]);

        // Press on the middle of the picture and move: a file drag starts.
        let at = pos2(450.0, 380.0);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut l, vec![egui::Event::PointerMoved(at)]);
        frame(&mut l, vec![button(true)]);
        for i in 1..=5 {
            frame(&mut l, vec![egui::Event::PointerMoved(at + vec2(10.0 * i as f32, 0.0))]);
        }
        let payload = egui::DragAndDrop::payload::<crate::ui::DragPayload>(&ctx).expect("a drag started");
        assert_eq!((payload.from, payload.paths.clone()), (crate::ui::FROM_VIEWER, vec![pic.clone()]));

        let txt = dir.join("note.txt");
        std::fs::write(&txt, "hello\n").unwrap();
        let mut l = Lister::open(&txt, Mode::Text, false, Vec::new());
        let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
        f.open(&mut l);
        let mut vol = 1.0;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events: vec![egui::Event::Copy], ..Default::default() };
        let mut action = ListerAction::None;
        f.ctx.run_ui(input, |root| action = l.ui(root, &mut vol)).drop_without_applying_deltas();
        assert_eq!(action, ListerAction::CopyFile);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Text can be selected with the mouse and copied: dragging across lines,
    /// Shift+click to extend, double click for a word, Ctrl+A for everything.
    #[test]
    fn selecting_and_copying_text() {
        let dir = std::env::temp_dir().join(format!("duopane-select-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("words.txt");
        std::fs::write(&file, "alpha beta\ngamma delta\nepsilon\n").unwrap();
        let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
        let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
        f.open(&mut l);
        let copy = |f: &mut Frames, l: &mut Lister| f.run(l, vec![egui::Event::Copy], Modifiers::NONE);

        // Drag from "beta" down into "gamma".
        let (from, to) = (char_pos(&l, 0, 6), char_pos(&l, 1, 5));
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        f.run(&mut l, vec![egui::Event::PointerMoved(from), button(from, true)], Modifiers::NONE);
        f.run(&mut l, vec![egui::Event::PointerMoved(to)], Modifiers::NONE);
        f.run(&mut l, vec![button(to, false)], Modifiers::NONE);
        assert_eq!(copy(&mut f, &mut l).as_deref(), Some("beta\ngamma"));

        // Shift+click carries it on to "eps".
        let at = char_pos(&l, 2, 3);
        f.click(&mut l, at, Modifiers::SHIFT);
        assert_eq!(copy(&mut f, &mut l).as_deref(), Some("beta\ngamma delta\neps"));

        // A double click picks the word.
        f.time += 1.0;
        let at = char_pos(&l, 1, 8);
        f.click(&mut l, at, Modifiers::NONE);
        f.click(&mut l, at, Modifiers::NONE);
        assert_eq!(copy(&mut f, &mut l).as_deref(), Some("delta"));

        // A plain click leaves nothing to copy.
        let at = char_pos(&l, 0, 2);
        f.run(&mut l, vec![], Modifiers::NONE);
        f.time += 1.0;
        f.click(&mut l, at, Modifiers::NONE);
        assert_eq!(copy(&mut f, &mut l), None);

        let ctrl_a = egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        f.run(&mut l, vec![ctrl_a], Modifiers::COMMAND);
        assert_eq!(copy(&mut f, &mut l).as_deref(), Some("alpha beta\ngamma delta\nepsilon"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The minimap: a click centres the text on the row clicked (the map scrolls
    /// along, so clicks near its bottom work down to the end); dragging the box
    /// to the top goes back to the start; M hides it and the text takes the room.
    #[test]
    fn minimap_jumps_and_hides() {
        let dir = std::env::temp_dir().join(format!("duopane-minimap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("long.txt");
        let text: Vec<String> = (0..3000).map(|i| format!("line {i} with some words")).collect();
        std::fs::write(&file, text.join("\n")).unwrap();
        let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
        let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
        f.open(&mut l);
        let text_right = l.drawn[0].rect.right();
        assert!(text_right <= 900.0 - MAP_MIN_W + 1.0, "the text leaves room for the map: {text_right}");
        let x = 900.0 - MAP_W / 2.0;
        let (map_top, map_bottom) = (l.drawn[0].rect.top(), l.drawn.last().unwrap().rect.bottom() - 4.0);
        let mut last = l.offset;
        for _ in 0..40 {
            f.time += 1.0;
            f.click(&mut l, pos2(x, map_bottom), Modifiers::NONE);
            f.run(&mut l, vec![], Modifiers::NONE);
            if l.offset == last {
                break; // the box has reached the bottom, so the click lands in it
            }
            last = l.offset;
        }
        assert!(l.offset >= l.max_offset - l.view_h, "clicks near the bottom get to the end: {} of {}", l.offset, l.max_offset);
        for _ in 0..40 {
            f.time += 1.0;
            f.click(&mut l, pos2(x, map_top + 2.0), Modifiers::NONE);
            f.run(&mut l, vec![], Modifiers::NONE);
        }
        assert!(l.offset < l.view_h, "clicks near the top go back to the start: {}", l.offset);

        // A short file's map fits: dragging the box moves the text with it.
        let short = dir.join("short.txt");
        std::fs::write(&short, text[..200].join("\n")).unwrap();
        let mut l2 = Lister::open(&short, Mode::Text, false, Vec::new());
        f.open(&mut l2);
        let from = pos2(x, map_top + 5.0);
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        f.time += 1.0;
        f.run(&mut l2, vec![egui::Event::PointerMoved(from), button(from, true)], Modifiers::NONE);
        for dy in [20.0, 40.0, 60.0] {
            f.run(&mut l2, vec![egui::Event::PointerMoved(from + vec2(0.0, dy))], Modifiers::NONE);
        }
        f.run(&mut l2, vec![button(from + vec2(0.0, 60.0), false)], Modifiers::NONE);
        f.run(&mut l2, vec![], Modifiers::NONE);
        let want = 60.0 / MAP_ROW * l2.row_h_guess();
        assert!((l2.offset - want).abs() < l2.row_h_guess() * 2.0, "the box stayed under the pointer: {} vs {want}", l2.offset);
        let m = egui::Event::Key { key: Key::M, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        f.run(&mut l, vec![m], Modifiers::NONE);
        f.run(&mut l, vec![], Modifiers::NONE);
        assert!(!l.show_map && l.drawn[0].rect.right() > 900.0 - MAP_W + 1.0, "M hides the map and the text widens");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Wrapping breaks after a blank, and mid-word only for a word wider than a row.
    #[test]
    fn wraps_at_spaces() {
        let lines = vec!["optionally merge them into a third".to_string(), "abcdefghijkl x".to_string(), String::new()];
        let rows = wrap_lines(&lines, 10);
        let text = |&(l, a, b): &(usize, usize, usize)| slice_chars(&lines[l], a, b).to_string();
        assert_eq!(rows.iter().map(text).collect::<Vec<_>>(), ["optionally", " merge ", "them into ", "a third", "abcdefghij", "kl x", ""]);
    }

    /// Resizing the window re-wraps the text but keeps the same line at the top;
    /// a narrow window gets a narrower minimap.
    #[test]
    fn resizing_keeps_the_top_line() {
        let dir = std::env::temp_dir().join(format!("duopane-resize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("prose.txt");
        let text: Vec<String> = (0..500).map(|i| format!("line {i} {}", "some words that wrap ".repeat(i % 7))).collect();
        std::fs::write(&file, text.join("\n")).unwrap();
        let mut l = Lister::open(&file, Mode::Text, true, Vec::new());
        let ctx = egui::Context::default();
        let mut vol = 1.0;
        let mut frame = |l: &mut Lister, w: f32, key: Option<Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 700.0))), events, ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            })
            .drop_without_applying_deltas();
        };
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Text(_)) {
            frame(&mut l, 1200.0, None);
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut l, 1200.0, None);
        for _ in 0..6 {
            frame(&mut l, 1200.0, Some(Key::PageDown));
        }
        frame(&mut l, 1200.0, None);
        let top = l.top;
        assert!(top.0 > 100 && l.offset < l.max_offset / 2.0, "scrolled well down, but not near the end: {top:?}");
        for w in [500.0, 800.0, 1600.0] {
            frame(&mut l, w, None);
            frame(&mut l, w, None);
            assert_eq!(l.top.0, top.0, "at {w} wide the same line is at the top");
        }
        // W switches wrapping off and on, still in place.
        frame(&mut l, 1600.0, Some(Key::W));
        frame(&mut l, 1600.0, None);
        assert_eq!(l.top.0, top.0, "wrap off");
        let map_right = |l: &Lister| l.drawn[0].rect.right();
        frame(&mut l, 1600.0, None);
        let wide = 1600.0 - map_right(&l);
        frame(&mut l, 400.0, None);
        frame(&mut l, 400.0, None);
        let narrow = 400.0 - map_right(&l);
        assert!(narrow < wide - 20.0 && narrow >= MAP_MIN_W - 1.0, "the map narrows with the window: {narrow} vs {wide}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}


