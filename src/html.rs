//! HTML turned into Markdown, so the lister (F3) can show a web page through its
//! Markdown view: headings, paragraphs, lists, links, pictures, tables, quotes
//! and code. Scripts, styles and layout are left out; it's for reading, not a
//! browser. Forgiving like browsers are: unclosed tags and stray `<` are fine.

/// Tags whose contents are never shown.
const HIDDEN: &[&str] = &["head", "script", "style", "noscript", "template", "svg", "iframe", "object", "select", "textarea", "canvas"];
/// Tags with no closing tag.
const VOID: &[&str] = &["br", "hr", "img", "input", "meta", "link", "area", "base", "col", "embed", "source", "track", "wbr", "param"];
/// Tags that start a new paragraph.
const BLOCKS: &[&str] = &[
    "p", "div", "section", "article", "header", "footer", "main", "nav", "aside", "figure", "figcaption", "dl", "dt", "dd",
    "address", "form", "fieldset", "details", "summary", "center", "body", "html",
];

struct List {
    ordered: bool,
    count: usize,
}

enum Frame {
    Root,
    Cell,
    Quote,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<String>>,
}

struct Conv {
    /// Where text goes: the page, a table cell or a quote (indented afterwards).
    out: Vec<(Frame, String)>,
    lists: Vec<List>,
    tables: Vec<Table>,
    links: Vec<Option<String>>,
    pre: bool,
    /// Inside inline code, where Markdown shows backslashes as they are.
    code: usize,
}

pub fn to_markdown(html: &str) -> String {
    let mut c = Conv { out: vec![(Frame::Root, String::new())], lists: Vec::new(), tables: Vec::new(), links: Vec::new(), pre: false, code: 0 };
    let mut rest = html;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            c.text(rest);
            break;
        };
        c.text(&rest[..lt]);
        rest = &rest[lt..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.find("-->").map_or("", |i| &after[i + 3..]);
            continue;
        }
        let Some(tag) = parse_tag(rest) else {
            // A lone "<" is text.
            c.text("<");
            rest = &rest[1..];
            continue;
        };
        rest = &rest[tag.len..];
        if c.pre && !(tag.closing && tag.name == "pre") {
            if tag.name == "br" {
                c.push("\n");
            }
            continue;
        }
        if !tag.closing && HIDDEN.contains(&tag.name.as_str()) {
            // Skip to the matching end tag (not nested: none of these nest in practice,
            // and script text may hold anything).
            let end = format!("</{}", tag.name);
            rest = find_ci(rest, &end).map_or("", |i| {
                let after = &rest[i..];
                after.find('>').map_or("", |j| &after[j + 1..])
            });
            continue;
        }
        c.tag(&tag);
    }
    // Close whatever was left open.
    while c.out.len() > 1 {
        c.close_frame();
    }
    while !c.tables.is_empty() {
        c.end_table();
    }
    let (_, out) = c.out.pop().unwrap_or((Frame::Root, String::new()));
    out.trim().to_string() + "\n"
}

struct Tag {
    name: String,
    closing: bool,
    attrs: String,
    len: usize,
}

fn parse_tag(s: &str) -> Option<Tag> {
    let b = s.as_bytes();
    let mut i = 1;
    let closing = b.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    if b.get(i) == Some(&b'!') || b.get(i) == Some(&b'?') {
        // <!DOCTYPE …>, <?xml …?>
        let end = s.find('>')?;
        return Some(Tag { name: "!".into(), closing: false, attrs: String::new(), len: end + 1 });
    }
    let start = i;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-') {
        i += 1;
    }
    if i == start {
        return None;
    }
    let name = s[start..i].to_ascii_lowercase();
    // The end, skipping ">" inside quoted attribute values.
    let mut quote = None;
    let mut j = i;
    while j < b.len() {
        match (quote, b[j]) {
            (None, b'"' | b'\'') => quote = Some(b[j]),
            (Some(q), c) if c == q => quote = None,
            (None, b'>') => break,
            _ => {}
        }
        j += 1;
    }
    let attrs = s.get(i..j).unwrap_or("").trim_end_matches('/').to_string();
    Some(Tag { name, closing, attrs, len: (j + 1).min(s.len()) })
}

/// An attribute's value, entities decoded.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before_ok = at == 0 || lower.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = attrs[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let v = rest[1..].trim_start();
        let value = match v.chars().next() {
            Some(q @ ('"' | '\'')) => v[1..].split(q).next().unwrap_or(""),
            _ => v.split(|c: char| c.is_whitespace()).next().unwrap_or(""),
        };
        return Some(decode(value));
    }
    None
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    hay.to_ascii_lowercase().find(needle)
}

impl Conv {
    fn buf(&mut self) -> &mut String {
        &mut self.out.last_mut().expect("root frame").1
    }

    fn push(&mut self, s: &str) {
        self.buf().push_str(s);
    }

    fn in_cell(&self) -> bool {
        matches!(self.out.last(), Some((Frame::Cell, _)))
    }

