//! The viewer's keys.

use super::*;

/// How far the wheel pushes on past the end of a PDF page to turn it, in
/// points: one notch (a line of wheel counts as this much).
const WHEEL_TURN: f32 = 40.0;

impl Lister {
    pub(super) fn zoom_by(&mut self, f: f32) {
        let base = self.zoom.unwrap_or(self.fit);
        self.zoom = Some((base * f).clamp(0.05, 16.0));
    }

    pub(super) fn keys(&mut self, ctx: &egui::Context, volume: &mut f32) -> ListerAction {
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
        // The slideshow starts and stops.
        if let Some(s) = self.strip.as_mut().filter(|s| s.pictures.len() > 1) {
            if pressed(Key::S) {
                s.slideshow = !s.slideshow;
                s.shown_at = None;
                return ListerAction::None;
            }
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
                if pressed(Key::R) {
                    if let Some(p) = self.playlist.as_mut() {
                        p.mode = p.mode.next();
                    }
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
                // The wheel too, once it pushes on past the end: a notch more
                // than it took to get there, so reaching the end doesn't turn
                // the page by itself.
                let wheel: f32 = ctx.input(|i| {
                    i.events
                        .iter()
                        .map(|e| match e {
                            egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.ctrl && !modifiers.command => match unit {
                                egui::MouseWheelUnit::Point => delta.y,
                                egui::MouseWheelUnit::Line => delta.y * WHEEL_TURN,
                                egui::MouseWheelUnit::Page => delta.y * WHEEL_TURN * 10.0,
                            },
                            _ => 0.0,
                        })
                        .sum()
                });
                if wheel < 0.0 && s.at_bottom() && pdf.page < pdf.pages {
                    s.past_end = s.past_end.max(0.0) - wheel;
                    if s.past_end >= WHEEL_TURN {
                        pdf.page += 1;
                        s.past_end = 0.0;
                    }
                } else if wheel > 0.0 && s.at_top() && pdf.page > 1 {
                    s.past_end = s.past_end.min(0.0) - wheel;
                    if s.past_end <= -WHEEL_TURN {
                        pdf.page -= 1;
                        s.past_end = 0.0;
                        s.want = Some(vec2(s.offset.x, f32::MAX)); // its bottom
                    }
                } else if wheel != 0.0 {
                    s.past_end = 0.0;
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
}
