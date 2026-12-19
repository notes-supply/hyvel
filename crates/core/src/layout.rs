//! Resolved layers and key geometry. The same `Vec<KeyGeom>` drives Java
//! drawing, Rust hit-testing and the accessibility node bounds.
//!
//! Rows follow hex's (Gboard-measured) table by the screen's smallest
//! width: 47 dp keys every 58.9 dp from 400 dp, 40.3 every 50.3 from 360,
//! 37.7 every 48 below, 39 every 43 turned. Split halves have square thumb
//! cells (52 dp; 43 dp rows turned). Keys are 5.33 dp apart with 1.9 dp at
//! the sides and 6.25 dp under the bottom row. The keyboard-size setting
//! scales the row step (and the thumb pitch) and keeps the gaps. Cells tile
//! each row and keycaps are drawn inset by half the gaps, so a tap between
//! keycaps types the nearest key; so does one beside, above or below the rows.

use crate::action::Action;
use crate::config::KEYBOARD_HEIGHT;

#[derive(Clone, Debug)]
pub struct ResolvedKey {
    pub tap: Action,
    /// Text typed under manual Shift (the number row's symbols), not Caps Lock.
    pub tap_shifted: Option<String>,
    pub hold: Option<Action>,
    pub label: Option<String>,
    pub width: f32,
    /// The hold menu; its first entry is selected when it opens.
    pub alts: Vec<Action>,
    /// Columns of the hold menu (the period's punctuation panel); by
    /// default at most five, balanced across rows.
    pub alt_columns: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub id: String,
    pub rows: Vec<Vec<ResolvedKey>>,
    /// The first row is the number row (a shorter row, as Gboard's).
    pub number_row: bool,
    /// The built-in row each row comes from (`None`: the shared digits).
    pub(crate) source_rows: Vec<Option<usize>>,
}

impl Layer {
    /// The kana grid reuses alternatives for accessible directional picks.
    /// The number row has ordinary hold menus, even on this layer.
    pub(crate) fn flick_key(&self, row: usize, col: usize) -> bool {
        self.id == "kana" && self.source_row(row).is_some() && self.rows[row][col].alts.len() == 4
    }

    /// The built-in row a resolved row comes from; `None` for the number row.
    pub fn source_row(&self, row: usize) -> Option<usize> {
        self.source_rows.get(row).copied().flatten()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub width_px: u32,
    pub height_px: u32,
    pub density: f32,
}

/// The screen the keyboard is on (Android's smallest width and orientation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub smallest_width_dp: f32,
    pub landscape: bool,
}

#[derive(Clone, Debug)]
pub struct KeyGeom {
    /// Stable within a layout: layer, row and column packed together.
    pub id: u32,
    pub row: usize,
    pub col: usize,
    /// The key's cell: drawn (inset by the keycap gaps), exposed to
    /// accessibility and used to place hold menus. Keys tile their row.
    pub rect: Rect,
    /// Touch rectangle: the cell, extended to the keyboard's edges for the
    /// keys at its sides, top and bottom, so no margin is a dead strip.
    pub hit: Rect,
}

pub fn key_id(layer: usize, row: usize, col: usize) -> u32 {
    ((layer as u32) << 16) | ((row as u32) << 8) | col as u32
}

/// Beside the keys (each side), and between keycaps.
pub const SIDE_DP: f32 = 1.9;
pub const GAP_DP: f32 = 5.33;
/// Above the first row, which its touch area reaches into (Gboard's 2 dp).
pub const TOP_DP: f32 = 2.0;
/// A keyboard at least this wide splits (when split is on).
pub const SPLIT_WIDTH_DP: f32 = 600.0;
/// Split halves: a square key cell every 52 dp at most (8.3 mm: the cover
/// screen's 47 dp keycap plus the gap), so each half stays within
/// a thumb's reach from the screen's edge; at least 96 dp between halves.
pub const THUMB_PITCH_DP: f32 = 52.0;
pub const SPLIT_GAP_DP: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Compact,
    Split,
}

