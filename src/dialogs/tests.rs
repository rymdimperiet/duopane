use super::*;
use crate::fs_ops::Conflict;

/// F2 in the command palette waits for a key; Ctrl+C comes as a clipboard
/// event and still counts, Del and Backspace clear and reset, Esc leaves it.
#[test]
fn palette_takes_a_new_key() {
    use crate::app::CmdRef;
    use crate::commands::Shortcut;
    let ctx = egui::Context::default();
    let item = |i: usize, t: &str| PaletteItem { title: t.into(), detail: String::new(), target: PaletteTarget::Cmd(CmdRef::Builtin(i)), boost: 0 };
    let mut st = PaletteState::new(PaletteKind::Commands, vec![item(0, "Copy"), item(1, "Move")]);
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let frame = |st: &mut PaletteState, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 700.0))), events, ..Default::default() };
        let mut out = (false, None);
        ctx.run_ui(input, |ui| out = palette_ui(ui.ctx(), st)).drop_without_applying_deltas();
        out
    };
    frame(&mut st, vec![]);
    frame(&mut st, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    frame(&mut st, vec![key(Key::F2, Modifiers::NONE)]);
    assert_eq!(st.capture, Some(CmdRef::Builtin(1)));
    // Ctrl and Shift come as keys of their own first, as from a real keyboard.
    frame(&mut st, vec![key(Key::ControlLeft, Modifiers::NONE)]);
    frame(&mut st, vec![key(Key::ShiftLeft, Modifiers::CTRL), key(Key::AltLeft, Modifiers::CTRL | Modifiers::SHIFT)]);
    assert_eq!(st.capture, Some(CmdRef::Builtin(1)), "still waiting for the key itself");
    let (close, pick) = frame(&mut st, vec![key(Key::K, Modifiers::CTRL | Modifiers::SHIFT | Modifiers::ALT), egui::Event::Text("K".into())]);
    assert!(!close && pick.is_none(), "the palette stays open");
    assert!(st.query.is_empty(), "the key didn't land in the search box");
    match st.rebind.take() {
        Some((CmdRef::Builtin(1), Rebind::Set(s))) => assert_eq!(s, Shortcut::parse("Ctrl+Alt+Shift+K").unwrap()),
        _ => panic!("no new key"),
    }
    let mut press = |e: egui::Event| {
        frame(&mut st, vec![key(Key::F2, Modifiers::NONE)]);
        frame(&mut st, vec![e]);
        st.rebind.take().map(|(_, r)| r)
    };
    assert!(matches!(press(egui::Event::Copy), Some(Rebind::Set(s)) if s.label() == "Ctrl+C"));
    assert!(matches!(press(key(Key::Delete, Modifiers::NONE)), Some(Rebind::Clear)));
    assert!(matches!(press(key(Key::Backspace, Modifiers::NONE)), Some(Rebind::Default)));
    assert!(press(key(Key::Escape, Modifiers::NONE)).is_none());
    assert!(st.capture.is_none());
    // Esc out of key capture leaves the palette open; the next one closes it.
    assert!(frame(&mut st, vec![key(Key::Escape, Modifiers::NONE)]).0);
}

/// The focused button keeps its size under the mouse, so the dialog
/// around it doesn't jump.
#[test]
fn focused_button_keeps_its_size_when_hovered() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &crate::settings::Settings::default());
    let frame = |events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), events, ..Default::default() };
        let mut rect = egui::Rect::NOTHING;
        ctx.run_ui(input, |ui| rect = add_button(ui, true, egui::Button::new(egui::RichText::new("Clear").strong()), true).rect).drop_without_applying_deltas();
        rect
    };
    let idle = frame(vec![]);
    frame(vec![egui::Event::PointerMoved(idle.center())]);
    let hovered = frame(vec![egui::Event::PointerMoved(idle.center())]);
    assert_eq!(idle.size(), hovered.size());
}

