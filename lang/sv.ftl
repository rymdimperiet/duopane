# Duopanes texter på svenska. Det som saknas här visas på engelska (en.ftl).
#
# Varje rad är `nyckel = text`. Det inom { $klamrar } fyller Duopane i; behåll
# de namnen som de är. Mer om formatet: https://projectfluent.org/fluent/guide/

## Antal, används på många ställen

count-items = { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
count-files = { $count ->
    [one] 1 fil
   *[other] { $count } filer
}
count-folders = { $count ->
    [one] 1 mapp
   *[other] { $count } mappar
}

## Högen (Ctrl+↓ / Ctrl+G), under panelerna

stack-title = Högen
stack-items = { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
stack-counting = räknar…
stack-free = { $size } ledigt
stack-wont-fit = får inte plats: { $size } ledigt
stack-hint-focused = Ctrl+←/→ kopiera   +Shift flytta   Del ta bort   Tab tillbaka
stack-hint = Ctrl+↓ lägg till   Ctrl+Tab gå hit
stack-clear = Töm
stack-clear-tip = Töm högen (Ctrl+Shift+G; filerna ligger kvar där de är)
stack-not-found = finns inte
on-the-stack = På stacken
stack-take-off-tip = Ta bort från högen (filen ligger kvar där den är)
stack-name-taken = ⚠ { $folder } har redan "{ $name }"
stack-already-there = ✓ Ligger redan i { $folder }
stack-row-tip = Dubbelklicka för att öppna, högerklicka för mer. Ctrl+←/→ kopierar till den panelen.
# Högerklicksmenyn, där panelerna heter "panelen"
stack-menu-copy = Kopiera till panelen…
stack-menu-move = Flytta till panelen…
stack-menu-copy-in-place = Kopiera bredvid som…

## Panelernas namn, som i "→ ~/Musik (vänster panel)"

pane-left = vänster panel
pane-right = höger panel
pane-top = övre panelen
pane-bottom = nedre panelen

## Dialogrutor

ok = OK
cancel = Avbryt
close = Stäng
input-hint = Enter OK   Esc avbryt
confirm-hint = ←/→ välj   Enter ta   Esc avbryt
batch-title =
    Byt namn på { $count ->
        [one] 1 objekt
       *[other] { $count } objekt
    }
batch-name = Namn
batch-extension = Filändelse
batch-find = Sök
batch-replace = ersätt med
batch-regex = Reguljärt uttryck
batch-case = Versaler
batch-counter = Räknare [C]
batch-start = start
batch-step = steg
batch-digits = siffror
batch-patterns = [N] namn   [N2-5] tecken 2-5   [E] filändelse   [C] räknare   [P] mapp   [Y][M][D][h][m][s] datum och tid
batch-old-name = Gammalt namn
batch-new-name = Nytt namn
batch-rename = Byt namn
batch-hint = Enter byt namn   Esc avbryt   Ctrl+Z efteråt ångrar
batch-to-editor = Redigera namnen i din editor  Ctrl+E
batch-to-editor-tip = Lägger namnen i en textfil, ett per rad, och öppnar den i din editor (den F4 använder). Rad 1 är första filen, rad 2 den andra, så behåll ordningen. Varje gång du sparar ändras listan nedan efter den; byt sedan namn här.
batch-back-to-rules = Använd reglerna i stället
batch-from-editor = Från { $file }: varje sparning där uppdaterar listan
batch-editor-lines = Filen har { $lines } rader för { $files } filer: ett namn per rad, i samma ordning
batch-editor-line-break = Ett namn har en radbrytning, så namnen kan inte stå ett per rad
batch-editor-failed = Kunde inte skapa filen till din editor: { $error }
pack-title = Packa { $what }
pack-archive = Arkiv:
pack-format = Format
pack-compression = Komprimering
pack-fast = Snabb
pack-normal = Normal
pack-best = Bäst
pack-separate = Ett arkiv per objekt
pack-delete-after = Radera originalen efteråt
pack-exists = Ersätter det befintliga arkivet.
pack-button = Packa
pack-hint = Enter packa   Esc avbryt
unpack-title = Packa upp { $what }
unpack-to = Packa upp till:
unpack-into-folder = En mapp per arkiv
unpack-replaces = Filer med samma namn ersätts.
unpack-button = Packa upp
look-title = Inställningar
look-scheme = Färgschema
look-save-scheme = Spara som färgschema
look-save-scheme-tip = Sparar de här färgerna (schemat, med dina ändringar) som en egen schemafil, att behålla, dela eller redigera
look-schemes-folder = Mapp för scheman
look-schemes-folder-tip = Öppnar mappen för dina egna schemafiler: { $path }
scheme-saved = Sparat som { $file }
scheme-save-failed = Kunde inte spara schemat: { $error }
scheme-no-folder = det finns ingen mapp för inställningar
scheme-mine = { $name } (mitt)
scheme-broken = Kunde inte läsa { $file }: { $error }
scheme-not-object = det är inget färgschema (filerna i Duopanes themes-mapp visar hur ett ser ut)
scheme-bad-colour = "{ $key }" ska vara en färg som "#ff8800", inte { $value }
scheme-bad-light = "light" ska vara true eller false, inte { $value }
scheme-bad-name = "name" ska vara text, inte { $value }
scheme-unknown-key = "{ $key }" är ingen färg som Duopane känner till
scheme-missing = "{ $key }" saknas
look-accent = Accentfärg
look-cursor = Markörrad
look-ui-font = Typsnitt
look-mono-font = Typsnitt med fast bredd
look-text-size = Textstorlek
look-rows = Rader
look-striped = Randiga rader
look-cursor-frame = Ram runt markerade filer under markören
look-tooltips = Inforutor
look-tooltips-show = Visa när musen vilar på något
look-contrast = Radkontrast
look-default = Standard
look-files = Filer
look-color-kinds = Färga filer efter sort
look-folder = Mapp
look-links = Länkar
look-add-type = + Lägg till filtyp
look-type-hint = Filändelser, t.ex. blend fbx
look-type-remove = Ta bort
look-bottom-bar = Nedre raden
look-key-bar = Funktionstangentraden
look-panes = Paneler
look-stacked = Ovanför varandra
look-stack = Högen
look-keep-stack = Behåll den efter omstart
look-folders = Mappar
look-dotdot = Visa ".." överst
look-language = Språk
look-sort-names = Sortera namn
look-system-default = Systemets standard
git-changed = Ändrad sedan senaste commit (git)
git-new = Ny: git håller inte reda på den än
git-conflict = Konflikt: git kunde inte slå ihop den
git-inside = Något här inne har ändrats sedan senaste commit (git)
git-ignored = Ignoreras av git (.gitignore)
git-branch-tip = Git-grenen du är på
look-git = Git
look-git-marks = Märk ändrade och nya filer i git-förråd
look-git-marks-tip = M: ändrad sedan senaste commit · N: ny, git håller inte reda på den än · en prick: något här inne har ändrats. Filer som git ignorerar är nedtonade, och sökvägsraden visar grenen.
look-zoxide-go-to = Gå till visar mapparna som zoxide känner till
look-zoxide-go-to-tip = Mappar du varit i i en terminal (med z eller cd) dyker upp i Gå till (Ctrl+P), rankade efter hur mycket du använder dem. Kräver zoxide.
look-zoxide-add = Lägg till mappar som öppnas här i zoxide
look-zoxide-add-tip = Så att z i en terminal vet var du varit i Duopane också. Det skriver i zoxides egen lista, så det är av tills du slår på det.
extra-git = Märken för ändrade och nya filer i git-förråd
extra-zoxide = Gå till: mappar från terminalen
extras-heading = Extra program
extras-intro = Duopane använder de här när de är installerade.
extras-installed = Installerat
extras-missing = Saknas
extras-checking = Kollar…
extras-packages = Paketnamn (README)
extra-ffmpeg = Video, fler musikformat, taggar
extra-poppler = PDF-sidor, PDF-text i sökningar
extra-plocate = Hitta filer: Överallt
extra-sshfs = SFTP-servrar i enhetsmenyn
extra-smb = Windows-delningar i enhetsmenyn
props-chmod-failed = Kunde inte ändra behörigheterna: { $error }
conflict-overwrite = Skriv över
conflict-skip = Hoppa över
conflict-rename = Byt namn…
conflict-overwrite-all = Skriv över alla
conflict-skip-all = Hoppa över alla
conflict-compare = Jämför innehållet
conflict-overwrite-older = Skriv över alla äldre
conflict-other = Annat
conflict-overwrite-smaller = Skriv över alla mindre
conflict-overwrite-larger = Skriv över alla större
conflict-rename-new = Byt namn på alla nya
conflict-rename-existing = Byt namn på alla befintliga
conflict-smaller-tip = Ersätt bara befintliga filer som är mindre än de nya
conflict-larger-tip = Ersätt bara befintliga filer som är större än de nya
conflict-rename-new-tip = Ge varje ny fil ett ledigt namn ("namn copy.ext")
conflict-rename-existing-tip = Byt namn på varje befintlig fil ("namn copy.ext") och lägg den nya på dess plats
conflict-folder-exists = Mappen finns redan
conflict-file-exists = Filen finns redan
conflict-overwrite-side = Skriv över:
conflict-with-side = Med:
conflict-comparing = Jämför…
conflict-hint = Pilarna väljer   Enter ta   Esc avbryt jobbet
compare-identical = Samma innehåll.
compare-size = Olika storlek.
compare-differ-at = Olika från byte { $byte }.
compare-failed = Kunde inte jämföra: { $error }
conflict-rename-title = Byt namn på den nya filen
conflict-rename-text = "{ $name }" finns redan. Namn på den nya:
name-no-slash = Namn kan inte innehålla "/"
back = Tillbaka
conflict-folder = Mapp
conflict-bytes = { $bytes } byte
unknown-date = okänt datum
palette-apps = Skriv för att hitta ett program…
palette-f2-hint = F2: byt tangent för kommandot som är valt
palette-press-key = Tryck den nya tangenten…
palette-capture-hint = Tryck den nya tangenten. Del: ingen tangent. Backsteg: standard. Esc: låt den vara.
keys-now = { $command }: { $keys }
keys-none = ingen tangent
key-taken-from = { $key } togs från "{ $command }"
palette-commands = Skriv för att hitta ett kommando…
palette-go-to = Mappnamn eller sökväg (Tab fyller i)
palette-no-matches = Inga träffar
kind-pictures = Bilder
kind-video = Video
kind-music = Musik
kind-documents = Dokument
kind-archives = Arkiv
kind-code = Kod
kind-programs = Program
kind-temporary = Tillfälliga
welcome-title = Välkommen till Duopane
welcome-intro = En filhanterare med två fönster där tangentbordet gör det mesta. Tangenter att börja med:
welcome-panes = Skifta mellan panelerna
welcome-open = Öppna en mapp eller fil, gå upp en mapp
welcome-select = Markera filer (eller klicka med Ctrl eller Skift)
welcome-copy = Kopiera, flytta till den andra panelen
welcome-go-to = Gå till en mapp du har varit i, med några bokstäver ur namnet
welcome-find = Hitta filer, och text inuti dem
welcome-stack = Högen: samla filer härifrån och därifrån, och kopiera alla på en gång
welcome-palette = Alla kommandon, efter namn
welcome-help = Alla tangenter
welcome-more = Skriv ett namn för att hoppa dit. Högerklicka för mer. Raden längst ner visar vad F-tangenterna gör, även med Ctrl, Skift eller Alt nedtryckt.
welcome-again = För att se det här igen: Ctrl+Shift+P, skriv sedan Välkommen.
welcome-start = Börja
welcome-appearance = Färger och typsnitt…
about-title = Om Duopane
about-version = Version { $version }
about-newer = Version { $version } har kommit
about-tagline = En filhanterare med två paneler, gjord för tangentbordet
about-commit = Commit { $commit }, byggd { $date }
about-build = { $profile }-bygge för { $target }
about-source = Källkoden på GitHub
about-coded-with = Kodad med Opus 5.5 Medium
about-shoulders = Står på de blå axlarna av John Sochas Norton Commander (1986).
about-licence = MIT-licens
font-built-in = Inbyggt
font-filter = Filtrera…

## Vad kommandona säger (statusraden, frågor)

doing-batch-rename = Namnbyte i grupp
doing-flat-view = Platt vy
doing-copy-in-place = Kopiering på plats
doing-deleting = Radering
doing-making-file = Att skapa en fil
doing-making-folder = Att skapa en mapp
doing-packing = Packning
doing-pasting = Inklistring
doing-properties = Egenskaper
doing-stacking = Att lägga filer på högen
doing-renaming = Namnbyte
doing-checksum = Kontrollsumma
doing-unpacking-nested = Att packa upp ett arkiv i ett arkiv
refuse-archive = { $what } går inte inuti ett arkiv (F5 kopierar ut filer)
refuse-results = { $what } går inte i sökresultat (Backsteg går tillbaka)
couldnt-open = Kunde inte öppna { $name }: { $error }
stack-gone = Den finns inte längre (Del tar bort den från högen)
stack-menu-reveal = Visa den i panelen
stack-menu-take-off = Ta bort från högen
open-with-no-apps = Hittade inga installerade program
open-with-default = Standardprogram
open-with-suggested = Förslag
open-with-hint = Öppna { $what } med (skriv för att hitta ett program)
no-terminal = Hittade ingen terminal (ange "terminal" i inställningsfilen)
couldnt-start = Kunde inte starta { $name }: { $error }
couldnt-unpack-it = Kunde inte packa upp den: { $error }
drive-busy = Upptagen med förra enheten
mounting = Monterar { $name }…
sftp-title = Anslut till SFTP
sftp-hint = användare@värd:/mapp, en Host från ~/.ssh/config, eller sftp://värd:port/mapp
unmounting = Avmonterar { $name }…
connecting = Ansluter till { $name }…
unmounted = Avmonterade { $name }
sftp-password = Lösenord för { $name }
sftp-password-hint = Ingen ssh-nyckel fungerade. Lösenordet sparas inte.
that-pane-in-archive = Kan inte kopiera in i ett arkiv än
other-pane-in-archive = Kan inte kopiera in i ett arkiv än
archive-folder-enter = Mapp i arkivet (Enter öppnar den)
nothing-to-pack = Inget att packa här
couldnt-create = Kunde inte skapa { $name }: { $error }
unpack-what = Markera en .zip-, .tar-, .tar.gz- eller .tgz-fil
nothing-to-rename = Inget att byta namn på här
batch-no-change = Inget skulle ändras
batch-some-failed = Bytte namn på { $done }, { $failed } misslyckades
batch-failed-title = Några namnbyten misslyckades
batch-renamed =
    { $count ->
        [one] Bytte namn på 1 objekt
       *[other] Bytte namn på { $count } objekt
    }
rename-kept-as = { $old } → { $new }: { $error }. Den heter { $tmp } så länge
mask-select = Markera med mönster
mask-deselect = Avmarkera med mönster
mask-hint = *.jpg;*.png   *.txt | readme*   avsluta med / för mappar
mask-recent = Senaste: { $masks }
mask-no-match = Inget passar "{ $mask }" (avsluta med / för mappar)
clipboard-archive = Filer från ett arkiv kan inte läggas i urklipp än (F5 kopierar ut dem)
nothing-to-paste = Inga filer i urklipp
clipboard-gone = Filerna i urklipp finns inte längre
not-bookmarked = Den här mappen är inget bokmärke
bookmark-added = { $folder } är nu ett bokmärke (Ctrl+B igen tar bort det)
bookmark-removed = Tog bort bokmärket för { $folder }
nothing-to-copy = Inget att kopiera här
move-out-of-archive = Kan inte flytta ut ur ett arkiv (F5 kopierar)
extract-to = Kopiera { $what } ut ur arkivet till:
hint-folder = Mapp
move-to = Flytta { $what } till:
copy-to = Kopiera { $what } till:
link-to = Skapa en länk till { $what } i:
nothing-to-link = Inget att länka till
no-links-in-archive = Länkar kan inte gå in i eller ut ur ett arkiv
couldnt-link = Kunde inte skapa länken "{ $name }": { $error }
links-made =
    { $count ->
        [one] Skapade en länk
       *[other] Skapade { $count } länkar
    }
hint-folder-or-name = Mapp (eller ett nytt namn)
into-archive = Kan inte kopiera in i ett arkiv än
nothing-to-drag = Inget att dra här
drag-needs-helper = Att dra ut kräver ripdrag eller dragon-drop
rename-to = Byt namn på "{ $name }" till:
hint-new-name = Nytt namn
new-folder = Ny mapp
new-folder-hint = Namn (a/b/c skapar mappar i mappar)
new-file = Ny fil
new-file-hint = Filnamn
folder-enter = Det är en mapp (Enter öppnar den)
edit-temp-copy = Redigerar en tillfällig kopia. Ändringarna hamnar inte i arkivet.
couldnt-open-editor = Kunde inte öppna en textredigerare: { $error }
delete-title = Radera för gott
delete-question = Radera { $what } för gott? Det går inte att ångra.
delete-button = Radera
trash-title = Flytta till papperskorgen
trash-question = Flytta { $what } till papperskorgen?
couldnt-open-terminal = Kunde inte öppna en terminal: { $error }
help-move = Upp, Ned, PgUp, PgDn, Home, End: flytta (Shift markerar)
help-select = Mellanslag, Insert: markera
help-numpad = Numeriskt + - *: markera med mönster, avmarkera med mönster, invertera
help-mouse-buttons = Musens bakåt/framåt: upp/ned i mappträdet
help-type = Bokstäver: hoppa till ett namn
help-escape = Esc: ta bort markeringen
help-click = Ctrl+klick, Shift+klick: markera. Högerklick: meny
help-settings-file = Inställningsfil: { $path }
help-title = Kortkommandon
custom-failed = "{ $name }" misslyckades: { $error }
custom-running = Kör "{ $name }"…
custom-done = "{ $name }" är klart
custom-some-failed = "{ $name }" misslyckades för { $failed } av { $runs } filer: { $error }
custom-exit-code = det slutade med kod { $code }
custom-stopped = det stoppades
custom-nothing-picked = "{ $name }" körs en gång för varje markerad fil: markera några först
custom-still-running = "{ $name }" körs fortfarande
custom-press-enter = Klart. Tryck Enter för att stänga.
custom-copy-output = Kopiera
custom-ask-for = För { $what }
custom-ask-run = Kör
custom-ask-more = (och { $count } till likadana)
couldnt-create-folder = Kunde inte skapa mappen: { $error }
couldnt-create-file = Kunde inte skapa filen: { $error }
already-exists = "{ $name }" finns redan
couldnt-rename = Kunde inte byta namn: { $error }
no-such-folder = Mappen finns inte: { $path }
already-there = Den ligger redan där
couldnt-make-temp = kunde inte skapa en tillfällig mapp: { $error }
stack-empty = Högen är tom (Ctrl+↓ lägger till filer)
that-pane-results = Den panelen visar sökresultat
stack-already-in-folder = Den ligger redan i den mappen
stack-already-empty = Högen är redan tom
stack-clear-title = Töm högen
stack-clear-question =
    Ta bort { $count ->
        [one] 1 objekt
       *[other] { $count } objekt
    } från högen? Filerna rörs inte.
stack-clear-copying = Kopiering som redan har börjat fortsätter.
compare-same = Mapparna stämmer överens
copy-as = Kopiera "{ $name }" som:
copy-as-hint = Nytt namn
nothing-to-redo = Inget att göra om
redone = Gjort om: { $what }
undo-wait = Vänta lite: förra ångringen pågår fortfarande
nothing-to-undo = Inget att ångra
undone = Ångrat: { $what }
undo-left-title = Några saker lämnades som de var
undo-gone = { $path } finns inte längre
undo-taken = { $path }: något annat har det namnet nu
undo-changed = { $path } har ändrats sedan dess och ligger kvar
undo-what-rename = Bytte namn på { $name }
undo-what-new-folder = Ny mapp { $name }
undo-what-new-file = Ny fil { $name }
checksum-not-folders = Kontrollsummor är till för filer
calculating-checksum = Räknar ut kontrollsumman…
couldnt-read-trash = Kunde inte läsa papperskorgen: { $error }
restore-gone = { $path }: finns inte längre i papperskorgen
restore-taken = { $path }: namnet är upptaget nu
restore-unsupported = Kan inte återställa från papperskorgen på det här systemet än

## Jobb i bakgrunden: vad de gör, och vad de gjorde

job-copying = Kopierar { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-copied = Kopierade { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-moving = Flyttar { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-moved = Flyttade { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-deleting = Raderar { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-deleted = Raderade { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-trashing = Flyttar { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
} till papperskorgen
job-trashed = Flyttade { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
} till papperskorgen
job-packing = Packar { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
} i { $archive }
job-packed = Packade { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
} i { $archive }
job-extracting = Packar ut { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-extracted = Packade ut { $count ->
    [one] 1 objekt
   *[other] { $count } objekt
}
job-unpacking = Packar upp { $count ->
    [one] 1 arkiv
   *[other] { $count } arkiv
}
job-unpacked = Packade upp { $count ->
    [one] 1 arkiv
   *[other] { $count } arkiv
}
# "Kopierar 3 objekt, 1,2 MB av 4 MB"
job-progress = { $job }, { $done } av { $total }

## Meddelanden från huvudfönstret

window-title-lister = { $name } - Visaren - Duopane
unknown-keys = Okända nycklar i inställningarna: { $keys }
connection-dead = { $name } slutade svara, så panelen gick hem. Del i enhetsmenyn (Alt+F1) kopplar från.
couldnt-save-settings = Kunde inte spara inställningarna: { $error }
cancelled = Avbrutet
job-with-problems =
    { $job }, med { $count ->
        [one] 1 problem
       *[other] { $count } problem
    }
job-problems-title = Några objekt misslyckades
clipboard-empty = Inga filer i urklipp
quick-no-match = Inget namn passar "{ $text }"

## Problem vid kopiering, flytt och radering (visas efter "namn: ")

job-err-rename-existing = kunde inte byta namn på den befintliga filen: { $error }
job-err-same-file = källan och målet är samma fil
job-err-into-itself = kan inte lägga en mapp i sig själv
job-err-original-stays = kopierad, men originalet kunde inte tas bort: { $error }

## Kommandon: namnen i kommandopaletten (Ctrl+Shift+P) och hjälpen (F1)

cmd-open = Öppna
cmd-open-external = Öppna med systemets program
cmd-row-menu = Snabbmeny
cmd-open-with = Öppna med…
cmd-go-up = Mappen ovanför
cmd-enter-folder = Gå in i mappen
cmd-switch-pane = Byt panel
cmd-go-to = Gå till mapp…
cmd-command-palette = Kommandopalett…
cmd-copy = Kopiera till den andra panelen…
cmd-move = Flytta till den andra panelen…
cmd-rename = Byt namn…
cmd-pack = Packa…
cmd-unpack = Packa upp…
cmd-new-folder = Ny mapp…
cmd-search = Sök filer…
cmd-quick-view = Snabbvy
cmd-new-file = Ny fil…
cmd-view = Visa fil
cmd-edit = Redigera fil
cmd-delete = Flytta till papperskorgen
cmd-delete-permanently = Radera för gott
cmd-toggle-key-bar = Funktionstangentraden av/på
cmd-toggle-stacked = Panelerna bredvid / ovanför varandra
cmd-reset-layout = Återställ panel- och kolumnstorlekar
cmd-filter = Filtrera namn
cmd-compare = Jämför mappar
cmd-select-type = Markera samma sort
cmd-unselect-type = Avmarkera samma sort
cmd-copy-in-place = Kopiera hit som…
cmd-make-link = Skapa länk…
cmd-make-default-file-manager = Använd Duopane som standardfilhanterare
cmd-stop-default-file-manager = Sluta använda Duopane som standardfilhanterare
default-fm-now = Duopane är nu standardfilhanterare, även för "Visa i mapp" i andra program
default-fm-stopped = Duopane är inte längre standardfilhanterare
default-fm-not-installed = Duopane finns inte i programmenyn än: kör install.sh (eller lägg till AppImage-filen i menyn) först
default-fm-failed = Kunde inte byta standardfilhanterare (är xdg-utils installerat?)
default-fm-linux-only = Bara på Linux än så länge
crash-title = Duopane stängdes oväntat förra gången
crash-text = Vad som hände står i { $path }. Ledsen för det! Om du rapporterar det på github.com/rymdimperiet/duopane/issues hjälper det mycket att bifoga filen.
cmd-welcome = Välkommen
cmd-undo = Ångra
cmd-redo = Gör om
cmd-checksum = Kontrollsumma (SHA-256)
cmd-properties = Egenskaper…
cmd-toggle-hidden = Dolda filer av/på
cmd-reload = Läs om båda panelerna
cmd-both-up = Upp, med andra panelen i följe
cmd-both-down = Ned, med andra panelen i följe
cmd-stack = Lägg på / ta bort från högen
cmd-stack-focus = Gå till högen
cmd-stack-reveal = Visa högens objekt i panelen
cmd-stack-clear = Töm högen…
cmd-select-all = Markera alla
cmd-deselect-all = Avmarkera alla
cmd-invert-selection = Invertera markeringen
cmd-select-mask = Markera med mönster…
cmd-unselect-mask = Avmarkera med mönster…
cmd-back = Bakåt
cmd-forward = Framåt
cmd-open-in-left = Öppna i vänster panel
cmd-open-in-right = Öppna i höger panel
cmd-mirror = Samma mapp i andra panelen
cmd-batch-rename = Byt namn i grupp…
cmd-flat-view = Platt vy: alla filer under den här mappen
cmd-count-folder-sizes = Räkna mappstorlekar
cmd-swap-panes = Byt plats på panelerna
cmd-edit-path = Redigera sökväg…
cmd-copy-path = Kopiera sökväg
cmd-clip-copy = Kopiera filer
cmd-clip-cut = Klipp ut filer
cmd-clip-paste = Klistra in filer
cmd-drag-out = Dra till ett annat program…
cmd-open-terminal = Öppna en terminal här
cmd-add-bookmark = Lägg till mappen som bokmärke (igen: ta bort bokmärket)
cmd-remove-bookmark = Ta bort bokmärke
cmd-places-left = Enheter, vänster panel…
cmd-places-right = Enheter, höger panel…
cmd-home = Hemmappen
cmd-sort-name = Sortera efter namn
cmd-sort-extension = Sortera efter filtyp
cmd-sort-modified = Sortera efter ändringsdatum
cmd-sort-size = Sortera efter storlek
cmd-then-sort-name = Andra sortering: namn
cmd-then-sort-extension = Andra sortering: typ
cmd-then-sort-modified = Andra sortering: datum
cmd-then-sort-size = Andra sortering: storlek
cmd-cancel-job = Avbryt filåtgärden
cmd-show-queue = Visa kön
cmd-edit-settings = Redigera inställningsfilen
cmd-reload-settings = Läs om inställningsfilen
cmd-font-bigger = Större text
cmd-font-smaller = Mindre text
cmd-appearance = Inställningar…
custom-edit-title = Användarmeny
custom-edit-untitled = (inget namn)
custom-edit-new = Nytt
custom-edit-new-title = Nytt kommando
custom-edit-remove = Ta bort
custom-edit-up = Flytta upp (Ctrl+↑)
custom-edit-down = Flytta ned (Ctrl+↓)
custom-edit-empty = Inga kommandon än. "+" gör ett.
custom-edit-name = Namn
custom-edit-run = Kommando
custom-edit-placeholders = {"{"}path{"}"} filen under markören · {"{"}selected{"}"} alla markerade · {"{"}name{"}"} / {"{"}stem{"}"} dess namn (utan filändelse) · {"{"}dir{"}"} den här mappen · {"{"}other{"}"} andra panelens mapp. De citeras åt dig.
custom-edit-questions = Fråga innan det körs: {"{"}check:Etikett:-x{"}"} en kryssruta · {"{"}choose:Etikett:A|B=-b{"}"} en lista (det efter = läggs till) · {"{"}text:Etikett:förval:-f{"}"} något inskrivet (citerat, och utelämnat när det är tomt).
custom-edit-asks = När det körs frågar det:
custom-edit-active = Aktiv
custom-edit-active-tip = Avstängt finns det kvar här, men inte i kommandopaletten, och dess tangent gör ingenting.
custom-edit-asks-nothing = Det körs utan att fråga något.
custom-edit-ask-broken = "{ $text }" går inte att läsa som en fråga: den behöver en etikett och något att lägga till
custom-edit-key = Tangent
custom-edit-each = En gång för varje markerad fil
custom-edit-each-tip = Då är {"{"}path{"}"}, {"{"}name{"}"} och {"{"}stem{"}"} varje fil i tur och ordning. Annars körs det en gång, med alla i {"{"}selected{"}"}.
custom-edit-show-output = Visa vad det skriver ut när det är klart
custom-edit-terminal = Kör i ett terminalfönster (för kommandon som ställer frågor)
custom-edit-bad-key = "{ $key }" är ingen tangent Duopane känner till (som Ctrl+Shift+E eller F9)
custom-edit-key-used = { $key } är också "{ $command }"; det här kommandot tar över den
custom-edit-save = Spara
custom-edit-saved = Användarmenyn sparad
custom-edit-not-saved = Kunde inte spara alla egna kommandon: { $error }
custom-edit-where = Varje kommando är en fil i { $dir }: kopiera dem till en annan dator som de är.
user-menu-new = + Meny
user-menu-new-tip = En ny meny (Shift+Insert)
user-menu-new-name = Ny meny
user-menu-name = Menyns namn
user-menu-clash = Det finns redan en meny som heter "{ $name }"
user-menu-place = I { $menu }: { $key } när den menyn visas
user-menu-empty-place = { $key } är ledig här: "+" lägger ett nytt kommando i den, eller dra hit ett.
user-menu-about = En menys kommandon ligger på Shift+Alt+F1 till F12 när den visas; Shift+Alt+↑ och ↓ visar de andra. Varje meny är en mapp, så kopierar du den till en annan dator följer tangenterna med.
user-menu-list-keys = I listan: ↑ ↓ väljer, Ctrl+↑ ↓ flyttar, ← → fäller ihop och ut, Insert lägger till ett kommando, Delete tar bort.
user-menu-none = Inga användarmenyer än: gör en i Användarmeny… (i Inställningar eller kommandopaletten)
keybar-user-menu-tip = Användarmenyn på Shift+Alt+F-tangenterna. Klicka, eller Shift+Alt+↑ / ↓, för de andra.
custom-not-moved = Kunde inte flytta de egna kommandona från inställningsfilen till egna filer: { $error }
look-commands = Användarmeny
look-commands-tip = Dina egna kommandon: kör vilket program som helst på filerna, från menyer på Shift+Alt+F1–F12, kommandopaletten eller en tangent.
cmd-custom-commands = Användarmeny…
cmd-user-menu-next = Användarmeny: nästa
cmd-user-menu-previous = Användarmeny: föregående
cmd-help = Kortkommandon
cmd-about = Om
cmd-quit = Avsluta

## Korta namn i raden med funktionstangenter längst ned

keybar-help = Hjälp
keybar-about = Om
keybar-rename = Byt namn
keybar-view = Visa
keybar-edit = Redigera
keybar-copy = Kopiera
keybar-move = Flytta
keybar-new-folder = Ny mapp
keybar-new-file = Ny fil
keybar-delete = Papperskorg
keybar-delete-permanently = Radera
keybar-pack = Packa
keybar-unpack = Packa upp
keybar-places-left = Vänster enhet
keybar-places-right = Höger enhet
keybar-open-terminal = Terminal
keybar-quit = Avsluta
keybar-appearance = Inställningar
keybar-sort-name = Sortera: namn
keybar-sort-extension = Sortera: typ
keybar-sort-modified = Sortera: datum
keybar-sort-size = Sortera: storlek
keybar-then-sort-name = Sedan: namn
keybar-then-sort-extension = Sedan: typ
keybar-then-sort-modified = Sedan: datum
keybar-then-sort-size = Sedan: storlek
keybar-compare = Jämför
keybar-copy-in-place = Kopiera som

## Panelerna, raderna och högerklicksmenyn

keybar-nothing-held = Inga kommandon på F-tangenterna eller siffrorna med { $keys }
update-out = Duopane { $version } har kommit
update-tip = Öppna nedladdningssidan
job-queued = +{ $count } i kö
queue-show-tip = Klicka för att se vad som återstår
queue-nothing = Inga filåtgärder pågår
quick-find = Sök: { $text }
divider-tip =
    Dra för att flytta. Dubbelklick: tillbaka till mitten.
    Ctrl+dubbelklick: återställ kolumnerna också.
# Read out by screen readers
a11y-left-pane = Vänster panel, { $path }
a11y-right-pane = Höger panel, { $path }
a11y-up = Upp en nivå

tip-modified = Ändrad { $date }
tip-link = Länk till { $target }
column-name = Namn
column-size = Storlek
column-modified = Ändrad
column-name-by-type = Namn (efter typ)
column-name-then-type = Namn (sedan typ)
column-tip = Klicka för att sortera, igen för omvänd ordning. Ctrl+klick: andra sortering.
folder-empty = Tom mapp
footer-selected = { $selected } av { $count } markerade, { $size }
footer-hidden = (dolda filer av: Ctrl+.)
footer-loading = Läser in { $path }…
footer-esc-stops = (Esc avbryter)
footer-counting =
    Räknar mappstorlekar, { $left ->
        [one] 1 kvar
       *[other] { $left } kvar
    }…
footer-filter = Filter: { $text }
footer-esc-shows-all = (Esc visar allt)
results-title =
    Resultat för "{ $text }" i { $folder } ({ $count ->
        [one] 1 objekt
       *[other] { $count } objekt
    })
results-back = Tillbaka (Backsteg)
flat-title =
    Alla filer under { $folder } ({ $count ->
        [one] 1 fil
       *[other] { $count } filer
    })
flat-cut = (stannade vid { $limit } filer)
bookmarked = Bokmärke
menu-open = Öppna
menu-open-inside = Titta inuti
menu-system-app = systemets program
menu-open-in = Öppna ({ $app })
menu-checksum = Kontrollsumma
menu-properties = Egenskaper…
menu-open-with = Öppna med…
menu-edit = Redigera
menu-rename = Byt namn…
menu-copy-in-place = Kopiera hit som…
menu-make-link = Skapa länk…
menu-copy = Kopiera till andra panelen…
menu-move = Flytta till andra panelen…
menu-clip-copy = Kopiera
menu-clip-cut = Klipp ut
menu-clip-paste = Klistra in här
menu-copy-path = Kopiera sökvägen
menu-drag-out = Dra till ett annat program…
menu-pack = Packa (komprimera)…
menu-unpack = Packa upp…
menu-delete = Flytta till papperskorgen
column-edge-tip =
    Dra för att ändra storlek. Dubbelklick: anpassa.
    Ctrl+dubbelklick: återställ kolumner och paneler.

## Mappar

folder-read-failed = Det gick inte att läsa mappen
history-no-earlier = Ingen tidigare mapp
history-no-later = Ingen senare mapp
cant-open = Kan inte öppna { $name }: { $error }
archive-no-folder = Ingen mapp "{ $folder }" i { $archive }
sort-plain = Standard (Å, Ä, Ö med A och O)
sort-swedish = Svenska, finska (… X Y Z Å Ä Ö)
sort-danish = Danska, norska (… X Y Z Æ Ø Å)

## Egenskaper (Alt+Enter)

props-opens-with = Öppnas med
props-title = Egenskaper för { $name }
props-executable = Körbar  (X)
props-read = Läsa
props-write = Skriva
props-run = Köra / öppna
props-owner = Ägare
props-group = Grupp
props-others = Andra
props-apply = Verkställ
props-hint-apply = Enter verkställ   Esc avbryt
props-hint-close = Enter eller Esc stänger

## Inställningsfilen

settings-not-saved = Inställningarna sparades inte: filen har ett fel ({ $error })
settings-broken = Fel i inställningsfilen ({ $error }). Använder standardvärden, och filen lämnas som den är.

## Snabbvy (Ctrl+Q) och detaljerna i Egenskaper

qv-files-folders =
    { $nfiles ->
        [one] 1 fil
       *[other] { $files } filer
    }, { $ndirs ->
        [one] 1 mapp
       *[other] { $dirs } mappar
    }
qv-counting = Räknar…
qv-title = Snabbvy
qv-closes = Ctrl+Q stänger
qv-nothing = Inget under markören
qv-total-size = Total storlek
qv-beginning = Början
qv-owner-group = { $user }, grupp { $group }
qv-pixels = { $width } × { $height } ({ $megapixels } MP)
qv-needs-ffprobe = Installera ffprobe (ffmpeg) för längd och taggar
qv-needs-pdfinfo = Installera pdfinfo (poppler) för sidor och titel
qv-unreadable = Kan inte läsas
qv-archive-enter = Enter öppnar den som en mapp
qv-video = Video
qv-audio = Ljud
qv-pdf-title = Titel
qv-pdf-author = Författare
qv-pdf-subject = Ämne
qv-pdf-creator = Skapad med
qv-pdf-producer = Producent
qv-pdf-pages = Sidor
qv-pdf-page-size = Sidstorlek
qv-pdf-version = PDF-version
qv-pdf-encrypted = Krypterad
qv-bytes = { $bytes } byte
qv-runnable = körbar
qv-kind = Sort
qv-size = Storlek
qv-modified = Ändrad
qv-inside = Inuti
qv-general = Allmänt
qv-where = Plats
qv-link-to = Länk till
qv-contains = Innehåller
qv-created = Skapad
qv-accessed = Senast öppnad
qv-permissions = Behörigheter
qv-owner = Ägare
qv-dimensions = Storlek i pixlar
qv-picture = Bild
qv-camera = Kamera
qv-location = Plats
qv-media = Media
qv-length = Längd
qv-format = Format
qv-tags = Taggar
qv-pdf = PDF
qv-unpacked = Uppackat
qv-archive = Arkiv
type-jpeg-picture = JPEG-bild
type-png-picture = PNG-bild
type-gif-picture = GIF-bild
type-webp-picture = WebP-bild
type-svg-drawing = SVG-teckning
type-tiff-picture = TIFF-bild
type-bmp-picture = BMP-bild
type-heif-picture = HEIF-bild
type-mp3-audio = MP3-ljud
type-flac-audio = FLAC-ljud
type-ogg-audio = Ogg-ljud
type-wav-audio = WAV-ljud
type-aac-audio = AAC-ljud
type-mp4-video = MP4-video
type-matroska-video = Matroska-video
type-webm-video = WebM-video
type-avi-video = AVI-video
type-quicktime-video = QuickTime-video
type-pdf-document = PDF-dokument
type-markdown-text = Markdown-text
type-plain-text = Ren text
type-text-document = Textdokument
type-spreadsheet = Kalkylblad
type-presentation = Presentation
type-zip-archive = ZIP-arkiv
type-gzip-archive = Gzip-arkiv
type-tar-archive = Tar-arkiv
type-disc-image = Skivavbild
type-rust-source = Rust-källkod
type-python-script = Python-skript
type-shell-script = Skalskript
type-web-page = Webbsida
type-style-sheet = Stilmall
type-javascript = JavaScript
type-json-data = JSON-data
type-settings-file = Inställningsfil
type-font = Typsnitt
type-file = Fil
type-folder = Mapp
type-other = { $ext }-fil
qv-lens = Objektiv
qv-taken = Tagen
qv-exposure = Exponering
qv-aperture = Bländare
qv-iso = ISO
qv-focal-length = Brännvidd
qv-35-mm-equivalent = Motsvarar i 35 mm
qv-flash = Blixt
qv-software = Program

## Enhetsmenyn (Alt+F1 / Alt+F2), montering och SFTP

places-places = Platser
places-bookmarks = Bokmärken
places-drives = Enheter
places-not-mounted = Inte monterade
places-network = Nätverk
places-drive-of = Enhet på { $size }
places-home = Hem
places-root = Rot
places-trash = Papperskorgen
places-mounted-before = monterad tidigare
places-from-ssh-config = från ~/.ssh/config
places-connect-sftp = Anslut till SFTP…
places-connect-sftp-detail = En server du når med ssh (kräver sshfs)
places-connect-smb = Anslut till Windows-resurs…
places-connect-smb-detail = En delad mapp på en Windows-dator eller en NAS
places-smb = Windows-resurs
smb-title = Anslut till Windows-resurs
smb-hint = //server/resurs, eller //användare@server/resurs för att logga in som någon annan
smb-bad-target = Skriv det som //server/resurs
smb-missing = Kräver kio-fuse (KDE) eller gvfs-smb (GNOME m.fl.)
smb-no-folder = ansluten, men hittade inte var gvfs lade den
smb-wrong-password = användarnamnet eller lösenordet godtogs inte
smb-password-hint = Lösenordet sparas inte. En annan användare: //användare@server/resurs.
sftp-bad-port = "{ $text }" är inget portnummer
sftp-bad-target = Skriv användare@värd:/mapp, eller bara värd
places-here-both = båda
places-here-left = vänster
places-here-right = höger
places-free-of = { $free } ledigt av { $total }
places-del-forgets = Del glöm
places-del-unmounts = Del avmontera
places-hint = Enter öppna   ←/→ andra panelen   Bokstäver hoppa{ $del }   Esc stäng
mount-cmd-failed = { $program } misslyckades
mount-not-installed = { $program } är inte installerat
mount-nothing = Inget att montera
mount-where = monterad, men Duopane kunde inte se var
unmount-nothing = Inget att avmontera
mount-unit-failed = { $unit } startade inte (journalctl --user -u { $unit } säger varför)
mount-nothing-to-run = Inget att köra
mount-couldnt-run = kunde inte köra { $program }: { $error }
mount-stopped = den avslutades med ett fel
mount-timeout = inte uppe efter 20 sekunder
sshfs-missing = sshfs är inte installerat
sftp-wrong-password = lösenordet godtogs inte
sftp-host-changed = serverns identitet har ändrats; kontrollera den med ssh i en terminal
sftp-no-host = hittade inte den servern
sftp-refused = anslutningen vägrades (körs ssh där?)
sftp-unreachable = kunde inte nå servern
sftp-no-folder = den mappen finns inte på servern

## Visaren (F3)

lister-open-in-app = Öppna i program
lister-open-in-app-tip = Öppna med systemets program
lister-detach = Lösgör
lister-detach-tip = Öppna i ett eget fönster och fortsätt arbeta i Duopane
lister-find = Sök
lister-wrap = Radbryt
lister-fit = Anpassa
lister-hex = Hex
lister-text = Text
lister-preview = Förhandsvisning
lister-map = Minikarta
lister-find-label = Sök:
lister-find-keys = Enter nästa   Shift+Enter föregående   Esc stäng
lister-keys-media = Mellanslag spela/pausa   ←/→ spola   ↑/↓ volym   N/P nästa/förra   R i ordning/upprepa/blanda   Esc stäng
lister-play-in-order = I ordning
lister-play-repeat = Upprepa
lister-play-shuffle = Blanda
lister-play-mode-tip = Vad som spelas när en låt tar slut: nästa i listan (och stopp efter den sista), samma men om från den första igen, eller låtarna i slumpad ordning
playlist = Låtar i mappen
lister-keys-pdf = ↑/↓ rulla   PgUp/PgDn sida   +/−/0 zooma   Ctrl+F sök   N/P nästa/förra   Esc stäng
lister-keys-picture = +/−/0 zooma   Pilarna panorera   N/P nästa/förra   T miniatyrer   S bildspel   Esc stäng
lister-slideshow = Bildspel
lister-slideshow-tip = Visar mappens bilder en efter en, och börjar om från den första efter den sista
lister-slideshow-delay = Sekunder varje bild visas
lister-keys-markdown = ↑/↓ rulla   Ctrl+F sök   2 källtext   3 hex   N/P nästa/förra   Esc stäng
lister-keys-text = Ctrl+F sök   W radbryt   M minikarta   Ctrl+C kopiera   1/2/3 förhandsvisning/text/hex   N/P nästa/förra   Esc stäng
lister-loading = Läser in…
lister-about-markdown =
    Markdown, { $lines ->
        [one] 1 rad
       *[other] { $lines } rader
    }, { $size } (2 visar källtexten)
lister-about-html = Webbsida, { $size } (2 visar källkoden)
lister-about-folder =
    { $kind }, { $lines ->
        [one] 1 rad
       *[other] { $lines } rader
    }
lister-about-text =
    { $kind }, { $lines ->
        [one] 1 rad
       *[other] { $lines } rader
    }, { $size }
lister-first-16-mb = bara de första 16 MB
lister-picture = Bild
lister-about-pdf = PDF, sida { $page } av { $pages }, { $size }
lister-cant-play = Kan inte spela den här filen.
lister-text-hit = { $n } av { $count }, rad { $line }
lister-not-found = Hittades inte
lister-hit = { $n } av { $count }
lister-searching = Söker…
lister-pdf-hit = { $n } av { $count }, sida { $page }
lister-rendering = Ritar sidan…

## Att läsa in filer i visaren

plugin-no-output = ingen utdata
plugin-timeout = tog längre tid än 30 sekunder
plugin-failed = kommandot misslyckades
plugin-via = via tillägget "{ $name }"
lister-ctrl-f-finds = Ctrl+F söker
lister-kind-folder = Mapp
lister-archive-note = Alt+F9 packar upp, 3 visar hex
lister-kind-archive = Arkiv
lister-pdf-unreadable = Den här PDF-filen gick inte att läsa.
lister-pdf-needs-poppler = Förhandsvisning av PDF kräver poppler (pdftoppm, pdfinfo). 3 visar hex.
lister-text-from-document = Text hämtad ur dokumentet
lister-cant-read = Kan inte läsa filen: { $error }
tree-unreadable = kan inte läsas: { $error }
tree-stopped = slutade efter { $count } poster
tree-no-hidden = Dolda filer utelämnade (Ctrl+. visar dem)
lister-too-big-to-colour = för stor för att färgas
lister-cant-show-picture = Kan inte visa bilden: { $error }
lister-cant-read-picture = Kan inte läsa bilden: { $error }
lister-text-from-pdf = Text hämtad ur PDF-filen
lister-text-from-document = Text hämtad ur dokumentet
lister-unknown-document = Okänd dokumenttyp

## Typsnittsvikter (Inställningar)

weight-thin = Tunn
weight-extra-light = Extra lätt
weight-light = Lätt
weight-regular = Normal
weight-medium = Medium
weight-semi-bold = Halvfet
weight-bold = Fet
weight-extra-bold = Extra fet
weight-black = Svart

## Musik och video i visaren

media-mono = mono
media-stereo = stereo
media-no-sound = Hittade ingen ljudutgång. Spelar utan ljud.
media-cant-open = Kan inte öppna filen: { $error }
media-needs-ffmpeg-video = Video kräver ffmpeg (med ffprobe).
media-needs-ffmpeg-audio = Det här formatet kräver ffmpeg.
media-ffmpeg-failed = Kunde inte starta ffmpeg.

## Sök filer (Ctrl+F)

search-in = I:
search-show-all = Visa alla i panelen
search-go-to = Gå dit
search-everywhere = Överallt
search-title = Sök filer
search-hint = Ord i namnet, t.ex. semester jpg, eller "text" inuti filer
search-help =
    Alla ord måste finnas i namnet eller sökvägen, i valfri ordning. ↓ förbi sista träffen når knapparna. F3 visar träffen i ett eget fönster medan du söker vidare.
    Filter:  *.pdf  >10mb  <1kb  @today  @week  @month  @2025  @2025-11  @folders  @files
    Inuti filer (även PDF och Office):  "exakt text"   -"utan detta"   /regex/   Skiftläget spelar roll bara med en versal.
search-show-line = Visa raden
search-text-not-everywhere = Text inuti filer söks inte överallt (Tab: den här mappen eller hemmappen)
search-type = Skriv för att söka
search-searching = Söker…
search-nothing = Inget hittades
search-found-best = { $count } hittade, visar de { $shown } bästa
search-found = { $count } hittade
search-looked-at = { $count } genomsökta…
search-from-index = från filindexet ({ $age } gammalt)
search-needs-plocate = Överallt kräver plocate
search-not-understood = Förstod inte: { $words }
age-minutes = { $count } min
age-hours = { $count } h
age-days =
    { $count ->
        [one] 1 dag
       *[other] { $count } dagar
    }

## Kontrollsummor

checksum-title = Kontrollsumma
checksum-cant-read = Kunde inte läsa { $name }: { $error }
checksum-of = SHA-256 för { $name }:
checksum-matches = Stämmer med kontrollsumman i { $list }.
checksum-differs =
    Stämmer inte med { $list }, som säger:
    { $want }
    Filen kan vara skadad eller ofullständig.
checksum-checking = Kontrollerar { $name }
checksum-none-in-list = { $name } innehåller inga SHA-256-kontrollsummor.
checksum-bad = Stämmer inte (skadade eller ofullständiga):
checksum-missing = Finns inte eller kan inte läsas:
checksum-outside = Hoppade över (utanför den här mappen):
checksum-good = Stämmer:
checksum-cancelled = avbrutet

## Arkiv

archive-hard-link = hoppade över en hård länk (att packa upp hela arkivet behåller sådana)
archive-tar-plain = TAR (utan komprimering)
archive-unsafe-name-of = hoppade över det osäkra namnet { $name }
archive-unsafe-name = hoppade över ett osäkert namn
archive-through-link = vägrade skriva genom en symbolisk länk
archive-not-inside = { $name } finns inte i arkivet
archive-folder = mapp
archive-summary =
    { $count ->
        [one] 1 fil
       *[other] { $count } filer
    }, { $size } uppackat

## Byt namn i grupp (Ctrl+M)

batch-error = fel
case-unchanged = Oförändrat
case-lower = gemener
case-upper = VERSALER
case-first = Första bokstaven stor
case-title = Varje Ord Med Stor Bokstav
batch-bad-pattern = Sökmönster: { $error }
batch-empty-name = tomt namn
batch-not-allowed = inte tillåtet
batch-same-new-name = samma som ett annat nytt namn
batch-exists = finns redan
