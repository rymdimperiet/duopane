//! The drive menu (Alt+F1/F2): mounting, network places, and where they lead.

use super::*;

impl App {
    /// Alt+F1 / Alt+F2: the drive menu for one pane.
    pub fn open_places(&mut self, ctx: &egui::Context, pane: usize) {
        let places = crate::places::gather(&self.settings.bookmarks, &self.state.sftp, &self.state.remounts);
        let here = [self.panes[0].real_dir(), self.panes[1].real_dir()];
        self.modal = Some(Modal::Places(crate::places::PlacesMenu::new(pane, places, here, ctx)));
    }

    pub(crate) fn places_outcome(&mut self, o: crate::places::PlacesOutcome) {
        use crate::places::PlacesOutcome;
        match o {
            PlacesOutcome::Open(pane, dir) => {
                self.active = pane;
                self.navigate(pane, &dir);
            }
            PlacesOutcome::Mount(pane, place) => {
                if self.mount_job.is_some() {
                    return self.set_status(tr!("drive-busy"), true);
                }
                self.set_status(tr!("mounting", name = &place.name), false);
                self.mount_job = Some(MountJob { pane, name: place.name.clone(), sftp: None, rx: crate::places::mount(&place) });
            }
            PlacesOutcome::Sftp(pane, target) => self.connect_sftp(pane, target, None),
            PlacesOutcome::AskSftp(pane) => {
                let last = self.state.sftp.iter().find(|t| !crate::smb::is_share(t)).cloned().unwrap_or_default();
                let n = last.chars().count();
                self.ask(tr!("sftp-title"), &tr!("sftp-hint"), last, InputPurpose::Sftp { pane }, Some(n));
            }
            PlacesOutcome::AskSmb(pane) => {
                let last = self.state.sftp.iter().find(|t| crate::smb::is_share(t)).cloned().unwrap_or_else(|| "//".into());
                let n = last.chars().count();
                self.ask(tr!("smb-title"), &tr!("smb-hint"), last, InputPurpose::Sftp { pane }, Some(n));
            }
            PlacesOutcome::ForgetMount(point) => {
                self.state.remounts.retain(|r| r.point != point);
                self.dirty = true;
            }
            PlacesOutcome::Forget(target) => {
                self.state.sftp.retain(|t| *t != target);
                self.dirty = true;
            }
            PlacesOutcome::Unmount(place) => {
                if self.mount_job.is_some() {
                    return self.set_status(tr!("drive-busy"), true);
                }
                // A pane showing the drive would keep it busy.
                if let Some(point) = &place.path {
                    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
                    for i in 0..2 {
                        if self.panes[i].real_dir().starts_with(point) {
                            self.navigate(i, &home);
                        }
                    }
                }
                self.set_status(tr!("unmounting", name = &place.name), false);
                self.mount_job = Some(MountJob { pane: self.active, name: place.name.clone(), sftp: None, rx: crate::places::unmount(&place) });
            }
            PlacesOutcome::Close => {}
        }
    }

    /// Mounts an SFTP server with sshfs (asking for a password if its keys
    /// aren't enough), or a Windows share (see `smb.rs`).
    pub(crate) fn connect_sftp(&mut self, pane: usize, target: String, password: Option<String>) {
        if self.mount_job.is_some() {
            return self.set_status(tr!("drive-busy"), true);
        }
        let smb = crate::smb::is_share(&target);
        let name = if smb { crate::smb::Share::parse(&target).map(|s| s.label()) } else { crate::places::Target::parse(&target).map(|t| t.label) };
        let name = match name {
            Ok(n) => n,
            Err(e) => return self.set_status(e, true),
        };
        self.set_status(tr!("connecting", name = &name), false);
        let rx = if smb { crate::smb::mount(&target, password) } else { crate::places::sftp_mount(&target, password) };
        self.mount_job = Some(MountJob { pane, name, sftp: Some(target), rx });
    }

    pub(crate) fn mount_done(&mut self, job: MountJob, r: Result<crate::places::Done, crate::places::MountError>) {
        use crate::places::{Done, MountError};
        match r {
            Ok(Done::Mounted(dir)) => {
                // (A server opens at home, inside its mount.)
                self.state.remounts.retain(|r| !dir.starts_with(&r.point));
                if let Some(t) = job.sftp {
                    // Most recent first; a handful is plenty.
                    crate::state::State::remember(&mut self.state.sftp, &t, 10);
                    self.dirty = true;
                    self.dirty = true;
                }
                self.active = job.pane;
                self.navigate(job.pane, &dir);
            }
            Ok(Done::Unmounted(again)) => {
                if let Some(r) = again {
                    self.state.remounts.retain(|x| x.point != r.point);
                    self.state.remounts.insert(0, r);
                    self.state.remounts.truncate(10);
                    self.dirty = true;
                }
                self.set_status(tr!("unmounted", name = &job.name), false);
            }
            Err(MountError::NeedsPassword) => {
                let Some(target) = job.sftp else { return };
                self.status = None;
                let hint = if crate::smb::is_share(&target) { tr!("smb-password-hint") } else { tr!("sftp-password-hint") };
                self.ask(tr!("sftp-password", name = &job.name), &hint, String::new(), InputPurpose::SftpPassword { pane: job.pane, target }, None);
            }
            Err(MountError::Failed(e)) => self.set_status(tr!("couldnt-open", name = &job.name, error = e.to_string()), true),
        }
    }

    /// Shows `path` in its folder, with the cursor on it.
    pub(crate) fn jump_to(&mut self, path: &Path) {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return };
        let name = name.to_string_lossy().into_owned();
        self.navigate(self.active, dir);
        self.panes[self.active].set_cursor_to_name(&name);
    }
}
