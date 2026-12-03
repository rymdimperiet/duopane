//! Ctrl+F in a PDF (F3): the words on each page and where they are, from
//! poppler's `pdftotext -bbox`, so a match can be marked on the page itself.

use eframe::egui::{pos2, vec2, Rect, Vec2};
use std::path::Path;
use std::process::Command;

pub struct Page {
    /// In PDF points, as the word boxes are.
    pub size: Vec2,
    pub words: Vec<(String, Rect)>,
}

/// One place the text was found: the page (from 1) and the boxes of the words it covers.
pub type Hit = (usize, Vec<Rect>);

/// Every page's words. None when `pdftotext` is missing or the file won't read.
pub fn read(path: &Path) -> Option<Vec<Page>> {
    let out = Command::new("pdftotext").args(["-q", "-bbox"]).arg(path).arg("-").output().ok()?;
    out.status.success().then(|| parse(&String::from_utf8_lossy(&out.stdout)))
}

fn attr(tag: &str, name: &str) -> f32 {
    let key = format!("{name}=\"");
    tag.find(&key).and_then(|i| tag[i + key.len()..].split('"').next()).and_then(|v| v.parse().ok()).unwrap_or(0.0)
}

fn parse(html: &str) -> Vec<Page> {
    let mut pages = Vec::new();
    for line in html.lines().map(str::trim) {
        if line.starts_with("<page ") {
            pages.push(Page { size: vec2(attr(line, "width"), attr(line, "height")), words: Vec::new() });
        } else if let (Some(rest), Some(page)) = (line.strip_prefix("<word "), pages.last_mut()) {
            let Some((tag, text)) = rest.split_once('>') else { continue };
            let text = text.strip_suffix("</word>").unwrap_or(text);
            let r = Rect::from_min_max(pos2(attr(tag, "xMin"), attr(tag, "yMin")), pos2(attr(tag, "xMax"), attr(tag, "yMax")));
            page.words.push((crate::docs::unescape(text), r));
        }
    }
    pages
}

/// Where `query` is (any case, across the spaces between words), page by page.
pub fn find(pages: &[Page], query: &str) -> Vec<Hit> {
    let q = query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        // The page's words joined by spaces, and where each one starts.
        let mut text = String::new();
        let mut starts = Vec::new();
        for (w, _) in &page.words {
            if !text.is_empty() {
                text.push(' ');
            }
            starts.push(text.len());
            text += &w.to_lowercase();
        }
        let word_at = |byte: usize| starts.partition_point(|&s| s <= byte).saturating_sub(1);
        for (at, m) in text.match_indices(&q) {
            let (a, b) = (word_at(at), word_at(at + m.len() - 1));
            hits.push((i + 1, page.words[a..=b].iter().map(|(_, r)| *r).collect()));
        }
    }
    hits
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PDF with a page for each of these lines of text.
    pub(crate) fn test_pdf(pages: &[&str]) -> Vec<u8> {
        let n = pages.len();
        // Objects: 1 catalog, 2 page list, 3 font, then a page and its contents for each.
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        for (i, text) in pages.iter().enumerate() {
            let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + 2 * i));
            objects.push(format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()));
        }
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = pdf.len();
        pdf += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for o in offsets {
            pdf += &format!("{o:010} 00000 n \n");
        }
        pdf += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
        pdf.into_bytes()
    }

    const BBOX: &str = r#"<doc>
  <page width="612.000000" height="792.000000">
    <word xMin="72.000000" yMin="711.256000" xMax="120.000000" yMax="723.256000">Harbour</word>
    <word xMin="124.000000" yMin="711.256000" xMax="170.000000" yMax="723.256000">budget</word>
    <word xMin="174.000000" yMin="711.256000" xMax="230.000000" yMax="723.256000">&amp;</word>
  </page>
  <page width="612.000000" height="792.000000">
    <word xMin="72.000000" yMin="100.000000" xMax="110.000000" yMax="112.000000">BUDGET</word>
  </page>
</doc>"#;

    #[test]
    fn words_found_on_their_pages() {
        let pages = parse(BBOX);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].size, vec2(612.0, 792.0));
        assert_eq!(pages[0].words[2].0, "&");
        let hits = find(&pages, "budget");
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), [1, 2], "any case");
        // Across two words, marking both.
        let hits = find(&pages, "bour  budg");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1, [Rect::from_min_max(pos2(72.0, 711.256), pos2(120.0, 723.256)), Rect::from_min_max(pos2(124.0, 711.256), pos2(170.0, 723.256))]);
        assert!(find(&pages, "nowhere").is_empty());
    }
}
