use super::*;

/// When a song plays to the end the next one in the list starts; after
/// the last, nothing.
#[test]
fn a_finished_song_goes_on_to_the_next() {
    let ctx = egui::Context::default();
    let tracks: Vec<PathBuf> = ["a.mp3", "b.mp3", "c.mp3"].iter().map(PathBuf::from).collect();
    let mut list = crate::playlist::Playlist::new(PathBuf::from("/nowhere"), tracks, 1);
    let mut m = MediaView { player: Player::failed(Path::new("b.mp3"), false, String::new()), tex: None, cover: None, cover_rx: None };
    let frame = |m: &mut MediaView, list: &mut crate::playlist::Playlist| {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0))), ..Default::default() };
        let mut play = None;
        ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| play = media_ui(ui, &ctx, m, 1.0, Some(list)).1);
        })
        .drop_without_applying_deltas();
        play
    };
    assert_eq!(frame(&mut m, &mut list), None, "still playing");
    m.player.ended = true;
    assert_eq!(frame(&mut m, &mut list), Some(2));
    list.current = 2;
    m.player.ended = true;
    assert_eq!(frame(&mut m, &mut list), None, "the last song");
}

/// Draws a big picture zoomed in, `frames` times, moving by keys between frames.
#[test]
fn arrows_move_round_a_zoomed_picture() {
    let ctx = egui::Context::default();
    let img = ColorImage::filled([400, 300], Color32::GRAY);
    let tex = ctx.load_texture("t", img, TextureOptions::LINEAR);
    let (mut zoom, mut fit, mut scroll) = (Some(4.0), 1.0, Scroll::default());
    let mut frame = |scroll: &mut Scroll| {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))), ..Default::default() };
        ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| image_ui(ui, &tex, &mut zoom, &mut fit, scroll, Path::new("x.png")));
        }).drop_without_applying_deltas();
    };
    frame(&mut scroll);
    assert!(scroll.max.x > 0.0 && scroll.max.y > 0.0, "1600×1200 doesn't fit in 800×600");
    assert!(scroll.at_top());
    scroll.by(vec2(0.0, scroll.step().y));
    scroll.by(vec2(scroll.step().x, 0.0));
    frame(&mut scroll);
    assert!(scroll.offset.y > 0.0 && scroll.offset.x > 0.0, "{:?}", scroll.offset);
    scroll.want = Some(vec2(0.0, f32::MAX));
    frame(&mut scroll);
    frame(&mut scroll);
    assert!(scroll.at_bottom(), "End reaches the bottom: {:?} of {:?}", scroll.offset, scroll.max);
    scroll.by(vec2(0.0, 1e6));
    assert!(scroll.want.unwrap().y <= scroll.max.y, "moves stay inside the picture");
}

