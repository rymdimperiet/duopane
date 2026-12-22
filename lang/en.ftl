# Duopane's text in English. This is the full set: every other language falls
# back to it for anything it leaves out.
#
# Each line is `key = text`. Text in { $braces } is filled in by Duopane; keep
# those names as they are. Plurals look like this:
#
#   files = { $count ->
#       [one] 1 file
#      *[other] { $count } files
#   }
#
# A copy of this file (or just some lines of it) saved as
# ~/.config/duopane/lang/en.ftl changes the wording without rebuilding; a file
# named after another language (sv.ftl, de.ftl…) adds or overrides that one.
# More about the format: https://projectfluent.org/fluent/guide/

## Counts, used in many places

count-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
count-files = { $count ->
    [one] 1 file
   *[other] { $count } files
}
count-folders = { $count ->
    [one] 1 folder
   *[other] { $count } folders
}

## The stack (Ctrl+↓ / Ctrl+G), under the panes

stack-title = Stack
stack-items = { $count ->
    [one] 1 item
   *[other] { $count } items
}
stack-counting = counting…
stack-free = { $size } free
stack-wont-fit = won't fit: { $size } free
stack-hint-focused = Ctrl+←/→ copy   +Shift move   Del remove   Tab back
stack-hint = Ctrl+↓ add   Ctrl+Tab go here
stack-clear = Clear
stack-clear-tip = Empty stack (Ctrl+Shift+G; the files stay where they are)
stack-not-found = not found
on-the-stack = On the stack
stack-take-off-tip = Remove from stack (the file stays where it is)
stack-name-taken = ⚠ { $folder } already has "{ $name }"
stack-already-there = ✓ Already in { $folder }
stack-row-tip = Double-click to open, right-click for more. Ctrl+←/→ copies it to that pane.
# Its right-click menu, where the panes are "the pane"
stack-menu-copy = Copy to the pane…
stack-menu-move = Move to the pane…
stack-menu-copy-in-place = Copy next to it as…

## Names for the panes, as in "→ ~/Music (left pane)"

pane-left = left pane
pane-right = right pane
pane-top = top pane
pane-bottom = bottom pane

## Dialogs

ok = OK
cancel = Cancel
close = Close
input-hint = Enter OK   Esc cancel
confirm-hint = ←/→ choose   Enter pick   Esc cancel
batch-title =
    Batch rename { $count ->
        [one] 1 item
       *[other] { $count } items
    }
