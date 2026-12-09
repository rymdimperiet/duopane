use super::*;
use super::bottom::*;
use crate::pane::SortKey;
use egui::{Event, PointerButton, Pos2, RawInput, Rect};

/// Draws both panes for one frame (no window needed) with the given input events.
fn frame(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<Event>) {
    frame_with(ctx, panes, actions, events, egui::Modifiers::NONE);
}

fn frame_with(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<Event>, modifiers: egui::Modifiers) {
    // The held keys come as an event now, ahead of the rest.
    let events = std::iter::once(Event::ModifiersChanged(modifiers)).chain(events).collect();
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), events, ..Default::default() };
    ctx.run_ui(input, |root| {
        egui::CentralPanel::default().show(root, |ui| {
            let (l, r) = panes.split_at_mut(1);
            let mut widths = ColumnWidths::default();
            ui.columns(2, |cols| {
                pane_ui(&mut cols[0], &mut l[0], 0, true, true, false, &HashSet::new(), &mut widths, actions);
                pane_ui(&mut cols[1], &mut r[0], 1, false, true, false, &HashSet::new(), &mut widths, actions);
            });
        });
        drag_label(ctx);
    }).drop_without_applying_deltas();
}

/// The footer's right side: free space on the drive, when there's room
/// beside the counts at the left (never over them).
#[cfg(unix)]
#[test]
fn footer_shows_free_space_when_theres_room() {
    let dir = std::env::temp_dir().join(format!("duopane-space-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a")).unwrap();
    let mut pane = Pane::new(&dir, false, false, SortKey::Name, true);
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &crate::settings::Settings::default());
    // The footer's texts, drawn in a pane `w` wide.
    let texts = |pane: &mut Pane, w: f32| -> Vec<String> {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, 400.0))), ..Default::default() };
        let out = ctx.run_ui(input, |root| {
            let mut widths = ColumnWidths::default();
            egui::CentralPanel::default().show(root, |ui| pane_ui(ui, pane, 0, true, true, false, &HashSet::new(), &mut widths, &mut Vec::new()));
        });
        let t = out.shapes.iter().filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        }).collect();
        out.drop_without_applying_deltas();
        t
    };
    let free = tr!("places-free-of", free = "", total = "");
    let shows = |t: &[String]| t.iter().any(|s| free.split_whitespace().all(|w| s.contains(w)) && s.contains('B'));
    let start = std::time::Instant::now();
    while !shows(&texts(&mut pane, 700.0)) {
        assert!(start.elapsed() < Duration::from_secs(5), "free space never showed");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!shows(&texts(&mut pane, 230.0)), "too narrow: the counts come first");
    // A note (the name being searched for) stands in for the counts, in the footer,
    // so it never covers a row.
    pane.footer_note = Some((tr!("quick-find", text = "primus"), crate::theme::c().accent, None));
    let t = texts(&mut pane, 700.0);
    assert!(t.iter().any(|s| s == &tr!("quick-find", text = "primus")), "{t:?}");
    assert!(!t.iter().any(|s| s.contains(&tr!("count-files", count = 0))), "the counts give way: {t:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Presses at `from`, moves in steps to `to`, releases there (Shift held when `shift`).
fn drag(ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, from: Pos2, to: Pos2, shift: bool) {
    let modifiers = egui::Modifiers { shift, ..Default::default() };
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    frame_with(ctx, panes, actions, vec![Event::PointerMoved(from), button(from, true)], modifiers);
    for k in 1..=5 {
        let p = from + (to - from) * (k as f32 / 5.0);
        frame_with(ctx, panes, actions, vec![Event::PointerMoved(p)], modifiers);
    }
    frame_with(ctx, panes, actions, vec![button(to, false)], modifiers);
    frame(ctx, panes, actions, vec![]);
}

/// Going into a folder and back out again leaves the folder on the same row
/// on screen, not wherever the least scrolling would put it.
/// `fit_keys` reckons with exactly the width `draw_keys` takes, at every
/// step (too much, and the bar shrank with room to spare).
#[test]
fn key_bar_widths_match_what_is_drawn() {
    let ctx = egui::Context::default();
    let pairs = [("F1", "Help"), ("F2", "Rename"), ("F3", "View"), ("F7", "New folder"), ("F10", "Quit"), ("F12", "Appearance")];
    let fits = [
        KeyFit::Labels { space: 8.0, max_label: f32::INFINITY, compact: false },
        KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: false },
        KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: true },
        KeyFit::Labels { space: 2.0, max_label: 40.0, compact: true },
        KeyFit::KeysOnly { shown: 6 },
    ];
    for fit in fits {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(3000.0, 600.0))), ..Default::default() };
        ctx.run_ui(input, |root| {
            egui::Panel::bottom("keys").show(root, |ui| {
                ui.horizontal(|ui| {
                    let small = egui::TextStyle::Small.resolve(ui.style());
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let sz = KeySizes { pad: ui.spacing().button_padding.x * 2.0, gap: ui.spacing().item_spacing.x, min_label: 0.0, more: 0.0 };
                    let keys: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.0, &small).0).collect();
                    let labels: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.1, &body).0).collect();
                    let x0 = ui.cursor().left();
                    draw_keys(ui, &pairs, &labels, fit, &[]);
                    let drawn = ui.min_rect().right() - x0;
                    let reckoned = match fit {
                        KeyFit::Labels { space, max_label, compact } => labels_width(&keys, &labels, max_label, space, compact, sz),
                        KeyFit::KeysOnly { .. } => keys_width(&keys),
                    };
                    // Cut labels end in "…", which may come out a little narrower than the cap.
                    let slack = if matches!(fit, KeyFit::Labels { max_label: 40.0, .. }) { 12.0 } else { 0.5 };
                    assert!(drawn <= reckoned + 0.5 && drawn >= reckoned - slack, "{fit:?}: drawn {drawn}, reckoned {reckoned}");
                });
            });
        })
        .drop_without_applying_deltas();
    }
}

