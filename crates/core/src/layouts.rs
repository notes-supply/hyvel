//! Hyvel's built-in layouts, as one screen of data: letters, symbols, more
//! symbols, text editing and the number pad. Every layer shares base's
//! frame: the switch, comma, space, period and Enter in its bottom row, and
//! Shift (or the row's switch) and Backspace beside the row above. A
//! letter's hold menu offers its quick symbol, then its shortcut action,
//! then accents. The split arrangement for a wide screen is the same keys in
//! two thumb halves. Where each character family comes from:
//! `docs/key-alternatives.md`.

use crate::action::Action;
use crate::layout::{Layer, ResolvedKey};

/// The number row (also the keypad's digits): each digit's menu starts with
/// its shifted symbol (US QWERTY) and that symbol's family, then LatinIME's
/// numeric variants of the digit.
const DIGITS: [&str; 10] = [
    "1 ! ¡ ¹ ½ ⅓ ¼ ⅛",
    "2 @ ² ⅔",
    "3 # № ³ ¾ ⅜",
    "4 $ ¢ £ € ¥ ₱ ⁴",
    "5 % ‰ ⅝",
    "6 ^ ↑ ↓ ← →",
    "7 & ⅞",
    "8 * † ‡ ★",
    "9 ( < { [",
    "0 ) > } ] ⁿ ∅",
];

/// A key from its tap and hold menu, separated by spaces.
#[expect(
    clippy::expect_used,
    reason = "built-in data; every layer is resolved in tests"
)]
fn k(spec: &str) -> ResolvedKey {
    let mut parts = spec.split(' ');
    let action = |s: &str| Action::parse(s).expect("built-in key");
    ResolvedKey {
        tap: action(parts.next().unwrap_or_default()),
        tap_shifted: None,
        hold: None,
        label: None,
        width: 1.0,
        alts: parts.map(action).collect(),
        alt_columns: None,
    }
}

fn keys(specs: &[&str]) -> Vec<ResolvedKey> {
    specs.iter().map(|s| k(s)).collect()
}