batch-name = Name
batch-extension = Extension
batch-find = Find
batch-replace = replace with
batch-regex = Regular expression
batch-case = Case
batch-counter = Counter [C]
batch-start = start
batch-step = step
batch-digits = digits
batch-patterns = [N] name   [N2-5] characters 2-5   [E] extension   [C] counter   [P] folder   [Y][M][D][h][m][s] date and time
batch-old-name = Old name
batch-new-name = New name
batch-rename = Rename
batch-hint = Enter rename   Esc cancel   Ctrl+Z afterwards undoes it
batch-to-editor = Edit the names in your editor  Ctrl+E
batch-to-editor-tip = Puts the names in a text file, one a line, and opens it in your editor (the one F4 uses). Line 1 is the first file, line 2 the second, so keep them in order. Each time you save, the list below changes to match; then Rename here.
batch-back-to-rules = Use the rules instead
batch-from-editor = From { $file }: each save there updates the list
batch-editor-lines = The file has { $lines } lines for { $files } files: one name a line, in the same order
batch-editor-line-break = A name has a line break in it, so the names can't go one a line
batch-editor-failed = Couldn't make the file for your editor: { $error }
pack-title = Pack { $what }
pack-archive = Archive:
pack-format = Format
pack-compression = Compression
pack-fast = Fast
pack-normal = Normal
pack-best = Best
pack-separate = One archive per item
pack-delete-after = Delete the originals afterwards
pack-exists = Replaces the existing archive.
pack-button = Pack
pack-hint = Enter pack   Esc cancel
unpack-title = Unpack { $what }
unpack-to = Unpack to:
unpack-into-folder = One folder per archive
unpack-replaces = Files with the same name are replaced.
unpack-button = Unpack
look-title = Settings
look-scheme = Colour scheme
look-save-scheme = Save as a scheme
look-save-scheme-tip = Saves these colours (the scheme, with your changes to it) as a scheme file of your own, to keep, share or edit
look-schemes-folder = Schemes folder
look-schemes-folder-tip = Opens the folder for your own scheme files: { $path }
scheme-saved = Saved as { $file }
scheme-save-failed = Couldn't save the scheme: { $error }
scheme-no-folder = there's no folder for settings
scheme-mine = { $name } (mine)
scheme-broken = Couldn't read { $file }: { $error }
scheme-not-object = it isn't a scheme (the files in Duopane's themes folder show how one looks)
scheme-bad-colour = "{ $key }" should be a colour like "#ff8800", not { $value }
scheme-bad-light = "light" should be true or false, not { $value }
scheme-bad-name = "name" should be text, not { $value }
scheme-unknown-key = "{ $key }" isn't a colour Duopane knows
scheme-missing = "{ $key }" is missing
look-accent = Accent colour
look-cursor = Cursor bar
look-ui-font = Interface font
look-mono-font = Monospace font
look-text-size = Text size
look-rows = Rows
look-striped = Striped rows
look-cursor-frame = Frame selected files under the cursor
look-tooltips = Tooltips
look-tooltips-show = Show when the mouse rests on something
look-contrast = Row contrast
look-default = Default
look-files = Files
look-color-kinds = Colour files by kind
look-folder = Folder
look-links = Links
look-add-type = + Add file type
look-type-hint = Extensions, e.g. blend fbx
look-type-remove = Remove
look-bottom-bar = Bottom bar
look-key-bar = Function-key bar
look-panes = Panes
look-stacked = One above the other
look-stack = Stack
look-keep-stack = Keep it after a restart
look-folders = Folders
look-dotdot = Show ".." at the top
look-language = Language
look-sort-names = Sort names
look-system-default = System default
git-changed = Changed since the last commit (git)
git-new = New: git doesn't keep track of it yet
git-conflict = Conflict: git couldn't merge it
git-inside = Something in here changed since the last commit (git)
git-ignored = Ignored by git (.gitignore)
git-branch-tip = The git branch you're on
look-git = Git
look-git-marks = Mark changed and new files in git repositories
look-git-marks-tip = M: changed since the last commit · N: new, git doesn't keep track of it yet · a dot: something inside changed. Files git ignores are dimmed, and the path bar shows the branch.
look-zoxide-go-to = Go to offers the folders zoxide knows
look-zoxide-go-to-tip = Folders you've been to in a terminal (with z or cd) turn up in Go to (Ctrl+P), ranked by how much you use them. Needs zoxide.
look-zoxide-add = Add folders opened here to zoxide
look-zoxide-add-tip = So z in a terminal knows where you've been in Duopane too. This writes to zoxide's own list, so it's off unless you turn it on.
extra-git = Marks for changed and new files in git repositories
extra-zoxide = Go to: folders from the terminal
extras-heading = Extra programs
extras-intro = Duopane uses these when they're installed.
extras-installed = Installed
extras-missing = Not installed
extras-checking = Checking…
extras-packages = Package names (README)
extra-ffmpeg = Video, more music formats, tags
extra-poppler = PDF pages, PDF text in searches
extra-plocate = Find files: Everywhere
extra-sshfs = SFTP servers in the drive menu
extra-smb = Windows shares in the drive menu
props-chmod-failed = Couldn't change the permissions: { $error }
conflict-overwrite = Overwrite
conflict-skip = Skip
conflict-rename = Rename…
conflict-overwrite-all = Overwrite All
conflict-skip-all = Skip All
conflict-compare = Compare by content
conflict-overwrite-older = Overwrite All Older
conflict-other = Other
conflict-overwrite-smaller = Overwrite All Smaller
conflict-overwrite-larger = Overwrite All Larger
conflict-rename-new = Rename All New
conflict-rename-existing = Rename All Existing
conflict-smaller-tip = Replace only existing files smaller than the new ones
conflict-larger-tip = Replace only existing files larger than the new ones
conflict-rename-new-tip = Give each new file a free name ("name copy.ext")
conflict-rename-existing-tip = Rename each existing file ("name copy.ext"), then put the new one in its place
conflict-folder-exists = Folder already exists
conflict-file-exists = File already exists
conflict-overwrite-side = Overwrite:
conflict-with-side = With:
conflict-comparing = Comparing…
conflict-hint = Arrows choose   Enter pick   Esc cancel the job
compare-identical = Identical contents.
compare-size = Different sizes.
compare-differ-at = Different from byte { $byte }.
compare-failed = Couldn't compare: { $error }
conflict-rename-title = Rename the new file
conflict-rename-text = "{ $name }" exists. Name for the new one:
name-no-slash = Names can't contain "/"
back = Back
conflict-folder = Folder
conflict-bytes = { $bytes } bytes
unknown-date = unknown date
palette-apps = Type to find an app…
palette-f2-hint = F2: change the key of the command picked
palette-press-key = Press the new key…
palette-capture-hint = Press the new key. Del: no key. Backspace: the default. Esc: leave it.
keys-now = { $command }: { $keys }
keys-none = no key
key-taken-from = { $key } was taken from "{ $command }"
palette-commands = Type to find a command…
palette-go-to = Folder name or path (Tab completes)
palette-no-matches = No matches
kind-pictures = Pictures
kind-video = Video
kind-music = Music
kind-documents = Documents
kind-archives = Archives
kind-code = Code
kind-programs = Programs
kind-temporary = Temporary
welcome-title = Welcome to Duopane
welcome-intro = A dual pane file manager where the keyboard does most of the work. Some keys to start with:
welcome-panes = Switch between the panes
welcome-open = Open a folder or file, go up a folder
welcome-select = Select files (or click with Ctrl or Shift)
welcome-copy = Copy, move to the other pane
welcome-go-to = Go to a folder you've been to, by a few letters of its name
welcome-find = Find files, and text inside them
welcome-stack = The stack: gather files from anywhere, then copy them all at once
welcome-palette = Every command, by name
welcome-help = All the keys
welcome-more = Typing a name jumps to it. Right-click for more. The bar at the bottom shows what the F-keys do, also with Ctrl, Shift or Alt held.
welcome-again = To see this again: Ctrl+Shift+P, then type Welcome.
welcome-start = Start
welcome-appearance = Colours and fonts…
about-title = About Duopane
about-version = Version { $version }
about-newer = Version { $version } is out
about-tagline = A keyboard-driven dual-pane file manager
about-commit = Commit { $commit }, built { $date }
about-build = { $profile } build for { $target }
about-source = Source code on GitHub
about-coded-with = Coded with Opus 5.5 Medium
about-shoulders = Standing on the blue shoulders of John Socha's Norton Commander (1986).
about-licence = MIT licence
font-built-in = Built-in
font-filter = Filter…

## What commands say (status line, questions)

