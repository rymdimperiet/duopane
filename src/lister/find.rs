//! Finding text (Ctrl+F) in text, Markdown and PDFs.

use super::*;

impl Lister {
    pub(super) fn open_find(&mut self) {
        match &mut self.find {
            Some(f) => f.focus = true,
            None => self.find = Some(Find { focus: true, ..Default::default() }),
        }
    }

    /// Opens with `text` found and marked, starting at `line` (from 0).
    pub fn show_found(&mut self, line: usize, text: String) {
        self.found = Some((line, text));
    }

    /// The next match (or with `back`, the previous one), going round at the ends.
    pub(super) fn find_step(&mut self, back: bool) {
        match self.content {
            Content::Pdf(_) => self.pdf_find_step(back),
            Content::Markdown { .. } => self.markdown_find_step(back),
            _ => self.text_find(None, back),
        }
    }

    #[cfg(test)]
    pub(super) fn find_next(&mut self) {
        self.find_step(false)
    }

    /// Markdown and web pages: egui_commonmark finds and marks the text in what
    /// it shows (not in links or markup), and scrolls to it.
    pub(super) fn markdown_find_step(&mut self, back: bool) {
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
    pub(super) fn pdf_find_step(&mut self, back: bool) {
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
    pub(super) fn text_find(&mut self, from: Option<(usize, usize)>, back: bool) {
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
}

/// Where `q` (already lower case) is in the lines, ignoring case: (line, column
/// in characters), in order.
pub(super) fn find_all(lines: &[String], q: &str) -> Vec<(usize, usize)> {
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