/// Use the actual IME width (it can span two apps). Turning a narrow
/// cover screen sideways does not turn it into an unfolded display.
pub fn can_split(width_dp: f32, screen: Option<Screen>) -> bool {
    width_dp >= SPLIT_WIDTH_DP
        && screen.is_none_or(|s| !s.landscape || s.smallest_width_dp >= SPLIT_WIDTH_DP)
}

/// Row heights in dp: the number row's step, every other row's, the gap
/// between a column's keycaps and the space under the bottom row; and the
/// split halves' widest key step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rows {
    pub digits: f32,
    pub letters: f32,
    pub gap: f32,
    pub bottom: f32,
    pub pitch: f32,
}

impl Rows {
    /// hex's `KeyRows`, `KeyboardHeight` and `withNumberRow`: the screen's
    /// rows, the size step scaling their step (the gaps stay), and with the
    /// number row the letters closing up to 95.6% of the step and the digits
    /// taking 89.2% of it (81.4% turned). The bottom row keeps its keycap;
    /// the step it gives up goes under it. Split portrait rows are the
    /// thumb pitch tall, so a thumb key is a square cell.
    pub fn new(screen: Screen, height: usize, number_row: bool, split: bool) -> Rows {
        let (step, key) = if screen.landscape {
            (43.0, 39.0)
        } else if split {
            (THUMB_PITCH_DP, THUMB_PITCH_DP - GAP_DP)
        } else if screen.smallest_width_dp >= 400.0 {
            (58.9, 47.0)
        } else if screen.smallest_width_dp >= 360.0 {
            (50.3, 40.3)
        } else {
            (48.0, 37.7)
        };
        let gap = step - key;
        let scale = height.clamp(KEYBOARD_HEIGHT.0, KEYBOARD_HEIGHT.1) as f32 / 100.0;
        let (step, pitch) = (step * scale, THUMB_PITCH_DP * scale);
        let bottom = if screen.landscape { 2.0 } else { 6.25 };
        if !number_row {
            return Rows {
                digits: step,
                letters: step,
                gap,
                bottom,
                pitch,
            };
        }
        let letters = step * 0.956;
        let gap = (letters - (step - gap)).max(2.0);
        let digits = step * if screen.landscape { 0.814 } else { 0.892 };
        Rows {
            digits,
            letters,
            gap,
            bottom: bottom + step - letters,
            pitch,
        }
    }

    fn row(&self, layer: &Layer, row: usize) -> f32 {
        if row == 0 && layer.number_row {
            self.digits
        } else {
            self.letters
        }
    }

    /// The layer's natural height in dp.
    pub fn height_dp(&self, layer: &Layer) -> f32 {
        TOP_DP
            + (0..layer.rows.len())
                .map(|r| self.row(layer, r))
                .sum::<f32>()
            + self.bottom
    }
}

fn units(row: &[ResolvedKey]) -> f32 {
    row.iter().map(|k| k.width).sum()
}

