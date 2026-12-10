//! The row of small pictures along the top of the viewer (F3 on a picture):
//! the other pictures in the folder, in the pane's order, the one shown in
//! the middle. N/P move along it; a click jumps there. Thumbnails are made on
//! a couple of threads, nearest first, and only for what's in view.

use eframe::egui::{self, pos2, vec2, ColorImage, Rect, Sense, Stroke, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

/// How tall the thumbnails are drawn, and made (sharp on a 2× screen).
const HEIGHT: f32 = 72.0;
const MADE: u32 = 160;
/// Threads making thumbnails at once.
const WORKERS: usize = 2;
/// Thumbnails further than this from the one shown are let go.
const KEEP: usize = 300;

pub fn is_picture(path: &Path) -> bool {
    let e = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::lister_load::IMAGE_EXT.contains(&e.as_str())
}

enum Thumb {
    Waiting,
    Ready(TextureHandle),
    Failed,
}

pub struct Strip {
    pub folder: PathBuf,
    pub pictures: Vec<PathBuf>,
    pub current: usize,
    thumbs: HashMap<PathBuf, Thumb>,
    /// Pictures waiting for a thumbnail, the next one to make last.
    queue: Arc<Mutex<Vec<PathBuf>>>,
    busy: Arc<Mutex<usize>>,
    tx: mpsc::Sender<(PathBuf, Option<ColorImage>)>,
    rx: mpsc::Receiver<(PathBuf, Option<ColorImage>)>,
    /// Scroll the one shown into the middle on the next frame.
    center: bool,
    /// The slideshow (S) is running.
    pub slideshow: bool,
    /// Seconds each picture shows for in the slideshow.
    pub delay: f32,
    /// When the picture showing now appeared (egui's clock): the slideshow
    /// counts from there, so a slow one to load still gets its time.
    pub shown_at: Option<f64>,
}

impl Strip {
    pub fn new(folder: PathBuf, pictures: Vec<PathBuf>, current: usize) -> Strip {
        let (tx, rx) = mpsc::channel();
        Strip {
            folder,
            pictures,
            current,
            thumbs: HashMap::new(),
            queue: Arc::new(Mutex::new(Vec::new())),
            busy: Arc::new(Mutex::new(0)),
            tx,
            rx,
            center: true,
            slideshow: false,
            delay: crate::settings::SLIDESHOW_DEFAULT,
            shown_at: None,
        }
    }

    /// The picture the slideshow goes on to now, if it's time: the next one,
    /// round to the first after the last. `showing`: the current picture is
    /// on screen (not still loading). Otherwise, how long until it's time.
    pub fn slideshow_due(&mut self, now: f64, showing: bool) -> Result<usize, Option<f64>> {
        if !self.slideshow || self.pictures.len() < 2 || !showing {
            return Err(None);
        }
        let at = *self.shown_at.get_or_insert(now);
        let left = at + self.delay as f64 - now;
        if left > 0.0 {
            return Err(Some(left));
        }
        self.shown_at = None;
        Ok((self.current + 1) % self.pictures.len())
    }

    /// The same folder again (after N/P, or with files added): keeps the
    /// thumbnails already made.
    pub fn update(&mut self, pictures: Vec<PathBuf>, current: usize) {
        self.pictures = pictures;
        self.current = current;
        self.center = true;
        self.shown_at = None;
        let keep: std::collections::HashSet<&PathBuf> = self.pictures.iter().skip(current.saturating_sub(KEEP)).take(KEEP * 2).collect();
        self.thumbs.retain(|p, t| keep.contains(p) || matches!(t, Thumb::Waiting));
    }

    /// Draws the strip; returns the picture clicked, if one was. `drag` is
    /// handed each thumbnail's response and picture, to start a file drag.
    pub fn ui(&mut self, ui: &mut egui::Ui, mut drag: impl FnMut(&egui::Ui, &egui::Response, &std::path::Path)) -> Option<usize> {
        let ctx = ui.ctx().clone();
        while let Ok((p, img)) = self.rx.try_recv() {
            let t = match img {
                Some(img) => Thumb::Ready(ctx.load_texture(format!("thumb {}", p.display()), img, TextureOptions::LINEAR)),
                None => Thumb::Failed,
            };
            self.thumbs.insert(p, t);
        }
        let th = crate::theme::c();
        let cell = vec2(HEIGHT * 1.4, HEIGHT);
        let gap = 6.0;
        let mut clicked = None;
        let mut wanted = Vec::new();
        let center = std::mem::take(&mut self.center);
        // The strip only goes sideways: a plain mouse wheel over it scrolls it
        // along (egui's own horizontal scrolling only listens to Shift+wheel).
        let strip = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), cell.y + 12.0));
        if ui.rect_contains_pointer(strip) {
            ui.input_mut(|i| {
                let d = i.smooth_scroll_delta;
                i.smooth_scroll_delta = vec2(d.x + d.y, 0.0);
            });
        }
        egui::ScrollArea::horizontal().id_salt("thumb_strip").auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (i, p) in self.pictures.iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(cell, Sense::click_and_drag());
                    if i == self.current && center {
                        ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    }
                    if !ui.is_rect_visible(rect.expand(cell.x * 4.0)) {
                        continue;
                    }
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 0.0, th.header);
                    match self.thumbs.get(p) {
                        Some(Thumb::Ready(tex)) => {
                            let size = tex.size_vec2();
                            let scale = (cell.x / size.x).min(cell.y / size.y);
                            let shown = Rect::from_center_size(rect.center(), size * scale);
                            let tint = if i == self.current || r.hovered() { egui::Color32::WHITE } else { egui::Color32::from_gray(170) };
                            painter.image(tex.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                        }
                        Some(Thumb::Failed) => {
                            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(18.0), th.dim);
                        }
                        Some(Thumb::Waiting) => {}
                        None => wanted.push((i.abs_diff(self.current), p.clone())),
                    }
                    if i == self.current {
                        painter.rect_stroke(rect, 0.0, Stroke::new(2.0_f32, th.accent), egui::StrokeKind::Inside);
                    }
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    crate::a11y::row(&r, || name.clone(), Some(i == self.current));
                    drag(ui, &r, p);
                    if r.on_hover_text(&name).clicked() {
                        clicked = Some(i);
                    }
                }
            });
        });
        if !wanted.is_empty() {
            self.ask_for(wanted);
        }
        if self.thumbs.values().any(|t| matches!(t, Thumb::Waiting)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        clicked
    }

    /// Queues thumbnails, nearest the one shown first, and starts workers as needed.
    fn ask_for(&mut self, mut wanted: Vec<(usize, PathBuf)>) {
        // Furthest first: workers take from the end.
        wanted.sort_by_key(|w| std::cmp::Reverse(w.0));
        {
            let mut q = self.queue.lock().unwrap();
            for (_, p) in wanted {
                self.thumbs.insert(p.clone(), Thumb::Waiting);
                q.push(p);
            }
        }
        let mut busy = self.busy.lock().unwrap();
        while *busy < WORKERS {
            *busy += 1;
            let (queue, busy_count, tx) = (self.queue.clone(), self.busy.clone(), self.tx.clone());
            std::thread::spawn(move || loop {
                let next = queue.lock().unwrap().pop();
                let Some(p) = next else {
                    *busy_count.lock().unwrap() -= 1;
                    return;
                };
                if tx.send((p.clone(), make(&p))).is_err() {
                    // The viewer was closed.
                    return;
                }
            });
        }
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        // Workers stop at their next picture.
        self.queue.lock().unwrap().clear();
    }
}

