//! English's own rules: words the words around them decide ("its" or
//! "it's", "then" or "than"), unambiguous fixes checked before spatial
//! decoding ("dont" -> "don't", "teh" -> "the"), and the short lists the
//! strip uses.
//!
//! Ported from hex (<https://github.com/anomalyco/hex>, b174c41f,
//! `android/app/src/main/java/ly/anoma/hex/typing/ContextWords.kt`,
//! `EnglishFixes.kt` and `TypingWord.kt`'s lists), MIT, Copyright (c) 2026
//! Christopher Langton and the hex authors. See `licenses/hex-MIT.txt`.
//! Only English's groups are ported (hex also has French, Italian and
//! Portuguese ones); the numbers are hex's.

use unicode_normalization::UnicodeNormalization;

use super::model::TypingModel;

const GROUPS: &[&[&str]] = &[
    &["id", "I'd"],
    &["ill", "I'll"],
    &["hell", "he'll"],
    &["shell", "she'll"],
    &["wed", "we'd"],
    &["lets", "let's"],
    &["well", "we'll"],
    &["its", "it's"],
    &["your", "you're"],
    &["there", "their", "they're"],
    &["then", "than"],
];

// The pairs barely spell contractions (the books split "I'd" into "I" and
// "'d"), so a contraction is scored as the words it stands for.
const EXPANSIONS: &[(&str, &[&[&str]])] = &[
    ("i'd", &[&["i", "would"], &["i", "had"]]),
    ("i'll", &[&["i", "will"]]),
    ("he'll", &[&["he", "will"]]),
    ("she'll", &[&["she", "will"]]),
    ("we'd", &[&["we", "would"], &["we", "had"]]),
    ("let's", &[&["let", "us"]]),
    ("we'll", &[&["we", "will"]]),
    ("it's", &[&["it", "is"], &["it", "has"]]),
    ("you're", &[&["you", "are"]]),
    ("they're", &[&["they", "are"]]),
];

// Nats the better word must win by, with the word before only and once the
// next word is known too; changing only an apostrophe needs less than
// changing letters.
const PREVIOUS_MARGIN: f64 = 3.0;
const NEXT_MARGIN: f64 = 1.5;
const LETTER_PREVIOUS_MARGIN: f64 = 6.0;
const LETTER_NEXT_MARGIN: f64 = 3.0;
const UNKNOWN: f64 = 15.0;
// Sentences start with "I'd" and "It's" far more often than the word list
// alone says.
const SENTENCE_START: f64 = 3.0;
// "will", "would", "had" and "us" are followed by thousands of words in the
// pairs: a next word that never follows one is evidence against the
// contraction ("till hell freezes").
const MISSING_FOLLOWER: f64 = 5.0;
const RICH_FOLLOWERS: &[&str] = &["will", "would", "had", "us"];

fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect()
}

fn group_of(lower: &str) -> Option<&'static [&'static str]> {
    GROUPS
        .iter()
        .copied()
        .find(|g| g.iter().any(|w| w.eq_ignore_ascii_case(lower)))
}

fn cost(
    model: &TypingModel,
    word: &str,
    previous: Option<&str>,
    next: Option<&str>,
    starts_clause: bool,
) -> f64 {
    let lower = word.to_lowercase();
    let expanded = EXPANSIONS
        .iter()
        .find(|(k, _)| *k == lower)
        .map(|(_, e)| *e);
    let single: &[&str] = &[lower.as_str()];
    let mut best = f64::INFINITY;
    for words in expanded.unwrap_or(std::slice::from_ref(&single)) {
        let mut c = model.cost(words[0], previous).unwrap_or(UNKNOWN);
        for k in 1..words.len() {
            c += model.cost(words[k], Some(words[k - 1])).unwrap_or(UNKNOWN);
        }
        if let (Some(next), Some(&last)) = (next, words.last()) {
            c += model.cost(next, Some(last)).unwrap_or(UNKNOWN);
            if RICH_FOLLOWERS.contains(&last) && !model.has_pair(last, next) {
                c += MISSING_FOLLOWER;
            }
        }
        best = best.min(c);
    }
    if expanded.is_some() && starts_clause {
        best - SENTENCE_START
    } else {
        best
    }
}

enum ItsContext {
    Possessive,
    Clause,
    Ambiguous,
}

