//! Offline link sharing. Keep the spelling of everything we don't remove,
//! including repeated parameters, percent escapes, '+' and the fragment.
use iri_string::types::IriStr;
pub use sharing_links::MAX_LANGUAGES;
use sharing_links::{GitHub, Language, Lines, Link as Parsed, Post, Short};

const SERVICE: &str = "https://sharing.sh";

const TRACKERS: &[&str] = &[
    "fbclid", "gclid", "dclid", "msclkid", "mc_cid", "mc_eid", "igshid", "twclid", "ttclid",
    "gbraid", "wbraid", "srsltid", "gclsrc", "yclid", "_gl",
];

#[derive(serde::Serialize)]
pub struct Link {
    pub clean: String,
    pub embed: Option<String>,
}

/// One optional shortcut next to the original clipboard item.
pub(crate) fn shortcut(text: &str) -> Option<(&'static str, String)> {
    let Link { clean, embed } = parse(text, false)?;
    match embed {
        Some(url) => Some(("sharing.sh", url)),
        None => (clean != text.trim()).then_some(("Clean link", clean)),
    }
}

/// A browser can hide the scheme in its editable address. Only infer HTTPS
/// for a dotted hostname here. Clipboard text and shares stay explicit.
pub fn address(text: &str) -> Option<Link> {
    let text = text.trim();
    let host = text.split(['/', '?', '#']).next()?;
    if host.contains(':') {
        return parse(text, false);
    }
    let (_, tld) = host.rsplit_once('.')?;
    if host.len() > 253
        || tld.len() < 2
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    parse(&format!("https://{text}"), false)
}

/// A share may have a title. Other inputs must be just one web URL.
pub fn parse(text: &str, shared: bool) -> Option<Link> {
    let url = if shared {
        incoming(text)?.0
    } else {
        text.trim()
    };
    let (clean, preview) = resolve(url, false)?;
    Some(Link {
        clean,
        embed: preview.map(|p| format!("{SERVICE}{}", p.share_path)),
    })
}

/// Holding Paste can also reuse an existing preview, without a duplicate chip.
pub(crate) fn preview_url(text: &str) -> Option<String> {
    let (_, preview) = resolve(text.trim(), true)?;
    Some(format!("{SERVICE}{}", preview?.share_path))
}

/// Existing previews can be edited in history without another paste chip.
pub(crate) fn existing_preview(text: &str) -> bool {
    text.trim().starts_with("https://sharing.sh/") && preview_url(text).is_some()
}

fn selected_file(url: &str) -> bool {
    let Some((path, anchor)) = url.split_once('#') else {
        return false;
    };
    !path.ends_with(char::is_whitespace) && Lines::parse(anchor).is_some()
}

/// An attached line anchor can bound a filename with literal spaces. It
/// cannot prove the extra words are part of the name. Keep the URL token
/// too, so Android can ask before making either destination actionable.
fn incoming(text: &str) -> Option<(&str, Option<&str>)> {
    let mut urls = text.split_whitespace().filter(|s| s.contains("://"));
    let one = urls.next()?;
    if urls.next().is_some() {
        return None;
    }
    let line = text[text.find(one)?..].lines().next()?;
    if !one.contains(['#', '?'])
        && let Some(hash) = line.find('#')
    {
        let candidate = &line[..hash + line[hash..].split_whitespace().next()?.len()];
        if candidate.contains(' ')
            && selected_file(candidate)
            && Parsed::parse(candidate)
                .as_ref()
                .is_some_and(|p| p.file.is_some())
        {
            return Some((candidate, Some(one)));
        }
    }
    Some((one, None))
}

struct Preview {
    original: String,
    share_path: String,
    edit: Edit,
}

enum Edit {
    Languages(Vec<Language>),
    Lines(Option<Lines>),
    None,
}

