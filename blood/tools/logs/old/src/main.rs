//! `old-logs reading|hex|lines FILE [WORDS]`: what the old core makes of stored logs. A file has many, each led by a line "%".
use hyvel_core::dataset::{HexExport, Reading};
use hyvel_core::predict::personal::Personal;
use std::io::Write;

/// The logs in a file, and each one's segments.
fn logs(file: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut rest = &file[2..];
    loop {
        match rest.windows(3).position(|w| w == b"\n%\n") {
            Some(i) => {
                out.push(&rest[..=i]);
                rest = &rest[i + 3..];
            }
            None => return [out, vec![rest]].concat(),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file = std::fs::read(&args[2]).unwrap();
    let words = args.get(3).map(|p| Personal::from_json(&std::fs::read_to_string(p).unwrap()).unwrap()).unwrap_or_else(Personal::new);
    let start = std::time::Instant::now();
    let mut out = Vec::new();
    if args[1] == "lines" {
        // How each line is read by itself: the summary of a log with nothing else in it.
        for line in file.split(|b| *b == b'\n') {
            let mut r = Reading::new();
            r.feed(line);
            let all = String::from_utf8(r.finish()).unwrap();
            let summary = all.lines().find(|l| l.contains("\"reading\",\"reading_version\"")).unwrap();
            println!("{}", &summary[summary.find("segments_read").unwrap()..summary.find(",\"truncated").unwrap()]);
        }
        return;
    }
    for log in logs(&file) {
        out.extend_from_slice(b"%\n");
        if args[1] == "reading" {
            let mut r = Reading::new();
            log.chunks(1 << 16).for_each(|c| r.feed(c));
            r.end_segment();
            out.extend(r.finish());
        } else {
            let mut h = HexExport::new(60);
            log.chunks(1 << 16).for_each(|c| out.extend(h.feed(c)));
            out.extend(h.end_segment());
            out.extend(h.finish(&words, "0.7.1"));
        }
    }
    eprintln!("{}: {} ms", args[1], start.elapsed().as_millis());
    std::io::stdout().write_all(&out).unwrap();
}