// We only see one word on each side. The books can lack both "its chaotic"
// and "is chaotic", so look for other words that play the same role.
// A clause gets the existing sentence-start preference, never a forced edit.
fn its_context(model: &TypingModel, previous: Option<&str>, next: &str) -> ItsContext {
    let before = |w| previous.is_some_and(|p| model.has_pair(p, w));
    let after = |w| model.has_pair(w, next);
    // A past-tense pair alone ("was young") is weak evidence when
    // the previous word could be a verb taking an object ("to rear").
    let follows_be =
        after("is") || (after("was") && !previous.is_some_and(|p| model.has_pair("to", p)));
    // A word like "fine" can follow both "its" and "is". Look for
    // the same adjective after intensifiers before discounting it.
    let supports_predicate = || !after("its") || (after("so") && after("very"));
    if before("its") || before("his") || before("their") {
        // "broke it" is common, but that it is an object. Does a subject
        // also follow this word? If so, require a clear verb reading.
        return match (
            before("he") || before("she"),
            (follows_be || after("has")) && supports_predicate(),
        ) {
            (false, false) => ItsContext::Possessive,
            (true, true) => ItsContext::Clause,
            _ => ItsContext::Ambiguous,
        };
    }
    // A pair like "changed the" or a verb ending suggests a possible object,
    // even if the model has no pair like "changed its".
    if before("the") || previous.is_some_and(|p| p.ends_with("ed") || p.ends_with("ing")) {
        return ItsContext::Ambiguous;
    }
    // After an aside, allow the same preference as at a sentence start.
    if follows_be {
        if supports_predicate() {
            return ItsContext::Clause;
        }
    } else if !after("its") && !after("his") && !after("their") && model.index(next).is_some() {
        // For sparse adjectives check the adverb too, e.g. "chaotically".
        let ending = if next.ends_with("ic") { "ally" } else { "ly" };
        if model.index(&format!("{next}{ending}")).is_some() {
            return ItsContext::Clause;
        }
    }
    ItsContext::Ambiguous
}

fn missing_subject(model: &TypingModel, previous: Option<&str>, starts_sentence: bool) -> bool {
    if starts_sentence {
        return true;
    }
    let Some(prev) = previous else { return false };
    let before = |word| model.has_pair(prev, word);
    before("we")
        && !before("were")
        && !before("are")
        && (before("they") || before("he") || before("she"))
        && (model.has_pair("i", prev) || !(before("is") || before("was")))
}

fn predicate_after_be(model: &TypingModel, next: &str) -> bool {
    const DETERMINERS: &[&str] = &[
        "the", "my", "our", "his", "her", "its", "their", "your", "any", "some", "each", "either",
        "which", "what", "whose",
    ];
    if next == "i" || DETERMINERS.contains(&next) {
        return false;
    }
    let after = |word| model.has_pair(word, next);
    if model.has_pair(next, "were") || model.has_pair(next, "are") {
        return after("am") && !model.has_pair(next, "of");
    }
    after("am")
        || after("are")
        || after("be")
        || after("were")
        || (after("was") && after("we"))
        || (after("very") && after("so"))
        || ((next.ends_with("ing") || next.ends_with("ed")) && model.index(next).is_some())
}

/// The word of `word`'s group the words around it make clearly likelier,
/// cased as `word`, or `None` to keep it (hex `ContextWords.choice`).
/// `previous` and `next` are lowercase, `None` when unknown.
pub(crate) fn choice(
    model: &TypingModel,
    word: &str,
    previous: Option<&str>,
    next: Option<&str>,
    starts_sentence: bool,
) -> Option<String> {
    let lower = word.to_lowercase();
    if lower == "were" {
        let next = next?;
        return (!word.chars().skip(1).any(char::is_uppercase)
            && missing_subject(model, previous, starts_sentence)
            && predicate_after_be(model, next))
        .then(|| carry_capital(word, WE_ARE));
    }
    // A missed or previously rejected one-word fix needs new evidence.
    // Read the auxiliary from the dictionary's contraction. The corpus
    // splits contractions and has much better coverage for the base verb.
    if let Some(next) = next
        && let Some(fixed) = fix(&lower)
        && let Some((_, suffix)) = fixed.split_once('\'')
        && !word.chars().skip(1).any(char::is_uppercase)
    {
        let follows = |verb| model.has_pair(verb, next);
        let supported = match suffix {
            "m" => follows("am") || follows("be"),
            "re" => follows("are") || follows("be"),
            "ve" => follows("have"),
            "ll" => follows("will"),
            _ => false,
        };
        return (supported && !follows(&lower)).then(|| carry_capital(word, fixed));
    }
    let group = group_of(&lower)?;
    let mut starts_clause = starts_sentence;
    if !starts_clause
        && matches!(word, "its" | "Its")
        && let Some(next) = next
    {
        match its_context(model, previous, next) {
            ItsContext::Possessive => return None,
            ItsContext::Clause => starts_clause = true,
            ItsContext::Ambiguous => {}
        }
    }
    let own = cost(model, word, previous, next, starts_clause);
    let mut best: Option<&str> = None;
    let mut best_cost = f64::INFINITY;
    for &other in group {
        if other.to_lowercase() == lower {
            continue;
        }
        let c = cost(model, other, previous, next, starts_clause);
        if c < best_cost {
            best = Some(other);
            best_cost = c;
        }
    }
    let best = best?;
    let same_letters =
        fold(&best.replace('\'', "").to_lowercase()) == fold(&lower.replace('\'', ""));
    let margin = match (same_letters, next.is_none()) {
        (true, true) => PREVIOUS_MARGIN,
        (true, false) => NEXT_MARGIN,
        (false, true) => LETTER_PREVIOUS_MARGIN,
        (false, false) => LETTER_NEXT_MARGIN,
    };
    if own - best_cost < margin {
        return None;
    }
    Some(carry_capital(word, best))
}

