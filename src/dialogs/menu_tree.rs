//! The User Menu dialog's list: the commands in no menu, then each menu with
//! its twelve places (Shift+Alt+F1–F12), empty ones too, so it shows which
//! keys are free. Commands move with Ctrl+↑/↓ or by dragging, menus fold with
//! ← and →. Everything here only changes the copy being edited; saving writes
//! it (command_files.rs).

use super::*;
use crate::command_files::SLOTS;
use crate::settings::CustomCommand;

/// What's picked in the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sel {
    Cmd(usize),
    Menu(usize),
    /// An empty place in a menu.
    Empty(usize, u8),
}

/// The commands and menus as they're being edited.
pub struct MenuEdit {
    pub list: Vec<CustomCommand>,
    pub menus: Vec<String>,
    /// Which menus are unfolded, beside `menus`.
    pub open: Vec<bool>,
    pub sel: Sel,
    /// The picked command's keys as typed.
    pub keys: String,
}

impl MenuEdit {
    /// The User Menu showing on the keys (`active`) starts unfolded; with
    /// no commands outside menus, its first command is picked.
    pub fn new(list: Vec<CustomCommand>, menus: Vec<String>, active: Option<&str>) -> MenuEdit {
        let open = menus.iter().map(|m| Some(m.as_str()) == active).collect();
        let mut e = MenuEdit { list, menus, open, sel: Sel::Menu(0), keys: String::new() };
        let first = e.rows().into_iter().find(|r| matches!(r, Sel::Cmd(_))).or_else(|| e.rows().first().copied());
        e.pick(first.unwrap_or(Sel::Menu(0)));
        e
    }

    fn menu_of(&self, i: usize) -> Option<usize> {
        let m = self.list[i].menu.as_ref()?;
        self.menus.iter().position(|x| x == m)
    }

    /// The command in menu `mi`'s place `n`.
    fn at_slot(&self, mi: usize, n: u8) -> Option<usize> {
        self.list.iter().position(|c| c.slot == Some(n) && c.menu.as_ref() == self.menus.get(mi))
    }

    /// The list's rows, top to bottom.
    pub fn rows(&self) -> Vec<Sel> {
        let mut rows: Vec<Sel> = (0..self.list.len()).filter(|&i| self.menu_of(i).is_none()).map(Sel::Cmd).collect();
        for mi in 0..self.menus.len() {
            rows.push(Sel::Menu(mi));
            if self.open[mi] {
                rows.extend((1..=SLOTS).map(|n| self.at_slot(mi, n).map_or(Sel::Empty(mi, n), Sel::Cmd)));
                rows.extend((0..self.list.len()).filter(|&i| self.menu_of(i) == Some(mi) && self.list[i].slot.is_none()).map(Sel::Cmd));
            }
        }
        rows
    }

    pub fn pick(&mut self, s: Sel) {
        self.sel = s;
        self.keys = match s {
            Sel::Cmd(i) => self.list.get(i).map(|c| c.keys.join(", ")).unwrap_or_default(),
            _ => String::new(),
        };
    }

    /// ↑ / ↓: the row above or below.
    pub fn step(&mut self, by: isize) {
        let rows = self.rows();
        let at = rows.iter().position(|r| *r == self.sel).unwrap_or(0) as isize;
        if let Some(&r) = rows.get((at + by).clamp(0, rows.len().max(1) as isize - 1) as usize) {
            self.pick(r);
        }
    }

    /// The menu the picked row is in (or is).
    fn sel_menu(&self) -> Option<usize> {
        match self.sel {
            Sel::Cmd(i) => self.menu_of(i),
            Sel::Menu(mi) | Sel::Empty(mi, _) => Some(mi),
        }
    }

    /// ← / →: folds or unfolds the picked row's menu.
    pub fn fold(&mut self, open: bool) {
        if let Some(mi) = self.sel_menu() {
            self.open[mi] = open;
            if !open {
                self.pick(Sel::Menu(mi));
            }
        }
    }

    fn free_slot(&self, mi: usize, from_top: bool) -> Option<u8> {
        let mut slots: Vec<u8> = (1..=SLOTS).collect();
        if !from_top {
            slots.reverse();
        }
        slots.into_iter().find(|&n| self.at_slot(mi, n).is_none())
    }

