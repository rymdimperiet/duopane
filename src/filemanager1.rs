//! "Show in folder" from other apps (a browser's downloads, a mail program's
//! attachments): they ask the desktop's file manager over D-Bus, through the
//! freedesktop `org.freedesktop.FileManager1` interface. Duopane answers only
//! when it is the default file manager, so having it open never takes those
//! buttons away from Dolphin or Nautilus. "Use as default file manager" also
//! lets D-Bus start Duopane for them when it isn't running.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

const NAME: &str = "org.freedesktop.FileManager1";
const OBJECT: &str = "/org/freedesktop/FileManager1";
const DESKTOP: &str = "duopane.desktop";

/// What another app asked for.
#[derive(Debug, PartialEq)]
pub enum Request {
    /// Open the folder, with the cursor on `select` if given.
    Show { folder: PathBuf, select: Option<String> },
    Properties(PathBuf),
}

/// A request, and the asking app's activation token: on Wayland, a window may
/// only come forward with one (Dolphin does the same).
pub type Asked = (Request, String);

struct Server {
    tx: mpsc::Sender<Asked>,
}

/// The window, to wake when a request comes. Answering starts before there
/// is one (see [`start`]).
static WINDOW: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

/// Lets requests wake the window.
pub fn wake(ctx: &eframe::egui::Context) {
    let _ = WINDOW.set(ctx.clone());
}

impl Server {
    fn send(&self, r: Option<Request>, token: String) {
        if let Some(r) = r {
            let _ = self.tx.send((r, token));
            if let Some(ctx) = WINDOW.get() {
                ctx.request_repaint();
            }
        }
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Server {
    fn show_folders(&self, uris: Vec<String>, startup_id: String) {
        self.send(uris.iter().find_map(|u| path_of(u)).map(|folder| Request::Show { folder, select: None }), startup_id);
    }

    fn show_items(&self, uris: Vec<String>, startup_id: String) {
        self.send(uris.iter().find_map(|u| path_of(u)).and_then(|p| show_item(&p)), startup_id);
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        self.send(uris.iter().find_map(|u| path_of(u)).map(Request::Properties), startup_id);
    }
}

/// The folder an item is in, with the cursor on it (a folder of its own when it's "/").
pub fn show_item(p: &Path) -> Option<Request> {
    match (p.parent(), p.file_name()) {
        (Some(folder), Some(name)) => Some(Request::Show { folder: folder.to_path_buf(), select: Some(name.to_string_lossy().into_owned()) }),
        _ => Some(Request::Show { folder: p.to_path_buf(), select: None }),
    }
}

/// The path in a `file://` URI (`file:///home/ann/a%20b.pdf`), or a plain path.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    if uri.starts_with('/') {
        return Some(PathBuf::from(uri));
    }
    let rest = uri.strip_prefix("file://")?;
    // "file://localhost/x" and "file:///x" both mean /x; another host isn't ours.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let b = path.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// Answering on D-Bus, while it lasts.
pub struct Service {
    _conn: zbus::blocking::Connection,
    pub rx: mpsc::Receiver<Asked>,
}

/// Starts answering, in the background, if Duopane is the default file manager.
///
/// Called first thing at start, before the window: at login the desktop may
/// restore Duopane and Dolphin together, and Dolphin never lets go of the
/// name once it has it. Asking `xdg-mime` takes a while, so the file "Use as
/// default" writes counts as a yes until `xdg-mime` says otherwise.
pub fn start() -> mpsc::Receiver<Service> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let ours = service_file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| t.contains("duopane"));
        let early = if ours { serve() } else { None };
        // Dropped (and the name given back) if it turns out not to be the default.
        if is_default() {
            if let Some(s) = early.or_else(serve) {
                let _ = tx.send(s);
            }
        }
    });
    rx
}

fn serve() -> Option<Service> {
    let (tx, rx) = mpsc::channel();
    let conn = zbus::blocking::connection::Builder::session().ok()?.serve_at(OBJECT, Server { tx }).ok()?.build().ok()?;
    // Queued behind a file manager that already answers (Dolphin doesn't let
    // anyone take over): the name comes to Duopane when that one closes.
    conn.request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::ReplaceExisting.into()).ok()?;
    Some(Service { _conn: conn, rx })
}

/// The desktop file of the default file manager ("org.kde.dolphin.desktop").
fn default_app() -> Option<String> {
    let out = std::process::Command::new("xdg-mime").args(["query", "default", "inode/directory"]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub fn is_default() -> bool {
    default_app().as_deref() == Some(DESKTOP)
}

/// Where D-Bus looks for how to start the file manager, for this user (it wins
/// over the system's).
fn service_file() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("dbus-1/services").join(format!("{NAME}.service")))
}