    fn text(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let text = decode(raw);
        if self.pre {
            self.push(&text);
            return;
        }
        let mut s = String::with_capacity(text.len());
        let mut space = false;
        for ch in text.chars() {
            if ch.is_whitespace() && ch != '\u{a0}' {
                space = true;
                continue;
            }
            if space {
                s.push(' ');
                space = false;
            }
            if self.code == 0 && matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|') {
                s.push('\\');
            }
            s.push(ch);
        }
        if space {
            s.push(' ');
        }
        let buf = self.buf();
        let s = if buf.is_empty() || buf.ends_with(char::is_whitespace) { s.trim_start() } else { &s };
        buf.push_str(s);
    }

    /// Starts a new paragraph (inside a list item or table cell: just a space).
    fn block(&mut self) {
        let in_flow = !self.lists.is_empty() || self.in_cell();
        let buf = self.buf();
        while buf.ends_with(' ') {
            buf.pop();
        }
        if buf.is_empty() {
            return;
        }
        if in_flow {
            if !buf.ends_with(char::is_whitespace) {
                buf.push(' ');
            }
            return;
        }
        while !buf.ends_with("\n\n") {
            buf.push('\n');
        }
    }

    fn close_frame(&mut self) {
        let Some((frame, text)) = self.out.pop() else { return };
        match frame {
            Frame::Root => self.out.push((Frame::Root, text)),
            Frame::Cell => {
                let cell = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if let Some(row) = self.tables.last_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(cell);
                }
            }
            Frame::Quote => {
                self.block();
                let quoted: Vec<String> = text.trim().lines().map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }).collect();
                self.push(&quoted.join("\n"));
                self.block();
            }
        }
    }

    fn end_table(&mut self) {
        if self.in_cell() {
            self.close_frame();
        }
        let Some(t) = self.tables.pop() else { return };
        let rows: Vec<Vec<String>> = t.rows.into_iter().filter(|r| !r.is_empty()).collect();
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let line = |r: &[String]| {
            let cells: Vec<&str> = (0..cols).map(|i| r.get(i).map_or("", String::as_str)).collect();
            format!("| {} |", cells.join(" | "))
        };
        let mut md = vec![line(&rows[0]), format!("|{}", " --- |".repeat(cols))];
        md.extend(rows[1..].iter().map(|r| line(r)));
        if self.in_cell() {
            // A table in a table: its cells' text, flattened.
            let flat = rows.iter().flatten().cloned().collect::<Vec<_>>().join(" ");
            self.text(&flat);
            return;
        }
        self.block();
        self.push(&md.join("\n"));
        self.block();
    }

    fn list_item(&mut self) {
        let depth = self.lists.len();
        let Some(list) = self.lists.last_mut() else {
            self.push("- ");
            return;
        };
        list.count += 1;
        let marker = if list.ordered { format!("{}. ", list.count) } else { "- ".to_string() };
        let buf = self.buf();
        while buf.ends_with(' ') {
            buf.pop();
        }
        if !buf.is_empty() && !buf.ends_with('\n') {
            buf.push('\n');
        }
        buf.push_str(&"    ".repeat(depth - 1));
        buf.push_str(&marker);
    }

    fn tag(&mut self, t: &Tag) {
        let name = t.name.as_str();
        if t.closing {
            match name {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.block(),
                "ul" | "ol" => {
                    self.lists.pop();
                    if self.lists.is_empty() {
                        self.block();
                    }
                }
                "a" => {
                    if let Some(Some(href)) = self.links.pop() {
                        self.push(&format!("]({href})"));
                    }
                }
                "strong" | "b" => self.push("**"),
                "em" | "i" => self.push("*"),
                "del" | "s" | "strike" => self.push("~~"),
                "code" | "kbd" | "samp" => {
                    self.code = self.code.saturating_sub(1);
                    self.push("`");
                }
                "pre" => {
                    self.pre = false;
                    if !self.buf().ends_with('\n') {
                        self.push("\n");
                    }
                    self.push("```");
                    self.block();
                }
                "blockquote" => {
                    if matches!(self.out.last(), Some((Frame::Quote, _))) {
                        self.close_frame();
                    }
                }
                "td" | "th" => {
                    if self.in_cell() {
                        self.close_frame();
                    }
                }
                "table" => self.end_table(),
                _ if BLOCKS.contains(&name) => self.block(),
                _ => {}
            }
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block();
                if self.lists.is_empty() && !self.in_cell() {
                    let level = (name.as_bytes()[1] - b'0') as usize;
                    self.push(&format!("{} ", "#".repeat(level)));
                }
            }
            "br" => {
                if self.in_cell() {
                    self.push(" ");
                } else {
                    self.push("  \n");
                }
            }
            "hr" => {
                self.block();
                self.push("---");
                self.block();
            }
            "ul" | "ol" => {
                if self.lists.is_empty() {
                    self.block();
                }
                let start = attr(&t.attrs, "start").and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
                self.lists.push(List { ordered: name == "ol", count: start.saturating_sub(1) });
            }
            "li" => self.list_item(),
            "a" => {
                let href = attr(&t.attrs, "href").filter(|h| !h.is_empty() && !h.starts_with('#') && !h.starts_with("javascript:"));
                if href.is_some() {
                    self.push("[");
                }
                self.links.push(href.map(|h| h.replace(' ', "%20")));
            }
            "img" => {
                if let Some(src) = attr(&t.attrs, "src").filter(|s| !s.starts_with("data:")) {
                    let alt = attr(&t.attrs, "alt").unwrap_or_default().replace(['[', ']'], "");
                    self.push(&format!("![{alt}]({})", src.replace(' ', "%20")));
                }
            }
            "strong" | "b" => self.push("**"),
            "em" | "i" => self.push("*"),
            "del" | "s" | "strike" => self.push("~~"),
            "code" | "kbd" | "samp" => {
                self.code += 1;
                self.push("`");
            }
            "pre" => {
                self.block();
                self.push("```\n");
                self.pre = true;
            }
            "blockquote" => {
                self.block();
                self.out.push((Frame::Quote, String::new()));
            }
            "table" => {
                self.block();
                self.tables.push(Table::default());
            }
            "tr" => {
                if self.in_cell() {
                    self.close_frame();
                }
                if let Some(t) = self.tables.last_mut() {
                    t.rows.push(Vec::new());
                }
            }
            "td" | "th" => {
                if self.in_cell() {
                    self.close_frame();
                }
                if let Some(t) = self.tables.last_mut() {
                    if t.rows.is_empty() {
                        t.rows.push(Vec::new());
                    }
                    self.out.push((Frame::Cell, String::new()));
                }
            }
            _ if BLOCKS.contains(&name) => self.block(),
            _ if VOID.contains(&name) => {}
            _ => {}
        }
    }
}