doing-batch-rename = Batch rename
doing-flat-view = Flat view
doing-copy-in-place = Copying in place
doing-deleting = Deleting
doing-making-file = Making a file
doing-making-folder = Making a folder
doing-packing = Packing
doing-pasting = Pasting
doing-properties = Properties
doing-stacking = Putting files on the stack
doing-renaming = Renaming
doing-checksum = Taking a checksum
doing-unpacking-nested = Unpacking a nested archive
refuse-archive = { $what } doesn't work inside an archive (F5 copies files out)
refuse-results = { $what } doesn't work in search results (Backspace goes back)
couldnt-open = Couldn't open { $name }: { $error }
stack-gone = It's gone (Del takes it off the stack)
stack-menu-reveal = Show it in the pane
stack-menu-take-off = Take off the stack
open-with-no-apps = Couldn't find any installed apps
open-with-default = Default app
open-with-suggested = Suggested
open-with-hint = Open { $what } with (type to find an app)
no-terminal = No terminal found (set "terminal" in the settings file)
couldnt-start = Couldn't start { $name }: { $error }
couldnt-unpack-it = Couldn't unpack it: { $error }
drive-busy = Busy with the last drive
mounting = Mounting { $name }…
sftp-title = Connect to SFTP
sftp-hint = user@host:/folder, a Host from ~/.ssh/config, or sftp://host:port/folder
unmounting = Unmounting { $name }…
connecting = Connecting to { $name }…
unmounted = Unmounted { $name }
sftp-password = Password for { $name }
sftp-password-hint = No ssh key worked. The password isn't saved.
that-pane-in-archive = Can't copy into an archive yet
other-pane-in-archive = Can't copy into an archive yet
archive-folder-enter = Folder in the archive (Enter opens it)
nothing-to-pack = Nothing to pack here
couldnt-create = Couldn't create { $name }: { $error }
unpack-what = Select a .zip, .tar, .tar.gz or .tgz file
nothing-to-rename = Nothing to rename here
batch-no-change = Nothing would change
batch-some-failed = Renamed { $done }, { $failed } failed
batch-failed-title = Some renames failed
batch-renamed =
    { $count ->
        [one] Renamed 1 item
       *[other] Renamed { $count } items
    }
rename-kept-as = { $old } → { $new }: { $error }. It's called { $tmp } for now
mask-select = Select by mask
mask-deselect = Deselect by mask
mask-hint = *.jpg;*.png   *.txt | readme*   end with / for folders
mask-recent = Recent: { $masks }
mask-no-match = Nothing matches "{ $mask }" (end with / for folders)
clipboard-archive = Can't put files from an archive on the clipboard yet (F5 copies them out)
nothing-to-paste = No files on the clipboard
clipboard-gone = The clipboard's files are gone
not-bookmarked = This folder isn't bookmarked
bookmark-added = Bookmarked { $folder } (Ctrl+B again removes it)
bookmark-removed = Removed the bookmark for { $folder }
nothing-to-copy = Nothing to copy here
move-out-of-archive = Can't move out of an archive (F5 copies)
extract-to = Copy { $what } out of the archive to:
hint-folder = Folder
move-to = Move { $what } to:
copy-to = Copy { $what } to:
link-to = Make a link to { $what } in:
nothing-to-link = Nothing to link to
no-links-in-archive = Links can't go into or out of an archive
couldnt-link = Couldn't make a link "{ $name }": { $error }
links-made =
    { $count ->
        [one] Made a link
       *[other] Made { $count } links
    }
hint-folder-or-name = Folder (or a new name)
into-archive = Can't copy into an archive yet
nothing-to-drag = Nothing to drag here
drag-needs-helper = Dragging out needs ripdrag or dragon-drop
rename-to = Rename "{ $name }" to:
hint-new-name = New name
new-folder = New folder
new-folder-hint = Name (a/b/c makes nested folders)
new-file = New file
new-file-hint = File name
folder-enter = That's a folder (Enter opens it)
edit-temp-copy = Editing a temporary copy. Changes won't go back into the archive.
couldnt-open-editor = Couldn't open an editor: { $error }
delete-title = Delete permanently
delete-question = Permanently delete { $what }? This can't be undone.
delete-button = Delete
trash-title = Move to trash
trash-question = Move { $what } to the trash?
couldnt-open-terminal = Couldn't open a terminal: { $error }
help-move = Up, Down, PgUp, PgDn, Home, End: move (Shift selects)
help-select = Space, Insert: select
help-numpad = Numpad + - *: select by mask, deselect by mask, invert
help-mouse-buttons = Mouse back/forward: up/down the folder tree
help-type = Letters: jump to a name
help-escape = Esc: clear the selection
help-click = Ctrl+click, Shift+click: select. Right-click: menu
help-settings-file = Settings file: { $path }
help-title = Keyboard shortcuts
custom-failed = "{ $name }" failed: { $error }
custom-running = Running "{ $name }"…
custom-done = "{ $name }" is done
custom-some-failed = "{ $name }" failed for { $failed } of { $runs } files: { $error }
custom-exit-code = it stopped with code { $code }
custom-stopped = it was stopped
custom-nothing-picked = "{ $name }" runs once for each selected file: select some first
custom-still-running = "{ $name }" is still running
custom-press-enter = Done. Press Enter to close.
custom-copy-output = Copy
custom-ask-for = For { $what }
custom-ask-run = Run
custom-ask-more = (and { $count } more like it)
couldnt-create-folder = Couldn't create the folder: { $error }
couldnt-create-file = Couldn't create the file: { $error }
already-exists = "{ $name }" already exists
couldnt-rename = Couldn't rename: { $error }
no-such-folder = Folder doesn't exist: { $path }
already-there = It's already there
couldnt-make-temp = couldn't make a temporary folder: { $error }
stack-empty = The stack is empty (Ctrl+↓ adds files)
that-pane-results = That pane shows search results
stack-already-in-folder = It's already in that folder
stack-already-empty = The stack is already empty
stack-clear-title = Clear the stack
stack-clear-question =
    Take { $count ->
        [one] 1 item
       *[other] { $count } items
    } off the stack? The files aren't touched.