impl Preview {
    fn parse(source: &str) -> Option<Self> {
        if let Some(link) = Parsed::parse(source) {
            // Some compact paths are also valid replaced-domain URLs. In
            // particular /hf/status/20 means an X post, not a Hub model.
            let again = Parsed::parse(&link.share_path)?;
            if again.post != link.post
                || again.original != link.original
                || matches!(link.post, Post::YouTube(_)) && !keeps_video_selection(source, &link)
            {
                return None;
            }
            let edit = if link.can_select_lines() {
                Edit::Lines(link.lines)
            } else if link.post.can_translate() {
                Edit::Languages(link.languages)
            } else {
                Edit::None
            };
            return Some(Self {
                original: link.original,
                share_path: link.share_path,
                edit,
            });
        }

        // Only sharing.sh can follow a Reddit or SoundCloud app redirect.
        // Give it the parser's validated host and token, never the raw query.
        let short = Short::parse(source)?;
        let mut original = short.url;
        if let Some(t) = short.start_seconds {
            original.push_str(&format!("?t={t}"));
        }
        let mut share_path = String::new();
        for language in &short.languages {
            share_path.push(if share_path.is_empty() { '/' } else { ',' });
            share_path.push_str(language.code);
        }
        share_path.push('/');
        share_path.push_str(original.strip_prefix("https://")?);
        Some(Self {
            original,
            share_path,
            edit: Edit::Languages(short.languages),
        })
    }
}

// The parser drops invalid options. A valid video alone is not enough if
// the sender chose a playlist position or comment. Check wrapped URLs too.
fn keeps_video_selection(source: &str, link: &Parsed) -> bool {
    let (url, fragment) = source.split_once('#').unwrap_or((source, ""));
    let Some((path, query)) = url.split_once('?') else {
        return true;
    };
    let kept = |key| {
        link.share_path
            .split(['?', '&'])
            .skip(1)
            .any(|pair| pair.split_once('=').is_some_and(|(k, _)| k == key))
    };
    // Each selection may occur once. A #t= fragment uses the same start
    // time as the t and start query parameters.
    let mut available = [
        ("v", path.trim_end_matches('/').ends_with("/watch")),
        ("t", !fragment.starts_with("t=")),
        ("list", kept("list")),
        ("index", kept("index")),
        ("lc", kept("lc")),
        ("end", false),
    ];
    for pair in query.split('&') {
        let name = parameter(pair);
        let key = if name == "start" { "t" } else { &name };
        if let Some((_, allowed)) = available.iter_mut().find(|(k, _)| *k == key) {
            if !*allowed {
                return false;
            }
            *allowed = false;
        }
    }
    true
}

