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

mod find;
mod keys;
mod pictures;
mod player;
#[cfg(test)]
mod tests;
mod text;
use pictures::*;
use player::*;
use text::*;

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
    /// How far the wheel has pushed past the bottom (or, below 0, the top) of
    /// a PDF page; far enough turns the page.
    past_end: f32,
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
                        if let Some(s) = self.strip.as_mut().filter(|s| s.pictures.len() > 1) {
                            ui.separator();
                            let secs = egui::DragValue::new(&mut s.delay).range(crate::settings::SLIDESHOW_MIN..=crate::settings::SLIDESHOW_MAX).speed(0.1).max_decimals(1).suffix(" s");
                            crate::dialogs::number_field(ui, secs).on_hover_text(tr!("lister-slideshow-delay"));
                            if ui.selectable_label(s.slideshow, format!("{}  S", tr!("lister-slideshow"))).on_hover_text(tr!("lister-slideshow-tip")).clicked() {
                                s.slideshow = !s.slideshow;
                                s.shown_at = None;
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
        // The slideshow: on to the next picture when this one has had its time.
        if action == ListerAction::None {
            let showing = matches!(self.content, Content::Image { .. } | Content::Error(_));
            if let Some(s) = self.strip.as_mut() {
                match s.slideshow_due(ctx.input(|i| i.time), showing) {
                    Ok(i) => action = ListerAction::Show(i),
                    Err(Some(left)) => ctx.request_repaint_after(Duration::from_secs_f64(left)),
                    Err(None) => {}
                }
            }
        }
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

}

thread_local! {
    static LAST_ROW_H: std::cell::Cell<f32> = const { std::cell::Cell::new(18.0) };
}