stack-clear-copying = Copies already started go on.
compare-same = The folders match
copy-as = Copy "{ $name }" as:
copy-as-hint = New name
nothing-to-redo = Nothing to redo
redone = Redone: { $what }
undo-wait = Wait a moment: the last undo is still going
nothing-to-undo = Nothing to undo
undone = Undone: { $what }
undo-left-title = Some things were left as they are
undo-gone = { $path } is no longer there
undo-taken = { $path }: something else has that name now
undo-changed = { $path } has changed since, so it stays
undo-what-rename = Renamed { $name }
undo-what-new-folder = New folder { $name }
undo-what-new-file = New file { $name }
checksum-not-folders = Checksums are for files
calculating-checksum = Calculating checksum…
couldnt-read-trash = Couldn't read the trash: { $error }
restore-gone = { $path }: no longer in the trash
restore-taken = { $path }: the name is taken now
restore-unsupported = Can't restore from the trash on this system yet

## Background jobs: what they're doing, and what they did

job-copying = Copying { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-copied = Copied { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-moving = Moving { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-moved = Moved { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-deleting = Deleting { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-deleted = Deleted { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-trashing = Moving { $count ->
    [one] 1 item
   *[other] { $count } items
} to trash
job-trashed = Moved { $count ->
    [one] 1 item
   *[other] { $count } items
} to trash
job-packing = Packing { $count ->
    [one] 1 item
   *[other] { $count } items
} into { $archive }
job-packed = Packed { $count ->
    [one] 1 item
   *[other] { $count } items
} into { $archive }
job-extracting = Extracting { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-extracted = Extracted { $count ->
    [one] 1 item
   *[other] { $count } items
}
job-unpacking = Unpacking { $count ->
    [one] 1 archive
   *[other] { $count } archives
}
job-unpacked = Unpacked { $count ->
    [one] 1 archive
   *[other] { $count } archives
}
# "Copying 3 items, 1.2 MB of 4 MB"
job-progress = { $job }, { $done } of { $total }

## Messages from the main window

window-title-lister = { $name } - Lister - Duopane
unknown-keys = Unknown keys in settings: { $keys }
connection-dead = { $name } stopped answering, so the pane went home. Del in the drive menu (Alt+F1) disconnects it.
couldnt-save-settings = Couldn't save settings: { $error }
cancelled = Cancelled
job-with-problems =
    { $job }, with { $count ->
        [one] 1 problem
       *[other] { $count } problems
    }
job-problems-title = Some items failed
clipboard-empty = No files on the clipboard
quick-no-match = No name matches "{ $text }"

## Problems during copy, move and delete (shown after "name: ")

job-err-rename-existing = couldn't rename the existing file: { $error }
job-err-same-file = source and destination are the same file
job-err-into-itself = can't put a folder inside itself
job-err-original-stays = copied, but the original couldn't be removed: { $error }

## Commands: their names in the command palette (Ctrl+Shift+P) and the help (F1)

cmd-open = Open
cmd-open-external = Open with the system's app
cmd-row-menu = Context menu
cmd-open-with = Open with…
cmd-go-up = Parent folder
cmd-enter-folder = Enter folder
cmd-switch-pane = Switch pane
cmd-go-to = Go to folder…
cmd-command-palette = Command palette…
cmd-copy = Copy to the other pane…
cmd-move = Move to the other pane…
cmd-rename = Rename…
cmd-pack = Pack…
cmd-unpack = Unpack…
cmd-new-folder = New folder…
cmd-search = Find files…
cmd-quick-view = Quick view
cmd-new-file = New file…
cmd-view = View file
cmd-edit = Edit file
cmd-delete = Move to trash
cmd-delete-permanently = Delete permanently
cmd-toggle-key-bar = Function-key bar on/off
cmd-toggle-stacked = Panes side by side / stacked
cmd-reset-layout = Reset pane and column sizes
cmd-filter = Filter names
cmd-compare = Compare folders
cmd-select-type = Select same type
cmd-unselect-type = Deselect same type
cmd-copy-in-place = Copy here as…
cmd-make-link = Make link…
cmd-make-default-file-manager = Use Duopane as the default file manager
cmd-stop-default-file-manager = Stop using Duopane as the default file manager
default-fm-now = Duopane is now the default file manager, also for "Show in folder" in other apps
default-fm-stopped = Duopane is no longer the default file manager
default-fm-not-installed = Duopane isn't in the application menu yet: run install.sh (or add the AppImage to the menu) first
default-fm-failed = Couldn't change the default file manager (is xdg-utils installed?)
default-fm-linux-only = Only on Linux for now
crash-title = Duopane stopped unexpectedly last time
crash-text = What happened is written in { $path }. Sorry about that! If you report it at github.com/rymdimperiet/duopane/issues, adding that file helps a lot.
cmd-welcome = Welcome
cmd-undo = Undo
cmd-redo = Redo
cmd-checksum = Checksum (SHA-256)
cmd-properties = Properties…
cmd-toggle-hidden = Hidden files on/off
cmd-reload = Reload both panes
cmd-both-up = Up, the other pane scrolling along
cmd-both-down = Down, the other pane scrolling along
cmd-stack = Add to / take off the stack
cmd-stack-focus = Go to the stack
cmd-stack-reveal = Show stack item in the pane
cmd-stack-clear = Clear the stack…
cmd-select-all = Select all
cmd-deselect-all = Deselect all
cmd-invert-selection = Invert selection
cmd-select-mask = Select by mask…
cmd-unselect-mask = Deselect by mask…
cmd-back = Back
cmd-forward = Forward
cmd-open-in-left = Open in the left pane
cmd-open-in-right = Open in the right pane
cmd-mirror = Same folder in the other pane
cmd-batch-rename = Batch rename…
cmd-flat-view = Flat view: all files below this folder
cmd-count-folder-sizes = Count folder sizes
cmd-swap-panes = Swap panes
cmd-edit-path = Edit path…
cmd-copy-path = Copy path
cmd-clip-copy = Copy files
cmd-clip-cut = Cut files
cmd-clip-paste = Paste files
cmd-drag-out = Drag to another app…
cmd-open-terminal = Open terminal here
cmd-add-bookmark = Bookmark this folder (again: remove the bookmark)
cmd-remove-bookmark = Remove bookmark
cmd-places-left = Drives, left pane…
cmd-places-right = Drives, right pane…
cmd-home = Home folder
cmd-sort-name = Sort by name
cmd-sort-extension = Sort by file type
cmd-sort-modified = Sort by date modified
cmd-sort-size = Sort by size
cmd-then-sort-name = Second sort: name
cmd-then-sort-extension = Second sort: type
cmd-then-sort-modified = Second sort: date
cmd-then-sort-size = Second sort: size
cmd-cancel-job = Cancel file operation
cmd-show-queue = Show queue
cmd-edit-settings = Edit settings file
cmd-reload-settings = Reload settings file
cmd-font-bigger = Bigger text
cmd-font-smaller = Smaller text
cmd-appearance = Settings…
custom-edit-title = User Menu
custom-edit-untitled = (no name)
custom-edit-new = New
custom-edit-new-title = New command
custom-edit-remove = Remove
custom-edit-up = Move up (Ctrl+↑)
custom-edit-down = Move down (Ctrl+↓)
custom-edit-empty = No commands yet. "+" makes one.
custom-edit-name = Name
custom-edit-run = Command
custom-edit-placeholders = {"{"}path{"}"} the file under the cursor · {"{"}selected{"}"} all selected · {"{"}name{"}"} / {"{"}stem{"}"} its name (without the extension) · {"{"}dir{"}"} this folder · {"{"}other{"}"} the other pane's folder. They're quoted for you.
custom-edit-questions = To ask before it runs: {"{"}check:Label:-x{"}"} a checkbox · {"{"}choose:Label:A|B=-b{"}"} a list (what comes after = is added) · {"{"}text:Label:default:-f{"}"} something typed (quoted, and left out when empty).
custom-edit-asks = When it runs, it asks:
custom-edit-active = Active
custom-edit-active-tip = Turned off, it's kept here but not in the command palette, and its key does nothing.
custom-edit-asks-nothing = It runs without asking anything.
custom-edit-ask-broken = "{ $text }" doesn't read as a question: it needs a label and something to add
custom-edit-key = Key
custom-edit-each = Once for each selected file
custom-edit-each-tip = Then {"{"}path{"}"}, {"{"}name{"}"} and {"{"}stem{"}"} are each file in turn. Otherwise it runs once, with all of them in {"{"}selected{"}"}.
custom-edit-show-output = Show what it prints when it's done
custom-edit-terminal = Run in a terminal window (for commands that ask questions)
custom-edit-bad-key = "{ $key }" isn't a key Duopane knows (like Ctrl+Shift+E or F9)
custom-edit-key-used = { $key } is also "{ $command }"; this command takes it over
custom-edit-save = Save
custom-edit-saved = User Menu saved
custom-edit-not-saved = Couldn't save every custom command: { $error }
custom-edit-where = Each command is a file in { $dir }: copy them to another computer as they are.
custom-not-moved = Couldn't move the custom commands out of the settings file into files of their own: { $error }
user-menu-new = + Menu
user-menu-new-tip = A new menu (Shift+Insert)
user-menu-new-name = New menu
user-menu-name = Menu name
user-menu-clash = There's already a menu called "{ $name }"
user-menu-place = In { $menu }: { $key } while that menu is showing
user-menu-empty-place = { $key } is free here: "+" puts a new command in it, or drag one onto it.
user-menu-about = A menu's commands are on Shift+Alt+F1 to F12 while it's showing; Shift+Alt+↑ and ↓ show the others. Each menu is a folder, so copying it to another computer brings its keys along.
user-menu-list-keys = In the list: ↑ ↓ pick, Ctrl+↑ ↓ move, ← → fold, Insert adds a command, Delete removes.
user-menu-none = No User Menus yet: make one in User Menu… (in Settings or the command palette)
keybar-user-menu-tip = The User Menu on Shift+Alt+F-keys. Click, or Shift+Alt+↑ / ↓, for the others.
look-commands = User Menu
look-commands-tip = Your own commands: run any program on the files, from menus on Shift+Alt+F1–F12, the command palette or a key.
cmd-custom-commands = User Menu…
cmd-user-menu-next = User Menu: next
cmd-user-menu-previous = User Menu: previous
cmd-help = Keyboard shortcuts
cmd-about = About
cmd-quit = Quit

## Short names in the function-key bar at the bottom

keybar-help = Help
keybar-about = About
keybar-rename = Rename
keybar-view = View
keybar-edit = Edit
keybar-copy = Copy
keybar-move = Move
keybar-new-folder = New folder
keybar-new-file = New file
keybar-delete = Trash
keybar-delete-permanently = Delete
keybar-pack = Pack
keybar-unpack = Unpack
keybar-places-left = Left drive
keybar-places-right = Right drive
keybar-open-terminal = Terminal
keybar-quit = Quit
keybar-appearance = Settings
keybar-sort-name = Sort: name
keybar-sort-extension = Sort: type
keybar-sort-modified = Sort: date
keybar-sort-size = Sort: size
keybar-then-sort-name = Then: name
keybar-then-sort-extension = Then: type
keybar-then-sort-modified = Then: date
keybar-then-sort-size = Then: size
keybar-compare = Compare
keybar-copy-in-place = Copy as

## Panes, the bars and the right-click menu

keybar-nothing-held = No commands on F-keys or numbers with { $keys }
update-out = Duopane { $version } is out
update-tip = Open the download page
job-queued = +{ $count } queued
queue-show-tip = Click to see what's left
queue-nothing = No file operations running
quick-find = Find: { $text }
divider-tip =
    Drag to move. Double-click: back to the middle.
    Ctrl+double-click: reset the columns too.
# Read out by screen readers
a11y-left-pane = Left pane, { $path }
a11y-right-pane = Right pane, { $path }
a11y-up = Up one level

tip-modified = Modified { $date }
tip-link = Link to { $target }
column-name = Name
column-size = Size
column-modified = Modified
column-name-by-type = Name (by type)
column-name-then-type = Name (then type)
column-tip = Click to sort, again to reverse. Ctrl+click: second sort.
folder-empty = Empty folder
footer-selected = { $selected } of { $count } selected, { $size }
footer-hidden = (hidden files off: Ctrl+.)
footer-loading = Loading { $path }…
footer-esc-stops = (Esc stops)
footer-counting =
    Counting folder sizes, { $left ->
        [one] 1 left
       *[other] { $left } left
    }…
footer-filter = Filter: { $text }
footer-esc-shows-all = (Esc shows all)
results-title =
    Results for "{ $text }" in { $folder } ({ $count ->
        [one] 1 item
       *[other] { $count } items
    })
results-back = Back (Backspace)
flat-title =
    All files below { $folder } ({ $count ->
        [one] 1 file
       *[other] { $count } files
    })
flat-cut = (stopped at { $limit } files)
bookmarked = Bookmarked
menu-open = Open
menu-open-inside = Browse inside
menu-system-app = the system's app
menu-open-in = Open ({ $app })
menu-checksum = Checksum
menu-properties = Properties…
menu-open-with = Open with…
menu-edit = Edit
menu-rename = Rename…
menu-copy-in-place = Copy here as…
menu-make-link = Make link…
menu-copy = Copy to other pane…
menu-move = Move to other pane…
menu-clip-copy = Copy
menu-clip-cut = Cut
menu-clip-paste = Paste here
menu-copy-path = Copy path
menu-drag-out = Drag to another app…
menu-pack = Pack (compress)…
menu-unpack = Unpack…
menu-delete = Move to trash
column-edge-tip =
    Drag to resize. Double-click: fit.
    Ctrl+double-click: reset columns and panes.

## Folders

folder-read-failed = Reading the folder failed
history-no-earlier = No earlier folder
history-no-later = No later folder
cant-open = Can't open { $name }: { $error }
archive-no-folder = No folder "{ $folder }" in { $archive }
sort-plain = Standard (Å, Ä, Ö with A and O)
sort-swedish = Swedish, Finnish (… X Y Z Å Ä Ö)
sort-danish = Danish, Norwegian (… X Y Z Æ Ø Å)

## Properties (Alt+Enter)

props-opens-with = Opens with
props-title = Properties of { $name }
props-executable = Executable  (X)
props-read = Read
props-write = Write
props-run = Run / open
props-owner = Owner
props-group = Group
props-others = Others
props-apply = Apply
props-hint-apply = Enter apply   Esc cancel
props-hint-close = Enter or Esc closes

## The settings file

settings-not-saved = Settings not saved: the file has an error ({ $error })
settings-broken = Error in the settings file ({ $error }). Using defaults, and the file is left as it is.

## Quick view (Ctrl+Q) and the details in Properties

qv-files-folders =
    { $nfiles ->
        [one] 1 file
       *[other] { $files } files
    }, { $ndirs ->
        [one] 1 folder
       *[other] { $dirs } folders
    }
qv-counting = Counting…
qv-title = Quick view
qv-closes = Ctrl+Q closes
qv-nothing = Nothing under the cursor
qv-total-size = Total size
qv-beginning = Beginning
qv-owner-group = { $user }, group { $group }
qv-pixels = { $width } × { $height } ({ $megapixels } MP)
qv-needs-ffprobe = Install ffprobe (ffmpeg) for length and tags
qv-needs-pdfinfo = Install pdfinfo (poppler) for pages and title
qv-unreadable = Can't be read
qv-archive-enter = Enter opens it like a folder
qv-video = Video
qv-audio = Audio
qv-pdf-title = Title
qv-pdf-author = Author
qv-pdf-subject = Subject
qv-pdf-creator = Creator
qv-pdf-producer = Producer
qv-pdf-pages = Pages
qv-pdf-page-size = Page size
qv-pdf-version = PDF version
qv-pdf-encrypted = Encrypted
qv-bytes = { $bytes } bytes
qv-runnable = runnable
qv-kind = Kind
qv-size = Size
qv-modified = Modified
qv-inside = Inside
qv-general = General
qv-where = Where
qv-link-to = Link to
qv-contains = Contains
qv-created = Created
qv-accessed = Accessed
qv-permissions = Permissions
qv-owner = Owner
qv-dimensions = Dimensions
qv-picture = Picture
qv-camera = Camera
qv-location = Location
qv-media = Media
qv-length = Length
qv-format = Format
qv-tags = Tags
qv-pdf = PDF
qv-unpacked = Unpacked
qv-archive = Archive
type-jpeg-picture = JPEG picture
type-png-picture = PNG picture
type-gif-picture = GIF picture
type-webp-picture = WebP picture
type-svg-drawing = SVG drawing
type-tiff-picture = TIFF picture
type-bmp-picture = BMP picture
type-heif-picture = HEIF picture
type-mp3-audio = MP3 audio
type-flac-audio = FLAC audio
type-ogg-audio = Ogg audio
type-wav-audio = WAV audio
type-aac-audio = AAC audio
type-mp4-video = MP4 video
type-matroska-video = Matroska video
type-webm-video = WebM video
type-avi-video = AVI video
type-quicktime-video = QuickTime video
type-pdf-document = PDF document
type-markdown-text = Markdown text
type-plain-text = Plain text
type-text-document = Text document
type-spreadsheet = Spreadsheet
type-presentation = Presentation
type-zip-archive = ZIP archive
type-gzip-archive = Gzip archive
type-tar-archive = Tar archive
type-disc-image = Disc image
type-rust-source = Rust source
type-python-script = Python script
type-shell-script = Shell script
type-web-page = Web page
type-style-sheet = Style sheet
type-javascript = JavaScript
type-json-data = JSON data
type-settings-file = Settings file
type-font = Font
type-file = File
type-folder = Folder
type-other = { $ext } file
qv-lens = Lens
qv-taken = Taken
qv-exposure = Exposure
qv-aperture = Aperture
qv-iso = ISO
qv-focal-length = Focal length
qv-35-mm-equivalent = 35 mm equivalent
qv-flash = Flash
qv-software = Software

## The drive menu (Alt+F1 / Alt+F2), mounting and SFTP

places-places = Places
places-bookmarks = Bookmarks
places-drives = Drives
places-not-mounted = Not mounted
places-network = Network
places-drive-of = { $size } drive
places-home = Home
places-root = Root
places-trash = Trash
places-mounted-before = mounted before
places-from-ssh-config = from ~/.ssh/config
places-connect-sftp = Connect to SFTP…
places-connect-sftp-detail = Any server you can ssh to (needs sshfs)
places-connect-smb = Connect to Windows share…
places-connect-smb-detail = A shared folder on a Windows PC or a NAS
places-smb = Windows share
smb-title = Connect to Windows share
smb-hint = //server/share, or //user@server/share to log in as someone else
smb-bad-target = Type it as //server/share
smb-missing = Needs kio-fuse (KDE) or gvfs-smb (GNOME and others) installed
smb-no-folder = connected, but couldn't find where gvfs put it
smb-wrong-password = the user name or password wasn't accepted
smb-password-hint = The password isn't saved. Another user: //user@server/share.
sftp-bad-port = "{ $text }" isn't a port number
sftp-bad-target = Type it as user@host:/folder, or just host
places-here-both = both
places-here-left = left
places-here-right = right
places-free-of = { $free } free of { $total }
places-del-forgets = Del forget
places-del-unmounts = Del unmount
places-hint = Enter open   ←/→ other pane   Letters jump{ $del }   Esc close
mount-cmd-failed = { $program } failed
mount-not-installed = { $program } isn't installed
mount-nothing = Nothing to mount
mount-where = mounted, but Duopane couldn't tell where
unmount-nothing = Nothing to unmount
mount-unit-failed = { $unit } didn't start (journalctl --user -u { $unit } says why)
mount-nothing-to-run = Nothing to run
mount-couldnt-run = couldn't run { $program }: { $error }
mount-stopped = it stopped with an error
mount-timeout = not up after 20 seconds
sshfs-missing = sshfs isn't installed
sftp-wrong-password = the password wasn't accepted
sftp-host-changed = the server's identity has changed; check it with ssh in a terminal
sftp-no-host = couldn't find that server
sftp-refused = connection refused (is ssh running there?)
sftp-unreachable = couldn't reach the server
sftp-no-folder = that folder isn't on the server

## The viewer (F3)

lister-open-in-app = Open in app
lister-open-in-app-tip = Open with the system's app
lister-detach = Detach
lister-detach-tip = Open in a window of its own, and go on working in Duopane
lister-find = Find
lister-wrap = Wrap
lister-fit = Fit
lister-hex = Hex
lister-text = Text
lister-preview = Preview
lister-map = Minimap
lister-find-label = Find:
lister-find-keys = Enter next   Shift+Enter previous   Esc close
lister-keys-media = Space play/pause   ←/→ seek   ↑/↓ volume   N/P next/previous   R in order/repeat/shuffle   Esc close
lister-play-in-order = In order
lister-play-repeat = Repeat
lister-play-shuffle = Shuffle
lister-play-mode-tip = What plays when a song ends: the next one down the list (stopping after the last), the same but round to the first again, or the songs in a random order
playlist = Songs in this folder
lister-keys-pdf = ↑/↓ scroll   PgUp/PgDn page   +/−/0 zoom   Ctrl+F find   N/P next/previous   Esc close
lister-keys-picture = +/−/0 zoom   Arrows pan   N/P next/previous   T thumbnails   S slideshow   Esc close
lister-slideshow = Slideshow
lister-slideshow-tip = Shows the folder's pictures one after another, round to the first after the last
lister-slideshow-delay = Seconds each picture shows for
lister-keys-markdown = ↑/↓ scroll   Ctrl+F find   2 source   3 hex   N/P next/previous   Esc close
lister-keys-text = Ctrl+F find   W wrap   M minimap   Ctrl+C copy   1/2/3 preview/text/hex   N/P next/previous   Esc close
lister-loading = Loading…
lister-about-markdown =
    Markdown, { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }, { $size } (2 shows the source)
lister-about-html = Web page, { $size } (2 shows the source)
lister-about-folder =
    { $kind }, { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }
lister-about-text =
    { $kind }, { $lines ->
        [one] 1 line
       *[other] { $lines } lines
    }, { $size }
lister-first-16-mb = first 16 MB only
lister-picture = Picture
lister-about-pdf = PDF, page { $page } of { $pages }, { $size }
lister-cant-play = Can't play this file.
lister-text-hit = { $n } of { $count }, line { $line }
lister-not-found = Not found
lister-hit = { $n } of { $count }
lister-searching = Searching…
lister-pdf-hit = { $n } of { $count }, page { $page }
lister-rendering = Rendering page…

## Loading files into the viewer

plugin-no-output = no output
plugin-timeout = took longer than 30 seconds
plugin-failed = the command failed
plugin-via = via plugin "{ $name }"
lister-ctrl-f-finds = Ctrl+F finds
lister-kind-folder = Folder
lister-archive-note = Alt+F9 unpacks, 3 shows hex
lister-kind-archive = Archive
lister-pdf-unreadable = This PDF couldn't be read.
lister-pdf-needs-poppler = PDF preview needs poppler (pdftoppm, pdfinfo). 3 shows hex.
lister-text-from-document = Text taken from the document
lister-cant-read = Can't read the file: { $error }
tree-unreadable = can't be read: { $error }
tree-stopped = stopped after { $count } entries
tree-no-hidden = Hidden files left out (Ctrl+. shows them)
lister-too-big-to-colour = too big to colour
lister-cant-show-picture = Can't show this picture: { $error }
lister-cant-read-picture = Can't read the picture: { $error }
lister-text-from-pdf = Text taken from the PDF
lister-text-from-document = Text taken from the document
lister-unknown-document = Unknown document type

## Font weights (Settings)

weight-thin = Thin
weight-extra-light = Extra Light
weight-light = Light
weight-regular = Regular
weight-medium = Medium
weight-semi-bold = Semi Bold
weight-bold = Bold
weight-extra-bold = Extra Bold
weight-black = Black

## Music and video in the viewer

media-mono = mono
media-stereo = stereo
media-no-sound = No sound output found. Playing silently.
media-cant-open = Can't open the file: { $error }
media-needs-ffmpeg-video = Video needs ffmpeg (with ffprobe).
media-needs-ffmpeg-audio = This format needs ffmpeg.
media-ffmpeg-failed = Couldn't start ffmpeg.

## Find files (Ctrl+F)

search-in = In:
search-show-all = Show all in the pane
search-go-to = Go to it
search-everywhere = Everywhere
search-title = Find files
search-hint = Words in the name, e.g. holiday jpg, or "text" inside files
search-help =
    All words must be in the name or path, in any order. ↓ past the last result reaches the buttons. F3 shows the result in a window of its own while you search on.
    Filters:  *.pdf  >10mb  <1kb  @today  @week  @month  @2025  @2025-11  @folders  @files
    Inside files (PDF and Office too):  "exact text"   -"without this"   /regex/   Case matters only with a capital letter.
search-show-line = Show the line
search-text-not-everywhere = Text inside files isn't searched everywhere (Tab: this folder or home)
search-type = Type to search
search-searching = Searching…
search-nothing = Nothing found
search-found-best = { $count } found, showing the best { $shown }
search-found = { $count } found
search-looked-at = { $count } looked at…
search-from-index = from the file index ({ $age } old)
search-needs-plocate = Everywhere needs plocate
search-not-understood = Not understood: { $words }
age-minutes = { $count } min
age-hours = { $count } h
age-days =
    { $count ->
        [one] 1 day
       *[other] { $count } days
    }

## Checksums

checksum-title = Checksum
checksum-cant-read = Couldn't read { $name }: { $error }
checksum-of = SHA-256 of { $name }:
checksum-matches = Matches the checksum in { $list }.
checksum-differs =
    Doesn't match { $list }, which says:
    { $want }
    The file may be damaged or incomplete.
checksum-checking = Checking { $name }
checksum-none-in-list = { $name } has no SHA-256 checksums in it.
checksum-bad = Don't match (damaged or incomplete):
checksum-missing = Not found or unreadable:
checksum-outside = Skipped (outside this folder):
checksum-good = Match:
checksum-cancelled = cancelled

## Archives

archive-hard-link = skipped a hard link (unpacking the whole archive keeps those)
archive-tar-plain = TAR (no compression)
archive-unsafe-name-of = skipped unsafe name { $name }
archive-unsafe-name = skipped unsafe name
archive-through-link = refused to write through a symbolic link
archive-not-inside = { $name } isn't in the archive
archive-folder = folder
archive-summary =
    { $count ->
        [one] 1 file
       *[other] { $count } files
    }, { $size } unpacked

## Batch rename (Ctrl+M)

batch-error = error
case-unchanged = Unchanged
case-lower = lower case
case-upper = UPPER CASE
case-first = First letter capital
case-title = Every Word Capital
batch-bad-pattern = Search pattern: { $error }
batch-empty-name = empty name
batch-not-allowed = not allowed
batch-same-new-name = same as another new name
batch-exists = already exists
