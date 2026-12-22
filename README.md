# Duopane

A keyboard-driven dual-pane file manager for Linux (and, less tested, Windows),
written in Rust. Think fman's Go to and command palette, plus Double Commander's
F-keys, overwrite choices, batch rename and archive browsing.

![Duopane](docs/screenshot.png)

Download an AppImage from [Releases](https://github.com/rymdimperiet/duopane/releases),
or build it:

```sh
cargo run --release                          # current folder and home
cargo run --release -- ~/Downloads ~/Music   # or pick the two folders
```

Needs Rust and the ALSA headers (`libasound2-dev` on Debian/Ubuntu, `alsa-lib` on
Arch, `alsa-lib-devel` on Fedora). `sh install.sh` installs it with a desktop
entry; `sh packaging/build-appimage.sh` builds an AppImage.

### Extras

Duopane works without these, and says what's missing when a feature needs one:

| Program | For | Arch | Debian / Ubuntu | Fedora |
|---|---|---|---|---|
| ffmpeg | video, less common music formats, length and tags in Ctrl+Q | `ffmpeg` | `ffmpeg` | `ffmpeg` |
| poppler | PDF pages, PDF text in Find files and Ctrl+F | `poppler` | `poppler-utils` | `poppler-utils` |
| plocate | Find files, Everywhere | `plocate` | `plocate` | `plocate` |
| sshfs | SFTP servers in the drive menu | `sshfs` | `sshfs` | `fuse-sshfs` |
| kio-fuse (KDE) or gvfs-smb | Windows shares | `kio-fuse` / `gvfs-smb` | `kio-fuse` / `gvfs-backends` | `kio-fuse` / `gvfs-smb` |
| git | Marks changed and new files in git repositories | `git` | `git` | `git` |
| zoxide | Go to also offers folders you've been to in a terminal | `zoxide` | `zoxide` | `zoxide` |

On Arch, all at once: `sudo pacman -S --needed ffmpeg poppler plocate sshfs`.
On Windows, ffmpeg and poppler work when they're on `PATH`.

## Keys

F1 lists every shortcut, and the bar at the bottom shows the F-keys (hold Alt,
Shift or Ctrl for the rest). The main ones:

| Keys | |
| --- | --- |
| Tab | Other pane |
| Enter / Backspace | Open / go up (archives open like folders) |
| Space, Insert | Select |
| Letters | Jump to a name |
| Ctrl+S | Filter names |
| Numpad + / − / * | Select by mask, deselect, invert |
| Ctrl+P | Go to folder |
| Ctrl+Shift+P | Command palette |
| Ctrl+F | Find files |
| Ctrl+Shift+B | Flat view: every file below this folder in one list |
| Alt+Shift+Enter | Count folder sizes (Esc stops) |
| Ctrl+Q | Quick view in the other pane |
| F3 / F4 | View / edit |
| F5 / F6 | Copy / move to the other pane |
| F2 | Rename (batch rename with several selected) |
| F7 | New folder |
| F8 / Shift+F8 | Trash / delete |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo copy, move, rename, new folder, link, trash |
| Alt+F5 / Alt+F9 | Pack / unpack |
| Alt+F1 / Alt+F2 | Drives and places, left / right |
| Ctrl+↓ | Add to the stack |
| Ctrl+Shift+↑ / ↓ | Move, the other pane scrolling along (Ctrl+Shift+wheel scrolls both) |
| Shift+F2 | Compare folders |
| F12 | Settings |

The mouse works as expected. Drag the divider or column edges to resize;
double-click resets.

## Features

**Stack.** Ctrl+↓ (or Ctrl+G) collects files from anywhere in a list under the
panes. Ctrl+Tab moves into it; Ctrl+←/→ copies the items to that pane, with Shift
moves them. Removing items from the stack never touches the files.

**Undo.** Ctrl+Z takes back the last thing done to files, then the one before.
It never deletes and never replaces: copies go to the trash (unless changed
since), moves go back only where the name is still free. Ctrl+Shift+Z (or
Ctrl+Y) redoes what was undone, under the same rules.

**Copy and move** run in the background and queue up. When a name is taken, the
job pauses with Double Commander's choices (Overwrite, Skip, Rename, Overwrite
All Older, Compare by content…). Focus starts on Skip. A click on the
progress bar (or Ctrl+J) lists what's left, job by job.