// Keep a sentence's initial capital, except the I of "I'd".
fn carry_capital(word: &str, best: &str) -> String {
    let starts_with_i = word.starts_with("I'") && word.chars().skip(2).all(char::is_lowercase);
    if word.chars().next().is_some_and(char::is_uppercase) && !starts_with_i {
        capitalize_first(best)
    } else {
        best.to_string()
    }
}

pub(crate) fn capitalize_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The same unambiguous contractions and transpositions that iOS checks
/// before spatial decoding (hex `englishFixes`). Ambiguous spellings ("well"
/// or "we'll") are left to the word model.
pub(crate) fn fix(lower: &str) -> Option<&'static str> {
    FIXES.iter().find(|(k, _)| *k == lower).map(|(_, v)| *v)
}

const FIXES: &[(&str, &str)] = &[
    ("i", "I"),
    ("im", "I'm"),
    ("ive", "I've"),
    ("dont", "don't"),
    ("cant", "can't"),
    ("wont", "won't"),
    ("didnt", "didn't"),
    ("doesnt", "doesn't"),
    ("isnt", "isn't"),
    ("arent", "aren't"),
    ("wasnt", "wasn't"),
    ("werent", "weren't"),
    ("hasnt", "hasn't"),
    ("havent", "haven't"),
    ("hadnt", "hadn't"),
    ("wouldnt", "wouldn't"),
    ("couldnt", "couldn't"),
    ("shouldnt", "shouldn't"),
    ("mustnt", "mustn't"),
    ("neednt", "needn't"),
    ("youre", "you're"),
    ("youve", "you've"),
    ("youd", "you'd"),
    ("youll", "you'll"),
    ("theyre", "they're"),
    ("theyve", "they've"),
    ("theyd", "they'd"),
    ("theyll", "they'll"),
    ("weve", "we've"),
    ("shes", "she's"),
    ("hes", "he's"),
    ("itll", "it'll"),
    ("thats", "that's"),
    ("theres", "there's"),
    ("heres", "here's"),
    ("wheres", "where's"),
    ("whos", "who's"),
    ("whats", "what's"),
    ("hows", "how's"),
    ("whens", "when's"),
    ("whys", "why's"),
    ("aint", "ain't"),
    ("yall", "y'all"),
    ("oclock", "o'clock"),
    ("maam", "ma'am"),
    ("cmon", "c'mon"),
    ("wouldve", "would've"),
    ("couldve", "could've"),
    ("shouldve", "should've"),
    ("mightve", "might've"),
    ("mustve", "must've"),
    ("itd", "it'd"),
    ("thatd", "that'd"),
    ("whod", "who'd"),
    ("thered", "there'd"),
    ("whatd", "what'd"),
    ("howd", "how'd"),
    ("hed", "he'd"),
    ("thatll", "that'll"),
    ("wholl", "who'll"),
    ("therell", "there'll"),
    ("whatll", "what'll"),
    ("shant", "shan't"),
    ("mightnt", "mightn't"),
    ("teh", "the"),
    ("hte", "the"),
    ("taht", "that"),
    ("thta", "that"),
    ("adn", "and"),
    ("nad", "and"),
    ("wiht", "with"),
    ("iwth", "with"),
    ("waht", "what"),
    ("hwat", "what"),
    ("wich", "which"),
    ("whcih", "which"),
    ("thier", "their"),
    ("theri", "their"),
    ("recieve", "receive"),
    ("definately", "definitely"),
    ("seperate", "separate"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("abotu", "about"),
    ("baout", "about"),
    ("becuase", "because"),
    ("beacuse", "because"),
    ("jsut", "just"),
    ("jstu", "just"),
    ("knwo", "know"),
    ("konw", "know"),
    ("tiem", "time"),
    ("tmie", "time"),
    ("shoudl", "should"),
    ("hsould", "should"),
    ("woudl", "would"),
    ("owuld", "would"),
    ("coudl", "could"),
    ("oculd", "could"),
    ("ahve", "have"),
    ("hvae", "have"),
    ("maek", "make"),
    ("mkae", "make"),
    ("thign", "thing"),
    ("hting", "thing"),
    ("peopel", "people"),
    ("poeple", "people"),
    ("workign", "working"),
    ("goign", "going"),
    ("doign", "doing"),
    ("runnign", "running"),
    ("comign", "coming"),
    ("thnaks", "thanks"),
    ("htanks", "thanks"),
    ("plase", "please"),
    ("pleaes", "please"),
    ("yuor", "your"),
    ("yoru", "your"),
    ("yuo", "you"),
    ("oyu", "you"),
    ("fomr", "from"),
    ("verry", "very"),
    ("evrey", "every"),
    ("realyl", "really"),
    ("realy", "really"),
    ("actualyl", "actually"),
    ("probalby", "probably"),
    ("tomorow", "tomorrow"),
    ("tommorow", "tomorrow"),
    ("tonihgt", "tonight"),
    ("tongiht", "tonight"),
    ("mesasge", "message"),
    ("messgae", "message"),
    ("keybaord", "keyboard"),
    ("keboard", "keyboard"),
    ("iphnoe", "iPhone"),
    ("ipohne", "iPhone"),
];

const WE_ARE: &str = "we're";

pub(crate) fn alternate_spelling(lower: &str) -> Option<&'static str> {
    [
        ("ill", "I'll"),
        ("id", "I'd"),
        ("were", WE_ARE),
        ("wed", "we'd"),
        ("well", "we'll"),
        ("its", "it's"),
        ("lets", "let's"),
        ("hell", "he'll"),
        ("shell", "she'll"),
    ]
    .iter()
    .find(|(k, _)| *k == lower)
    .map(|(_, v)| *v)
}