/// ↓ at the bottom of a PDF page goes on to the top of the next; ↑ at the top
/// goes back to the bottom of the previous one.
/// Ctrl+F in Markdown finds the text as shown, not in links.
#[test]
fn finds_text_in_markdown() {
    let dir = std::env::temp_dir().join(format!("duopane-mdfind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.md");
    let mut md = String::from("# Budget\n\nSee [the plan](budget.html).\n\n");
    for i in 0..80 {
        md += &format!("Line {i}.\n\n");
    }
    md += "The budget is due.\n";
    std::fs::write(&path, md).unwrap();
    let ctx = egui::Context::default();
    let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
    let mut vol = 1.0;
    let mut frame = |l: &mut Lister| {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        }).drop_without_applying_deltas();
    };
    let t = std::time::Instant::now();
    while !matches!(l.content, Content::Markdown { .. }) {
        frame(&mut l);
        assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(&mut l);
    l.open_find();
    l.find.as_mut().unwrap().query = "budget".into();
    l.find_next();
    assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-hit", n = 1, count = 2), "the heading and the last line, not the link");
    for _ in 0..5 {
        frame(&mut l);
    }
    l.find_next();
    assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-hit", n = 2, count = 2));
    for _ in 0..40 {
        frame(&mut l);
    }
    assert!(l.offset > 100.0, "scrolled down to the last line: {}", l.offset);
    l.find.as_mut().unwrap().query = "nowhere".into();
    l.find_next();
    assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-not-found"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl+F in a PDF goes to the page with the text and marks it there.
#[test]
fn finds_text_in_a_pdf() {
    if !lister_load::have("pdftoppm") || !lister_load::have("pdftotext") {
        return eprintln!("skipped: needs poppler");
    }
    let dir = std::env::temp_dir().join(format!("duopane-pdffind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("minutes.pdf");
    std::fs::write(&path, crate::pdf_find::tests::test_pdf(&["Opening remarks", "The harbour budget", "Any other business", "Harbour BUDGET again"])).unwrap();
    let ctx = egui::Context::default();
    let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
    let mut vol = 1.0;
    let mut frame = |l: &mut Lister, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        }).drop_without_applying_deltas();
    };
    let t = std::time::Instant::now();
    while !matches!(l.content, Content::Pdf(_)) {
        frame(&mut l, vec![]);
        assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
    let ctrl_f = egui::Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    frame(&mut l, vec![ctrl_f]);
    assert!(l.find.is_some(), "Ctrl+F opens the find bar on a PDF");
    l.find.as_mut().unwrap().query = "harbour budget".into();
    l.find_next();
    let state = |l: &Lister| match &l.content {
        Content::Pdf(p) => (p.page, p.hit, p.hits.len()),
        _ => panic!(),
    };
    let t = std::time::Instant::now();
    while state(&l).1.is_none() {
        frame(&mut l, vec![]);
        assert!(t.elapsed() < Duration::from_secs(10), "never found");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(state(&l), (2, Some(0), 2));
    assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-pdf-hit", n = 1, count = 2, page = 2));
    l.find_next();
    assert_eq!(state(&l), (4, Some(1), 2), "any case, on to page 4");
    l.find_next();
    assert_eq!(state(&l).0, 2, "and round again");
    l.find.as_mut().unwrap().query = "nothing like it".into();
    l.find_next();
    assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-not-found"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl + mouse wheel zooms a PDF in on the spot under the pointer, and
/// the + key on the middle of the view, as with pictures.
#[test]
fn pdf_zoom_keeps_the_spot_in_place() {
    if !lister_load::have("pdftoppm") || !lister_load::have("pdfinfo") {
        return eprintln!("skipped: needs poppler");
    }
    let dir = std::env::temp_dir().join(format!("duopane-pdfzoom-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("page.pdf");
    std::fs::write(&path, crate::pdf_find::tests::test_pdf(&["Zoom in here"])).unwrap();
    let ctx = egui::Context::default();
    crate::theme::no_rubber_band(&ctx);
    let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
    let mut vol = 1.0;
    // Runs a frame; returns where the page was drawn, and the view it's seen through.
    let mut frame = |l: &mut Lister, events: Vec<egui::Event>| -> Option<(Rect, Rect)> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
        let out = ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        });
        let tex = match &l.content {
            Content::Pdf(p) => p.tex.as_ref().map(|t| t.1.id()),
            _ => None,
        };
        let found = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Mesh(m) if Some(m.texture_id) == tex => Some((m.calc_bounds(), c.clip_rect)),
            _ => None,
        });
        out.drop_without_applying_deltas();
        found
    };
    let t = std::time::Instant::now();
    while frame(&mut l, vec![]).is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "the page never showed");
        std::thread::sleep(Duration::from_millis(10));
    }
    let (r0, _) = frame(&mut l, vec![]).unwrap();
    // Where on the page (0–1 across and down) a point on screen is.
    let on_page = |r: Rect, p: egui::Pos2| vec2((p.x - r.left()) / r.width(), (p.y - r.top()) / r.height());

    let p = pos2(620.0, 420.0);
    let before = on_page(r0, p);
    frame(&mut l, vec![egui::Event::PointerMoved(p)]);
    let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, 3.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::CTRL };
    frame(&mut l, vec![egui::Event::ModifiersChanged(Modifiers::CTRL), wheel]);
    frame(&mut l, vec![egui::Event::ModifiersChanged(Modifiers::NONE)]);
    // egui spreads a wheel zoom over a few frames; each keeps the spot.
    let mut last = frame(&mut l, vec![]);
    for _ in 0..100 {
        let scale = l.scroll.scale;
        last = frame(&mut l, vec![]);
        if l.scroll.scale == scale && l.scroll.want.is_none() {
            break;
        }
    }
    let (r1, view) = last.unwrap();
    assert!(r1.width() > r0.width() * 1.05, "Ctrl+wheel zooms in: {r0:?} then {r1:?}");
    let after = on_page(r1, p);
    assert!((after - before).length() < 0.005, "the spot under the pointer stays: {before:?} then {after:?}");

    // + zooms on the middle of the view.
    let mid = view.center();
    let before = on_page(r1, mid);
    frame(&mut l, vec![egui::Event::Key { key: Key::Plus, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    let mut last = None;
    for _ in 0..4 {
        last = frame(&mut l, vec![]);
    }
    let (r2, _) = last.unwrap();
    assert!(r2.width() > r1.width() * 1.2, "+ zooms in");
    let after = on_page(r2, mid);
    assert!((after - before).length() < 0.005, "the middle stays: {before:?} then {after:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_reads_straight_through() {
    if !lister_load::have("pdftoppm") || !lister_load::have("magick") {
        return eprintln!("skipped: needs poppler and ImageMagick");
    }
    let dir = std::env::temp_dir().join(format!("duopane-pdfkeys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pdf = dir.join("tall.pdf");
    // Three tall pages: at window width each is taller than the window.
    let ok = std::process::Command::new("magick")
        .args(["-size", "600x1800", "xc:white", "xc:gray", "xc:white"])
        .arg(&pdf)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        return eprintln!("skipped: couldn't make a test PDF");
    }
    let ctx = egui::Context::default();
    let mut l = Lister::open(&pdf, Mode::Auto, false, Vec::new());
    let mut vol = 1.0;
    let mut frame = |l: &mut Lister, key: Option<Key>| {
        let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        }).drop_without_applying_deltas();
    };
    let page = |l: &Lister| match &l.content {
        Content::Pdf(p) => Some((p.page, p.tex.as_ref().map(|t| t.0))),
        _ => None,
    };
    // Wait until page `n` is rendered and shown (and a pending move applied).
    let settle = |l: &mut Lister, frame: &mut dyn FnMut(&mut Lister, Option<Key>), n: usize| {
        let t = std::time::Instant::now();
        while page(l) != Some((n, Some(n))) || l.scroll.want.is_some() {
            frame(l, None);
            assert!(t.elapsed() < Duration::from_secs(20), "page {n} never showed: {:?}", page(l));
            std::thread::sleep(Duration::from_millis(10));
        }
        frame(l, None);
    };
    settle(&mut l, &mut frame, 1);
    assert!(l.scroll.max.y > 0.0, "the page is taller than the window");
    // ↓ scrolls down the page, then on into page 2 at its top.
    let mut presses = 0;
    while page(&l).unwrap().0 == 1 {
        frame(&mut l, Some(Key::ArrowDown));
        frame(&mut l, None);
        presses += 1;
        assert!(presses < 200, "↓ never reached page 2");
    }
    assert!(presses > 1, "the first ↓ scrolls within the page");
    settle(&mut l, &mut frame, 2);
    assert!(l.scroll.at_top(), "page 2 starts at its top: {:?}", l.scroll.offset);
    // ↑ at the top goes back to the bottom of page 1.
    frame(&mut l, Some(Key::ArrowUp));
    settle(&mut l, &mut frame, 1);
    assert!(l.scroll.at_bottom(), "back on page 1 at its bottom: {:?} of {:?}", l.scroll.offset, l.scroll.max);
    let _ = std::fs::remove_dir_all(&dir);
}

/// From Find files: the viewer opens with the text marked on the line it was
/// found on, even when it also appears earlier in the file.
#[test]
fn opens_at_the_found_line() {
    let dir = std::env::temp_dir().join(format!("duopane-found-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("log.txt");
    let text: Vec<String> = (0..300).map(|i| if i == 10 || i == 199 { format!("line {i}: the Needle") } else { format!("line {i}") }).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    let ctx = egui::Context::default();
    let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
    l.show_found(199, "Needle".into());
    let mut vol = 1.0;
    let t = std::time::Instant::now();
    while !matches!(l.content, Content::Text(_)) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        }).drop_without_applying_deltas();
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    let f = l.find.as_ref().expect("the find bar is open with the text");
    assert_eq!((f.query.as_str(), f.hit), ("Needle", Some((199, 14))));
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), ..Default::default() };
    ctx.run_ui(input, |root| {
        l.ui(root, &mut vol);
    })
    .drop_without_applying_deltas();
    assert!(l.offset > 1000.0, "scrolled down to line 200: {}", l.offset);
    let _ = std::fs::remove_dir_all(&dir);
}