    /// Puts command `i` in menu `mi`'s place `n` (or in no menu).
    fn put(&mut self, i: usize, to: Option<(usize, Option<u8>)>) {
        let c = &mut self.list[i];
        match to {
            Some((mi, n)) => {
                c.menu = Some(self.menus[mi].clone());
                c.slot = n;
                self.open[mi] = true;
            }
            None => (c.menu, c.slot) = (None, None),
        }
    }

    /// A new command: in the picked empty place, the picked menu's first
    /// free one, or after the picked command in no menu.
    pub fn new_command(&mut self, title: String) {
        let to = match self.sel {
            Sel::Empty(mi, n) => Some((mi, Some(n))),
            Sel::Menu(mi) => Some((mi, self.free_slot(mi, true))),
            Sel::Cmd(i) => self.menu_of(i).map(|mi| (mi, self.free_slot(mi, true))),
        };
        let at = match self.sel {
            Sel::Cmd(i) if to.is_none() => i + 1,
            _ => self.list.len(),
        };
        self.list.insert(at, CustomCommand { title, ..CustomCommand::default() });
        if to.is_some() {
            self.put(at, to);
        }
        self.pick(Sel::Cmd(at));
    }

    /// A new menu after the picked one's, named `name` (made unique).
    pub fn new_menu(&mut self, name: &str) {
        let name = (1..).map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") }).find(|n| !self.menus.contains(n)).unwrap_or_default();
        let at = self.sel_menu().map_or(self.menus.len(), |mi| mi + 1);
        self.menus.insert(at, name);
        self.open.insert(at, true);
        self.pick(Sel::Menu(at));
    }

    /// Removes the picked command, or the picked menu with its commands.
    pub fn remove(&mut self) {
        let rows = self.rows();
        let at = rows.iter().position(|r| *r == self.sel).unwrap_or(0);
        match self.sel {
            Sel::Cmd(i) => {
                let place = self.menu_of(i).and_then(|mi| Some((mi, self.list[i].slot?)));
                self.list.remove(i);
                match place {
                    Some((mi, n)) => self.pick(Sel::Empty(mi, n)),
                    None => {
                        let rows = self.rows();
                        self.pick(rows.get(at.min(rows.len().saturating_sub(1))).copied().unwrap_or(Sel::Menu(0)));
                    }
                }
            }
            Sel::Menu(mi) => {
                let name = self.menus.remove(mi);
                self.open.remove(mi);
                self.list.retain(|c| c.menu.as_ref() != Some(&name));
                let rows = self.rows();
                self.pick(rows.get(at.min(rows.len().saturating_sub(1))).copied().unwrap_or(Sel::Menu(0)));
            }
            Sel::Empty(..) => {}
        }
    }

    /// Renames menu `mi`, and so where its commands are.
    pub fn rename_menu(&mut self, mi: usize, name: String) {
        let old = std::mem::replace(&mut self.menus[mi], name.clone());
        for c in self.list.iter_mut().filter(|c| c.menu.as_ref() == Some(&old)) {
            c.menu = Some(name.clone());
        }
    }

    /// Ctrl+↑ / ↓. A menu moves among the menus. A command in a menu changes
    /// places with the one above or below (or the empty place); past the
    /// first or last it goes into the menu before or after, at the free
    /// place nearest, and above the first menu out of all of them. One in
    /// no menu changes places with its neighbour, and below the last goes
    /// into the first menu.
    pub fn shift(&mut self, by: isize) {
        let down = by > 0;
        match self.sel {
            Sel::Menu(mi) => {
                let to = mi as isize + by;
                if to >= 0 && (to as usize) < self.menus.len() {
                    self.menus.swap(mi, to as usize);
                    self.open.swap(mi, to as usize);
                    self.pick(Sel::Menu(to as usize));
                }
            }
            Sel::Empty(..) => {}
            Sel::Cmd(i) => match (self.menu_of(i), self.list[i].slot) {
                (None, _) => {
                    let loose: Vec<usize> = (0..self.list.len()).filter(|&j| self.menu_of(j).is_none()).collect();
                    let k = loose.iter().position(|&j| j == i).unwrap_or(0) as isize + by;
                    if k >= 0 && (k as usize) < loose.len() {
                        let j = loose[k as usize];
                        self.list.swap(i, j);
                        self.pick(Sel::Cmd(j));
                    } else if down && !self.menus.is_empty() {
                        self.enter_menu(i, 0, true);
                    }
                }
                (Some(mi), Some(n)) => {
                    let to = n as isize + by;
                    if (1..=SLOTS as isize).contains(&to) {
                        let to = to as u8;
                        if let Some(j) = self.at_slot(mi, to) {
                            self.list[j].slot = Some(n);
                        }
                        self.list[i].slot = Some(to);
                    } else {
                        self.out_of_menu(i, mi, down);
                    }
                }
                // In a menu without a place: into its nearest free one.
                (Some(mi), None) => match self.free_slot(mi, down) {
                    Some(n) if !down => self.list[i].slot = Some(n),
                    _ => self.out_of_menu(i, mi, down),
                },
            },
        }
    }

