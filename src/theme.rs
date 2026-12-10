//! Colours, fonts and sizes.
//!
//! Pick a scheme and fonts in Settings (F12). The schemes are files
//! (see `schemes.rs`). Single colours can be
//! overridden in the settings file under `custom_colors`, e.g. `"folder": "#ffcc00"`.
//! Keys: bg, pane, header, border, accent, text, dim, folder, symlink, selected,
//! cursor, cursor_inactive, cursor_text (text on a bright cursor bar; chosen by
//! itself when unset), error, ok, stripe (the darker/brighter every-other row),
//! and the file kinds: picture, video, music, document, archive, code, program,
//! temporary (see `filetypes.rs`).

use crate::settings::Settings;
use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub light: bool,
    pub bg: Color32,
    pub pane: Color32,
    pub header: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub folder: Color32,
    pub symlink: Color32,
    pub selected: Color32,
    pub cursor: Color32,
    pub cursor_inactive: Color32,
    pub error: Color32,
    pub ok: Color32,
    /// Background of every other row (None = rows not striped).
    pub stripe: Option<Color32>,
    /// Text on the cursor bar when the bar is too close to the text colour to
    /// read on (a bright bar in a dark scheme): the classic commander look.
    pub cursor_text: Option<Color32>,
    /// Frame the cursor bar in the selection colour on a selected item.
    pub cursor_frame: bool,
    /// Colours for the kinds of file, in `Category::ALL` order (None = not coloured).
    pub files: Option<[Color32; 8]>,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The scheme a new install starts with.
pub const DEFAULT_SCHEME: &str = "Gruvbox Dark";

/// All black: what a scheme file's colours are written over (see `schemes.rs`).
pub const BLANK: Theme = Theme {
    light: false,
    bg: Color32::BLACK,
    pane: Color32::BLACK,
    header: Color32::BLACK,
    border: Color32::BLACK,
    accent: Color32::BLACK,
    text: Color32::BLACK,
    dim: Color32::BLACK,
    folder: Color32::BLACK,
    symlink: Color32::BLACK,
    selected: Color32::BLACK,
    cursor: Color32::BLACK,
    cursor_inactive: Color32::BLACK,
    error: Color32::BLACK,
    ok: Color32::BLACK,
    stripe: None,
    cursor_text: None,
    cursor_frame: false,
    files: None,
};

/// The colour for a file's name: your own file types first, then its kind
/// (None: not coloured).
pub fn name_color(name: &str, executable: bool) -> Option<Color32> {
    c().files?;
    let lower = name.to_lowercase();
    let own = OWN_TYPES.with(|t| {
        t.borrow().iter().find(|(exts, _)| exts.iter().any(|e| lower == *e || lower.ends_with(&format!(".{e}")))).map(|x| x.1)
    });
    own.or_else(|| crate::filetypes::category(name, executable).and_then(file_color))
}

/// The colour for a kind of file, if files are coloured by kind.
pub fn file_color(cat: crate::filetypes::Category) -> Option<Color32> {
    let i = crate::filetypes::Category::ALL.iter().position(|c| *c == cat)?;
    c().files.map(|f| f[i])
}

thread_local! {
    /// Your own file types: their extensions and colour (from the settings).
    static OWN_TYPES: std::cell::RefCell<Vec<(Vec<String>, Color32)>> = const { std::cell::RefCell::new(Vec::new()) };
    // Duopane Dark until the settings are applied (and in tests that draw without them).
    static CURRENT: Cell<Theme> = Cell::new(crate::schemes::find("Duopane Dark").map_or(BLANK, |s| s.theme));
}

/// The colours in use right now.
pub fn c() -> Theme {
    CURRENT.with(|t| t.get())
}

/// How strong the row stripes are, in percent (the setting, or the scheme's default).
pub fn stripe_percent(s: &Settings, light: bool) -> f32 {
    s.stripe_percent.unwrap_or(if light { 8.0 } else { 6.0 })
}

/// Height of one file-list row for a given text size.
pub fn row_height(font_size: f32) -> f32 {
    (font_size * 1.6).round().max(22.0)
}

/// The colour for text on the active cursor bar.
pub fn on_bar(normal: Color32) -> Color32 {
    c().cursor_text.unwrap_or(normal)
}