/// The key bar reaches the right edge at any width, whatever step it is
/// on, with the text of each widened button in its middle.
#[test]
fn key_bar_fills_the_width() {
    let ctx = egui::Context::default();
    let pairs = [("F1", "Help"), ("F2", "Rename"), ("F3", "View"), ("F7", "New folder"), ("F10", "Quit"), ("F12", "Appearance")];
    for avail in [2500.0, 900.0, 520.0, 400.0, 300.0, 200.0, 120.0] {
        let mut help = None;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(3000.0, 600.0))), ..Default::default() };
        let out = ctx.run_ui(input, |root| {
            egui::Panel::bottom("keys").show(root, |ui| {
                ui.horizontal(|ui| {
                    let small = egui::TextStyle::Small.resolve(ui.style());
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let sz = KeySizes { pad: ui.spacing().button_padding.x * 2.0, gap: ui.spacing().item_spacing.x, min_label: width_height(ui, "Ab…", &body).0, more: width_height(ui, "…", &body).0 + ui.spacing().item_spacing.x + 4.0 };
                    let keys: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.0, &small).0).collect();
                    let labels: Vec<f32> = pairs.iter().map(|p| width_height(ui, p.1, &body).0).collect();
                    let fit = fit_keys(avail, &keys, &labels, sz);
                    let x0 = ui.cursor().left();
                    draw_keys(ui, &pairs, &labels, fit, &button_widths(avail, &keys, &labels, fit, sz));
                    let drawn = ui.min_rect().right() - x0;
                    // "…" has a little room kept around it.
                    let slack = if matches!(fit, KeyFit::KeysOnly { shown } if shown < pairs.len()) { sz.more } else { 1.5 };
                    assert!(drawn <= avail + 0.5 && drawn >= avail - slack, "{fit:?} at {avail}: drawn {drawn}");
                    if avail == 2500.0 {
                        help = Some(x0);
                    }
                });
            });
        });
        // The widest pair sets nothing apart at this width: all buttons alike,
        // and "Help" sits in the middle of the first.
        if let Some(x0) = help {
            let texts: Vec<Rect> = out
                .shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Help" => Some(t.visual_bounding_rect()),
                    _ => None,
                })
                .collect();
            let text = texts[0];
            let cell = (avail - 0.5 - 5.0 * (ctx.global_style().spacing.item_spacing.x + 8.0)) / 6.0;
            assert!(text.center().x > x0 + cell / 2.0 - 10.0, "Help centred in its button: {text:?}, cell {cell}");
        }
        out.drop_without_applying_deltas();
    }
}

