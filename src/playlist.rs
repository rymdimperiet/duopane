//! The list of songs beside the music player (F3 on a song): the other music
//! files in the folder, in the pane's order. A click plays one, N/P step
//! along it, and when a song ends the next one starts. How long each song is
//! is looked up on a thread of its own, so a big folder shows at once.

use eframe::egui::{self, pos2, vec2, Align2, Sense};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// A number below `n`, random enough to shuffle songs (no need for a crate).
fn random(n: usize) -> usize {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    (h.finish() % n as u64) as usize
}

pub fn is_music(path: &Path) -> bool {
    let e = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    crate::lister_load::AUDIO_EXT.contains(&e.as_str())
}

/// What plays when a song ends (or on N).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PlayMode {
    /// Down the list, stopping after the last.
    #[default]
    InOrder,
    /// Down the list, and round to the first again.
    Repeat,
    /// Every song once in a random order, then the same again in another.
    Shuffle,
}

impl PlayMode {
    /// The button's mode after this one (and R's).
    pub fn next(self) -> PlayMode {
        match self {
            PlayMode::InOrder => PlayMode::Repeat,
            PlayMode::Repeat => PlayMode::Shuffle,
            PlayMode::Shuffle => PlayMode::InOrder,
        }
    }
}

pub struct Playlist {
    pub folder: PathBuf,
    pub tracks: Vec<PathBuf>,
    pub current: usize,
    pub mode: PlayMode,
    /// The songs played in this round of shuffling.
    played: HashSet<PathBuf>,
    /// How long each song is (`None`: couldn't tell), as they come in.
    lengths: HashMap<PathBuf, Option<f64>>,
    rx: Option<mpsc::Receiver<(PathBuf, Option<f64>)>>,
    /// Scroll the one playing into view on the next frame.
    reveal: bool,
}

impl Playlist {
    pub fn new(folder: PathBuf, tracks: Vec<PathBuf>, current: usize) -> Playlist {
        let played = tracks.get(current).cloned().into_iter().collect();
        let mut p = Playlist { folder, tracks, current, mode: PlayMode::default(), played, lengths: HashMap::new(), rx: None, reveal: true };
        p.look_up();
        p
    }

    /// The same folder again (the next song, or files added): keeps the
    /// lengths already known.
    pub fn update(&mut self, tracks: Vec<PathBuf>, current: usize) {
        let added = tracks.iter().any(|t| !self.lengths.contains_key(t));
        self.tracks = tracks;
        self.current = current;
        self.reveal = true;
        if let Some(t) = self.tracks.get(current) {
            self.played.insert(t.clone());
        }
        if added && self.rx.is_none() {
            self.look_up();
        }
    }

    /// The song to play after this one, by the play mode: none after the
    /// last when playing in order.
    pub fn next(&mut self) -> Option<usize> {
        let n = self.tracks.len();
        match self.mode {
            PlayMode::InOrder => (self.current + 1 < n).then_some(self.current + 1),
            PlayMode::Repeat => (n > 1).then(|| (self.current + 1) % n),
            PlayMode::Shuffle => {
                if n < 2 {
                    return None;
                }
                let left = |p: &Playlist| (0..n).filter(|&i| i != p.current && !p.played.contains(&p.tracks[i])).collect::<Vec<_>>();
                let mut left = left(self);
                if left.is_empty() {
                    // All played: another round, with every song in it again
                    // (only not the one playing now straight after itself).
                    self.played.clear();
                    left = (0..n).filter(|&i| i != self.current).collect();
                }
                Some(left[random(left.len())])
            }
        }
    }

    /// Finds the lengths not known yet, the songs after the one playing first.
    fn look_up(&mut self) {
        let (tx, rx) = mpsc::channel();
        let mut todo: Vec<PathBuf> = self.tracks[self.current..].iter().chain(&self.tracks[..self.current]).filter(|t| !self.lengths.contains_key(*t)).cloned().collect();
        todo.reverse();
        std::thread::spawn(move || {
            while let Some(p) = todo.pop() {
                let len = length(&p);
                if tx.send((p, len)).is_err() {
                    return; // the viewer was closed
                }
            }
        });
        self.rx = Some(rx);
    }