    /// Command `i` into menu `mi` or the first one after (`down`) or before
    /// it with a free place.
    fn enter_menu(&mut self, i: usize, mut mi: usize, down: bool) {
        loop {
            if let Some(n) = self.free_slot(mi, down) {
                self.put(i, Some((mi, Some(n))));
                return;
            }
            match (down, mi) {
                (true, m) if m + 1 < self.menus.len() => mi += 1,
                (false, m) if m > 0 => mi -= 1,
                _ => return,
            }
        }
    }

    fn out_of_menu(&mut self, i: usize, mi: usize, down: bool) {
        if down {
            if mi + 1 < self.menus.len() {
                self.enter_menu(i, mi + 1, true);
            }
        } else if mi > 0 {
            self.enter_menu(i, mi - 1, false);
        } else {
            // Above the first menu: in none, last of those.
            self.put(i, None);
            let c = self.list.remove(i);
            let at = (0..self.list.len()).rfind(|&j| self.menu_of(j).is_none()).map_or(0, |j| j + 1);
            self.list.insert(at, c);
            self.pick(Sel::Cmd(at));
        }
    }

    /// Command `i` dropped on `on`: an empty place takes it; a command in a
    /// menu changes places with it; a command in no menu has it put before
    /// it; a menu's name puts it in its first free place.
    pub fn drop_on(&mut self, i: usize, on: Sel) {
        if on == Sel::Cmd(i) {
            return;
        }
        let from = self.menu_of(i).map(|mi| (mi, self.list[i].slot));
        match on {
            Sel::Empty(mi, n) => self.put(i, Some((mi, Some(n)))),
            Sel::Menu(mi) => {
                if self.menu_of(i) != Some(mi) || self.list[i].slot.is_none() {
                    if let Some(n) = self.free_slot(mi, true) {
                        self.put(i, Some((mi, Some(n))));
                    }
                }
            }
            Sel::Cmd(j) => match self.menu_of(j).map(|mi| (mi, self.list[j].slot)) {
                Some(to) => {
                    self.put(j, from);
                    self.put(i, Some(to));
                }
                None => {
                    self.put(i, None);
                    let c = self.list.remove(i);
                    let at = if j > i { j - 1 } else { j };
                    self.list.insert(at, c);
                    return self.pick(Sel::Cmd(at));
                }
            },
        }
        self.pick(Sel::Cmd(i));
    }
}

