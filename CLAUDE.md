# Duopane

A keyboard-driven dual-pane file manager (Double Commander / fman hybrid) in Rust,
drawn with egui through eframe. Linux first; nothing should needlessly break
Windows or macOS.

## Commands

```sh
cargo run --release                          # run (optionally: -- <left> [right])
cargo test                                   # all tests, headless (no window needed)
cargo clippy --all-targets -- -D warnings    # CI fails on any clippy warning
sh install.sh                                # cargo install + desktop entry and icon
sh tools/drive.sh "<steps>" [folders]        # see a change in the real app (below)
sh packaging/build-appimage.sh               # AppImage into target/appimage/
```

Building needs the ALSA headers (`alsa-lib` on Arch, `libasound2-dev` on Debian).
Don't run `cargo fmt` over the whole tree: the code uses longer lines than
rustfmt's default and a blanket reformat touches hundreds of places.

CI runs clippy for Linux, Windows and macOS; check all three
(`--target x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`).

## Seeing a change work

`tools/drive.sh` runs a debug build in a fresh home of its own, presses keys
and saves screenshots, then prints their paths to read:

```sh
DRIVE_SETUP='mkdir -p files/Notes && echo hi > files/Notes/a.txt' \
DUOPANE_SHOTS=<scratch dir> sh tools/drive.sh \
  'size 1100x700; ctrl+f; type notes; wait 1500; shot search; esc; down; f3; wait 800; shot viewer; quit'
```

The steps (keys as in the settings file, `type`, `hold shift+alt`, `click X Y`,
`wait ms`, `shot name`, `quit`) are listed in `src/script.rs`. They go into
Duopane's own input, never the desktop's: don't use `xdotool`/`ydotool`, which
would type into the user's real windows. Only the main window can be
captured, not a detached viewer. Use it for UI changes before calling them done.

## Adding a feature

1. A command: an entry in `commands::builtin()` (name, default keys, what it
   does), its title `cmd-<name>` in `lang/en.ftl`; it's then in the palette and rebindable.
2. Every text in both `lang/en.ftl` and `lang/sv.ftl` (Swedish writes keys as
   "Shift+", not "Skift+"); the i18n test fails on a missing or unused line.
3. What it does goes in the `actions/` file for its topic; drawing in `ui/` or `dialogs/`.
4. A test: headless egui frames for keys and mouse (see `search_ui.rs`,
   `ui/tests.rs`), and a regression test for any new way files could be lost.
5. The README's section for it (and the module map in `main.rs` for a new file).
6. `cargo test`, clippy on all three targets, and `tools/drive.sh` for anything visible.

## Where things are

