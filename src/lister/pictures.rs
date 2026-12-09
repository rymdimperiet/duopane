//! Pictures and PDFs: zooming, scrolling, and dragging them out as files.

use super::*;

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
pub(super) fn zoom_offset(img: Vec2, (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let layout = |s: f32, view: Vec2| {
        let content = (img * s).max(view);
        ((content - img * s) / 2.0, content)
    };
    zoom_offset_in(layout, (view0, at0), (view1, at1), offset, s0, s1)
}

/// The same for a PDF page: centred across, and from `PDF_PAD` below the top
/// with as much under it, however short it is.
pub(super) fn pdf_zoom_offset(img: Vec2, (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let layout = |s: f32, view: Vec2| {
        let content = vec2((img.x * s).max(view.x), img.y * s + 2.0 * PDF_PAD);
        (vec2((content.x - img.x * s) / 2.0, PDF_PAD), content)
    };
    zoom_offset_in(layout, (view0, at0), (view1, at1), offset, s0, s1)
}

/// `layout(scale, view)` is where the page's corner sits in the scrolled
/// content, and the content's size.
pub(super) fn zoom_offset_in(layout: impl Fn(f32, Vec2) -> (Vec2, Vec2), (view0, at0): (Vec2, Vec2), (view1, at1): (Vec2, Vec2), offset: Vec2, s0: f32, s1: f32) -> Vec2 {
    let (corner0, _) = layout(s0, view0);
    let (corner1, content1) = layout(s1, view1);
    // The spot in the page's own pixels, then where it lands at the new scale.
    let spot = (offset + at0 - corner0) / s0;
    let to = corner1 + spot * s1 - at1;
    to.clamp(Vec2::ZERO, (content1 - view1).max(Vec2::ZERO))
}

/// Room above and below a PDF page.
pub(super) const PDF_PAD: f32 = 12.0;

pub(super) fn image_ui(ui: &mut egui::Ui, tex: &TextureHandle, zoom: &mut Option<f32>, fit: &mut f32, scroll: &mut Scroll, path: &Path) {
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

pub(super) fn pdf_ui(ui: &mut egui::Ui, ctx: &egui::Context, pdf: &mut PdfView, path: &Path, zoom: &mut Option<f32>, fit: &mut f32, scroll: &mut Scroll) {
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
