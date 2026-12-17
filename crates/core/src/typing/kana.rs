//! Kana conversion with Mozc word and connection costs. See tools/kana/generate.py.
//! KAN1 (little endian): u32 class count N, u32 reading count K, N×N byte
//! connection costs, K+1 u32 offsets into rows sorted by one-byte kana codes.
//! Each row is a length-prefixed key followed by up to 32 words (u16 left
//! and right classes, byte cost, byte length, UTF-8 surface). Class 0 marks
//! a sentence boundary. Costs are Mozc units divided by 64, lower is better.

pub struct Kana {
    bytes: Vec<u8>,
    classes: usize,
    blob_start: usize,
}

#[derive(Default)]
struct Path {
    cost: u32,
    right: usize,
    text: String,
}

struct Word<'a> {
    left: usize,
    right: usize,
    cost: u8,
    text: &'a str,
}

fn word(bytes: &[u8]) -> Option<(Word<'_>, &[u8])> {
    let (&[a, b, c, d, cost, len], rest) = bytes.split_first_chunk()?;
    let (text, rest) = rest.split_at_checked(len.into())?;
    Some((
        Word {
            left: u16::from_le_bytes([a, b]).into(),
            right: u16::from_le_bytes([c, d]).into(),
            cost,
            text: str::from_utf8(text).ok()?,
        },
        rest,
    ))
}

fn offset(index: &[u8; 4]) -> usize {
    u32::from_le_bytes(*index) as usize
}