/// A thumbnail of the picture at `p`, at most `MADE` pixels high: the shared
/// one other programs made if it's current (see `thumb_cache.rs`), otherwise
/// made here and shared in turn.
fn make(p: &Path) -> Option<ColorImage> {
    let cache = crate::thumb_cache::base();
    let shared = match &cache {
        Some(c) => crate::thumb_cache::read(c, p),
        None => None,
    };
    let shared = match shared {
        Some(t) => t,
        None => {
            let img = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok()?;
            let side = crate::thumb_cache::SIDE;
            let t = if img.width() > side || img.height() > side { img.thumbnail(side, side) } else { img }.to_rgba8();
            if let Some(c) = &cache {
                crate::thumb_cache::write(c, p, &t);
            }
            t
        }
    };
    let small = image::DynamicImage::ImageRgba8(shared).thumbnail(MADE * 3 / 2, MADE).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_come_nearest_first_and_clicks_pick() {
        let dir = std::env::temp_dir().join(format!("duopane-thumbs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut pictures = Vec::new();
        for i in 0..5 {
            let p = dir.join(format!("{i}.png"));
            image::RgbaImage::from_pixel(400, 300, image::Rgba([i * 50, 0, 0, 255])).save(&p).unwrap();
            pictures.push(p);
        }
        std::fs::write(dir.join("broken.png"), b"not a picture").unwrap();
        pictures.push(dir.join("broken.png"));
        let mut s = Strip::new(dir.clone(), pictures.clone(), 2);
        let ctx = egui::Context::default();
        let frame = |s: &mut Strip, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200.0, 200.0))), events, ..Default::default() };
            let mut got = None;
            ctx.run_ui(input, |ui| got = s.ui(ui, |_, _, _| {})).drop_without_applying_deltas();
            got
        };
        let t = std::time::Instant::now();
        while s.thumbs.len() < pictures.len() || s.thumbs.values().any(|t| matches!(t, Thumb::Waiting)) {
            frame(&mut s, vec![]);
            assert!(t.elapsed() < std::time::Duration::from_secs(10), "thumbnails never came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        match &s.thumbs[&pictures[2]] {
            Thumb::Ready(tex) => assert_eq!(tex.size(), [213, 160], "scaled to fit, shape kept"),
            _ => panic!("no thumbnail"),
        }
        assert!(matches!(s.thumbs[&pictures[5]], Thumb::Failed));
        // A click on the first one picks it.
        let at = pos2(10.0, 30.0);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut s, vec![egui::Event::PointerMoved(at), button(true)]);
        assert_eq!(frame(&mut s, vec![button(false)]), Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A plain (up-and-down) mouse wheel over the strip scrolls it sideways.
    #[test]
    fn the_wheel_scrolls_the_strip() {
        let pictures: Vec<PathBuf> = (0..40).map(|i| PathBuf::from(format!("/nowhere/duopane-wheel/{i}.png"))).collect();
        let mut s = Strip::new(PathBuf::from("/nowhere/duopane-wheel"), pictures, 0);
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |s: &mut Strip, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 200.0))), events, time: Some(time), ..Default::default() };
            let mut got = None;
            ctx.run_ui(input, |ui| got = s.ui(ui, |_, _, _| {})).drop_without_applying_deltas();
            got
        };
        let at = pos2(10.0, 30.0);
        frame(&mut s, vec![egui::Event::PointerMoved(at)]);
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -600.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() };
        frame(&mut s, vec![wheel]);
        for _ in 0..60 {
            frame(&mut s, vec![]);
        }
        // What's under the pointer at the far left is now further along.
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut s, vec![button(true)]);
        let picked = frame(&mut s, vec![button(false)]);
        assert!(picked.is_some_and(|i| i > 0), "still at the start: {picked:?}");
    }

    /// The slideshow counts from when a picture shows (not while it loads),
    /// moves on after the delay, and goes round to the first after the last.
    #[test]
    fn the_slideshow_waits_its_turn() {
        let pictures: Vec<PathBuf> = (0..3).map(|i| PathBuf::from(format!("/p/{i}.jpg"))).collect();
        let mut s = Strip::new("/p".into(), pictures.clone(), 1);
        s.delay = 2.0;
        assert_eq!(s.slideshow_due(10.0, true), Err(None), "not started");
        s.slideshow = true;
        assert_eq!(s.slideshow_due(10.0, false), Err(None), "still loading: not counting");
        assert_eq!(s.slideshow_due(11.0, true), Err(Some(2.0)), "counts from here");
        assert_eq!(s.slideshow_due(12.5, true), Err(Some(0.5)));
        assert_eq!(s.slideshow_due(13.0, true), Ok(2));
        s.update(pictures.clone(), 2);
        assert_eq!(s.slideshow_due(13.5, true), Err(Some(2.0)), "the next one gets its own time");
        assert_eq!(s.slideshow_due(15.5, true), Ok(0), "round to the first");
        s.update(vec![pictures[0].clone()], 0);
        assert_eq!(s.slideshow_due(20.0, true), Err(None), "one picture: nothing to show next");
    }
}
