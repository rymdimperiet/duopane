#!/usr/bin/env bash
# demo.sh: builds a made-up home folder full of plausible files and starts
# Duopane in it, for screenshots, screen recordings and practice runs.
#
#   scripts/demo.sh               build it (if needed) and start Duopane
#   scripts/demo.sh --reset       close Duopane in the demo, start over, start it
#   scripts/demo.sh --no-launch   only build the folder
#   scripts/demo.sh --offline     don't download the music and photos
#
# Duopane runs with HOME pointing into the demo, so the path bar shows
# "~/Projects" rather than your real paths, and its settings are kept apart
# from your own. They start from demo settings (a larger font, no update
# check, a "Contact sheet" custom command in .config/duopane/commands) with
# your colour scheme and fonts.
# Your installed fonts are linked in so they can still be picked (F12).
#
# Real music and photos make the viewer worth filming: six Scott Joplin rags
# and twelve NASA pictures, all public domain, from Wikimedia Commons. They're
# downloaded once (about 45 MB) into a cache that --reset keeps, with their
# sources in CREDITS.md there. Without them the demo has stand-ins.
# ~/Script.md, the film beat by beat, and ~/Cards, a title card for each beat
# to run as a slideshow beside it, are made from the BEATS list below.
#
# DUOPANE_DEMO sets where it goes (default: ~/.cache/duopane-demo), and
# DUOPANE_DEMO_MEDIA where the downloads are kept (~/.cache/duopane-demo-media).
set -euo pipefail

DEMO="${DUOPANE_DEMO:-${XDG_CACHE_HOME:-$HOME/.cache}/duopane-demo}"
H="$DEMO/home"
REPO="$(cd "$(dirname "$0")/.." && pwd)"
MEDIA="${DUOPANE_DEMO_MEDIA:-${XDG_CACHE_HOME:-$HOME/.cache}/duopane-demo-media}"
REBUILD=0
LAUNCH=1
OFFLINE=0
for arg in "$@"; do
    case "$arg" in
        --reset|--rebuild) REBUILD=1 ;;
        --no-launch) LAUNCH=0 ;;
        --offline) OFFLINE=1 ;;
        -h|--help) sed -n '2,24p' "$0"; exit 0 ;;
        *) echo "Unknown option: $arg" >&2; exit 1 ;;
    esac
done

if [ "$REBUILD" = 1 ] && [ -d "$DEMO" ]; then
    # Only ever delete a folder this script made.
    if [ ! -f "$DEMO/.duopane-demo" ]; then
        echo "$DEMO wasn't made by this script; not deleting it." >&2
        exit 1
    fi
    # A Duopane still running there would write its settings back into the
    # new demo when it closes; close it first.
    for env in /proc/[0-9]*/environ; do
        pid="${env#/proc/}"; pid="${pid%/environ}"
        [ "$(cat "/proc/$pid/comm" 2>/dev/null)" = duopane ] || continue
        if tr '\0' '\n' < "$env" 2>/dev/null | grep -qxF "HOME=$H"; then
            echo "Closing the Duopane running in the demo …"
            kill "$pid" 2>/dev/null || true
            for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$pid" 2>/dev/null || break; sleep 0.2; done
        fi
    done
    rm -rf "$DEMO"
fi

# ---- helpers -----------------------------------------------------------------

