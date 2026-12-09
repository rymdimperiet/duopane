//! Sorting names the way people expect: numbers by value, and letters by the language's own order.

use super::*;

impl Pane {
    pub fn set_sort(&mut self, key: SortKey) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = true;
        }
        // A second sort by the same thing would do nothing.
        if self.then.is_some_and(|(k, _)| k == key) {
            self.then = None;
        }
        self.apply_view();
        self.scroll_to_cursor = true;
    }

    /// Sets the second sort: first ascending, then reversed, then off. Picking
    /// what the list is already sorted by turns it off.
    pub fn set_then_sort(&mut self, key: SortKey) {
        self.then = match self.then {
            _ if key == self.sort => None,
            Some((k, true)) if k == key => Some((key, false)),
            Some((k, false)) if k == key => None,
            _ => Some((key, true)),
        };
        self.apply_view();
        self.scroll_to_cursor = true;
    }

    /// The "Sort names" setting changed: names go in the new order.
    pub fn resort_names(&mut self) {
        sort_by_name(&mut self.all);
        self.apply_view();
    }
}

/// Puts entries in name order (see `natural_cmp`), the order `apply_view`
/// builds every other one on. Done on the reading thread, as it takes a while
/// for a big flat view.
pub(super) fn sort_by_name(all: &mut Vec<Entry>) {
    let lang = collation();
    let mut keyed: Vec<(NameKey, Entry)> = std::mem::take(all).into_iter().map(|e| (NameKey::new(&e.name, lang), e)).collect();
    keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    *all = keyed.into_iter().map(|(_, e)| e).collect();
}

/// Name order, as people expect it rather than by character codes:
/// - case doesn't matter, and "file2" comes before "file10";
/// - accents don't count: "Éric" sorts with the E's;
/// - punctuation and symbols are skipped: "“Weird Al”" sorts under W;
/// - Å, Ä, Ö (and Æ, Ø) go after Z in Swedish, Finnish, Danish and Norwegian,
///   following the "Sort names" setting, which by default follows the
///   system's language; elsewhere they're A and O.
///
/// Names that only differ in what's ignored are then put in the plain order, so
/// the order is always the same.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let lang = collation();
    NameKey::new(a, lang).cmp(&NameKey::new(b, lang)).then_with(|| a.cmp(b))
}

/// What a name sorts by (see `natural_cmp`), made once so a long list can be
/// sorted without making it again for every comparison.
pub(super) struct NameKey {
    key: Vec<char>,
    lower: Vec<char>,
}

impl NameKey {
    fn new(name: &str, lang: Collation) -> NameKey {
        NameKey { key: sort_key(name, lang), lower: name.to_lowercase().chars().collect() }
    }

    fn cmp(&self, other: &NameKey) -> Ordering {
        natural(&self.key, &other.key).then_with(|| natural(&self.lower, &other.lower))
    }
}

/// How letters beyond A–Z are ordered (the "Sort names" setting).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Collation {
    /// Accents dropped: Å Ä → A, Ö Ø → O.
    Plain,
    /// Swedish and Finnish: … X Y Z Å Ä Ö (Æ as Ä, Ø as Ö, Ü as Y).
    Swedish,
    /// Danish and Norwegian: … X Y Z Æ Ø Å (Ä as Æ, Ö as Ø, Ü as Y).
    Danish,
}

impl Collation {
    pub const ALL: [Collation; 3] = [Collation::Plain, Collation::Swedish, Collation::Danish];

    pub fn label(self) -> String {
        match self {
            Collation::Plain => tr!("sort-plain"),
            Collation::Swedish => tr!("sort-swedish"),
            Collation::Danish => tr!("sort-danish"),
        }
    }

    /// The order the system's language (LC_ALL, LC_COLLATE, LANG) asks for.
    pub fn system() -> Collation {
        static LANG: std::sync::OnceLock<Collation> = std::sync::OnceLock::new();
        *LANG.get_or_init(|| {
            let lang = ["LC_ALL", "LC_COLLATE", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).unwrap_or_default();
            collation_for(&lang)
        })
    }
}

/// The order chosen in the settings: 0 follows the system, else 1 + index in `Collation::ALL`.
/// Kept here rather than passed around because names are compared in many places.
pub(super) static CHOSEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Sets the name order (None: follow the system's language). Panes need `apply_view` to re-sort.
pub fn set_collation(c: Option<Collation>) {
    let n = c.map_or(0, |c| 1 + Collation::ALL.iter().position(|&x| x == c).unwrap_or(0) as u8);
    CHOSEN.store(n, std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn collation() -> Collation {
    match CHOSEN.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Collation::system(),
        n => Collation::ALL[(n as usize - 1).min(2)],
    }
}

pub(super) fn collation_for(lang: &str) -> Collation {
    match lang.split(['_', '.', '@', '-']).next().unwrap_or("") {
        "sv" | "fi" => Collation::Swedish,
        "da" | "nb" | "nn" | "no" => Collation::Danish,
        _ => Collation::Plain,
    }
}

/// The letters and digits of a name, in lower case without accents. Letters
/// that come after z are given the codes just past 'z' (punctuation, which
/// lives there in ASCII, has been dropped by then).
pub(super) fn sort_key(name: &str, lang: Collation) -> Vec<char> {
    const AFTER_Z: [char; 3] = ['{', '|', '}'];
    let mut out = Vec::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        if !c.is_alphanumeric() && !c.is_whitespace() {
            continue;
        }
        let nordic = match (lang, c) {
            (Collation::Swedish, 'å') => Some(AFTER_Z[0]),
            (Collation::Swedish, 'ä' | 'æ') => Some(AFTER_Z[1]),
            (Collation::Swedish, 'ö' | 'ø') => Some(AFTER_Z[2]),
            (Collation::Danish, 'æ' | 'ä') => Some(AFTER_Z[0]),
            (Collation::Danish, 'ø' | 'ö') => Some(AFTER_Z[1]),
            (Collation::Danish, 'å') => Some(AFTER_Z[2]),
            (Collation::Swedish | Collation::Danish, 'ü') => Some('y'),
            _ => None,
        };
        if let Some(n) = nordic {
            out.push(n);
            continue;
        }
        match base_letters(c) {
            Some(base) => out.extend(base.chars()),
            None => out.push(c),
        }
    }
    out
}

/// The plain letters an accented Latin letter (lower case) sorts as.
pub(super) fn base_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

/// Compares character by character, but runs of digits by their value.
pub(super) fn natural(a: &[char], b: &[char]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    loop {
        match (a.get(i), b.get(j)) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (si, sj) = (i, j);
                while a.get(i).is_some_and(char::is_ascii_digit) {
                    i += 1;
                }
                while b.get(j).is_some_and(char::is_ascii_digit) {
                    j += 1;
                }
                let trim = |d: &[char]| d.iter().skip_while(|c| **c == '0').copied().collect::<Vec<_>>();
                let (ta, tb) = (trim(&a[si..i]), trim(&b[sj..j]));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(&tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(y);
                }
                i += 1;
                j += 1;
            }
        }
    }
}
