use crate::config::Voice;
use unicode_segmentation::UnicodeSegmentation;

impl Voice {
    pub fn format_transcript(&self, raw: &str) -> String {
        let source = raw.trim();
        let mut text = if self.sentence_capitals {
            source.to_owned()
        } else {
            let mut out = String::with_capacity(source.len());
            let turkic = matches!(self.languages.as_str(), "tr" | "az");
            let mut continuation = false;
            for sentence in source.split_sentence_bounds() {
                if continuation {
                    out.push_str(sentence);
                } else {
                    lower_initial(sentence, turkic, &mut out);
                }
                continuation = continues_sentence(sentence);
            }
            out
        };
        if !self.final_period {
            let end =
                text.trim_end_matches(['"', '\'', '’', '”', '»', '」', '』', ')', '）', ']', '}']);
            if let Some(prefix) = end.strip_suffix(['.', '。', '．'])
                && !prefix.trim().is_empty()
                && !prefix.ends_with(['.', '。', '．', '…'])
                && !dotted_initials(prefix)
            {
                text.remove(prefix.len());
            }
        }
        text
    }
}

fn dotted_initials(prefix: &str) -> bool {
    prefix.rsplit_once('.').is_some_and(|(head, last)| {
        let letter = last.trim_start_matches([' ', '\t', '\u{a0}']);
        letter.chars().count() == 1
            && letter.ends_with(char::is_alphabetic)
            && head.ends_with(char::is_alphabetic)
            && (last == letter || ends_in_initial(head))
    })
}

fn ends_in_initial(prefix: &str) -> bool {
    let mut chars = prefix.chars().rev();
    chars.next().is_some_and(char::is_uppercase) && !chars.next().is_some_and(char::is_alphabetic)
}

fn continues_sentence(sentence: &str) -> bool {
    let Some(prefix) = sentence
        .trim_end_matches([' ', '\t', '\u{a0}'])
        .strip_suffix('.')
    else {
        return false;
    };
    ends_in_initial(prefix)
        || dotted_initials(prefix)
        || crate::typing::word::continues_after_period(prefix)
        || matches!(prefix.split_whitespace().next_back(), Some("St" | "Mt"))
}

fn lower_initial(sentence: &str, turkic: bool, out: &mut String) {
    let words =
        sentence.trim_start_matches(|c: char| c.is_whitespace() || "([{\"'“‘«¿¡".contains(c));
    let head = words
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if let Some(first) = head.chars().next()
        && first.is_uppercase()
        && (turkic || head != "I")
        && !(head.len() == first.len_utf8() && words[head.len()..].starts_with('.'))
        && !head[first.len_utf8()..].contains(char::is_uppercase)
    {
        out.push_str(&sentence[..sentence.len() - words.len()]);
        out.push(if turkic && first == 'I' {
            'ı'
        } else {
            first.to_lowercase().next().unwrap_or(first)
        });
        out.push_str(&words[first.len_utf8()..]);
    } else {
        out.push_str(sentence);
    }
}

pub(super) fn insertion(before: &str, text: &str, after: &str) -> String {
    let mut result = String::with_capacity(text.len() + 2);
    if needs_space(before, text) {
        result.push(' ');
    }
    result.push_str(text);
    if needs_space(text, after) {
        result.push(' ');
    }
    result
}

fn needs_space(before: &str, after: &str) -> bool {
    const OPEN: &str = "([{“‘«";
    const CLOSE: &str = ".,!?;:)]}”’»";
    let mut prior = before.chars().rev();
    let mut next = after.chars();
    let (Some(left), Some(right)) = (prior.next(), next.next()) else {
        return false;
    };
    if right == '\'' && left.is_alphanumeric() && !has_closing_quote(next.as_str()) {
        return false;
    }
    if matches!(left, '"' | '\'')
        && prior
            .next()
            .is_none_or(|c| c.is_whitespace() || c == ':' || OPEN.contains(c))
        || matches!(right, '"' | '\'')
            && next
                .next()
                .is_none_or(|c| c.is_whitespace() || CLOSE.contains(c))
    {
        return false;
    }
    !left.is_whitespace()
        && !right.is_whitespace()
        && !OPEN.contains(left)
        && !CLOSE.contains(right)
        && !wide_mark(left)
        && !wide_mark(right)
        && !(han_or_kana(left) && han_or_kana(right))
}

fn has_closing_quote(rest: &str) -> bool {
    rest.lines().next().is_some_and(|line| {
        line.split_word_bound_indices()
            .find(|(_, word)| *word == "'")
            .is_some_and(|(i, _)| i > 0 && !line[..i].ends_with(char::is_whitespace))
    })
}

fn wide_mark(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x303f | 0xff01..=0xff0f | 0xff1a..=0xff20 | 0xff3b..=0xff40 | 0xff5b..=0xff65)
}

fn han_or_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x31f0..=0x31ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xf900..=0xfaff | 0xff66..=0xff9f | 0x20000..=0x2a6df | 0x2a700..=0x2ee5f | 0x2f800..=0x2fa1f | 0x30000..=0x3347f)
}