/// How bright a colour looks, 0 (black) to 1 (white), as WCAG reckons it.
pub fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// WCAG contrast ratio between two colours (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `base`, or if it's too close to `from` to tell apart, moved toward
/// `toward` just until it isn't (or all the way, if even that's too close).
pub fn stand_apart(base: Color32, from: Color32, toward: Color32, min: f32) -> Color32 {
    let mix = |t: f32| {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color32::from_rgb(m(base.r(), toward.r()), m(base.g(), toward.g()), m(base.b(), toward.b()))
    };
    (0..=40).map(|i| mix(i as f32 / 40.0)).find(|c| contrast(*c, from) >= min).unwrap_or(toward)
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(hex)
}

/// Applies the scheme, custom colours, fonts and text size from the settings.
/// Lists stop hard at their ends instead of springing back (why: see `apply`),
/// and aren't faded out at the edges: a half-visible line just looks cut off.
pub fn no_rubber_band(ctx: &egui::Context) {
    ctx.all_styles_mut(|st| {
        st.spacing.scroll.kinetic.rubber_band = false;
        st.spacing.scroll.fade.strength = 0.0;
    });
}

/// The scheme the settings pick, with their own colours (`custom_colors`)
/// put over it: what's on screen, as a scheme (see "Save as a scheme").
pub fn scheme_in_use(s: &Settings) -> crate::schemes::Scheme {
    let mut scheme = crate::schemes::find(&s.color_scheme)
        .or_else(|| crate::schemes::find(DEFAULT_SCHEME))
        .unwrap_or_else(|| crate::schemes::all()[0].clone());
    for (k, v) in &s.custom_colors {
        if let Some(col) = parse_hex(v) {
            scheme.set(k, col);
        }
    }
    scheme
}

/// How far buttons and text boxes, and check boxes and slider tracks, stand
/// apart from a dialog's background (contrast ratios).
pub const WIDGET_CONTRAST: f32 = 1.25;
pub const BOX_CONTRAST: f32 = 1.5;

/// Buttons and drop-downs, check boxes, and text boxes: the scheme's colours
/// where they stand apart from a dialog's background, otherwise close ones
/// that do. Buttons and boxes go toward the text colour; text boxes further
/// the way the scheme already has them, lighter or darker than the dialog.
pub fn widget_colours(th: &Theme) -> (Color32, Color32, Color32) {
    let away = if luminance(th.pane) >= luminance(th.header) { Color32::WHITE } else { Color32::BLACK };
    (
        stand_apart(th.cursor_inactive, th.header, th.text, WIDGET_CONTRAST),
        check_boxes(th),
        stand_apart(th.pane, th.header, away, WIDGET_CONTRAST),
    )
}

/// Check boxes stand apart from the dialog, and their check mark (the text
/// colour) from them: a scheme whose boxes are the text colour (High
/// Contrast's white) gets boxes just lighter or darker than the dialog.
fn check_boxes(th: &Theme) -> Color32 {
    let boxes = stand_apart(th.border, th.header, th.text, BOX_CONTRAST);
    if contrast(boxes, th.text) >= MARK_CONTRAST {
        return boxes;
    }
    stand_apart(th.header, th.header, th.text, BOX_CONTRAST)
}

/// How far a check mark stands apart from its box.
pub const MARK_CONTRAST: f32 = 2.0;

