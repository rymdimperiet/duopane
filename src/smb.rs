//! Windows shares (SMB), from the drive menu: `//server/share` becomes a folder
//! the panes can open, without root. On KDE through kio-fuse (KDE asks for a
//! password itself, and keeps it in the wallet if you like); elsewhere through
//! GNOME's `gio mount`, with Duopane asking for the password (never saved).

use crate::places::{Done, MountError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A share as typed: `//server/share`, `smb://server/share/folder`,
/// `\\server\share`, with `user@` before the server if need be.
#[derive(Debug, PartialEq)]
pub struct Share {
    pub user: Option<String>,
    pub server: String,
    pub share: String,
    /// A folder inside the share, if one was typed ("" or "/a/b").
    pub rest: String,
}

/// Whether the text names a share rather than an SFTP server.
pub fn is_share(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("smb:") || t.starts_with("//") || t.starts_with("\\\\")
}

impl Share {
    pub fn parse(text: &str) -> Result<Share, String> {
        let t = text.trim().replace('\\', "/");
        let t = t.strip_prefix("smb:").unwrap_or(&t).trim_start_matches('/');
        let mut parts = t.splitn(3, '/');
        let host = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("").to_string();
        let rest = parts.next().map(|r| format!("/{}", r.trim_end_matches('/'))).filter(|r| r != "/").unwrap_or_default();
        let (user, server) = match host.rsplit_once('@') {
            Some((u, s)) => (Some(u.to_string()).filter(|u| !u.is_empty()), s.to_string()),
            None => (None, host.to_string()),
        };
        if server.is_empty() || share.is_empty() {
            return Err(tr!("smb-bad-target"));
        }
        Ok(Share { user, server, share, rest })
    }

    /// "server/share", as the drive menu shows it.
    pub fn label(&self) -> String {
        format!("{}/{}", self.server, self.share)
    }

    pub fn url(&self) -> String {
        let user = self.user.as_ref().map(|u| format!("{u}@")).unwrap_or_default();
        format!("smb://{user}{}/{}{}", self.server, self.share, self.rest)
    }
}

/// Connects in the background.
pub fn mount(text: &str, password: Option<String>) -> crate::places::MountAnswer {
    let (tx, rx) = std::sync::mpsc::channel();
    let text = text.to_string();
    std::thread::spawn(move || {
        let _ = tx.send(run(&text, password));
    });
    rx
}

fn run(text: &str, password: Option<String>) -> Result<Done, MountError> {
    let s = Share::parse(text)?;
    if kio_fuse() {
        return via_kio_fuse(&s);
    }
    if crate::lister_load::have("gio") {
        return via_gio(&s, password);
    }
    Err(tr!("smb-missing").into())
}

/// Whether KDE's kio-fuse can be started (it starts when first asked).
pub(crate) fn kio_fuse() -> bool {
    Command::new("busctl")
        .args(["--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListActivatableNames"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("\"org.kde.KIOFuse\""))
}

fn via_kio_fuse(s: &Share) -> Result<Done, MountError> {
    // Long enough to type a password into KDE's dialog.
    let out = Command::new("busctl")
        .args(["--user", "--timeout=300", "call", "org.kde.KIOFuse", "/org/kde/KIOFuse", "org.kde.KIOFuse.VFS", "mountUrl", "s"])
        .arg(s.url())
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        if let Some(p) = busctl_string(&String::from_utf8_lossy(&out.stdout)) {
            return Ok(Done::Mounted(PathBuf::from(p)));
        }
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(MountError::Failed(err.trim().trim_start_matches("Call failed:").trim().to_string()))
}

/// The string in busctl's answer: `s "/run/user/1000/kio-fuse-x/smb/nas/music"`.
fn busctl_string(out: &str) -> Option<String> {
    let q = out.trim().strip_prefix("s ")?.strip_prefix('"')?.strip_suffix('"')?;
    let mut s = String::new();
    let mut chars = q.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            s.push(c);
            continue;
        }
        match chars.next()? {
            'x' => {
                let hex: String = chars.by_ref().take(2).collect();
                s.push(u8::from_str_radix(&hex, 16).ok()? as char);
            }
            c => s.push(c),
        }
    }
    Some(s)
}