/// Draws the list. Gives a row clicked, a command dropped on a row, and a
/// menu whose fold arrow was clicked. Rows are painted here, so the keys
/// line up in a column and a menu's name gets a band of its own.
pub(super) fn tree_ui(ui: &mut egui::Ui, e: &MenuEdit) -> (Option<Sel>, Option<(usize, Sel)>, Option<usize>) {
    let th = theme::c();
    let (mut picked, mut dropped, mut folded) = (None, None, None);
    let small = egui::TextStyle::Small.resolve(ui.style());
    let body = egui::TextStyle::Body.resolve(ui.style());
    let strong_w = |t: &str, f: &egui::FontId, c: Color32| ui.painter().layout_no_wrap(t.to_string(), f.clone(), c);
    let pad = 6.0;
    let chip_w = strong_w("F12", &small, th.dim).size().x + 2.0 * pad;
    let arrow_w = strong_w("▾", &body, th.dim).size().x + 2.0 * pad;
    let h = ui.spacing().interact_size.y + 2.0;
    let width = ui.available_width();
    // One line, cut with "…" to fit.
    let line = |ui: &egui::Ui, t: &str, f: &egui::FontId, c: Color32, w: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(t.to_string(), f.clone(), c);
        job.wrap = egui::text::TextWrapping { max_width: w.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        ui.painter().layout_job(job)
    };
    for row in e.rows() {
        if matches!(row, Sel::Menu(mi) if mi > 0) {
            ui.add_space(4.0);
        }
        let (rect, r) = ui.allocate_exact_size(vec2(width, h), egui::Sense::click_and_drag());
        let sel = e.sel == row;
        let fg = if sel { ui.visuals().selection.stroke.color } else { th.text };
        let fill = if sel {
            Some(ui.visuals().selection.bg_fill)
        } else if matches!(row, Sel::Menu(_)) {
            Some(ui.visuals().widgets.inactive.weak_bg_fill)
        } else if r.hovered() {
            Some(ui.visuals().widgets.hovered.weak_bg_fill)
        } else {
            None
        };
        let p = ui.painter();
        if let Some(f) = fill {
            p.rect_filled(rect, 3.0, f);
        }
        let mid = rect.center().y;
        let chip = |n: Option<u8>| {
            if let Some(n) = n {
                let g = p.layout_no_wrap(format!("F{n}"), small.clone(), if sel { fg } else { th.dim });
                p.galley(egui::pos2(rect.left() + chip_w - pad - g.size().x, mid - g.size().y / 2.0), g, th.dim);
            }
        };
        match row {
            Sel::Menu(mi) => {
                let g = p.layout_no_wrap(if e.open[mi] { "▾" } else { "▸" }.into(), body.clone(), th.dim);
                p.galley(egui::pos2(rect.left() + pad, mid - g.size().y / 2.0), g, th.dim);
                let count = e.list.iter().filter(|c| c.menu.as_ref() == Some(&e.menus[mi])).count();
                let name = if e.open[mi] || count == 0 { e.menus[mi].clone() } else { format!("{}  · {count}", e.menus[mi]) };
                let g = line(ui, &name, &body, if sel { fg } else { ui.visuals().strong_text_color() }, width - arrow_w - pad);
                p.galley(egui::pos2(rect.left() + arrow_w, mid - g.size().y / 2.0), g, fg);
                let on_arrow = r.interact_pointer_pos().is_some_and(|q| q.x < rect.left() + arrow_w);
                if r.clicked() && on_arrow || r.double_clicked() {
                    folded = Some(mi);
                }
            }
            Sel::Cmd(i) => {
                let c = &e.list[i];
                let title = if c.title.trim().is_empty() { tr!("custom-edit-untitled") } else { c.title.clone() };
                let x = if c.menu.is_some() { chip_w } else { pad };
                chip(c.slot);
                let g = line(ui, &title, &body, if c.off && !sel { th.dim } else { fg }, width - x - pad);
                p.galley(egui::pos2(rect.left() + x, mid - g.size().y / 2.0), g, fg);
                r.dnd_set_drag_payload(i);
            }
            Sel::Empty(_, n) => chip(Some(n)),
        }
        if r.clicked() {
            picked = Some(row);
        }
        if let Some(i) = r.dnd_release_payload::<usize>() {
            dropped = Some((*i, row));
        }
        if r.dnd_hover_payload::<usize>().is_some() {
            ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.5, th.accent), egui::StrokeKind::Inside);
        }
    }
    (picked, dropped, folded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(title: &str, menu: Option<&str>, slot: Option<u8>) -> CustomCommand {
        CustomCommand { title: title.into(), run: "x".into(), menu: menu.map(str::to_string), slot, ..Default::default() }
    }

    fn edit() -> MenuEdit {
        let list = vec![cmd("Loose", None, None), cmd("Resize", Some("Photo"), Some(1)), cmd("Collage", Some("Photo"), Some(2)), cmd("Convert", Some("Music"), Some(1))];
        let mut e = MenuEdit::new(list, vec!["Photo".into(), "Music".into()], Some("Photo"));
        e.open = vec![true, true];
        e
    }

    fn place(e: &MenuEdit, title: &str) -> (Option<String>, Option<u8>) {
        let c = e.list.iter().find(|c| c.title == title).unwrap();
        (c.menu.clone(), c.slot)
    }

    fn sel(e: &mut MenuEdit, title: &str) {
        let i = e.list.iter().position(|c| c.title == title).unwrap();
        e.pick(Sel::Cmd(i));
    }

    #[test]
    fn the_list_shows_every_place() {
        let e = edit();
        let rows = e.rows();
        assert_eq!(rows.len(), 1 + (1 + 12) * 2, "the loose one, then each menu with its twelve places");
        assert_eq!(rows[..4], [Sel::Cmd(0), Sel::Menu(0), Sel::Cmd(1), Sel::Cmd(2)]);
        assert_eq!(rows[4], Sel::Empty(0, 3));
        let mut e = e;
        e.pick(Sel::Cmd(2));
        e.fold(false);
        assert_eq!(e.sel, Sel::Menu(0), "folding picks the menu");
        assert_eq!(e.rows().len(), 1 + 1 + 13);
        let first = MenuEdit::new(edit().list, vec!["Photo".into(), "Music".into()], Some("Music"));
        assert_eq!(first.open, [false, true], "the menu showing on the keys starts open");
    }

    #[test]
    fn commands_move_through_places_and_menus() {
        let mut e = edit();
        sel(&mut e, "Resize");
        e.shift(1);
        assert_eq!(place(&e, "Resize"), (Some("Photo".into()), Some(2)));
        assert_eq!(place(&e, "Collage"), (Some("Photo".into()), Some(1)), "they change places");
        e.shift(1);
        assert_eq!(place(&e, "Resize"), (Some("Photo".into()), Some(3)), "into an empty place");
        for _ in 0..9 {
            e.shift(1);
        }
        assert_eq!(place(&e, "Resize"), (Some("Photo".into()), Some(12)));
        e.shift(1);
        assert_eq!(place(&e, "Resize"), (Some("Music".into()), Some(2)), "past the last place: the next menu's first free one");
        e.shift(-1);
        assert_eq!(place(&e, "Resize"), (Some("Music".into()), Some(1)));
        assert_eq!(place(&e, "Convert"), (Some("Music".into()), Some(2)));
        // Up past Music's first place: Photo's last free one.
        e.shift(-1);
        assert_eq!(place(&e, "Resize"), (Some("Photo".into()), Some(12)));
        // And Collage up past the first menu: in no menu, after Loose.
        sel(&mut e, "Collage");
        e.shift(-1);
        assert_eq!(place(&e, "Collage"), (None, None));
        assert_eq!(e.list.iter().filter(|c| c.menu.is_none()).map(|c| c.title.as_str()).collect::<Vec<_>>(), ["Loose", "Collage"]);
        assert_eq!(e.sel, Sel::Cmd(1), "still picked");
        // In no menu, it changes places with its neighbour, and below the last
        // goes into the first menu.
        e.shift(-1);
        assert_eq!(e.list[0].title, "Collage");
        e.shift(1);
        e.shift(1);
        assert_eq!(place(&e, "Collage"), (Some("Photo".into()), Some(1)));
    }

    #[test]
    fn new_and_removed() {
        let mut e = edit();
        e.pick(Sel::Empty(0, 7));
        e.new_command("New".into());
        assert_eq!(place(&e, "New"), (Some("Photo".into()), Some(7)), "in the empty place picked");
        e.pick(Sel::Menu(1));
        e.new_command("Two".into());
        assert_eq!(place(&e, "Two"), (Some("Music".into()), Some(2)), "the menu's first free place");
        sel(&mut e, "Loose");
        e.new_command("Three".into());
        assert_eq!(e.list[1].title, "Three", "after the one picked, in no menu");
        e.new_menu("Video");
        assert_eq!(e.menus, ["Photo", "Music", "Video"]);
        e.pick(Sel::Menu(0));
        e.new_menu("Video");
        assert_eq!(e.menus, ["Photo", "Video 2", "Music", "Video"], "after the picked one, its own name");
        e.rename_menu(2, "Songs".into());
        assert_eq!(place(&e, "Convert"), (Some("Songs".into()), Some(1)), "renaming takes its commands along");
        e.pick(Sel::Menu(2));
        e.remove();
        assert!(!e.list.iter().any(|c| c.title == "Convert" || c.title == "Two"), "a removed menu takes its commands");
        sel(&mut e, "Resize");
        e.remove();
        assert_eq!(e.sel, Sel::Empty(0, 1), "where it was is empty now");
    }

    #[test]
    fn dropping() {
        let mut e = edit();
        let i = |e: &MenuEdit, t: &str| e.list.iter().position(|c| c.title == t).unwrap();
        e.drop_on(i(&e, "Loose"), Sel::Empty(1, 5));
        assert_eq!(place(&e, "Loose"), (Some("Music".into()), Some(5)));
        e.drop_on(i(&e, "Resize"), Sel::Cmd(i(&e, "Convert")));
        assert_eq!(place(&e, "Resize"), (Some("Music".into()), Some(1)));
        assert_eq!(place(&e, "Convert"), (Some("Photo".into()), Some(1)), "they change places");
        e.drop_on(i(&e, "Collage"), Sel::Menu(1));
        assert_eq!(place(&e, "Collage"), (Some("Music".into()), Some(2)));
    }
}