/// Tab goes round the dialog's own fields and buttons, never out to the
/// key bar (or anything else) behind it; a drop-down in the dialog still works.
#[test]
fn tab_stays_in_the_dialog() {
    struct Drawn {
        behind: Vec<egui::Id>,
        inside: Vec<egui::Id>,
        combo: egui::Rect,
        second: egui::Rect,
    }
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &crate::settings::Settings::default());
    let (mut a, mut b, mut pick) = (String::new(), String::new(), 0);
    let mut frame = |events: Vec<egui::Event>| -> Drawn {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 700.0))), events, ..Default::default() };
        let mut d = Drawn { behind: vec![], inside: vec![], combo: egui::Rect::NOTHING, second: egui::Rect::NOTHING };
        ctx.run_ui(input, |root| {
            // The key bar, under the dialog.
            d.behind = (0..3).map(|i| root.button(format!("F{i}")).id).collect();
            dialog(root.ctx(), "Test").show(root.ctx(), |ui| {
                d.inside = vec![ui.text_edit_singleline(&mut a).id, ui.text_edit_singleline(&mut b).id];
                d.combo = egui::ComboBox::from_id_salt("pick").selected_text(format!("{pick}")).show_ui(ui, |ui| {
                    d.second = ui.selectable_value(&mut pick, 2, "2").rect;
                }).response.rect;
                d.inside.push(ui.button("OK").id);
            });
        }).drop_without_applying_deltas();
        d
    };
    frame(vec![]);
    let d = frame(vec![]);
    let tab = egui::Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut seen = std::collections::HashSet::new();
    for _ in 0..12 {
        frame(vec![tab.clone()]);
        let f = ctx.memory(|m| m.focused());
        assert!(f.is_none_or(|f| !d.behind.contains(&f)), "Tab went out of the dialog");
        seen.extend(f);
    }
    assert!(d.inside.iter().any(|i| seen.contains(i)), "Tab went round the dialog's own fields");
    // The drop-down opens over the dialog, and its choices can be clicked.
    let click = |p: egui::Pos2| vec![
        egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
    ];
    frame(vec![egui::Event::PointerMoved(d.combo.center())]);
    frame(click(d.combo.center()));
    let open = frame(vec![]);
    frame(vec![egui::Event::PointerMoved(open.second.center())]);
    drop(frame(click(open.second.center())));
    frame(vec![]);
    drop(frame);
    assert_eq!(pick, 2, "a choice in the drop-down was picked");
}

/// Tab onto a number field (batch rename's counter) mustn't change its size.
#[test]
fn number_fields_keep_their_size_when_focused() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &crate::settings::Settings::default());
    let mut v: i64 = 1;
    let mut frame = |events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), events, ..Default::default() };
        let mut out = (egui::Rect::NOTHING, false);
        ctx.run_ui(input, |ui| {
            let row = ui.horizontal(|ui| {
                ui.label("start");
                let r = number_field(ui, egui::DragValue::new(&mut v));
                out.1 = r.has_focus();
            });
            out.0 = row.response.rect;
        }).drop_without_applying_deltas();
        out
    };
    let (idle, _) = frame(vec![]);
    let tab = egui::Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    frame(vec![tab]);
    let (focused, has) = frame(vec![]);
    assert!(has, "Tab put the focus on it");
    assert_eq!(idle.size(), focused.size());
}

/// A number field has the same background as the text boxes beside it.
#[test]
fn number_fields_look_like_text_boxes() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx, &crate::settings::Settings::default());
    let (mut text, mut v) = (String::from("a"), 1i64);
    let (mut t_rect, mut n_rect) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))), ..Default::default() };
    let out = ctx.run_ui(input, |ui| {
        t_rect = ui.text_edit_singleline(&mut text).rect;
        n_rect = number_field(ui, egui::DragValue::new(&mut v)).rect;
    });
    // The fill of the box drawn where each one is.
    let fill = |r: egui::Rect| {
        out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Rect(s) if s.rect.intersects(r) && s.rect.area() >= r.area() * 0.5 && s.fill != egui::Color32::TRANSPARENT => Some(s.fill),
            _ => None,
        })
    };
    let (t, n) = (fill(t_rect), fill(n_rect));
    out.drop_without_applying_deltas();
    assert!(t.is_some(), "the text box has a background");
    assert_eq!(n, t);
}

/// Opens the conflict dialog, presses `keys` one frame each, and returns the
/// answer it gave (if any).
fn press(keys: &[Key]) -> Option<Reply> {
    let info = |p: &str| FileInfo::of(Path::new(p));
    let (q, _rx) = Conflict::for_test(info("/new/x.txt"), info("/old/x.txt"), PathBuf::from("/old/x.txt"));
    let mut d = ConflictDialog::new(q);
    let ctx = egui::Context::default();
    let mut answer = None;
    let mut frame = |events: Vec<egui::Event>| {
        let input = egui::RawInput { events, ..Default::default() };
        ctx.run_pass(input, |ctx| {
            if let Some(r) = d.ui(ctx) {
                answer = Some(r);
            }
        }).drop_without_applying_deltas();
    };
    frame(vec![]);
    for &key in keys {
        frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    }
    answer
}

#[test]
fn keyboard_row_menu() {
    let ctx = egui::Context::default();
    let menu = crate::ui::row_menu("notes", false, false);
    let items: Vec<MenuItem> = menu.iter().map(|(id, t)| MenuItem { id, title: t.clone(), keys: String::new() }).collect();
    let run = |events: Vec<egui::Event>, selected: &mut usize| {
        let mut out = (false, None);
        let input = egui::RawInput { events, ..Default::default() };
        ctx.run_pass(input, |ctx| out = row_menu_ui(ctx, egui::pos2(10.0, 10.0), selected, &items)).drop_without_applying_deltas();
        out
    };
    let key = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let mut sel = 0;
    assert_eq!(run(vec![], &mut sel), (false, None));
    assert_eq!(run(vec![key(Key::ArrowDown)], &mut sel), (false, None));
    assert_eq!(run(vec![key(Key::Enter)], &mut sel), (true, Some("open_with")));
    // Up from the top wraps to the last item; a letter jumps to the next item starting with it.
    let mut sel = 0;
    run(vec![key(Key::ArrowUp)], &mut sel);
    assert_eq!(menu[sel].0, "properties");
    run(vec![egui::Event::Text("r".into())], &mut sel);
    assert_eq!(menu[sel].0, "rename");
    assert_eq!(run(vec![key(Key::Escape)], &mut sel), (true, None));
}