/// Lay out one layer in `bounds`. Compact rows share one key unit and are
/// centred; split rows put their halves against the outer edges, a thumb
/// pitch per key at most, and the two inner keys of a row reach half a key
/// into the middle. Rows are scaled to the height the keyboard got.
pub fn layout_layer(
    index: usize,
    layer: &Layer,
    bounds: &Bounds,
    rows: &Rows,
    mode: Mode,
) -> Vec<KeyGeom> {
    let d = bounds.density;
    let (full, height) = (bounds.width_px as f32, bounds.height_px as f32);
    let side = SIDE_DP * d;
    let width = (full - 2.0 * side).max(1.0);
    let max_units = layer.rows.iter().map(|r| units(r)).fold(1.0, f32::max);
    let split = mode == Mode::Split;
    let unit = if split {
        (rows.pitch * d).min((width - SPLIT_GAP_DP * d).max(1.0) / max_units)
    } else {
        width / max_units
    };
    let scale = (height - (TOP_DP + rows.bottom) * d).max(1.0)
        / ((rows.height_dp(layer) - TOP_DP - rows.bottom) * d).max(1.0);
    let last = layer.rows.len().saturating_sub(1);
    let mut out = Vec::new();
    let mut y = TOP_DP * d;
    for (ri, row) in layer.rows.iter().enumerate() {
        let h = rows.row(layer, ri) * d * scale;
        let total = units(row);
        let starts: Vec<f32> = row
            .iter()
            .scan(0.0, |u, k| {
                let s = *u;
                *u += k.width;
                Some(s)
            })
            .collect();
        // Split: the key starting nearest the row's middle begins the right half.
        let boundary = if split {
            starts
                .iter()
                .copied()
                .min_by(|a, b| (a - total / 2.0).abs().total_cmp(&(b - total / 2.0).abs()))
                .unwrap_or(0.0)
        } else {
            f32::INFINITY
        };
        // Preserve the half-key stagger of A and L under Q/W and O/P.
        // The outside margins still accept touches on those keys.
        let inset = if split && matches!(layer.id.as_str(), "base" | "abc") && ri + 2 == last {
            unit * 0.5
        } else {
            0.0
        };
        let row_start = out.len();
        for (ci, key) in row.iter().enumerate() {
            let s = starts[ci];
            let x = if s >= boundary {
                full - side - inset - (total - s) * unit
            } else if split {
                side + inset + s * unit
            } else {
                side + ((max_units - total) / 2.0 + s) * unit
            };
            let rect = Rect {
                x,
                y,
                w: key.width * unit,
                h,
            };
            let mut hit = rect;
            if ci == 0 {
                hit.w += hit.x;
                hit.x = 0.0;
            }
            if ci + 1 == row.len() {
                hit.w = full - hit.x;
            }
            if ri == 0 {
                hit.h += hit.y;
                hit.y = 0.0;
            }
            if ri == last {
                hit.h = height - hit.y;
            }
            out.push(KeyGeom {
                id: key_id(index, ri, ci),
                row: ri,
                col: ci,
                rect,
                hit,
            });
        }
        // A thumb that overshoots an inner key by up to half a key still
        // types it; the rest of the middle is inert.
        let inner = starts.iter().position(|&s| s >= boundary);
        if let Some(r) = inner.filter(|&r| r > 0).map(|r| row_start + r) {
            let (left, right) = (out[r - 1].rect, out[r].rect);
            let reach = (unit / 2.0).min((right.x - left.x - left.w) / 2.0).max(0.0);
            out[r - 1].hit.w += reach;
            out[r].hit.x -= reach;
            out[r].hit.w += reach;
        }
        y += h;
    }
    out
}

/// Find the key under a point. Points in the top/bottom padding snap to the
/// nearest row; points deep in the split middle or beyond a centred row hit
/// nothing.
pub fn hit_test(keys: &[KeyGeom], x: f32, y: f32) -> Option<usize> {
    if let Some(i) = keys.iter().position(|k| k.hit.contains(x, y)) {
        return Some(i);
    }
    let first = keys.first()?;
    let last = keys.last()?;
    let y = y.clamp(first.hit.y, last.hit.y + last.hit.h - 0.5);
    keys.iter().position(|k| k.hit.contains(x, y))
}

/// A hold menu's cells, in item order (placement: see [`popup_geometry`]).
/// Row 0 sits directly above the key and holds the first items; further
/// rows stack upwards. It never changes the keyboard's size.
#[derive(Clone, Debug, PartialEq)]
pub struct PopupGeom {
    pub cells: Vec<Rect>,
    pub cols: usize,
    pub rows: usize,
}

/// At most this many columns (then rows): LatinIME's
/// `config_max_more_keys_column`.
const POPUP_MAX_COLUMNS: usize = 5;

