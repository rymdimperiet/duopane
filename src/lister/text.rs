//! Text and Markdown: drawing, wrapping, selecting with the mouse, and the minimap.

use super::*;

impl Lister {
    /// The line at the top of the text as shown.
    pub(super) fn top_line(&self) -> usize {
        let row = (self.offset / self.row_h_guess()).round() as usize;
        match &self.wrap_rows {
            Some((_, rows)) if self.wrap => rows.get(row).map_or(0, |r| r.0),
            _ => row,
        }
    }

    pub(super) fn row_h_guess(&self) -> f32 {
        // text_ui's row height, with egui's spacing between rows (without it,
        // a jump far down the file lands short of the line).
        LAST_ROW_H.with(|r| r.get())
    }

    pub(super) fn row_of(&self, line: usize, col: usize) -> usize {
        row_for(self.wrap_rows.as_ref().filter(|_| self.wrap).map(|(_, r)| r.as_slice()), line, col)
    }

    /// Markdown as a readable page, centred, at most about 900 points wide.
    pub(super) fn markdown_ui(&mut self, ui: &mut egui::Ui) {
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

    pub(super) fn text_ui(&mut self, ui: &mut egui::Ui) {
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
    pub(super) fn mouse_select(&mut self, ui: &egui::Ui, press: Option<u8>, inner: Rect) {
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
    pub(super) fn char_at(&self, pos: egui::Pos2) -> Option<(usize, usize)> {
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
    pub(super) fn map_ui(&mut self, ui: &mut egui::Ui, rect: Rect, row_h: f32) {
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
pub(super) const MAP_W: f32 = 110.0;

pub(super) const MAP_MIN_W: f32 = 50.0;

pub(super) const MAP_ROW: f32 = 2.0;

pub(super) fn sel_color() -> Color32 {
    theme::c().selected.gamma_multiply(0.55)
}

/// The minimap's blocks for a piece of a line that starts at character `from`:
/// each run of non-blank characters within [a, end), as a character range.
pub(super) fn runs(piece: &str, from: usize, a: usize, end: usize) -> Vec<(usize, usize)> {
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
pub(super) fn wrap_lines(lines: &[String], cols: usize) -> Vec<(usize, usize, usize)> {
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
pub(super) fn row_for(wrap_rows: Option<&[(usize, usize, usize)]>, line: usize, col: usize) -> usize {
    match wrap_rows {
        Some(rows) => rows.partition_point(|&(l, a, _)| (l, a) <= (line, col)).saturating_sub(1),
        None => line,
    }
}

/// The word around character `col`: letters, digits and underscores, or just
/// the one character if it's none of those.
pub(super) fn word_at(line: &str, col: usize) -> (usize, usize) {
    let chars: Vec<char> = line.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let at = if col < chars.len() && word(chars[col]) { col } else if col > 0 && col <= chars.len() && word(chars[col - 1]) { col - 1 } else { return (col.min(chars.len()), (col + 1).min(chars.len())) };
    let a = chars[..at].iter().rposition(|&c| !word(c)).map_or(0, |i| i + 1);
    let b = chars[at..].iter().position(|&c| !word(c)).map_or(chars.len(), |i| at + i);
    (a, b)
}

/// The text from `from` to `to` (in either order), lines joined with newlines.
pub(super) fn selected_text(lines: &[String], (from, to): ((usize, usize), (usize, usize))) -> String {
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

/// Builds the coloured text for characters [a, b) of one line; `picked` is the
/// part of the line that's selected.
#[allow(clippy::too_many_arguments)]
pub(super) fn line_job(doc: &TextDoc, line: usize, a: usize, b: usize, font: &FontId, default: Color32, hit: Option<((usize, usize), usize)>, picked: Option<(usize, usize)>) -> LayoutJob {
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

pub(super) fn slice_chars(s: &str, a: usize, b: usize) -> &str {
    let mut it = s.char_indices().map(|(i, _)| i).chain(std::iter::once(s.len()));
    let start = it.clone().nth(a).unwrap_or(s.len());
    let end = it.nth(b).unwrap_or(s.len());
    &s[start..end.max(start)]
}