/// End goes to the very end of the text; Enter / Shift+Enter step through
/// every match and back, counting them, and each lands on screen even far
/// down a long file, wrapped or not.
#[test]
fn end_key_and_stepping_through_matches() {
    let dir = std::env::temp_dir().join(format!("duopane-textfind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("long.txt");
    let needles = [100, 1500, 1990];
    let text: Vec<String> = (0..2000).map(|i| if needles.contains(&i) { format!("line {i}: a needle {}", "x".repeat(150)) } else { format!("line {i} {}", "y".repeat(150)) }).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    for wrap in [false, true] {
        let ctx = egui::Context::default();
        let mut l = Lister::open(&file, Mode::Text, wrap, Vec::new());
        let mut vol = 1.0;
        let mut frame = |l: &mut Lister, key: Option<Key>| {
            let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, ..Default::default() };
            ctx.run_ui(input, |root| {
                l.ui(root, &mut vol);
            })
            .drop_without_applying_deltas();
        };
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Text(_)) {
            frame(&mut l, None);
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        frame(&mut l, None);
        frame(&mut l, Some(Key::End));
        frame(&mut l, None);
        assert!(l.max_offset > 1000.0 && (l.offset - l.max_offset).abs() < 1.0, "End goes to the end (wrap {wrap}): {} of {}", l.offset, l.max_offset);
        frame(&mut l, Some(Key::Home));
        frame(&mut l, None);
        l.open_find();
        l.find.as_mut().unwrap().query = "NEEDLE".into();
        // The row the hit is on must be inside the view once it's drawn,
        // going by the rows' real height as drawn (not the lister's own idea of it).
        let shows_hit = |l: &Lister| {
            let (line, col) = l.find.as_ref().unwrap().hit.unwrap();
            let rows = if wrap { l.wrap_rows.as_ref().unwrap().1.len() } else { 2000 };
            let row_h = (l.max_offset + l.view_h) / rows as f32;
            let y = l.row_of(line, col) as f32 * row_h;
            y >= l.offset && y + row_h <= l.offset + l.view_h
        };
        for (step, back, n, line) in [(0, false, 1, 100), (1, false, 2, 1500), (2, false, 3, 1990), (3, false, 1, 100), (4, true, 3, 1990), (5, true, 2, 1500)] {
            l.find_step(back);
            assert_eq!(l.find.as_ref().unwrap().message, tr!("lister-text-hit", n = n, count = 3, line = line + 1), "step {step}");
            frame(&mut l, None);
            frame(&mut l, None);
            assert!(shows_hit(&l), "step {step} (wrap {wrap}): line {line} not shown at {}", l.offset);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The minimap's blocks end where the text does, also at the end of a
/// coloured piece (they once ran on to the edge of the map).
#[test]
fn minimap_blocks_end_with_the_text() {
    assert_eq!(runs("copied = 0", 8, 0, 200), vec![(8, 14), (15, 16), (17, 18)]);
    assert_eq!(runs("  if x", 0, 0, 200), vec![(2, 4), (5, 6)]);
    assert_eq!(runs("abcdef", 0, 2, 4), vec![(2, 4)], "cut to the part shown");
    assert_eq!(runs("abc", 10, 0, 200), vec![(10, 13)]);
}

/// Runs lister frames with mouse and key events, at a steady clock (so
/// double clicks count); returns what was put on the clipboard.
struct Frames {
    ctx: egui::Context,
    time: f64,
}

impl Frames {
    fn run(&mut self, l: &mut Lister, events: Vec<egui::Event>, modifiers: Modifiers) -> Option<String> {
        self.time += 1.0 / 60.0;
        let events = std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, time: Some(self.time), ..Default::default() };
        let mut vol = 1.0;
        let out = self.ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        });
        let copied = out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        });
        out.drop_without_applying_deltas();
        copied
    }

    fn open(&mut self, l: &mut Lister) {
        let t = std::time::Instant::now();
        while !matches!(l.content, Content::Text(_)) {
            self.run(l, vec![], Modifiers::NONE);
            assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        self.run(l, vec![], Modifiers::NONE);
    }

    fn click(&mut self, l: &mut Lister, at: egui::Pos2, modifiers: Modifiers) {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers };
        self.run(l, vec![egui::Event::PointerMoved(at), button(true)], modifiers);
        self.run(l, vec![button(false)], modifiers);
    }
}