/// Columns for a menu of `n` entries before fitting it to the window (also
/// used by the settings app's static preview): at most five, reduced while
/// the partial top row would leave as many empty slots as there are rows
/// (6 entries: 2 rows of 3; 9: 5 + 4), as LatinIME's `MoreKeysKeyboard` does.
/// `fixed` (a key's `alt_columns`) wins.
pub fn popup_columns(n: usize, fixed: Option<usize>) -> usize {
    let n = n.max(1);
    if let Some(c) = fixed {
        return c.clamp(1, n);
    }
    let rows = n.div_ceil(POPUP_MAX_COLUMNS);
    let mut cols = n.min(POPUP_MAX_COLUMNS);
    let empty = |c: usize| (c - n % c) % c;
    while cols > 1 && empty(cols) >= rows {
        cols -= 1;
    }
    cols
}

/// Cells for a menu of `n` entries over `key`, inside `min_x..max_x` and
/// `min_y..max_y` (the keyboard surface plus the room above it), arranged
/// like AOSP LatinIME's `MoreKeysKeyboard` (Apache-2.0; behaviour, not
/// code): the first entry directly over the key, the
/// others of each row alternating right, left, right… outward (a side
/// that has no room is skipped), rows stacked upward from the key, a
/// partial top row shifted half a cell when its parity differs from the
/// full rows. Cells are key-sized; when the entries cannot all fit at that
/// size (a large key in a small layout) they shrink until they do, so every
/// entry is reachable without the keyboard changing size.
#[allow(clippy::too_many_arguments)]
pub fn popup_geometry(
    key: &Rect,
    unit_w: f32,
    n: usize,
    fixed_columns: Option<usize>,
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
) -> PopupGeom {
    let n = n.max(1);
    let (avail_w, avail_h) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
    let mut cell_w = unit_w.min(key.w).min(key.h).max(1.0);
    let mut cell_h = (key.h * 0.9).max(1.0);
    let fit = |w: f32, h: f32| {
        (
            ((avail_w / w).floor() as usize).max(1),
            ((avail_h / h).floor() as usize).max(1),
        )
    };
    let (mut fit_c, mut fit_r) = fit(cell_w, cell_h);
    while fit_c * fit_r < n && cell_h > 1.0 {
        cell_w = (cell_w * 0.9).max(1.0);
        cell_h = (cell_h * 0.9).max(1.0);
        (fit_c, fit_r) = fit(cell_w, cell_h);
    }
    let mut cols = popup_columns(n, fixed_columns).min(fit_c);
    if n.div_ceil(cols) > fit_r {
        cols = n.div_ceil(fit_r).min(fit_c);
    }
    let rows = n.div_ceil(cols);
    let top_n = n - (rows - 1) * cols;

    // Columns beside the key's own (the anchor): half each way, fewer on a
    // side without room; a side that fills its room exactly gives one
    // column to the other (the panel does not end flush with the key row).
    let key_cx = key.x + key.w / 2.0;
    let room_left = (((key_cx - cell_w / 2.0) - min_x) / cell_w)
        .floor()
        .max(0.0) as usize;
    let room_right = ((max_x - (key_cx + cell_w / 2.0)) / cell_w)
        .floor()
        .max(0.0) as usize;
    let want_left = (cols - 1) / 2;
    let (mut left, mut right) = if want_left > room_left {
        (room_left, cols - 1 - room_left)
    } else if cols - 1 - want_left > room_right {
        (
            cols - 1 - room_right.min(cols - 1),
            room_right.min(cols - 1),
        )
    } else {
        (want_left, cols - 1 - want_left)
    };
    if left == room_left && left > 0 {
        left -= 1;
        right += 1;
    }
    if right == room_right && right > 0 {
        left += 1;
        right -= 1;
    }
    // A partial top row whose parity differs is centred half a cell left.
    let top_shift = rows > 1 && top_n != 1 && cols % 2 != top_n % 2 && left > 0 && right > 0;

    // Column offset (in cells, 0 = over the key) of entry `k` of a row.
    let pos = |k: usize, left: usize, right: usize| -> i32 {
        let (mut r, mut l, mut placed, mut at) = (0usize, 0usize, 0usize, 0i32);
        while placed < k {
            if r < right {
                r += 1;
                at = r as i32;
                placed += 1;
                if placed == k {
                    break;
                }
            }
            if l < left {
                l += 1;
                at = -(l as i32);
                placed += 1;
            } else if r >= right {
                break; // no room either way (cannot happen: row ≤ cols)
            }
        }
        at
    };

    // Row 0 bottom at the key's top edge; moved down (over the key) only if
    // the space above is too small, and never below the surface.
    let mut bottom = key.y;
    let top = bottom - rows as f32 * cell_h;
    if top < min_y {
        bottom += min_y - top;
    }
    bottom = bottom.min(max_y);
    let anchor_x = key_cx - cell_w / 2.0;
    let mut cells: Vec<Rect> = (0..n)
        .map(|i| {
            let (r, k) = (i / cols, i % cols);
            let is_top = rows > 1 && r == rows - 1;
            let (l, shift) = if is_top && top_shift {
                (left - 1, -0.5)
            } else {
                (left, 0.0)
            };
            Rect {
                x: anchor_x + (pos(k, l, right) as f32 + shift) * cell_w,
                y: bottom - (r + 1) as f32 * cell_h,
                w: cell_w,
                h: cell_h,
            }
        })
        .collect();
    // Keep the whole panel inside the window.
    let lo = cells.iter().map(|c| c.x).fold(f32::MAX, f32::min);
    let hi = cells.iter().map(|c| c.x + c.w).fold(f32::MIN, f32::max);
    let dx = if lo < min_x {
        min_x - lo
    } else if hi > max_x {
        max_x - hi
    } else {
        0.0
    };
    for c in &mut cells {
        c.x += dx;
    }
    PopupGeom { cells, cols, rows }
}