    /// Draws the list in `ui`; returns the song clicked, if one was.
    pub fn ui(&mut self, ui: &mut egui::Ui, playing: bool) -> Option<usize> {
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok((p, len)) => {
                        self.lengths.insert(p, len);
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.rx = None;
                        break;
                    }
                }
            }
        }
        let th = crate::theme::c();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let small = egui::TextStyle::Small.resolve(ui.style());
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 8.0;
        // Room for the widest number, so the names line up.
        let num_w = ui.fonts_mut(|f| f.layout_no_wrap(self.tracks.len().to_string(), small.clone(), th.dim).size().x) + 16.0;
        let reveal = std::mem::take(&mut self.reveal);
        let mut clicked = None;
        crate::a11y::list(ui, || tr!("playlist"));
        egui::ScrollArea::vertical().id_salt("playlist").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, p) in self.tracks.iter().enumerate() {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                if i == self.current && reveal {
                    ui.scroll_to_rect(rect, None);
                }
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let painter = ui.painter_at(rect);
                let now = i == self.current;
                if now {
                    painter.rect_filled(rect, 4.0, th.header);
                } else if r.hovered() {
                    painter.rect_filled(rect, 4.0, th.header.gamma_multiply(0.5));
                }
                let mid = rect.center().y;
                let mark = if now { if playing { "▶".to_string() } else { "⏸".to_string() } } else { (i + 1).to_string() };
                painter.text(pos2(rect.left() + num_w - 8.0, mid), Align2::RIGHT_CENTER, mark, small.clone(), if now { th.accent } else { th.dim });
                let len = match self.lengths.get(p) {
                    Some(Some(l)) => crate::media::fmt_time(*l),
                    _ => String::new(),
                };
                let len_w = painter.text(pos2(rect.right() - 8.0, mid), Align2::RIGHT_CENTER, len, small.clone(), th.dim).width();
                let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let room = rect.width() - num_w - len_w - 24.0;
                let (shown, cut) = crate::ui::fit_name(ui, &name, "", true, room, &font);
                painter.text(pos2(rect.left() + num_w, mid), Align2::LEFT_CENTER, shown, font.clone(), if now { th.accent } else { th.text });
                crate::a11y::row(&r, || name.clone(), Some(now));
                let r = if cut { r.on_hover_text(&name) } else { r };
                if r.clicked() {
                    clicked = Some(i);
                }
            }
        });
        clicked
    }
}

/// How long the song at `p` is: ffprobe's word, or what the decoder says.
fn length(p: &Path) -> Option<f64> {
    crate::media::probe(p).and_then(|i| i.duration).or_else(|| {
        use rodio::Source;
        let f = std::fs::File::open(p).ok()?;
        rodio::Decoder::new(std::io::BufReader::new(f)).ok()?.total_duration().map(|d| d.as_secs_f64())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of silence as a WAV file.
    fn wav(path: &Path, secs: u32) {
        let rate = 8000u32;
        let data = rate * 2 * secs;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data.to_le_bytes());
        b.resize(b.len() + data as usize, 0);
        std::fs::write(path, b).unwrap();
    }

    /// The lengths come in, and a click on a song picks it.
    #[test]
    fn lists_songs_and_picks_one() {
        let dir = std::env::temp_dir().join(format!("duopane-playlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tracks: Vec<PathBuf> = (1..=3).map(|i| dir.join(format!("{i:02} song.wav"))).collect();
        for (i, t) in tracks.iter().enumerate() {
            wav(t, i as u32 + 1);
        }
        assert!(is_music(&tracks[0]) && !is_music(&dir.join("cover.jpg")));
        let mut list = Playlist::new(dir.clone(), tracks.clone(), 1);
        let ctx = egui::Context::default();
        let frame = |list: &mut Playlist, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))), events, ..Default::default() };
            let mut got = None;
            ctx.run_ui(input, |ui| got = list.ui(ui, true)).drop_without_applying_deltas();
            got
        };
        let t = std::time::Instant::now();
        while list.rx.is_some() {
            frame(&mut list, vec![]);
            assert!(t.elapsed() < std::time::Duration::from_secs(10), "lengths never came");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let secs: Vec<_> = tracks.iter().map(|t| list.lengths[t].map(|l| l.round() as u32)).collect();
        assert_eq!(secs, [Some(1), Some(2), Some(3)]);
        // A click on the first row picks it.
        let at = pos2(100.0, 10.0);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut list, vec![egui::Event::PointerMoved(at), button(true)]);
        assert_eq!(frame(&mut list, vec![button(false)]), Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// In order stops after the last song, Repeat goes round, and Shuffle
    /// plays every song once before any comes again.
    #[test]
    fn play_modes() {
        let tracks: Vec<PathBuf> = (0..6).map(|i| PathBuf::from(format!("/m/{i}.flac"))).collect();
        let mut p = Playlist { folder: "/m".into(), tracks: tracks.clone(), current: 4, mode: PlayMode::InOrder, played: HashSet::new(), lengths: HashMap::new(), rx: None, reveal: false };
        assert_eq!(p.next(), Some(5));
        p.current = 5;
        assert_eq!(p.next(), None, "in order: stops after the last");
        p.mode = PlayMode::Repeat;
        assert_eq!(p.next(), Some(0), "repeat: round to the first");
        p.mode = PlayMode::Shuffle;
        p.update(tracks.clone(), 0);
        for round in 0..3 {
            let mut heard = vec![p.current];
            for _ in 1..tracks.len() {
                let i = p.next().unwrap();
                assert!(!heard.contains(&i), "round {round}: {i} again in {heard:?}");
                heard.push(i);
                p.update(tracks.clone(), i);
            }
            heard.sort();
            assert_eq!(heard, (0..6).collect::<Vec<_>>(), "round {round}: every song once");
            // On into the next round, never the song that just played.
            let last = p.current;
            let i = p.next().unwrap();
            assert_ne!(i, last);
            p.update(tracks.clone(), i);
        }
        p.update(vec![tracks[0].clone()], 0);
        assert_eq!(p.next(), None, "one song: nothing to shuffle to");
        assert_eq!(PlayMode::Shuffle.next(), PlayMode::InOrder);
        assert_eq!(serde_json::to_string(&PlayMode::InOrder).unwrap(), "\"inorder\"");
    }
}