/// Where character `col` of the `i`th row drawn starts (a little inside it).
fn char_pos(l: &Lister, i: usize, col: usize) -> egui::Pos2 {
    let row = &l.drawn[i];
    let x = row.galley.pos_from_cursor(egui::text::CCursor::new(col)).min.x;
    pos2(row.text_at.x + x + 1.0, row.rect.center().y)
}

/// Zooming keeps the spot under the pointer (or the middle) where it was.
#[test]
fn zoom_keeps_the_spot_in_place() {
    let (img, view) = (vec2(2000.0, 1000.0), vec2(800.0, 600.0));
    let same = |at: Vec2| ((view, at), (view, at));
    // Fitted (0.4: 800 × 400, in the middle of the view), zoomed to 1:1
    // about the middle: the picture's middle stays in the middle.
    let (a, b) = same(view / 2.0);
    assert_eq!(zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0), vec2(600.0, 200.0));
    // About the pointer (300, 250 in the view: pixel 750, 375 of the
    // picture, which sits 100 down), which then stays under it.
    let at = vec2(300.0, 250.0);
    let (a, b) = same(at);
    let o = zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0);
    assert_eq!(o + at, vec2(750.0, 375.0));
    // Zoomed again from there, about the same spot.
    let o2 = zoom_offset(img, a, b, o, 1.0, 2.0);
    assert_eq!(o2 + at, vec2(1500.0, 750.0));
    // Near an edge it scrolls as far as it can, not past it.
    let (a, b) = same(vec2(100.0, 150.0));
    assert_eq!(zoom_offset(img, a, b, Vec2::ZERO, 0.4, 1.0), vec2(150.0, 0.0));
    let (a, b) = same(view);
    assert_eq!(zoom_offset(img, a, b, vec2(1200.0, 400.0), 1.0, 1.25), vec2(2500.0 - 800.0, 1250.0 - 600.0));
    // Scroll bars narrowing the view: the middle is still the middle.
    let small = view - vec2(10.0, 10.0);
    assert_eq!(zoom_offset(img, (view, view / 2.0), (small, small / 2.0), Vec2::ZERO, 0.4, 1.0), vec2(605.0, 205.0));
}