/// How Duopane is started: the AppImage, or this program.
fn program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

fn service_text(program: &Path) -> String {
    format!("[D-BUS Service]\nName={NAME}\nExec=\"{}\"\n", program.display())
}

/// Makes Duopane the default file manager: for folders opened from other apps,
/// and "Show in folder". Returns the one it was before, to go back to.
pub fn make_default() -> Result<Option<String>, String> {
    let installed = std::iter::once(dirs::data_dir())
        .chain(std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into()).split(':').map(|d| Some(PathBuf::from(d))))
        .flatten()
        .any(|d| d.join("applications").join(DESKTOP).is_file());
    if !installed {
        return Err(tr!("default-fm-not-installed"));
    }
    let before = default_app().filter(|a| a != DESKTOP);
    let ok = std::process::Command::new("xdg-mime").args(["default", DESKTOP, "inode/directory"]).status().is_ok_and(|s| s.success());
    if !ok {
        return Err(tr!("default-fm-failed"));
    }
    if let (Some(file), Some(prog)) = (service_file(), program()) {
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")));
        std::fs::write(&file, service_text(&prog)).map_err(|e| e.to_string())?;
    }
    Ok(before)
}

/// Gives the job back to `before` (or leaves the choice to the desktop).
pub fn stop_default(before: Option<&str>) -> Result<(), String> {
    if let Some(file) = service_file() {
        // Only our own: one written by hand for something else stays.
        if std::fs::read_to_string(&file).is_ok_and(|t| t.contains("duopane")) {
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        }
    }
    if let Some(app) = before {
        let ok = std::process::Command::new("xdg-mime").args(["default", app, "inode/directory"]).status().is_ok_and(|s| s.success());
        if !ok {
            return Err(tr!("default-fm-failed"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another app asking over D-Bus. Needs a session bus of its own, so it
    /// doesn't take the name in the desktop's: `dbus-run-session -- cargo test -- --ignored show_in_folder`.
    #[test]
    #[ignore]
    fn show_in_folder_over_dbus() {
        let s = serve().expect("serving");
        let caller = zbus::blocking::Connection::session().unwrap();
        caller
            .call_method(Some(NAME), OBJECT, Some(NAME), "ShowItems", &(vec!["file:///home/ann/My%20Files/a.pdf"], "token-1"))
            .unwrap();
        let got = s.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got, (Request::Show { folder: PathBuf::from("/home/ann/My Files"), select: Some("a.pdf".into()) }, "token-1".into()));
        caller.call_method(Some(NAME), OBJECT, Some(NAME), "ShowFolders", &(vec!["file:///tmp"], "")).unwrap();
        assert_eq!(s.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().0, Request::Show { folder: PathBuf::from("/tmp"), select: None });
        // A second one waits behind the first instead of pushing it out.
        let second = serve().expect("queued");
        caller.call_method(Some(NAME), OBJECT, Some(NAME), "ShowFolders", &(vec!["file:///var"], "")).unwrap();
        assert_eq!(s.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().0, Request::Show { folder: PathBuf::from("/var"), select: None });
        // ...and answers once the first is gone.
        drop(s);
        std::thread::sleep(std::time::Duration::from_millis(300));
        caller.call_method(Some(NAME), OBJECT, Some(NAME), "ShowFolders", &(vec!["file:///srv"], "")).unwrap();
        assert_eq!(second.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap().0, Request::Show { folder: PathBuf::from("/srv"), select: None });
    }

    #[test]
    fn uris_from_other_apps() {
        assert_eq!(path_of("file:///home/ann/My%20Files/r%C3%A4kning.pdf"), Some(PathBuf::from("/home/ann/My Files/räkning.pdf")));
        assert_eq!(path_of("file://localhost/tmp/x"), Some(PathBuf::from("/tmp/x")));
        assert_eq!(path_of("/tmp/plain"), Some(PathBuf::from("/tmp/plain")));
        assert_eq!(path_of("file:///tmp/100%"), Some(PathBuf::from("/tmp/100%")), "a lone % stays");
        assert_eq!(path_of("file://otherhost/x"), None);
        assert_eq!(path_of("https://example.com/x"), None);
        assert_eq!(
            show_item(Path::new("/home/ann/a.pdf")),
            Some(Request::Show { folder: PathBuf::from("/home/ann"), select: Some("a.pdf".into()) })
        );
        assert_eq!(show_item(Path::new("/")), Some(Request::Show { folder: PathBuf::from("/"), select: None }));
        assert!(service_text(Path::new("/opt/Duo Pane/duopane")).contains("Exec=\"/opt/Duo Pane/duopane\""));
    }
}