fn resolve(url: &str, edit_existing: bool) -> Option<(String, Option<Preview>)> {
    // Code hosts also copy literal route filenames such as app/[id]/page.ts.
    // Validate the repository route before accepting unescaped path characters.
    let escaped;
    let iri = if let Ok(iri) = IriStr::new(url) {
        iri
    } else {
        let (_, tail) = url.split_once("://")?;
        let path = tail.get(tail.find('/')?..)?.split(['?', '#']).next()?;
        if !path.contains(['[', ']', ' '])
            || path.contains("://")
            || path.contains(' ') && !selected_file(url)
            || !matches!(
                Parsed::parse(url)?.post,
                Post::GitHub(GitHub::File | GitHub::Directory, _) | Post::HuggingFace(..)
            )
        {
            return None;
        }
        escaped = url.replacen(
            path,
            &path
                .replace('[', "%5B")
                .replace(']', "%5D")
                .replace(' ', "%20"),
            1,
        );
        IriStr::new(&escaped).ok()?
    };
    let auth = iri.authority_components()?;
    let scheme = iri.scheme_str();
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || auth.host().is_empty()
        || auth.userinfo().is_some()
        || url.contains(['\u{200e}', '\u{200f}'])
        || url.contains(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    let host = auth.host().to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let path = iri.path_str();
    let yt = matches!(
        host,
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com"
    );
    // The pinned parser matches entire authorities and validates each route.
    // Accept an existing preview for editing, never as a second paste chip.
    let preview = if auth.port().is_some() {
        None
    } else if edit_existing && url.starts_with("https://sharing.sh/") {
        Preview::parse(url.strip_prefix(SERVICE)?)
    } else {
        Preview::parse(url)
    };
    let mut clean = url.split(['?', '#']).next()?.replace(' ', "%20");
    let mut sep = '?';
    // Shorts share the same video ID as the standard player. Keep playback
    // options and playlist position when using the regular watch page.
    if matches!(host, "youtube.com" | "m.youtube.com")
        && auth.port().is_none()
        && let Some(id) = path.strip_prefix("/shorts/")
        && id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        && !iri
            .query_str()
            .is_some_and(|q| q.split('&').any(|p| parameter(p) == "v"))
    {
        clean = format!("https://www.youtube.com/watch?v={id}");
        sep = '&';
    }
    if let Some(query) = iri.query_str() {
        for pair in query.split('&') {
            let name = parameter(pair);
            let key = name.as_str();
            // The signature can cover the entire raw query.
            if matches!(
                key,
                "sig"
                    | "signature"
                    | "x-amz-signature"
                    | "x-goog-signature"
                    | "access_token"
                    | "secret_token"
            ) || key == "token"
                && matches!(
                    host,
                    "github.com" | "raw.githubusercontent.com" | "gist.github.com"
                )
            {
                return Some((url.into(), None));
            }
            if key.starts_with("utm_")
                || TRACKERS.contains(&key)
                || yt && matches!(key, "si" | "feature" | "pp" | "ab_channel")
                || share_tag(host, key, preview.is_some())
            {
                continue;
            }
            clean.push(sep);
            clean.push_str(pair);
            sep = '&';
        }
    }
    if let Some(fragment) = iri.fragment_str() {
        clean.push('#');
        clean.push_str(fragment);
    }
    Some((clean, preview))
}

fn share_tag(host: &str, key: &str, recognized: bool) -> bool {
    match host {
        "x.com" | "twitter.com" | "mobile.twitter.com" | "mobile.x.com" => {
            matches!(key, "ref_src" | "ref_url") || recognized && matches!(key, "s" | "t")
        }
        "instagram.com" => key == "igsh",
        "open.spotify.com" => key == "si",
        "soundcloud.com" | "m.soundcloud.com" | "on.soundcloud.com" => recognized && key == "si",
        "reddit.com" | "old.reddit.com" | "np.reddit.com" | "m.reddit.com" | "redd.it" => {
            recognized && key == "share_id"
        }
        _ => false,
    }
}

fn parameter(pair: &str) -> String {
    let name = pair.split_once('=').map_or(pair, |(k, _)| k);
    percent_encoding::percent_decode_str(name)
        .decode_utf8_lossy()
        .to_ascii_lowercase()
}

/// Only Android's explicit share sheet needs the editing controls. None hides
/// a control. An empty selection keeps the original language or whole file.
#[derive(serde::Serialize)]
pub struct Share {
    clean: String,
    /// Both choices must be shown before exposing Copy or Share.
    #[serde(skip_serializing_if = "Option::is_none")]
    url_only: Option<String>,
    embed: Option<String>,
    wrapped: bool,
    languages: Option<Vec<&'static str>>,
    lines: Option<[String; 2]>,
}

/// Use the translation list bundled with the parser. Opening the picker stays offline.
pub fn preview_languages() -> Vec<(&'static str, &'static str)> {
    Language::all().map(|l| (l.code, l.name)).collect()
}

pub fn share(
    text: &str,
    languages: Option<Vec<String>>,
    lines: Option<[String; 2]>,
) -> Option<Share> {
    let (url, token) = incoming(text)?;
    let (clean, preview) = resolve(url, true)?;
    let mut sheet = Share {
        clean,
        url_only: token.map(str::to_owned),
        embed: None,
        wrapped: false,
        languages: None,
        lines: None,
    };
    let Some(mut p) = preview else {
        return Some(sheet);
    };
    // GitHub needs plain mode to highlight Markdown lines. When clearing
    // them, only retain plain mode if it came from the incoming link.
    let explicit_plain = lines.is_some()
        && sheet
            .clean
            .split('#')
            .next()?
            .split_once('?')
            .is_some_and(|(_, query)| query.split('&').any(|kv| kv == "plain=1"));
    if sheet.clean.starts_with("https://sharing.sh/") {
        sheet.wrapped = true;
        sheet.clean.clone_from(&p.original);
    }
    if let Some(codes) = languages {
        if !matches!(p.edit, Edit::Languages(_))
            || codes.len() > MAX_LANGUAGES
            || codes.iter().any(|c| Language::parse(c).is_none())
        {
            return None;
        }
        // Rebuild from the target so an existing language prefix is replaced.
        let base = Preview::parse(&p.original)?;
        p = if codes.is_empty() {
            base
        } else {
            Preview::parse(&format!("/{}{}", codes.join(","), base.share_path))?
        };
        if !matches!(&p.edit, Edit::Languages(selected) if selected.len() == codes.len()) {
            return None;
        }
    }
    if let Some([from, to]) = lines {
        if !matches!(p.edit, Edit::Lines(_))
            || !from.bytes().chain(to.bytes()).all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let base = p.original.split('#').next()?;
        let mut target = if explicit_plain {
            base
        } else {
            base.strip_suffix("?plain=1").unwrap_or(base)
        }
        .to_owned();
        if !from.is_empty() {
            target.push_str(&format!("#L{from}"));
            if !to.is_empty() && from != to {
                target.push_str(&format!("-L{to}"));
            }
            Lines::parse(target.split_once('#')?.1)?;
        } else if !to.is_empty() {
            return None;
        }
        p = Preview::parse(&target)?;
    }
    if let Edit::Languages(selected) = &p.edit {
        sheet.languages = Some(selected.iter().map(|l| l.code).collect());
    }
    if let Edit::Lines(selection) = p.edit {
        sheet.lines = Some(selection.map_or_else(Default::default, |range| {
            [
                range.first.to_string(),
                if range.first == range.last {
                    String::new()
                } else {
                    range.last.to_string()
                },
            ]
        }));
    }
    sheet.embed = Some(format!("{SERVICE}{}", p.share_path));
    Some(sheet)
}

#[test]
fn preview_controls_follow_content_and_preserve_the_selection() {
    let languages = preview_languages();
    assert!(languages.iter().any(|&(code, _)| code == "sv"));
    for (code, _) in languages {
        let short = format!("{SERVICE}/{code}/p/test?i=2");
        let link = share(
            "https://instagram.com/p/test/?img_index=2",
            Some(vec![code.into()]),
            None,
        )
        .unwrap();
        assert_eq!(link.embed.as_ref(), Some(&short));
        let edited = share(&short, Some(vec!["el".into(), "zh".into()]), None).unwrap();
        assert_eq!(
            edited.embed.as_deref(),
            Some("https://sharing.sh/el,zh/p/test?i=2")
        );
    }
    for input in [
        "https://github.com/o/r/pull/42",
        "https://hf.co/org/blob",
        "https://hf.co/papers/1706.03762",
    ] {
        let sheet = share(input, None, None).unwrap();
        assert!(sheet.embed.is_some() && sheet.languages.is_none() && sheet.lines.is_none());
    }
    for input in [
        "https://hf.co/posts/demo/1",
        "https://demo.team.chatgpt.site/",
    ] {
        assert_eq!(share(input, None, None).unwrap().languages, Some(vec![]));
    }
    let url = "https://hf.co/datasets/org/data/blob/main/test.py#L5-L7";
    let file = share(url, None, Some(["9".into(), "".into()])).unwrap();
    assert_eq!(
        file.embed.as_deref(),
        Some("https://sharing.sh/hf/datasets/org/data/blob/main/test.py?L9")
    );
    let clear = share(file.embed.as_ref().unwrap(), None, Some(Default::default())).unwrap();
    assert_eq!(
        clear.embed.as_deref(),
        Some("https://sharing.sh/hf/datasets/org/data/blob/main/test.py")
    );
    for (first, last) in [
        ("", "2"),
        ("-1", ""),
        ("0", ""),
        ("3", "2"),
        ("1", "4294967296"),
        ("1#x", ""),
    ] {
        assert!(share(url, None, Some([first.into(), last.into()])).is_none());
    }
}

#[test]
fn selected_hub_files_keep_spaces_in_both_clipboard_and_share() {
    for (path, query) in [
        ("o/r/raw/main/model config.json", ""),
        ("datasets/o/r/resolve/v3/val split.json", "?download=true"),
        ("spaces/o/r/blob/main/demo app.py", ""),
    ] {
        let url = format!("https://huggingface.co/{path}{query}#L5");
        let expected = url.replace(' ', "%20");
        let clip = preview_url(&url).unwrap();
        let sheet = share(&url, None, None).unwrap();
        assert_eq!(sheet.clean, expected);
        assert_eq!(sheet.embed, Some(clip));
        assert_eq!(sheet.lines.is_some(), path.contains("/blob/"));
    }
}

#[test]
fn sharing_a_file_never_joins_trailing_words_to_a_separate_anchor() {
    let title = "https://github.com/o/r/blob/main/a.rs see #L5";
    let direct = parse(title, true).unwrap();
    assert_eq!(direct.clean, "https://github.com/o/r/blob/main/a.rs");
    assert_eq!(
        direct.embed.as_deref(),
        Some("https://sharing.sh/gh/o/r/b/main/a.rs")
    );
    assert!(parse(title, false).is_none());
}

#[test]
fn translated_hub_blog_links_are_editable() {
    let input = "https://sharing.sh/sv/hf/blog/smolagents";
    let translated = share(input, None, None).unwrap();
    assert_eq!(translated.languages, Some(vec!["sv"]));
    let original = share(input, Some(Vec::new()), None).unwrap();
    assert_eq!(
        original.embed.as_deref(),
        Some("https://sharing.sh/hf/blog/smolagents")
    );
}

#[test]
fn clearing_markdown_lines_only_keeps_explicit_plain_mode() {
    let path = "https://sharing.sh/gh/o/r/b/main/README.md";
    for (url, suffix) in [
        ("https://github.com/o/r/blob/main/README.md#L2", ""),
        (
            "https://github.com/o/r/blob/main/README.md?plain=1#L2",
            "?plain=1",
        ),
        ("https://sharing.sh/gh/o/r/b/main/README.md?L2", ""),
    ] {
        let clear = share(url, None, Some(Default::default())).unwrap();
        assert_eq!(clear.embed.unwrap(), format!("{path}{suffix}"), "{url}");
    }
}

#[test]
fn translated_app_links_and_research_keep_the_selection_without_a_lookup() {
    for (url, path, direct) in [
        (
            "https://m.reddit.com/r/demo/s/Ab_C-1",
            "www.reddit.com/r/demo/s/Ab_C-1",
            "https://www.reddit.com/r/demo/s/Ab_C-1",
        ),
        (
            "https://on.soundcloud.com/AbC#t=1:23",
            "on.soundcloud.com/AbC?t=83",
            "https://on.soundcloud.com/AbC?t=83",
        ),
        (
            "https://arxiv.org/pdf/1706.03762v1#page=8",
            "arxiv/pdf/1706.03762v1?page=8",
            "https://arxiv.org/pdf/1706.03762v1#page=8",
        ),
        (
            "https://youtu.be/ABC_d3FZ-01?lc=abc&list=PLdemo&index=2",
            "ABC_d3FZ-01?list=PLdemo&index=2&lc=abc",
            "https://www.youtube.com/watch?v=ABC_d3FZ-01&list=PLdemo&index=2&lc=abc",
        ),
    ] {
        let translated = share(url, Some(vec!["sv".into(), "es".into()]), None).unwrap();
        let wrapped = format!("{SERVICE}/sv,es/{path}");
        assert_eq!(translated.clean, url);
        assert_eq!(translated.embed.as_ref(), Some(&wrapped), "{url}");
        assert!(shortcut(&wrapped).is_none());
        let reopened = share(&wrapped, None, None).unwrap();
        assert!(reopened.wrapped && reopened.lines.is_none());
        assert_eq!(reopened.clean, direct);
        assert_eq!(reopened.languages, Some(vec!["sv", "es"]));
        assert_eq!(
            share(&wrapped, Some(vec![]), None).unwrap().embed,
            Some(format!("{SERVICE}/{path}"))
        );
        assert!(share(&wrapped, Some(vec!["sv".into(), "sv".into()]), None).is_none());
    }
}

#[test]
fn previews_never_resurrect_signed_or_ambiguous_destinations() {
    for url in [
        "https://github.com/o/r/blob/main/demo?%74oken=secret&utm_id=track",
        "https://sharing.sh/gh/o/r?%73ig=secret&utm_id=track",
        "https://youtu.be/ABC_d3FZ-01?%6cist=PLdemo&index=bad",
        "https://sharing.sh/sv/ABC_d3FZ-01?list=PLdemo&index=bad",
        "https://sharing.sh/sv/ABC_d3FZ-01?t=10&start=20",
        "https://sharing.sh/es/on.soundcloud.com/AbC?%73ecret_token=test",
        "https://on.soundcloud.com/token?%73ig=private&utm_id=keep",
        "https://hf.co/status/20",
    ] {
        assert!(preview_url(url).is_none());
        let sheet = share(url, None, None).unwrap();
        assert_eq!(sheet.clean, url);
        assert!(sheet.embed.is_none());
    }
    let over = format!("https://github.com/o/r?extra={}", "é".repeat(2048));
    assert!(preview_url(&over).is_none());
    assert!(preview_url("https://github.com/o/r https://x.com/demo/status/42").is_none());
    assert!(preview_url("https://github.com/o/r/blob/main/a.rs private words").is_none());
}

#[test]
fn only_the_address_bar_can_restore_a_hidden_scheme() {
    let video = "m.youtube.com/watch?v=ABC_d3FZ-01&pp=demo%3D%3D&t=85#here";
    assert_eq!(
        address(video).unwrap().clean,
        "https://m.youtube.com/watch?v=ABC_d3FZ-01&t=85#here"
    );
    assert!(parse(video, true).is_none());
    assert!(shortcut(video).is_none());
    assert_eq!(
        address("http://example.org/a?utm_source=demo")
            .unwrap()
            .clean,
        "http://example.org/a"
    );
    for bad in [
        "watch?v=ABC_d3FZ-01",
        "find example.org",
        "name@example.org",
        "a..example.org/path",
        "javascript:example.org",
        "https://user@example.org",
        "example.org/path https://other.example",
        "example.org/\u{202e}path",
    ] {
        assert!(address(bad).is_none(), "{bad}");
    }
}

#[test]
fn shares_preserve_destinations_and_never_implicitly_use_a_proxy() {
    for case in include_str!("tests/data/links.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let mut cols = case.split('\t');
        let input = cols.next().unwrap();
        let link = parse(input, true);
        let clean = link.as_ref().map(|l| l.clean.as_str());
        let embed = link.as_ref().and_then(|l| l.embed.as_deref());
        assert_eq!((clean, embed), (cols.next(), cols.next()), "{input}");
        if let Some(url) = embed {
            assert_eq!(preview_url(url).as_deref(), Some(url), "{input}");
            assert_eq!(
                share(input, None, None).unwrap().embed.as_deref(),
                Some(url)
            );
            if !input.contains(char::is_whitespace) {
                assert_eq!(shortcut(input), Some(("sharing.sh", url.into())), "{input}");
            }
        }
    }
    assert!(shortcut("notes https://x.com/u/status/123").is_none());
}