pub fn apply(ctx: &egui::Context, s: &Settings) {
    let scheme = scheme_in_use(s);
    let mut th = scheme.theme;
    th.files = s.color_file_types.then_some(scheme.files);
    th.cursor_text = scheme.cursor_text.or_else(|| (contrast(th.text, th.cursor) < 3.0).then_some(th.bg));
    th.cursor_frame = s.cursor_frame;
    OWN_TYPES.with(|t| {
        *t.borrow_mut() = s.file_type_colors.iter().filter_map(|f| Some((f.extension_list(), parse_hex(&f.color)?))).filter(|(e, _)| !e.is_empty()).collect();
    });
    th.stripe = s.striped_rows.then(|| scheme.stripe.unwrap_or_else(|| th.text.gamma_multiply(stripe_percent(s, th.light) / 100.0)));
    CURRENT.with(|x| x.set(th));

    let mut v = if th.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = th.bg;
    v.window_fill = th.header;
    v.extreme_bg_color = th.pane;
    v.faint_bg_color = th.pane;
    // egui's own highlights keep the scheme's text colour, so they can't use a
    // bright cursor bar.
    let highlight = if th.cursor_text.is_some() { th.border } else { th.cursor };
    v.selection.bg_fill = highlight;
    v.selection.stroke.color = th.text;
    v.hyperlink_color = th.accent;
    v.window_stroke.color = th.border;
    v.override_text_color = Some(th.text);
    v.widgets.noninteractive.bg_stroke.color = th.border;
    // Buttons, drop-downs, text boxes and check boxes stand apart from the
    // dialog (or key bar) they're in: many schemes give buttons the dialog's
    // own colour, and they only showed under the mouse.
    let (button, boxes, field) = widget_colours(&th);
    v.widgets.inactive.weak_bg_fill = button;
    v.widgets.inactive.bg_fill = boxes; // also slider tracks and checkboxes
    v.widgets.inactive.fg_stroke.color = th.text; // check marks, drop-down arrows
    v.text_edit_bg_color = Some(field);
    v.widgets.hovered.weak_bg_fill = highlight;
    v.widgets.hovered.bg_fill = highlight;
    v.widgets.active.weak_bg_fill = highlight;
    // Square corners throughout: a file manager is a working tool, not a card layout.
    v.window_corner_radius = egui::CornerRadius::ZERO;
    v.menu_corner_radius = egui::CornerRadius::ZERO;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = egui::CornerRadius::ZERO;
    }
    // The scheme decides light or dark, not the system: otherwise a light
    // desktop gets light dialogs over dark panes (egui keeps a style for each
    // and picks one by the system's setting).
    let mode = if th.light { egui::Theme::Light } else { egui::Theme::Dark };
    ctx.set_theme(mode);
    ctx.set_visuals_of(mode, v);

    apply_fonts(ctx, (&s.ui_font, s.ui_font_weight), (&s.mono_font, s.mono_font_weight));

    let size = s.font_size;
    // No springing back from past the end of a list. egui measures "past the end"
    // against the list as it was last frame, so a folder's remembered scroll
    // position, set on the frame its (longer) list first shows, would be pulled
    // back and the momentum left over would send the list racing off.
    no_rubber_band(ctx);
    ctx.global_style_mut(|st| {
        // Off is a delay nobody waits out: rows moving under a resting mouse
        // pop them up while working from the keyboard.
        st.interaction.tooltip_delay = if s.tooltips { 0.5 } else { 1.0e7 };
        st.text_styles.insert(TextStyle::Body, FontId::new(size, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Button, FontId::new(size, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Monospace, FontId::new(size, FontFamily::Monospace));
        st.text_styles.insert(TextStyle::Small, FontId::new(size - 2.0, FontFamily::Proportional));
        st.text_styles.insert(TextStyle::Heading, FontId::new(size + 4.0, FontFamily::Proportional));
    });
}

/// A font family and weight, e.g. ("Inter", 500).
type FontChoice<'a> = (&'a str, u16);
/// The interface and monospace fonts last loaded (so unchanged fonts aren't reloaded).
type LoadedFonts = ((String, u16), (String, u16));

thread_local! {
    static LOADED_FONTS: std::cell::RefCell<Option<LoadedFonts>> = const { std::cell::RefCell::new(None) };
}

/// Puts the chosen system fonts first; egui's built-in fonts stay as fallback (icons, emoji).
pub(crate) fn apply_fonts(ctx: &egui::Context, ui_font: FontChoice, mono_font: FontChoice) {
    let key = ((ui_font.0.to_string(), ui_font.1), (mono_font.0.to_string(), mono_font.1));
    if LOADED_FONTS.with(|l| l.borrow().as_ref() == Some(&key)) {
        return;
    }
    let mut fonts = egui::FontDefinitions::default();
    for ((name, weight), family, slot) in [(ui_font, FontFamily::Proportional, "user-ui"), (mono_font, FontFamily::Monospace, "user-mono")] {
        if name.is_empty() {
            continue;
        }
        if let Some(fd) = read_font(name, weight) {
            fonts.font_data.insert(slot.into(), Arc::new(fd));
            fonts.families.entry(family).or_default().insert(0, slot.into());
        }
    }
    // Neither the chosen fonts nor egui's own cover every script, so file names in
    // Japanese, Arabic and so on would show as empty boxes without these.
    for (slot, fd) in fallback_fonts() {
        fonts.font_data.insert(slot.clone(), fd.clone());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(slot.clone());
        }
    }
    fonts.font_data.insert("duopane-icons".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/icons.ttf"))));
    fonts.families.insert(FontFamily::Name(ICONS.into()), vec!["duopane-icons".into()]);
    ctx.set_fonts(fonts);
    LOADED_FONTS.with(|l| *l.borrow_mut() = Some(key));
}