**Clipboard and drag and drop** work with other apps on Wayland. Drops open the
Copy dialog instead of acting directly. On X11, dragging out needs
[ripdrag](https://github.com/nik012003/ripdrag) or [dragon-drop](https://github.com/mwh/dragon).
`DUOPANE_NO_NATIVE_DRAG=1` turns native dragging off.

**Flat view** (Ctrl+Shift+B) lists every file below the folder, named by its
path from there, so you can sort, filter and select across all of them: every
`.flac` under Music by size, or every `.tmp` in a project to trash at once. It
skips hidden folders until Ctrl+H shows them, doesn't follow links to folders
or go into other drives mounted below, and stops at 200 000 files. Esc stops a
slow one; Ctrl+Shift+B or Backspace goes back.

**Folder sizes** (Alt+Shift+Enter) shows what every folder holds in the size
column, counted in the background (Esc stops). Sorted by size, the folders take
their places once all are counted, and a reload counts them again. Selected
folders are always counted, for the footer's total. Other drives mounted below
(network shares included) aren't counted. The footer's right side shows the free
space on the folder's drive.

**Find files** (Ctrl+F) matches every word anywhere in the path: `holiday jpg`.
Text in quotes is looked for inside files: `*.md "budget" -"draft"`, or `/regex/`;
each result shows the line, and Enter opens it there. That includes PDFs (with
`pdftotext` from poppler) and Word, Excel, PowerPoint and LibreOffice files.
Tab widens the scope from this folder to home to everywhere (with
[plocate](https://plocate.sesse.net/)). Filters: `*.pdf`, `>10mb`, `<1kb`, `@today`,
`@week`, `@month`, `@2025`, `@2025-11`, `@folders`, `@files`. Ctrl+Enter shows the
results in the pane. F3 shows the selected result in a viewer window of its own
while the search goes on; each F3 after that reuses the window, and N/P there
step through the results.

**Drives and places** (Alt+F1/F2) lists home, bookmarks, mounted and unmounted
drives, FUSE and rclone mounts, SFTP servers (via `sshfs`, from
`~/.ssh/config` or typed in) and Windows shares (`//server/share`, via kio-fuse
on KDE or `gio` with gvfs-smb elsewhere). Passwords are never saved.

**Viewer** (F3) shows text with syntax colours, pictures, PDFs (poppler), Markdown,
web pages (as a readable page, without scripts or styling), music, video (ffmpeg),
archive listings and hex. On a folder it shows a tree. N/P
go to the next and previous file. Pictures get a strip of the folder's other
pictures along the top (T hides it), using the thumbnails other programs have
already made (`~/.cache/thumbnails`) and sharing the ones it makes. Text can
be selected with the mouse and copied (Ctrl+C), and a minimap of the text
runs down the right (M hides it). Ctrl+F finds text; Enter and Shift+Enter step
to the next and previous match. Music gets a list of the folder's other songs, played one
after another. D detaches the viewer into a window of its own, so you can go
on in the panes (several at once, each with its own volume); O opens the file
in its usual app. The picture, a thumbnail or the file name at the top can be
dragged into another app, and Ctrl+C copies the file (with nothing selected).

**Quick view** (Ctrl+Q) puts the details of the file under the cursor in the
other pane: size, permissions, EXIF, tags, PDF info, archive contents, folder
totals.

**Batch rename** (Ctrl+M) supports `[N]`, `[N2-5]`, `[E]`, `[C]`, `[P]`, date
patterns, find and replace with regex, and case changes. It shows a live preview
and can be undone. Or press Ctrl+E there to edit the names in your own editor,
one a line: each save updates the preview, and Rename does the rest.

**Default file manager.** "Use Duopane as the default file manager" in the
command palette makes folders opened from other apps, and their "Show in folder"
buttons (browser downloads, mail attachments), open in Duopane. The opposite
command gives the job back to the one before. Dolphin keeps answering while it
was open first, and hands over when it closes.

**Also:** Open with (Ctrl+Enter), checksums (SHA-256, checks SHA256SUMS), properties
and permissions (Alt+Enter), secondary sort (Ctrl+click a column), bookmarks
(Ctrl+B; again removes it).

If Duopane crashes, what happened is written to `~/.local/state/duopane/crash.log`,
and the next start says so. Adding it to a bug report helps a lot.

## Settings

`~/.config/duopane/settings.json`, opened with Ctrl+,. Settings (F12) covers
the colour scheme, accent and cursor colours, colours for kinds of file and your
own file types, fonts, text size, striped rows, language and name sorting.
Inside a git repository, files changed since the last commit get an **M** after
the name, new ones an **N**, folders with changes inside a dot, and what git
ignores is dimmed; the path bar shows the branch (Settings can turn it off). With
[zoxide](https://github.com/ajeetdsouza/zoxide) installed, Go to also offers the
folders it knows, and (if you turn it on) folders opened in Duopane are added to
it, so `z` in a terminal knows them. At the bottom it lists the
[extras](#extras) and whether they're installed.
Everything else is in the file:

```json
"key_bindings": { "copy": ["F5", "Ctrl+Shift+V"] },
"custom_colors": { "folder": "#ffcc00" },
"file_type_colors": [{ "extensions": "blend fbx", "color": "#ff8800" }],
"editor": "nvim",
"terminal": "foot",
"lister_plugins": [
  { "name": "7-Zip", "extensions": ["7z", "rar"], "command": "7z l {file}", "output": "text" }
]
```

- Keys are easiest to change in the command palette (Ctrl+Shift+P): F2 on a
  command, then the new key. Only changed keys are written to `key_bindings`;
  command ids are in `src/commands.rs`.
- Your own commands aren't in the settings file: each is a file of its own; see
  [User Menu](#user-menu) below.
- Lister plugins print text or a PNG/JPEG (`"output": "image"`).
- Colour keys are listed in `src/theme.rs`.
- **Colour schemes** are files: the built-in ones are in [`themes/`](themes),
  your own go in `~/.config/duopane/themes/` (one `.json` file each, with the
  same colour keys; what's left out comes from Duopane Dark or Light). "Save as a
  scheme" in Settings (F12) turns the colours on screen into one.
- `"wheel_rows": 3` is how many rows a notch of the mouse wheel scrolls.
- `"check_for_updates": false` stops the daily check for a new release on GitHub.
  Nothing is downloaded automatically.
- What Duopane remembers by itself (open folders, sorting, pane sizes, the
  stack, visited folders for Go to) is in `~/.local/state/duopane/state.json`.
  Deleting it forgets all that and leaves your settings alone.

**Languages.** All text is in [`lang/en.ftl`](lang/en.ftl) ([Fluent](https://projectfluent.org/fluent/guide/)).
English and Swedish are built in. To change some wording, put those lines in
`~/.config/duopane/lang/en.ftl`. A new language is a file named after it
(`de.ftl`), listed in `BUILT_IN` in `src/i18n.rs`.

## User Menu

Your own commands run any program on the files: from a menu on the F-keys,
the command palette (Ctrl+Shift+P), or a key of their own. Make them in
**User Menu…** (in the palette, or the button in Settings): it colours the placeholders
and questions in the script, shows what the command asks as you write it, and
the line it would run on the file under the cursor. Untick **Active** to put a
command aside without losing it. They run through `sh` with these
filled in, each one quoted, so names with spaces or quotes are safe:

| | |
|---|---|
| `{path}` | the file under the cursor |
| `{selected}` | all selected files (or the one under the cursor) |
| `{name}`, `{stem}` | its name, and its name without the extension |
| `{dir}`, `{other}` | this pane's folder, and the other pane's |

A command runs in the background, and the panes are read again when it's done,
so new files show up. If it fails, the status line says why. (The recipes
below never replace a file that is already there: `ffmpeg -n` refuses to, and
the picture one checks first.) Three choices change how it runs:

- **Once for each selected file**: `{path}`, `{name}` and `{stem}` are each
  file in turn (without it, the command runs once with all of them in `{selected}`).
- **Show what it prints** in a window when it's done.
- **Run in a terminal window**, for commands that ask questions.

Some to start from:

| Name | Command | Choices |
|---|---|---|
| Convert to MP3 | `ffmpeg -n -i {path} -q:a 2 {stem}.mp3` | once for each |
| Half-size pictures | `test -e {stem}-small.jpg && echo already there >&2 && exit 1; magick {path} -resize 50% {stem}-small.jpg` | once for each |
| Make runnable | `chmod +x {selected}` | |
| How big? | `du -sh {selected}` | show output |
| Count lines | `wc -l {selected}` | show output |
| Recent commits | `git -C {dir} log --oneline -20` | show output |
| Compare with other pane | `meld {dir} {other}` | |
| Open in VS Code | `code {dir}` | |
| Disk usage, browsable | `ncdu {dir}` | terminal |

### Commands that ask first

A command can ask a few things before it runs. Write the questions into the
command, and Duopane shows a small dialog built from them:

| | |
|---|---|
| `{check:Label:-x}` | a checkbox; ticked, it adds `-x` |
| `{choose:Label:A\|B\|C}` | a dropdown; adds the one picked |
| `{choose:Label:Plain=\|Big=-b}` | the same, showing the name before `=` and adding what comes after |
| `{text:Label:default}` | something typed, quoted |
| `{text:Label:default:-f}` | the same after `-f`, or nothing at all when left empty |

What a checkbox or dropdown adds can use the placeholders above:
`{check:Keep a copy:-o {stem}-copy.pdf}`. The dialog remembers your last
answers for each command, so the next time Enter is enough; ↑ and ↓ change the
dropdown that has the focus, and the command as it will run is shown below.
With **once for each selected file** it asks once, for all of them.

A print script for a large-format printer, as an example; each "either this or
that" pair of options becomes one dropdown:

```sh
somprint.sh \
  {choose:Paper:Sheet, long side across=|Sheet, short side across=-P|Roll, 44"=-R} \
  {choose:Size:300 ppi=|Fit the page=-f|200 ppi=-p 200|150 ppi=-p 150} \
  {choose:Colour:Perceptual=|Relative=-r|Relative, exact=-r -b} \
  {text:More colour %::-s} \
  {choose:Crop marks:None=|Open=-c open|Closed=-c closed} \
  {check:Photo black:-k} \
  {check:Just make a preview file:-n} \
  {path}
```

The command box takes it as it is, with a `\` ending each line.

### Menus

Put commands in menus, one for each kind of work (Photo, Music, Video…), and
the menu showing has them on Shift+Alt+F1 to F12: hold Shift+Alt and the bar
at the bottom shows them, with the menu's name. Shift+Alt+↑ and ↓ (or a click
on the name) show the next and the previous menu, so the same keys do photo
things in one and music things in another. Give alike commands the same key
in each (Convert on F1, say), and your fingers find them anywhere.

In the dialog, each menu lists its twelve places, the empty ones too. Move a
command with Ctrl+↑ / ↓ or by dragging it: onto an empty place, onto another
command (they change places), or onto a menu's name (its first free place).
Moving past a menu's last place goes on into the next menu. ← and → fold and
unfold a menu, Insert adds a command, Shift+Insert a menu, Delete removes.
Commands in no menu are listed first; they have only their own keys. A key of
their own works for menu commands too, whichever menu is showing.

### Where they're kept

Each command is a file of its own in `~/.config/duopane/commands/`, named after
it (`Convert to MP3.sh`), so they're easy to copy to another computer, keep in
git or give to someone. Each menu is a folder in there, and a command's place
is the start of its name: `Music/F3 Normalize.sh` is Shift+Alt+F3 in Music.
So a menu copied to another computer keeps its keys. Copy them into that
folder and they're there, no restart needed. A file is the command as it
runs, after a few lines that say how:

```sh
# Duopane command: Convert to MP3
# Keys: Ctrl+Alt+M
# Options: each, output, terminal, off
#
ffmpeg -n -i {path} -q:a 2 {stem}.mp3
```

Every header line but the first can be left out (`each` is once for each
selected file, `output` shows what it prints, `off` turns it off), and a file
without them works too, its name being the title. Edit them in the dialog or in
an editor: a file changed outside Duopane is never written over (what you save
in the dialog goes beside it, "Convert to MP3 (2).sh"), and a removed command's
file goes to the trash. Moving a command renames its file, never over another,
and a removed menu's folder goes once it's empty. The order of the menus (and
of the commands in none) is kept in the settings file.
Commands that older versions kept in the settings file are moved into files of
their own the first time.

The same values are also in the environment, for scripts: `DUOPANE_PATH`,
`DUOPANE_SELECTED` (one per line), `DUOPANE_NAME`, `DUOPANE_STEM`, `DUOPANE_DIR`
and `DUOPANE_OTHER`.

## Status

Young but in daily use, developed on KDE Plasma (Wayland). X11 is less tested.
Not there yet: writing into archives, side-by-side file diff.

Windows works, but hasn't been tested thoroughly; build it with
`cargo build --release`. There, the drive menu has no drives or mounting,
files can be dragged in from other apps but not out, Ctrl+C/V of files
works within Duopane (other apps get their paths as text), and the footer
doesn't show free space yet. macOS builds but
hasn't been tried.

`src/main.rs` has a map of the code. `scripts/demo.sh` starts Duopane in a
made-up home folder for screenshots.

## How it was made

Built with [Claude Code](https://claude.com/claude-code). I set the direction and
design and use it daily; Claude wrote most of the code.

## Licence

MIT, see [LICENSE](LICENSE). File-type icons are from Nerd Fonts
([licence](assets/icons-LICENSE.txt)).
