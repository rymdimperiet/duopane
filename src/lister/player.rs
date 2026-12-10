//! Music and video.

use super::*;

/// Draws the player, with the playlist beside it when there is one; returns
/// a new volume when the slider moved, and a song to play: the one clicked in
/// the list, or the next when this one has ended.
pub(super) fn media_ui(ui: &mut egui::Ui, ctx: &egui::Context, m: &mut MediaView, volume: f32, mut list: Option<&mut crate::playlist::Playlist>) -> (Option<f32>, Option<usize>) {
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
    // Played to the end: on to the next song by the play mode, if there is one.
    if std::mem::take(&mut m.player.ended) {
        play = list.as_deref_mut().and_then(|l| l.next());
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
    // How it goes on when a song ends (R): an icon, with the words as its
    // tooltip (and the words on the button if the icon font is missing).
    if let Some(l) = list {
        use crate::playlist::PlayMode;
        let (icon, name) = match l.mode {
            PlayMode::InOrder => (crate::icons::PLAY_IN_ORDER, tr!("lister-play-in-order")),
            PlayMode::Repeat => (crate::icons::PLAY_REPEAT, tr!("lister-play-repeat")),
            PlayMode::Shuffle => (crate::icons::PLAY_SHUFFLE, tr!("lister-play-shuffle")),
        };
        let text = match theme::icon_font(ctx, 20.0) {
            Some(font) => egui::RichText::new(icon.to_string()).font(font),
            None => egui::RichText::new(name.as_str()),
        };
        let r = cui.add(egui::Button::new(text).min_size(vec2(40.0, 32.0))).on_hover_text(format!("{name}  R\n{}", tr!("lister-play-mode-tip")));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if r.clicked() {
            l.mode = l.mode.next();
        }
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