const ICONS: &str = "icons";

/// The font for file-type icons (see `icons.rs`), or None before the fonts are set
/// up (bare test contexts), where asking for it would panic.
pub fn icon_font(ctx: &egui::Context, size: f32) -> Option<FontId> {
    let family = FontFamily::Name(ICONS.into());
    ctx.fonts(|f| f.families().contains(&family)).then(|| FontId::new(size, family))
}

/// One installed font face: what's needed to pick it and load it.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    families: Vec<String>,
    /// 100–900 (CSS weights); for a variable font, its lightest and heaviest.
    weight: (u16, u16),
    /// Whether it has a weight axis, when known without reading the file
    /// (fontconfig says; the full scan doesn't).
    variable: Option<bool>,
    upright: bool,
    normal_width: bool,
    mono: bool,
    file: PathBuf,
    index: u32,
}

/// The fonts installed on this computer. On Linux, from fontconfig's cache
/// (`fc-list`), which takes a few milliseconds; a scan of the font files
/// themselves (the fallback) opens every one of them, which took seconds at
/// start when they weren't in memory (some 800 MB of fonts on a desktop).
fn faces() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| fc_faces().filter(|f| !f.is_empty()).unwrap_or_else(scanned_faces))
}

/// The settings' fonts, read ahead by `warm_up` for the first `apply_fonts`.
static PRELOADED: OnceLock<std::sync::Mutex<Vec<Preloaded>>> = OnceLock::new();
/// A font read ahead: (family, weight) and its data.
type Preloaded = ((String, u16), egui::FontData);
static WARMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Finds the fonts and reads the ones the settings ask for, and the fallbacks,
/// on threads of their own while the window opens.
pub fn warm_up() {
    WARMING.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(|| {
        let (s, _) = Settings::load();
        let mut got = Vec::new();
        for (name, weight) in [(s.ui_font, s.ui_font_weight), (s.mono_font, s.mono_font_weight)] {
            if let Some(fd) = (!name.is_empty()).then(|| load_family(&name, weight)).flatten() {
                got.push(((name, weight), fd));
            }
        }
        let _ = PRELOADED.set(std::sync::Mutex::new(got));
    });
    std::thread::spawn(|| {
        let _ = fallback_fonts();
    });
}

/// A font `warm_up` has read already (waiting for it if it's still at it), or
/// read now.
fn read_font(name: &str, weight: u16) -> Option<egui::FontData> {
    if WARMING.load(std::sync::atomic::Ordering::Relaxed) {
        let mut pre = PRELOADED.wait().lock().unwrap();
        if let Some(i) = pre.iter().position(|((n, w), _)| *n == name && *w == weight) {
            return Some(pre.swap_remove(i).1);
        }
    }
    load_family(name, weight)
}

const FC_FORMAT: &str = "%{family}\t%{weight}\t%{slant}\t%{width}\t%{spacing}\t%{variable}\t%{index}\t%{file}\n";

fn fc_faces() -> Option<Vec<Face>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let out = std::process::Command::new("fc-list").args(["-f", FC_FORMAT]).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| parse_fc_list(&String::from_utf8_lossy(&out.stdout)))
}

