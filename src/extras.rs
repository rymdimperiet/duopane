//! Programs Duopane uses when they're installed (ffmpeg, poppler, ...), and
//! whether they are: listed at the bottom of Settings (F12), so what's missing
//! can be seen before a feature asks for it. README.md has the same list with
//! package names.

use eframe::egui;
use std::sync::Mutex;

use crate::i18n::tr;
use crate::lister_load::have;

pub struct Extra {
    /// As it's called in package managers.
    pub name: &'static str,
    /// What it's for.
    pub what: String,
    found: fn() -> bool,
}

/// The ones that matter on this system.
pub fn list() -> Vec<Extra> {
    let mut out = vec![
        Extra { name: "ffmpeg", what: tr("extra-ffmpeg"), found: || have("ffmpeg") && have("ffprobe") },
        Extra { name: "poppler", what: tr("extra-poppler"), found: || have("pdftoppm") && have("pdfinfo") && have("pdftotext") },
    ];
    #[cfg(target_os = "linux")]
    out.extend([
        Extra { name: "plocate", what: tr("extra-plocate"), found: || have("plocate") },
        Extra { name: "sshfs", what: tr("extra-sshfs"), found: || have("sshfs") },
        Extra { name: "kio-fuse / gvfs-smb", what: tr("extra-smb"), found: || have("gio") || crate::smb::kio_fuse() },
    ]);
    out.push(Extra { name: "git", what: tr("extra-git"), found: || have("git") });
    out.push(Extra { name: "zoxide", what: tr("extra-zoxide"), found: || have("zoxide") });
    out
}

/// What the last check found, in the order of `list()`; None while it runs.
static FOUND: Mutex<Option<Vec<bool>>> = Mutex::new(None);

/// Looks again, on a thread (asking D-Bus about kio-fuse can take a moment).
pub fn check(ctx: &egui::Context) {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let found = list().iter().map(|e| (e.found)()).collect();
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
        ctx.request_repaint();
    });
}

pub fn found() -> Option<Vec<bool>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_extra_says_what_its_for() {
        for e in super::list() {
            assert!(!e.what.is_empty(), "{}", e.name);
        }
        let ctx = super::egui::Context::default();
        super::check(&ctx);
        let start = std::time::Instant::now();
        while super::found().is_none() && start.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(super::found().map(|f| f.len()), Some(super::list().len()));
    }
}