/// The menu item under a finger at (x, y), or `None` when the finger has
/// left the menu (release then cancels). Rows are found by height (below
/// the menu down to half a key under the held key counts as the nearest
/// row), then the cell of that row under — or nearest to — the finger:
/// the drawn cells decide, whatever their order. Far to either side or
/// above cancels.
pub fn popup_select(g: &PopupGeom, key: &Rect, x: f32, y: f32) -> Option<usize> {
    let first = g.cells.first()?;
    let (cw, ch) = (first.w, first.h);
    let left = g.cells.iter().map(|c| c.x).fold(f32::MAX, f32::min);
    let right = g.cells.iter().map(|c| c.x + c.w).fold(f32::MIN, f32::max);
    let top = g.cells.iter().map(|c| c.y).fold(f32::MAX, f32::min);
    let bottom = first.y + ch;
    let floor = bottom.max(key.y + key.h * 1.5);
    if x < left - cw * 0.75 || x > right + cw * 0.75 || y < top - ch * 0.75 || y > floor {
        return None;
    }
    let row = (((bottom - y) / ch).floor().max(0.0) as usize).min(g.rows - 1);
    let range = row * g.cols..((row + 1) * g.cols).min(g.cells.len());
    range.min_by(|&a, &b| {
        let d = |i: usize| {
            let c = &g.cells[i];
            if x >= c.x && x < c.x + c.w {
                0.0
            } else {
                (x - (c.x + c.w / 2.0)).abs()
            }
        };
        d(a).total_cmp(&d(b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(x: f32) -> Rect {
        Rect {
            x,
            y: 200.0,
            w: 100.0,
            h: 120.0,
        }
    }

    /// Column offsets (in cells) of `cells[range]` from the key's centre.
    fn offsets(g: &PopupGeom, k: &Rect, range: std::ops::Range<usize>) -> Vec<f32> {
        let cx = k.x + k.w / 2.0;
        g.cells[range]
            .iter()
            .map(|c| ((c.x + c.w / 2.0 - cx) / c.w * 2.0).round() / 2.0)
            .collect()
    }

    #[test]
    fn popup_arranges_first_over_the_key_then_right_left_outward() {
        // Centre key, 4 entries: over the key, right, left, right.
        let k = key(450.0);
        let g = popup_geometry(&k, 100.0, 4, None, 0.0, 1000.0, -150.0, 320.0);
        assert_eq!((g.rows, g.cols), (1, 4));
        assert_eq!(offsets(&g, &k, 0..4), [0.0, 1.0, -1.0, 2.0]);
        assert_eq!(
            g.cells[0].y + g.cells[0].h,
            200.0,
            "row 0 sits on the key's top edge"
        );
        // 9 entries: 5 + 4; the partial top row (other parity) sits half a
        // cell left, its first entry again nearest the key.
        let g = popup_geometry(&k, 100.0, 9, None, 0.0, 1000.0, -300.0, 320.0);
        assert_eq!((g.rows, g.cols), (2, 5));
        assert_eq!(offsets(&g, &k, 0..5), [0.0, 1.0, -1.0, 2.0, -2.0]);
        assert_eq!(offsets(&g, &k, 5..9), [-0.5, 0.5, -1.5, 1.5]);
        assert!(g.cells[5].y < g.cells[0].y, "second row above the first");
        // Left edge: no room on the left, all entries go right.
        let k = key(0.0);
        let g = popup_geometry(&k, 100.0, 5, None, 0.0, 1000.0, -150.0, 320.0);
        assert_eq!(offsets(&g, &k, 0..5), [0.0, 1.0, 2.0, 3.0, 4.0]);
        // Right edge: all entries go left; inside the window.
        let k = key(900.0);
        let g = popup_geometry(&k, 100.0, 5, None, 0.0, 1000.0, -150.0, 320.0);
        assert_eq!(offsets(&g, &k, 0..5), [0.0, -1.0, -2.0, -3.0, -4.0]);
        assert!(g.cells.iter().all(|c| c.x >= 0.0 && c.x + c.w <= 1000.0));
        // One column of room on the left: right, left, then right only.
        let k = key(100.0);
        let g = popup_geometry(&k, 100.0, 5, None, 0.0, 1000.0, -150.0, 320.0);
        assert!(g.cells.iter().all(|c| c.x >= 0.0), "{:?}", g.cells);
        assert_eq!(
            offsets(&g, &k, 0..1),
            [0.0],
            "the first entry stays over the key"
        );
        // Not enough room above: moved down over the key, never out of the window.
        let g = popup_geometry(&key(450.0), 100.0, 9, None, 0.0, 1000.0, 150.0, 320.0);
        assert!(g.cells.iter().all(|c| c.y >= 150.0 - 0.01));
    }

    #[test]
    fn popup_selection_follows_the_drawn_cells_and_cancels_outside() {
        let k = key(450.0);
        let g = popup_geometry(&k, 100.0, 9, None, 0.0, 1000.0, -300.0, 320.0);
        // The finger has not moved (below the menu, over the key): entry 0.
        assert_eq!(popup_select(&g, &k, 500.0, 260.0), Some(0));
        // Row 0: right of the key is entry 1, left of it entry 2.
        assert_eq!(popup_select(&g, &k, 600.0, 150.0), Some(1));
        assert_eq!(popup_select(&g, &k, 400.0, 150.0), Some(2));
        assert_eq!(popup_select(&g, &k, 300.0, 150.0), Some(4));
        // Top row (shifted half a cell): 5 at -0.5, 6 at +0.5, 8 at +1.5.
        assert_eq!(popup_select(&g, &k, 450.0, 60.0), Some(5));
        assert_eq!(popup_select(&g, &k, 550.0, 60.0), Some(6));
        // Beyond the partial row's end: its nearest entry.
        assert_eq!(popup_select(&g, &k, 745.0, 60.0), Some(8));
        // Far away cancels.
        assert_eq!(
            popup_select(&g, &k, 500.0, 600.0),
            None,
            "well below the key"
        );
        assert_eq!(popup_select(&g, &k, 999.0 + 200.0, 150.0), None);
    }
}