/// `fc-list` lines (see `FC_FORMAT`) as faces. A variable font's named
/// instances ("SF Pro Semibold") come as faces of their own, with the
/// instance in the index's upper bits; the font itself covers them.
fn parse_fc_list(text: &str) -> Vec<Face> {
    // fontconfig's weights, and the CSS ones they stand for.
    const WEIGHTS: [(f32, f32); 12] = [(0.0, 100.0), (40.0, 200.0), (50.0, 300.0), (55.0, 350.0), (75.0, 380.0), (80.0, 400.0), (100.0, 500.0), (180.0, 600.0), (200.0, 700.0), (205.0, 800.0), (210.0, 900.0), (215.0, 1000.0)];
    let css = |fc: f32| -> u16 {
        let i = WEIGHTS.iter().position(|w| w.0 >= fc).unwrap_or(WEIGHTS.len() - 1);
        if i == 0 || WEIGHTS[i].0 <= fc {
            return WEIGHTS[i].1.min(900.0) as u16;
        }
        let ((a, x), (b, y)) = (WEIGHTS[i - 1], WEIGHTS[i]);
        (x + (fc - a) / (b - a) * (y - x)).round().min(900.0) as u16
    };
    // "80", or "[0 215]" for a range.
    let range = |v: &str| -> Option<(f32, f32)> {
        let v = v.trim().trim_start_matches('[').trim_end_matches(']');
        let mut it = v.split_whitespace().map(|n| n.parse::<f32>());
        let lo = it.next()?.ok()?;
        Some((lo, it.next().and_then(Result::ok).unwrap_or(lo)))
    };
    let mut faces = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let [families, weight, slant, width, spacing, variable, index, file] = f[..] else { continue };
        let Ok(index) = index.trim().parse::<u32>() else { continue };
        // Named instances of a variable font, and old bitmap fonts egui can't draw.
        let outline = std::path::Path::new(file).extension().is_some_and(|e| ["ttf", "otf", "ttc", "otc"].contains(&e.to_string_lossy().to_lowercase().as_str()));
        if index >= 1 << 16 || !outline {
            continue;
        }
        let (Some((w0, w1)), Some((n0, n1))) = (range(weight), range(width)) else { continue };
        faces.push(Face {
            families: families.split(',').map(str::to_string).filter(|n| !n.is_empty()).collect(),
            weight: (css(w0), css(w1)),
            variable: Some(variable.trim() == "True"),
            upright: range(slant).is_none_or(|s| s.0 == 0.0),
            normal_width: n0 <= 100.0 && n1 >= 100.0,
            mono: range(spacing).is_some_and(|s| s.0 >= 100.0),
            file: PathBuf::from(file),
            index,
        });
    }
    faces
}

/// Every font file opened and looked at: the way on Windows and macOS, and
/// wherever `fc-list` isn't there.
fn scanned_faces() -> Vec<Face> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    db.faces()
        .filter_map(|f| {
            let (fontdb::Source::File(file) | fontdb::Source::SharedFile(file, _)) = &f.source else { return None };
            Some(Face {
                families: f.families.iter().map(|(n, _)| n.clone()).collect(),
                weight: (f.weight.0, f.weight.0),
                variable: None,
                upright: f.style == fontdb::Style::Normal,
                normal_width: f.stretch == fontdb::Stretch::Normal,
                mono: f.monospaced,
                file: file.clone(),
                index: f.index,
            })
        })
        .collect()
}

/// Font families installed on this computer (only monospaced ones with `mono_only`).
pub fn font_families(mono_only: bool) -> &'static [String] {
    static ALL: OnceLock<Vec<String>> = OnceLock::new();
    static MONO: OnceLock<Vec<String>> = OnceLock::new();
    let build = |mono: bool| {
        let mut v: Vec<String> = faces().iter().filter(|f| !mono || f.mono).filter_map(|f| f.families.first().cloned()).collect();
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup();
        v
    };
    if mono_only {
        MONO.get_or_init(|| build(true))
    } else {
        ALL.get_or_init(|| build(false))
    }
}

/// The weights (100–900) installed for a font family, upright normal-width faces
/// only, lightest first. A variable font offers every hundred within its weight axis.
pub fn font_weights(name: &str) -> Vec<u16> {
    // Asked every frame while Settings is open, and reading a font isn't free.
    static CACHE: OnceLock<std::sync::Mutex<HashMap<String, Vec<u16>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap().get(name) {
        return v.clone();
    }
    let mut v: Vec<u16> = Vec::new();
    for f in faces().iter().filter(|f| f.upright && f.normal_width && f.families.iter().any(|n| n == name)) {
        let axis = match f.variable {
            Some(false) => None,
            Some(true) => Some((f32::from(f.weight.0), f32::from(f.weight.1))),
            None => std::fs::read(&f.file).ok().and_then(|data| weight_axis(&data, f.index)),
        };
        match axis {
            Some((lo, hi)) => v.extend((1..=9).map(|w| w * 100).filter(|w| (lo..=hi).contains(&f32::from(*w)))),
            None => v.push(f.weight.0),
        }
    }
    v.sort_unstable();
    v.dedup();
    cache.lock().unwrap().insert(name.to_string(), v.clone());
    v
}

