#!/bin/sh
# Runs a debug build of Duopane driven by DUOPANE_SCRIPT (the steps are listed
# in src/script.rs) and saves its screenshots, to see a change working in the
# real app. It runs in a home of its own, made fresh each time, so it never
# touches your settings, state, trash or thumbnails.
#
#   sh tools/drive.sh "ctrl+f; type holiday; wait 1500; down; f3; wait 1000; shot search; quit" [left] [right]
#
# The folders to show default to the home's "files" folder; put test files
# there with DRIVE_SETUP, a command run in the new home before Duopane starts:
#   DRIVE_SETUP='mkdir -p files/Music && cp ~/demo/*.ogg files/Music' sh tools/drive.sh "..."
# Screenshots go to $DUOPANE_SHOTS (default: the home's "shots" folder), and
# the paths are printed. The window does show on the desktop while it runs.
set -eu
[ $# -ge 1 ] || { sed -n '2,14p' "$0"; exit 2; }
steps=$1
shift
home=${DRIVE_HOME:-${TMPDIR:-/tmp}/duopane-drive-$(id -u)}
# Only a home this script made is wiped.
if [ -e "$home" ]; then
    [ -e "$home/.duopane-drive" ] || { echo "$home exists and wasn't made by drive.sh; set DRIVE_HOME" >&2; exit 1; }
    rm -rf "$home"
fi
mkdir -p "$home/.config" "$home/.local/share" "$home/.local/state" "$home/.cache" "$home/files"
touch "$home/.duopane-drive"
# No asking GitHub for updates from a test run.
mkdir -p "$home/.config/duopane"
echo '{"check_for_updates": false}' > "$home/.config/duopane/settings.json"
shots=${DUOPANE_SHOTS:-$home/shots}
mkdir -p "$shots"
cd "$(dirname "$0")/.."
cargo build -q
bin=$PWD/target/debug/duopane
if [ -n "${DRIVE_SETUP:-}" ]; then
    (cd "$home" && HOME="$home" sh -c "$DRIVE_SETUP")
fi
[ $# -gt 0 ] || set -- "$home/files"
cd "$home"
HOME="$home" XDG_CONFIG_HOME="$home/.config" XDG_DATA_HOME="$home/.local/share" XDG_STATE_HOME="$home/.local/state" XDG_CACHE_HOME="$home/.cache" \
    DUOPANE_SCRIPT="$steps" DUOPANE_SHOTS="$shots" timeout 300 "$bin" "$@"
