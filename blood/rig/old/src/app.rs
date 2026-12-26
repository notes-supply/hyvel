//! A text field as an app has it: what Android's `BaseInputConnection` and `TextView` do with a
//! keyboard's edits, and what they report back. All offsets are UTF-16.

use std::collections::VecDeque;

pub type Region = Option<(usize, usize)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub a: usize,
    pub b: usize,
    pub word: Region,
}

#[derive(Default)]
pub struct App {
    pub text: Vec<u16>,
    pub a: usize,
    pub b: usize,
    pub word: Region,
    /// Gives no text around the cursor, as many web and game fields.
    pub mute: bool,
    pub reports: VecDeque<Report>,
    told: Option<Report>,
    /// The app changed its text after the keyboard last read it, and nothing told the keyboard.
    pub unseen: bool,
}

pub fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn string(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

const CONTEXT: usize = 64;

impl App {
    pub fn new(before: &str, after: &str, mute: bool) -> App {
        let mut text = units(before);
        let at = text.len();
        text.extend(units(after));
        let mut app = App { text, a: at, b: at, mute, ..App::default() };
        app.told = Some(app.now());
        app
    }

    fn now(&self) -> Report {
        Report { a: self.a, b: self.b, word: self.word }
    }

    /// The end of a batch: Android reports only a cursor or a composing word that changed.
    pub fn report(&mut self) -> bool {
        let moved = self.told != Some(self.now());
        if self.told != Some(self.now()) {
            self.told = Some(self.now());
            self.reports.push_back(self.now());
        }
        moved
    }

    pub fn before(&self) -> String {
        string(&self.text[..self.a.min(self.b)])
    }

    fn splice(&mut self, from: usize, to: usize, with: &[u16]) {
        self.text.splice(from..to, with.iter().copied());
    }

    /// `replaceText`: the composing word if there is one, otherwise the selection.
    fn put(&mut self, t: &str, composing: bool) {
        let (from, to) = self.word.unwrap_or((self.a.min(self.b), self.a.max(self.b)));
        let t = units(t);
        self.splice(from, to, &t);
        self.a = from + t.len();
        self.b = self.a;
        self.word = (composing && !t.is_empty()).then_some((from, self.a));
    }

    pub fn commit(&mut self, t: &str) {
        self.put(t, false);
    }

    pub fn compose(&mut self, t: &str) {
        self.put(t, true);
    }

    pub fn finish(&mut self) {
        self.word = None;
    }

    /// `deleteSurroundingText(n, 0)`, which leaves the composing word alone.
    pub fn delete(&mut self, n: usize) -> String {
        let mut end = self.a.min(self.b);
        if let Some((from, _)) = self.word {
            end = end.min(from);
        }
        let start = end.saturating_sub(n);
        let gone = string(&self.text[start..end]);
        self.splice(start, end, &[]);
        let n = end - start;
        self.a -= n;
        self.b -= n;
        self.word = self.word.map(|(x, y)| (x - n, y - n));
        gone
    }

    /// The adapter's guarded edits read first and change nothing when the text is different.
    pub fn replace(&mut self, gone: &str, put: &str) -> bool {
        if self.mute || self.a != self.b || !self.text[..self.a].ends_with(&units(gone)) {
            return false;
        }
        self.delete(units(gone).len());
        if !put.is_empty() {
            self.commit(put);
        }
        true
    }

    pub fn adopt(&mut self, start: usize, end: usize, expect: &str) -> bool {
        let fits = !self.mute && self.a == self.b && self.a == end && start <= end;
        if !fits || self.text[start..end] != units(expect) {
            return false;
        }
        self.word = Some((start, end));
        true
    }

    pub fn select(&mut self, a: usize, b: usize) {
        self.a = a.min(self.text.len());
        self.b = b.min(self.text.len());
    }

    /// A key event that a text view handles itself.
    pub fn key(&mut self, key: &str, meta: u32) {
        let (from, to) = (self.a.min(self.b), self.a.max(self.b));
        let step = |t: &[u16], at: usize, back: bool| {
            let s = string(if back { &t[..at] } else { &t[at..] });
            let c = if back { s.chars().next_back() } else { s.chars().next() };
            c.map_or(0, char::len_utf16)
        };
        let len = self.text.len();
        match key {
            _ if meta != 0 => {}
            "del" if from == to && from > 0 => {
                let s = string(&self.text[..from]);
                let n = hyvel_core::text::last_grapheme(&s).map_or(0, |g| units(g).len());
                self.splice(from - n, from, &[]);
                self.select(from - n, from - n);
                self.word = None;
            }
            "forward_del" if from == to => {
                let n = step(&self.text, from, false);
                self.splice(from, from + n, &[]);
            }
            "del" | "forward_del" => {
                self.splice(from, to, &[]);
                self.select(from, from);
            }
            "enter" => {
                self.splice(from, to, &units("\n"));
                self.select(from + 1, from + 1);
            }
            "left" => {
                let at = if from == to { from - step(&self.text, from, true) } else { from };
                self.select(at, at);
            }
            "right" => {
                let at = if from == to { to + step(&self.text, to, false) } else { to };
                self.select(at, at);
            }
            _ => {}
        }
        // A word that was still marked isn't once a key has changed the text.
        if self.text.len() != len {
            self.word = None;
        }
    }

    /// The app sends the text and clears its field.
    pub fn act(&mut self) {
        self.text.clear();
        self.select(0, 0);
        self.word = None;
    }

    /// The app changes its own text between `from` and `to`. The cursor moves along.
    pub fn edit(&mut self, from: usize, to: usize, with: &str) {
        let with = units(with);
        let moved = |at: usize| {
            if at >= to {
                at - (to - from) + with.len()
            } else if at > from {
                from + with.len()
            } else {
                at
            }
        };
        let (a, b) = (moved(self.a), moved(self.b));
        self.word = self.word.and_then(|(x, y)| {
            if from >= y { Some((x, y)) } else { (to <= x).then(|| (moved(x), moved(y))) }
        });
        self.splice(from, to, &with);
        self.select(a, b);
    }

    /// The text around the cursor, as much of it as the keyboard asks for.
    pub fn around(&mut self) -> Option<(usize, usize, String, String)> {
        if self.mute {
            return None;
        }
        self.unseen = false;
        let (from, to) = (self.a.min(self.b), self.a.max(self.b));
        let mut start = from.saturating_sub(CONTEXT);
        let mut end = (to + CONTEXT).min(self.text.len());
        // Android never cuts a character in half here.
        if start > 0 && (0xDC00..0xE000).contains(&self.text[start]) {
            start += 1;
        }
        if end < self.text.len() && (0xDC00..0xE000).contains(&self.text[end]) {
            end -= 1;
        }
        Some((from, to, string(&self.text[start..from]), string(&self.text[to..end])))
    }
}