/// The lowest and highest weight of a variable font, or None for a fixed one.
fn weight_axis(data: &[u8], index: u32) -> Option<(f32, f32)> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let axis = font.axes().iter().find(|a| a.tag() == skrifa::Tag::new(b"wght"))?;
    Some((axis.min_value(), axis.max_value()))
}

/// "Bold" for 700, and so on.
pub fn weight_name(w: u16) -> String {
    crate::i18n::tr(match w {
        0..=149 => "weight-thin",
        150..=249 => "weight-extra-light",
        250..=349 => "weight-light",
        350..=449 => "weight-regular",
        450..=549 => "weight-medium",
        550..=649 => "weight-semi-bold",
        650..=749 => "weight-bold",
        750..=849 => "weight-extra-bold",
        _ => "weight-black",
    })
}

/// The font file for a family, as close to `weight` as it comes (upright).
/// For each script egui can't draw on its own, the first of these fonts that is installed.
/// Japanese variants come first among the CJK fonts; they cover Chinese and Korean too.
const FALLBACKS: &[&[&str]] = &[
    &["Noto Sans CJK JP", "Source Han Sans JP", "Noto Sans JP", "Source Han Sans", "Noto Sans CJK SC", "Noto Sans CJK KR", "WenQuanYi Zen Hei", "Droid Sans Fallback", "IPAGothic", "VL Gothic", "Takao Gothic", "Yu Gothic", "Meiryo", "MS Gothic", "Microsoft YaHei", "Hiragino Sans", "PingFang SC", "Arial Unicode MS"],
    &["Noto Sans Arabic", "Noto Naskh Arabic", "DejaVu Sans", "Segoe UI", "Geeza Pro"],
    &["Noto Sans Hebrew", "DejaVu Sans", "Segoe UI", "Arial Hebrew"],
    &["Noto Sans Thai", "Noto Sans Thai Looped", "Leelawadee UI", "Thonburi"],
    &["Noto Sans Devanagari", "Nirmala UI", "Kohinoor Devanagari"],
    &["Noto Sans Symbols 2", "DejaVu Sans", "Segoe UI Symbol"],
    &["Noto Sans Armenian", "Noto Serif Armenian", "DejaVu Sans"],
    &["Noto Sans Georgian", "Noto Serif Georgian", "DejaVu Sans"],
    &["Noto Sans Ethiopic", "Noto Serif Ethiopic"],
    &["Noto Sans Bengali", "Noto Serif Bengali"],
    &["Noto Sans Tamil", "Noto Serif Tamil"],
    &["Noto Sans Telugu", "Noto Serif Telugu"],
    &["Noto Sans Kannada", "Noto Serif Kannada"],
    &["Noto Sans Malayalam", "Noto Serif Malayalam"],
    &["Noto Sans Gujarati", "Noto Serif Gujarati"],
    &["Noto Sans Gurmukhi", "Noto Serif Gurmukhi"],
    &["Noto Sans Sinhala", "Noto Serif Sinhala"],
    &["Noto Sans Khmer", "Noto Serif Khmer"],
    &["Noto Sans Lao", "Noto Serif Lao"],
    &["Noto Sans Myanmar", "Noto Serif Myanmar"],
    &["Noto Serif Tibetan", "Noto Sans Tibetan"],
];

/// The installed fallback fonts, read once (a CJK font is tens of megabytes).
fn fallback_fonts() -> &'static [(String, Arc<egui::FontData>)] {
    static FONTS: OnceLock<Vec<(String, Arc<egui::FontData>)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut out: Vec<(String, Arc<egui::FontData>)> = Vec::new();
        for group in FALLBACKS {
            let Some(name) = group.iter().find(|n| has_family(n)) else { continue };
            let slot = format!("fallback-{name}");
            if out.iter().any(|(s, _)| *s == slot) {
                continue;
            }
            if let Some(fd) = load_family(name, 400) {
                out.push((slot, Arc::new(fd)));
            }
        }
        out
    })
}

