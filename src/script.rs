//! DUOPANE_SCRIPT, in debug builds only: drives the window through a list of
//! steps and saves screenshots, so a change can be seen working in the real
//! app. The steps go into Duopane's own input (`raw_input_hook`), never to
//! the desktop, so nothing can be typed into another window. Run it with a
//! home of its own (`sh tools/drive.sh`), since keys can do anything a user can.
//!
//! Steps are separated by `;` or new lines (the variable can also name a file
//! holding them), and each waits `PACE` after the one before:
//!
//! - `ctrl+f`, `shift+alt+down`, `f3`, `a` … a key pressed and let go, as in the settings file
//! - `type holiday` text typed (into whatever has the keyboard)
//! - `hold shift+alt` keeps those held, as for the key bar's rows; `hold` alone lets go
//! - `move X Y`, `click X Y` the pointer, in points from the window's top left
//! - `wait 500` milliseconds more
//! - `size 1200x800` the window's inner size, in points
//! - `shot name` saves Duopane's window as `name.png` in DUOPANE_SHOTS (or the
//!   temporary folder)
//! - `quit` closes Duopane once the screenshots are saved
//!
//! Only the main window: keys go nowhere else, and eframe's glow backend takes
//! no screenshots of other windows, so a detached viewer can't be seen either.

use crate::commands::Shortcut;
use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Time between steps, for the UI to settle (and folders to load).
const PACE: Duration = Duration::from_millis(150);
/// Before the first step: the window has to be mapped and drawn.
const START: Duration = Duration::from_millis(800);

#[derive(Debug, PartialEq)]
enum Step {
    Key(Modifiers, Key),
    Type(String),
    Hold(Modifiers),
    Move(f32, f32),
    Click(f32, f32),
    /// The second half of a click, a frame later, so egui sees it as one.
    Release(f32, f32),
    Wait(u64),
    Size(f32, f32),
    Shot(String),
    Quit,
}

pub struct Script {
    steps: VecDeque<Step>,
    next: Instant,
    held: Modifiers,
    dir: PathBuf,
    /// Screenshots asked for but not yet written.
    saving: Arc<AtomicUsize>,
}

fn modifiers(s: &Shortcut) -> Modifiers {
    Modifiers { alt: s.alt, ctrl: s.ctrl, shift: s.shift, mac_cmd: false, command: s.ctrl }
}

fn parse(text: &str) -> Result<VecDeque<Step>, String> {
    let point = |args: &str| -> Option<(f32, f32)> {
        let (x, y) = args.split_once(' ')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    };
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(|s| {
            let (word, args) = s.split_once(' ').map_or((s, ""), |(w, a)| (w, a.trim()));
            let bad = || format!("can't read the step \"{s}\"");
            Ok(match word {
                "type" => Step::Type(args.to_string()),
                "hold" if args.is_empty() => Step::Hold(Modifiers::NONE),
                // A modifier alone isn't a shortcut, so add a key to read it with.
                "hold" => Step::Hold(modifiers(&Shortcut::parse(&format!("{args}+a")).ok_or_else(bad)?)),
                "move" => point(args).map(|(x, y)| Step::Move(x, y)).ok_or_else(bad)?,
                "click" => point(args).map(|(x, y)| Step::Click(x, y)).ok_or_else(bad)?,
                "wait" => Step::Wait(args.parse().map_err(|_| bad())?),
                "size" => {
                    let (w, h) = args.split_once('x').ok_or_else(bad)?;
                    Step::Size(w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?)
                }
                "shot" if !args.is_empty() => Step::Shot(args.to_string()),
                "quit" => Step::Quit,
                _ => {
                    let k = Shortcut::parse(s).ok_or_else(bad)?;
                    Step::Key(modifiers(&k), k.key)
                }
            })
        })
        .collect()
}

impl Script {
    /// The script in DUOPANE_SCRIPT, if any (and it reads).
    pub fn from_env() -> Option<Script> {
        let v = std::env::var("DUOPANE_SCRIPT").ok()?;
        let text = std::fs::read_to_string(&v).unwrap_or(v);
        let steps = parse(&text).map_err(|e| eprintln!("DUOPANE_SCRIPT: {e}")).ok()?;
        let dir = std::env::var_os("DUOPANE_SHOTS").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Some(Script { steps, next: Instant::now() + START, held: Modifiers::NONE, dir, saving: Arc::new(AtomicUsize::new(0)) })
    }

    pub fn done(&self) -> bool {
        self.steps.is_empty()
    }

    /// Runs the step that's due, adding its events to this frame's input.
    pub fn feed(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        ctx.request_repaint_after(Duration::from_millis(16));
        raw.focused = true;
        let now = Instant::now();
        if now < self.next {
            return;
        }
        let Some(step) = self.steps.pop_front() else { return };
        self.next = now + PACE;
        match step {
            Step::Key(m, key) => {
                let m = m | self.held;
                raw.events.push(Event::ModifiersChanged(m));
                raw.events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: m });
                raw.events.push(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: m });
                raw.events.push(Event::ModifiersChanged(self.held));
            }
            Step::Type(t) => raw.events.push(Event::Text(t)),
            Step::Hold(m) => {
                self.held = m;
                raw.events.push(Event::ModifiersChanged(m));
            }
            Step::Move(x, y) => raw.events.push(Event::PointerMoved(pos2(x, y))),
            Step::Click(x, y) => {
                raw.events.push(Event::PointerMoved(pos2(x, y)));
                raw.events.push(Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed: true, modifiers: self.held });
                self.steps.push_front(Step::Release(x, y));
                self.next = now;
            }
            Step::Release(x, y) => raw.events.push(Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed: false, modifiers: self.held }),
            Step::Wait(ms) => self.next = now + Duration::from_millis(ms),
            Step::Size(w, h) => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h))),
            Step::Shot(name) => {
                let path = self.dir.join(format!("{name}.png"));
                let saving = self.saving.clone();
                saving.fetch_add(1, Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.size;
                    let saved = image::RgbaImage::from_raw(w as u32, h as u32, img.as_raw().to_vec()).map(|i| i.save(&path));
                    match saved {
                        Some(Ok(())) => eprintln!("DUOPANE_SCRIPT: saved {}", path.display()),
                        _ => eprintln!("DUOPANE_SCRIPT: couldn't save {}", path.display()),
                    }
                    saving.fetch_sub(1, Ordering::SeqCst);
                })));
            }
            Step::Quit if self.saving.load(Ordering::SeqCst) > 0 => {
                self.steps.push_front(Step::Quit);
                self.next = now;
            }
            Step::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_read() {
        let s = parse("ctrl+f; type holiday jpg\nshift+alt+down; hold shift+alt; hold\n# a note\nclick 10 20; wait 300; size 1200x800; shot search; quit").unwrap();
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let shift_alt = Modifiers { shift: true, alt: true, ..Modifiers::NONE };
        assert_eq!(
            Vec::from(s),
            vec![
                Step::Key(ctrl, Key::F),
                Step::Type("holiday jpg".into()),
                Step::Key(shift_alt, Key::ArrowDown),
                Step::Hold(shift_alt),
                Step::Hold(Modifiers::NONE),
                Step::Click(10.0, 20.0),
                Step::Wait(300),
                Step::Size(1200.0, 800.0),
                Step::Shot("search".into()),
                Step::Quit,
            ]
        );
        assert!(parse("wait soon").is_err());
        assert!(parse("ctrl+nothing").is_err());
    }
}