/// The key bar keeps every key as the window narrows: less space, then
/// the longest labels cut, then only the keys; it leaves some out only when
/// even the keys don't fit.
#[test]
fn key_bar_shrinks_before_leaving_keys_out() {
    let sz = KeySizes { pad: 16.0, gap: 8.0, min_label: 27.0, more: 15.0 };
    // Measured from the real bar: F1–F10 and F12, Help … Appearance.
    let keys = [9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 9.75, 14.8, 14.8];
    let labels = [27.0, 47.5, 28.4, 22.8, 29.2, 32.2, 64.7, 31.2, 50.2, 25.6, 69.2];
    let whole = |fit| matches!(fit, KeyFit::Labels { max_label, .. } if max_label == f32::INFINITY);
    // Whole, with these sizes: 969 roomy, 909 tighter, 694 compact.
    assert_eq!(fit_keys(1000.0, &keys, &labels, sz), KeyFit::Labels { space: 8.0, max_label: f32::INFINITY, compact: false });
    assert_eq!(fit_keys(940.0, &keys, &labels, sz), KeyFit::Labels { space: 2.0, max_label: f32::INFINITY, compact: false }, "tighter first");
    assert!(whole(fit_keys(800.0, &keys, &labels, sz)), "then compact, every label whole at 800");
    match fit_keys(650.0, &keys, &labels, sz) {
        KeyFit::Labels { max_label, compact: true, .. } => {
            assert!(max_label < 64.7 && max_label > 30.0, "only the long labels are cut: {max_label}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(fit_keys(570.0, &keys, &labels, sz), KeyFit::Labels { .. }), "still labels at under half a wide window");
    // Too narrow for two letters each: the keys alone, all of them.
    assert_eq!(fit_keys(500.0, &keys, &labels, sz), KeyFit::KeysOnly { shown: 11 });
    // Too narrow for even that: as many as fit, and "…".
    assert_eq!(fit_keys(150.0, &keys, &labels, sz), KeyFit::KeysOnly { shown: 6 });
}


/// What's on the stack gets a mark at the left edge of its row, and
/// nothing else does.
#[test]
fn stacked_items_are_marked() {
    let base = std::env::temp_dir().join(format!("duopane-stackmark-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(base.join(name), b"").unwrap();
    }
    let mut pane = Pane::new(&base, false, false, SortKey::Name, true);
    while pane.is_loading() {
        let _ = pane.poll_loading();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let stacked = base.join("b.txt");
    let ctx = egui::Context::default();
    let marks = |on_stack: &HashSet<&Path>, pane: &mut Pane| {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))), ..Default::default() };
        let out = ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                pane_ui(ui, pane, 0, false, true, false, on_stack, &mut ColumnWidths::default(), &mut Vec::new());
            });
        });
        let n = out
            .shapes
            .iter()
            .filter(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill == theme::c().accent && (r.rect.width() - 3.0).abs() < 0.01))
            .count();
        out.drop_without_applying_deltas();
        n
    };
    assert_eq!(marks(&HashSet::new(), &mut pane), 0);
    assert_eq!(marks(&HashSet::from([stacked.as_path()]), &mut pane), 1, "just b.txt");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn coming_back_up_keeps_the_folder_in_place() {
    let base = std::env::temp_dir().join(format!("duopane-scrollback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for i in 0..120 {
        std::fs::create_dir_all(base.join(format!("folder {i:03}"))).unwrap();
    }
    // The folder we step into scrolls too, but not as far: coming back up, the
    // remembered position is past its end until the longer list has been
    // drawn once. (egui used to spring that back, sending the list racing off.)
    for i in 0..40 {
        std::fs::write(base.join(format!("folder 050/file {i:02}")), b"").unwrap();
    }
    let base = base.canonicalize().unwrap();
    let mut panes = [Pane::new(&base, false, false, SortKey::Name, true), Pane::new(&base, false, false, SortKey::Name, true)];
    let ctx = egui::Context::default();
    crate::theme::no_rubber_band(&ctx);
    let mut actions = Vec::new();
    let settle = |panes: &mut [Pane; 2], actions: &mut Vec<Action>| {
        while panes[0].is_loading() {
            let _ = panes[0].poll_loading();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for _ in 0..3 {
            frame(&ctx, panes, actions, vec![]);
        }
    };
    settle(&mut panes, &mut actions);
    // Move down a screenful and a half: the cursor ends up at the bottom edge,
    // then scroll so it sits higher up, as after paging back up a little.
    panes[0].set_cursor(60);
    settle(&mut panes, &mut actions);
    panes[0].set_cursor(50);
    settle(&mut panes, &mut actions);
    let before = (panes[0].cursor, panes[0].scroll_offset);
    assert!(before.1 > 0.0, "the list is scrolled");
    assert!(panes[0].cursor_rect.is_some(), "the keyboard menu knows where the cursor row is");
    let name = panes[0].entries[50].name.clone();
    let _ = panes[0].navigate(&base.join(&name));
    settle(&mut panes, &mut actions);
    let _ = panes[0].go_up();
    settle(&mut panes, &mut actions);
    assert_eq!(panes[0].entries[panes[0].cursor].name, name, "the cursor is on the folder we left");
    assert_eq!((panes[0].cursor, panes[0].scroll_offset), before, "and the list is scrolled as it was");
    // A folder entered afresh still starts at the top.
    let _ = panes[0].navigate(&base.join("folder 119"));
    settle(&mut panes, &mut actions);
    assert_eq!(panes[0].scroll_offset, 0.0);
    let _ = std::fs::remove_dir_all(&base);
}

/// A screen reader hears the folder each pane shows, every row's name and
/// kind, which rows are selected, and the cursor row as the one in focus.
#[test]
fn screen_readers_hear_the_rows() {
    let base = std::env::temp_dir().join(format!("duopane-a11y-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("Music")).unwrap();
    std::fs::write(base.join("notes.txt"), b"hello").unwrap();
    let base = base.canonicalize().unwrap();
    let mut panes = [Pane::new(&base, false, false, SortKey::Name, true), Pane::new(&base, false, false, SortKey::Name, true)];
    for p in &mut panes {
        while p.is_loading() {
            let _ = p.poll_loading();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let notes = panes[0].entries.iter().position(|e| e.name == "notes.txt").unwrap();
    panes[0].set_cursor(notes);
    panes[0].toggle_selected(notes);
    // As if the folder were a git repository with notes.txt changed.
    panes[0].git.marks = Some(std::sync::Arc::new(crate::git::Marks::from_status(" M notes.txt\0", base.clone())));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut actions = Vec::new();
    frame(&ctx, &mut panes, &mut actions, vec![]);
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |root| {
        egui::CentralPanel::default().show(root, |ui| {
            let (l, r) = panes.split_at_mut(1);
            let mut widths = ColumnWidths::default();
            ui.columns(2, |cols| {
                pane_ui(&mut cols[0], &mut l[0], 0, true, true, false, &HashSet::new(), &mut widths, &mut actions);
                pane_ui(&mut cols[1], &mut r[0], 1, false, true, false, &HashSet::new(), &mut widths, &mut actions);
            });
        });
    });
    let tree = out.platform_output.accesskit_update.take().unwrap();
    out.drop_without_applying_deltas();
    let node = |id| tree.nodes.iter().find(|(n, _)| *n == id).map(|(_, n)| n);
    let label = |n: &egui::accesskit::Node| n.label().unwrap_or_default().to_string();
    let focused = node(egui::accesskit_root_id().accesskit_id()).and_then(|r| r.active_descendant()).and_then(node).expect("the cursor row is in focus");
    assert!(label(focused).starts_with("notes.txt, "), "{}", label(focused));
    assert!(label(focused).contains("5 B"), "{}", label(focused));
    assert!(label(focused).ends_with(&tr("git-changed")), "git marks are read out: {}", label(focused));
    assert_eq!(focused.is_selected(), Some(true));
    let rows: Vec<String> = tree.nodes.iter().filter(|(_, n)| n.role() == egui::Role::ListBoxOption).map(|(_, n)| label(n)).collect();
    assert!(rows.iter().any(|r| r.starts_with("Music, ") && !r.contains("git")), "{rows:?}");
    let where_ = crate::app::tilde(&base);
    assert!(tree.nodes.iter().any(|(_, n)| n.role() == egui::Role::ListBox && label(n) == tr!("a11y-left-pane", path = &where_)));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn drag_rows_between_panes_and_onto_folders() {
    let base = std::env::temp_dir().join(format!("duopane-dnd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("left/sub")).unwrap();
    std::fs::write(base.join("left/b.txt"), b"b").unwrap();
    std::fs::create_dir_all(base.join("right")).unwrap();
    let base = base.canonicalize().unwrap();
    let mut panes = [
        Pane::new(&base.join("left"), false, false, SortKey::Name, true),
        Pane::new(&base.join("right"), false, false, SortKey::Name, true),
    ];
    let ctx = egui::Context::default();
    let mut actions = Vec::new();
    frame(&ctx, &mut panes, &mut actions, vec![]);

    // Rows: "sub" then "b.txt", below the path bar and the column headers.
    let row_h = theme::row_height(ctx.global_style().text_styles[&egui::TextStyle::Body].size);
    let row = |i: usize| pos2(150.0, 8.0 + 30.0 + row_h + (i as f32 + 0.5) * row_h);
    // Make sure the rows are where this test thinks: clicking row 1 puts the cursor there.
    let click = |pressed| Event::PointerButton { pos: row(1), button: PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row(1)), click(true)]);
    frame(&ctx, &mut panes, &mut actions, vec![click(false)]);
    assert_eq!(panes[0].cursor_entry().unwrap().name, "b.txt");
    actions.clear();

    // b.txt onto the right pane: copy there.
    drag(&ctx, &mut panes, &mut actions, row(1), pos2(750.0, 400.0), false);
    let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { from, to, paths, dest, mv } => Some((*from, *to, paths.clone(), dest.clone(), *mv)), _ => None }).collect();
    assert_eq!(drops, vec![(Some(0), 1, vec![base.join("left/b.txt")], base.join("right"), false)]);
    actions.clear();

    // b.txt onto the "sub" folder row with Shift: move into it.
    drag(&ctx, &mut panes, &mut actions, row(1), row(0), true);
    let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { to, dest, mv, .. } => Some((*to, dest.clone(), *mv)), _ => None }).collect();
    assert_eq!(drops, vec![(0, base.join("left/sub"), true)]);
    actions.clear();

    // Released over its own pane's empty area: nothing happens, and no drag is left hanging.
    drag(&ctx, &mut panes, &mut actions, row(1), pos2(150.0, 450.0), false);
    assert!(!actions.iter().any(|a| matches!(a, Action::Drop { .. })));
    assert!(!egui::DragAndDrop::has_any_payload(&ctx));
    let _ = std::fs::remove_dir_all(&base);
}

/// Once a drag is in the desktop's hands, egui only sees what
/// `drag_events_to_input` makes of the desktop's events.
#[cfg(target_os = "linux")]
#[test]
fn drags_run_by_the_desktop() {
    use crate::native_drag::DragEvent;
    let base = std::env::temp_dir().join(format!("duopane-dnd-native-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("left")).unwrap();
    std::fs::write(base.join("left/b.txt"), b"b").unwrap();
    std::fs::create_dir_all(base.join("right")).unwrap();
    let base = base.canonicalize().unwrap();
    let mut panes = [
        Pane::new(&base.join("left"), false, false, SortKey::Name, true),
        Pane::new(&base.join("right"), false, false, SortKey::Name, true),
    ];
    let ctx = egui::Context::default();
    let mut actions = Vec::new();
    frame(&ctx, &mut panes, &mut actions, vec![]);
    let row_h = theme::row_height(ctx.global_style().text_styles[&egui::TextStyle::Body].size);
    let row0 = pos2(150.0, 8.0 + 30.0 + row_h * 1.5);
    let press = |pressed| Event::PointerButton { pos: row0, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    // The desktop's events, as egui input for one frame.
    let desktop = |ctx: &egui::Context, panes: &mut [Pane; 2], actions: &mut Vec<Action>, events: Vec<DragEvent>, dragging: &mut bool| {
        let mut raw = RawInput::default();
        crate::app::drag_events_to_input(events, &mut raw, egui::Modifiers::NONE, 1.0, dragging, &mut false);
        frame(ctx, panes, actions, raw.events);
    };

    for (end, expect_drop) in [(DragEvent::DropOurs { x: 750.0, y: 300.0 }, true), (DragEvent::Ended, false)] {
        actions.clear();
        // Start dragging b.txt in egui; the desktop then takes over (the window
        // loses the pointer), the drag comes back over the right pane, and ends.
        frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0), press(true)]);
        frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0 + vec2(30.0, 0.0))]);
        assert!(egui::DragAndDrop::has_any_payload(&ctx));
        let mut dragging = true;
        desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Leave], &mut dragging);
        desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Motion { x: 700.0, y: 300.0, ours: true }], &mut dragging);
        assert!(egui::DragAndDrop::has_any_payload(&ctx), "the drag survives the desktop taking over");
        if !expect_drop {
            // Dropped in an app on top of ours: the desktop says Leave, then Ended.
            desktop(&ctx, &mut panes, &mut actions, vec![DragEvent::Leave], &mut dragging);
        }
        desktop(&ctx, &mut panes, &mut actions, vec![end], &mut dragging);
        frame(&ctx, &mut panes, &mut actions, vec![]);
        let drops: Vec<_> = actions.iter().filter_map(|a| match a { Action::Drop { to, dest, .. } => Some((*to, dest.clone())), _ => None }).collect();
        if expect_drop {
            assert_eq!(drops, vec![(1, base.join("right"))]);
        } else {
            assert!(drops.is_empty(), "{drops:?}");
        }
        assert!(!dragging);
        assert!(!egui::DragAndDrop::has_any_payload(&ctx), "nothing left hanging");
        // And the next click is an ordinary click again.
        actions.clear();
        frame(&ctx, &mut panes, &mut actions, vec![Event::PointerMoved(row0), press(true)]);
        frame(&ctx, &mut panes, &mut actions, vec![press(false)]);
        assert!(actions.iter().any(|a| matches!(a, Action::Activate(0))));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Presses at `from`, drags to `to` and lets go, one frame per step, drawing `draw` each time.