# file PATH SIZE DAYS_AGO [TEXT]: a file of SIZE bytes (or with TEXT), dated DAYS_AGO
# days back (fractions are fine: 0.1 is a couple of hours ago).
file() {
    local path="$H/$1" size="$2" days="$3"
    mkdir -p "$(dirname "$path")"
    if [ $# -ge 4 ]; then
        printf '%s\n' "$4" > "$path"
    else
        truncate -s "$size" "$path" # sparse: takes no real disk space
    fi
    stamp "$1" "$days"
}

# stamp PATH DAYS_AGO: sets the modification time (DAYS_AGO may be a fraction).
stamp() {
    touch -d "@$(awk -v d="$2" -v now="$(date +%s)" 'BEGIN { printf "%d", now - d * 86400 }')" "$H/$1"
}

# Colours for the pictures: sky top, sky bottom, far hills, near hills, sun.
PALETTES=(
    "#2a1e3f #ff9a5a #6b3a5b #2b1a2e #ffe2b0"   # sunset
    "#0b3a5c #6fc3df #2e5a6b #12303d #e8f6ff"   # ocean evening
    "#8fb8de #f2e6c9 #6f8f5f #2f4a30 #fff8e0"   # forest morning
    "#3b2c5a #f6c177 #7a4b5e #3a2438 #ffd9a0"   # golden dusk
    "#9fb3c2 #eef2f4 #8a9aa6 #52616b #ffffff"   # mist
    "#5d8bbf #f3d9b1 #c98b5a #8c5a3c #fff1d0"   # desert
)
PICS=0

# ridge W H BASE AMP: the outline of a range of hills, as polygon points.
ridge() {
    local w=$1 h=$2 base=$3 amp=$4 pts="0,$h" x
    for x in $(seq 0 $((w / 6)) "$w"); do
        pts="$pts $x,$((base - amp + RANDOM % (2 * amp + 1)))"
    done
    echo "$pts $w,$((base - amp + RANDOM % (2 * amp + 1))) $w,$h"
}

# picture PATH WIDTH HEIGHT DAYS_AGO: a real picture (a simple landscape), so the
# viewer has something to show. Drawn small and scaled up: soft and quick.
picture() {
    mkdir -p "$(dirname "$H/$1")"
    if command -v magick >/dev/null; then
        local top bot far near sun
        read -r top bot far near sun <<< "${PALETTES[$((PICS % ${#PALETTES[@]}))]}"
        PICS=$((PICS + 1))
        local w=$(( $2 / 4 )) h=$(( $3 / 4 ))
        local sx=$(( w / 5 + RANDOM % (w * 3 / 5) )) sy=$(( h * 2 / 5 + RANDOM % (h / 6) )) r=$(( h / 9 ))
        magick -size "${w}x${h}" "gradient:$top-$bot" \
            -fill "$sun" -draw "circle $sx,$sy $((sx + r)),$sy" -blur 0x2 \
            -fill "$far" -draw "polygon $(ridge "$w" "$h" $((h * 62 / 100)) $((h / 12)))" \
            -fill "$near" -draw "polygon $(ridge "$w" "$h" $((h * 80 / 100)) $((h / 14)))" \
            -blur 0x0.6 -resize "${2}x${3}!" -attenuate 0.12 +noise Gaussian -quality 88 "$H/$1"
    else
        truncate -s $(( $2 * $3 / 3 )) "$H/$1"
    fi
    stamp "$1" "$4"
}

# textpdf PATH DAYS_AGO TITLE LINE…: a one-page PDF with real text in it, so
# Find files and Ctrl+F in the viewer have something to find. Plain ASCII only.
textpdf() {
    local path="$H/$1" days="$2" title="$3" line body
    shift 3
    esc() { local t="${1//\\/\\\\}"; t="${t//(/\\(}"; printf '%s' "${t//)/\\)}"; }
    body="BT /F1 24 Tf 72 770 Td 20 TL ($(esc "$title")) Tj /F1 12 Tf T* T*"
    for line; do body="$body ($(esc "$line")) '"; done
    body="$body ET"
    local LC_ALL=C objs=() pdf off=() i
    objs+=("<< /Type /Catalog /Pages 2 0 R >>")
    objs+=("<< /Type /Pages /Kids [3 0 R] /Count 1 >>")
    objs+=("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>")
    objs+=("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
    objs+=("<< /Length ${#body} >>
stream
$body
endstream")
    pdf="%PDF-1.4
"
    for i in "${!objs[@]}"; do
        off+=("${#pdf}")
        pdf="$pdf$((i + 1)) 0 obj
${objs[$i]}
endobj
"
    done
    local xref=${#pdf}
    pdf="${pdf}xref
0 $(( ${#objs[@]} + 1 ))
0000000000 65535 f 
"
    for i in "${off[@]}"; do pdf="$pdf$(printf '%010d' "$i") 00000 n 
"; done
    pdf="${pdf}trailer
<< /Size $(( ${#objs[@]} + 1 )) /Root 1 0 R >>
startxref
$xref
%%EOF
"
    mkdir -p "$(dirname "$path")"
    printf '%s' "$pdf" > "$path"
    stamp "$1" "$days"
}

# The film, beat by beat: ~/Script.md (shown in the viewer while you work) and
# the title cards in ~/Cards (a slideshow beside it, one card per beat) are
# both made from this list, so they stay in step. Each line is
#   "CARD TITLE|CARD TEXT|WHAT TO DO", with **bold** for keys in WHAT TO DO;
# no card title means a line in the script only, and "## …" starts a part.
# Change it here and --reset; keep the beats about one slideshow step long.
BEATS=(
    "## Set up"
    "||Music › Scott Joplin › Ragtime: **F3**, Detach, top left"
    "||~/Script.md: **F3**, Detach, top right"
    "||~/Cards: **F3**, Detach, along the bottom, **S**"
    "## Look around"
    "Duopane|A file manager for the keyboard|Main window to the middle"
    "Two panes|Tab · arrows · Enter · Backspace|Look around: **Tab**, arrows, **Enter**, **Backspace**"
    "Quick view|Ctrl+Q|Downloads: **Ctrl+Q**, arrow through the files"
    "Archives are folders|Enter a zip to look inside|**Enter** more-space-pictures.zip, and out again"
    "## Get things done"
    "Unpack|Alt+F9|Other pane to Pictures › Space, **Alt+F9** on the zip"
    "No surprises|It asks before replacing anything|Earthrise is there already: pick one"
    "Undo|Ctrl+Z|**Ctrl+Z**: the unpacked pictures are gone again"
    "Find files|Ctrl+F · even the text inside PDFs|**Ctrl+F**: Tranquility, in documents"
    "Search in PDFs|Ctrl+F in the viewer|**F3** on the checklist, **Ctrl+F** Tranquility"
    "Copy and move|F5 · F6|**F5**: the checklist to Documents"
    "Rename many at once|Ctrl+M|Space: **Ctrl+A**, **Ctrl+M**, a new name for all"
    "## Make it yours"
    "Your own commands|Scripts that ask before they run|**Ctrl+Shift+P**, custom commands: add \"To WebP\" (below)"
    "Contact sheet|Alt+Shift+F3 · a dialog, then a PDF|Space: **Ctrl+A**, **Alt+Shift+F3**, answer, **F3** the PDF"
    "Colour schemes|F12|**F12**: a few colour schemes"
    "Duopane|Free and open source  ·  github.com/rymdimperiet/duopane|Done: let the music play out"
)
# The custom command to write on camera, shown in the script.
LIVE_COMMAND='magick {path} -quality {choose:Quality:85|95|70} {stem}.webp'

CARD_BG="#1e1f29" CARD_TITLE="#f8f8f2" CARD_TEXT="#bd93f9"

# card TITLE TEXT FILE: one 1920 × 1080 title card in ~/Cards, in your own UI
# font (or DUOPANE_DEMO_FONT).
card() {
    local font
    font="$(fc-match -f '%{file}' "${DUOPANE_DEMO_FONT:-${CARD_FONT:-sans-serif}}:bold" 2>/dev/null || true)"
    mkdir -p "$H/Cards"
    magick -size 1920x1080 "xc:$CARD_BG" ${font:+-font "$font"} -gravity center \
        -fill "$CARD_TITLE" -pointsize 170 -annotate +0-70 "$1" \
        -fill "$CARD_TEXT" -pointsize 64 -annotate +0+120 "$2" "$H/Cards/$3"
}

# script_and_cards: ~/Script.md and ~/Cards from BEATS.
script_and_cards() {
    local b title text todo n=0 cards=0
    command -v magick >/dev/null && cards=1
    {
        echo "# Duopane: the demo"
        for b in "${BEATS[@]}"; do
            case "$b" in
                "## "*) echo; echo "$b"; echo; continue ;;
            esac
            IFS='|' read -r title text todo <<< "$b"
            if [ -n "$title" ]; then
                printf -- '- [ ] %s · %s\n' "$title" "$todo"
                [ "$cards" = 1 ] && card "$title" "$text" "$(printf '%02d' "$n") $title.png"
                n=$((n + 1))
            else
                printf -- '- [ ] %s\n' "$todo"
            fi
        done
        echo
        echo "## To WebP"
        echo
        echo "Once for each selected file:"
        echo
        echo '```sh'
        echo "$LIVE_COMMAND"
        echo '```'
    } > "$H/Script.md"
}

# ---- music and photos ------------------------------------------------------------

# What's downloaded: the name it gets here | its file on Wikimedia Commons |
# for music, the file's SHA-1 (Commons gives it, so a changed file is noticed).
# Photos are fetched at most about 4K wide (Commons makes those for us).
TRACKS=(
    "01 - Maple Leaf Rag (Joplin's own piano roll, 1916).ogg|Maple leaf rag - played by Scott Joplin 1916 V2.ogg|2387edfaa0a518da93936d97d1929bfcdbbf8ce9"
    "02 - The Entertainer.ogg|The Entertainer - Scott Joplin.ogg|3ef094a5ca004c8e4fb6190992a1d840b6f55ff9"
    "03 - Pine Apple Rag.ogg|Scott Joplin - Pine Apple Rag (1908).ogg|39f6941c67477deb6c18c683cd081b409ef7bf5c"
    "04 - Sugar Cane Rag.ogg|Scott Joplin - Sugar Cane Rag (1908).ogg|b88b27f64a2b4b78619bc82fcfbbf2413ba6e76b"
    "05 - Felicity Rag.ogg|Scott Joplin - Felicity Rag (1911).ogg|aecd5b705864b3a1170841e1b6a0136482ef7809"
    "06 - Wall Street Rag (Zonophone Concert Orchestra, 1910).oga|Wall Street Rag -Scott Joplin, Zonophone Concert Orchestra 1910.oga|e4826a32e255f61dd297b53f3c9477664ffccc47"
    "cover.jpg|Scott Joplin 19072.jpg|"
)
PHOTOS=(
    "Earthrise (Apollo 8).jpg|NASA-Apollo8-Dec24-Earthrise.jpg"
    "The Blue Marble (Apollo 17).jpg|The Earth seen from Apollo 17.jpg"
    "Buzz Aldrin on the Moon (Apollo 11).jpg|Aldrin Apollo 11 original.jpg"
    "Space Shuttle Columbia.jpg|Space Shuttle Columbia launching.jpg"
    "Pillars of Creation (Webb).jpg|Pillars of Creation (NIRCam Image).jpg"
    "Cosmic Cliffs (Webb).jpg|NASA’s Webb Reveals Cosmic Cliffs, Glittering Landscape of Star Birth.jpg"
    "Orion Nebula (Hubble).jpg|Orion Nebula - Hubble 2006 mosaic 18000.jpg"
    "Hubble Ultra Deep Field.jpg|Hubble ultra deep field high rez edit1.jpg"
    "Crab Nebula (Hubble).jpg|Crab Nebula.jpg"
    "Saturn at equinox (Cassini).jpg|Saturn during Equinox.jpg"
    "Jupiter (Hubble).jpg|Jupiter and its shrunken Great Red Spot.jpg"
    "Pluto (New Horizons).jpg|Pluto in True Color - High-Res.jpg"
)
COMMONS="https://commons.wikimedia.org/wiki/Special:FilePath"

# urlencode TEXT: TEXT made safe for a URL, byte by byte.
urlencode() {
    local LC_ALL=C s="$1" out="" c i
    for ((i = 0; i < ${#s}; i++)); do
        c="${s:i:1}"
        case "$c" in
            [a-zA-Z0-9.~_-]) out="$out$c" ;;
            ' ') out="${out}_" ;;
            *) out="$out$(printf '%%%02X' "'$c")" ;;
        esac
    done
    printf '%s' "$out"
}

# fetch DIR NAME COMMONS_FILE [SHA1] [WIDTH]: downloads one file into the cache,
# unless it's there. A file that doesn't check out is thrown away.
fetch() {
    local to="$MEDIA/$1/$2" url="$COMMONS/$(urlencode "$3")"
    [ -s "$to" ] && return 0
    [ -n "${5:-}" ] && url="$url?width=$5"
    mkdir -p "$MEDIA/$1"
    printf '  %s\n' "$2"
    if ! curl -fsSL --retry 2 -A "duopane-demo-script (https://github.com/rymdimperiet/duopane)" -o "$to.part" "$url"; then
        rm -f "$to.part"; return 1
    fi
    if [ -n "${4:-}" ] && [ "$(sha1sum "$to.part" | cut -d' ' -f1)" != "$4" ]; then
        echo "    $2 isn't the file it should be; left out." >&2
        rm -f "$to.part"; return 1
    fi
    mv "$to.part" "$to"
}

have_media() {
    [ -s "$MEDIA/music/${TRACKS[0]%%|*}" ] && [ -s "$MEDIA/photos/${PHOTOS[0]%%|*}" ]
}

if [ "$OFFLINE" = 0 ] && command -v curl >/dev/null && [ ! -f "$MEDIA/complete" ]; then
    echo "Downloading public domain music and photos into $MEDIA …"
    ok=1
    for t in "${TRACKS[@]}"; do
        IFS='|' read -r name src sum <<< "$t"
        fetch music "$name" "$src" "$sum" || ok=0
    done
    for p in "${PHOTOS[@]}"; do
        IFS='|' read -r name src <<< "$p"
        fetch photos "$name" "$src" "" 2400 || ok=0
    done
    {
        echo "# Music and photos in the Duopane demo"
        echo
        echo "All are in the public domain; each one's page on Wikimedia Commons says why."
        echo
        echo "## Music: Scott Joplin"
        echo
        for t in "${TRACKS[@]}"; do IFS='|' read -r name src _ <<< "$t"; echo "- $name: https://commons.wikimedia.org/wiki/File:$(urlencode "$src")"; done
        echo
        echo "## Photos: NASA (and ESA, CSA, STScI for Hubble and Webb)"
        echo
        for p in "${PHOTOS[@]}"; do IFS='|' read -r name src <<< "$p"; echo "- $name: https://commons.wikimedia.org/wiki/File:$(urlencode "$src")"; done
    } > "$MEDIA/CREDITS.md"
    if [ "$ok" = 1 ]; then touch "$MEDIA/complete"; else echo "Some downloads failed; run the script again to try those again." >&2; fi
fi

if [ ! -f "$DEMO/.duopane-demo" ]; then
    echo "Building the demo folder in $DEMO …"
    mkdir -p "$H"
    touch "$DEMO/.duopane-demo"

    # ---- Projects ------------------------------------------------------------
    file "Projects/aurora/Cargo.toml" 0 3 '[package]
name = "aurora"
version = "0.4.1"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
toml = "0.8"'
    file "Projects/aurora/README.md" 0 3 '# Aurora

A tiny static-site generator: Markdown in, HTML out.

## Usage

```sh
aurora build ./site
aurora serve --port 8080
```

## Features

- Fast incremental builds
- Templates with partials
- RSS and sitemap out of the box'
    file "Projects/aurora/src/main.rs" 0 1 'use std::path::PathBuf;

mod build;
mod serve;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("build") => build::run(&PathBuf::from(args.get(1).map_or(".", |s| s))),
        Some("serve") => serve::run(8080),
        _ => eprintln!("usage: aurora build <dir> | serve"),
    }
}'
    file "Projects/aurora/src/build.rs" 4200 1
    file "Projects/aurora/src/serve.rs" 2600 2
    file "Projects/aurora/src/templates.rs" 7900 5
    file "Projects/aurora/tests/build.rs" 3100 6
    file "Projects/aurora/.gitignore" 0 30 '/target'
    file "Projects/aurora/LICENSE" 1070 30
    file "Projects/aurora/Cargo.lock" 18400 3
    file "Projects/website/index.html" 6100 12
    file "Projects/website/about.html" 4300 12
    file "Projects/website/css/style.css" 9800 9
    file "Projects/website/js/menu.js" 1500 20
    picture "Projects/website/img/hero.jpg" 1600 900 12
    picture "Projects/website/img/logo.png" 256 256 40
    file "Projects/scripts/backup.sh" 0 45 '#!/bin/sh
# Nightly backup of ~/Documents to the NAS
rsync -a --delete ~/Documents/ nas:/backup/documents/'
    file "Projects/scripts/resize-photos.py" 2400 60
    file "Projects/scripts/rename-episodes.sh" 900 75
    file "Projects/game-jam-2026/design.md" 0 18 '# Lanternfall: design notes

Theme: "Light in the dark". You play a lantern keeper walking a mountain path
at night. Every lantern you light pushes the fog back a little.

- 2D, top-down, pixel art (16x16 tiles)
- 5 levels, ~15 minutes in all
- Music: slow synth pads'
    file "Projects/game-jam-2026/lanternfall.godot" 3200 17
    picture "Projects/game-jam-2026/art/tileset.png" 512 512 17
    picture "Projects/game-jam-2026/art/player.png" 128 128 16

    # ---- Documents -----------------------------------------------------------
    file "Documents/Budget 2026.ods" 48300 4
    file "Documents/Taxes/2025 tax return.pdf" 412000 160
    file "Documents/Taxes/receipts-2025.zip" 2310000 158
    file "Documents/Taxes/2024 tax return.pdf" 398000 520
    file "Documents/Work/Q4 planning.odt" 31200 8
    file "Documents/Work/Quarterly report.pdf" 1840000 9
    file "Documents/Work/Team offsite agenda.md" 0 11 '# Team offsite: agenda

**Day 1**
- 09:00 Coffee and catch-up
- 10:00 Where we are: roadmap review
- 13:00 Lunch by the lake
- 14:30 Workshops: onboarding, release process

**Day 2**
- 09:30 Hack morning
- 12:00 Demos and wrap-up'
    file "Documents/Recipes/Cardamom buns.md" 0 25 '# Cardamom buns

Dough: 500 g flour, 75 g sugar, 25 g yeast, 300 ml milk, 100 g butter,
1 tbsp ground cardamom.

Filling: 100 g butter, 75 g sugar, 1 tbsp cardamom.

Knead, rest 45 min, roll out, fill, twist, rest 30 min, bake 8 min at 225 °C.'
    file "Documents/Recipes/Lentil soup.md" 1100 70
    file "Documents/Recipes/Sourdough starter.md" 2300 120
    file "Documents/Manuals/Dishwasher SN65.pdf" 3400000 400
    file "Documents/Manuals/Router setup guide.pdf" 1250000 300
    file "Documents/notes.txt" 0 0.1 'Call the plumber about the kitchen tap
Renew passport before March
Book train tickets for the 14th
Return library books'
    file "Documents/Letter to the housing association.odt" 18700 33

    # ---- Pictures --------------------------------------------------------------
    for i in $(seq 1 12); do
        picture "Pictures/Holiday 2026/IMG_$((4410 + i)).jpg" 1200 800 $((95 - i))
    done
    for i in 1 2 3 4 5; do
        picture "Pictures/Wallpapers/wallpaper-0$i.jpg" 1920 1080 $((200 + i * 9))
    done
    picture "Pictures/Screenshots/Screenshot_20261102_142233.png" 1280 800 17
    picture "Pictures/Screenshots/Screenshot_20261110_091504.png" 1280 800 9
    picture "Pictures/avatar.png" 400 400 300

    # ---- Music and space pictures --------------------------------------------------
    if have_media; then
        album="Music/Scott Joplin/Ragtime"
        mkdir -p "$H/$album"
        for t in "${TRACKS[@]}"; do
            name="${t%%|*}"
            [ -f "$MEDIA/music/$name" ] && cp "$MEDIA/music/$name" "$H/$album/" && stamp "$album/$name" 700
        done
        # Most pictures for the slideshow; the rest wait in a zip in Downloads
        # with a smaller Earthrise, so unpacking them here asks what to do.
        mkdir -p "$H/Pictures/Space" "$H/Downloads/.zip/more-space-pictures"
        n=0
        for p in "${PHOTOS[@]}"; do
            name="${p%%|*}"
            [ -f "$MEDIA/photos/$name" ] || continue
            if [ $n -lt 8 ]; then
                cp "$MEDIA/photos/$name" "$H/Pictures/Space/"
                stamp "Pictures/Space/$name" $((40 + n))
            else
                cp "$MEDIA/photos/$name" "$H/Downloads/.zip/more-space-pictures/"
            fi
            n=$((n + 1))
        done
        e="Earthrise (Apollo 8).jpg"
        [ -f "$MEDIA/photos/$e" ] && command -v magick >/dev/null &&
            magick "$MEDIA/photos/$e" -resize 1200x1200 -quality 85 "$H/Downloads/.zip/more-space-pictures/$e"
        touch -d "@$(( $(date +%s) - 86400 ))" "$H/Downloads/.zip/more-space-pictures/"*
        (cd "$H/Downloads/.zip" && zip -qr ../more-space-pictures.zip more-space-pictures)
        rm -rf "$H/Downloads/.zip"
        stamp "Downloads/more-space-pictures.zip" 0.2
        cp "$MEDIA/CREDITS.md" "$H/Documents/Credits for the music and photos.md"
        stamp "Documents/Credits for the music and photos.md" 30
    else
        # Stand-ins, sizes only: these don't play.
        track=1
        for t in "Night Train" "Glass Harbour" "Paper Satellites" "Slow Weather" "Afterglow" "Northbound"; do
            file "Music/The Lanterns/Low Tide (2024)/0$track - $t.flac" $(( 24000000 + track * 3100000 )) 600
            track=$((track + 1))
        done
        picture "Music/The Lanterns/Low Tide (2024)/cover.jpg" 600 600 600
        track=1
        for t in "Static Bloom" "Copper Sky" "Undertow" "Small Hours"; do
            file "Music/Mira Vale/Undertow EP/0$track - $t.mp3" $(( 7200000 + track * 900000 )) 240
            track=$((track + 1))
        done
    fi
    file "Music/Playlists/Running.m3u" 640 50
    file "Music/Playlists/Focus.m3u" 980 12

    # ---- Videos (sizes only) ---------------------------------------------------
    file "Videos/Holiday 2026/Boat trip.mp4" 412000000 88
    file "Videos/Holiday 2026/Sunset timelapse.mp4" 96000000 86
    file "Videos/Talks/Writing a file manager in Rust.mkv" 1320000000 40
    file "Videos/Screen recording 2026-11-10.webm" 38500000 9

    # ---- Downloads ---------------------------------------------------------------
    file "Downloads/ubuntu-26.04-desktop-amd64.iso" 6200000000 21
    file "Downloads/firmware-update-v2.3.bin" 16800000 50
    file "Downloads/Invoice INV-0042.pdf" 84000 2
    file "Downloads/Invoice INV-0043.pdf" 86500 0.3
    file "Downloads/concert-tickets.pdf" 212000 14
    file "Downloads/font-specimen.ttf" 312000 35
    picture "Downloads/IMG_20261117_183012.jpg" 1600 1200 2
    picture "Downloads/diagram.png" 1000 700 6
    # Real archives, so they can be browsed like folders (Enter) and unpacked (Alt+F9).
    (cd "$H/Projects" && zip -qr "$H/Downloads/website-backup.zip" website)
    stamp "Downloads/website-backup.zip" 3
    tar -czf "$H/Downloads/aurora-0.4.1.tar.gz" -C "$H/Projects" aurora
    stamp "Downloads/aurora-0.4.1.tar.gz" 1
    # A PDF with real text: something for Find files (with "Find text in
    # documents") and Ctrl+F in the viewer. Try "Tranquility".
    textpdf "Downloads/Lunar landing checklist.pdf" 5 "Lunar landing checklist" \
        "Notes for the evening talk at the astronomy club." \
        "" \
        "1. Undocking: the lunar module leaves the command module in lunar orbit." \
        "2. Descent orbit insertion, on the far side of the Moon." \
        "3. Powered descent: about twelve minutes from orbit to the surface." \
        "4. Program alarms 1202 and 1201: the computer is overloaded, but carries on." \
        "5. Landing in the Sea of Tranquility, with little fuel left." \
        "6. First words from the surface: \"Tranquility Base here. The Eagle has landed.\"" \
        "" \
        "Bring: the Earthrise print, the projector, and the slides about the Hubble" \
        "and Webb telescopes for the second half."

    # ---- Desktop and the top level -------------------------------------------------
    file "Desktop/todo.md" 0 0.05 '# This week

- [x] Fix the leaking tap
- [ ] Send the quarterly report
- [ ] Pick up the bike from the shop
- [ ] Practise the talk once more'
    file "Desktop/Meeting notes 2026-11-18.txt" 1800 1
    mkdir -p "$H/Public" "$H/Templates"
    file ".bashrc" 3800 200
    file ".config/aurora/config.toml" 300 30
    file ".local/share/recently-used.xbel" 9100 0.2
    # Each folder dated by its newest file, deepest first, like a real disk.
    find "$H" -depth -mindepth 1 -type d -print0 | while IFS= read -r -d '' d; do
        newest="$(ls -At "$d" | head -n 1)"
        [ -n "$newest" ] && touch -r "$d/$newest" "$d"
    done
    stamp "Public" 300
    stamp "Templates" 300

    # Your colour scheme and fonts, for the demo's settings and the title cards.
    look='{}'
    mine="${XDG_CONFIG_HOME:-$HOME/.config}/duopane/settings.json"
    if command -v jq >/dev/null && [ -f "$mine" ]; then
        look="$(jq -c '{color_scheme, ui_font, mono_font, ui_font_weight, mono_font_weight} | with_entries(select(.value != null))' "$mine" 2>/dev/null || echo '{}')"
    fi
    CARD_FONT="$(printf '%s' "$look" | jq -r '.ui_font // empty' 2>/dev/null || true)"

    # ---- The script and title cards ----------------------------------------------------
    script_and_cards

    # ---- Settings ----------------------------------------------------------------------
    # A larger font for small screens, nothing that pops up, nothing that
    # reaches outside the demo, and a custom command that asks questions.
    # The colour scheme and fonts are taken from your own settings.
    mkdir -p "$H/.config/duopane/commands"
    cat > "$H/.config/duopane/commands/Contact sheet.sh" <<'COMMAND'
# Duopane command: Contact sheet
# Keys: Alt+Shift+F3
#
# A contact sheet of the selected pictures, saved here as a PDF.
name={text:File name:contact sheet}
cols={choose:Columns:4|3|5|6}
[ -n "$name" ] || name="contact sheet"
to=$name.pdf; k=2
while [ -e "$to" ]; do to="$name ($k).pdf"; k=$((k+1)); done
magick montage -label "%t" {selected} -auto-orient -geometry 560x420+16+16 -tile ${cols}x \
  -pointsize 28 -background white png:- |
  magick - -resize "2400x3400>" -gravity north -background white -extent 2480x3508 \
  -units PixelsPerInch -density 300 "$to"
COMMAND
    if command -v jq >/dev/null; then
        jq -n --argjson look "$look" '{
            font_size: 20, slideshow_secs: 4, play_mode: "inorder", tooltips: true,
            check_for_updates: false, zoxide_in_go_to: false, zoxide_add_visits: false
        } + $look' > "$H/.config/duopane/settings.json"
    else
        printf '%s\n' '{"font_size": 20, "slideshow_secs": 4, "check_for_updates": false, "zoxide_in_go_to": false, "zoxide_add_visits": false}' > "$H/.config/duopane/settings.json"
    fi
    echo "Done."
fi

# Duopane looks for your fonts under HOME; link them into the demo home.
mkdir -p "$H/.local/share"
[ -d "$HOME/.local/share/fonts" ] && [ ! -e "$H/.local/share/fonts" ] && ln -s "$HOME/.local/share/fonts" "$H/.local/share/fonts"
[ -d "$HOME/.fonts" ] && [ ! -e "$H/.fonts" ] && ln -s "$HOME/.fonts" "$H/.fonts"

[ "$LAUNCH" = 1 ] || { echo "Demo folder: $H"; exit 0; }

BIN="$REPO/target/release/duopane"
if [ ! -x "$BIN" ]; then
    echo "Building Duopane first …"
    (cd "$REPO" && cargo build --release)
fi
echo "Starting Duopane in $H (its settings are kept in $H/.config)."
HOME="$H" XDG_CONFIG_HOME="$H/.config" XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" \
    exec "$BIN" "$H" "$H/Downloads"
