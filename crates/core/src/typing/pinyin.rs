//! Offline, tone-free Pinyin. tools/pinyin/generate.py writes tab-separated
//! spelling, syllable lengths, cost (-8 ln P), and Hanzi, in frequency order
//! within each spelling. Keep one byte buffer and a flat index of line starts.

pub struct Pinyin {
    data: String,
    starts: Vec<u32>,
    // Four 5-bit initials and an 8-bit frequency cost, then the line offset.
    initials: Vec<(u32, u32)>,
    pairs: Vec<(u32, u16)>,
}

const MAX_KEY: usize = 20;
const MAX_INPUT: usize = 32;

fn entry(fields: &str) -> Option<(&str, u16, &str)> {
    let (widths, rest) = fields.split_once('\t')?;
    let (cost, word) = rest.split_once('\t')?;
    Some((widths, u16::from(cost.parse::<u8>().ok()?), word))
}

/// Normalize once. Remember the original byte offsets so a prefix
/// decision can leave ü and apostrophe-delimited suffixes intact.
struct Reading {
    key: String,
    cuts: u64,
    splits: Vec<(usize, usize)>,
}

impl Reading {
    fn parse(input: &str) -> Option<Reading> {
        if input.is_empty() || input.len() > MAX_INPUT || input.ends_with(['\'', '’']) {
            return None;
        }
        let mut cuts = 0u64;
        let mut key = String::with_capacity(input.len());
        let mut splits = Vec::new();
        for (i, c) in input.char_indices() {
            match c {
                'a'..='z' | 'A'..='Z' | 'ü' | 'Ü' => {
                    if !key.is_empty() {
                        splits.push((key.len(), i));
                    }
                    key.push(if c.is_ascii() {
                        c.to_ascii_lowercase()
                    } else {
                        'v'
                    });
                }
                '\'' | '’' if !key.is_empty() && cuts & (1 << key.len()) == 0 => {
                    cuts |= 1 << key.len()
                }
                _ => return None,
            }
        }
        Some(Self { key, cuts, splits })
    }
}

fn pair(a: char, b: char) -> u32 {
    (u32::from(a) << 16) | u32::from(b)
}

impl Pinyin {
    pub fn new(data: Vec<u8>) -> Option<Self> {
        let data = String::from_utf8(data).ok()?;
        if !data.ends_with('\n') || data.len() > u32::MAX as usize {
            return None;
        }
        let mut starts = Vec::new();
        let mut initials = Vec::new();
        let mut pairs = Vec::new();
        let mut previous = ("", 0);
        let mut offset = 0;
        for row in data.split_terminator('\n') {
            let (key, fields) = row.split_once('\t')?;
            let (widths, cost, word) = entry(fields)?;
            if cost == 0
                || (key, cost) < previous
                || key.len() > MAX_KEY
                || !key.bytes().all(|b| b.is_ascii_lowercase())
                || !(1..=4).contains(&widths.len())
                || !widths.bytes().all(|b| (b'1'..=b'6').contains(&b))
                || widths.bytes().map(|b| (b - b'0') as usize).sum::<usize>() != key.len()
                || word.len() != 3 * widths.len()
                || !word.chars().all(|c| ('一'..='鿿').contains(&c))
            {
                return None;
            }
            if widths.len() == 2 {
                let mut chars = word.chars();
                pairs.push((pair(chars.next()?, chars.next()?), cost));
            }
            let mut abbreviation = 0;
            let mut position = 0;
            for length in widths.bytes() {
                abbreviation = (abbreviation << 5) | u32::from(key.as_bytes()[position] - b'a' + 1);
                position += usize::from(length - b'0');
            }
            initials.push((abbreviation << 8 | u32::from(cost), offset));
            starts.push(offset);
            offset += row.len() as u32 + 1;
            previous = (key, cost);
        }
        pairs.sort_unstable();
        initials.sort_unstable();
        Some(Self {
            data,
            starts,
            initials,
            pairs,
        })
    }