`src/main.rs` has the module map. In short: `app.rs` (state, frame loop, keys),
`actions.rs` + `actions/` (what commands do, one file per topic), `commands.rs` (command list and default keys),
`ui.rs` / `dialogs.rs` (drawing), `pane.rs` (one folder listing, or search
results shown as one), `search.rs` + `search_ui.rs` (Find files), `quickview.rs`
(Ctrl+Q), `places.rs` (Alt+F1/F2 drive menu, mounting), `open_with.rs` (Ctrl+Enter),
`fs_ops.rs` (background copy/move/delete/pack/unpack jobs), `archive.rs`
(zip/tar), `lister*.rs` + `media.rs` (F3 viewer; `thumbs.rs` its picture strip,
`pdf_find.rs` Ctrl+F in PDFs), `docs.rs` (text inside PDF/Office files),
`smb.rs` (Windows shares), `a11y.rs` (screen readers), `undo.rs` (Ctrl+Z),
`thumb_cache.rs` (shared thumbnails), `filemanager1.rs` ("Show in folder" over
D-Bus), `crash.rs` (crash.log), `settings.rs`, `state.rs`
(open folders, stack, visited folders: what's remembered rather than chosen),
`shared_file.rs` (how both are written), `theme.rs` (colours and fonts),
`schemes.rs` (colour schemes, as the files in `themes/` and the user's own).

## Rules that protect user data

- A copy must never empty or delete the destination before the new data is
  complete: `copy_file` writes `.name.duopane-part` and renames it over the target.
- Before overwriting, check `fs_ops::same_file` (hard links, bind mounts, symlinks):
  "different path" does not mean "different file". Renames use `same_entry`,
  which doesn't follow links.
- Unpacking must stay inside the destination: check names with `enclosed_name`
  / `clean_name`, and refuse to write through symlinks with `no_links_on_the_way`.
- Anything that can overwrite goes through `Ctx::place`, which settles each
  existing file by the job's `ConflictPolicy`. The default `Ask` pauses the job
  and shows `dialogs::ConflictDialog` (Double Commander's choices). Copy, move,
  unpack and extract all use it, so a new job that writes files should too.
- A symbolic link (Ctrl+Shift+S, `fs_ops::make_link`) never replaces anything
  already at its name, not even a broken link.
- Undo (`undo.rs`) never deletes and never replaces. File jobs note only what
  they put where nothing was (`fs_ops::Step`); undo trashes copies (not ones
  changed since), moves things back with `ConflictPolicy::Skip`, and renames
  with `rename_no_replace`. Redo is an undo of what the undo did (it notes
  its own steps), so the same rules hold. A new job that makes or moves files
  should note its steps too.
- A move across drives (or into an existing folder) deletes each original only
  after it has been copied, so skipped files stay where they were.
- Drops with the mouse open the Copy/Move dialog; they never act directly.
- Each running Duopane notes the part files it starts in a journal
  (`fs_ops::start_journal`); at start, part files left by a crash are removed,
  and only files named `.name.duopane-part`, never links.
- The settings file is yours: `shared_file.rs` never writes over one that
  doesn't read, and writes back only what this window changed, keeping changes
  made by other windows or in an editor.
- Each of these has a regression test. Keep them, and add one for any new way
  files can be lost.

## How the code works

- The UI thread must not block. Folder reads go through `Pane::start_load`, which
  waits `LOAD_WAIT` (150 ms) and then hands off to `poll_loading`. Anything that
  acts on a pane's new contents must cope with them arriving a frame later (see
  `want_cursor`). File jobs run in `fs_ops` threads and report through channels.
- Programs Duopane starts (terminal, editor, custom commands) use
  `spawn_reaped()` so they don't become zombies.
- Commands are entries in `commands::builtin()`. Each one is reachable from the
  command palette, and its key can be rebound in the settings file.
- Drag and drop with other apps on Wayland is `native_drag.rs`. It shares winit's
  Wayland connection (like the clipboard crate does) and keeps its own seat and
  pointer to learn the press serial. Every file drag from a pane is handed to the
  compositor as soon as it starts, because only the compositor knows when another
  window overlaps ours. While the drag is over our window, its `wl_data_device`
  events become egui pointer events (`app::drag_events_to_input`), so the panes'
  own drop code still runs. Files dropped in from other apps come the same way.
  A protocol error there ends the whole window's connection, so be careful with
  requests (e.g. never `get_pointer` before the seat reports a pointer). Our
  drags offer copy and move, but Duopane never deletes anything when one ends:
  a file manager taking a move does it itself. Drags from other apps are only
  accepted as copies.
- The file clipboard (Ctrl+C/X/V) lives there too: `set_clipboard` /
  `read_clipboard`, with `text/uri-list` plus GNOME's and KDE's cut markers.
  egui-winit turns Ctrl+C/X/V into `Event::Copy/Cut/Paste` instead of key
  events (handled in `handle_keys`), and only reports Paste when the clipboard
  holds text, so Ctrl+V is also caught on our own `wl_keyboard`; `paste_files`
  ignores the second of the two.
- UI tests run egui frames headlessly with synthetic pointer events
  (`ui.rs` tests); use that for mouse behaviour rather than a real window.
- Tests use temporary folders named `duopane-<what>-<pid>` and remove them.
  They never write to the user's real places: `thumb_cache::base()` and
  `crash.rs` give none under `cfg(test)`, and the D-Bus test is `#[ignore]`d
  (run it on a bus of its own: `dbus-run-session -- cargo test -- --ignored`).

## Style

User-facing text is plain and friendly, without jargon ("Move to trash", "Couldn't
open …"). It lives in `lang/en.ftl` and is shown with `tr("key")` or
`tr!("key", name = value)` (see `i18n.rs`); a test checks that every key used
exists there with the right values, and that every line there is used. Code comments explain why rather than what. Keep dependencies few.