/// Character references: the common named ones and all numeric ones.
fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '#')).map(|e| e + 1);
        let Some(end) = end.filter(|&e| e > 1 && rest.as_bytes().get(e) == Some(&b';')) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let ch = if let Some(num) = name.strip_prefix('#') {
            let n = match num.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => num.parse().ok(),
            };
            n.and_then(char::from_u32).map(String::from)
        } else {
            named(name).map(String::from)
        };
        match ch {
            Some(c) => {
                out.push_str(&c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "shy" => "",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "hellip" => "…",
        "mdash" => "—",
        "ndash" => "–",
        "laquo" => "«",
        "raquo" => "»",
        "ldquo" => "“",
        "rdquo" => "”",
        "lsquo" => "‘",
        "rsquo" => "’",
        "bull" => "•",
        "middot" => "·",
        "times" => "×",
        "divide" => "÷",
        "euro" => "€",
        "pound" => "£",
        "deg" => "°",
        "plusmn" => "±",
        "sect" => "§",
        "para" => "¶",
        "larr" => "←",
        "rarr" => "→",
        "uarr" => "↑",
        "darr" => "↓",
        "auml" => "ä",
        "ouml" => "ö",
        "uuml" => "ü",
        "aring" => "å",
        "Auml" => "Ä",
        "Ouml" => "Ö",
        "Uuml" => "Ü",
        "Aring" => "Å",
        "eacute" => "é",
        "egrave" => "è",
        "szlig" => "ß",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page() {
        let html = r#"<!DOCTYPE html><html><head><title>T</title><style>p { color: red }</style>
            <script>if (a < b) { document.write("<p>no</p>") }</script></head>
            <body><h1>Hello &amp; welcome</h1>
            <p>Some <b>bold</b>, <em>slanted</em> and <a href="https://example.com/a b">linked</a> text,
               spread   over lines.<br>New line.</p>
            <!-- a comment <p>hidden</p> -->
            <ul><li>One</li><li>Two<ol><li>Two a</li></ol></li></ul>
            <img src="pic.png" alt="A [pic]">
            <pre>  keep
   spacing &lt;3</pre>
            <table><tr><th>Name</th><th>Size</th></tr><tr><td>a.txt</td><td>1 | 2</td></tr></table>
            <blockquote><p>Quoted</p></blockquote>
            <p>1 &lt; 2 * 3 &#8364; &#x41;</body></html>"#;
        let md = to_markdown(html);
        let want = "# Hello & welcome

Some **bold**, *slanted* and [linked](https://example.com/a%20b) text, spread over lines.
New line.

- One
- Two
    1. Two a

![A pic](pic.png)

```
  keep
   spacing <3
```

| Name | Size |
| --- | --- |
| a.txt | 1 \\| 2 |

> Quoted

1 \\< 2 \\* 3 € A
";
        // The two spaces before a line break are easy to lose in an editor; spell them out.
        let want = want.replace("lines.\nNew", "lines.  \nNew");
        assert_eq!(md, want, "\n{md}");
    }

    #[test]
    fn broken_html_is_fine() {
        assert_eq!(to_markdown("a < b <p>c <b>d"), "a \\< b\n\nc **d\n");
        assert_eq!(to_markdown("<table><td>x<td>y</table>"), "| x | y |\n| --- | --- |\n");
        assert_eq!(attr(r#" class="x" href='y z' "#, "href").as_deref(), Some("y z"));
    }
}