fn via_gio(s: &Share, password: Option<String>) -> Result<Done, MountError> {
    use std::io::Write;
    let mut cmd = Command::new("gio");
    cmd.arg("mount").arg(s.url()).stdout(Stdio::null()).stderr(Stdio::piped());
    cmd.stdin(if password.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let (Some(mut stdin), Some(pw)) = (child.stdin.take(), &password) {
        // gio asks for the user, the domain (Enter takes its default) and the password.
        let user = s.user.clone().or_else(|| std::env::var("USER").ok()).unwrap_or_default();
        let _ = write!(stdin, "{user}\n\n{pw}\n");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let err = String::from_utf8_lossy(&out.stderr);
    if out.status.success() || err.contains("already mounted") {
        let gvfs = dirs::runtime_dir().map(|d| d.join("gvfs")).ok_or_else(|| tr!("smb-missing"))?;
        return gvfs_folder(&gvfs, s).map(Done::Mounted).ok_or_else(|| tr!("smb-no-folder").into());
    }
    if err.contains("assword") || err.contains("denied") || err.contains("ermission") {
        return Err(if password.is_some() { MountError::Failed(tr!("smb-wrong-password")) } else { MountError::NeedsPassword });
    }
    Err(MountError::Failed(err.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("gio mount").trim_start_matches("gio: ").to_string()))
}

/// Where gvfs shows a share: `smb-share:server=nas,share=music` (with more
/// after it when a user was given), plus any folder typed after the share.
fn gvfs_folder(gvfs: &Path, s: &Share) -> Option<PathBuf> {
    let (server, share) = (format!("server={}", s.server.to_lowercase()), format!("share={}", s.share.to_lowercase()));
    let dir = std::fs::read_dir(gvfs).ok()?.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        name.starts_with("smb-share:") && name.split(',').any(|x| x.trim_start_matches("smb-share:") == server) && name.split(',').any(|x| x == share)
    })?;
    Some(if s.rest.is_empty() { dir } else { dir.join(s.rest.trim_start_matches('/')) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_as_typed() {
        let s = Share::parse("//nas/music").unwrap();
        assert_eq!((s.server.as_str(), s.share.as_str(), s.rest.as_str(), s.user.as_deref()), ("nas", "music", "", None));
        assert_eq!(s.url(), "smb://nas/music");
        assert_eq!(s.label(), "nas/music");
        let s = Share::parse(r"\\OFFICE-PC\Shared Docs\2025\").unwrap();
        assert_eq!(s.url(), "smb://OFFICE-PC/Shared Docs/2025");
        let s = Share::parse("smb://ann@nas/photos/").unwrap();
        assert_eq!((s.user.as_deref(), s.url().as_str()), (Some("ann"), "smb://ann@nas/photos"));
        assert!(Share::parse("//nas").is_err());
        assert!(Share::parse("smb://").is_err());
        assert!(is_share("//nas/music") && is_share("smb://nas/x") && is_share(r"\\nas\x"));
        assert!(!is_share("me@nas:/srv") && !is_share("nas"));
    }

    #[test]
    fn answers_from_kio_fuse_and_gvfs() {
        assert_eq!(busctl_string("s \"/run/user/1000/kio-fuse-Ab/smb/nas/Shared Docs\"\n").as_deref(), Some("/run/user/1000/kio-fuse-Ab/smb/nas/Shared Docs"));
        assert_eq!(busctl_string(r#"s "/a/\"q\"/b\x41""#).as_deref(), Some("/a/\"q\"/bA"));
        assert_eq!(busctl_string("garbage"), None);
        let gvfs = std::env::temp_dir().join(format!("duopane-gvfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gvfs);
        std::fs::create_dir_all(gvfs.join("smb-share:server=nas,share=musicbox")).unwrap();
        std::fs::create_dir_all(gvfs.join("smb-share:domain=home,server=nas,share=music,user=ann")).unwrap();
        let s = Share::parse("//NAS/Music/rock").unwrap();
        assert_eq!(gvfs_folder(&gvfs, &s), Some(gvfs.join("smb-share:domain=home,server=nas,share=music,user=ann/rock")));
        assert_eq!(gvfs_folder(&gvfs, &Share::parse("//nas/other").unwrap()), None);
        let _ = std::fs::remove_dir_all(&gvfs);
    }
}