fn drag_across(ctx: &egui::Context, from: Pos2, to: Pos2, mut draw: impl FnMut(&mut egui::Ui)) {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    let steps = [vec![Event::PointerMoved(from)], vec![button(from, true)], vec![Event::PointerMoved(from.lerp(to, 0.5))], vec![Event::PointerMoved(to)], vec![button(to, false)]];
    for events in steps {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))), events, ..Default::default() };
        ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| draw(ui));
        }).drop_without_applying_deltas();
    }
}

#[test]
fn moving_the_pane_divider() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
    let mut split = 0.5;
    let at = pane_rects(area, split, false).1.center();
    drag_across(&ctx, at, at - vec2(200.0, 0.0), |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut Vec::new()));
    let left = pane_rects(area, split, false).0;
    assert!((left.width() - 297.0).abs() < 2.0, "left pane is {}", left.width());
    // It can't squeeze a pane to nothing.
    let at = pane_rects(area, split, false).1.center();
    drag_across(&ctx, at, pos2(5.0, at.y), |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut Vec::new()));
    assert!(pane_rects(area, split, false).0.width() >= MIN_PANE - 1.0);
}

#[test]
fn stacked_panes_divide_up_and_down() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
    let (top, gap, bottom) = pane_rects(area, 0.5, true);
    assert_eq!((top.width(), bottom.width()), (1000.0, 1000.0));
    assert!(top.bottom() <= gap.top() && gap.bottom() <= bottom.top());
    let mut split = 0.5;
    let at = pane_rects(area, split, true).1.center();
    drag_across(&ctx, at, at - vec2(0.0, 100.0), |ui| pane_divider(ui, pane_rects(area, split, true).1, area, true, &mut split, &mut Vec::new()));
    let top = pane_rects(area, split, true).0;
    assert!((top.height() - 197.0).abs() < 2.0, "top pane is {}", top.height());
    let at = pane_rects(area, split, true).1.center();
    drag_across(&ctx, at, pos2(at.x, 5.0), |ui| pane_divider(ui, pane_rects(area, split, true).1, area, true, &mut split, &mut Vec::new()));
    assert!(pane_rects(area, split, true).0.height() >= MIN_PANE_HEIGHT - 1.0);
}