    // Each set bit requires a syllable to start there, e.g. bit 2 in xi'an.
    fn matches<'a>(
        &'a self,
        key: &'a str,
        cuts: u64,
    ) -> Option<impl Iterator<Item = (u16, &'a str)>> {
        let start = self
            .starts
            .partition_point(|&i| &self.data[i as usize..] < key);
        // Once no spelling starts with this prefix, longer slices cannot match.
        if !self.data[*self.starts.get(start)? as usize..].starts_with(key) {
            return None;
        }
        Some(
            self.starts[start..]
                .iter()
                .map_while(move |&i| {
                    let tail = self.data[i as usize..]
                        .strip_prefix(key)?
                        .strip_prefix('\t')?;
                    entry(tail.split_once('\n')?.0)
                })
                .filter_map(move |(widths, cost, word)| {
                    let mut required = cuts & ((1 << key.len()) - 1);
                    let mut pos = 0;
                    for width in widths.bytes() {
                        required &= !(1 << pos);
                        pos += width - b'0';
                    }
                    (required == 0).then_some((cost, word))
                }),
        )
    }

    /// Each option carries the original UTF-8 byte count that it commits.
    /// Full phrases precede abbreviations, then words that leave a suffix.
    pub fn choices(
        &self,
        typed: &str,
        previous: Option<char>,
        limit: usize,
    ) -> Vec<(String, usize)> {
        if limit == 0 {
            return Vec::new();
        }
        let end = typed.floor_char_boundary(MAX_INPUT.min(typed.len()));
        let mut consumed = end;
        if let Some(mark @ ('\'' | '’')) = typed[end..].chars().next() {
            consumed += mark.len_utf8();
        }
        let chunk = &typed[..end];
        let input = chunk.strip_suffix(['\'', '’']).unwrap_or(chunk);
        let Some(reading) = Reading::parse(input) else {
            return Vec::new();
        };
        let mut out: Vec<_> = self
            .complete(&reading, previous, limit)
            .into_iter()
            .map(|w| (w, consumed))
            .collect();
        if input.len() <= 4 && input.bytes().all(|b| b.is_ascii_alphabetic()) {
            let code = input.bytes().fold(0, |acc, b| {
                (acc << 5) | u32::from(b.to_ascii_lowercase() - b'a' + 1)
            });
            let start = self.initials.partition_point(|(k, _)| k >> 8 < code);
            if matches!(input, "m" | "M" | "n" | "N") {
                // Initial m or n is overwhelmingly more common than a
                // stand-alone interjection. Both remain in the index.
                out.clear();
            }
            for &(k, i) in &self.initials[start..] {
                if k >> 8 != code || out.len() >= limit {
                    break;
                }
                let line = &self.data[i as usize..];
                if let Some((_, fields)) = line.split_once('\t')
                    && let Some((_, _, word)) = fields.split_once('\n').and_then(|(f, _)| entry(f))
                    && !out.iter().any(|(s, _)| s == word)
                {
                    out.push((word.to_owned(), consumed));
                }
            }
        }
        let Reading { key, cuts, splits } = reading;
        for (end, bytes) in splits.into_iter().rev() {
            if out.len() >= limit {
                break;
            }
            let prefix = &key[..end];
            if matches!(prefix, "n" | "m" | "ng" | "hng") {
                continue;
            }
            if let Some(matches) = self.matches(prefix, cuts) {
                for (_, w) in matches.take(limit - out.len()) {
                    if !out.iter().any(|(s, _)| s == w) {
                        out.push((w.to_owned(), bytes));
                    }
                }
            }
        }
        out
    }

    #[cfg(test)]
    fn candidates(&self, typed: &str, limit: usize) -> Vec<String> {
        Reading::parse(typed).map_or_else(Vec::new, |r| self.complete(&r, None, limit))
    }

    fn complete(&self, reading: &Reading, previous: Option<char>, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let key = reading.key.as_str();
        let cuts = reading.cuts;
        let mut exact: Vec<_> = self.matches(key, cuts).into_iter().flatten().collect();
        if !exact.is_empty() {
            if let Some(before) = previous {
                // A frequent two-character word (世 + 界) can outweigh the
                // isolated syllable's top answer (接). Bound the context bonus
                // and keep the original frequency order on ties.
                exact.sort_by_cached_key(|&(cost, word)| {
                    if word.len() != 3 {
                        return cost;
                    }
                    let Some(c) = word.chars().next() else {
                        return cost;
                    };
                    let key = pair(before, c);
                    let i = self.pairs.partition_point(|(k, _)| *k < key);
                    if let Some(&(k, phrase)) = self.pairs.get(i)
                        && k == key
                    {
                        return cost.min(phrase.saturating_sub(32));
                    }
                    cost
                });
            }
            return exact
                .into_iter()
                .take(limit)
                .map(|(_, w)| w.to_owned())
                .collect();
        }
        // Without a whole entry, keep only the cheapest complete segmentation.
        // Never pad the strip with combinations of lower-ranked homophones.
        let mut best = [(u16::MAX, 0, ""); MAX_INPUT + 1];
        best[0].0 = 0;
        for start in 0..key.len() {
            let prefix = best[start].0;
            if prefix == u16::MAX {
                continue;
            }
            for end in start + 1..=key.len().min(start + MAX_KEY) {
                let part = &key[start..end];
                // Standalone interjections also look like unfinished syllables.
                if matches!(part, "n" | "m" | "ng" | "hng") {
                    continue;
                }
                let Some(mut matches) = self.matches(part, cuts >> start) else {
                    break;
                };
                if let Some((cost, word)) = matches.next()
                    && prefix + cost < best[end].0
                {
                    best[end] = (prefix + cost, start, word);
                }
            }
        }
        let mut end = key.len();
        if best[end].0 == u16::MAX {
            return vec![];
        }
        let mut text = String::new();
        while end > 0 {
            let (_, start, word) = best[end];
            text.insert_str(0, word);
            end = start;
        }
        vec![text]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn model() -> &'static Pinyin {
        static MODEL: OnceLock<Pinyin> = OnceLock::new();
        MODEL.get_or_init(|| {
            let bytes = include_bytes!("../../../../android/app/src/main/assets/typing/zh.pinyin");
            Pinyin::new(bytes.to_vec()).unwrap()
        })
    }

    #[test]
    fn frequent_words_and_homophones() {
        for (typed, expected) in [
            ("nihao", "你好"),
            ("zhongguo", "中国"),
            ("xiexie", "谢谢"),
            ("woaini", "我爱你"),
            ("zaijian", "再见"),
            ("zhongwen", "中文"),
            ("pinyin", "拼音"),
            ("nv", "女"),
            ("nü", "女"),
            ("lve", "略"),
            ("xian", "先"),
            ("xi'an", "西安"),
            ("fan’gan", "反感"),
            ("fang'an", "方案"),
            ("wo'ai'ni", "我爱你"),
        ] {
            assert_eq!(model().candidates(typed, 1), [expected], "{typed}");
        }
        assert_eq!(model().candidates("shi", 3), ["是", "时", "事"]);
        assert_eq!(model().candidates("BeiJing", 3), ["北京", "背景"]);
        assert!(model().candidates("lv", 3).iter().any(|w| w == "绿"));
    }

    #[test]
    fn short_readings_and_partial_choices_preserve_the_unconverted_suffix() {
        for (typed, word) in [
            ("nh", "你好"),
            ("wm", "我们"),
            ("wsm", "为什么"),
            ("zgr", "中国人"),
        ] {
            assert_eq!(
                model().choices(typed, None, 3)[0],
                (word.into(), typed.len())
            );
        }
        for (typed, word, tail) in [
            ("nihaozh", "你好", "zh"),
            ("ni'hao", "你", "hao"),
            ("xi’anren", "西安", "ren"),
            ("nü'er", "女", "er"),
        ] {
            let choices = model().choices(typed, None, 128);
            let (_, bytes) = choices.iter().find(|(w, _)| w == word).unwrap();
            assert_eq!(&typed[*bytes..], tail);
        }
        assert_eq!(model().choices("ji", None, 128).len(), 108);
        assert_eq!(model().choices("n", None, 1)[0].0, "你");
        assert_eq!(model().choices("jie", None, 1)[0].0, "接");
        assert_eq!(model().choices("jie", Some('世'), 1)[0].0, "界");
        assert_eq!(model().choices("guo", Some('中'), 1)[0].0, "国");
        assert_eq!(model().choices("qi", Some('天'), 1)[0].0, "气");
        assert!(model().choices("zhong2", None, 10).is_empty());
    }

    #[test]
    fn joins_complete_readings() {
        for (typed, expected) in [
            ("nihaoshijie", "你好世界"),
            ("woxihuanzhongguo", "我喜欢中国"),
            ("wozai'xi'an", "我在西安"),
        ] {
            assert_eq!(model().candidates(typed, 3), [expected], "{typed}");
        }
    }

    #[test]
    fn no_partial_or_literal_fallback() {
        for typed in [
            "",
            "ni3",
            "'a",
            "ni'",
            "ni''hao",
            "ni hao",
            "你",
            "n'ihao",
            "nihaom",
            "nihaozz",
            &"a".repeat(33),
        ] {
            assert!(model().candidates(typed, 3).is_empty(), "{typed}");
        }
        assert!(model().candidates("nihao", 0).is_empty());
    }

    #[test]
    fn rejects_damaged_models() {
        for data in [
            "",
            "a\t1\t1\t啊",
            "a\t2\t1\t啊\n",
            "a\t1\t999\t啊\n",
            "a\t1\t2\tabc\n",
            "ni\t2\t1\t你\na\t1\t2\t啊\n",
            "a\t1\t2\t啊\na\t1\t1\t阿\n",
        ] {
            assert!(Pinyin::new(data.as_bytes().to_vec()).is_none());
        }
        assert!(Pinyin::new(vec![255, b'\n']).is_none());
    }
}
