use std::hint::black_box;

use gungraun::prelude::*;
use hyvel_core::{
    config::Config,
    emoji::EmojiCatalog,
    layout::Bounds,
    session::{EditorKind, EditorProfile, Session},
    snapshot::snapshot,
    text::Utf16,
};

fn session() -> Session {
    let mut s = Session::new(Config::default_config());
    s.set_bounds(Bounds {
        width_px: 1080,
        height_px: s.desired_height(2.4375),
        density: 2.4375,
    });
    s.start_input(
        EditorProfile {
            kind: EditorKind::Text,
            multiline: true,
            enter_action: Default::default(),
            private: false,
            search: false,
        },
        Utf16(0), Utf16(0), Some(String::new()), Some(String::new()), false,
    );
    s
}

#[library_benchmark]
#[bench::default(session())]
fn tap_json(mut s: Session) -> (Session, usize) {
    // One real key press and effects encoding; setup is outside the measured region.
    let k = &s.geometry()[12];
    let (x, y) = (k.rect.x + k.rect.w / 2.0, k.rect.y + k.rect.h / 2.0);
    let g = s.bounds_generation();
    let down = serde_json::to_vec(&s.pointer_down(0, x, y, g, 0)).unwrap();
    let up = serde_json::to_vec(&s.pointer_up(0, x, y, 50)).unwrap();
    black_box((s, down.len() + up.len()))
}

#[library_benchmark]
#[bench::default(session())]
fn snapshot_json(s: Session) -> (Session, Vec<u8>) {
    let encoded = serde_json::to_vec(&snapshot(&s)).unwrap();
    black_box((s, encoded))
}

#[library_benchmark]
#[bench::default(Config::default_config().to_json())]
fn config_parse(json: String) -> Config {
    black_box(Config::parse(black_box(&json)).unwrap())
}

fn emoji() -> &'static EmojiCatalog {
    static CATALOG: std::sync::OnceLock<EmojiCatalog> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| EmojiCatalog::parse(include_bytes!("../../../android/app/src/main/assets/emoji.tsv")).unwrap())
}

#[library_benchmark]
#[bench::english(emoji(), "smiling face")]
#[bench::swedish(emoji(), "hjärta")]
fn emoji_search(catalog: &EmojiCatalog, query: &str) -> Vec<usize> {
    black_box(catalog.search(black_box(query), 32))
}

library_benchmark_group!(name = core, benchmarks = [tap_json, snapshot_json, config_parse, emoji_search]);

main!(library_benchmark_groups = [core]);