#[test]
fn dragging_column_edges() {
    let ctx = egui::Context::default();
    let head = Rect::from_min_size(pos2(0.0, 100.0), vec2(500.0, 20.0));
    let mut set = ColumnWidths::default();
    let fit = |set: &ColumnWidths| ColWidths { size: set.size.unwrap_or(70.0), date: set.date.unwrap_or(120.0), date_format: "" };
    // The edge between names and sizes, dragged left: a wider Size column.
    let edge = columns(head, &fit(&set)).1.left_center();
    drag_across(&ctx, edge, edge - vec2(30.0, 0.0), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
    assert_eq!(set, ColumnWidths { size: Some(100.0), date: None });
    // The edge between sizes and dates, dragged right: a narrower date column, same size column.
    let edge = columns(head, &fit(&set)).2.left_center();
    drag_across(&ctx, edge, edge + vec2(50.0, 0.0), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
    assert_eq!(set, ColumnWidths { size: Some(100.0), date: Some(70.0) });
    // Names always keep some room.
    let edge = columns(head, &fit(&set)).1.left_center();
    drag_across(&ctx, edge, pos2(0.0, edge.y), |ui| column_handles(ui, head, &columns(head, &fit(&set)), &mut set, 0, &mut Vec::new()));
    assert!(columns(head, &fit(&set)).0.width() >= MIN_NAMES);
}


#[test]
fn ctrl_double_click_resets_everything() {
    let ctx = egui::Context::default();
    let area = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
    let mut split = 0.3;
    let mut actions = Vec::new();
    let at = pane_rects(area, split, false).1.center();
    let ctrl = egui::Modifiers::CTRL;
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: ctrl };
    for (n, events) in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![button(true)], vec![button(false)]].into_iter().enumerate() {
        let events = std::iter::once(Event::ModifiersChanged(ctrl)).chain(events).collect();
        let input = RawInput { screen_rect: Some(area), events, time: Some(n as f64 * 0.05), ..Default::default() };
        ctx.run_ui(input, |root| {
            egui::CentralPanel::default().show(root, |ui| pane_divider(ui, pane_rects(area, split, false).1, area, false, &mut split, &mut actions));
        }).drop_without_applying_deltas();
    }
    assert_eq!(split, 0.5);
    assert!(matches!(actions[..], [Action::RunId("reset_layout")]));
}

/// A row with few keys (Shift+Alt with one custom command, say) doesn't
/// stretch its buttons over the whole width; a full row still fills it.
#[test]
fn few_keys_dont_stretch_over_the_bar() {
    let sz = KeySizes { pad: 8.0, gap: 4.0, min_label: 20.0, more: 12.0 };
    let one = |n: usize| {
        let keys = vec![30.0; n];
        let labels = vec![60.0; n];
        let fit = fit_keys(1600.0, &keys, &labels, sz);
        button_widths(row_room(1600.0, n), &keys, &labels, fit, sz)
    };
    let b = one(1);
    assert!(b[0] < 1600.0 / FULL_ROW as f32, "one key: {b:?}");
    assert!(b[0] >= 68.0, "its label still fits: {b:?}");
    let full = one(FULL_ROW);
    assert_eq!(row_room(1600.0, FULL_ROW), 1600.0);
    assert!((full[0] - b[0]).abs() < 30.0, "as wide as in a full row: {} vs {}", full[0], b[0]);
}