/// Chat and tech shorthand left as typed.
pub(crate) fn is_shorthand(lower: &str) -> bool {
    const SHORTHAND: &str = "ok okay ty thx pls plz tmrw tbh idk imo imho lol lmao omg brb btw afaik fyi nvm rn irl jk np yw smh ikr ngl fr gg dm pr prs ci ui ux ios macos api apis url urls json sql ssh cli gpu cpu ram sdk hex wisp seer rune kit gonna wanna gotta kinda sorta yeah yep nope nah hey yo";
    SHORTHAND.split(' ').any(|w| w == lower)
}

/// A period after these makes an abbreviation ("approx.", "etc."), never a typo.
pub(crate) fn is_abbreviation(lower: &str) -> bool {
    const ABBREVIATIONS: &str = "approx appt apt assn asst ave blvd cf co corp dept dr eg est etc fig govt ie inc jr lb lbs ltd misc mr mrs ms mt no nr oz pp prof pt rd sr st vol vs wk yr";
    ABBREVIATIONS.split(' ').any(|w| w == lower)
}

/// A sentence's common first words, a clause's after a comma, and the
/// commonest words for next-word slots the model can't fill. English's are
/// hex's; Swedish's are written for Hyvel (hex has no Swedish).
pub(crate) fn sentence_starters(language: &str) -> &'static [&'static str] {
    match language {
        "en" => &["I", "the", "I'm"],
        "es" => &["yo", "el", "la"],
        "de" => &["ich", "das", "die"],
        "nb" => &["jeg", "det", "vi"],
        "fr" => &["je", "le", "la"],
        "it" => &["io", "il", "la"],
        "pt" => &["eu", "o", "a"],
        "sv" => &["jag", "det", "vi"],
        _ => &[],
    }
}
pub(crate) fn clause_starters(language: &str) -> &'static [&'static str] {
    match language {
        "en" => &["I", "but", "and"],
        "es" => &["que", "pero", "y"],
        "de" => &["und", "aber", "ich"],
        "nb" => &["og", "men", "jeg"],
        "fr" => &["et", "mais", "je"],
        "it" => &["e", "ma", "che"],
        "pt" => &["e", "mas", "que"],
        "sv" => &["och", "men", "jag"],
        _ => &[],
    }
}
pub(crate) fn common_words(language: &str) -> &'static [&'static str] {
    match language {
        "en" => &["the", "to", "and", "a", "I", "of"],
        "es" => &["de", "que", "y", "la", "el", "en"],
        "de" => &["und", "die", "der", "ich", "ist", "das"],
        "nb" => &["og", "i", "det", "er", "på", "som"],
        "fr" => &["de", "la", "et", "le", "je", "à"],
        "it" => &["di", "e", "che", "la", "il", "a"],
        "pt" => &["de", "a", "o", "que", "e", "em"],
        "sv" => &["och", "i", "att", "det", "som", "en"],
        _ => &[],
    }
}