/// A picture can be dragged out of the viewer (and so into another app),
/// and Ctrl+C asks for the file to go on the clipboard. So does Ctrl+C on
/// text with nothing selected.
#[test]
fn pictures_drag_out_and_copy_as_files() {
    let dir = std::env::temp_dir().join(format!("duopane-dragout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = dir.join("dot.png");
    image::RgbImage::from_pixel(1600, 1200, image::Rgb([200, 40, 40])).save(&pic).unwrap();
    let mut l = Lister::open(&pic, Mode::Auto, false, Vec::new());
    let ctx = egui::Context::default();
    // As in the app: a scroll position set past the old edge stays put.
    theme::no_rubber_band(&ctx);
    let mut time = 0.0;
    let mut frame = |l: &mut Lister, events: Vec<egui::Event>| {
        time += 1.0 / 60.0;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events, time: Some(time), ..Default::default() };
        let mut action = ListerAction::None;
        let mut vol = 1.0;
        ctx.run_ui(input, |root| action = l.ui(root, &mut vol)).drop_without_applying_deltas();
        action
    };
    let t = std::time::Instant::now();
    while !matches!(l.content, Content::Image { .. }) {
        frame(&mut l, vec![]);
        assert!(t.elapsed() < Duration::from_secs(10), "never loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(&mut l, vec![]);
    assert_eq!(frame(&mut l, vec![egui::Event::Copy]), ListerAction::CopyFile);

    // The + key zooms in on the middle of the view, not the top left.
    let plus = egui::Event::Key { key: Key::Plus, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    for _ in 0..3 {
        frame(&mut l, vec![plus.clone()]);
        frame(&mut l, vec![]);
        frame(&mut l, vec![]);
    }
    assert!(l.scroll.max.x > 100.0 && l.scroll.max.y > 100.0, "zoomed past the window");
    assert!((l.scroll.offset - l.scroll.max / 2.0).length() < 2.0, "off the middle: {:?} of {:?}", l.scroll.offset, l.scroll.max);

    let zero = egui::Event::Key { key: Key::Num0, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    frame(&mut l, vec![zero]);
    frame(&mut l, vec![]);

    // Press on the middle of the picture and move: a file drag starts.
    let at = pos2(450.0, 380.0);
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&mut l, vec![egui::Event::PointerMoved(at)]);
    frame(&mut l, vec![button(true)]);
    for i in 1..=5 {
        frame(&mut l, vec![egui::Event::PointerMoved(at + vec2(10.0 * i as f32, 0.0))]);
    }
    let payload = egui::DragAndDrop::payload::<crate::ui::DragPayload>(&ctx).expect("a drag started");
    assert_eq!((payload.from, payload.paths.clone()), (crate::ui::FROM_VIEWER, vec![pic.clone()]));

    let txt = dir.join("note.txt");
    std::fs::write(&txt, "hello\n").unwrap();
    let mut l = Lister::open(&txt, Mode::Text, false, Vec::new());
    let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
    f.open(&mut l);
    let mut vol = 1.0;
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))), events: vec![egui::Event::Copy], ..Default::default() };
    let mut action = ListerAction::None;
    f.ctx.run_ui(input, |root| action = l.ui(root, &mut vol)).drop_without_applying_deltas();
    assert_eq!(action, ListerAction::CopyFile);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Text can be selected with the mouse and copied: dragging across lines,
/// Shift+click to extend, double click for a word, Ctrl+A for everything.
#[test]
fn selecting_and_copying_text() {
    let dir = std::env::temp_dir().join(format!("duopane-select-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("words.txt");
    std::fs::write(&file, "alpha beta\ngamma delta\nepsilon\n").unwrap();
    let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
    let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
    f.open(&mut l);
    let copy = |f: &mut Frames, l: &mut Lister| f.run(l, vec![egui::Event::Copy], Modifiers::NONE);

    // Drag from "beta" down into "gamma".
    let (from, to) = (char_pos(&l, 0, 6), char_pos(&l, 1, 5));
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    f.run(&mut l, vec![egui::Event::PointerMoved(from), button(from, true)], Modifiers::NONE);
    f.run(&mut l, vec![egui::Event::PointerMoved(to)], Modifiers::NONE);
    f.run(&mut l, vec![button(to, false)], Modifiers::NONE);
    assert_eq!(copy(&mut f, &mut l).as_deref(), Some("beta\ngamma"));

    // Shift+click carries it on to "eps".
    let at = char_pos(&l, 2, 3);
    f.click(&mut l, at, Modifiers::SHIFT);
    assert_eq!(copy(&mut f, &mut l).as_deref(), Some("beta\ngamma delta\neps"));

    // A double click picks the word.
    f.time += 1.0;
    let at = char_pos(&l, 1, 8);
    f.click(&mut l, at, Modifiers::NONE);
    f.click(&mut l, at, Modifiers::NONE);
    assert_eq!(copy(&mut f, &mut l).as_deref(), Some("delta"));

    // A plain click leaves nothing to copy.
    let at = char_pos(&l, 0, 2);
    f.run(&mut l, vec![], Modifiers::NONE);
    f.time += 1.0;
    f.click(&mut l, at, Modifiers::NONE);
    assert_eq!(copy(&mut f, &mut l), None);

    let ctrl_a = egui::Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    f.run(&mut l, vec![ctrl_a], Modifiers::COMMAND);
    assert_eq!(copy(&mut f, &mut l).as_deref(), Some("alpha beta\ngamma delta\nepsilon"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The minimap: a click centres the text on the row clicked (the map scrolls
/// along, so clicks near its bottom work down to the end); dragging the box
/// to the top goes back to the start; M hides it and the text takes the room.
#[test]
fn minimap_jumps_and_hides() {
    let dir = std::env::temp_dir().join(format!("duopane-minimap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("long.txt");
    let text: Vec<String> = (0..3000).map(|i| format!("line {i} with some words")).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    let mut l = Lister::open(&file, Mode::Text, false, Vec::new());
    let mut f = Frames { ctx: egui::Context::default(), time: 0.0 };
    f.open(&mut l);
    let text_right = l.drawn[0].rect.right();
    assert!(text_right <= 900.0 - MAP_MIN_W + 1.0, "the text leaves room for the map: {text_right}");
    let x = 900.0 - MAP_W / 2.0;
    let (map_top, map_bottom) = (l.drawn[0].rect.top(), l.drawn.last().unwrap().rect.bottom() - 4.0);
    let mut last = l.offset;
    for _ in 0..40 {
        f.time += 1.0;
        f.click(&mut l, pos2(x, map_bottom), Modifiers::NONE);
        f.run(&mut l, vec![], Modifiers::NONE);
        if l.offset == last {
            break; // the box has reached the bottom, so the click lands in it
        }
        last = l.offset;
    }
    assert!(l.offset >= l.max_offset - l.view_h, "clicks near the bottom get to the end: {} of {}", l.offset, l.max_offset);
    for _ in 0..40 {
        f.time += 1.0;
        f.click(&mut l, pos2(x, map_top + 2.0), Modifiers::NONE);
        f.run(&mut l, vec![], Modifiers::NONE);
    }
    assert!(l.offset < l.view_h, "clicks near the top go back to the start: {}", l.offset);

    // A short file's map fits: dragging the box moves the text with it.
    let short = dir.join("short.txt");
    std::fs::write(&short, text[..200].join("\n")).unwrap();
    let mut l2 = Lister::open(&short, Mode::Text, false, Vec::new());
    f.open(&mut l2);
    let from = pos2(x, map_top + 5.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    f.time += 1.0;
    f.run(&mut l2, vec![egui::Event::PointerMoved(from), button(from, true)], Modifiers::NONE);
    for dy in [20.0, 40.0, 60.0] {
        f.run(&mut l2, vec![egui::Event::PointerMoved(from + vec2(0.0, dy))], Modifiers::NONE);
    }
    f.run(&mut l2, vec![button(from + vec2(0.0, 60.0), false)], Modifiers::NONE);
    f.run(&mut l2, vec![], Modifiers::NONE);
    let want = 60.0 / MAP_ROW * l2.row_h_guess();
    assert!((l2.offset - want).abs() < l2.row_h_guess() * 2.0, "the box stayed under the pointer: {} vs {want}", l2.offset);
    let m = egui::Event::Key { key: Key::M, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    f.run(&mut l, vec![m], Modifiers::NONE);
    f.run(&mut l, vec![], Modifiers::NONE);
    assert!(!l.show_map && l.drawn[0].rect.right() > 900.0 - MAP_W + 1.0, "M hides the map and the text widens");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Wrapping breaks after a blank, and mid-word only for a word wider than a row.
#[test]
fn wraps_at_spaces() {
    let lines = vec!["optionally merge them into a third".to_string(), "abcdefghijkl x".to_string(), String::new()];
    let rows = wrap_lines(&lines, 10);
    let text = |&(l, a, b): &(usize, usize, usize)| slice_chars(&lines[l], a, b).to_string();
    assert_eq!(rows.iter().map(text).collect::<Vec<_>>(), ["optionally", " merge ", "them into ", "a third", "abcdefghij", "kl x", ""]);
}

/// Resizing the window re-wraps the text but keeps the same line at the top;
/// a narrow window gets a narrower minimap.
#[test]
fn resizing_keeps_the_top_line() {
    let dir = std::env::temp_dir().join(format!("duopane-resize-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prose.txt");
    let text: Vec<String> = (0..500).map(|i| format!("line {i} {}", "some words that wrap ".repeat(i % 7))).collect();
    std::fs::write(&file, text.join("\n")).unwrap();
    let mut l = Lister::open(&file, Mode::Text, true, Vec::new());
    let ctx = egui::Context::default();
    let mut vol = 1.0;
    let mut frame = |l: &mut Lister, w: f32, key: Option<Key>| {
        let events = key.map(|key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 700.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        })
        .drop_without_applying_deltas();
    };
    let t = std::time::Instant::now();
    while !matches!(l.content, Content::Text(_)) {
        frame(&mut l, 1200.0, None);
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    frame(&mut l, 1200.0, None);
    for _ in 0..6 {
        frame(&mut l, 1200.0, Some(Key::PageDown));
    }
    frame(&mut l, 1200.0, None);
    let top = l.top;
    assert!(top.0 > 100 && l.offset < l.max_offset / 2.0, "scrolled well down, but not near the end: {top:?}");
    for w in [500.0, 800.0, 1600.0] {
        frame(&mut l, w, None);
        frame(&mut l, w, None);
        assert_eq!(l.top.0, top.0, "at {w} wide the same line is at the top");
    }
    // W switches wrapping off and on, still in place.
    frame(&mut l, 1600.0, Some(Key::W));
    frame(&mut l, 1600.0, None);
    assert_eq!(l.top.0, top.0, "wrap off");
    let map_right = |l: &Lister| l.drawn[0].rect.right();
    frame(&mut l, 1600.0, None);
    let wide = 1600.0 - map_right(&l);
    frame(&mut l, 400.0, None);
    frame(&mut l, 400.0, None);
    let narrow = 400.0 - map_right(&l);
    assert!(narrow < wide - 20.0 && narrow >= MAP_MIN_W - 1.0, "the map narrows with the window: {narrow} vs {wide}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The mouse wheel turns PDF pages once it pushes on past the end of one
/// (here a page that fits, so there's nothing to scroll first), and back.
#[test]
fn the_wheel_turns_pdf_pages() {
    if !lister_load::have("pdftoppm") || !lister_load::have("pdfinfo") {
        return eprintln!("skipped: needs poppler");
    }
    let dir = std::env::temp_dir().join(format!("duopane-pdfwheel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pages.pdf");
    std::fs::write(&path, crate::pdf_find::tests::test_pdf(&["One", "Two", "Three"])).unwrap();
    let ctx = egui::Context::default();
    let mut l = Lister::open(&path, Mode::Auto, false, Vec::new());
    let mut vol = 1.0;
    let mut frame = |l: &mut Lister, events: Vec<egui::Event>| {
        // Wide and short, so the page is taller than the view.
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 400.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            l.ui(root, &mut vol);
        })
        .drop_without_applying_deltas();
        match &l.content {
            Content::Pdf(p) => (p.page, p.tex.as_ref().is_some_and(|t| t.0 == p.page)),
            _ => (0, false),
        }
    };
    // Frames until the page asked for is on screen.
    macro_rules! ready {
        () => {
            let t = std::time::Instant::now();
            while !frame(&mut l, vec![]).1 {
                assert!(t.elapsed() < Duration::from_secs(20), "the page never showed");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
    }
    let notch = |dy: f32| vec![egui::Event::PointerMoved(pos2(250.0, 200.0)), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, dy), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE }];
    ready!();
    // Down: scrolls to the page's end first, without turning it there.
    let mut notches = 0;
    while frame(&mut l, notch(-1.0)).0 == 1 {
        notches += 1;
        for _ in 0..10 {
            frame(&mut l, vec![]);
        }
        assert!(notches < 60, "never turned");
    }
    assert!(notches >= 2, "scrolled the page first ({notches} notches)");
    ready!();
    // Up from the top of page 2: back to page 1.
    let mut notches = 0;
    while frame(&mut l, notch(1.0)).0 == 2 {
        notches += 1;
        assert!(notches < 5, "never turned back");
    }
    assert_eq!(frame(&mut l, vec![]).0, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