impl Kana {
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        let [magic, classes, count, ..] = bytes.as_chunks::<4>().0 else {
            return None;
        };
        let classes = offset(classes);
        let count = offset(count);
        if magic != b"KAN1" || !(1..=1024).contains(&classes) || !(1..=500_000).contains(&count) {
            return None;
        }
        let blob_start = 12 + classes * classes + 4 * (count + 1);
        let blob = bytes.get(blob_start..)?;
        let (index, _) = bytes[12 + classes * classes..blob_start].as_chunks::<4>();
        if offset(&index[0]) != 0 || offset(&index[count]) != blob.len() {
            return None;
        }
        let mut previous: &[u8] = &[];
        for pair in index.windows(2) {
            let row = blob.get(offset(&pair[0])..offset(&pair[1]))?;
            let (&len, row) = row.split_first()?;
            let (key, mut rest) = row.split_at_checked(len.into())?;
            if key <= previous || key.len() > 20 || rest.is_empty() {
                return None;
            }
            previous = key;
            let mut n = 0;
            while !rest.is_empty() {
                let (w, next) = word(rest)?;
                n += 1;
                if w.left >= classes || w.right >= classes || w.text.is_empty() || n > 32 {
                    return None;
                }
                rest = next;
            }
        }
        Some(Self {
            bytes,
            classes,
            blob_start,
        })
    }

    fn key(&self, index: &[u8; 4]) -> &[u8] {
        let start = self.blob_start + offset(index);
        &self.bytes[start + 1..start + 1 + self.bytes[start] as usize]
    }

    /// Keep a small beam at each boundary. Identical spellings with different
    /// grammatical classes can lead to different costs for the next word.
    pub fn choices(
        &self,
        hiragana: &str,
        limit: usize,
        boundaries: &[usize],
    ) -> Vec<(String, usize)> {
        let codes: Vec<_> = hiragana
            .chars()
            .take(65)
            .map(|c| match c {
                'ぁ'..='ゖ' | 'ー' => (c as u32 - 0x3040) as u8,
                _ => 0,
            })
            .collect();
        if limit == 0 || codes.is_empty() || codes.len() > 64 {
            return Vec::new();
        }
        let index = self.bytes[12 + self.classes * self.classes..self.blob_start]
            .as_chunks::<4>()
            .0;
        let mut paths: Vec<Vec<Path>> = (0..=codes.len()).map(|_| Vec::new()).collect();
        let mut partials = Vec::new();
        paths[0].push(Path::default());
        for (i, (byte, ch)) in hiragana.char_indices().enumerate() {
            let prefixes = std::mem::take(&mut paths[i]);
            // Copy punctuation, unfinished romaji or an unknown kana verbatim.
            let fallback = Word {
                left: 0,
                right: 0,
                cost: 200,
                text: &hiragana[byte..byte + ch.len_utf8()],
            };
            self.extend(&prefixes, &mut paths[i + 1], &fallback);
            // A lower bound also rules out all longer keys if the next
            // reading doesn't share this prefix. Skip the sentinel offset.
            let mut rows = index;
            for end in i + 1..=codes.len() {
                if codes[end - 1] == 0 {
                    break;
                }
                let key = &codes[i..end];
                let pos = rows[..rows.len() - 1].partition_point(|p| self.key(p) < key);
                rows = &rows[pos..];
                if rows.len() == 1 || !self.key(&rows[0]).starts_with(key) {
                    break;
                }
                if self.key(&rows[0]) != key {
                    continue;
                }
                let start = self.blob_start + offset(&rows[0]) + 1 + key.len();
                let mut rest = &self.bytes[start..self.blob_start + offset(&rows[1])];
                while let Some((w, next)) = word(rest) {
                    self.extend(&prefixes, &mut paths[end], &w);
                    rest = next;
                }
            }
            // Reuse the already computed beam. Don't rerun conversion on
            // every possible prefix or split a syllable such as kyo.
            // Direct kana can spell きょ in separate gestures. Treat it
            // as one syllable, as we do when the user types kyo.
            if i > 0
                && codes[i - 1] != 0
                && !"ぁぃぅぇぉゃゅょゎー".contains(ch)
                && boundaries.binary_search(&byte).is_ok()
            {
                partials.push((byte, self.best(prefixes, 4)));
            }
        }
        let mut choices: Vec<_> = self
            .best(std::mem::take(&mut paths[codes.len()]), limit)
            .into_iter()
            .map(|word| (word, hiragana.len()))
            .collect();
        for (byte, words) in partials.into_iter().rev() {
            for word in words {
                if choices.len() == limit {
                    return choices;
                }
                if !choices.iter().any(|(s, _)| *s == word) {
                    choices.push((word, byte));
                }
            }
        }
        choices
    }

    fn best(&self, mut last: Vec<Path>, limit: usize) -> Vec<String> {
        let mut result = Vec::new();
        // The literal fallback always reaches the final boundary. Drop
        // implausible splits more than about one common word behind the best path.
        // The end boundary matters just as the start does. A natural kana
        // spelling can legitimately win (こんにちは, ありがとう).
        for path in &mut last {
            path.cost += u32::from(self.bytes[12 + path.right * self.classes]);
        }
        last.sort_by_key(|path| path.cost);
        let best = last[0].cost;
        for path in last {
            if path.cost > best + 56 {
                break;
            }
            if !result.contains(&path.text) {
                result.push(path.text);
                if result.len() == limit {
                    break;
                }
            }
        }
        result
    }

    #[cfg(test)]
    fn candidates(&self, hiragana: &str, limit: usize) -> Vec<String> {
        self.choices(hiragana, limit, &[])
            .into_iter()
            .map(|(s, _)| s)
            .collect()
    }

    fn extend(&self, prefixes: &[Path], beam: &mut Vec<Path>, w: &Word<'_>) {
        const WIDTH: usize = 16;
        for prefix in prefixes {
            let join = self.bytes[12 + prefix.right * self.classes + w.left];
            let cost = prefix.cost + u32::from(join) + u32::from(w.cost);
            let pos = beam.partition_point(|p| p.cost <= cost);
            if pos == WIDTH {
                continue;
            }
            let text = [prefix.text.as_str(), w.text].concat();
            if let Some(old) = beam
                .iter()
                .position(|p| p.right == w.right && p.text == text)
            {
                if old < pos {
                    continue;
                }
                beam.remove(old);
            }
            beam.insert(
                pos,
                Path {
                    cost,
                    right: w.right,
                    text,
                },
            );
            beam.truncate(WIDTH);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kana;
    use std::sync::LazyLock;

    const DATA: &[u8] = include_bytes!("../../../../android/app/src/main/assets/typing/ja.kana");
    static KANA: LazyLock<Kana> = LazyLock::new(|| Kana::new(DATA.to_vec()).unwrap());

    #[test]
    fn converts_words_and_sentences() {
        for (input, expected) in [
            ("にほんご", "日本語"),
            ("きょう", "今日"),
            ("きのうはあめでした", "昨日は雨でした"),
            ("きのうする", "機能する"),
            ("きのうてき", "機能的"),
            ("ありがとうございます", "ありがとうございます"),
            ("ありがとうございました", "ありがとうございました"),
            ("とうきょう", "東京"),
            ("きょうと", "京都"),
            ("たべる", "食べる"),
            ("たべませんでした", "食べませんでした"),
            ("ほんをよんでいます", "本を読んでいます"),
            ("わたしはがくせいです", "私は学生です"),
            (
                "きょうは、がっこうにいきました。",
                "今日は、学校に行きました。",
            ),
            ("こーひーをのみます", "コーヒーを飲みます"),
            ("にほんごをべんきょうしています", "日本語を勉強しています"),
            ("よろしくおねがいします", "よろしくお願いします"),
        ] {
            assert_eq!(KANA.candidates(input, 1), [expected], "{input}");
        }
    }

    #[test]
    fn offers_distinct_homophones() {
        for (input, expected) in [
            ("かんじ", ["漢字", "感じ"]),
            ("はし", ["橋", "箸"]),
            ("あめ", ["雨", "飴"]),
            ("きく", ["聞く", "聴く"]),
        ] {
            let choices = KANA.candidates(input, 3);
            assert!(
                choices.len() <= 3 && expected.iter().all(|s| choices.iter().any(|c| c == s)),
                "{input}: {choices:?}"
            );
            for (i, c) in choices.iter().enumerate() {
                assert!(!choices[..i].contains(c));
            }
        }
    }

    #[test]
    fn preserves_non_kana_and_bounds_work() {
        for literal in [
            "を",
            "sh",
            "。！",
            "🙂",
            "こんにちは",
            "ありがとう",
            "おはようございます",
        ] {
            assert_eq!(KANA.candidates(literal, 1), [literal]);
        }
        assert!(KANA.candidates("", 5).is_empty());
        assert!(KANA.candidates("かんじ", 0).is_empty());
        assert_eq!(KANA.candidates("にほんごsh", 1), ["日本語sh"]);
        let full = "にほんご".repeat(16);
        assert_eq!(KANA.candidates(&full, 1), ["日本語".repeat(16)]);
        assert!(KANA.candidates(&(full + "あ"), 3).is_empty());
    }

    #[test]
    fn rejects_damaged_models() {
        for len in [0, 4, 12, DATA.len() - 1] {
            assert!(Kana::new(DATA[..len].to_vec()).is_none());
        }
        for i in [0, 7, 11, DATA.len() - 1] {
            let mut corrupt = DATA.to_vec();
            corrupt[i] = 0xff;
            assert!(Kana::new(corrupt).is_none());
        }
    }
}
