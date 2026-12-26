//! What the Rust answers: `oracle links|emoji < questions > answers`, one question a line. `oracle time` times it.
#![allow(dead_code)]
#[path = "../../../../crates/core/src/emoji.rs"]
mod emoji;
#[path = "../../../../crates/core/src/links.rs"]
mod links;
use std::io::BufRead;

fn main() {
    let links = std::env::args().nth(1).as_deref() == Some("links");
    let tsv = include_bytes!("../../../../android/app/src/main/assets/emoji.tsv");
    let catalog = emoji::EmojiCatalog::parse(tsv).unwrap();
    if std::env::args().nth(1).as_deref() == Some("time") {
        let from = std::time::Instant::now();
        std::hint::black_box(emoji::EmojiCatalog::parse(tsv).unwrap());
        println!("catalogue: {} us", from.elapsed().as_micros());
        for q in ["h", "heart", "woman cod", "kaffe", "zzz", "👩🏽‍💻"] {
            let from = std::time::Instant::now();
            for _ in 0..100 {
                std::hint::black_box(catalog.search(std::hint::black_box(q), 120));
            }
            println!("search {q}: {} us", from.elapsed().as_nanos() / 100_000);
        }
        let q = "https://x.com/demo/status/42?s=20&t=abc";
        let from = std::time::Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(links::shortcut(std::hint::black_box(q)));
        }
        println!("shortcut: {} ns", from.elapsed().as_nanos() / 1000);
        return;
    }
    for line in std::io::stdin().lock().lines() {
        let q = line.unwrap();
        let or = |s: Option<String>| s.unwrap_or("-".into());
        let link = |l: Option<links::Link>| l.map_or("-\t-".into(), |l| format!("{}\t{}", l.clean, or(l.embed)));
        if links {
            let short = links::shortcut(&q).map(|(name, url)| format!("{name} {url}"));
            println!("{q}\t{}\t{}\t{}\t{}\t{}", link(links::parse(&q, true)), link(links::parse(&q, false)), or(links::preview_url(&q)), or(short), link(links::address(&q)));
        } else {
            let found: Vec<&str> = catalog.search(&q, 120).iter().map(|&i| catalog.entries()[i].emoji.as_str()).collect();
            println!("{q}\t{}", found.join(" "));
        }
    }
}