impl ResolvedKey {
    fn w(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    fn named(mut self, label: &str) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Space: drag sideways to move the cursor; a tap types a space.
    fn cursor(mut self) -> Self {
        self.hold = Some(Action::Cursor);
        self
    }
}

type Rows = Vec<Vec<ResolvedKey>>;

fn digit(d: usize) -> ResolvedKey {
    k(DIGITS[(d + 9) % 10]).w(7.0 / 3.0)
}

/// Centre, left, up, right, down. Keep the middle column within either
/// thumb's reach on a split keyboard.
fn kana(split: bool) -> Rows {
    let mut rows = vec![
        vec![
            k("kana-toggle").named("ABC"),
            k("あ い う え お"),
            k("か き く け こ"),
            k("さ し す せ そ"),
            k("backspace"),
        ],
        keys(&[
            "left",
            "た ち つ て と",
            "な に ぬ ね の",
            "は ひ ふ へ ほ",
            "right",
        ]),
        vec![
            k("emoji settings"),
            k("ま み む め も"),
            k("や 「 ゆ 」 よ"),
            k("ら り る れ ろ"),
            k("space").named("空白").cursor(),
        ],
        vec![
            k("layer:sym").named("?123"),
            k("゛").named("小゛゜"),
            k("わ を ん ー 〜"),
            k("、 。 ？ ！ …"),
            k("enter"),
        ],
    ];
    for row in &mut rows {
        row[0].width = 1.55;
        row[4].width = 1.55;
        for key in &mut row[1..4] {
            key.width = if split { 1.725 } else { 2.3 };
        }
        if split {
            row.insert(2, row[2].clone());
        }
    }
    rows
}

fn stock() -> Vec<(&'static str, Rows)> {
    let to = |layer: &str, label: &str| k(&format!("layer:{layer}")).named(label).w(1.5);
    let space = || k("space").cursor().w(4.0);
    let wide = |tap: &str| k(tap).w(1.5);
    // Split the last 2½ cells evenly. Give a missed period more room
    // before it hits Send, without moving Space or the keypad's zero.
    let corner = |spec: &str| k(spec).w(1.25);
    let framed = |first: ResolvedKey, middle: &[&str]| {
        [vec![first], keys(middle), vec![wide("backspace")]].concat()
    };
    vec![
        (
            "base",
            vec![
                keys(&[
                    "q %",
                    "w \\",
                    "e | é è ê ë ē",
                    "r =",
                    "t [",
                    "y ] redo",
                    "u < ú û ü ù ū",
                    "i > í î ï ī ì",
                    "o { ó ô ö ò œ ø ō õ",
                    "p } å",
                ]),
                keys(&[
                    "a @ select-all à á â ä æ ã å ā",
                    "s # ß",
                    "d $",
                    "f _",
                    "g &",
                    "h -",
                    "j +",
                    "k ( ö",
                    "l ) ä",
                ]),
                framed(
                    wide("shift"),
                    &[
                        "z * undo",
                        "x \" cut",
                        "c ' copy ç",
                        "v : paste",
                        "b ;",
                        "n ! ñ",
                        // hex's two layouts' symbols for m: Gboard's ? and SwiftKey's /.
                        "m ? /",
                    ],
                ),
                vec![
                    to("sym", "?123"),
                    k(", settings"),
                    k("emoji"),
                    space(),
                    // The period's own … (as on the symbol pages), then
                    // LatinIME's punctuation, in three rows of six.
                    ResolvedKey {
                        alt_columns: Some(6),
                        ..corner(". … , ? ! # ) ( / ; ' @ : - \" + % &")
                    },
                    corner("enter"),
                ],
            ],
        ),
        (
            "sym",
            vec![
                // The letters' top-row quick symbols, in their order; the
                // number row takes this row's place when it is off.
                keys(&[
                    "% ‰",
                    "\\",
                    "|",
                    "= ≠ ≈ ∞",
                    "[",
                    "]",
                    "< ‹ ≤ «",
                    "> › ≥ »",
                    "{",
                    "}",
                ]),
                keys(&[
                    "@",
                    "# №",
                    "$ ¢ £ € ¥ ₱",
                    "_",
                    "&",
                    "- _ – — ·",
                    "+ ±",
                    "( < { [",
                    ") > } ]",
                    "/",
                ]),
                framed(
                    to("sym2", "=\\<"),
                    &[
                        "* † ‡ ★",
                        "\" „ “ ” « »",
                        "' ‚ ‘ ’ ‹ ›",
                        ":",
                        ";",
                        "! ¡",
                        "? ¿ ‽",
                    ],
                ),
                vec![
                    to("base", "ABC"),
                    k(","),
                    k("layer:num").named("123"),
                    space(),
                    corner(". …"),
                    corner("enter"),
                ],
            ],
        ),
        (
            "sym2",
            vec![
                keys(&[
                    "~",
                    "`",
                    "|",
                    "• ♪ ♥ ♠ ♦ ♣",
                    "√",
                    "π Π",
                    "÷",
                    "×",
                    "¶ §",
                    "∆",
                ]),
                keys(&[
                    "£",
                    "¢",
                    "€",
                    "¥",
                    "^ ↑ ↓ ← →",
                    "° ′ ″",
                    "= ≠ ≈ ∞",
                    "{",
                    "}",
                    "> › ≥ »",
                ]),
                framed(to("sym", "?123"), &["\\", "©", "®", "™", "℅", "[", "]"]),
                vec![
                    to("base", "ABC"),
                    k(","),
                    k("< ‹ ≤ «"),
                    space(),
                    corner(". …"),
                    corner("enter"),
                ],
            ],
        ),
        (
            // Text editing: the toolbar's tool, or (screen readers) space's action.
            "nav",
            vec![
                keys(&["esc", "tab", "home", "up", "end", "page-up", "undo", "redo"]),
                keys(&[
                    "ctrl",
                    "word-left",
                    "left",
                    "down",
                    "right",
                    "word-right",
                    "page-down",
                    "select-word",
                ]),
                framed(
                    wide("shift"),
                    &[
                        "alt",
                        "switch-ime",
                        "select-all",
                        "cut",
                        "copy",
                        "paste",
                        "delete",
                    ],
                ),
                vec![
                    to("base", "abc"),
                    k("settings"),
                    k("emoji"),
                    k("space").w(4.0),
                    corner("clipboard"),
                    corner("enter"),
                ],
            ],
        ),
        (
            // The keypad: the digits beside the operators + - * / ( ), the
            // last four on one key. Its first row (brackets, / and : for
            // dates and times) shows only with the number row.
            "num",
            vec![
                keys(&["(", ")", "/", ":"])
                    .into_iter()
                    .map(|k| k.w(2.5))
                    .collect(),
                vec![k("+").w(1.5), digit(1), digit(2), digit(3), wide("%")],
                vec![k("-").w(1.5), digit(4), digit(5), digit(6), wide("=")],
                vec![
                    to("sym", "!?#"),
                    digit(7),
                    digit(8),
                    digit(9),
                    wide("backspace"),
                ],
                vec![
                    to("base", "ABC"),
                    k(","),
                    k("* / ( )").w(4.0 / 3.0),
                    digit(0),
                    k("space").cursor().w(4.0 / 3.0),
                    corner("."),
                    corner("enter"),
                ],
            ],
        ),
    ]
}

/// Split the arranged keyboard, keeping the same outer controls, punctuation
/// and hold actions. Share the centre of odd letter rows (QWERTY G and V).
/// Each half has room for four letters and a wide Shift or Backspace.
fn split(layers: &mut [(&'static str, Rows)]) {
    let base = &mut layers[0].1;
    for row in &mut base[..3] {
        if row.len() % 2 == 1 {
            let mid = row.len() / 2;
            row.insert(mid, row[mid].clone());
        }
    }
    fit(&mut base[0], 10.0);
    fit(&mut base[1], 10.0);
    // Keep room for Shift and Backspace even on longer rows.
    let lower = &mut base[2];
    let end = lower.len() - 1;
    for key in &mut lower[1..end] {
        key.width = 8.0 / (end - 1) as f32;
    }
    for (_, rows) in &mut layers[..4] {
        let space = rows[3].remove(3);
        rows[3].splice(3..3, [space.clone().w(2.0), space.w(3.0)]);
    }

    // Keep 1–9 together on the right, with 0 centred below 2, 5 and 8.
    let pad = &mut layers[4].1;
    for key in &mut pad[0] {
        key.width = 2.75;
    }
    for row in &mut pad[1..4] {
        for digit in &mut row[1..4] {
            digit.width = 4.0 / 3.0;
        }
    }
    for (row, extra) in pad[1..3].iter_mut().zip(["(", ")"]) {
        row[0].width = 2.75;
        row.insert(1, k(extra).w(2.75));
    }
    let multiply = pad[4].remove(2);
    pad[3].splice(1..1, [multiply.w(2.0), k("/").w(2.0)]);
    let space = pad[4].remove(3);
    pad[4].splice(2..3, [space.clone().w(3.0), space.w(1.0), digit(0).w(2.0)]);
}

pub const ARRANGEMENTS: [&str; 7] = [
    "qwerty", "qwertz", "azerty", "spanish", "colemak", "workman", "dvorak",
];

/// Non-Latin writing systems always need their own keys. Latin layouts
/// follow the language by default, with manual layouts still available.
fn letter_rows(code: &str, arrangement: &str) -> Option<[&'static str; 3]> {
    Some(match code {
        "ru" => ["йцукенгшщзх", "фывапролджэ", "ячсмитьбю"],
        "uk" => ["йцукенгшщзхї", "фівапролджєʼ", "ячсмитьбюґ"],
        "el" => ["ςερτυθιοπ´", "ασδφγηξκλ", "ζχψωβνμ"],
        "ar" => ["ضصثقفغعهخحج", "شسيبلاتنمكة", "ءظطذدزروى"],
        "ja" => ["qwertyuiop", "asdfghjkl-", "zxcvbnm"],
        "zh" => ["qwertyuiop", "asdfghjkl'", "zxcvbnm"],
        "ko" => [
            "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ",
            "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ",
            "ㅋㅌㅊㅍㅠㅜㅡ",
        ],
        "cs" | "sk" if arrangement == "qwerty" => ["qwertyuiop", "asdfghjkl´", "zxcvbnmˇ"],
        _ => match if arrangement == "auto" {
            code
        } else {
            arrangement
        } {
            "de" => ["qwertzuiopü", "asdfghjklöä", "yxcvbnm"],
            "sv" => ["qwertyuiopå", "asdfghjklöä", "zxcvbnm"],
            "nb" => ["qwertyuiopå", "asdfghjkløæ", "zxcvbnm"],
            "tr" => ["qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç"],
            "fr-CA" => ["qwertyuiop", "asdfghjkl'", "zxcvbnm"],
            "fr-CH" => ["qwertzuiop", "asdfghjkl'", "yxcvbnm"],
            "cs" | "sk" => ["qwertzuiop", "asdfghjkl´", "yxcvbnmˇ"],
            "qwertz" | "hu" | "sr-Latn" => ["qwertzuiop", "asdfghjkl", "yxcvbnm"],
            "azerty" | "fr" => ["azertyuiop", "qsdfghjklm", "wxcvbn'"],
            "spanish" | "es" => ["qwertyuiop", "asdfghjklñ", "zxcvbnm"],
            "colemak" => ["qwfpgjluy;", "arstdhneio", "zxcvbkm"],
            "workman" => ["qdrwbjfup;", "ashtgyneoi", "zxmcvkl"],
            "dvorak" => ["',.pyfgcrl", "aoeuidhtns", "qjkxbmwvz"],
            _ => return None,
        },
    })
}

// Extra hold choices from Hex. Keep each existing quick symbol and edit
// action. Menus are resolved once when building a keyboard.
fn accents(rows: &mut Rows, code: &str) {
    let choices = match code {
        "pl" => "aą cć eę lł nń oó sś zżź",
        "cs" | "sk" => "aáä cč dď eěé ií lľĺ nň oóô rřŕ sš tť uúů yý zž ˇ˚",
        "hu" => "aá eé ií oóöő uúüű",
        "ro" => "aăâ iî sș tț",
        "sr-Latn" => "cčć dđ sš zž",
        "nl" => "eëéè iïí oöó uüú",
        "tr" => "cç gğ iıî ıi oö sş uüû aâ",
        "ru" => "её ьъ",
        "uk" => "ії гґ ʼ'’",
        "el" => "εέ υύϋΰ ιίϊΐ οό αά σς ηή κϗ ωώ",
        "ar" => "اأإآ يئ ىئ وؤ هة ءأإؤئ",
        "de" => "aä oö uü sß",
        "nb" => "aåæ oø",
        _ => return,
    };
    for key in rows[..3].iter_mut().flatten() {
        let Action::Text(tap) = &key.tap else {
            continue;
        };
        if code == "ar" && tap == "ل" {
            key.alts.push(Action::Text("لا".into()));
        }
        let Some(options) = choices
            .split(' ')
            .find_map(|s| s.strip_prefix(tap.as_str()))
        else {
            continue;
        };
        let index = usize::from(!key.alts.is_empty());
        for c in options.chars().rev() {
            let item = Action::Text(c.into());
            key.alts.retain(|a| a != &item);
            key.alts.insert(index.min(key.alts.len()), item);
        }
    }
}

/// Eastern Arabic digits and punctuation. A hold still offers the Latin key.
fn arabic(rows: &mut Rows) {
    for key in rows.iter_mut().flatten() {
        let Action::Text(s) = &key.tap else { continue };
        let local = match s.as_str() {
            "," => '،',
            ";" => '؛',
            "?" => '؟',
            _ => {
                let Some(i) = "0123456789".find(s.as_str()).filter(|_| s.len() == 1) else {
                    continue;
                };
                char::from_u32('٠' as u32 + i as u32).unwrap_or('٠')
            }
        };
        let old = std::mem::replace(&mut key.tap, Action::Text(local.into()));
        key.alts.push(old);
    }
}

fn fit(row: &mut [ResolvedKey], units: f32) {
    if row.len() as f32 > units {
        let width = units / row.len() as f32;
        for key in row {
            key.width = width;
        }
    }
}

/// Move whole keys, including editing actions and accents.
fn arrange(rows: &mut Rows, code: &str, name: &str) {
    let Some(order) = letter_rows(code, name) else {
        return;
    };
    let stock = rows.clone();
    let key = |c: char| match c {
        ';' => k("; :"),
        '\'' => k("' \" ’"),
        ',' => k(", <"),
        '.' => k(". >"),
        'ñ' => k("ñ n"),
        '-' => k("- '"),
        _ => stock
            .iter()
            .flatten()
            .find(|k| matches!(&k.tap, Action::Text(s) if s.starts_with(c)))
            .cloned()
            .unwrap_or_else(|| k(&c.to_string())),
    };
    rows[0] = order[0].chars().map(key).collect();
    rows[1] = order[1].chars().map(key).collect();
    let mut bottom: Vec<_> = order[2].chars().map(key).collect();
    fit(&mut rows[0], 10.0);
    fit(&mut rows[1], 10.0);
    fit(&mut bottom, 7.0);
    let end = rows[2].len() - 1;
    rows[2].splice(1..end, bottom);
}

/// Only punctuation sequences can become shortcuts. Text never names an
/// action, and a field can't save prose or an arbitrary macro here.
pub fn valid_shortcut(key: &str, text: &str) -> bool {
    let Some((layer, original)) = key.split_once(':') else {
        return false;
    };
    let mut chars = original.chars();
    let Some(c) = chars.next() else {
        return false;
    };
    chars.next().is_none()
        && match layer {
            "base" => c.is_ascii_lowercase() || c == 'ñ',
            "sym" | "sym2" => c.is_ascii_punctuation() || "•√π÷×¶∆£¢€¥°©®™℅".contains(c),
            _ => false,
        }
        && (1..=3).contains(&text.len())
        && text.bytes().all(|c| c.is_ascii_punctuation())
}

fn shortcut_id(layer: &str, key: &ResolvedKey) -> Option<String> {
    let Action::Text(text) = &key.tap else {
        return None;
    };
    let id = format!("{layer}:{text}");
    valid_shortcut(&id, "!").then_some(id)
}

/// Return the same compact rows the keyboard resolves, without user edits.
/// The editor shows the original key alongside each assignment.
pub fn editable(cfg: &crate::config::Config, layer: &str) -> Vec<Vec<(String, String)>> {
    let mut defaults = cfg.clone();
    defaults.shortcuts.clear();
    let Some(page) = configured(&defaults, false)
        .into_iter()
        .find(|l| l.id == layer)
    else {
        return vec![];
    };
    page.rows
        .iter()
        .take(page.rows.len() - 1)
        .filter_map(|row| {
            let keys: Vec<_> = row
                .iter()
                .filter_map(|key| {
                    let id = shortcut_id(layer, key)?;
                    let original = if layer == "base" {
                        key.alts.first()?.label()
                    } else {
                        key.tap.label()
                    };
                    Some((id, original))
                })
                .collect();
            (!keys.is_empty()).then_some(keys)
        })
        .collect()
}

#[cfg(test)]
pub fn layers(number_row: bool, split: bool) -> Vec<Layer> {
    configured(
        &crate::config::Config {
            number_row,
            ..Default::default()
        },
        split,
    )
}

pub fn configured(cfg: &crate::config::Config, split_halves: bool) -> Vec<Layer> {
    configured_for(
        cfg,
        split_halves,
        crate::predict::LangMode::initial(cfg).layout(),
    )
}

pub(crate) fn configured_for(
    cfg: &crate::config::Config,
    split_halves: bool,
    code: &str,
) -> Vec<Layer> {
    let number_row = cfg.number_row;
    let mut layers = stock();
    let base = &mut layers[0].1;
    arrange(base, code, &cfg.arrangement);
    accents(base, code);
    if !number_row {
        // Put the shortcuts on the original letters before duplicating a
        // centre key, so each copy gets the same hold menu.
        for (key, d) in base[0].iter_mut().zip("1234567890".chars()) {
            let digit = Action::Text(d.into());
            if let Some(first) = key
                .alts
                .first_mut()
                .filter(|a| matches!(a, Action::Text(t) if t.is_ascii()))
            {
                *first = digit;
            } else {
                key.alts.insert(0, digit);
            }
        }
    }
    if split_halves {
        split(&mut layers);
    }
    if code == "ja" && cfg.kana_flick {
        layers.push(("kana", kana(split_halves)));
    }
    let digits = || DIGITS.iter().map(|d| k(d)).collect::<Vec<_>>();
    let mut resolved: Vec<_> = layers
        .into_iter()
        .map(|(id, mut rows)| {
            let mut source: Vec<Option<usize>> = (0..rows.len()).map(Some).collect();
            match id {
                "base" if number_row => {
                    let mut row = digits();
                    for key in &mut row {
                        key.tap_shifted = key.alts.first().map(Action::label);
                    }
                    rows.insert(0, row);
                    source.insert(0, None);
                }
                "sym" if !number_row => {
                    rows[0] = digits();
                    source[0] = None;
                }
                "sym" | "sym2" | "nav" | "kana" if number_row => {
                    rows.insert(0, digits());
                    source.insert(0, None);
                }
                "num" if !number_row => {
                    rows.remove(0);
                    source.remove(0);
                }
                _ => {}
            }
            if code == "ar" {
                arabic(&mut rows);
            }
            if !cfg.shortcuts.is_empty() && matches!(id, "base" | "sym" | "sym2") {
                let n = rows.len() - 1;
                for key in rows[..n].iter_mut().flatten() {
                    if let Some(slot) = shortcut_id(id, key)
                        && let Some(text) = cfg.shortcuts.get(&slot)
                    {
                        let mut first = Action::Text(text.clone());
                        if id != "base" {
                            if key.tap == first {
                                continue;
                            }
                            std::mem::swap(&mut first, &mut key.tap);
                            key.alts.retain(|k| k != &key.tap);
                        }
                        key.alts.retain(|k| k != &first);
                        key.alts.insert(0, first);
                    }
                }
            }
            Layer {
                id: id.into(),
                rows,
                number_row,
                source_rows: source,
            }
        })
        .collect();
    if code == "ja" && cfg.kana_flick {
        // Keep the user's shortcuts and arrangement for names and acronyms.
        let mut abc = resolved[0].clone();
        abc.id = "abc".into();
        for key in abc.rows.iter_mut().flatten() {
            if key.tap == Action::Emoji {
                *key = k("kana-toggle emoji");
            } else if key.tap == Action::Space {
                key.label = Some("ABC".into());
            }
        }
        resolved.push(abc);
    }
    resolved
}