fn has_family(name: &str) -> bool {
    faces().iter().any(|f| f.families.iter().any(|n| n == name))
}

/// The font file for a family, as close to `weight` as it comes (upright,
/// normal width when there is one). For a variable font, the weight is set on
/// its axis instead (in the font data's tweak).
fn load_family(name: &str, weight: u16) -> Option<egui::FontData> {
    let off = |f: &Face| if (f.weight.0..=f.weight.1).contains(&weight) { 0 } else { f.weight.0.abs_diff(weight).min(f.weight.1.abs_diff(weight)) };
    let face = faces().iter().filter(|f| f.families.iter().any(|n| n == name)).min_by_key(|f| (!f.upright, !f.normal_width, off(f)))?;
    let data = std::fs::read(&face.file).ok()?;
    let axis = weight_axis(&data, face.index);
    let mut fd = egui::FontData::from_owned(data);
    fd.index = face.index;
    if let Some((lo, hi)) = axis {
        fd.tweak.coords = egui::epaint::text::VariationCoords::new([("wght", f32::from(weight).clamp(lo, hi))]);
    }
    Some(fd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_names_have_glyphs_when_a_cjk_font_is_installed() {
        if !FALLBACKS[0].iter().any(|n| has_family(n)) {
            return; // nothing to fall back on here (e.g. a bare CI machine)
        }
        let ctx = egui::Context::default();
        apply_fonts(&ctx, ("", 400), ("", 400));
        ctx.run_pass(Default::default(), |_| {}).drop_without_applying_deltas();
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let id = FontId::new(14.0, family);
            assert!(ctx.fonts_mut(|f| f.has_glyphs(&id, "日本語のファイル 한글")));
        }
    }

    /// fontconfig's list of fonts, as `fc-list` gives it, read into faces.
    #[test]
    fn reading_fc_list() {
        let text = "SF Pro\t[0 215]\t0\t[30 150]\t\tTrue\t0\t/f/SF_Pro.ttf\n\
            SF Pro\t132\t0\t60\t\tFalse\t917504\t/f/SF_Pro.ttf\n\
            SF Mono\t200\t100\t100\t100\tFalse\t0\t/f/SF_Mono_BoldItalic.otf\n\
            Noto Sans CJK JP,Noto Sans CJK JP Medium\t100\t0\t100\t\tFalse\t2\t/f/NotoSansCJK-Medium.ttc\n\
            Misc Fixed\t80\t0\t100\t110\tFalse\t0\t/f/misc/6x13.pcf.gz\n\
            broken line\n";
        let faces = parse_fc_list(text);
        let face = |file: &str, families: &[&str], weight, variable, upright, mono, index| Face {
            families: families.iter().map(|f| f.to_string()).collect(),
            weight,
            variable: Some(variable),
            upright,
            normal_width: true,
            mono,
            file: PathBuf::from(file),
            index,
        };
        assert_eq!(
            faces,
            [
                // A variable font: every weight from thin to black (its named
                // instances, like the second line, aren't faces of their own;
                // nor are bitmap fonts, which egui can't draw).
                face("/f/SF_Pro.ttf", &["SF Pro"], (100, 900), true, true, false, 0),
                face("/f/SF_Mono_BoldItalic.otf", &["SF Mono"], (700, 700), false, false, true, 0),
                face("/f/NotoSansCJK-Medium.ttc", &["Noto Sans CJK JP", "Noto Sans CJK JP Medium"], (500, 500), false, true, false, 2),
            ]
        );
    }

    #[test]
    fn variable_fonts_have_weights() {
        // Any installed font with a weight axis will do; a bare CI machine may have none.
        let axis = |f: &Face| std::fs::read(&f.file).ok().and_then(|d| weight_axis(&d, f.index));
        let Some(name) = faces().iter().filter(|f| f.variable != Some(false)).find(|f| axis(f).is_some_and(|(lo, hi)| lo <= 400.0 && hi >= 700.0)).and_then(|f| f.families.first()).cloned() else {
            return;
        };
        let weights = font_weights(&name);
        assert!(weights.contains(&400) && weights.contains(&700), "{name}: {weights:?}");
        let width = |weight| {
            let ctx = egui::Context::default();
            apply_fonts(&ctx, (&name, weight), ("", 400));
            ctx.run_pass(Default::default(), |_| {}).drop_without_applying_deltas();
            ctx.fonts_mut(|f| f.layout_no_wrap("Wide and heavy".into(), FontId::proportional(20.0), Color32::WHITE).size().x)
        };
        assert_ne!(width(400), width(700), "{name}: bold should be drawn differently");
    }

    #[test]
    fn dialogs_follow_the_scheme_not_the_desktop() {
        use crate::settings::Settings;
        for (desktop, scheme, dark) in [(egui::Theme::Light, "Duopane Dark", true), (egui::Theme::Dark, "Duopane Light", false)] {
            let ctx = egui::Context::default();
            // Not known yet when the colours are set up (so egui guesses the
            // other one); the first frame brings the desktop's own setting.
            let guess = if desktop == egui::Theme::Light { egui::Theme::Dark } else { egui::Theme::Light };
            ctx.options_mut(|o| o.fallback_theme = guess);
            let s = Settings { color_scheme: scheme.into(), ..Settings::default() };
            apply(&ctx, &s);
            // What a frame draws with, after the desktop has said what it likes.
            let mut input = egui::RawInput { system_theme: Some(desktop), ..Default::default() };
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
            let mut seen = None;
            ctx.run_ui(input, |ui| seen = Some(ui.visuals().dark_mode)).drop_without_applying_deltas();
            assert_eq!(seen, Some(dark), "{scheme} on a {desktop:?} desktop");
        }
    }

    #[test]
    fn own_file_types() {
        use crate::settings::{FileTypeColor, Settings};
        let ctx = egui::Context::default();
        let mut s = Settings {
            file_type_colors: vec![
                FileTypeColor { extensions: ".blend, FBX".into(), color: "#123456".into() },
                FileTypeColor { extensions: "tar.zst Makefile png".into(), color: "#abcdef".into() },
                FileTypeColor { extensions: "".into(), color: "#ffffff".into() },
            ],
            ..Settings::default()
        };
        apply(&ctx, &s);
        let own = |n| name_color(n, false);
        assert_eq!(own("scene.BLEND"), Some(hex(0x123456)));
        assert_eq!(own("model.fbx"), Some(hex(0x123456)));
        assert_eq!(own("backup.tar.zst"), Some(hex(0xabcdef)));
        assert_eq!(own("Makefile"), Some(hex(0xabcdef)));
        // Your own types win over the built-in kinds; the rest keep theirs.
        assert_eq!(own("photo.png"), Some(hex(0xabcdef)));
        assert_eq!(own("photo.jpg"), file_color(crate::filetypes::Category::Picture));
        assert_eq!(own("data.xyz"), None);
        s.color_file_types = false;
        apply(&ctx, &s);
        assert_eq!(own("scene.blend"), None, "colouring turned off");
    }

    /// In every built-in scheme, buttons, check boxes and text boxes can be
    /// told from the dialog behind them; colours that already could are kept.
    #[test]
    fn widgets_stand_apart_from_dialogs() {
        for sc in crate::schemes::all().iter().filter(|s| s.file.is_none()) {
            let th = &sc.theme;
            let (button, boxes, field) = widget_colours(th);
            assert!(contrast(button, th.header) >= WIDGET_CONTRAST, "{}: buttons", sc.name);
            assert!(contrast(boxes, th.header) >= BOX_CONTRAST, "{}: check boxes", sc.name);
            assert!(contrast(boxes, th.text) >= MARK_CONTRAST, "{}: check marks", sc.name);
            // Text boxes only go as far as white or black.
            assert!(contrast(field, th.header) >= WIDGET_CONTRAST || field == Color32::WHITE || field == Color32::BLACK, "{}: text boxes", sc.name);
            if contrast(th.cursor_inactive, th.header) >= WIDGET_CONTRAST {
                assert_eq!(button, th.cursor_inactive, "{}", sc.name);
            }
        }
        let c = Color32::from_rgb(0x50, 0x50, 0x50);
        assert_eq!(stand_apart(c, Color32::BLACK, Color32::WHITE, 1.25), c, "already apart");
    }
}
