//! The right-click menu on a row (also the Menu key).

use super::*;

/// A searchable list of installed fonts. Returns true when the choice changed.
/// One entry in the keyboard's row menu: the command, its title and its keys.
pub struct MenuItem {
    pub id: &'static str,
    pub title: String,
    pub keys: String,
}

/// The keyboard's version of a row's right-click menu: arrows, Enter, Esc, or the
/// first letter of an item. Returns (close, the command chosen).
pub(super) fn row_menu_ui(ctx: &egui::Context, at: egui::Pos2, selected: &mut usize, items: &[MenuItem]) -> (bool, Option<&'static str>) {
    let n = items.len();
    if n == 0 {
        return (true, None);
    }
    let (esc, enter, up, down, home, end, typed) = ctx.input_mut(|i| {
        let mut k = |key| i.consume_key(Modifiers::NONE, key);
        let keys = (k(Key::Escape), k(Key::Enter), k(Key::ArrowUp), k(Key::ArrowDown), k(Key::Home) || k(Key::PageUp), k(Key::End) || k(Key::PageDown));
        let typed = i.events.iter().find_map(|e| match e {
            egui::Event::Text(t) => t.chars().next(),
            _ => None,
        });
        (keys.0, keys.1, keys.2, keys.3, keys.4, keys.5, typed)
    });
    if esc {
        return (true, None);
    }
    if enter {
        return (true, Some(items[*selected].id));
    }
    if down {
        *selected = (*selected + 1) % n;
    }
    if up {
        *selected = (*selected + n - 1) % n;
    }
    if home {
        *selected = 0;
    }
    if end {
        *selected = n - 1;
    }
    // A letter moves to the next item starting with it.
    if let Some(c) = typed.filter(|c| c.is_alphanumeric()).map(|c| c.to_lowercase().next().unwrap_or(c)) {
        let starts = |i: usize| items[i].title.to_lowercase().starts_with(c);
        if let Some(i) = (1..=n).map(|d| (*selected + d) % n).find(|&i| starts(i)) {
            *selected = i;
        }
    }
    let th = theme::c();
    let mut chosen = None;
    let r = egui::Area::new(egui::Id::unique("row_menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(340.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let font = FontId::proportional(ui.style().text_styles[&egui::TextStyle::Body].size);
            let small = egui::TextStyle::Small.resolve(ui.style());
            let row_h = theme::row_height(font.size);
            for (i, item) in items.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let paint = ui.painter_at(rect);
                if i == *selected {
                    paint.rect_filled(rect, 0.0, th.cursor);
                } else if resp.hovered() {
                    paint.rect_filled(rect, 0.0, th.text.gamma_multiply(0.05));
                }
                let on = |c| if i == *selected { theme::on_bar(c) } else { c };
                paint.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, &item.title, font.clone(), on(th.text));
                paint.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, &item.keys, small.clone(), on(th.dim));
                crate::a11y::row(&resp, || if item.keys.is_empty() { item.title.clone() } else { format!("{}, {}", item.title, item.keys) }, None);
                if i == *selected {
                    crate::a11y::cursor(ui.ctx(), resp.id, true);
                }
                if resp.clicked() {
                    chosen = Some(item.id);
                }
            }
        });
    });
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !r.response.rect.contains(p)));
    (outside || chosen.is_some(), chosen)
}