#[test]
fn long_paths_lose_their_start() {
    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |root| {
        egui::CentralPanel::default().show(root, |ui| {
            let font = FontId::proportional(14.0);
            let path = "~/.cache/duopane/mounts/per@host/.cache/com.bitwarden.desktop";
            assert_eq!(fit_end(ui, path, 10_000.0, &font), path);
            let short = fit_end(ui, path, 250.0, &font);
            assert!(short.starts_with('…') && short.ends_with("com.bitwarden.desktop"), "{short}");
            assert!(text_width(ui, &short, &font) <= 250.0);
            assert_eq!(fit_end(ui, path, 1.0, &font), "");
        });
    }).drop_without_applying_deltas();
}

#[test]
fn about_box() {
    let date = env!("DUOPANE_BUILD_DATE");
    assert!(date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-', "{date}");
    eprintln!("about: {} | {} | {} | {} | {}", env!("DUOPANE_COMMIT"), date, env!("DUOPANE_PROFILE"), env!("DUOPANE_TARGET"), env!("DUOPANE_RUSTC"));
    // It draws, and stays open until closed.
    let ctx = egui::Context::default();
    let mut closed = true;
    ctx.run_pass(egui::RawInput::default(), |ctx| closed = about_ui(ctx, None)).drop_without_applying_deltas();
    assert!(!closed);
}

#[test]
fn conflict_dialog_keys() {
    // The focus starts on Skip: a stray Enter never overwrites.
    assert_eq!(press(&[Key::Enter]), Some(Reply::Skip));
    assert_eq!(press(&[Key::ArrowLeft, Key::Enter]), Some(Reply::Overwrite));
    assert_eq!(press(&[Key::ArrowDown, Key::Enter]), Some(Reply::All(ConflictPolicy::Skip)));
    assert_eq!(press(&[Key::ArrowLeft, Key::ArrowDown, Key::ArrowDown, Key::Enter]), Some(Reply::All(ConflictPolicy::OverwriteOlder)));
    assert_eq!(press(&[Key::Escape]), Some(Reply::Cancel));
    // "Other" opens the extra row with the focus on its first button.
    let other = [Key::ArrowDown, Key::ArrowDown, Key::ArrowRight, Key::Enter];
    assert_eq!(press(&[&other[..], &[Key::Enter]].concat()), Some(Reply::All(ConflictPolicy::OverwriteSmaller)));
    assert_eq!(press(&[&other[..], &[Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::Enter]].concat()), Some(Reply::All(ConflictPolicy::RenameExisting)));
    // Rename suggests a free name; Enter accepts it, Esc goes back to the choices.
    assert_eq!(press(&[Key::ArrowRight, Key::Enter, Key::Enter]), Some(Reply::RenameTo(PathBuf::from("/old/x copy.txt"))));
    assert_eq!(press(&[Key::ArrowRight, Key::Enter, Key::Escape]), None);
    // Compare can't run on files that don't exist, so nothing happens.
    assert_eq!(press(&[Key::ArrowDown, Key::ArrowRight, Key::Enter]), None);
}

/// While a dialog is up, what's behind it isn't hovered, so it shows no tooltips.
#[test]
fn nothing_behind_a_dialog_is_hovered() {
    let ctx = egui::Context::default();
    let at = pos2(50.0, 50.0);
    for dimmed in [false, true] {
        let mut hovered = false;
        for _ in 0..3 {
            let input = egui::RawInput { events: vec![egui::Event::PointerMoved(at)], ..Default::default() };
            ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let r = ui.put(egui::Rect::from_center_size(at, vec2(80.0, 30.0)), egui::Button::new("row")).on_hover_text("tip");
                    hovered = r.hovered();
                });
                if dimmed {
                    dim_behind(&ctx);
                }
            })
            .drop_without_applying_deltas();
        }
        assert_eq!(hovered, !dimmed, "dimmed: {dimmed}");
    }
}

/// Each dialog is as wide as its contents, even after a wider one.
#[test]
fn a_dialog_isnt_as_wide_as_the_last_one() {
    let ctx = egui::Context::default();
    let width = |w: f32| {
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 900.0))), ..Default::default() };
            ctx.run_ui(input, |_| {
                dialog(&ctx, "t").show(&ctx, |ui| ui.set_width(w));
            })
            .drop_without_applying_deltas();
        }
        ctx.memory(|m| m.area_rect(egui::Id::unique("modal_dialog"))).unwrap().width()
    };
    let wide = width(1100.0);
    let narrow = width(520.0);
    assert!(wide > 1100.0 && narrow < 600.0, "{wide} then {narrow}");
}
