//! The text inside documents that aren't plain text, so Find files can search
//! them and the viewer can show where: PDFs through `pdftotext` (from poppler,
//! which the viewer uses for PDFs anyway), and Word, Excel, PowerPoint and
//! LibreOffice files, which are zip files of XML.

use std::io::Read;
use std::path::Path;
use std::process::Command;

/// Office files whose text is in these parts of the zip ("*" for numbered ones).
const PARTS: &[(&str, &[&str])] = &[
    ("docx", &["word/document.xml"]),
    ("xlsx", &["xl/sharedStrings.xml"]),
    ("pptx", &["ppt/slides/slide*.xml"]),
    ("odt", &["content.xml"]),
    ("ods", &["content.xml"]),
    ("odp", &["content.xml"]),
];

/// Read no more than this of any one part (a zip can unpack to far more than it holds).
const MAX_PART: u64 = 64 << 20;

fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_document(path: &Path) -> bool {
    let e = ext(path);
    e == "pdf" || PARTS.iter().any(|(x, _)| *x == e)
}

/// The document's text, a line per paragraph (PDFs: laid out as on the page,
/// the same lines the viewer shows). None when it can't be read.
pub fn text(path: &Path) -> Option<String> {
    let e = ext(path);
    if e == "pdf" {
        let out = Command::new("pdftotext").args(["-q", "-layout"]).arg(path).arg("-").output().ok()?;
        return out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let parts = PARTS.iter().find(|(x, _)| *x == e)?.1;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
    let mut names: Vec<String> = z
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| parts.iter().any(|p| matches_part(p, n)))
        .collect();
    // slide2 before slide10.
    names.sort_by_key(|n| (n.len(), n.clone()));
    if names.is_empty() {
        return None;
    }
    let mut text = String::new();
    for n in names {
        let mut xml = String::new();
        z.by_name(&n).ok()?.take(MAX_PART).read_to_string(&mut xml).ok()?;
        text += &xml_text(&xml);
    }
    Some(text)
}

fn matches_part(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        Some((a, b)) => name.len() > a.len() + b.len() && name.starts_with(a) && name.ends_with(b) && name[a.len()..name.len() - b.len()].bytes().all(|c| c.is_ascii_digit()),
        None => name == pattern,
    }
}

/// The text of Office XML: tags dropped, a new line after each paragraph
/// (and table cell or spreadsheet string), entities turned back into characters.
fn xml_text(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() / 4);
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        out += &unescape(&rest[..lt]);
        let Some(gt) = rest[lt..].find('>') else { break };
        let tag = &rest[lt + 1..lt + gt];
        let name = tag.trim_end_matches('/').split_whitespace().next().unwrap_or("");
        match name {
            // Ends of paragraphs, headings, spreadsheet strings and cells.
            "/w:p" | "/a:p" | "/text:p" | "/text:h" | "/si" | "/table:table-cell" => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            "w:br" | "a:br" | "text:line-break" => out.push('\n'),
            "w:tab" | "text:tab" => out.push('\t'),
            "text:s" => out.push(' '),
            _ => {}
        }
        rest = &rest[lt + gt + 1..];
    }
    out += &unescape(rest);
    out
}

pub(crate) fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out += &rest[..amp];
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|&i| i <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let entity = &after[..semi];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A zip with these files in it, as Office saves its documents.
    pub(crate) fn office_file(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn text_out_of_office_files() {
        let dir = std::env::temp_dir().join(format!("duopane-docs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let docx = dir.join("letter.docx");
        office_file(&docx, &[
            ("[Content_Types].xml", "<Types/>"),
            ("word/document.xml", r#"<w:document><w:body><w:p><w:r><w:t>Dear Ann,</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Fish &amp; chips</w:t><w:tab/><w:t>at 5</w:t></w:r></w:p></w:body></w:document>"#),
        ]);
        assert_eq!(text(&docx).unwrap(), "Dear Ann,\nFish & chips\tat 5\n");
        let pptx = dir.join("talk.pptx");
        office_file(&pptx, &[
            ("ppt/slides/slide10.xml", "<p:sld><a:p><a:r><a:t>Last</a:t></a:r></a:p></p:sld>"),
            ("ppt/slides/slide2.xml", "<p:sld><a:p><a:r><a:t>Second</a:t></a:r></a:p></p:sld>"),
            ("ppt/slides/_rels/slide2.xml.rels", "<Relationships/>"),
        ]);
        assert_eq!(text(&pptx).unwrap(), "Second\nLast\n");
        let odt = dir.join("notes.odt");
        office_file(&odt, &[("content.xml", "<office:text><text:h>Plan</text:h><text:p>one<text:s/>two&#x2013;three</text:p></office:text>")]);
        assert_eq!(text(&odt).unwrap(), "Plan\none two–three\n");
        assert!(is_document(Path::new("a.PDF")) && !is_document(Path::new("a.txt")));
        // Not a zip at all: nothing, rather than a mess.
        let fake = dir.join("fake.docx");
        std::fs::write(&fake, "plain text").unwrap();
        assert!(text(&fake).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
